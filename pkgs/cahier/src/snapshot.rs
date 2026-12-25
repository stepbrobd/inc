use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, anyhow, bail, ensure};

use crate::config::Config;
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
    /// Symbolic links are left out and never followed. A name outside the skipped directories that is not UTF-8 is an error.
    pub fn from_worktree(root: &Path, cfg: &Config) -> anyhow::Result<Snapshot> {
        let mut files = BTreeMap::new();
        for path in walk(root, cfg)? {
            let abs = root.join(&path);
            let bytes = fs::read(&abs).with_context(|| format!("Cannot read {}", abs.display()))?;
            files.insert(path, bytes);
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
        let mut blobs = Vec::new();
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
                blobs.push((path.to_owned(), oid.to_owned()));
            }
        }
        if blobs.is_empty() {
            return Ok(Snapshot::default());
        }
        let input: String = blobs.iter().map(|(_, oid)| format!("{oid}\n")).collect();
        let run = Run {
            input: Some(input.into_bytes()),
            ..Run::default()
        };
        let batch = git.ok_bytes(&["cat-file", "--batch", "--buffer"], run)?;
        Ok(Snapshot {
            files: parse_batch(&batch, blobs)?,
        })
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
    let entries = fs::read_dir(&dir).with_context(|| format!("Cannot list {}", dir.display()))?;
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

// the output of `git cat-file --batch` for `blobs`, read by the sizes it declares
fn parse_batch(
    mut data: &[u8],
    blobs: Vec<(String, String)>,
) -> anyhow::Result<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    for (path, oid) in blobs {
        let Some((header, rest)) = split_once(data, b'\n') else {
            bail!("git cat-file --batch ended before {oid} of {path}");
        };
        let header = String::from_utf8_lossy(header);
        let size = match header.split(' ').collect::<Vec<_>>()[..] {
            [id, "missing"] if id == oid => bail!("Object {oid} of {path} is missing"),
            [id, "blob", size] if id == oid => size.parse::<usize>().with_context(|| {
                format!("Unexpected size {size:?} from git cat-file for {path}")
            })?,
            _ => bail!("Unexpected header {header:?} from git cat-file for {oid} of {path}"),
        };
        ensure!(
            rest.len() > size && rest[size] == b'\n',
            "git cat-file --batch ended inside {oid} of {path}"
        );
        files.insert(path, rest[..size].to_vec());
        data = &rest[size + 1..];
    }
    ensure!(
        data.is_empty(),
        "git cat-file --batch printed more than the objects asked for"
    );
    Ok(files)
}

/// What a path given by a caller names below the root, as a repository path
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    /// A directory, empty for the root
    Dir(String),
    /// Anything else that exists, a symbolic link included
    File(String),
    /// Nothing in the worktree
    Missing(String),
}

/// Where `path`, absolute or relative to the working directory, lies below `root`, a canonical path, or `None`
/// outside it
///
/// A directory is resolved whole, anything else through its parent, so that a symbolic link names itself rather than
/// its target. For a path that does not exist, the part that does is resolved and the rest is taken as written. The
/// error is the message for the caller.
pub(crate) fn below(root: &Path, path: &Path) -> Result<Option<Target>, String> {
    let shown = path.display();
    let (dir, rest, kind): (PathBuf, PathBuf, fn(String) -> Target) =
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => (resolve(path, path)?, PathBuf::new(), Target::Dir),
            Ok(_) => {
                let name = path
                    .file_name()
                    .ok_or_else(|| format!("{shown} names no file"))?;
                let parent = path.parent().unwrap_or(Path::new(""));
                (resolve(parent, path)?, name.into(), Target::File)
            }
            Err(err) if missing(&err) => {
                let (dir, rest) = existing(path)?;
                (dir, rest, Target::Missing)
            }
            Err(err) => return Err(format!("Cannot stat {shown}: {err}")),
        };
    let mut abs = dir;
    for part in rest.components() {
        match part {
            Component::ParentDir => {
                abs.pop();
            }
            part => abs.push(part),
        }
    }
    let Ok(rel) = abs.strip_prefix(root) else {
        return Ok(None);
    };
    let rel = rel
        .to_str()
        .ok_or_else(|| format!("{shown} is not UTF-8"))?;
    Ok(Some(kind(rel.to_owned())))
}

