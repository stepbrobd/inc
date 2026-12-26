//! The search index over the entries of a worktree

pub mod analyzer;
pub mod cache;
pub mod query;
pub mod schema;
mod words;

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context;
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
    /// The index lives in the cache directory of the user, see `cache_dir`. When another process updates it
    /// for more than 10 seconds, the result is the last commit with a warning.
    pub fn open(root: &Path, cfg: &Config) -> anyhow::Result<Opened> {
        let (root, dir) = cache_dir(root)?;
        SearchIndex::open_in(&dir, &root, cfg)
    }

    /// [`SearchIndex::open`] with the index in `dir` and a canonical `root`
    pub(crate) fn open_in(dir: &Path, root: &Path, cfg: &Config) -> anyhow::Result<Opened> {
        cache::open(dir, root, cfg, WAIT)
    }
}

/// The canonical form of `root` and the cache directory of the wiki there
///
/// It is below `$XDG_CACHE_HOME`, else below `$HOME/.cache`, on every platform. Its name is the path of the root
/// without the leading `/` and with `%` for every other one.
pub(crate) fn cache_dir(root: &Path) -> anyhow::Result<(PathBuf, PathBuf)> {
    let xdg = env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
    let home = env::var_os("HOME").filter(|home| !home.is_empty());
    // the XDG base directory specification has a relative path ignored
    let base = xdg
        .filter(|dir| dir.is_absolute())
        .or_else(|| Some(Path::new(&home?).join(".cache")))
        .context("Neither XDG_CACHE_HOME nor HOME is set, one has to hold the cache")?;
    let root = fs::canonicalize(root)
        .with_context(|| format!("Cannot resolve the root {}", root.display()))?;
    let id = root.to_string_lossy();
    let id = id.strip_prefix('/').unwrap_or(&id).replace('/', "%");
    Ok((root, base.join("cahier/search").join(id)))
}
