//! Replacing a file in one step

use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};

use crate::snapshot::missing;

// names tried for the temporary file before giving up
const ATTEMPTS: u32 = 100;

/// Writes `bytes` to `path` through a new file in the same directory, which is then renamed over `path`
///
/// A reader sees the old content or the new one and never a part. An existing file keeps its permission bits, and a
/// new one gets those of any new file under the umask. The temporary file is named `.<name>.<pid>.tmp`, with a
/// counter after the pid while that name is taken, which keeps it out of every snapshot since it does not end in
/// `.md`. It is removed when a later step fails. Fails on a symbolic link at `path`, which the rename would replace
/// by a file.
pub fn write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    write_if(path, bytes, || Ok(true)).map(|_| ())
}

/// Writes like [`write()`] when `still` answers true, and returns its answer
///
/// `still` runs once the new content is on the disk and right before the rename, the one step after it. A change
/// of `path` that `still` looks for is therefore missed only when it falls between the two, which no call on a path
/// can rule out.
pub fn write_if(
    path: &Path,
    bytes: &[u8],
    still: impl FnOnce() -> anyhow::Result<bool>,
) -> anyhow::Result<bool> {
    let mode = match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => bail!("{} is a symbolic link", path.display()),
        Ok(meta) => Some(meta.permissions().mode() & 0o7777),
        Err(err) if err.kind() == ErrorKind::NotFound => None,
        Err(err) => return Err(err).with_context(|| format!("Cannot stat {}", path.display())),
    };
    let (tmp, mut file) = create(path, mode)?;
    let written = file
        .write_all(bytes)
        // set on the open file, where the umask that applied at creation does not
        .and_then(|()| match mode {
            Some(mode) => file.set_permissions(Permissions::from_mode(mode)),
            None => Ok(()),
        })
        .and_then(|()| file.sync_all());
    drop(file);
    let cannot = || format!("Cannot write {}", path.display());
    let done = written.with_context(cannot).and_then(|()| {
        let still = still()?;
        if still {
            fs::rename(&tmp, path).with_context(cannot)?;
        }
        Ok(still)
    });
    if matches!(done, Ok(true)) {
        return done;
    }
    let left = match fs::remove_file(&tmp) {
        Ok(()) => String::new(),
        Err(gone) if gone.kind() == ErrorKind::NotFound => String::new(),
        Err(kept) => format!("{} stays behind: {kept}", tmp.display()),
    };
    match done {
        Err(err) if !left.is_empty() => Err(err.context(left)),
        Ok(_) if !left.is_empty() => bail!(left),
        done => done,
    }
}

/// Writes `new` over the file at `path` when it still holds `old`, and returns whether the file has `new`
///
/// An edit saved between the last comparison and the rename right after it is lost.
pub fn replace(path: &Path, old: &[u8], new: &[u8]) -> anyhow::Result<bool> {
    let now = || match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => fs::read(path)
            .map(Some)
            .with_context(|| format!("Cannot read {}", path.display())),
        Ok(_) => Ok(None),
        Err(err) if missing(&err) => Ok(None),
        Err(err) => Err(err).with_context(|| format!("Cannot stat {}", path.display())),
    };
    if now()?.as_deref() == Some(old) && write_if(path, new, || Ok(now()?.as_deref() == Some(old)))?
    {
        return Ok(true);
    }
    Ok(now()?.as_deref() == Some(new))
}

/// `err`, preceded by the paths in `done` when there are any, for a failure after some files were written
pub fn after(err: anyhow::Error, done: &[String]) -> anyhow::Error {
    if done.is_empty() {
        err
    } else {
        err.context(format!("Stopped after writing {}", done.join(", ")))
    }
}

/// Whether `path` is named like the temporary file of a [`write()`], which its process renames or removes soon
pub fn temporary(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_prefix('.')
        .and_then(|name| name.strip_suffix(".tmp")?.rsplit_once('.'))
        .is_some_and(|(_, pid)| pid.parse::<u32>().is_ok())
}

