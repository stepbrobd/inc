//! Per-entry validation: encoding, layout, frontmatter fields, body characters, links and spelling

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use super::frontmatter::{self, Frontmatter, Value};
use super::spelling::Spelling;
use super::{Entry, SPACE_CLASS, trim};
use crate::config::Config;
use crate::problem::{Level, Problem};

// lines reported for disallowed code points and for spelling, the code points beyond are counted
const SHOWN: usize = 5;

static DATED_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{4}_[0-9]{2}_[0-9]{2}_").expect("valid pattern"));

static DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$").expect("valid pattern"));

// the target of a link runs to the closing parenthesis and holds no space
static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\]\(([^){SPACE_CLASS}]+)\)")).expect("valid pattern"));

static SCHEME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z]+:").expect("valid pattern"));

/// Checks the entry at `path` and returns it when it has no problem
///
/// Bytes that are not UTF-8 give one problem and nothing else is checked. Line endings of `\r\n` give one problem,
/// and the rest is checked with the `\r` of each removed. `known` says whether the snapshot holds a path, and it is
/// asked only for the card of a component and for the targets of links.
pub(super) fn validate(
    path: &str,
    bytes: &[u8],
    known: &mut dyn FnMut(&str) -> bool,
    cfg: &Config,
    spelling: &Spelling,
    problems: &mut Vec<Problem>,
) -> Option<Entry> {
    let mut out = Report::new(path, problems);
    let Ok(text) = std::str::from_utf8(bytes) else {
        out.push("not valid utf-8");
        return None;
    };
    let text = if text.contains("\r\n") {
        out.push("line endings must be LF");
        Cow::Owned(text.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(text)
    };
    let layout = Layout::of(path, cfg);
    check_layout(&layout, known, cfg, &mut out);
    let lines: Vec<&str> = text.split('\n').collect();
    let (fm, body) = frontmatter::parse(path, &lines, out.problems)?;
    let fields = read_fields(path, &fm, cfg, Some(&layout), out.problems);
    check_body(&lines, body, cfg, &mut out);
    check_links(path, &lines, body, known, &mut out);
    check_spelling(&lines, spelling, &mut out);
    if !out.clean() {
        return None;
    }
    fields.entry(path, &layout)
}

/// One problem for each idea whose directory name is also a project's, in the order the ideas first appear in `paths`
pub(super) fn name_clashes(paths: &[&str]) -> Vec<Problem> {
    let projects = names(paths, "projects");
    names(paths, "ideas")
        .into_iter()
        .filter(|idea| projects.contains(idea))
        .map(|idea| Problem {
            level: Level::Error,
            path: Some(format!("ideas/{idea}")),
            msg: format!("idea shares its name with projects/{idea}, move it there or rename it"),
            fixable: false,
        })
        .collect()
}

// the directories right below `top` that hold an entry at any depth, in the order they first appear
fn names<'a>(paths: &[&'a str], top: &str) -> Vec<&'a str> {
    let mut names = Vec::new();
    for path in paths {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 3 && parts[0] == top && !names.contains(&parts[1]) {
            names.push(parts[1]);
        }
    }
    names
}

/// Where the path of an entry puts it, read from the path alone
pub(super) struct Layout<'a> {
    parts: Vec<&'a str>,
    /// The project or idea directory, for an entry below `projects/<project>/` or `ideas/<idea>/`
    project: Option<&'a str>,
    /// The kind subdirectory right above the file
    subdir: Option<&'a str>,
    /// The directories between the project or idea and the kind subdirectory or the file
    middle: Vec<&'a str>,
}

impl<'a> Layout<'a> {
    pub(super) fn of(path: &'a str, cfg: &Config) -> Layout<'a> {
        let parts: Vec<&'a str> = path.split('/').collect();
        let (mut project, mut subdir, mut middle) = (None, None, Vec::new());
        if parts.len() >= 3 && matches!(parts[0], "projects" | "ideas") {
            project = Some(parts[1]);
            middle = parts[2..parts.len() - 1].to_vec();
            if middle.last().is_some_and(|dir| is_subdir(dir, cfg)) {
                subdir = middle.pop();
            }
        }
        Layout {
            parts,
            project,
            subdir,
            middle,
        }
    }

    fn file(&self) -> &'a str {
        self.parts[self.parts.len() - 1]
    }

