//! Entries of a wiki and the check of a whole snapshot

pub mod filter;
pub mod frontmatter;
pub mod spelling;
mod validate;

use std::collections::{HashMap, HashSet};

use anyhow::Context;
use pulldown_cmark::Options;

use crate::config::Config;
use crate::problem::Problem;
use crate::snapshot::Snapshot;
use frontmatter::Value;
use spelling::Spelling;
use validate::Layout;
pub(crate) use validate::{links, valid_date};

/// The statuses that searches and listings hide unless asked for
pub(crate) const HIDDEN: [&str; 2] = ["stale", "superseded"];

/// Markdown as GitHub reads it
pub(crate) const GFM: Options = Options::ENABLE_TABLES
    .union(Options::ENABLE_FOOTNOTES)
    .union(Options::ENABLE_STRIKETHROUGH)
    .union(Options::ENABLE_TASKLISTS)
    .union(Options::ENABLE_GFM);

/// The frontmatter of one entry and where its path puts it
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub title: String,
    pub kind: String,
    /// The directory below `projects/` or `ideas/`, `None` in `global/` and at the root
    pub project: Option<String>,
    /// Whether the entry lives below `ideas/`
    pub idea: bool,
    /// The path below `projects/<project>/` of the component directory, `None` for project level entries
    pub component: Option<String>,
    pub tags: Vec<String>,
    pub authors: Vec<String>,
    pub created: String,
    pub updated: String,
    pub status: Option<String>,
}

impl Entry {
    /// The status when it is one of [`HIDDEN`]
    pub(crate) fn hidden(&self) -> Option<&str> {
        let status = self.status.as_deref();
        status.filter(|status| HIDDEN.contains(status))
    }
}

/// The result of [`check`]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checked {
    /// The entries without a problem, in path order
    pub entries: Vec<Entry>,
    pub problems: Vec<Problem>,
}

/// Checks every entry of `snapshot`, one entry after another in path order, then the names of ideas
pub fn check(snapshot: &Snapshot, cfg: &Config) -> anyhow::Result<Checked> {
    let spelling = Spelling::new(&cfg.prose)?;
    let paths: Vec<&str> = snapshot.paths().collect();
    each(&paths, |path, known, problems| {
        let bytes = snapshot
            .bytes(path)
            .with_context(|| format!("The snapshot lists {path} without its bytes"))?;
        Ok(validate::validate(
            path, bytes, known, cfg, &spelling, problems,
        ))
    })
}

// checks each of `paths` in the given order through `one`, which validates a path and learns from `known` whether
// another path is among them, then the names of ideas
fn each(
    paths: &[&str],
    mut one: impl FnMut(
        &str,
        &mut dyn FnMut(&str) -> bool,
        &mut Vec<Problem>,
    ) -> anyhow::Result<Option<Entry>>,
) -> anyhow::Result<Checked> {
    // every file is a link target, whether it passes or not
    let known: HashSet<&str> = paths.iter().copied().collect();
    let mut checked = Checked::default();
    for &path in paths {
        let mut held = |target: &str| known.contains(target);
        if let Some(entry) = one(path, &mut held, &mut checked.problems)? {
            checked.entries.push(entry);
        }
    }
    checked.problems.extend(validate::name_clashes(paths));
    Ok(checked)
}

/// [`check`] of one tree after another, which validates a file again only when its blob changed or a path it looks
/// for appeared or went away
pub struct Checker<'a> {
    cfg: &'a Config,
    spelling: Spelling,
    /// The last validation of each path of the last tree
    seen: HashMap<String, Seen>,
}

// the validation of one blob at one path
struct Seen {
    blob: String,
    /// The paths the validation asked for, each with whether the tree held it
    asked: Vec<(String, bool)>,
    problems: Vec<Problem>,
}

