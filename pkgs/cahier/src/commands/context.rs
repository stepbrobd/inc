//! `cahier context`

use std::env;
use std::ffi::OsStr;
use std::path::Path;

use anyhow::{Context as _, bail};
use serde::Serialize;

use super::emit;
use super::list::{Row, known};
use super::read::{self, Item};
use crate::cli::ContextArgs;
use crate::config::Config;
use crate::entry::{Entry, entries, frontmatter, trim};
use crate::exit::{Exit, Usage};
use crate::git::{Git, Run};
use crate::sections;
use crate::shell::command;
use crate::snapshot::Snapshot;
use crate::sync::auto;

/// Bytes of the whole output
const BUDGET: usize = 8192;

/// Entries the list of recent ones shows
const RECENT: usize = 10;

/// Bytes of a first paragraph, past which it is cut
const PARAGRAPH: usize = 2048;

const NO_CARD: &str = "No project card for this directory";

const PREFERENCE: &str = "preference";

/// The output, as the JSON output shows it and the text output prints it
#[derive(Serialize)]
struct Context<'a> {
    sync: &'a str,
    /// Why no project is shown
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    project: Option<Project<'a>>,
    global: Part<Named<'a>>,
}

#[derive(Serialize)]
struct Project<'a> {
    name: &'a str,
    card: Digest<'a>,
    /// The card of the component the working directory is in
    component: Option<Digest<'a>>,
    /// Every component card of the project
    components: Part<Named<'a>>,
    /// The project's preference entries, left out when there are none
    #[serde(skip_serializing_if = "Part::is_empty")]
    preferences: Part<Named<'a>>,
    counts: Vec<Count<'a>>,
    /// The project's entries other than its cards and preferences, most recently updated first
    recent: Part<Row<'a>>,
}

/// A card's header, its first paragraph and the outline of `read`
#[derive(Serialize)]
struct Digest<'a> {
    path: &'a str,
    title: Option<&'a str>,
    kind: Option<&'a str>,
    status: Option<&'a str>,
    size: usize,
    lines: usize,
    /// Cut past [`PARAGRAPH`] bytes, which ` ...` then ends
    paragraph: String,
    outline: Part<Item>,
}

#[derive(Serialize)]
struct Named<'a> {
    path: &'a str,
    title: Option<&'a str>,
}

#[derive(Serialize)]
struct Count<'a> {
    kind: &'a str,
    count: usize,
}

/// A list that is cut from its end, by its own limit or for the budget
#[derive(Serialize)]
struct Part<T> {
    items: Vec<T>,
    /// Items left out
    dropped: usize,
    /// How to see every item
    more: String,
}

impl<T> Part<T> {
    fn new(mut items: Vec<T>, limit: usize, more: String) -> Part<T> {
        let dropped = items.len().saturating_sub(limit);
        items.truncate(limit);
        Part {
            items,
            dropped,
            more,
        }
    }

    fn is_empty(&self) -> bool {
        self.items.is_empty() && self.dropped == 0
    }
}

// the lists the budget cuts, whatever their items
trait Cut {
    fn len(&self) -> usize;
    /// Drops the last item
    fn pop(&mut self);
}

impl<T> Cut for Part<T> {
    fn len(&self) -> usize {
        self.items.len()
    }

    fn pop(&mut self) {
        self.dropped += usize::from(self.items.pop().is_some());
    }
}

