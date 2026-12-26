//! `cahier list`, and the entries and filter that `context` and `tags` share

use std::path::Path;

use anyhow::Context;
use serde::Serialize;

use super::{emit, emit_json};
use crate::cli::{ListArgs, PageArgs, cahier, quote};
use crate::config::Config;
use crate::entry::frontmatter::{self, Value};
use crate::entry::{self, Entry, HIDDEN, valid_date};
use crate::exit::Exit;
use crate::search::schema::NO_STATUS;
use crate::snapshot::Snapshot;

/// Which entries to show, every condition that is set must hold
#[derive(Debug, Default)]
pub(crate) struct Filter<'a> {
    pub project: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub tags: &'a [String],
    /// `None` hides the stale and superseded entries, `any` shows every entry
    pub status: Option<&'a str>,
    /// Earliest `updated`, as YYYY-MM-DD
    pub since: Option<&'a str>,
}

impl Filter<'_> {
    pub(crate) fn matches(&self, entry: &Entry) -> bool {
        let status = entry.status.as_deref();
        self.project
            .is_none_or(|project| entry.project.as_deref() == Some(project))
            && self.kind.is_none_or(|kind| entry.kind == kind)
            && self.tags.iter().all(|tag| entry.tags.contains(tag))
            && match self.status {
                None => !status.is_some_and(|status| HIDDEN.contains(&status)),
                Some("any") => true,
                Some(NO_STATUS) => status.is_none(),
                Some(wanted) => status == Some(wanted),
            }
            && self.since.is_none_or(|date| entry.updated.as_str() >= date)
    }
}

/// One entry as `list` prints it, `None` for a field its frontmatter does not give
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Row<'a> {
    path: &'a str,
    kind: Option<&'a str>,
    status: Option<&'a str>,
    updated: Option<&'a str>,
    title: Option<&'a str>,
}

