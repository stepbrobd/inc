//! `cahier fmt`

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use anyhow::Context;
use serde::Serialize;

use super::check::{self, Shown};
use crate::atomic;
use crate::cli::FmtArgs;
use crate::config::Config;
use crate::entry;
use crate::exit::Exit;
use crate::fmt::format_markdown;
use crate::snapshot::Snapshot;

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
/// line endings is left to the check to report. An entry the formatter refuses is left as written with a warning,
/// which does not change the exit code. The text output prints `formatted <path>` for each file written and a warning
/// line on stderr for each refused one, then what `check` prints. The JSON output is the object of `check` with the
/// paths written as `formatted` and the refused entries with their reasons as `refused`.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &FmtArgs) -> anyhow::Result<Exit> {
    let snapshot = Snapshot::from_worktree(root, cfg)?;
    let mut targets = entry::paths(&snapshot);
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
            changed.push((path, new.text));
        }
    }
    let mut formatted = Vec::new();
    for (path, new) in &changed {
        atomic::write(&root.join(path), new.as_bytes())
            .map_err(|err| atomic::after(err, &formatted))?;
        if !json {
            println!("formatted {path}");
        }
        formatted.push((*path).to_owned());
    }
    let checked = entry::check(&Snapshot::from_worktree(root, cfg)?, cfg)?;
    if json {
        let report = Report {
            entries: checked.entries.len(),
            problems: check::shown(&checked.problems),
            formatted: &formatted,
            refused: &refused,
        };
        println!("{}", serde_json::to_string(&report)?);
    } else {
        check::print_text(&checked);
    }
    Ok(check::outcome(&checked.problems))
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

enum Target {
    /// A directory, as a repository path, empty for the root
    Dir(String),
    /// Anything else, as a repository path
    File(String),
}

// where `path` lies below `root`, a canonical path, or `None` outside it
//
// a directory is resolved whole, anything else through its parent, so that a symbolic link names itself rather than
// its target, which no snapshot holds
fn below(root: &Path, path: &Path) -> Result<Option<Target>, String> {
    let shown = path.display();
    let meta = fs::symlink_metadata(path).map_err(|err| match err.kind() {
        ErrorKind::NotFound => format!("{shown} does not exist"),
        _ => format!("Cannot stat {shown}: {err}"),
    })?;
    let (dir, name) = if meta.is_dir() {
        (path, None)
    } else {
        let name = path
            .file_name()
            .ok_or_else(|| format!("{shown} is not an entry"))?;
        let parent = match path.parent() {
            Some(parent) if parent != Path::new("") => parent,
            _ => Path::new("."),
        };
        (parent, Some(name))
    };
    let dir = fs::canonicalize(dir).map_err(|err| format!("Cannot resolve {shown}: {err}"))?;
    let Ok(rel) = dir.strip_prefix(root) else {
        return Ok(None);
    };
    let mut parts = Vec::new();
    for part in rel.components().chain(name.map(Component::Normal)) {
        let Component::Normal(part) = part else {
            return Ok(None);
        };
        // a name that is not UTF-8 is in no snapshot
        let part = part
            .to_str()
            .ok_or_else(|| format!("{shown} is not an entry"))?;
        parts.push(part);
    }
    let rel = parts.join("/");
    Ok(Some(if name.is_some() {
        Target::File(rel)
    } else {
        Target::Dir(rel)
    }))
}