/// Prints what a session in a project starts from, in 8192 bytes
///
/// The project is the argument, else the name of the checkout's main worktree, else the checkout's own directory name,
/// the first of these that has a card. The component is the longest leading part of the working directory's path
/// inside its checkout that has a card below the project. Past the budget the longest list loses its last item until
/// the output fits.
///
/// The sync comes first, see [`auto::line`], since it may bring newer entries.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &ContextArgs) -> anyhow::Result<Exit> {
    let sync = auto::line(&Git::new(root), root, cfg);
    let snapshot = Snapshot::from_worktree(root, cfg)?;
    let has = |path: &str| snapshot.bytes(path).is_some();
    if let Some(name) = &args.project
        && !has(&card_path(name))
    {
        return Err(Usage(format!("No project card at {}", card_path(name))).into());
    }
    let cwd = env::current_dir().context("Cannot read the working directory")?;
    let checkout = checkout(&cwd)?;
    let name = match (&args.project, &checkout) {
        (Some(name), _) => Some(name.clone()),
        (None, Some(checkout)) => checkout
            .names
            .iter()
            .find(|name| has(&card_path(name)))
            .cloned(),
        (None, None) => None,
    };
    let entries = entries(&snapshot, cfg)?;
    let live: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.hidden().is_none())
        .collect();
    let project = match &name {
        Some(name) => {
            let prefix = checkout.as_ref().map_or("", |c| c.prefix.as_str());
            let component = component(name, prefix, has)
                .map(|path| digest(&snapshot, &entries, &path))
                .transpose()?;
            let card = digest(&snapshot, &entries, &card_path(name))?;
            Some(project(name, card, component, &live, cfg))
        }
        None => None,
    };
    let mut global: Vec<&Entry> = live
        .iter()
        .copied()
        .filter(|entry| entry.path.starts_with("global/"))
        .collect();
    // stable, so each group keeps its path order, and a cut takes the other kinds first
    global.sort_by_key(|entry| entry.kind != PREFERENCE);
    let mut context = Context {
        sync: &sync,
        note: project.is_none().then_some(NO_CARD),
        project,
        global: Part::new(
            global.into_iter().map(named).collect(),
            usize::MAX,
            format!("{} | grep '^global/'", command(&["list", "--all"])),
        ),
    };
    loop {
        let out = if json {
            serde_json::to_string(&context)? + "\n"
        } else {
            context.text()
        };
        if out.len() <= BUDGET || !context.cut() {
            emit(&out)?;
            return Ok(Exit::Ok);
        }
    }
}

fn card_path(name: &str) -> String {
    format!("projects/{name}/readme.md")
}

/// Where the working directory sits in its git checkout
struct Checkout {
    /// The names the project may have, the main worktree's directory name first, then the checkout's own
    names: Vec<String>,
    /// The working directory's path inside the checkout, with a trailing `/` unless empty
    prefix: String,
}

// the checkout around `cwd`, `None` where git finds none
fn checkout(cwd: &Path) -> anyhow::Result<Option<Checkout>> {
    let args = [
        "rev-parse",
        "--path-format=absolute",
        "--show-toplevel",
        "--show-prefix",
        "--git-common-dir",
    ];
    let out = Git::new(cwd).out(&args, Run::default())?;
    if out.code != 0 {
        // anything but the plain answer outside a repository is worth seeing
        if !out.stderr.contains("not a git repository") {
            eprintln!("{}", out.stderr.trim_end());
        }
        return Ok(None);
    }
    let text =
        String::from_utf8(out.stdout).context("git rev-parse printed a path that is not UTF-8")?;
    let [toplevel, prefix, common] = text.lines().collect::<Vec<_>>()[..] else {
        bail!("Unexpected output from git rev-parse: {text:?}");
    };
    let name = |path: &Path| path.file_name()?.to_str().map(str::to_owned);
    let common = Path::new(common);
    // a main worktree holds the common directory as its .git, which a bare repository or a submodule does not
    let main = common
        .file_name()
        .filter(|&file| file == OsStr::new(".git"))
        .and_then(|_| common.parent().and_then(name));
    Ok(Some(Checkout {
        names: main.into_iter().chain(name(Path::new(toplevel))).collect(),
        prefix: prefix.to_owned(),
    }))
}

// the card of the longest leading part of `prefix` that has one below the project
fn component(name: &str, prefix: &str, has: impl Fn(&str) -> bool) -> Option<String> {
    let parts: Vec<&str> = prefix.split('/').filter(|part| !part.is_empty()).collect();
    (1..=parts.len())
        .rev()
        .map(|n| format!("projects/{name}/{}/readme.md", parts[..n].join("/")))
        .find(|path| has(path))
}

