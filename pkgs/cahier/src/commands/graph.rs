//! `cahier graph`

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::Serialize;
use serde_json::json;

use super::emit;
use super::list::{Row, has_dir, past_the_end, print_page};
use super::read::entry_path;
use crate::cli::{GraphArgs, PageArgs, cahier, quote};
use crate::config::Config;
use crate::exit::Exit;
use crate::graph::{Graph, Step, walk};
use crate::snapshot::Snapshot;

// rows of each part of the summary
const ROWS: usize = 15;

/// One entry in the JSON output
#[derive(Serialize)]
struct Node<'a> {
    #[serde(flatten)]
    row: Row<'a>,
    project: Option<&'a str>,
    tags: &'a [String],
    /// Entries it links to, in the whole wiki
    links_to: usize,
    /// Entries that link to it, in the whole wiki
    linked_from: usize,
}

/// The entries and links to show, those of the whole wiki, of a project or around an entry
struct Part<'a> {
    graph: &'a Graph,
    /// In path order
    nodes: Vec<usize>,
    /// Source, target and count
    edges: Vec<[usize; 3]>,
}

impl<'a> Part<'a> {
    // the entries that `keep` holds for and the links between them that `shown` holds for
    fn of(
        graph: &'a Graph,
        keep: impl Fn(usize) -> bool,
        shown: impl Fn(usize, usize) -> bool,
    ) -> Part<'a> {
        let nodes: Vec<usize> = (0..graph.entries.len()).filter(|&i| keep(i)).collect();
        let edges = nodes
            .iter()
            .flat_map(|&i| graph.to[i].iter().map(move |to| [i, to.entry, to.count]))
            .filter(|&[from, to, _]| keep(to) && shown(from, to))
            .collect();
        Part {
            graph,
            nodes,
            edges,
        }
    }

    // the entry at `start` and those that `steps` lead to
    fn around(graph: &'a Graph, start: usize, steps: impl Iterator<Item = &'a Step>) -> Part<'a> {
        let mut near = vec![false; graph.entries.len()];
        near[start] = true;
        steps.for_each(|step| near[step.entry] = true);
        Part::of(graph, |i| near[i], |_, _| true)
    }

    fn nodes(&self) -> impl Iterator<Item = Node<'a>> {
        let graph = self.graph;
        self.nodes.iter().map(move |&i| Node {
            row: Row::of(&graph.entries[i]),
            project: graph.entries[i].project.as_deref(),
            tags: &graph.entries[i].tags,
            links_to: graph.to[i].len(),
            linked_from: graph.from[i].len(),
        })
    }

    // one line of JSON for each node and then for each edge
    fn json(&self) -> anyhow::Result<Vec<String>> {
        let path = |i: usize| &self.graph.entries[i].path;
        let edges = self.edges.iter().map(|&[from, to, links]| {
            Ok(json!({"from": path(from), "to": path(to), "links": links}).to_string())
        });
        self.nodes()
            .map(|node| Ok(serde_json::to_string(&node)?))
            .chain(edges)
            .collect()
    }
}

/// Shows what an entry links to and what links to it, or the whole wiki or one project in short
///
/// The JSON output is one object per entry and then one per link, and both it and the links of an entry come in pages
/// as those of `list` do.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &GraphArgs) -> anyhow::Result<Exit> {
    let snapshot = Snapshot::from_worktree(root, cfg)?;
    let project = args.project.as_deref();
    if let Some(name) = project
        && (name.contains('/') || !has_dir(&snapshot, name))
    {
        eprintln!("No project or idea named {name}");
        return Ok(Exit::Usage);
    }
    let canonical = fs::canonicalize(root)
        .with_context(|| format!("Cannot resolve the root {}", root.display()))?;
    let named = |path: &PathBuf| entry_path(&canonical, &snapshot, &path.to_string_lossy());
    let path = match args.path.as_ref().map(named).transpose() {
        Ok(path) => path,
        Err(msg) => {
            eprintln!("{msg}");
            return Ok(Exit::Usage);
        }
    };
    let graph = Graph::read(&snapshot, cfg)?;
    let start = path.as_deref().and_then(|path| graph.find(path));
    let inside = |i: usize| project.is_none() || graph.entries[i].project.as_deref() == project;

    let mut command = format!("{} graph", cahier());
    let (mut to, mut from) = (Vec::new(), Vec::new());
    let part = if let (Some(start), Some(path)) = (start, &path) {
        command.push_str(&format!(" {} --depth {}", quote(path), args.depth));
        to = walk(&graph.to, start, args.depth.into());
        from = walk(&graph.from, start, args.depth.into());
        Part::around(&graph, start, to.iter().chain(&from))
    } else {
        if let Some(name) = project {
            command.push_str(&format!(" -p {}", quote(name)));
        }
        let ends = |i: usize| graph.to[i].iter().chain(&graph.from[i]);
        Part::of(
            &graph,
            |i| inside(i) || ends(i).any(|end| inside(end.entry)),
            |from, to| inside(from) || inside(to),
        )
    };

    if json {
        print_page(
            &part.json()?,
            "entries and links",
            &args.page,
            json,
            &command,
        )?;
    } else if let Some(start) = start {
        emit(&header(&graph, start))?;
        let rows: Vec<String> = [("->", to), ("<-", from)]
            .iter()
            .flat_map(|(arrow, steps)| rows(&graph, arrow, steps))
            .collect();
        print_page(&rows, "entries", &args.page, json, &command)?;
    } else {
        emit(&summary(&part, inside, &args.page, &command))?;
    }
    Ok(Exit::Ok)
}