impl<'a> Row<'a> {
    pub(crate) fn of(entry: &'a Entry) -> Row<'a> {
        Row {
            path: &entry.path,
            kind: known(&entry.kind),
            status: entry.status.as_deref(),
            updated: known(&entry.updated),
            title: known(&entry.title),
        }
    }

    /// `path  kind status  updated  title`, with `-` for what is not known
    pub(crate) fn text(&self) -> String {
        let status = self.status.map_or(String::new(), |s| format!(" {s}"));
        format!(
            "{}  {}{status}  {}  {}",
            self.path,
            self.kind.unwrap_or("-"),
            self.updated.unwrap_or("-"),
            self.title.unwrap_or("-")
        )
    }
}

/// `text`, or `None` when it is empty
pub(crate) fn known(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// Every entry of `snapshot` in path order, as far as its frontmatter reads
///
/// An entry whose frontmatter does not read as [`entry::metadata`] needs it, which `check` reports, still takes its
/// place: with the fields that were read, empty strings for the others, the project of its directory and no
/// component.
pub(crate) fn entries(snapshot: &Snapshot, cfg: &Config) -> anyhow::Result<Vec<Entry>> {
    snapshot
        .paths()
        .map(|path| {
            let bytes = snapshot
                .bytes(path)
                .with_context(|| format!("The snapshot lists {path} without its bytes"))?;
            let text = String::from_utf8_lossy(bytes);
            Ok(entry::metadata(path, &text, cfg).map_or_else(|| partial(path, &text), |(e, _)| e))
        })
        .collect()
}

fn partial(path: &str, text: &str) -> Entry {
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
    let parts: Vec<&str> = path.split('/').collect();
    let nested = parts.len() >= 3 && matches!(parts[0], "projects" | "ideas");
    let status = scalar("status");
    Entry {
        path: path.to_owned(),
        title: scalar("title"),
        kind: scalar("kind"),
        project: nested.then(|| parts[1].to_owned()),
        idea: nested && parts[0] == "ideas",
        component: None,
        tags,
        authors: Vec::new(),
        created: scalar("created"),
        updated: scalar("updated"),
        status: known(&status).map(str::to_owned),
    }
}

/// Prints the entries that match every filter given, in path order, one per line
///
/// Stale and superseded entries are left out unless `--status` names them or is `any`. A project with no directory
/// below `projects/` or `ideas/`, an unknown kind or status and an invalid date are usage errors. The JSON output is
/// one object per entry and line. A list past 16 KB is cut unless `--all` is given.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &ListArgs) -> anyhow::Result<Exit> {
    let snapshot = Snapshot::from_worktree(root, cfg)?;
    if let Some(msg) = invalid(args, cfg, &snapshot) {
        eprintln!("{msg}");
        return Ok(Exit::Usage);
    }
    let entries = entries(&snapshot, cfg)?;
    let filter = Filter {
        project: args.project.as_deref(),
        kind: args.kind.as_deref(),
        tags: &args.tags,
        status: args.status.as_deref(),
        since: args.since.as_deref(),
    };
    let rows = entries
        .iter()
        .filter(|entry| filter.matches(entry))
        .map(|entry| {
            let row = Row::of(entry);
            Ok(if json {
                serde_json::to_string(&row)?
            } else {
                row.text()
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let mut command = format!("{} list", cahier());
    let tags = args.tags.iter().map(|tag| ("--tag", Some(tag)));
    for (flag, value) in [
        ("-p", args.project.as_ref()),
        ("--kind", args.kind.as_ref()),
        ("--status", args.status.as_ref()),
        ("--since", args.since.as_ref()),
    ]
    .into_iter()
    .chain(tags)
    {
        if let Some(value) = value {
            command.push_str(&format!(" {flag} {}", quote(value)));
        }
    }
    print_page(&rows, "entries", &args.page, json, &command)?;
    Ok(Exit::Ok)
}

fn invalid(args: &ListArgs, cfg: &Config, snapshot: &Snapshot) -> Option<String> {
    let schema = &cfg.schema;
    if let Some(name) = &args.project
        && (name.contains('/') || !has_dir(snapshot, name))
    {
        return Some(format!("No project or idea named {name}"));
    }
    if let Some(kind) = &args.kind
        && !schema.kinds.contains(kind)
    {
        return Some(format!(
            "Unknown kind {kind}, expected one of {}",
            schema.kinds.join(", ")
        ));
    }
    if let Some(status) = &args.status
        && ![NO_STATUS, "any"].contains(&status.as_str())
        && !schema.statuses.contains(status)
    {
        return Some(format!(
            "Unknown status {status}, expected one of {}, {NO_STATUS} or any",
            schema.statuses.join(", ")
        ));
    }
    if let Some(date) = &args.since
        && !valid_date(date)
    {
        return Some(format!("Expected a date as YYYY-MM-DD, got {date}"));
    }
    None
}

/// Whether an entry lies below `projects/<name>/` or `ideas/<name>/`
pub(crate) fn has_dir(snapshot: &Snapshot, name: &str) -> bool {
    let dirs = [format!("projects/{name}/"), format!("ideas/{name}/")];
    snapshot
        .paths()
        .any(|path| dirs.iter().any(|dir| path.starts_with(dir.as_str())))
}

/// Bytes of the rows one call prints
const PAGE_BYTES: usize = 16 * 1024;

/// The end of a JSON listing that leaves rows out
#[derive(Serialize)]
struct End {
    shown: usize,
    total: usize,
    /// The command for the next rows
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<String>,
}

/// Prints `rows` from the offset of `page` on, as many as fit into 16 KB, or all of them when asked to
///
/// Unless every row is printed, a last line tells how many there are, with `command` and an offset for the next ones.
pub(crate) fn print_page(
    rows: &[String],
    what: &str,
    page: &PageArgs,
    json: bool,
    command: &str,
) -> anyhow::Result<()> {
    let total = rows.len();
    let (mut out, mut shown) = (String::new(), 0);
    for row in rows.iter().skip(page.offset) {
        if shown > 0 && !page.all && out.len() + row.len() >= PAGE_BYTES {
            break;
        }
        out.push_str(row);
        out.push('\n');
        shown += 1;
    }
    let at = page.offset + shown;
    let next = (at < total).then(|| {
        let json = if json { " --json" } else { "" };
        format!("{command}{json} --offset {at}")
    });
    if shown == total {
        return emit(&out);
    }
    if json {
        emit(&out)?;
        return emit_json(&End { shown, total, next });
    }
    if shown == 0 {
        out.push_str(&past_the_end(page.offset, total, what));
    } else {
        let more = next.map_or(String::new(), |next| format!(" More: {next}"));
        out.push_str(&format!("{shown} of {total} {what}.{more}\n"));
    }
    emit(&out)
}

/// The line of a page that starts after the last of `total` results
pub(crate) fn past_the_end(offset: usize, total: usize, what: &str) -> String {
    format!("--offset {offset} is past the end, there are {total} {what}.\n")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    fn config() -> Config {
        Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki")).unwrap()
    }

    fn entry(path: &str, status: Option<&str>, updated: &str, tags: &[&str]) -> Entry {
        Entry {
            path: path.to_owned(),
            title: "T".to_owned(),
            kind: "fact".to_owned(),
            project: Some("alpha".to_owned()),
            idea: false,
            component: None,
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
            authors: Vec::new(),
            created: "2026-01-01".to_owned(),
            updated: updated.to_owned(),
            status: status.map(str::to_owned),
        }
    }

    #[test]
    fn filters_combine_and_hide_stale_by_default() {
        let fresh = entry("a.md", None, "2026-01-05", &["x", "y"]);
        let stale = entry("b.md", Some("stale"), "2026-01-05", &["x"]);
        let superseded = entry("c.md", Some("superseded"), "2026-01-05", &["x"]);
        let all = Filter::default();
        assert!(all.matches(&fresh) && !all.matches(&stale) && !all.matches(&superseded));
        let any = Filter {
            status: Some("any"),
            ..Filter::default()
        };
        assert!(any.matches(&stale) && any.matches(&superseded));
        let named = Filter {
            status: Some("stale"),
            ..Filter::default()
        };
        assert!(named.matches(&stale) && !named.matches(&fresh));
        let none = Filter {
            status: Some("none"),
            ..Filter::default()
        };
        assert!(none.matches(&fresh) && !none.matches(&stale));
        let tags = ["x".to_owned(), "y".to_owned()];
        let both = Filter {
            tags: &tags,
            since: Some("2026-01-05"),
            project: Some("alpha"),
            ..Filter::default()
        };
        assert!(both.matches(&fresh));
        assert!(!both.matches(&entry("d.md", None, "2026-01-05", &["x"])));
        assert!(!both.matches(&entry("e.md", None, "2026-01-04", &["x", "y"])));
        let other = Filter {
            project: Some("beta"),
            ..Filter::default()
        };
        assert!(!other.matches(&fresh));
    }

    #[test]
    fn unknown_values_are_usage_errors() {
        let cfg = config();
        let snapshot = Snapshot::from_worktree(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki"),
            &cfg,
        )
        .unwrap();
        let args = |project: Option<&str>,
                    kind: Option<&str>,
                    status: Option<&str>,
                    since: Option<&str>| ListArgs {
            project: project.map(str::to_owned),
            kind: kind.map(str::to_owned),
            tags: Vec::new(),
            status: status.map(str::to_owned),
            since: since.map(str::to_owned),
            page: PageArgs::default(),
        };
        let check = |args: ListArgs| invalid(&args, &cfg, &snapshot);
        assert_eq!(
            check(args(
                Some("alpha"),
                Some("fact"),
                Some("any"),
                Some("2024-02-29")
            )),
            None
        );
        assert_eq!(check(args(Some("gamma"), None, Some("stale"), None)), None);
        assert_eq!(check(args(None, None, Some("none"), None)), None);
        let msg = check(args(None, Some("essay"), None, None)).unwrap();
        assert!(
            msg.starts_with("Unknown kind essay, expected one of profile, "),
            "{msg}"
        );
        assert!(check(args(None, None, Some("open"), None)).is_some());
        // a directory below a project or a path is no project
        for project in ["delta", "alpha/pkgs", "pkgs", "", "../projects/alpha"] {
            assert_eq!(
                check(args(Some(project), None, None, None)),
                Some(format!("No project or idea named {project}")),
                "{project}"
            );
        }
        for since in ["2026-1-6", "2026-02-30", "2026-13-01", "20260106", ""] {
            assert_eq!(
                check(args(None, None, None, Some(since))),
                Some(format!("Expected a date as YYYY-MM-DD, got {since}")),
                "{since}"
            );
        }
    }

    #[test]
    fn broken_frontmatter_still_lists() {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        // an unknown kind and a missing author, then a frontmatter that never closes
        write(
            "projects/alpha/odd.md",
            "---\ntitle: Odd\nkind: essay\nproject: alpha\ntags: [a, b]\nstatus: stale\nupdated: 2026-01-02\n---\n",
        );
        write("projects/alpha/open.md", "---\ntitle: Open\n\n# A\n");
        write("global/plain.md", "No frontmatter at all.\n");
        let cfg = config();
        let entries = entries(&Snapshot::from_worktree(root, &cfg).unwrap(), &cfg).unwrap();
        let rows: Vec<String> = entries.iter().map(|e| Row::of(e).text()).collect();
        assert_eq!(
            rows,
            [
                "global/plain.md  -  -  -",
                "projects/alpha/odd.md  essay stale  2026-01-02  Odd",
                "projects/alpha/open.md  -  -  -",
            ]
        );
        assert_eq!(entries[1].tags, ["a", "b"]);
        let alpha = Filter {
            project: Some("alpha"),
            status: Some("any"),
            ..Filter::default()
        };
        assert_eq!(entries.iter().filter(|e| alpha.matches(e)).count(), 2);
    }
}