    fn idea(&self) -> bool {
        self.parts[0] == "ideas"
    }

    /// The directories between a project and its entry, joined, for a component entry
    fn component(&self) -> Option<String> {
        (self.parts[0] == "projects" && !self.middle.is_empty()).then(|| self.middle.join("/"))
    }
}

fn is_subdir(dir: &str, cfg: &Config) -> bool {
    cfg.schema.kind_subdirs.values().any(|subdir| subdir == dir)
}

fn check_layout(
    layout: &Layout,
    known: &mut dyn FnMut(&str) -> bool,
    cfg: &Config,
    out: &mut Report,
) {
    let patterns = &cfg.schema.patterns;
    let file = layout.file();
    if !patterns.file.is_match(file) {
        out.push("file name must be lowercase snake case");
        if DATED_NAME.is_match(file) {
            out.push("file names carry no date, created and updated live in the frontmatter");
        }
    }
    let parts = &layout.parts;
    match (parts[0], parts.len()) {
        ("projects", 3..) => {
            if !patterns.project_dir.is_match(parts[1]) {
                out.push("project directory name is invalid");
            }
            if let Some(component) = layout.component() {
                if layout
                    .middle
                    .iter()
                    .any(|dir| !patterns.project_dir.is_match(dir))
                {
                    out.push("component directory name is invalid");
                }
                if layout.middle.iter().any(|dir| is_subdir(dir, cfg)) {
                    out.push("kind subdirectories hold entries, not components");
                }
                let card = format!("projects/{}/{component}/readme.md", parts[1]);
                if !known(&card) {
                    out.push(format!(
                        "{card} is missing, a component directory needs its own card"
                    ));
                }
            }
        }
        ("projects", 2) => {
            if file != "readme.md" {
                out.push("only readme.md may live directly under projects");
            }
        }
        ("ideas", 3..) => {
            if !patterns.project_dir.is_match(parts[1]) {
                out.push("idea directory name is invalid");
            }
            if !layout.middle.is_empty() {
                out.push("ideas have no components, promote the idea to a project first");
            }
        }
        ("ideas", 2) => out.push("an idea lives in its own ideas/<idea>/"),
        ("global", n) => {
            if n != 2 {
                out.push("global entries do not nest");
            }
        }
        (_, n) => {
            if n != 1 {
                out.push("markdown outside global, projects, ideas or the root is not indexed");
            }
        }
    }
}

/// The fields an [`Entry`] holds as read, each `None` when it is missing or has the wrong shape
pub(super) struct Fields {
    title: Option<String>,
    /// `None` also for a kind outside the schema
    kind: Option<String>,
    /// `Some(None)` for a project of `null`
    project: Option<Option<String>>,
    tags: Option<Vec<String>>,
    authors: Option<Vec<String>>,
    created: Option<String>,
    updated: Option<String>,
    /// `None` when absent or outside the schema
    status: Option<String>,
}

impl Fields {
    /// The entry at `path`, when every field it holds was read
    pub(super) fn entry(self, path: &str, layout: &Layout) -> Option<Entry> {
        Some(Entry {
            path: path.to_owned(),
            title: self.title?,
            kind: self.kind?,
            project: self.project?,
            idea: layout.idea(),
            component: layout.component(),
            tags: self.tags?,
            authors: self.authors?,
            created: self.created?,
            updated: self.updated?,
            status: self.status,
        })
    }
}

