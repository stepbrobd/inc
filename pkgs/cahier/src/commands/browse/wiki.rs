//! What the browser reads of the wiki

use std::cmp::Reverse;
use std::path::Path;

use crate::config::Config;
use crate::entry::Entry;
use crate::graph::{Graph, Link};
use crate::search::SearchIndex;
use crate::snapshot::Snapshot;

/// The entries as of the last read
pub(super) struct Wiki {
    pub index: SearchIndex,
    pub graph: Graph,
    pub warning: Option<String>,
}

impl Wiki {
    pub(super) fn read(root: &Path, cfg: &Config, cache: &Path) -> anyhow::Result<Wiki> {
        let opened = SearchIndex::open_in(cache, root, cfg)?;
        Ok(Wiki {
            index: opened.index,
            graph: Graph::read(&Snapshot::from_worktree(root, cfg)?, cfg)?,
            warning: opened.warnings.into_iter().next(),
        })
    }

    /// What links to the entry at `path` and what it links to, its own project first, then by project and the newest
    /// first
    pub(super) fn neighbors(&self, path: &str) -> [Vec<Neighbor>; 2] {
        let Graph { entries, to, from } = &self.graph;
        let Some(center) = self.graph.find(path) else {
            return Default::default();
        };
        let sides = [&from[center], &to[center]];
        [0, 1].map(|side| {
            let neighbor = |link: &Link| Neighbor {
                entry: entries[link.entry].clone(),
                both: sides[1 - side].iter().any(|back| back.entry == link.entry),
            };
            let mut column: Vec<Neighbor> = sides[side].iter().map(neighbor).collect();
            column.sort_by_cached_key(|Neighbor { entry, .. }| {
                let project = entry.project.clone();
                let other = project != entries[center].project;
                (other, project, Reverse(entry.updated.clone()))
            });
            column
        })
    }
}

pub(super) struct Neighbor {
    pub entry: Entry,
    /// Whether it links to the center and the center to it
    pub both: bool,
}
