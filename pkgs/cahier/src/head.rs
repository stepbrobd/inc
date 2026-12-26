//! HEAD and the index of a worktree, read and moved together under git's own lock

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, ensure};

use crate::git::{Git, Run, answer, contains, failure, records, rev};
use crate::lock::{Deferred, IndexLock, LockError, RepoLock};

/// How long a move waits for another cahier process
const LOCK_WAIT: Duration = Duration::from_secs(30);

/// How long a move waits for another git process to release the index
const INDEX_WAIT: Duration = Duration::from_secs(3);

/// Limit of each git call made under a [`Guard`], while signals wait
const LOCKED_LIMIT: Duration = Duration::from_secs(10);

// refs git keeps while one of these is unfinished
const UNFINISHED: [(&str, &str); 3] = [
    ("MERGE_HEAD", "merge"),
    ("CHERRY_PICK_HEAD", "cherry-pick"),
    ("REVERT_HEAD", "revert"),
];

/// Fails unless `root`, where `git` runs, is the top of its worktree, since a commit and a sync are of a whole one
pub fn at_top(git: &Git, root: &Path) -> anyhow::Result<()> {
    let prefix = git.ok(&["rev-parse", "--show-prefix"])?;
    ensure!(
        prefix.trim_end().is_empty(),
        "{} is not the top of its git worktree",
        root.display()
    );
    Ok(())
}

/// Mode and object of each path to change in an index, `None` for one to remove
pub type Changes = BTreeMap<String, Option<(String, String)>>;

/// One entry of an index
#[derive(Debug, PartialEq)]
pub struct Staged {
    /// Mode, object and stage
    meta: String,
    pub path: String,
}

/// The entries of the index `git` uses
pub fn staged(git: &Git) -> anyhow::Result<Vec<Staged>> {
    let out = git.ok_bytes(&["ls-files", "-s", "-z"], Run::default())?;
    let parse = |record: &str| {
        let (meta, path) = record.split_once('\t')?;
        Some(Staged {
            meta: meta.to_owned(),
            path: path.to_owned(),
        })
    };
    records(&out)?
        .into_iter()
        .map(|record| {
            parse(record).with_context(|| format!("Unexpected line from git ls-files: {record:?}"))
        })
        .collect()
}

/// The entries of `path`, one per stage
pub fn entries<'a>(index: &'a [Staged], path: &str) -> Vec<&'a Staged> {
    index.iter().filter(|entry| entry.path == path).collect()
}

/// Whether one of two paths is below the other, so that no tree has a file at both
pub fn nested(a: &str, b: &str) -> bool {
    let below = |path: &str, dir: &str| {
        path.strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
    };
    below(a, b) || below(b, a)
}

/// Applies `changes` to the index `git` uses
pub fn change(git: &Git, changes: &Changes) -> anyhow::Result<()> {
    let line = |(path, entry): (&String, &Option<(String, String)>)| match entry {
        Some((mode, oid)) => format!("{mode} {oid}\t{path}\0"),
        None => format!("0 {}\t{path}\0", "0".repeat(40)),
    };
    let lines: String = changes.iter().map(line).collect();
    let run = Run {
        input: Some(lines.into_bytes()),
        ..Run::default()
    };
    git.ok_bytes(&["update-index", "-z", "--index-info"], run)?;
    Ok(())
}

/// A directory in the git directory for an index of its own, removed on drop, until when signals wait
pub struct Scratch {
    dir: PathBuf,
    /// git with that index, which does not exist at first
    pub git: Git,
    _deferred: Deferred,
}

impl Scratch {
    pub fn new(git: &Git) -> anyhow::Result<Scratch> {
        let name = format!("cahier-commit.{}", std::process::id());
        let dir = std::path::absolute(git.git_dir()?.join(name))?;
        let path = dir.join("index");
        let index = path
            .to_str()
            .with_context(|| format!("{} is not UTF-8", path.display()))?;
        let deferred = Deferred::new().context("Cannot hold signals back")?;
        // a killed process that had this id may have left one, and a failure to remove it shows in the next call
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).with_context(|| format!("Cannot create {}", dir.display()))?;
        Ok(Scratch {
            git: git.clone().env("GIT_INDEX_FILE", index),
            dir,
            _deferred: deferred,
        })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_dir_all(&self.dir) {
            eprintln!("Cannot remove {}: {err}", self.dir.display());
        }
    }
}

/// Keeps other cahier processes and every git command that writes the index out, and holds signals back, until its drop
pub struct Guard {
    /// git with a limit for each call
    pub git: Git,
    index: PathBuf,
    // dropped in this order, since signals have to wait until the lock is gone
    _index_lock: IndexLock,
    _deferred: Deferred,
    _repo_lock: RepoLock,
}

/// What became of a move
pub enum Moved {
    /// HEAD is the new commit or a later one
    Landed,
    /// HEAD was not at the old commit, and nothing changed
    Elsewhere,
    /// git refused for the reason given, and nothing changed
    Refused(String),
}

/// Keeps other cahier processes from moving the branch until the drop, while git commands go on
pub fn hold(git: &Git) -> anyhow::Result<Result<RepoLock, String>> {
    match RepoLock::acquire(&git.common_dir()?, LOCK_WAIT) {
        Ok(lock) => Ok(Ok(lock)),
        Err(LockError::Busy) => Ok(Err(
            "another cahier process holds the repository, try again".to_owned(),
        )),
        Err(LockError::Io(err)) => Err(err).context("Cannot lock the repository"),
    }
}