/// Reads and checks the fields of `fm`, with the rules that tie them to the location when `layout` is given
pub(super) fn read_fields(
    path: &str,
    fm: &Frontmatter,
    cfg: &Config,
    layout: Option<&Layout>,
    problems: &mut Vec<Problem>,
) -> Fields {
    let schema = &cfg.schema;
    let mut out = Report::new(path, problems);
    for (key, _) in &fm.fields {
        if !schema.fields.contains(key) {
            out.push(format!("unknown field {key}"));
        }
    }

    let title = expect_string(fm, "title", &mut out);
    let named_kind = expect_string(fm, "kind", &mut out);
    let kind = named_kind
        .clone()
        .filter(|kind| schema.kinds.contains(kind));
    if let (Some(named), None) = (&named_kind, &kind) {
        out.push(format!("unknown kind {named}"));
    }

    let value = fm.get("project");
    if value.is_none() {
        out.push("project is required (null for global entries)");
    }
    let project = match value {
        Some(Value::Scalar(project)) => {
            if let Some(layout) = layout
                && project.as_deref() != layout.project
            {
                let want = layout.project.unwrap_or("null");
                out.push(format!("project must be {want} for this location"));
            }
            Some(project.clone())
        }
        _ => {
            out.push("project must be a string or null");
            None
        }
    };

    let tags = expect_list(fm, "tags", &mut out);
    if let Some(tags) = &tags {
        for tag in tags {
            if !schema.patterns.tag.is_match(tag) {
                out.push(format!("invalid tag {tag}"));
            }
        }
        if tags.iter().collect::<HashSet<_>>().len() != tags.len() {
            out.push("duplicate tags");
        }
    }
    let authors = expect_list(fm, "authors", &mut out);
    for author in authors.iter().flatten() {
        if author.contains('/') && !schema.is_llm_author(author) {
            out.push(format!(
                "llm author must look like vendor/model-id: {author}"
            ));
        }
    }

    let created = expect_string(fm, "created", &mut out);
    let updated = expect_string(fm, "updated", &mut out);
    for (key, date) in [("created", &created), ("updated", &updated)] {
        if let Some(date) = date
            && !valid_date(date)
        {
            out.push(format!("{key} is not a date: {date}"));
        }
    }
    if let (Some(created), Some(updated)) = (&created, &updated)
        && valid_date(created)
        && valid_date(updated)
        && created > updated
    {
        out.push("created is after updated");
    }

    let status = match fm.get("status") {
        None => None,
        Some(Value::Scalar(Some(status))) if schema.statuses.contains(status) => {
            Some(status.clone())
        }
        Some(value) => {
            out.push(format!("unknown status {}", shown(value)));
            None
        }
    };

    if let (Some(kind), Some(layout)) = (&kind, layout) {
        let want = schema.kind_subdirs.get(kind).map(String::as_str);
        match (layout.project, want) {
            (Some(_), Some(want)) if layout.subdir != Some(want) => {
                out.push(format!("kind {kind} belongs under {want}/"));
            }
            (Some(_), None) if layout.subdir.is_some() => {
                out.push(format!("kind {kind} belongs directly under the project"));
            }
            (None, Some(_)) => out.push(format!("kind {kind} is only valid inside a project")),
            _ => {}
        }
    }

    Fields {
        title,
        kind,
        project,
        tags,
        authors,
        created,
        updated,
        status,
    }
}

fn expect_string(fm: &Frontmatter, key: &str, out: &mut Report) -> Option<String> {
    match fm.get(key) {
        Some(Value::Scalar(Some(text))) if !text.is_empty() => Some(text.clone()),
        _ => {
            out.push(format!("{key} must be a non-empty string"));
            None
        }
    }
}

fn expect_list(fm: &Frontmatter, key: &str, out: &mut Report) -> Option<Vec<String>> {
    if let Some(Value::List(items)) = fm.get(key)
        && !items.is_empty()
        && items
            .iter()
            .all(|item| item.as_deref().is_some_and(|text| !text.is_empty()))
    {
        return Some(items.iter().flatten().cloned().collect());
    }
    out.push(format!("{key} must be a non-empty list of strings"));
    None
}

// a value as the status message prints it, a null as `null` and a list as its items joined by commas, a null item empty
fn shown(value: &Value) -> String {
    match value {
        Value::Scalar(text) => text.as_deref().unwrap_or("null").to_owned(),
        Value::List(items) => items
            .iter()
            .map(|item| item.as_deref().unwrap_or(""))
            .collect::<Vec<_>>()
            .join(","),
    }
}