impl<'a> Checker<'a> {
    pub fn new(cfg: &'a Config) -> anyhow::Result<Checker<'a>> {
        Ok(Checker {
            cfg,
            spelling: Spelling::new(&cfg.prose)?,
            seen: HashMap::new(),
        })
    }

    /// The problems [`check`] finds in the snapshot whose files are `blobs`, pairs of a path and a blob id, where
    /// `read` gives the bytes of a blob
    pub fn check(
        &mut self,
        blobs: &[(&str, &str)],
        mut read: impl FnMut(&str) -> anyhow::Result<Vec<u8>>,
    ) -> anyhow::Result<Vec<Problem>> {
        let by_path: HashMap<&str, &str> = blobs.iter().copied().collect();
        let mut paths: Vec<&str> = by_path.keys().copied().collect();
        paths.sort_unstable();
        let Checker {
            cfg,
            spelling,
            seen,
        } = self;
        let checked = each(&paths, |path, known, problems| {
            let blob = by_path[path];
            let current = seen.get(path).is_some_and(|old| {
                old.blob == blob
                    && old
                        .asked
                        .iter()
                        .all(|(target, held)| known(target) == *held)
            });
            if !current {
                let bytes = read(blob)?;
                let (mut asked, mut found) = (Vec::new(), Vec::new());
                let mut record = |target: &str| {
                    let held = known(target);
                    asked.push((target.to_owned(), held));
                    held
                };
                validate::validate(path, &bytes, &mut record, cfg, spelling, &mut found);
                let seen_now = Seen {
                    blob: blob.to_owned(),
                    asked,
                    problems: found,
                };
                seen.insert(path.to_owned(), seen_now);
            }
            problems.extend(seen[path].problems.iter().cloned());
            // the caller wants the problems alone
            Ok(None)
        })?;
        seen.retain(|path, _| by_path.contains_key(path.as_str()));
        Ok(checked.problems)
    }
}

/// Reads the frontmatter of the entry at `path` alone and returns it with the 0-based line where the body starts
///
/// The fields are read as [`check`] reads them, without the body, link and spelling rules. The result is
/// `None` when the frontmatter is missing or unterminated, or when a field an [`Entry`] holds is missing or has the
/// wrong shape: an empty or missing title, kind, created or updated, a kind outside the schema, and tags or authors
/// that are not a non-empty list of strings. Every other problem, such as a tag outside the pattern, an invalid date
/// or an unknown status, which leaves `status` at `None`, is left to [`check`] to report.
pub fn metadata(path: &str, text: &str, cfg: &Config) -> Option<(Entry, usize)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut left_to_check = Vec::new();
    let (fm, body) = frontmatter::parse(path, &lines, &mut left_to_check)?;
    let entry = validate::read_fields(path, &fm, cfg, &Layout::of(path, cfg), &mut left_to_check)?;
    Some((entry, body))
}

/// The directory below `projects/` or `ideas/` that holds the entry at `path`
pub(crate) fn project_of(path: &str) -> Option<&str> {
    let (top, rest) = path.split_once('/')?;
    let (project, _) = rest.split_once('/')?;
    matches!(top, "projects" | "ideas").then_some(project)
}

/// Every entry of `snapshot` in path order, as far as its frontmatter reads
///
/// An entry whose frontmatter does not read as [`metadata`] needs it, which `check` reports, still takes its place,
/// with the fields that were read and empty strings for the others.
pub fn entries(snapshot: &Snapshot, cfg: &Config) -> anyhow::Result<Vec<Entry>> {
    snapshot
        .paths()
        .map(|path| {
            let bytes = snapshot
                .bytes(path)
                .with_context(|| format!("The snapshot lists {path} without its bytes"))?;
            let text = String::from_utf8_lossy(bytes);
            let whole = metadata(path, &text, cfg).map(|(entry, _)| entry);
            Ok(whole.unwrap_or_else(|| partial(path, &text, cfg)))
        })
        .collect()
}

