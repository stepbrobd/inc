//! `cahier list`

use std::path::Path;

use serde::Serialize;

use super::print_page;
use crate::cli::ListArgs;
use crate::config::Config;
use crate::entry::filter::Names;
use crate::entry::{Entry, entries, valid_date};
use crate::exit::{Exit, Usage};
use crate::snapshot::Snapshot;

/// One entry as `list` prints it, `None` for a field its frontmatter does not give
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Row<'a> {
    path: &'a str,
    kind: Option<&'a str>,
    status: Option<&'a str>,
    updated: Option<&'a str>,
    title: Option<&'a str>,
}

impl<'a> Row<'a> {
    pub(crate) fn of(entry: &'a Entry) -> Row<'a> {
        Row {
            path: &entry.path,
            kind: known(&entry.kind),
            status: entry.status.as_deref(),
            updated: known(&entry.updated),
            title: known(&entry.title),
        }
    }

    /// `path  kind status  updated  title`, with `-` for what is not known
    pub(crate) fn text(&self) -> String {
        let status = self.status.map_or(String::new(), |s| format!(" {s}"));
        format!(
            "{}  {}{status}  {}  {}",
            self.path,
            self.kind.unwrap_or("-"),
            self.updated.unwrap_or("-"),
            self.title.unwrap_or("-")
        )
    }
}

/// `text`, or `None` when it is empty
pub(crate) fn known(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

/// Prints the entries that match every filter given, in path order, one per line
///
/// A value of a filter that no entry can have and an invalid date are usage errors. The JSON output is one object per
/// entry and line.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &ListArgs) -> anyhow::Result<Exit> {
    let entries = entries(&Snapshot::from_worktree(root, cfg)?, cfg)?;
    args.filter.check(&cfg.schema, &Names::of(&entries))?;
    let since = args.since.as_ref();
    if let Some(date) = since.filter(|date| !valid_date(date)) {
        return Err(Usage(format!("Expected a date as YYYY-MM-DD, got {date}")).into());
    }
    let shown = |e: &&Entry| args.filter.matches(e) && since.is_none_or(|date| e.updated >= *date);
    let rows = entries
        .iter()
        .filter(shown)
        .map(|entry| {
            let row = Row::of(entry);
            Ok(if json {
                serde_json::to_string(&row)?
            } else {
                row.text()
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let mut command = vec!["list"];
    command.extend(args.filter.args());
    command.extend(since.into_iter().flat_map(|date| ["--since", date]));
    print_page(&rows, "entries", &args.page, json, &command)?;
    Ok(Exit::Ok)
}
