//! The locks that serialize the processes of one repository, git among them

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{io, thread};

use nix::sys::signal::{SigSet, SigmaskHow, Signal};

// longest pause between two tries for a lock another process holds
const POLL: Duration = Duration::from_millis(50);

/// An exclusive lock of a repository, released on drop or when the process ends in any way
#[derive(Debug)]
pub struct RepoLock {
    // the lock belongs to the open file, and closing it releases the lock
    _file: File,
}

/// Why a lock was not taken
#[derive(Debug)]
pub enum LockError {
    /// Another process held the lock for the whole wait
    Busy,
    Io(io::Error),
}

impl RepoLock {
    /// The lock over the branch, the index and the worktree, `cahier.lock` in `git_dir`, the directory all worktrees share
    ///
    /// Waits up to `wait` for another process to release it. The file stays behind, since removing it would let two
    /// processes lock two files of the same name.
    pub fn acquire(git_dir: &Path, wait: Duration) -> Result<RepoLock, LockError> {
        lock(&git_dir.join("cahier.lock"), wait)
    }

    /// The lock a whole sync run holds, `cahier-sync.lock` in `git_dir`, which works like [`RepoLock::acquire`]
    pub fn acquire_sync(git_dir: &Path, wait: Duration) -> Result<RepoLock, LockError> {
        lock(&git_dir.join("cahier-sync.lock"), wait)
    }
}

fn lock(path: &Path, wait: Duration) -> Result<RepoLock, LockError> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)
        .map_err(LockError::Io)?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(RepoLock { _file: file }),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(err)) => return Err(LockError::Io(err)),
        }
        let left = wait.saturating_sub(start.elapsed());
        if left.is_zero() {
            return Err(LockError::Busy);
        }
        thread::sleep(left.min(POLL));
    }
}

/// git's own lock of an index, `<index>.lock`, which every git command that writes the index takes and none waits for
///
/// The file stays empty and never becomes the index. A drop removes it, on a panic as well, and only SIGKILL leaves it
/// behind, since [`Deferred`] holds the other signals.
#[derive(Debug)]
pub struct IndexLock {
    path: PathBuf,
}

impl IndexLock {
    /// Takes the lock of `index`, waiting up to `wait` for another process, and defers signals from then on
    ///
    /// Bind the [`Deferred`] first, so that it outlives the lock.
    pub fn acquire(index: &Path, wait: Duration) -> Result<(Deferred, IndexLock), LockError> {
        let path = IndexLock::path(index);
        let start = Instant::now();
        loop {
            // a signal that arrives during the wait ends the process as usual
            let deferred = Deferred::new().map_err(LockError::Io)?;
            match File::create_new(&path) {
                Ok(_) => return Ok((deferred, IndexLock { path })),
                Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
                Err(err) => return Err(LockError::Io(err)),
            }
            drop(deferred);
            let left = wait.saturating_sub(start.elapsed());
            if left.is_zero() {
                return Err(LockError::Busy);
            }
            thread::sleep(left.min(POLL));
        }
    }

    /// The path of the lock of `index`
    pub fn path(index: &Path) -> PathBuf {
        let mut path = index.as_os_str().to_owned();
        path.push(".lock");
        path.into()
    }
}

impl Drop for IndexLock {
    fn drop(&mut self) {
        if let Err(err) = fs::remove_file(&self.path) {
            eprintln!("Cannot remove {}: {err}", self.path.display());
        }
    }
}

/// Holds back SIGINT, SIGTERM, SIGHUP and SIGQUIT until its drop, when one that arrived takes its usual effect
///
/// It covers the calling thread and the threads and processes started from it. A signal to the whole process reaches
/// any thread that does not hold it back, so no other thread may be running. A git call leaves none behind, unless it
/// ran out of time.
#[derive(Debug)]
pub struct Deferred {
    before: SigSet,
}

impl Deferred {
    pub(crate) fn new() -> io::Result<Deferred> {
        let mut signals = SigSet::empty();
        for signal in [
            Signal::SIGINT,
            Signal::SIGTERM,
            Signal::SIGHUP,
            Signal::SIGQUIT,
        ] {
            signals.add(signal);
        }
        let before = signals.thread_swap_mask(SigmaskHow::SIG_BLOCK)?;
        Ok(Deferred { before })
    }
}

impl Drop for Deferred {
    fn drop(&mut self) {
        if let Err(err) = self.before.thread_set_mask() {
            eprintln!("Cannot restore the signal mask: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use tempfile::TempDir;

    use super::*;

    const SHORT: Duration = Duration::from_millis(50);

    #[test]
    fn lock_busy_returns_contention() {
        let dir = TempDir::new().unwrap();
        let held = RepoLock::acquire(dir.path(), SHORT).unwrap();
        let start = Instant::now();
        let second = RepoLock::acquire(dir.path(), SHORT);
        assert!(matches!(second, Err(LockError::Busy)), "{second:?}");
        assert!(start.elapsed() >= SHORT);
        drop(held);
        RepoLock::acquire(dir.path(), Duration::ZERO).unwrap();
    }

    #[test]
    fn the_sync_lock_is_another_lock() {
        let dir = TempDir::new().unwrap();
        let _sync = RepoLock::acquire_sync(dir.path(), SHORT).unwrap();
        let _repo = RepoLock::acquire(dir.path(), SHORT).unwrap();
        let second = RepoLock::acquire_sync(dir.path(), SHORT);
        assert!(matches!(second, Err(LockError::Busy)), "{second:?}");
    }

    #[test]
    fn an_index_lock_leaves_nothing_behind() {
        let dir = TempDir::new().unwrap();
        let index = dir.path().join("index");
        let path = dir.path().join("index.lock");
        let held = || SigSet::thread_get_mask().unwrap().contains(Signal::SIGTERM);
        let panicked = std::panic::catch_unwind(|| {
            let (_deferred, _lock) = IndexLock::acquire(&index, SHORT).unwrap();
            let second = IndexLock::acquire(&index, SHORT);
            assert!(matches!(second, Err(LockError::Busy)), "{second:?}");
            // the failed try leaves the signals as the holder has them
            assert!(path.exists() && held());
            panic!("in the middle");
        });
        assert_eq!(
            panicked.unwrap_err().downcast_ref::<&str>(),
            Some(&"in the middle")
        );
        assert!(!path.exists() && !held());
    }

    #[test]
    fn a_missing_directory_is_no_contention() {
        let dir = TempDir::new().unwrap();
        let lock = RepoLock::acquire(&dir.path().join("missing"), SHORT);
        assert!(matches!(lock, Err(LockError::Io(_))), "{lock:?}");
    }
}
