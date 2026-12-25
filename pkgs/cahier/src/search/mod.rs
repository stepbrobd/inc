//! The search index over the entries of a worktree

pub mod analyzer;
pub mod cache;
pub mod query;
pub mod schema;
mod words;

use std::env;
use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, bail};
use tantivy::{Index, Searcher};

use crate::config::Config;
use schema::Fields;

// how long an update waits for one in another process
const WAIT: Duration = Duration::from_secs(10);

/// An index as of one commit
pub struct SearchIndex {
    pub index: Index,
    pub searcher: Searcher,
    pub fields: Fields,
}

/// The result of [`SearchIndex::open`]
pub struct Opened {
    pub index: SearchIndex,
    /// What the index leaves out, for the caller to print
    pub warnings: Vec<String>,
}

impl SearchIndex {
    /// The index of the worktree at `root`, updated first with what changed since the last call, or built
    ///
    /// The index lives in the cache directory of the user, see [`cache::cache_dir`]. When another process updates it
    /// for more than 10 seconds, the result is the last commit with a warning.
    pub fn open(root: &Path, cfg: &Config) -> anyhow::Result<Opened> {
        let xdg = env::var_os("XDG_CACHE_HOME").filter(|dir| Path::new(dir).is_absolute());
        let home = env::var_os("HOME").filter(|home| !home.is_empty());
        if xdg.is_none() && home.is_none() {
            bail!("Neither XDG_CACHE_HOME nor HOME is set, one has to hold the search cache");
        }
        let root = fs::canonicalize(root)
            .with_context(|| format!("Cannot resolve the root {}", root.display()))?;
        let home = home.unwrap_or_default();
        let dir = cache::cache_dir(xdg.as_deref(), Path::new(&home), &root);
        cache::open(&dir, &root, cfg, WAIT)
    }
}
