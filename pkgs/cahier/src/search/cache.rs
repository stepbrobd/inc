//! The search index on disk, brought up to date with the worktree on every open

use std::collections::BTreeMap;
use std::fs::{self, DirBuilder};
use std::io::ErrorKind;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use tantivy::directory::error::LockError;
use tantivy::directory::{Directory, DirectoryLock, Lock, MmapDirectory};
use tantivy::merge_policy::LogMergePolicy;
use tantivy::{Index, IndexWriter, ReloadPolicy, Term};

use super::{Opened, SearchIndex, analyzer, schema};
use crate::config::Config;
use crate::snapshot::stat_worktree;

// to be raised with every change to the fields, the analyzers or the documents
const SCHEMA: u32 = 3;

// a directory of its own, so that a rebuild can delete it without the lock file next to it
const INDEX: &str = "index";
const LOCK: &str = "update.lock";

const POLL: Duration = Duration::from_millis(20);

// memory of the one indexing thread, enough for a whole wiki in one segment
const WRITER_BYTES: usize = 100_000_000;

// segments below this many documents merge with each other, and not with the one of the first build
const SMALL_SEGMENT: u32 = 1000;

/// What the index holds, stored as the payload of the commit it describes
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub files: BTreeMap<String, FileMark>,
}

/// The state of a file when it was indexed
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileMark {
    pub size: u64,
    pub mtime_ns: u128,
    pub hash: u64,
}

/// The index in `dir`, updated first when the worktree at `root` differs from its manifest
///
/// Only an update takes the lock. A manifest of another version, or an index that cannot be read or updated, is
/// deleted and built again.
pub(super) fn open(
    dir: &Path,
    root: &Path,
    cfg: &Config,
    wait: Duration,
) -> anyhow::Result<Opened> {
    let unwritable = || {
        format!(
            "Cannot write the search cache in {}, set XDG_CACHE_HOME to a writable directory",
            dir.display()
        )
    };
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .with_context(unwritable)?;
    let version = version(cfg);
    if let Some((index, manifest)) = last_commit(dir, &version) {
        let changes = Changes::since(&manifest, root, cfg)?;
        if changes.manifest == manifest
            && let Ok(index) = searchable(index)
        {
            return Ok(changes.opened(index));
        }
    }
    let Some(_lock) = lock(dir, wait).with_context(unwritable)? else {
        let Some((index, _)) = last_commit(dir, &version) else {
            bail!("Another process is building the search index, try again");
        };
        return Ok(Opened {
            index: searchable(index)?,
            warnings: vec!["search index update skipped, another process holds it".to_owned()],
        });
    };
    // read again, since the process that held the lock may have done the work
    if let Some((index, manifest)) = last_commit(dir, &version) {
        let changes = Changes::since(&manifest, root, cfg)?;
        if (changes.manifest == manifest || apply(&index, &changes, cfg).is_ok())
            && let Ok(index) = searchable(index)
        {
            return Ok(changes.opened(index));
        }
    }
    let empty = Manifest {
        version,
        files: BTreeMap::new(),
    };
    let changes = Changes::since(&empty, root, cfg)?;
    let index = rebuild(&dir.join(INDEX), &changes, cfg).with_context(unwritable)?;
    Ok(changes.opened(index))
}

// all that shapes the documents of an unchanged file
fn version(cfg: &Config) -> String {
    let package = env!("CARGO_PKG_VERSION");
    format!("{package}-{SCHEMA}-{}", cfg.search.section_bytes)
}

// the index of the last commit and its manifest, `None` when there is none to use, which leads to a rebuild
//
// a commit that lands before a searcher is made leaves the manifest older than the documents, never newer
fn last_commit(dir: &Path, version: &str) -> Option<(Index, Manifest)> {
    let index = Index::open_in_dir(dir.join(INDEX)).ok()?;
    let payload = index.load_metas().ok()?.payload?;
    let manifest: Manifest = serde_json::from_str(&payload).ok()?;
    (manifest.version == version).then_some((index, manifest))
}

/// What to do to an index to bring it from one manifest to the worktree
struct Changes {
    /// The manifest once done
    manifest: Manifest,
    /// Entries whose documents go
    stale: Vec<String>,
    /// Path and text of the entries to add
    fresh: Vec<(String, String)>,
    warnings: Vec<String>,
}