fn header(graph: &Graph, at: usize) -> String {
    format!(
        "== {}\nLinks to {} (->), linked from {} (<-)\n",
        Row::of(&graph.entries[at]).text(),
        graph.to[at].len(),
        graph.from[at].len()
    )
}

// a line for each of `steps`, those one link away first and stale ones last among their like
fn rows(graph: &Graph, arrow: &str, steps: &[Step]) -> Vec<String> {
    let mut steps = steps.to_vec();
    steps.sort_by_key(|step| {
        (
            step.depth,
            graph.entries[step.entry].hidden().is_some(),
            step.entry,
        )
    });
    let row = |step: &Step| {
        let row = Row::of(&graph.entries[step.entry]).text();
        match step.depth {
            1 => format!("{arrow}  {row}"),
            depth => format!(
                "{arrow}{depth} {row}  (via {})",
                graph.entries[step.via].path
            ),
        }
    };
    steps.iter().map(row).collect()
}

// the most linked entries, the links between projects and the entries without a link to them, a few rows of each
fn summary(part: &Part, inside: impl Fn(usize) -> bool, page: &PageArgs, command: &str) -> String {
    let graph = part.graph;
    let own = || part.nodes.iter().copied().filter(|&i| inside(i));
    let count = |i: usize| graph.from[i].len();
    let mut linked: Vec<usize> = own().filter(|&i| count(i) > 0).collect();
    linked.sort_by_key(|&i| Reverse(count(i)));
    let linked = linked
        .iter()
        .map(|&i| format!("{:5}  {}", count(i), Row::of(&graph.entries[i]).text()));

    let mut between: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for &[from, to, links] in &part.edges {
        let project = |i: usize| graph.entries[i].project.as_deref();
        if let (Some(from), Some(to)) = (project(from), project(to))
            && from != to
        {
            *between.entry((from, to)).or_default() += links;
        }
    }
    let mut between: Vec<_> = between.into_iter().collect();
    between.sort_by_key(|&(_, links)| Reverse(links));
    let between = between
        .iter()
        .map(|((from, to), links)| format!("{links:5}  {from} -> {to}"));

    let alone = own()
        .filter(|&i| count(i) == 0 && graph.entries[i].hidden().is_none())
        .map(|i| Row::of(&graph.entries[i]).text());

    let parts: [(&str, Vec<String>); 3] = [
        ("Most linked, by entries that link there", linked.collect()),
        ("Links between projects", between.collect()),
        ("Nothing links to, stale ones left out", alone.collect()),
    ];
    let longest = parts.iter().map(|(_, rows)| rows.len()).max().unwrap_or(0);
    let shown = if page.all { longest } else { ROWS };
    let others = match part.nodes.len() - own().count() {
        0 => String::new(),
        n => format!(" and {n} linked with them"),
    };
    let mut out = format!(
        "{} entries{others}, {} links\n",
        own().count(),
        part.edges.len()
    );
    if page.offset > 0 && page.offset >= longest {
        return past_the_end(page.offset, longest, "rows");
    }
    for (what, rows) in &parts {
        out.push_str(&format!("\n{what} ({}):\n", rows.len()));
        for row in rows.iter().skip(page.offset).take(shown) {
            out.push_str(&format!("{row}\n"));
        }
    }
    let next = page.offset.saturating_add(shown);
    if next < longest {
        out.push_str(&format!("\nMore: {command} --offset {next}\n"));
    }
    out
}