fn partial(path: &str, text: &str, cfg: &Config) -> Entry {
    let lines: Vec<&str> = text.split('\n').collect();
    let fm = frontmatter::parse(path, &lines, &mut Vec::new())
        .map(|(fm, _)| fm)
        .unwrap_or_default();
    let scalar = |key| match fm.get(key) {
        Some(Value::Scalar(Some(value))) => value.clone(),
        _ => String::new(),
    };
    let tags = match fm.get("tags") {
        Some(Value::List(items)) => items.iter().flatten().cloned().collect(),
        _ => Vec::new(),
    };
    let layout = Layout::of(path, cfg);
    Entry {
        path: path.to_owned(),
        title: scalar("title"),
        kind: scalar("kind"),
        project: project_of(path).map(str::to_owned),
        idea: layout.idea(),
        component: layout.component(),
        tags,
        authors: Vec::new(),
        created: scalar("created"),
        updated: scalar("updated"),
        status: Some(scalar("status")).filter(|status| !status.is_empty()),
    }
}

/// The characters of [`is_space`] as the inside of a regex class
pub(crate) const SPACE_CLASS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

/// Whitespace of the entry and message rules, Unicode White_Space without U+0085 and with U+FEFF
pub(crate) fn is_space(c: char) -> bool {
    c == '\u{feff}' || (c.is_whitespace() && c != '\u{85}')
}

/// `s` without [`is_space`] at either end
pub(crate) fn trim(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `s` without [`is_space`] at the end
pub(crate) fn trim_end(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn config() -> Config {
        Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki")).unwrap()
    }

    fn valid(project: &str, body: &str) -> String {
        format!(
            "---\ntitle: T\nkind: fact\nproject: {project}\ntags: [t]\nauthors:\n  - Test Author\ncreated: 2026-01-02\nupdated: 2026-01-02\n---\n\n{body}\n"
        )
    }

    #[test]
    fn checker_matches_check_and_reads_only_what_changed() {
        let cfg = config();
        let dir = tempfile::TempDir::new().unwrap();
        let write = |path: &str, text: &str| {
            let path = dir.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let mut checker = Checker::new(&cfg).unwrap();
        // checks the worktree and returns the files that were read, with the problems
        let mut run = || {
            let snapshot = Snapshot::from_worktree(dir.path(), &cfg).unwrap();
            // the path and the text stand for the blob id, so that each read names its path
            let id = |path| {
                format!(
                    "{path}\0{}",
                    String::from_utf8_lossy(snapshot.bytes(path).unwrap())
                )
            };
            let ids: Vec<(&str, String)> = snapshot.paths().map(|path| (path, id(path))).collect();
            let blobs: Vec<(&str, &str)> =
                ids.iter().map(|(path, id)| (*path, id.as_str())).collect();
            let mut read = Vec::new();
            let found = checker.check(&blobs, |blob| {
                let (path, text) = blob.split_once('\0').unwrap();
                read.push(path.to_owned());
                Ok(text.as_bytes().to_vec())
            });
            let found = found.unwrap();
            assert_eq!(found, check(&snapshot, &cfg).unwrap().problems);
            read.sort();
            (
                read,
                found.iter().map(Problem::to_string).collect::<Vec<_>>(),
            )
        };
        let (link, target) = ("global/a.md", "global/b.md");
        let (card, part) = ("projects/alpha/tool/readme.md", "projects/alpha/tool/x.md");
        write(link, &valid("null", "[b](b.md)"));
        write(part, &valid("alpha", "x"));
        let (read, found) = run();
        assert_eq!(
            (read, found.len()),
            (vec![link.to_owned(), part.to_owned()], 2)
        );
        // the link target and the card appear, so the files that look for them are read again
        write(target, &valid("null", "x"));
        write(card, &valid("alpha", "x"));
        let all = [link, target, card, part].map(str::to_owned).to_vec();
        assert_eq!(run(), (all, vec![]));
        write(target, &valid("null", "y"));
        assert_eq!(run(), (vec![target.to_owned()], vec![]));
        assert_eq!(run(), (vec![], vec![]));
        std::fs::remove_file(dir.path().join(target)).unwrap();
        let (read, found) = run();
        assert_eq!((read, found.len()), (vec![link.to_owned()], 1));
    }
}