fn project<'a>(
    name: &'a str,
    card: Digest<'a>,
    component: Option<Digest<'a>>,
    live: &[&'a Entry],
    cfg: &'a Config,
) -> Project<'a> {
    let own: Vec<&Entry> = live
        .iter()
        .copied()
        .filter(|entry| entry.project.as_deref() == Some(name))
        .collect();
    let is_card = |entry: &Entry| entry.path.ends_with("/readme.md");
    let is_preference = |entry: &Entry| entry.kind == PREFERENCE;
    let named_by = |keep: &dyn Fn(&Entry) -> bool| {
        own.iter()
            .copied()
            .filter(|entry| keep(entry))
            .map(named)
            .collect()
    };
    let components = named_by(&|entry| is_card(entry) && entry.path != card.path);
    let preferences = named_by(&is_preference);
    let counts = cfg
        .schema
        .kinds
        .iter()
        .map(|kind| Count {
            kind,
            count: own.iter().filter(|entry| &entry.kind == kind).count(),
        })
        .filter(|count| count.count > 0)
        .collect();
    let mut recent: Vec<&Entry> = own
        .into_iter()
        .filter(|entry| !is_card(entry) && !is_preference(entry))
        .collect();
    newest_first(&mut recent);
    Project {
        name,
        card,
        component,
        components: Part::new(
            components,
            usize::MAX,
            format!(
                "{} | grep '/readme.md '",
                command(&["list", "-p", name, "--all"])
            ),
        ),
        preferences: Part::new(
            preferences,
            usize::MAX,
            command(&["list", "-p", name, "--kind", PREFERENCE]),
        ),
        counts,
        recent: Part::new(
            recent.into_iter().map(Row::of).collect(),
            RECENT,
            command(&["list", "-p", name]),
        ),
    }
}

// by `updated`, then by `created`, newest first, then by path
fn newest_first(entries: &mut [&Entry]) {
    entries
        .sort_by(|a, b| (&b.updated, &b.created, &a.path).cmp(&(&a.updated, &a.created, &b.path)));
}

fn named(entry: &Entry) -> Named<'_> {
    Named {
        path: &entry.path,
        title: known(&entry.title),
    }
}

// the digest of the entry at `path`, whose frontmatter is read as far as it goes
fn digest<'a>(snapshot: &Snapshot, entries: &'a [Entry], path: &str) -> anyhow::Result<Digest<'a>> {
    let entry = entries
        .iter()
        .find(|entry| entry.path == path)
        .with_context(|| format!("{path} is not an entry"))?;
    let bytes = snapshot
        .bytes(path)
        .with_context(|| format!("The snapshot lists {path} without its bytes"))?;
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text.lines().collect();
    // problems are left to check, whatever is known is shown
    let body = frontmatter::parse(&entry.path, &lines, &mut Vec::new()).map_or(0, |(_, body)| body);
    let (items, dropped) = read::outline(&lines, sections::split(&lines, body));
    Ok(Digest {
        path: &entry.path,
        title: known(&entry.title),
        kind: known(&entry.kind),
        status: entry.status.as_deref(),
        size: text.len(),
        lines: lines.len(),
        paragraph: paragraph(&lines[body..]),
        outline: Part {
            items,
            dropped,
            more: read::more(&entry.path),
        },
    })
}

// the first run of lines that are neither blank nor headings, cut past `PARAGRAPH` bytes
fn paragraph(body: &[&str]) -> String {
    let skip = |line: &str| trim(line).is_empty() || line.trim_start().starts_with('#');
    let text = body
        .iter()
        .copied()
        .skip_while(|line| skip(line))
        .take_while(|line| !skip(line))
        .collect::<Vec<_>>()
        .join("\n");
    if text.len() <= PARAGRAPH {
        return text;
    }
    let mut end = PARAGRAPH;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} ...", &text[..end])
}