impl Changes {
    /// Reads the files below `root` whose size or time differs from `old`
    ///
    /// An entry that is not UTF-8 gets a warning and no place in the manifest, so that every call warns.
    fn since(old: &Manifest, root: &Path, cfg: &Config) -> anyhow::Result<Changes> {
        let mut files = BTreeMap::new();
        let (mut fresh, mut warnings) = (Vec::new(), Vec::new());
        for stat in stat_worktree(root, cfg)? {
            let known = old.files.get(&stat.path);
            if let Some(mark) = known
                && (mark.size, mark.mtime_ns) == (stat.size, stat.mtime_ns)
            {
                files.insert(stat.path, mark.clone());
                continue;
            }
            let path = root.join(&stat.path);
            let bytes = match fs::read(&path) {
                Ok(bytes) => bytes,
                // another session removed it since the listing
                Err(err) if err.kind() == ErrorKind::NotFound => continue,
                Err(err) => {
                    return Err(err).with_context(|| format!("Cannot read {}", path.display()));
                }
            };
            let hash = fnv1a(&bytes);
            if known.is_none_or(|mark| mark.hash != hash) {
                let Ok(text) = String::from_utf8(bytes) else {
                    warnings.push(format!(
                        "{}: not valid UTF-8, left out of the search",
                        stat.path
                    ));
                    continue;
                };
                fresh.push((stat.path.clone(), text));
            }
            let mark = FileMark {
                size: stat.size,
                mtime_ns: stat.mtime_ns,
                hash,
            };
            files.insert(stat.path, mark);
        }
        let stale = old
            .files
            .iter()
            .filter(|(path, mark)| files.get(*path).is_none_or(|new| new.hash != mark.hash))
            .map(|(path, _)| path.clone())
            .collect();
        Ok(Changes {
            manifest: Manifest {
                version: old.version.clone(),
                files,
            },
            stale,
            fresh,
            warnings,
        })
    }

    fn opened(self, index: SearchIndex) -> Opened {
        Opened {
            index,
            warnings: self.warnings,
        }
    }
}

// FNV-1a with 64 bits
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The lock an update of `dir` holds, or `None` when another process keeps it for longer than `wait`
///
/// It is one of tantivy's, next to the index rather than its own writer lock, which a rebuild deletes.
fn lock(dir: &Path, wait: Duration) -> anyhow::Result<Option<DirectoryLock>> {
    let directory = MmapDirectory::open(dir)?;
    let lock = Lock {
        filepath: LOCK.into(),
        is_blocking: false,
    };
    let start = Instant::now();
    loop {
        match directory.acquire_lock(&lock) {
            Ok(lock) => return Ok(Some(lock)),
            Err(LockError::LockBusy) if start.elapsed() < wait => thread::sleep(POLL),
            Err(LockError::LockBusy) => return Ok(None),
            Err(err) => return Err(err.into()),
        }
    }
}

fn searchable(index: Index) -> tantivy::Result<SearchIndex> {
    analyzer::register(&index);
    let reader = index
        .reader_builder()
        .reload_policy(ReloadPolicy::Manual)
        .try_into()?;
    Ok(SearchIndex {
        searcher: reader.searcher(),
        index,
        fields: schema::schema().1,
    })
}

// builds the index in `path` from nothing, under the lock
fn rebuild(path: &Path, changes: &Changes, cfg: &Config) -> anyhow::Result<SearchIndex> {
    match fs::remove_dir_all(path) {
        Err(err) if err.kind() != ErrorKind::NotFound => return Err(err.into()),
        _ => {}
    }
    fs::create_dir(path)?;
    let index = Index::create_in_dir(path, schema::schema().0)?;
    apply(&index, changes, cfg)?;
    Ok(searchable(index)?)
}

