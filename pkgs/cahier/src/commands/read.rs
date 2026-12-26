//! `cahier read`

use std::borrow::Cow;
use std::fs;
use std::path::Path;

use anyhow::Context;
use serde::Serialize;

use super::{emit, emit_json};
use crate::cli::{LineRange, ReadArgs, cahier};
use crate::config::Config;
use crate::entry::HIDDEN;
use crate::entry::frontmatter::{self, Value};
use crate::exit::Exit;
use crate::sections::{self, Section};
use crate::snapshot::{Snapshot, Target, below};

/// Entries up to this size print whole
pub(crate) const WHOLE_BYTES: usize = 12288;

/// Rows an outline shows, `top` included
const OUTLINE_ROWS: usize = 100;

/// What one target asks for
enum Want<'a> {
    /// The entry whole when it is small, else its outline
    Entry,
    Full,
    Section(&'a str),
    Lines(LineRange),
}

/// One target as the JSON output shows it, from which the text output is printed
#[derive(Serialize)]
struct Read<'a> {
    path: &'a str,
    title: Option<String>,
    kind: Option<String>,
    status: Option<String>,
    /// Bytes of the entry
    size: usize,
    lines: usize,
    /// Why the target could not be shown as asked, in which case the outline is shown
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(flatten)]
    shown: Shown<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Shown<'a> {
    /// Lines `start` to `end` of the entry
    Text {
        start: usize,
        end: usize,
        text: Cow<'a, str>,
    },
    Outline {
        /// The frontmatter lines, which only the text output prints
        #[serde(skip)]
        frontmatter: String,
        outline: Vec<Item>,
        /// Headings past the ones in `outline`
        more_headings: usize,
    },
}

/// One row of an outline
#[derive(Clone, Serialize)]
pub(crate) struct Item {
    #[serde(flatten)]
    pub section: Section,
    /// Bytes of the section
    pub size: usize,
}

/// Prints each target in order: an entry, `PATH#id` one section of it, with `--lines` a range and with `--full` all
///
/// A path is a repository path, or a path from the working directory or an absolute one inside `root`. A path that
/// names no entry or lies outside `root`, and a `PATH#id` together with `--full` or `--lines`, are usage errors, and
/// nothing is printed then. Without either flag, an entry of at most 12288 bytes prints whole and a larger one as its
/// frontmatter and outline. An unknown id or a range past the end prints the outline and fails. The text output
/// starts each target with a header of path, title, kind, status, size and lines, a `stale` or `superseded` status on
/// the line below, and ends a cut with the command that reads more. The JSON output is one object per target and line.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &ReadArgs) -> anyhow::Result<Exit> {
    let snapshot = Snapshot::from_worktree(root, cfg)?;
    let canonical = fs::canonicalize(root)
        .with_context(|| format!("Cannot resolve the root {}", root.display()))?;
    let mut targets = Vec::new();
    for target in &args.targets {
        let (named, id) = match target.split_once('#') {
            Some((named, id)) => (named, Some(id)),
            None => (target.as_str(), None),
        };
        if id.is_some() && (args.full || args.lines.is_some()) {
            eprintln!("{target} names a section, which takes neither --lines nor --full");
            return Ok(Exit::Usage);
        }
        match entry_path(&canonical, &snapshot, named) {
            Ok(path) => targets.push((path, id)),
            Err(msg) => {
                eprintln!("{msg}");
                return Ok(Exit::Usage);
            }
        }
    }
    let mut exit = Exit::Ok;
    for (path, id) in &targets {
        let bytes = snapshot
            .bytes(path)
            .with_context(|| format!("The snapshot lists {path} without its bytes"))?;
        let text = String::from_utf8_lossy(bytes);
        if let Cow::Owned(_) = text {
            eprintln!("{path}: not valid UTF-8, shown with replacement characters");
        }
        let want = match (id, args.lines) {
            (Some(id), _) => Want::Section(id),
            (None, Some(range)) => Want::Lines(range),
            (None, None) if args.full => Want::Full,
            (None, None) => Want::Entry,
        };
        let read = read(path, &text, want);
        if read.error.is_some() {
            exit = Exit::Failed;
        }
        if json {
            emit_json(&read)?;
        } else {
            if let Some(error) = &read.error {
                eprintln!("{error}");
            }
            emit(&read.text())?;
        }
    }
    Ok(exit)
}

