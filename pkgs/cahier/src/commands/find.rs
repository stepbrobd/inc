//! `cahier find`

use std::env;
use std::path::Path;

use anyhow::Context;

use super::{emit, emit_json};
use crate::cli::FindArgs;
use crate::config::Config;
use crate::exit::{Exit, Usage};
use crate::render;
use crate::search::SearchIndex;
use crate::search::query::FindQuery;
use crate::snapshot::{no_entry, resolve_to_read};

/// Prints the entries whose sections match the query best, one page of them
///
/// An `--in` that names no entry and no directory with entries is a usage error, as are an unknown project, kind, tag
/// or status and a query without a searchable word. No match is a success.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &FindArgs) -> anyhow::Result<Exit> {
    let within = match &args.within {
        None => None,
        Some(named) => {
            let path = resolve_to_read(root, &env::current_dir()?, named)?;
            let dir = if root.join(&path).is_dir() { "/" } else { "" };
            Some(path + dir)
        }
    };
    let opened = SearchIndex::open(root, cfg)?;
    for warning in &opened.warnings {
        eprintln!("{warning}");
    }
    let index = opened.index;
    // the root holds every entry
    let within = within.filter(|path| path != "/");
    if let Some(path) = &within
        && !index.holds(path)?
    {
        return Err(no_entry(root, path));
    }
    let query = FindQuery {
        text: args.query.join(" "),
        filter: args.filter.clone(),
        within,
        offset: args.offset,
    };
    args.filter.check(&cfg.schema, &index.names()?)?;
    if let Some(problem) = index.problem(&query)? {
        return Err(Usage(problem).into());
    }
    let mut found = index.find(&query, &cfg.search).context("Cannot search")?;
    let text = render::find_text(&mut found, &query, cfg.search.max_bytes);
    if json {
        emit_json(&found)?;
    } else {
        emit(&text)?;
    }
    Ok(Exit::Ok)
}
