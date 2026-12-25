//! HEAD and the index of a worktree, read and moved together under git's own lock

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, bail};

use crate::git::{Git, Out, Run};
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

/// Mode and object of each path to change in an index, `None` for one to remove
pub type Changes = BTreeMap<String, Option<(String, String)>>;

/// One entry of an index
#[derive(Debug, PartialEq)]
pub struct Staged {
    // `S` for skip-worktree, a small letter for assume-unchanged
    tag: char,
    /// Mode, object and stage
    meta: String,
    pub path: String,
}

impl Staged {
    pub fn mode(&self) -> &str {
        self.meta.split(' ').next().unwrap_or_default()
    }
}

/// The entries of the index `git` uses
pub fn staged(git: &Git) -> anyhow::Result<Vec<Staged>> {
    let out = git.ok_bytes(&["ls-files", "-s", "-v", "-z"], Run::default())?;
    let parse = |record: &str| {
        let (head, path) = record.split_once('\t')?;
        let (tag, meta) = head.split_once(' ')?;
        Some(Staged {
            tag: tag.chars().next()?,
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

/// The mark that hides changes of `path` from git, `None` without one
pub fn mark(index: &[Staged], path: &str) -> Option<&'static str> {
    match index.iter().find(|entry| entry.path == path)?.tag {
        'S' | 's' => Some("skip-worktree"),
        tag if tag.is_ascii_lowercase() => Some("assume-unchanged"),
        _ => None,
    }
}

/// Applies `changes` to the index `git` uses
pub fn change(git: &Git, changes: &Changes) -> anyhow::Result<()> {
    // removals first, so that a file can take the place of a directory
    let removed = changes.iter().filter(|(_, entry)| entry.is_none());
    let mut lines: String = removed
        .map(|(path, _)| format!("0 {}\t{path}\0", "0".repeat(40)))
        .collect();
    for (path, entry) in changes {
        if let Some((mode, oid)) = entry {
            lines.push_str(&format!("{mode} {oid}\t{path}\0"));
        }
    }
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
        edit(&scratch.git)?;
        fs::hard_link(&self.index, &kept)
            .and_then(|()| fs::rename(&next, &self.index))
            .with_context(cannot)?;
        // git locks HEAD together with the branch it names, so this moves the branch checked out at that moment
        let args = ["update-ref", "-m", reflog, "HEAD", new, old];
        let failed = match self.git.out(&args, Run::default()) {
            Ok(out) if out.code == 0 => return Ok(Moved::Landed),
            Ok(out) => failure("git update-ref", &out),
            Err(err) => format!("{err:#}"),
        };
        // a call that ran out of time may have moved HEAD all the same, and with no answer the work stays staged
        if contains(&self.git, "HEAD", new).with_context(|| failed.clone())? {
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

/// The object `name` stands for, `None` when there is none
pub fn rev(git: &Git, name: &str) -> anyhow::Result<Option<String>> {
    answer(git, &["rev-parse", "-q", "--verify", name])
}

/// Whether `tip` is the commit `sha` or a later one
pub fn contains(git: &Git, tip: &str, sha: &str) -> anyhow::Result<bool> {
    let args = ["merge-base", "--is-ancestor", sha, tip];
    Ok(answer(git, &args)?.is_some())
}

/// The line a call prints, `None` when it exits with 1, by which these calls say no
pub(crate) fn answer(git: &Git, args: &[&str]) -> anyhow::Result<Option<String>> {
    let out = git.out(args, Run::default())?;
    match out.code {
        0 => Ok(Some(line(String::from_utf8(out.stdout)?))),
        1 => Ok(None),
        _ => bail!(failure(&format!("git {}", args[0]), &out)),
    }
}

/// `out`, a failed call of `command`, as one message
pub fn failure(command: &str, out: &Out) -> String {
    match out.stderr.trim_end() {
        "" => format!("{command}: exited with code {}", out.code),
        stderr => format!("{command}: {stderr}"),
    }
}

/// One line of output without its newline
pub fn line(mut out: String) -> String {
    out.truncate(out.trim_end_matches('\n').len());
    out
}

/// The records of output that ends each one with a NUL
pub fn records(out: &[u8]) -> anyhow::Result<Vec<&str>> {
    out.split(|&b| b == 0)
        .filter(|record| !record.is_empty())
        .map(|record| {
            std::str::from_utf8(record)
                .with_context(|| format!("{} is not UTF-8", String::from_utf8_lossy(record)))
        })
        .collect()
}