impl Guard {
    /// Takes the locks of the worktree `git` runs in, or returns the message for a caller that has to try again
    pub fn acquire(git: &Git) -> anyhow::Result<Result<Guard, String>> {
        match hold(git)? {
            Ok(lock) => Guard::with(git, lock),
            Err(busy) => Ok(Err(busy)),
        }
    }

    /// The same for a caller that [`hold`]s the repository already
    pub fn with(git: &Git, repo_lock: RepoLock) -> anyhow::Result<Result<Guard, String>> {
        let index = git.git_dir()?.join("index");
        let (deferred, index_lock) = match IndexLock::acquire(&index, INDEX_WAIT) {
            Ok(locked) => locked,
            Err(LockError::Busy) => {
                return Ok(Err(format!(
                    "another git process holds {}, try again, or remove the file when no git process runs in this repository",
                    IndexLock::path(&index).display()
                )));
            }
            Err(LockError::Io(err)) => return Err(err).context("Cannot lock the index"),
        };
        Ok(Ok(Guard {
            git: git.clone().limit(LOCKED_LIMIT),
            index,
            _index_lock: index_lock,
            _deferred: deferred,
            _repo_lock: repo_lock,
        }))
    }

    /// Replaces the index by a copy that `edit` changed, then moves HEAD and its branch from `old` to `new`
    ///
    /// `edit` gets a git that uses the copy. The index goes first, so that a process that dies in between leaves the
    /// work staged and not its reversal. When HEAD does not move, the old index is put back, which is safe since
    /// nobody else could write it.
    pub fn move_head(
        &self,
        old: &str,
        new: &str,
        reflog: &str,
        edit: impl FnOnce(&Git) -> anyhow::Result<()>,
    ) -> anyhow::Result<Moved> {
        self.move_with(old, new, reflog, edit, |_| Ok(()))
    }

    /// Moves HEAD like [`Guard::move_head`] for an `edit` that changes the worktree too
    ///
    /// `undo` takes the worktree back when HEAD does not move. It gets a git that uses the changed copy, after the old
    /// index is back in place.
    pub fn move_with(
        &self,
        old: &str,
        new: &str,
        reflog: &str,
        edit: impl FnOnce(&Git) -> anyhow::Result<()>,
        undo: impl FnOnce(&Git) -> anyhow::Result<()>,
    ) -> anyhow::Result<Moved> {
        let scratch = Scratch::new(&self.git)?;
        let (next, kept) = (scratch.dir.join("index"), scratch.dir.join("old"));
        let cannot = || format!("Cannot replace {}", self.index.display());
        copy_with_time(&self.index, &next).with_context(cannot)?;
        fs::hard_link(&self.index, &kept).with_context(cannot)?;
        edit(&scratch.git)?;
        if let Err(err) = fs::rename(&next, &self.index).with_context(cannot) {
            undo(&scratch.git).with_context(|| format!("{err:#}"))?;
            return Err(err);
        }
        // git locks HEAD together with the branch it names, so this moves the branch checked out at that moment
        let args = ["update-ref", "-m", reflog, "HEAD", new, old];
        let failed = match self.git.out(&args, Run::default()) {
            Ok(out) if out.code == 0 => return Ok(Moved::Landed),
            Ok(out) => failure("git update-ref", &out),
            Err(err) => format!("{err:#}"),
        };
        // a call that ran out of time may have moved HEAD all the same, and with no answer the work stays staged
        if landed(&self.git, "HEAD", old, new).with_context(|| failed.clone())? {
            return Ok(Moved::Landed);
        }
        fs::hard_link(&self.index, &next)
            .and_then(|()| fs::rename(&kept, &self.index))
            .with_context(|| format!("{failed}, and the work stays staged"))?;
        undo(&scratch.git).with_context(|| failed.clone())?;
        Ok(if rev(&self.git, "HEAD")?.as_deref() == Some(old) {
            Moved::Refused(failed)
        } else {
            Moved::Elsewhere
        })
    }
}

/// Whether `name` went from `old` to `new` or past it
///
/// `old` holds `new` already when a move goes back, so a name that still holds `old` did not move then.
pub fn landed(git: &Git, name: &str, old: &str, new: &str) -> anyhow::Result<bool> {
    Ok(contains(git, name, new)? && (contains(git, new, old)? || !contains(git, name, old)?))
}

// git tells the files that changed in the tick the index was written by the time of the index
fn copy_with_time(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::copy(from, to)?;
    let time = fs::metadata(from)?.modified()?;
    File::options().write(true).open(to)?.set_modified(time)
}

/// What keeps git from committing named paths, an operation under way or conflicts in `index`
pub fn unfinished(git: &Git, index: &[Staged]) -> anyhow::Result<Option<String>> {
    for (name, what) in UNFINISHED {
        if rev(git, name)?.is_some() {
            return Ok(Some(format!(
                "a {what} is in progress. If you did not start it, leave it alone and try again once it is over"
            )));
        }
    }
    let unmerged = index.iter().find(|entry| !entry.meta.ends_with(" 0"));
    Ok(unmerged.map(|entry| format!("{} is unmerged in the index. If the conflict is not yours, leave it alone and try again once it is resolved", entry.path)))
}

/// The full name of the checked out branch, `None` when HEAD is detached
pub fn branch(git: &Git) -> anyhow::Result<Option<String>> {
    answer(git, &["symbolic-ref", "-q", "HEAD"])
}