/// The repository path of the entry that `named` names, as a repository path or as a path to a file below `root`, a
/// canonical path
pub(crate) fn entry_path(root: &Path, snapshot: &Snapshot, named: &str) -> Result<String, String> {
    if snapshot.bytes(named).is_some() {
        return Ok(named.to_owned());
    }
    match below(root, Path::new(named))? {
        Some(Target::File(path)) if snapshot.bytes(&path).is_some() => Ok(path),
        Some(Target::Missing(_)) => Err(format!("{named} does not exist")),
        Some(_) => Err(format!("{named} is not an entry")),
        None => Err(format!("{named} is outside the root")),
    }
}

// what `want` asks of the entry at `path`, whose frontmatter is read as far as it goes
fn read<'a>(path: &'a str, text: &'a str, want: Want) -> Read<'a> {
    let lines: Vec<&str> = text.lines().collect();
    // problems are left to check, whatever is known is shown
    let parsed = frontmatter::parse(path, &lines, &mut Vec::new());
    let field = |key| match parsed.as_ref().and_then(|(fm, _)| fm.get(key)) {
        Some(Value::Scalar(Some(value))) => Some(value.clone()),
        _ => None,
    };
    let body = parsed.as_ref().map_or(0, |(_, body)| *body);
    let sections = sections::split(&lines, body);
    let part = |start: usize, end: usize| Shown::Text {
        start,
        end,
        text: lines[start - 1..end]
            .iter()
            .map(|line| format!("{line}\n"))
            .collect(),
    };
    let whole = || Shown::Text {
        start: 1,
        end: lines.len(),
        text: Cow::Borrowed(text),
    };
    let mut error = None;
    let shown = match want {
        Want::Section(id) => match sections.iter().find(|section| section.id == id) {
            Some(section) => part(section.start, section.end),
            None => {
                error = Some(format!("{path} has no section {id}"));
                shown_outline(&lines, body, sections)
            }
        },
        Want::Lines(range) if range.start <= lines.len() => {
            part(range.start, range.end.min(lines.len()))
        }
        Want::Lines(_) => {
            error = Some(format!("{path} has {} lines", lines.len()));
            shown_outline(&lines, body, sections)
        }
        Want::Full => whole(),
        Want::Entry if text.len() <= WHOLE_BYTES => whole(),
        Want::Entry => shown_outline(&lines, body, sections),
    };
    Read {
        path,
        title: field("title"),
        kind: field("kind"),
        status: field("status"),
        size: text.len(),
        lines: lines.len(),
        error,
        shown,
    }
}

// the frontmatter and the outline
fn shown_outline<'a>(lines: &[&str], body: usize, sections: Vec<Section>) -> Shown<'a> {
    let (outline, more_headings) = outline(lines, sections);
    Shown::Outline {
        frontmatter: lines[..body].join("\n"),
        outline,
        more_headings,
    }
}

/// The first `OUTLINE_ROWS` of the `sections` of `lines` with their sizes, and the number left out, all headings
pub(crate) fn outline(lines: &[&str], sections: Vec<Section>) -> (Vec<Item>, usize) {
    let more_headings = sections.len().saturating_sub(OUTLINE_ROWS);
    let outline = sections
        .into_iter()
        .take(OUTLINE_ROWS)
        .map(|section| Item {
            size: lines[section.start - 1..section.end]
                .iter()
                .map(|line| line.len() + 1)
                .sum(),
            section,
        })
        .collect();
    (outline, more_headings)
}

