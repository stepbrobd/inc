//! Entries of a wiki and the check of a whole snapshot

pub mod frontmatter;
pub mod spelling;
mod validate;

use std::collections::HashSet;

use anyhow::Context;

use crate::config::Config;
use crate::problem::Problem;
use crate::snapshot::Snapshot;
use spelling::Spelling;
use validate::Layout;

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
    let paths = paths(snapshot);
    // every file is a link target, whether it passes or not
    let known: HashSet<&str> = paths.iter().copied().collect();
    let mut checked = Checked::default();
    for &path in &paths {
        let bytes = snapshot
            .bytes(path)
            .with_context(|| format!("The snapshot lists {path} without its bytes"))?;
        if let Some(entry) =
            validate::validate(path, bytes, &known, cfg, &spelling, &mut checked.problems)
        {
            checked.entries.push(entry);
        }
    }
    checked.problems.extend(validate::name_clashes(&paths));
    Ok(checked)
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
