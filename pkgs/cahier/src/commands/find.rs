//! `cahier find`

use std::fs;
use std::path::Path;

use anyhow::Context;

use crate::cli::FindArgs;
use crate::config::Config;
use crate::exit::Exit;
use crate::render;
use crate::search::SearchIndex;
use crate::search::query::{FindQuery, StatusFilter};
use crate::snapshot::{Target, below};

/// Prints the entries whose sections match the query best, one page of them
///
/// The path of `--in` is a repository path, or a path from the working directory or an absolute one inside `root`. One
/// that names no entry and no directory with entries is a usage error, as are an unknown project, kind, tag or status
/// and a query without a searchable word. No match is a success.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &FindArgs) -> anyhow::Result<Exit> {
    let within = match args.within.as_deref().map(|path| target(root, path)) {
        None => None,
        Some(Ok(path)) => Some(path),
        Some(Err(msg)) => {
            eprintln!("{msg}");
            return Ok(Exit::Usage);
        }
    };
    let opened = SearchIndex::open(root, cfg)?;
    for warning in &opened.warnings {
        eprintln!("{warning}");
    }
    let index = opened.index;
    // the root holds every entry
    let within = within.filter(|path| path != "/");
    if let (Some(path), Some(named)) = (&within, &args.within)
        && !index.holds(path)?
    {
        let named = named.display();
        if path.ends_with('/') {
            eprintln!("{named} holds no entry");
        } else {
            eprintln!("{named} is not an entry");
        }
        return Ok(Exit::Usage);
    }
    let query = FindQuery {
        text: args.query.join(" "),
        project: args.project.clone(),
        kind: args.kind.clone(),
        // tags are lowercase
        tags: args.tags.iter().map(|tag| tag.to_lowercase()).collect(),
        status: match args.status.as_deref() {
            None => StatusFilter::Default,
            Some("any") => StatusFilter::Any,
            Some(status) => StatusFilter::Only(status.to_owned()),
        },
        within,
        offset: args.offset,
    };
    if let Some(problem) = index.problem(&query, &cfg.schema)? {
        eprintln!("{problem}");
        return Ok(Exit::Usage);
    }
    let found = index.find(&query, &cfg.search).context("Cannot search")?;
    if json {
        println!("{}", serde_json::to_string(&found)?);
    } else {
        print!(
            "{}",
            render::find_text(&found, &query, cfg.search.max_bytes)
        );
    }
    Ok(Exit::Ok)
}

// the repository path that `named` names, with a `/` at the end of a directory, looked up in the root first
fn target(root: &Path, named: &Path) -> Result<String, String> {
    let root = fs::canonicalize(root)
        .map_err(|err| format!("Cannot resolve the root {}: {err}", root.display()))?;
    let in_root = root.join(named);
    let path = if in_root.exists() { &in_root } else { named };
    match below(&root, path)? {
        Some(Target::File(path)) => Ok(path),
        Some(Target::Dir(dir)) => Ok(format!("{dir}/")),
        Some(Target::Missing(_)) => Err(format!("{} does not exist", named.display())),
        None => Err(format!("{} is outside the root", named.display())),
    }
}
