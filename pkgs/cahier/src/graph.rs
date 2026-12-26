//! The links between the entries of a snapshot, in both directions

use std::collections::{BTreeMap, HashMap};

use anyhow::Context;

use crate::commands::list;
use crate::config::Config;
use crate::entry::{Entry, frontmatter, links};
use crate::snapshot::Snapshot;

/// Entries and the links between them, where an entry is named by its position in `entries`
///
/// Links to anything that is no entry and links of an entry to itself are left out.
#[derive(Debug)]
pub struct Graph {
    /// In path order
    pub entries: Vec<Entry>,
    /// What each entry links to, one [`Link`] for each target in path order
    pub to: Vec<Vec<Link>>,
    /// What links to each entry, the same links from the other end
    pub from: Vec<Vec<Link>>,
}

/// One end of a link
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Link {
    /// The entry at the other end
    pub entry: usize,
    /// How often the one links to the other
    pub count: usize,
}

/// An entry that links lead to
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub entry: usize,
    /// Links on the shortest way there
    pub depth: usize,
    /// The entry before it on that way
    pub via: usize,
}

impl Graph {
    /// The graph of every entry of `snapshot`, those with a broken frontmatter included
    pub fn read(snapshot: &Snapshot, cfg: &Config) -> anyhow::Result<Graph> {
        let entries = list::entries(snapshot, cfg)?;
        let at: HashMap<&str, usize> = entries
            .iter()
            .enumerate()
            .map(|(i, entry)| (entry.path.as_str(), i))
            .collect();
        let mut to = Vec::with_capacity(entries.len());
        let mut from = vec![Vec::new(); entries.len()];
        for (i, Entry { path, .. }) in entries.iter().enumerate() {
            let bytes = snapshot
                .bytes(path)
                .with_context(|| format!("The snapshot lists {path} without its bytes"))?;
            let text = String::from_utf8_lossy(bytes);
            let lines: Vec<&str> = text.split('\n').collect();
            let body = frontmatter::parse(path, &lines, &mut Vec::new()).map_or(0, |(_, at)| at);
            let mut counts = BTreeMap::new();
            for (_, file) in lines[body..].iter().flat_map(|line| links(path, line)) {
                if let Some(&target) = at.get(file.as_str())
                    && target != i
                {
                    *counts.entry(target).or_default() += 1;
                }
            }
            for (&target, &count) in &counts {
                from[target].push(Link { entry: i, count });
            }
            let link = |(entry, count)| Link { entry, count };
            to.push(counts.into_iter().map(link).collect());
        }
        Ok(Graph { entries, to, from })
    }

    /// The position of the entry at `path`
    pub fn find(&self, path: &str) -> Option<usize> {
        self.entries
            .binary_search_by(|entry| entry.path.as_str().cmp(path))
            .ok()
    }
}

/// The entries that at most `depth` of `links` lead to from `start`, nearest first
///
/// `links` is [`Graph::to`] or [`Graph::from`]. Each entry comes once, and `start` does not.
pub fn walk(links: &[Vec<Link>], start: usize, depth: usize) -> Vec<Step> {
    let mut seen = vec![false; links.len()];
    seen[start] = true;
    let mut steps: Vec<Step> = Vec::new();
    let (mut via, mut above, mut next) = (start, 0, 0);
    while above < depth {
        for link in &links[via] {
            if !std::mem::replace(&mut seen[link.entry], true) {
                steps.push(Step {
                    entry: link.entry,
                    depth: above + 1,
                    via,
                });
            }
        }
        let Some(step) = steps.get(next) else {
            break;
        };
        (via, above, next) = (step.entry, step.depth, next + 1);
    }
    steps
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    #[test]
    fn links_in_both_directions() {
        let dir = tempfile::TempDir::new().unwrap();
        for (path, text) in [
            (
                "a.md",
                "[b](x/b.md) [b](./x/b.md#part) [self](a.md)\n[c](c.md)",
            ),
            (
                "c.md",
                "---\ntitle: C\n---\n[d](x/d.md) [web](https://example.com/a.md) [none](gone.md) [file](x.txt)",
            ),
            ("x/b.md", "[a](../a.md)"),
            ("x/d.md", "[a](../a.md)"),
        ] {
            let path = dir.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let wiki = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki");
        let cfg = Config::load(&wiki).unwrap();
        let graph = Graph::read(&Snapshot::from_worktree(dir.path(), &cfg).unwrap(), &cfg).unwrap();
        let [a, c, b, d] = ["a.md", "c.md", "x/b.md", "x/d.md"].map(|p| graph.find(p).unwrap());
        let link = |entry, count| Link { entry, count };
        assert_eq!(graph.to[a], [link(c, 1), link(b, 2)]);
        assert_eq!(graph.to[c], [link(d, 1)]);
        assert_eq!(graph.from[a], [link(b, 1), link(d, 1)]);
        assert_eq!(graph.from[b], [link(a, 2)]);

        let step = |entry, depth, via| Step { entry, depth, via };
        assert_eq!(walk(&graph.to, a, 1), [step(c, 1, a), step(b, 1, a)]);
        // the way back to a is left out
        let all = [step(c, 1, a), step(b, 1, a), step(d, 2, c)];
        assert_eq!(walk(&graph.to, a, 5), all);
    }
}
