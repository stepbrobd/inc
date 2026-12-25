//! `cahier index`

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::Serialize;

use super::check::{self, Shown};
use super::{emit, emit_json};
use crate::atomic;
use crate::cli::IndexArgs;
use crate::config::Config;
use crate::entry;
use crate::exit::Exit;
use crate::index::{self, Counts};
use crate::snapshot::{INDEX, Snapshot};

#[derive(Serialize)]
struct Written<'a> {
    #[serde(flatten)]
    counts: Counts,
    path: &'a str,
    /// Whether the file was written, which it is only when its bytes change
    changed: bool,
}

#[derive(Serialize)]
struct Refused<'a> {
    /// The entries without a problem
    entries: usize,
    problems: Vec<Shown<'a>>,
}

/// Writes the index of every entry to `index.md` at `root`, to the output path or to stdout for `-o -`
///
/// An output path is relative to the working directory. Refuses when the check of the entries finds a problem, prints
/// the problems as `check` does and fails. The text output names the file written, the JSON output gives the counts
/// of the index, the path and whether the file changed. `-o -` together with `--json` is a usage error.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &IndexArgs) -> anyhow::Result<Exit> {
    let stdout = args.output.as_deref() == Some(Path::new("-"));
    if stdout && json {
        eprintln!("-o - and --json both print to stdout, drop one of them");
        return Ok(Exit::Usage);
    }
    let checked = entry::check(&Snapshot::from_worktree(root, cfg)?, cfg)?;
    if !checked.problems.is_empty() {
        if json {
            let refused = Refused {
                entries: checked.entries.len(),
                problems: check::shown(&checked.problems),
            };
            emit_json(&refused)?;
        } else {
            check::print_text(&checked)?;
        }
        return Ok(Exit::Failed);
    }
    let rendered = index::render(&checked.entries, &cfg.schema.kinds);
    if stdout {
        emit(&rendered)?;
        return Ok(Exit::Ok);
    }
    let path: PathBuf = args.output.clone().unwrap_or_else(|| root.join(INDEX));
    let changed = match fs::read(&path) {
        Ok(current) => current != rendered.as_bytes(),
        Err(err) if err.kind() == ErrorKind::NotFound => true,
        Err(err) => return Err(err).with_context(|| format!("Cannot read {}", path.display())),
    };
    if changed {
        atomic::write(&path, rendered.as_bytes())?;
    }
    let counts = index::counts(&checked.entries);
    if json {
        let shown = path.to_string_lossy();
        let written = Written {
            counts,
            path: &shown,
            changed,
        };
        emit_json(&written)?;
    } else {
        emit(&format!(
            "{} entries indexed in {}\n",
            counts.entries,
            path.display()
        ))?;
    }
    Ok(Exit::Ok)
}
