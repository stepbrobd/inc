//! The entries of a worktree or a commit, and the paths of a wiki

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, anyhow, bail};

use crate::config::Config;
use crate::exit::Usage;
use crate::git::{Git, Run};

// mode of a symbolic link in a tree
const SYMLINK: &str = "120000";

/// The generated index at the root, which no snapshot holds
pub const INDEX: &str = "index.md";

/// The entries of a wiki, a map from repository path to bytes
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    files: BTreeMap<String, Vec<u8>>,
}

/// Size and modification time of a worktree file
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stat {
    pub path: String,
    pub size: u64,
    pub mtime_ns: u128,
}

impl Snapshot {
    /// Every markdown file below `root`, tracked or not, outside the skipped directories and without the root index
    ///
    /// Symbolic links are left out and never followed. A name outside the skipped directories that is not UTF-8 is an
    /// error.
    pub fn from_worktree(root: &Path, cfg: &Config) -> anyhow::Result<Snapshot> {
        let mut files = BTreeMap::new();
        for path in walk(root, cfg)? {
            if let Some(bytes) = read(root, &path)? {
                files.insert(path, bytes);
            }
        }
        Ok(Snapshot { files })
    }

    /// The markdown files of `tree` that [`Snapshot::from_worktree`] would hold for its checkout
    ///
    /// The blobs come from one `git cat-file --batch`. Symbolic links are left out. A path outside the skipped
    /// directories that is not UTF-8 is an error, as is a missing object.
    pub fn from_tree(git: &Git, tree: &str, cfg: &Config) -> anyhow::Result<Snapshot> {
        let listing = git.ok_bytes(
            &["ls-tree", "-r", "-z", "--full-tree", tree],
            Run::default(),
        )?;
        let mut objects = git.objects()?;
        let mut files = BTreeMap::new();
        for record in listing.split(|&b| b == 0).filter(|r| !r.is_empty()) {
            let Some((meta, path)) = split_once(record, b'\t') else {
                bail!(
                    "Unexpected line from git ls-tree {tree}: {:?}",
                    String::from_utf8_lossy(record)
                );
            };
            // nothing below a skipped directory is decoded, as the worktree walk never lists it
            if in_skipped_dir(path, cfg) {
                continue;
            }
            let path = std::str::from_utf8(path)
                .map_err(|_| anyhow!("Path {} is not UTF-8", String::from_utf8_lossy(path)))?;
            let meta = String::from_utf8_lossy(meta);
            let [mode, kind, oid] = meta.split(' ').collect::<Vec<_>>()[..] else {
                bail!("Unexpected entry from git ls-tree {tree} for {path}: {meta:?}");
            };
            if kind == "blob" && mode != SYMLINK && wanted(path, cfg) {
                let (_, bytes) = objects
                    .read(oid)?
                    .with_context(|| format!("Object {oid} of {path} is missing"))?;
                files.insert(path.to_owned(), bytes);
            }
        }
        Ok(Snapshot { files })
    }

    /// The snapshot of `commit`, whose tree differs from this one in `files` alone
    pub fn at(
        &self,
        git: &Git,
        commit: &str,
        files: &[String],
        cfg: &Config,
    ) -> anyhow::Result<Snapshot> {
        let mut objects = git.objects()?;
        let mut at = self.clone();
        for path in files.iter().filter(|path| wanted(path, cfg)) {
            match objects.read(&format!("{commit}:{path}"))? {
                Some((kind, bytes)) if kind == "blob" => at.files.insert(path.clone(), bytes),
                _ => at.files.remove(path),
            };
        }
        Ok(at)
    }

    /// Paths in byte order
    pub fn paths(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    pub fn bytes(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }
}

/// Size and modification time of every file [`Snapshot::from_worktree`] would read, in path order
pub fn stat_worktree(root: &Path, cfg: &Config) -> anyhow::Result<Vec<Stat>> {
    walk(root, cfg)?
        .into_iter()
        .filter_map(|path| stat(root, path).transpose())
        .collect()
}

// `None` for a file that another session removed since the walk
fn read(root: &Path, path: &str) -> anyhow::Result<Option<Vec<u8>>> {
    let abs = root.join(path);
    match fs::read(&abs) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("Cannot read {}", abs.display())),
    }
}