/// The header of an entry, path, title, kind, status, size and lines, with a `stale` or `superseded` status below
pub(crate) fn header(
    path: &str,
    title: Option<&str>,
    kind: Option<&str>,
    status: Option<&str>,
    bytes: usize,
    lines: usize,
) -> String {
    let what: Vec<&str> = [kind, status].into_iter().flatten().collect();
    let mut facts = Vec::new();
    if !what.is_empty() {
        facts.push(what.join(" "));
    }
    facts.push(size(bytes));
    facts.push(format!("{lines} lines"));
    let mut out = format!("== {path}");
    if let Some(title) = title {
        out.push_str(&format!("  {title}"));
    }
    out.push_str(&format!("  [{}]\n", facts.join(", ")));
    if let Some(status) = status.filter(|status| HIDDEN.contains(status)) {
        out.push_str(&format!("Status: {status}\n"));
    }
    out
}

/// The rows of `outline`, the count of the `more_headings` past them and the commands that read more of `path`
pub(crate) fn outline_text(path: &str, outline: &[Item], more_headings: usize) -> String {
    let mut out = String::new();
    for Item {
        section,
        size: bytes,
    } in outline
    {
        let Section {
            id,
            heading_path,
            start,
            end,
        } = section;
        // two spaces for each heading above, none for `top` and the outermost headings
        let indent = 2 * heading_path.len().saturating_sub(1);
        out.push_str(&format!(
            "{:indent$}{id}  lines {start}-{end}  {}\n",
            "",
            size(*bytes)
        ));
    }
    if more_headings > 0 {
        match outline.last() {
            Some(last) => out.push_str(&format!(
                "{more_headings} more headings from line {}\n",
                last.section.end + 1
            )),
            None => out.push_str(&format!("{more_headings} more headings\n")),
        }
    }
    out.push_str(&format!("More: {}\n", more(path)));
    out
}

/// The commands that read more of the entry at `path`, each one whole and apart from the others
pub(crate) fn more(path: &str) -> String {
    let read = format!("{} read {path}", cahier());
    format!("{read}#id or {read} --lines A-B or {read} --full")
}

impl Read<'_> {
    fn text(&self) -> String {
        let mut out = header(
            self.path,
            self.title.as_deref(),
            self.kind.as_deref(),
            self.status.as_deref(),
            self.size,
            self.lines,
        );
        match &self.shown {
            Shown::Text { start, end, text } => {
                out.push_str(text);
                if !text.is_empty() && !text.ends_with('\n') {
                    out.push('\n');
                }
                if *start > 1 || *end < self.lines {
                    out.push_str(&format!(
                        "Lines {start}-{end} of {}. More: {}\n",
                        self.lines,
                        more(self.path)
                    ));
                }
            }
            Shown::Outline {
                frontmatter,
                outline,
                more_headings,
            } => {
                if !frontmatter.is_empty() {
                    out.push_str(&format!("{frontmatter}\n"));
                }
                out.push_str(&outline_text(self.path, outline, *more_headings));
            }
        }
        out
    }
}