// brings the index to `changes` in one commit with its manifest, under the lock
fn apply(index: &Index, changes: &Changes, cfg: &Config) -> anyhow::Result<()> {
    analyzer::register(index);
    let fields = schema::schema().1;
    let mut writer: IndexWriter = index.writer_with_num_threads(1, WRITER_BYTES)?;
    let mut merges = LogMergePolicy::default();
    merges.set_min_layer_size(SMALL_SEGMENT);
    writer.set_merge_policy(Box::new(merges));
    for path in &changes.stale {
        writer.delete_term(Term::from_field_text(fields.path, path));
    }
    for (path, text) in &changes.fresh {
        for document in schema::documents(&fields, path, text, cfg.search.section_bytes) {
            writer.add_document(document)?;
        }
    }
    let mut commit = writer.prepare_commit()?;
    commit.set_payload(&serde_json::to_string(&changes.manifest)?);
    commit.commit()?;
    // a merge cut off by the end of the process would start over in the next one
    writer.wait_merging_threads()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    use tantivy::TantivyDocument;
    use tantivy::collector::DocSetCollector;
    use tantivy::query::QueryParser;
    use tantivy::schema::Value;
    use tempfile::TempDir;

    use super::*;
    use crate::search::SearchIndex;

    const WAIT: Duration = Duration::from_secs(10);

    fn config() -> Config {
        Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki")).unwrap()
    }

    struct Wiki {
        tmp: TempDir,
        cfg: Config,
    }

    impl Wiki {
        fn new() -> Wiki {
            let wiki = Wiki {
                tmp: TempDir::new().unwrap(),
                cfg: config(),
            };
            wiki.write("projects/alpha/one.md", entry("One", "walrus"));
            wiki.write("projects/alpha/two.md", entry("Two", "heron"));
            wiki
        }

        fn root(&self) -> PathBuf {
            self.tmp.path().join("wiki")
        }

        fn dir(&self) -> PathBuf {
            self.tmp.path().join("cache/id")
        }

        fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
            let path = self.root().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }

        fn open(&self) -> Opened {
            open(&self.dir(), &self.root(), &self.cfg, WAIT).unwrap()
        }

        // the entries that match `query` after an update without warnings
        fn find(&self, query: &str) -> Vec<String> {
            let opened = self.open();
            assert_eq!(opened.warnings, [""; 0]);
            matches(&opened.index, query)
        }
    }

    fn entry(title: &str, body: &str) -> String {
        format!(
            "---\ntitle: {title}\nkind: fact\nproject: alpha\ntags: [birds]\nauthors:\n  - Test Author\ncreated: 2026-01-01\nupdated: 2026-01-02\n---\n\n# Notes\n\n{body}\n"
        )
    }

    fn matches(index: &SearchIndex, query: &str) -> Vec<String> {
        let f = &index.fields;
        let fields = vec![f.title, f.tags_text, f.headings, f.body, f.ident];
        let query = QueryParser::for_index(&index.index, fields)
            .parse_query(query)
            .unwrap();
        let mut paths: Vec<String> = index
            .searcher
            .search(&query, &DocSetCollector)
            .unwrap()
            .into_iter()
            .map(|at| {
                let doc: TantivyDocument = index.searcher.doc(at).unwrap();
                doc.get_first(f.path).unwrap().as_str().unwrap().to_owned()
            })
            .collect();
        paths.sort();
        paths
    }

    const ONE: &str = "projects/alpha/one.md";
    const TWO: &str = "projects/alpha/two.md";

    #[test]
    fn damaged_cache_is_rebuilt() {
        let wiki = Wiki::new();
        wiki.open();
        let index = wiki.dir().join(INDEX);
        let damage: [(&str, &dyn Fn()); 3] = [
            ("meta", &|| fs::write(index.join("meta.json"), "{").unwrap()),
            ("index", &|| fs::remove_dir_all(&index).unwrap()),
            ("segments", &|| {
                for file in fs::read_dir(&index).unwrap() {
                    let path = file.unwrap().path();
                    if path.extension().is_some_and(|ext| ext != "json") {
                        File::create(path).unwrap();
                    }
                }
            }),
        ];
        for (what, damage) in damage {
            damage();
            assert_eq!(wiki.find("walrus"), [ONE], "{what}");
            // with an entry to update at the same time
            damage();
            wiki.write(TWO, entry("Two", what));
            assert_eq!(wiki.find(what), [TWO], "{what}");
            assert_eq!(wiki.find("walrus"), [ONE], "{what}");
        }
    }

    #[test]
    fn non_utf8_entry_skipped_with_warning() {
        let wiki = Wiki::new();
        wiki.open();
        wiki.write(ONE, b"walrus \xff\n");
        let before = wiki.open().index.index.load_metas().unwrap().opstamp;
        for _ in 0..2 {
            let opened = wiki.open();
            assert_eq!(
                opened.warnings,
                [format!("{ONE}: not valid UTF-8, left out of the search")]
            );
            assert_eq!(matches(&opened.index, "walrus"), [""; 0]);
            assert_eq!(matches(&opened.index, "heron"), [TWO]);
            assert_eq!(opened.index.index.load_metas().unwrap().opstamp, before);
        }
        wiki.write(ONE, entry("One", "walrus"));
        assert_eq!(wiki.find("walrus"), [ONE]);
    }

    #[test]
    fn concurrent_updates_both_succeed() {
        let wiki = Wiki::new();
        let both = |query: &str, want: &str| {
            std::thread::scope(|scope| {
                let sessions: Vec<_> = (0..4).map(|_| scope.spawn(|| wiki.find(query))).collect();
                for session in sessions {
                    assert_eq!(session.join().unwrap(), [want]);
                }
            });
        };
        // the first build, then edits, some of them with a cache to rebuild
        both("walrus", ONE);
        for round in 0..10 {
            let word = format!("word{round}");
            wiki.write(TWO, entry("Two", &word));
            if round % 3 == 0 {
                fs::write(wiki.dir().join(INDEX).join("meta.json"), "{").unwrap();
            }
            both(&word, TWO);
        }
    }

    #[test]
    fn busy_lock_searches_the_last_commit() {
        let wiki = Wiki::new();
        fs::create_dir_all(wiki.dir()).unwrap();
        let short = |wiki: &Wiki| {
            open(
                &wiki.dir(),
                &wiki.root(),
                &wiki.cfg,
                Duration::from_millis(20),
            )
        };
        // no commit to search yet
        let held = lock(&wiki.dir(), WAIT).unwrap().unwrap();
        assert!(short(&wiki).is_err());
        drop(held);
        wiki.open();
        let held = lock(&wiki.dir(), WAIT).unwrap().unwrap();
        // nothing changed, so nobody needs the lock
        assert_eq!(short(&wiki).unwrap().warnings, [""; 0]);
        wiki.write(ONE, entry("One", "pelican"));
        let opened = short(&wiki).unwrap();
        assert_eq!(
            opened.warnings,
            ["search index update skipped, another process holds it"]
        );
        assert_eq!(matches(&opened.index, "walrus"), [ONE]);
        drop(held);
        assert_eq!(wiki.find("pelican"), [ONE]);
    }

    #[test]
    fn every_change_is_found() {
        let mut wiki = Wiki::new();
        assert_eq!(wiki.find("walrus"), [ONE]);
        let mode = fs::metadata(wiki.dir()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        wiki.write(ONE, entry("One", "pelican"));
        fs::rename(wiki.root().join(TWO), wiki.root().join("new.md")).unwrap();
        assert_eq!(wiki.find("walrus"), [""; 0]);
        assert_eq!(wiki.find("pelican"), [ONE]);
        assert_eq!(wiki.find("heron"), ["new.md"]);
        // the size of a chunk shapes the documents, so another one builds a new index
        let left = wiki.dir().join(INDEX).join("left");
        fs::write(&left, "").unwrap();
        wiki.cfg.search.section_bytes += 1;
        assert_eq!(wiki.find("pelican"), [ONE]);
        assert!(!left.exists());
    }

    #[test]
    fn broken_frontmatter_stays_searchable() {
        let wiki = Wiki::new();
        let good = entry("Curlew", "walrus");
        // unterminated, missing and CRLF
        for (from, to) in [
            ("02\n---\n", "02\n"),
            ("---\ntitle", "title"),
            ("\n", "\r\n"),
        ] {
            wiki.write(ONE, good.replace(from, to));
            assert_eq!(wiki.find("curlew"), [ONE], "{from}");
            assert_eq!(wiki.find("project:alpha AND walrus"), [ONE], "{from}");
        }
    }
}