// the same
fn stat(root: &Path, path: String) -> anyhow::Result<Option<Stat>> {
    let abs = root.join(&path);
    let meta = match fs::symlink_metadata(&abs) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err).with_context(|| format!("Cannot stat {}", abs.display())),
    };
    let mtime = meta
        .modified()
        .with_context(|| format!("Cannot read the modification time of {}", abs.display()))?
        .duration_since(UNIX_EPOCH)
        .with_context(|| format!("{} was modified before 1970", abs.display()))?;
    Ok(Some(Stat {
        path,
        size: meta.len(),
        mtime_ns: mtime.as_nanos(),
    }))
}

/// Whether a file at repository path `path` belongs to a snapshot, for the worktree and for trees alike
pub(crate) fn wanted(path: &str, cfg: &Config) -> bool {
    path != INDEX && path.ends_with(".md") && !in_skipped_dir(path.as_bytes(), cfg)
}

// whether a directory above `path` has a skipped name, at any depth
fn in_skipped_dir(path: &[u8], cfg: &Config) -> bool {
    match path.iter().rposition(|&b| b == b'/') {
        Some(end) => path[..end]
            .split(|&b| b == b'/')
            .any(|dir| skipped(dir, cfg)),
        None => false,
    }
}

fn skipped(dir: &[u8], cfg: &Config) -> bool {
    cfg.schema
        .skip_dirs
        .iter()
        .any(|skip| skip.as_bytes() == dir)
}

// the wanted files below `root` in path order, without following symbolic links
fn walk(root: &Path, cfg: &Config) -> anyhow::Result<Vec<String>> {
    let mut paths = Vec::new();
    visit(root, "", cfg, &mut paths)?;
    paths.sort();
    Ok(paths)
}

fn visit(root: &Path, rel: &str, cfg: &Config, paths: &mut Vec<String>) -> anyhow::Result<()> {
    let dir = if rel.is_empty() {
        root.to_path_buf()
    } else {
        root.join(rel)
    };
    let entries = match fs::read_dir(&dir) {
        // removed since its parent was listed
        Err(err) if err.kind() == ErrorKind::NotFound && !rel.is_empty() => return Ok(()),
        entries => entries.with_context(|| format!("Cannot list {}", dir.display()))?,
    };
    for entry in entries {
        let entry = entry.with_context(|| format!("Cannot list {}", dir.display()))?;
        let path = child(rel, &entry.file_name())?;
        // the type of the entry itself, a link is neither a file nor a directory here
        let kind = entry
            .file_type()
            .with_context(|| format!("Cannot stat {}", entry.path().display()))?;
        if kind.is_dir() {
            if !skipped(entry.file_name().as_bytes(), cfg) {
                visit(root, &path, cfg, paths)?;
            }
        } else if kind.is_file() && wanted(&path, cfg) {
            paths.push(path);
        }
    }
    Ok(())
}

// the path of `name` below `parent`, an error that names it when it is not UTF-8
fn child(parent: &str, name: &OsStr) -> anyhow::Result<String> {
    let join = |name: &str| {
        if parent.is_empty() {
            name.to_owned()
        } else {
            format!("{parent}/{name}")
        }
    };
    match name.to_str() {
        Some(name) => Ok(join(name)),
        None => bail!("Path {} is not UTF-8", join(&name.to_string_lossy())),
    }
}

fn split_once(bytes: &[u8], at: u8) -> Option<(&[u8], &[u8])> {
    let i = bytes.iter().position(|&b| b == at)?;
    Some((&bytes[..i], &bytes[i + 1..]))
}

