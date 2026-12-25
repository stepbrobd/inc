//! `cahier fmt`

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::Serialize;

use super::check::{self, EDITED, Shown};
use super::{emit, emit_json};
use crate::atomic;
use crate::cli::FmtArgs;
use crate::config::Config;
use crate::entry;
use crate::exit::Exit;
use crate::fmt::format_markdown;
use crate::snapshot::{Snapshot, Target, below};

#[derive(Serialize)]
struct Report<'a> {
    /// The entries without a problem
    entries: usize,
    problems: Vec<Shown<'a>>,
    formatted: &'a [String],
    refused: &'a [Refused<'a>],
}

/// An entry the formatter left as written, with the reason
#[derive(Serialize)]
struct Refused<'a> {
    path: &'a str,
    msg: String,
}

/// Formats the named entries, or every entry, then checks every entry and fails as the check does
///
/// A named path is a file or a directory, relative to the working directory or absolute. A path that is missing,
/// outside `root`, or names no entry is a usage error, and nothing is written then. Every file is formatted in memory
/// before the first is written, and only a file whose bytes change is written. An entry that is not UTF-8 or has CRLF
/// line endings is left to the check to report. An entry the formatter refuses, or one that was
/// edited meanwhile, is left as written with a warning, which does not change the exit code. The text output prints `formatted <path>` for each file written and a warning
/// line on stderr for each refused one, then what `check` prints. The JSON output is the object of `check` with the
/// paths written as `formatted` and the refused entries with their reasons as `refused`.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &FmtArgs) -> anyhow::Result<Exit> {
    let snapshot = Snapshot::from_worktree(root, cfg)?;
    let mut targets: Vec<&str> = snapshot.paths().collect();
    if !args.paths.is_empty() {
        let named = match named(root, &args.paths, &targets) {
            Ok(named) => named,
            Err(msg) => {
                eprintln!("{msg}");
                return Ok(Exit::Usage);
            }
        };
        targets.retain(|path| named.contains(path));
    }
    let mut changed = Vec::new();
    let mut refused = Vec::new();
    for path in targets {
        let bytes = snapshot
            .bytes(path)
            .with_context(|| format!("The snapshot lists {path} without its bytes"))?;
        let Ok(text) = std::str::from_utf8(bytes) else {
            continue;
        };
        if text.contains("\r\n") {
            continue;
        }
        let new = format_markdown(text).with_context(|| format!("Cannot format {path}"))?;
        if let Some(why) = new.refused {
            let msg = format!("left as written, {why}");
            if !json {
                eprintln!("{path}: {msg}");
            }
            refused.push(Refused { path, msg });
        } else if new.text != text {
            changed.push((path, bytes, new.text));
        }
    }
    let formatted = save(root, &changed, &mut refused, json)?;
    let checked = entry::check(&Snapshot::from_worktree(root, cfg)?, cfg)?;
    if json {
        let report = Report {
            entries: checked.entries.len(),
            problems: check::shown(&checked.problems),
            formatted: &formatted,
            refused: &refused,
        };
        emit_json(&report)?;
    } else {
        check::print_text(&checked)?;
    }
    Ok(check::outcome(&checked.problems))
}

// writes the new text of each path that still holds the bytes it was made from, and returns the paths written
fn save<'a>(
    root: &Path,
    changed: &[(&'a str, &[u8], String)],
    refused: &mut Vec<Refused<'a>>,
    json: bool,
) -> anyhow::Result<Vec<String>> {
    let mut formatted = Vec::new();
    for (path, old, new) in changed {
        let written = atomic::replace(&root.join(path), old, new.as_bytes())
            .map_err(|err| atomic::after(err, &formatted))?;
        if written {
            if !json {
                emit(&format!("formatted {path}\n"))?;
            }
            formatted.push((*path).to_owned());
        } else {
            if !json {
                eprintln!("{path}: {EDITED}");
            }
            refused.push(Refused {
                path,
                msg: EDITED.to_owned(),
            });
        }
    }
    Ok(formatted)
}

// the entries among `entries` that `paths` name, or the message of the usage error for the first that names none
fn named<'a>(
    root: &Path,
    paths: &[PathBuf],
    entries: &[&'a str],
) -> Result<HashSet<&'a str>, String> {
    let root = fs::canonicalize(root)
        .map_err(|err| format!("Cannot resolve the root {}: {err}", root.display()))?;
    let mut named = HashSet::new();
    for path in paths {
        let shown = path.display();
        match below(&root, path)? {
            Some(Target::Dir(dir)) => {
                let prefix = if dir.is_empty() {
                    String::new()
                } else {
                    format!("{dir}/")
                };
                let inside: Vec<&str> = entries
                    .iter()
                    .copied()
                    .filter(|entry| entry.starts_with(&prefix))
                    .collect();
                if inside.is_empty() {
                    return Err(format!("{shown} holds no entry"));
                }
                named.extend(inside);
            }
            Some(Target::Missing(_)) => return Err(format!("{shown} does not exist")),
            Some(Target::File(file)) => match entries.iter().find(|entry| **entry == file) {
                Some(entry) => {
                    named.insert(*entry);
                }
                None => return Err(format!("{shown} is not an entry")),
            },
            None => return Err(format!("{shown} is outside the root")),
        }
    }
    Ok(named)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_since_the_read_is_kept() {
        let dir = tempfile::TempDir::new().unwrap();
        fs::write(dir.path().join("a.md"), "old\nedit\n").unwrap();
        fs::write(dir.path().join("b.md"), "old\n").unwrap();
        let new = || "new\n".to_owned();
        let changed = [("a.md", &b"old\n"[..], new()), ("b.md", b"old\n", new())];
        let mut refused = Vec::new();
        let formatted = save(dir.path(), &changed, &mut refused, true).unwrap();
        assert_eq!(formatted, ["b.md"]);
        assert_eq!((refused.len(), refused[0].path), (1, "a.md"));
        let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("a.md"), "old\nedit\n");
        assert_eq!(read("b.md"), "new\n");
    }
}