// a new file next to `path` under the first free temporary name, readable by its owner alone when `mode` replaces
// its bits later and with the bits of any new file otherwise
fn create(path: &Path, mode: Option<u32>) -> anyhow::Result<(PathBuf, File)> {
    let name = path
        .file_name()
        .with_context(|| format!("{} has no file name", path.display()))?
        .to_string_lossy();
    let pid = std::process::id();
    for attempt in 0..ATTEMPTS {
        let tmp = path.with_file_name(match attempt {
            0 => format!(".{name}.{pid}.tmp"),
            n => format!(".{name}.{pid}.{n}.tmp"),
        });
        let opened = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(if mode.is_some() { 0o600 } else { 0o666 })
            .open(&tmp);
        match opened {
            Ok(file) => return Ok((tmp, file)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(err).with_context(|| format!("Cannot create {}", tmp.display()));
            }
        }
    }
    bail!(
        "Cannot create a temporary file next to {}, {ATTEMPTS} names are taken",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

    use anyhow::anyhow;
    use tempfile::TempDir;

    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn replaces_by_rename_and_keeps_the_mode() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "old\n").unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o640)).unwrap();
        let inode = fs::metadata(&path).unwrap().ino();
        write(&path, b"new\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
        let meta = fs::metadata(&path).unwrap();
        assert_eq!(meta.permissions().mode() & 0o7777, 0o640);
        assert_ne!(meta.ino(), inode);
        assert_eq!(names(dir.path()), ["a.md"]);
    }

    #[test]
    fn an_edit_during_the_write_is_kept() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "old\n").unwrap();
        let compare = || Ok(fs::read(&path)? == b"old\n");
        let written = write_if(&path, b"new\n", || {
            // the new content is complete before the comparison
            let tmp = dir.path().join(format!(".a.md.{}.tmp", std::process::id()));
            assert_eq!(fs::read_to_string(tmp).unwrap(), "new\n");
            fs::write(&path, "edit\n")?;
            compare()
        });
        assert!(!written.unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "edit\n");
        assert_eq!(names(dir.path()), ["a.md"]);
        fs::write(&path, "old\n").unwrap();
        assert!(write_if(&path, b"new\n", compare).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
    }

    #[test]
    fn a_new_file_gets_the_mode_of_any_new_file() {
        let dir = TempDir::new().unwrap();
        let plain = dir.path().join("plain.md");
        fs::write(&plain, "x\n").unwrap();
        let path = dir.path().join("a.md");
        write(&path, b"new\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode(),
            fs::metadata(&plain).unwrap().permissions().mode()
        );
    }

    #[test]
    fn takes_another_name_when_the_temporary_one_exists() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("a.md");
        fs::write(&path, "old\n").unwrap();
        let taken = dir.path().join(format!(".a.md.{}.tmp", std::process::id()));
        fs::write(&taken, "someone else's\n").unwrap();
        write(&path, b"new\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
        assert_eq!(fs::read_to_string(&taken).unwrap(), "someone else's\n");
        assert_eq!(names(dir.path()).len(), 2);
    }

    #[test]
    fn refuses_a_symbolic_link() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("target.md");
        fs::write(&target, "old\n").unwrap();
        let link = dir.path().join("link.md");
        symlink("target.md", &link).unwrap();
        let err = format!("{:#}", write(&link, b"new\n").unwrap_err());
        assert_eq!(err, format!("{} is a symbolic link", link.display()));
        assert_eq!(fs::read_to_string(&target).unwrap(), "old\n");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    }

    #[test]
    fn removes_the_temporary_file_on_failure() {
        let dir = TempDir::new().unwrap();
        // a directory with a file in it, which no file can be renamed over
        let path = dir.path().join("a.md");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inner"), "x\n").unwrap();
        let err = format!("{:#}", write(&path, b"new\n").unwrap_err());
        assert!(
            err.starts_with(&format!("Cannot write {}: ", path.display())),
            "{err}"
        );
        assert_eq!(names(dir.path()), ["a.md"]);
    }

    #[test]
    fn after_names_what_was_written() {
        let err = after(anyhow!("Cannot write c.md"), &[]);
        assert_eq!(format!("{err:#}"), "Cannot write c.md");
        let done = ["a.md".to_owned(), "b.md".to_owned()];
        let err = after(anyhow!("Cannot write c.md"), &done);
        assert_eq!(
            format!("{err:#}"),
            "Stopped after writing a.md, b.md: Cannot write c.md"
        );
    }
}
