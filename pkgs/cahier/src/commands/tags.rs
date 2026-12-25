//! `cahier tags`

use std::path::Path;

use serde::Serialize;

use super::list::{emit, entries};
use crate::cli::TagsArgs;
use crate::config::Config;
use crate::exit::Exit;
use crate::index;
use crate::snapshot::Snapshot;

#[derive(Serialize)]
struct Count<'a> {
    tag: &'a str,
    count: usize,
}

/// Prints `count  tag` for every tag that starts with the prefix, most entries first, then by tag in byte order
///
/// Every entry counts, whatever its status. The JSON output is one object per tag and line.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &TagsArgs) -> anyhow::Result<Exit> {
    let entries = entries(&Snapshot::from_worktree(root, cfg)?, cfg)?;
    let prefix = args.prefix.as_deref().unwrap_or_default();
    let counts: Vec<(&str, usize)> = index::tag_counts(&entries)
        .into_iter()
        .filter(|(tag, _)| tag.starts_with(prefix))
        .collect();
    // the first count is the largest
    let width = counts.first().map_or(0, |(_, n)| n.to_string().len());
    let mut out = String::new();
    for (tag, count) in counts {
        if json {
            out.push_str(&serde_json::to_string(&Count { tag, count })?);
            out.push('\n');
        } else {
            out.push_str(&format!("{count:>width$}  {tag}\n"));
        }
    }
    emit(&out)?;
    Ok(Exit::Ok)
}
