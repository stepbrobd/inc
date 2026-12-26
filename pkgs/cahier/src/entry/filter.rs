//! The filters that `find`, `list`, `browse` and `graph` share

use std::collections::BTreeSet;

use clap::Args;

use super::Entry;
use crate::config::Schema;
use crate::exit::Usage;

/// The status that shows every entry
pub(crate) const ANY: &str = "any";

/// The status of an entry without one
pub(crate) const NO_STATUS: &str = "none";

/// Edits up to which a name counts as close to another
const CLOSE: usize = 2;

const SUGGESTIONS: usize = 5;

/// Which entries to show, every condition that is set must hold
#[derive(Debug, Clone, Default, Args)]
pub struct Filter {
    /// Only entries of this project or idea
    #[arg(short, long, value_name = "NAME")]
    pub project: Option<String>,

    /// Only entries of this kind
    #[arg(long)]
    pub kind: Option<String>,

    /// Only entries with this tag, repeatable
    #[arg(long = "tag", value_name = "TAG", value_parser = lowercase)]
    pub tags: Vec<String>,

    /// Only entries with this status, none for those without one, any to include stale and superseded ones
    #[arg(long)]
    pub status: Option<String>,
}

// tags are lowercase
fn lowercase(tag: &str) -> Result<String, String> {
    Ok(tag.to_lowercase())
}

/// The projects, ideas and tags that entries have
pub struct Names {
    pub projects: BTreeSet<String>,
    pub tags: BTreeSet<String>,
}

impl Names {
    pub fn of(entries: &[Entry]) -> Names {
        Names {
            projects: entries.iter().filter_map(|e| e.project.clone()).collect(),
            tags: entries.iter().flat_map(|e| e.tags.clone()).collect(),
        }
    }
}

impl Filter {
    /// Fails on a name or value that no entry can have, with those close to it
    pub fn check(&self, schema: &Schema, names: &Names) -> Result<(), Usage> {
        let mut statuses = vec![ANY.to_owned(), NO_STATUS.to_owned()];
        statuses.extend_from_slice(&schema.statuses);
        for (what, value, valid) in [
            ("kind", &self.kind, &schema.kinds),
            ("status", &self.status, &statuses),
        ] {
            if let Some(value) = value.as_ref().filter(|value| !valid.contains(value)) {
                let valid = valid.join(", ");
                return Err(Usage(format!("Unknown {what} {value}, one of: {valid}")));
            }
        }
        let project = self.project.iter();
        let project = project.map(|name| ("project or idea", name, &names.projects));
        let tags = self.tags.iter().map(|name| ("tag", name, &names.tags));
        if let Some((what, name, valid)) = project
            .chain(tags)
            .find(|(_, name, valid)| !valid.contains(*name))
        {
            let close = match &close(valid, &[name])[..] {
                [] => String::new(),
                close => format!(", close: {}", close.join(", ")),
            };
            return Err(Usage(format!("Unknown {what} {name}{close}")));
        }
        Ok(())
    }

    pub fn matches(&self, entry: &Entry) -> bool {
        let project = self.project.as_ref();
        project.is_none_or(|project| entry.project.as_ref() == Some(project))
            && self.kind.as_ref().is_none_or(|kind| entry.kind == *kind)
            && self.tags.iter().all(|tag| entry.tags.contains(tag))
            && match self.status.as_deref() {
                None => entry.hidden().is_none(),
                Some(ANY) => true,
                Some(status) => entry.status.as_deref().unwrap_or(NO_STATUS) == status,
            }
    }

    /// The arguments that give this filter
    pub(crate) fn args(&self) -> Vec<&str> {
        let flags = [
            ("-p", &self.project),
            ("--kind", &self.kind),
            ("--status", &self.status),
        ];
        let flags = flags
            .into_iter()
            .filter_map(|(flag, value)| Some((flag, value.as_ref()?)));
        flags
            .chain(self.tags.iter().map(|tag| ("--tag", tag)))
            .flat_map(|(flag, value)| [flag, value])
            .collect()
    }
}

/// The first few of `names` that are close to one of `words`, the nearest first
///
/// Words of up to three characters are close to nothing, since most of their length are edits.
pub(crate) fn close(names: &BTreeSet<String>, words: &[&str]) -> Vec<String> {
    let words = words.iter().map(|word| word.to_lowercase());
    let words: Vec<String> = words.filter(|word| word.chars().count() > 3).collect();
    let nearest = |name: &String| words.iter().map(|word| edits(word, name)).min();
    let mut close: Vec<(usize, &String)> = names
        .iter()
        .filter_map(|name| Some((nearest(name).filter(|edits| *edits <= CLOSE)?, name)))
        .collect();
    close.sort();
    close
        .into_iter()
        .take(SUGGESTIONS)
        .map(|(_, name)| name.clone())
        .collect()
}

// how many characters to insert, drop, replace or swap with their neighbor to get from `a` to `b`
fn edits(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![(0..=b.len()).collect::<Vec<usize>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let replaced = rows[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
            let mut least = replaced.min(rows[i - 1][j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}