// a date of the proleptic Gregorian calendar, year 0 included
pub(crate) fn valid_date(text: &str) -> bool {
    if !DATE.is_match(text) {
        return false;
    }
    let number = |range: std::ops::Range<usize>| text[range].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(5..7), number(8..10)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn check_body(lines: &[&str], body: usize, cfg: &Config, out: &mut Report) {
    let mut found = 0;
    let ranges = &cfg.schema.bad_code_points;
    let ascii_is_fine = ranges.iter().all(|&(start, _)| start > 0x7f);
    for (i, line) in lines.iter().enumerate().skip(body) {
        if ascii_is_fine && line.is_ascii() {
            continue;
        }
        for c in line.chars() {
            let point = u32::from(c);
            let bad = ranges
                .iter()
                .any(|&(start, end)| (start..=end).contains(&point));
            if bad {
                if found < SHOWN {
                    out.push(format!(
                        "disallowed code point U+{point:04x} on line {}",
                        i + 1
                    ));
                }
                found += 1;
            }
        }
    }
    if found > SHOWN {
        out.push(format!("{} more disallowed code points", found - SHOWN));
    }
    if lines[body..].iter().all(|line| trim(line).is_empty()) {
        out.push("empty body");
    }
}

fn check_links(
    path: &str,
    lines: &[&str],
    body: usize,
    known: &mut dyn FnMut(&str) -> bool,
    out: &mut Report,
) {
    for (i, line) in lines.iter().enumerate().skip(body) {
        for (target, file) in links(path, line) {
            if !known(&file) {
                out.push(format!("broken link {target} on line {}", i + 1));
            }
        }
    }
}

/// The links to markdown files in `line` of the entry at `path`, each target as written and the path it names
pub(crate) fn links<'a>(path: &str, line: &'a str) -> impl Iterator<Item = (&'a str, String)> {
    let dir = path.rfind('/').map_or("", |at| &path[..at]);
    LINK.captures_iter(line).filter_map(move |caps| {
        let target = caps.get(1).expect("the pattern has one group").as_str();
        if SCHEME.is_match(target) || target.starts_with('#') {
            return None;
        }
        let file = target.split_once('#').map_or(target, |(file, _)| file);
        file.ends_with(".md").then(|| (target, resolve(dir, file)))
    })
}

// `rel` taken from the directory `base`, where empty and `.` segments drop out and `..` above the root stays there
fn resolve(base: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = if base.is_empty() {
        Vec::new()
    } else {
        base.split('/').collect()
    };
    for segment in rel.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(segment),
        }
    }
    parts.join("/")
}

fn check_spelling(lines: &[&str], spelling: &Spelling, out: &mut Report) {
    let fixed = spelling.fix_lines(lines);
    let changed = lines
        .iter()
        .zip(&fixed)
        .enumerate()
        .filter(|(_, (line, fixed))| *line != fixed);
    for (i, _) in changed.take(SHOWN) {
        out.push_fixable(format!(
            "british spelling on line {}, run --fix-spelling",
            i + 1
        ));
    }
}

// the problems of one path, and whether any was added since it was made
struct Report<'a> {
    path: &'a str,
    problems: &'a mut Vec<Problem>,
    before: usize,
}