/// The repository path that `arg` names, empty for the root, whether something is there or not
///
/// A relative `arg` is taken from the working directory `cwd` when that is inside `root`, else from `root`. The links
/// on the way are followed, and one at the end names itself. What comes after the last directory that exists is taken
/// as written. An empty `arg` and one outside `root` are [`Usage`] errors.
pub fn resolve(root: &Path, cwd: &Path, arg: &str) -> anyhow::Result<String> {
    if arg.is_empty() {
        return Err(Usage("An empty path names no file".to_owned()).into());
    }
    let real = |dir: &Path| {
        fs::canonicalize(dir).with_context(|| format!("Cannot resolve {}", dir.display()))
    };
    let (root, cwd) = (real(root)?, real(cwd)?);
    let path = if cwd.starts_with(&root) { &cwd } else { &root }.join(arg);
    let parts: Vec<Component> = path.components().collect();
    let mut at = parts.len();
    let mut meta = fs::symlink_metadata(&path);
    // ends at the directory of the file system's root at the latest
    let mut abs = loop {
        let start: PathBuf = parts[..at].iter().collect();
        match meta {
            Ok(meta) if meta.is_dir() => break real(&start)?,
            Err(err) if !missing(&err) => {
                return Err(err).with_context(|| format!("Cannot stat {}", start.display()));
            }
            _ => {}
        }
        at -= 1;
        meta = fs::metadata(parts[..at].iter().collect::<PathBuf>());
    };
    for part in &parts[at..] {
        if *part == Component::ParentDir {
            abs.pop();
        } else {
            abs.push(part);
        }
    }
    let shown = path.display();
    let Ok(rel) = abs.strip_prefix(&root) else {
        return Err(Usage(format!("{shown} is outside the root")).into());
    };
    let rel = rel.to_str();
    Ok(rel
        .with_context(|| format!("{shown} is not UTF-8"))?
        .to_owned())
}

/// [`resolve`] for a command that only reads, which looks in `root` when `cwd` has nothing at `arg`
pub(crate) fn resolve_to_read(root: &Path, cwd: &Path, arg: &str) -> anyhow::Result<String> {
    let path = resolve(root, cwd, arg)?;
    let in_root = resolve(root, root, arg).ok();
    let there = |path: &String| fs::symlink_metadata(root.join(path)).is_ok();
    Ok(match in_root.filter(there) {
        Some(in_root) if !there(&path) => in_root,
        _ => path,
    })
}

/// [`resolve`] for a command that writes, which refuses an `arg` that names another file in `cwd`, as in a second
/// checkout
pub(crate) fn resolve_to_write(root: &Path, cwd: &Path, arg: &str) -> anyhow::Result<String> {
    let path = resolve(root, cwd, arg)?;
    let real = |path: PathBuf| fs::canonicalize(path).ok();
    let here = real(cwd.join(arg));
    if here.is_some() && here != real(root.join(&path)) {
        let msg =
            format!("{arg} is another file here than in the wiki, pass --root or a whole path");
        return Err(Usage(msg).into());
    }
    Ok(path)
}

/// The error of an argument that [`resolve`] took for `path`, where no entry is
pub(crate) fn no_entry(root: &Path, path: &str) -> anyhow::Error {
    Usage(format!("{} names no entry", root.join(path).display())).into()
}

/// Whether `err` says that a path does not exist, a path below a file included
pub(crate) fn missing(err: &io::Error) -> bool {
    matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use tempfile::TempDir;

    use super::*;

    #[test]
    fn a_path_is_resolved_through_links_and_past_what_is_missing() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("projects/alpha")).unwrap();
        fs::write(root.join("readme.md"), "").unwrap();
        fs::write(root.join("projects/alpha/new.md"), "").unwrap();
        symlink("readme.md", root.join("link.md")).unwrap();
        symlink("projects", root.join("linked")).unwrap();
        // the root as the caller may write it, through a symbolic link on darwin
        for (path, want) in [
            ("projects", "projects"),
            (".", ""),
            ("link.md", "link.md"),
            ("linked", "linked"),
            ("linked/", "projects"),
            ("linked/alpha/new.md", "projects/alpha/new.md"),
            ("linked/gone/x.md", "projects/gone/x.md"),
            ("gone/deep/../x.md", "gone/x.md"),
            ("readme.md/x.md", "readme.md/x.md"),
        ] {
            assert_eq!(resolve(root, root, path).unwrap(), want, "{path}");
            let whole = root.join(path);
            let whole = resolve(root, Path::new("/"), whole.to_str().unwrap());
            assert_eq!(whole.unwrap(), want, "{path}");
        }
        for bad in ["..", "../x.md", "gone/../../x.md", ""] {
            let err = resolve(root, root, bad).unwrap_err();
            assert!(err.is::<Usage>(), "{bad}: {err:#}");
        }
    }
}
