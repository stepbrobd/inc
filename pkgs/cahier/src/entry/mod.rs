//! Entries of a wiki and the check of a whole snapshot

pub mod frontmatter;
pub mod spelling;
mod validate;

use std::collections::{HashMap, HashSet};

use anyhow::Context;

use crate::config::Config;
use crate::problem::Problem;
use crate::snapshot::Snapshot;
use spelling::Spelling;
use validate::Layout;
pub(crate) use validate::valid_date;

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
    /// Size of the file
    pub bytes: usize,
    /// Lines of the file, where a final newline ends the last line rather than starting another
    pub lines: usize,
}

/// The result of [`check`]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Checked {
    /// The entries without a problem, in the order of [`paths`]
    pub entries: Vec<Entry>,
    pub problems: Vec<Problem>,
}

/// Checks every entry of `snapshot`, one entry after another in the order of [`paths`], then the names of ideas
pub fn check(snapshot: &Snapshot, cfg: &Config) -> anyhow::Result<Checked> {
    let spelling = Spelling::new(&cfg.prose)?;
    each(&paths(snapshot), |path, known, problems| {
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
        sort_paths(&mut paths);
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

/// The paths of `snapshot` in the order [`check`] reports them, by UTF-16 code units
pub fn paths(snapshot: &Snapshot) -> Vec<&str> {
    let mut paths: Vec<&str> = snapshot.paths().collect();
    sort_paths(&mut paths);
    paths
}

/// Reads the frontmatter of the entry at `path` alone and returns it with the 0-based line where the body starts
///
/// The fields are read as [`check`] reads them, without the layout, body, link and spelling rules. The result is
/// `None` when the frontmatter is missing or unterminated, or when a field an [`Entry`] holds is missing or has the
/// wrong shape: an empty or missing title, kind, created or updated, a kind outside the schema, a project that is
/// missing or a list, and tags or authors that are not a non-empty list of strings. Every other problem, such as a
/// tag outside the pattern, an invalid date or an unknown status, which leaves `status` at `None`, is left to
/// [`check`] to report.
pub fn metadata(path: &str, text: &str, cfg: &Config) -> Option<(Entry, usize)> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut left_to_check = Vec::new();
    let (fm, body) = frontmatter::parse(path, &lines, &mut left_to_check)?;
    let fields = validate::read_fields(path, &fm, cfg, None, &mut left_to_check);
    let entry = fields.entry(path, &Layout::of(path, cfg), text)?;
    Some((entry, body))
}

/// Sorts by UTF-16 code units, which differs from byte order only between U+E000..U+FFFF and the supplementary planes
pub(crate) fn sort_paths(paths: &mut [&str]) {
    paths.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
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

    use regex::Regex;

    use super::*;

    fn config() -> Config {
        Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki")).unwrap()
    }

    const ENTRY: &str = "---\ntitle: Notes\nkind: plan\nproject: beta\ntags: [b, a, b]\nauthors:\n  - Test Author\ncreated: 2026-01-09\nupdated: 2026-01-02\nstatus: active\nextra: x\n---\n\n[broken](missing.md)\n";

    #[test]
    fn metadata_reads_fields_without_layout_rules() {
        // the location, the order of the dates, the duplicate tag, the unknown field and the link are left to check
        let (entry, body) =
            metadata("projects/alpha/pkgs/tool/notes.md", ENTRY, &config()).unwrap();
        assert_eq!(body, 12);
        assert_eq!(
            entry,
            Entry {
                path: "projects/alpha/pkgs/tool/notes.md".to_owned(),
                title: "Notes".to_owned(),
                kind: "plan".to_owned(),
                project: Some("beta".to_owned()),
                idea: false,
                component: Some("pkgs/tool".to_owned()),
                tags: vec!["b".to_owned(), "a".to_owned(), "b".to_owned()],
                authors: vec!["Test Author".to_owned()],
                created: "2026-01-09".to_owned(),
                updated: "2026-01-02".to_owned(),
                status: Some("active".to_owned()),
                bytes: ENTRY.len(),
                lines: 14,
            }
        );
        let (idea, _) = metadata("ideas/gamma/plans/notes.md", ENTRY, &config()).unwrap();
        assert!(idea.idea);
        assert_eq!(idea.component, None);
    }

    #[test]
    fn metadata_needs_the_fields_of_an_entry() {
        let cfg = config();
        for (from, to) in [
            ("title: Notes\n", ""),
            ("kind: plan", "kind: essay"),
            ("project: beta\n", ""),
            ("project: beta", "project: [beta]"),
            ("tags: [b, a, b]", "tags: b"),
            ("  - Test Author", "  - null"),
            ("created: 2026-01-09\n", ""),
            ("updated: 2026-01-02", "updated: \"\""),
            ("---\n", ""),
        ] {
            assert!(ENTRY.contains(from), "{from}");
            let text = ENTRY.replacen(from, to, 1);
            assert_eq!(metadata("global/notes.md", &text, &cfg), None, "{from}");
        }
        // an unknown status leaves the entry without one
        let text = ENTRY.replace("status: active", "status: open");
        let (entry, _) = metadata("global/notes.md", &text, &cfg).unwrap();
        assert_eq!(entry.status, None);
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
        let remove = |path: &str| std::fs::remove_file(dir.path().join(path)).unwrap();
        let mut checker = Checker::new(&cfg).unwrap();
        // each step changes the worktree and names the files the checker has to read again
        let steps: [(&dyn Fn(), &[&str]); 5] = [
            (
                &|| {
                    write("global/a.md", &valid("null", "[b](b.md)"));
                    write("projects/alpha/readme.md", &valid("alpha", "x"));
                    write("projects/alpha/pkgs/tool/x.md", &valid("alpha", "x"));
                    write("ideas/alpha/readme.md", &valid("alpha", "x"));
                },
                &[
                    "global/a.md",
                    "ideas/alpha/readme.md",
                    "projects/alpha/pkgs/tool/x.md",
                    "projects/alpha/readme.md",
                ],
            ),
            // the link target and the card appear, so the files that look for them are read again
            (
                &|| {
                    write("global/b.md", &valid("null", "x"));
                    write("projects/alpha/pkgs/tool/readme.md", &valid("alpha", "x"));
                },
                &[
                    "global/a.md",
                    "global/b.md",
                    "projects/alpha/pkgs/tool/readme.md",
                    "projects/alpha/pkgs/tool/x.md",
                ],
            ),
            (
                &|| write("global/b.md", &valid("null", "y")),
                &["global/b.md"],
            ),
            (&|| {}, &[]),
            (&|| remove("global/b.md"), &["global/a.md"]),
        ];
        for (at, (change, expected)) in steps.iter().enumerate() {
            change();
            let snapshot = Snapshot::from_worktree(dir.path(), &cfg).unwrap();
            // the path and the text stand for the blob id, so that each read names its path
            let ids: Vec<(&str, String)> = snapshot
                .paths()
                .map(|path| {
                    let text = std::str::from_utf8(snapshot.bytes(path).unwrap()).unwrap();
                    (path, format!("{path}\0{text}"))
                })
                .collect();
            let blobs: Vec<(&str, &str)> =
                ids.iter().map(|(path, id)| (*path, id.as_str())).collect();
            let mut read = Vec::new();
            let found = checker
                .check(&blobs, |blob| {
                    let (path, text) = blob.split_once('\0').unwrap();
                    read.push(path.to_owned());
                    Ok(text.as_bytes().to_vec())
                })
                .unwrap();
            assert_eq!(found, check(&snapshot, &cfg).unwrap().problems, "step {at}");
            read.sort();
            assert_eq!(read, *expected, "step {at}");
            // the idea shares its name with the project throughout
            let shown: Vec<String> = found.iter().map(Problem::to_string).collect();
            let has = |fragment: &str| shown.iter().any(|problem| problem.contains(fragment));
            assert!(has("idea shares its name"), "step {at}: {shown:?}");
            assert_eq!(
                has("broken link b.md"),
                at == 0 || at == 4,
                "step {at}: {shown:?}"
            );
            assert_eq!(has("needs its own card"), at == 0, "step {at}: {shown:?}");
        }
    }

    #[test]
    fn paths_sort_by_utf16_code_units() {
        let mut paths = vec![
            "b/a.md",
            "\u{ff5e}.md",
            "a_b.md",
            "\u{1f600}.md",
            "b.md",
            "a/b.md",
        ];
        sort_paths(&mut paths);
        assert_eq!(
            paths,
            [
                "a/b.md",
                "a_b.md",
                "b.md",
                "b/a.md",
                "\u{1f600}.md",
                "\u{ff5e}.md"
            ]
        );
    }

    #[test]
    fn space_class_matches_is_space() {
        let class = Regex::new(&format!("^[{SPACE_CLASS}]$")).unwrap();
        for c in (0..=0x10ffff).filter_map(char::from_u32) {
            assert_eq!(
                class.is_match(c.encode_utf8(&mut [0; 4])),
                is_space(c),
                "{:04x}",
                c as u32
            );
        }
    }
}