// bytes below 1 KB, else KB rounded up, so that what prints whole never shows more than 12 KB
pub(crate) fn size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    const FM: &str = "---\ntitle: Big notes\nkind: fact\nproject: alpha\ntags: [alpha]\nauthors:\n  - Test Author\ncreated: 2026-01-01\nupdated: 2026-01-02\n---\n";

    const PATH: &str = "projects/alpha/big.md";

    // an entry of 20 KB with text before its first heading and a repeated heading
    fn large() -> String {
        format!(
            "{FM}\nIntro.\n\n# One\n{}\n## Two\n{}\n# One\nz\n",
            "x".repeat(10_000),
            "y".repeat(10_000)
        )
    }

    #[test]
    fn read_large_outline() {
        let text = large();
        let want = [
            "== projects/alpha/big.md  Big notes  [fact, 20 KB, 19 lines]",
            FM.trim_end(),
            "top  lines 11-13  9 B",
            "one  lines 14-15  10 KB",
            "  two  lines 16-17  10 KB",
            "one-1  lines 18-19  8 B",
            "More: cahier read projects/alpha/big.md#id or cahier read projects/alpha/big.md --lines A-B or cahier read projects/alpha/big.md --full",
            "",
        ]
        .join("\n");
        assert_eq!(read(PATH, &text, Want::Entry).text(), want);
    }

    #[test]
    fn read_full_large() {
        let text = large();
        let want = format!("== projects/alpha/big.md  Big notes  [fact, 20 KB, 19 lines]\n{text}");
        assert_eq!(read(PATH, &text, Want::Full).text(), want);
    }

    #[test]
    fn small_entry_prints_whole() {
        let text = format!("{FM}\n# One\n\nShort.\n");
        let want = format!("== projects/alpha/big.md  Big notes  [fact, 145 B, 14 lines]\n{text}");
        assert_eq!(read(PATH, &text, Want::Entry).text(), want);
    }

    #[test]
    fn outline_caps_at_100_headings() {
        let body: String = (0..250)
            .map(|i| format!("## Heading {i}\n{}\n", "w".repeat(60)))
            .collect();
        let text = format!("{FM}\n{body}");
        let out = read(PATH, &text, Want::Entry).text();
        let shown = out.lines().filter(|l| l.starts_with("heading-")).count();
        assert_eq!(shown, 100, "{out}");
        assert!(out.contains("\nheading-99  lines 210-211  "), "{out}");
        assert!(out.contains("\n150 more headings from line 212\n"), "{out}");
    }

    #[test]
    fn broken_frontmatter_still_reads() {
        // without a closing fence the whole text is body and nothing of the frontmatter is known
        let text = "---\ntitle: Half\n\n# A\n";
        let want = format!("== global/half.md  [21 B, 4 lines]\n{text}");
        assert_eq!(read("global/half.md", text, Want::Entry).text(), want);
        // an unparseable line leaves the fields that were read
        let text = "---\ntitle: Known\nkind fact\n---\n\n# A\n";
        let read = read("global/half.md", text, Want::Section("a"));
        assert_eq!(read.title.as_deref(), Some("Known"));
        assert_eq!(read.kind, None);
        assert_eq!(
            read.text(),
            "== global/half.md  Known  [36 B, 6 lines]\n\n# A\nLines 5-6 of 6. More: cahier read global/half.md#id or cahier read global/half.md --lines A-B or cahier read global/half.md --full\n"
        );
    }

    #[test]
    fn lines_past_the_end_fail_with_the_outline() {
        let text = format!("{FM}\n# One\n");
        let read = read(PATH, &text, Want::Lines(LineRange { start: 13, end: 20 }));
        assert_eq!(
            read.error.as_deref(),
            Some("projects/alpha/big.md has 12 lines")
        );
        assert!(matches!(read.shown, Shown::Outline { .. }));
    }

    #[test]
    fn paths_resolve_inside_the_root_only() {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("wiki");
        fs::create_dir_all(root.join("global")).unwrap();
        fs::write(root.join("global/notes.md"), "x\n").unwrap();
        fs::write(dir.path().join("outside.md"), "x\n").unwrap();
        let root = fs::canonicalize(root).unwrap();
        let cfg = Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki"))
            .unwrap();
        let snapshot = Snapshot::from_worktree(&root, &cfg).unwrap();
        let resolve = |named: &Path| entry_path(&root, &snapshot, named.to_str().unwrap());
        let want = Ok("global/notes.md".to_owned());
        assert_eq!(resolve(Path::new("global/notes.md")), want);
        assert_eq!(resolve(&root.join("global/notes.md")), want);
        assert_eq!(resolve(&root.join("global/../global/notes.md")), want);
        let outside = dir.path().join("outside.md");
        assert_eq!(
            resolve(&outside),
            Err(format!("{} is outside the root", outside.display()))
        );
        assert_eq!(
            resolve(&root.join("global")),
            Err(format!("{} is not an entry", root.join("global").display()))
        );
    }
}
