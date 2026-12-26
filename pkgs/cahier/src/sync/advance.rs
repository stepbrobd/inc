//! The move of the branch, the index and the worktree to another commit

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{Context, bail, ensure};

use super::state::BlockReason;
use super::{Stop, Sync, off_branch, short};
use crate::git::{Git, Run, failure, records, rev};
use crate::head::{Guard, Moved, branch, landed, nested, staged, unfinished};

/// Limit of the calls that write the worktree, since one that is killed leaves part of the files written
const WORKTREE_LIMIT: Duration = Duration::from_secs(120);

impl Sync<'_> {
    // moves the branch, the index and the worktree from `old` to `new`, or changes nothing and returns false when HEAD
    // is not at `old`
    pub(super) fn move_to(&self, old: &str, new: &str, reflog: &str) -> anyhow::Result<bool> {
        let guard = Guard::acquire(self.git)?.map_err(Stop::busy)?;
        if let Some(stop) = off_branch(&guard.git, self.cfg)? {
            return Err(stop.into());
        }
        if rev(&guard.git, "HEAD")?.as_deref() != Some(old) {
            return Ok(false);
        }
        let dirty = |detail, paths| Stop::blocked(BlockReason::Dirty, detail, paths);
        if let Some(detail) = unfinished(&guard.git, &staged(&guard.git)?)? {
            return Err(dirty(detail, Vec::new()));
        }
        let edit = |index: &Git| {
            let index = index.clone().limit(WORKTREE_LIMIT);
            // read-tree takes a file for changed when its time is, and the code only says that some file differs
            index.out(&["update-index", "-q", "--refresh"], Run::default())?;
            let paths = in_the_way(&index, old, new)?;
            if !paths.is_empty() {
                let detail = format!(
                    "Uncommitted work is in the way of {} in {}. Commit what is yours. Leave a file of another session alone, the sync goes on once that session commits it",
                    short(new),
                    paths.join(", ")
                );
                return Err(dirty(detail, paths));
            }
            // refuses before it writes anything, for an edit made since or a file marked as unchanged
            let out = index.out(&["read-tree", "-m", "-u", old, new], Run::default())?;
            if out.code != 0 {
                let mut detail = failure("git read-tree", &out);
                let written = in_the_way(&index, old, new)?;
                if !written.is_empty() {
                    let (old, new) = (short(old), short(new));
                    detail.push_str(&format!(". The files may be part way from {old} to {new}, compare them with both before you commit or restore one"));
                }
                return Err(dirty(detail, written));
            }
            Ok(())
        };
        // exact, since every path that changes held what `old` has
        let undo = |index: &Git| {
            let index = index.clone().limit(WORKTREE_LIMIT);
            let paths = in_the_way(&index, new, old)?;
            ensure!(
                paths.is_empty(),
                "{} changed since, and the worktree stays at {}, compare it with {}",
                paths.join(", "),
                short(new),
                short(old)
            );
            index
                .ok(&["read-tree", "-m", "-u", new, old])
                .context("The worktree stays at the new commit")?;
            Ok(())
        };
        match guard.move_with(old, new, reflog, edit, undo)? {
            Moved::Landed => {}
            Moved::Elsewhere => return Ok(false),
            Moved::Refused(why) => bail!(why),
        }
        // git checkout -b and git branch -m do not wait for the index, and what moved is the branch HEAD named then
        let local = &self.refs.local;
        if rev(&guard.git, local)?.is_some() && landed(&guard.git, local, old, new)? {
            return Ok(true);
        }
        let detail = format!(
            "Another branch was checked out during the move, and {} is at {} in place of {}",
            branch(&guard.git)?.as_deref().unwrap_or("a detached HEAD"),
            short(new),
            self.refs.local
        );
        Err(Stop::blocked(
            BlockReason::HeadNotOnBranch,
            detail,
            Vec::new(),
        ))
    }
}

/// The paths that a move from `old` to `new` would write and that hold uncommitted work, staged, edited, deleted or
/// untracked, where `index` is git with a refreshed index
///
/// read-tree refuses most of them itself, but it writes over ignored files and brings deleted ones back.
fn in_the_way(index: &Git, old: &str, new: &str) -> anyhow::Result<Vec<String>> {
    let list = |args: &[&str]| -> anyhow::Result<BTreeSet<String>> {
        let out = index.ok_bytes(args, Run::default())?;
        Ok(records(&out)?.into_iter().map(str::to_owned).collect())
    };
    let names = ["-z", "--name-only", "--no-renames"];
    let changes = list(&[&["diff-tree", "-r"], &names[..], &[old, new]].concat())?;
    let edited = list(&[&["diff-index"], &names[..], &[old]].concat())?;
    let untracked = list(&["ls-files", "-z", "--others"])?;
    let blocks = |path: &str| {
        let path = path.trim_end_matches('/');
        changes
            .iter()
            .any(|change| change == path || nested(change, path))
    };
    let work = edited.union(&untracked);
    Ok(work.filter(|path| blocks(path)).cloned().collect())
}