/// Whether `err` says that a path does not exist, a path below a file included
pub(crate) fn missing(err: &io::Error) -> bool {
    matches!(err.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

// the canonical form of the directory `dir`, the working directory when empty, on the way to `path`
fn resolve(dir: &Path, path: &Path) -> Result<PathBuf, String> {
    let dir = if dir == Path::new("") {
        Path::new(".")
    } else {
        dir
    };
    fs::canonicalize(dir).map_err(|err| format!("Cannot resolve {}: {err}", path.display()))
}

// the longest start of the missing `path` that is a directory, in canonical form, and the rest of `path`
fn existing(path: &Path) -> Result<(PathBuf, PathBuf), String> {
    let parts: Vec<Component> = path.components().collect();
    for at in (0..parts.len()).rev() {
        let start: PathBuf = parts[..at].iter().collect();
        let dir = if at == 0 { Path::new(".") } else { &start };
        match fs::metadata(dir) {
            Ok(meta) if meta.is_dir() => {
                return Ok((resolve(dir, path)?, parts[at..].iter().collect()));
            }
            Ok(_) => {}
            Err(err) if missing(&err) => {}
            Err(err) => return Err(format!("Cannot stat {}: {err}", dir.display())),
        }
    }
    Err("An empty path names no file".to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    use tempfile::TempDir;

    use super::*;

    fn config() -> Config {
        Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki")).unwrap()
    }

    fn write(root: &Path, path: &str, text: &str) -> PathBuf {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    // a worktree with one file of each kind the walk keeps or leaves out
    fn worktree() -> TempDir {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        write(root, "readme.md", "# Fixture\n");
        write(root, "projects/alpha/new.md", "untracked\n");
        write(root, "projects/alpha/index.md", "not the root index\n");
        write(root, "tools/x.md", "skipped directory\n");
        write(root, "projects/alpha/tools/y.md", "skipped at any depth\n");
        write(root, "index.md", "generated\n");
        write(root, "notes.txt", "not markdown\n");
        symlink("readme.md", root.join("link.md")).unwrap();
        symlink("projects", root.join("linked")).unwrap();
        dir
    }

    const KEPT: [&str; 3] = [
        "projects/alpha/index.md",
        "projects/alpha/new.md",
        "readme.md",
    ];

    #[test]
    fn worktree_snapshot_skips_configured_dirs_and_index() {
        let dir = worktree();
        let snapshot = Snapshot::from_worktree(dir.path(), &config()).unwrap();
        assert_eq!(snapshot.paths().collect::<Vec<_>>(), KEPT);
        assert_eq!(
            snapshot.bytes("projects/alpha/new.md"),
            Some(&b"untracked\n"[..])
        );
        assert_eq!(snapshot.bytes("tools/x.md"), None);
        assert_eq!(snapshot.bytes(INDEX), None);
    }

    #[test]
    fn stat_worktree_lists_the_snapshot_paths() {
        let dir = worktree();
        let stats = stat_worktree(dir.path(), &config()).unwrap();
        assert_eq!(
            stats.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(),
            KEPT
        );
        for stat in &stats {
            let meta = fs::metadata(dir.path().join(&stat.path)).unwrap();
            let mtime = meta
                .modified()
                .unwrap()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap();
            assert_eq!(stat.size, meta.len(), "{}", stat.path);
            assert_eq!(stat.mtime_ns, mtime.as_nanos(), "{}", stat.path);
        }
    }

    #[test]
    fn stat_skips_a_file_removed_since_the_walk() {
        let dir = worktree();
        assert_eq!(stat(dir.path(), "gone.md".to_owned()).unwrap(), None);
    }

    #[test]
    fn filter_matches_the_walk() {
        let cfg = config();
        let cases = [
            ("readme.md", true),
            ("projects/alpha/index.md", true),
            ("toolsx/a.md", true),
            (".md", true),
            (INDEX, false),
            ("tools/x.md", false),
            ("projects/alpha/tools/y.md", false),
            (".git/x.md", false),
            ("node_modules/a/b.md", false),
            ("notes.txt", false),
            ("readme.md.txt", false),
        ];
        for (path, kept) in cases {
            assert_eq!(wanted(path, &cfg), kept, "{path}");
        }
    }

    #[test]
    fn below_names_what_the_worktree_lacks() {
        let dir = worktree();
        let root = fs::canonicalize(dir.path()).unwrap();
        // the root as the caller may write it, through a symbolic link on darwin
        let named = |path: &str| below(&root, &dir.path().join(path)).unwrap();
        let cases = [
            ("projects", Target::Dir("projects".to_owned())),
            ("", Target::Dir(String::new())),
            ("link.md", Target::File("link.md".to_owned())),
            (
                "linked/alpha/new.md",
                Target::File("projects/alpha/new.md".to_owned()),
            ),
            (
                "linked/gone/x.md",
                Target::Missing("projects/gone/x.md".to_owned()),
            ),
            ("gone/deep/../x.md", Target::Missing("gone/x.md".to_owned())),
            (
                "readme.md/x.md",
                Target::Missing("readme.md/x.md".to_owned()),
            ),
        ];
        for (path, target) in cases {
            assert_eq!(named(path), Some(target), "{path}");
        }
        for outside in ["..", "../x.md", "gone/../../x.md"] {
            assert_eq!(named(outside), None, "{outside}");
        }
        assert!(below(&root, Path::new("")).is_err());
    }

    #[test]
    fn non_utf8_name_is_an_error() {
        // tested without the file system because APFS refuses such names
        let err = format!(
            "{:#}",
            child("projects/alpha", OsStr::from_bytes(b"caf\xe9.md")).unwrap_err()
        );
        assert!(err.contains("projects/alpha/caf\u{fffd}.md"), "{err}");
        assert_eq!(
            child("projects", OsStr::new("alpha")).unwrap(),
            "projects/alpha"
        );
        assert_eq!(child("", OsStr::new("readme.md")).unwrap(), "readme.md");
    }
}