impl<'a> Report<'a> {
    fn new(path: &'a str, problems: &'a mut Vec<Problem>) -> Report<'a> {
        let before = problems.len();
        Report {
            path,
            problems,
            before,
        }
    }

    fn push(&mut self, msg: impl Into<String>) {
        self.add(msg.into(), false);
    }

    fn push_fixable(&mut self, msg: String) {
        self.add(msg, true);
    }

    fn add(&mut self, msg: String, fixable: bool) {
        self.problems.push(Problem {
            level: Level::Error,
            path: Some(self.path.to_owned()),
            msg,
            fixable,
        });
    }

    fn clean(&self) -> bool {
        self.problems.len() == self.before
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::problem::Level;

    fn config() -> Config {
        Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki")).unwrap()
    }

    const ENTRY: &str = "---\ntitle: Notes\nkind: fact\nproject: null\ntags: [test]\nauthors:\n  - Test Author\ncreated: 2026-01-01\nupdated: 2026-01-02\n---\n\nSome text.\n";

    // the messages of `bytes` checked at `path`, and the entry when it passed
    fn checked(path: &str, bytes: &[u8]) -> (Vec<String>, Option<Entry>) {
        let cfg = config();
        let spelling = Spelling::new(&cfg.prose).unwrap();
        let mut problems = Vec::new();
        let mut known = |target: &str| target == path;
        let entry = validate(path, bytes, &mut known, &cfg, &spelling, &mut problems);
        for problem in &problems {
            assert_eq!(problem.level, Level::Error, "{problem}");
            assert_eq!(problem.path.as_deref(), Some(path), "{problem}");
        }
        (problems.into_iter().map(|p| p.msg).collect(), entry)
    }

    #[test]
    fn valid_entry_passes() {
        let (msgs, entry) = checked("global/notes.md", ENTRY.as_bytes());
        assert_eq!(msgs, Vec::<String>::new());
        let entry = entry.unwrap();
        assert_eq!(entry.title, "Notes");
        assert_eq!(entry.project, None);
    }

    #[test]
    fn non_utf8_is_reported() {
        let mut bytes = ENTRY.as_bytes().to_vec();
        bytes.insert(bytes.len() - 2, 0xff);
        // one problem, without the layout rules the path breaks
        for path in ["global/notes.md", "global/Bad-Name.md"] {
            let (msgs, entry) = checked(path, &bytes);
            assert_eq!(msgs, ["not valid utf-8"], "{path}");
            assert_eq!(entry, None);
        }
    }

    #[test]
    fn crlf_is_reported() {
        let crlf = ENTRY.replace('\n', "\r\n");
        let (msgs, entry) = checked("global/notes.md", crlf.as_bytes());
        assert_eq!(msgs, ["line endings must be LF"]);
        assert_eq!(entry, None);
        // the lines are checked without the carriage return, so a second fault reads as itself
        let unknown = crlf.replace("kind: fact", "kind: essay");
        let (msgs, _) = checked("global/notes.md", unknown.as_bytes());
        assert_eq!(msgs, ["line endings must be LF", "unknown kind essay"]);
        // a carriage return without a newline is part of its line
        let lone = ENTRY.replace("Some text.", "Some\rtext.");
        let (msgs, entry) = checked("global/notes.md", lone.as_bytes());
        assert_eq!(msgs, Vec::<String>::new());
        assert!(entry.is_some());
    }

    #[test]
    fn idea_named_like_project() {
        let paths = [
            "ideas/alpha/readme.md",
            "ideas/alpha/plans/plan_one.md",
            "ideas/beta.md",
            "ideas/gamma/readme.md",
            "projects/alpha/readme.md",
            "projects/beta/readme.md",
            "projects/gamma.md",
        ];
        let problems = name_clashes(&paths);
        assert_eq!(
            problems.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["ideas/alpha: idea shares its name with projects/alpha, move it there or rename it"]
        );
        assert_eq!(problems[0].level, Level::Error);
    }

    #[test]
    fn dates_follow_the_calendar() {
        for (date, valid) in [
            ("2026-01-31", true),
            ("2024-02-29", true),
            ("2000-02-29", true),
            ("0000-02-29", true),
            ("9999-12-31", true),
            ("2026-02-29", false),
            ("1900-02-29", false),
            ("2026-04-31", false),
            ("2026-13-01", false),
            ("2026-00-10", false),
            ("2026-01-00", false),
            ("2026-1-01", false),
            ("2026-01-01 ", false),
            ("\u{663}026-01-01", false),
        ] {
            assert_eq!(valid_date(date), valid, "{date}");
        }
    }

    #[test]
    fn links_resolve_against_the_directory() {
        assert_eq!(
            resolve("projects/alpha", "../beta/readme.md"),
            "projects/beta/readme.md"
        );
        assert_eq!(resolve("", "./global//notes.md"), "global/notes.md");
        assert_eq!(resolve("global", "/readme.md"), "global/readme.md");
        assert_eq!(resolve("global", "../../../readme.md"), "readme.md");
    }

    #[test]
    fn status_message_prints_every_value_shape() {
        let base = ENTRY.replace(
            "updated: 2026-01-02\n",
            "updated: 2026-01-02\nstatus: STATUS\n",
        );
        for (status, msg) in [
            ("open", "unknown status open"),
            ("null", "unknown status null"),
            ("[a, null, b]", "unknown status a,,b"),
        ] {
            let text = base.replace("STATUS", status);
            let (msgs, _) = checked("global/notes.md", text.as_bytes());
            assert_eq!(msgs, [msg], "{status}");
        }
        let text = base.replace("status: STATUS\n", "status:\n");
        let (msgs, _) = checked("global/notes.md", text.as_bytes());
        assert_eq!(msgs, ["empty value for status", "unknown status "]);
    }

    #[test]
    fn links_outside_the_body_and_skipped_targets() {
        let text = ENTRY.replace(
            "Some text.",
            "[a](https://example.com/a.md) [b](#x) [c](x.png) [d](mailto:a.md) [e](a.md#x)\n[f](notes.md#y) [g](./notes.md)",
        );
        let (msgs, _) = checked("global/notes.md", text.as_bytes());
        assert_eq!(msgs, ["broken link a.md#x on line 12"]);
    }
}
