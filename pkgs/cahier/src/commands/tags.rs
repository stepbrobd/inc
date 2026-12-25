//! `cahier tags`

use std::path::Path;

use serde::Serialize;

use super::list::{entries, print_page};
use crate::cli::{TagsArgs, cahier, quote};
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
/// Every entry counts, whatever its status. The JSON output is one object per tag and line. A list
/// past 16 KB is cut unless `--all` is given.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &TagsArgs) -> anyhow::Result<Exit> {
    let entries = entries(&Snapshot::from_worktree(root, cfg)?, cfg)?;
    let prefix = args.prefix.as_deref().unwrap_or_default();
    let counts: Vec<(&str, usize)> = index::tag_counts(&entries)
        .into_iter()
        .filter(|(tag, _)| tag.starts_with(prefix))
        .collect();
    // the first count is the largest
    let width = counts.first().map_or(0, |(_, n)| n.to_string().len());
    let rows = counts
        .into_iter()
        .map(|(tag, count)| {
            Ok(if json {
                serde_json::to_string(&Count { tag, count })?
            } else {
                format!("{count:>width$}  {tag}")
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let mut command = format!("{} tags", cahier());
    if !prefix.is_empty() {
        command.push_str(&format!(" {}", quote(prefix)));
    }
    print_page(&rows, "tags", &args.page, json, &command)?;
    Ok(Exit::Ok)
}