impl Context<'_> {
    // the lists the budget cuts, in the order of the output
    fn parts(&mut self) -> Vec<&mut dyn Cut> {
        let mut parts: Vec<&mut dyn Cut> = Vec::new();
        if let Some(project) = &mut self.project {
            parts.push(&mut project.card.outline);
            if let Some(component) = &mut project.component {
                parts.push(&mut component.outline);
            }
            parts.push(&mut project.components);
            parts.push(&mut project.preferences);
            parts.push(&mut project.recent);
        }
        parts.push(&mut self.global);
        parts
    }

    // drops the last item of the longest list, of the later one on a tie, false when every list is empty
    fn cut(&mut self) -> bool {
        // max_by_key returns the last of equal elements
        let longest = self.parts().into_iter().max_by_key(|part| part.len());
        let longest = longest.filter(|part| part.len() > 0);
        longest.map(Cut::pop).is_some()
    }

    fn text(&self) -> String {
        let mut out = format!("Sync: {}\n\n", self.sync);
        if let Some(note) = self.note {
            out.push_str(&format!("{note}\n\n"));
        }
        if let Some(project) = &self.project {
            for digest in std::iter::once(&project.card).chain(&project.component) {
                digest.text(&mut out);
                out.push('\n');
            }
            list(&mut out, "Components", &project.components, "cards", |c| {
                c.text()
            });
            out.push('\n');
            if !project.preferences.is_empty() {
                list(
                    &mut out,
                    "Preferences",
                    &project.preferences,
                    "preferences",
                    |p| p.text(),
                );
                out.push('\n');
            }
            let counts: Vec<String> = project
                .counts
                .iter()
                .map(|c| format!("{} {}", c.count, c.kind))
                .collect();
            out.push_str(&format!("Entries: {}\n", or_none(&counts.join(", "))));
            list(
                &mut out,
                "Recently updated",
                &project.recent,
                "entries, --kind or --since narrows them",
                Row::text,
            );
            out.push('\n');
        }
        list(&mut out, "Global", &self.global, "entries", |g| g.text());
        out
    }
}

impl Digest<'_> {
    // the header of `read`, the paragraph and the outline of `read`
    fn text(&self, out: &mut String) {
        out.push_str(&read::header(
            self.path,
            self.title,
            self.kind,
            self.status,
            self.size,
            self.lines,
        ));
        if !self.paragraph.is_empty() {
            out.push_str(&format!("{}\n", self.paragraph));
        }
        out.push_str(&read::outline_text(
            self.path,
            &self.outline.items,
            self.outline.dropped,
        ));
    }
}

impl Named<'_> {
    fn text(&self) -> String {
        match self.title {
            Some(title) => format!("{}  {title}", self.path),
            None => self.path.to_owned(),
        }
    }
}

// a label and the items below it, `label: none` when there are none, and the command for the rest of a cut list
fn list<T>(out: &mut String, label: &str, part: &Part<T>, noun: &str, line: impl Fn(&T) -> String) {
    if part.is_empty() {
        out.push_str(&format!("{label}: none\n"));
        return;
    }
    out.push_str(&format!("{label}:\n"));
    for item in &part.items {
        out.push_str(&line(item));
        out.push('\n');
    }
    if part.dropped > 0 {
        out.push_str(&format!("{} more {noun}: {}\n", part.dropped, part.more));
    }
}

fn or_none(text: &str) -> &str {
    if text.is_empty() { "none" } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paragraph_is_cut_at_a_char_boundary() {
        // two bytes per char, so the limit falls inside one when the text starts one byte off
        let text = format!("x{}", "\u{e9}".repeat(PARAGRAPH));
        let cut = paragraph(&[&text]);
        assert!(cut.ends_with("\u{e9} ..."), "{cut}");
        assert_eq!(cut.len(), PARAGRAPH - 1 + " ...".len());
    }
}
