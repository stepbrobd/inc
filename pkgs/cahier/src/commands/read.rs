//! `cahier read`

use std::borrow::Cow;
use std::env;
use std::path::Path;

use anyhow::Context;
use serde::Serialize;

use super::{emit, emit_json};
use crate::cli::{LineRange, ReadArgs};
use crate::config::Config;
use crate::entry::HIDDEN;
use crate::entry::frontmatter::{self, Value};
use crate::exit::{Exit, Usage};
use crate::render::{WHOLE_BYTES, size};
use crate::sections::{self, Section};
use crate::shell::command;
use crate::snapshot::{Snapshot, no_entry, resolve_to_read};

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
    /// The command that reads the first subsection below the section shown
    #[serde(skip_serializing_if = "Option::is_none")]
    subsections: Option<String>,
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
#[derive(Serialize)]
pub(crate) struct Item {
    #[serde(flatten)]
    pub section: Section,
    /// Bytes of the section
    pub size: usize,
}

/// Prints each target in order, and nothing when one of them names no entry
///
/// An unknown id or a range past the end prints the outline and fails.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &ReadArgs) -> anyhow::Result<Exit> {
    let snapshot = Snapshot::from_worktree(root, cfg)?;
    let mut targets = Vec::new();
    for target in &args.targets {
        let (named, id) = match target.split_once('#') {
            Some((named, id)) => (named, Some(id)),
            None => (target.as_str(), None),
        };
        if id.is_some() && (args.full || args.lines.is_some()) {
            let msg = format!("{target} names a section, which takes neither --lines nor --full");
            return Err(Usage(msg).into());
        }
        targets.push((entry_path(root, &snapshot, named)?, id));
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

/// The repository path of the entry that the argument `named` names
pub(crate) fn entry_path(root: &Path, snapshot: &Snapshot, named: &str) -> anyhow::Result<String> {
    let path = resolve_to_read(root, &env::current_dir()?, named)?;
    match snapshot.bytes(&path) {
        Some(_) => Ok(path),
        None => Err(no_entry(root, &path)),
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
    let (mut error, mut subsections) = (None, None);
    let shown = match want {
        Want::Section(id) => match sections.iter().position(|section| section.id == id) {
            Some(at) => {
                let depth = sections[at].heading_path.len();
                // what follows the text before the first heading is not below it
                subsections = sections
                    .get(at + 1)
                    .filter(|next| depth > 0 && next.heading_path.len() > depth)
                    .map(|next| command(&["read", &format!("{path}#{}", next.id)]));
                part(sections[at].start, sections[at].end)
            }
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
        subsections,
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
    let section = command(&["read", &format!("{path}#id")]);
    let lines = command(&["read", path, "--lines", "A-B"]);
    let full = command(&["read", path, "--full"]);
    format!("{section} or {lines} or {full}")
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
                    let next = match &self.subsections {
                        Some(command) => format!("Subsections start next: {command}"),
                        None => format!("More: {}", more(self.path)),
                    };
                    out.push_str(&format!("Lines {start}-{end} of {}. {next}\n", self.lines));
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
