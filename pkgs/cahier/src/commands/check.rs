//! `cahier check`

use std::fs::{self, OpenOptions, Permissions};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use anyhow::Context;
use serde::Serialize;

use crate::cli::CheckArgs;
use crate::config::Config;
use crate::entry::{self, spelling::Spelling};
use crate::exit::Exit;
use crate::problem::Level;
use crate::snapshot::Snapshot;

#[derive(Serialize)]
struct Report<'a> {
    /// The entries without a problem
    entries: usize,
    problems: Vec<Shown<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fixed: Option<&'a [String]>,
}

#[derive(Serialize)]
struct Shown<'a> {
    path: Option<&'a str>,
    msg: &'a str,
    level: Level,
}

/// Checks every entry below `root`, after fixing spelling when asked, and fails on any problem
///
/// The text output prints each problem and then their count to stderr, or the count of entries to stdout. The JSON
/// output is one object on stdout in either case.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &CheckArgs) -> anyhow::Result<Exit> {
    let fixed = if args.fix_spelling {
        Some(fix_spelling(root, cfg, json)?)
    } else {
        None
    };
    let snapshot = Snapshot::from_worktree(root, cfg)?;
    let checked = entry::check(&snapshot, cfg)?;
    if json {
        let report = Report {
            entries: checked.entries.len(),
            problems: checked
                .problems
                .iter()
                .map(|problem| Shown {
                    path: problem.path.as_deref(),
                    msg: &problem.msg,
                    level: problem.level,
                })
                .collect(),
            fixed: fixed.as_deref(),
        };
        println!("{}", serde_json::to_string(&report)?);
    } else if checked.problems.is_empty() {
        println!("{} entries ok", checked.entries.len());
    } else {
        for problem in &checked.problems {
            eprintln!("{problem}");
        }
        eprintln!("{} problems", checked.problems.len());
    }
    Ok(if checked.problems.is_empty() {
        Exit::Ok
    } else {
        Exit::Failed
    })
}

// rewrites every entry whose spelling changes, in the order of check, and returns their paths
fn fix_spelling(root: &Path, cfg: &Config, json: bool) -> anyhow::Result<Vec<String>> {
    let spelling = Spelling::new(&cfg.prose)?;
    let snapshot = Snapshot::from_worktree(root, cfg)?;
    let mut fixed = Vec::new();
    for path in entry::paths(&snapshot) {
        let bytes = snapshot
            .bytes(path)
            .with_context(|| format!("The snapshot lists {path} without its bytes"))?;
        // check reports such a file, and no rewrite applies to it
        let Ok(text) = std::str::from_utf8(bytes) else {
            continue;
        };
        // split at newlines alone, which keeps every carriage return in place
        let lines: Vec<&str> = text.split('\n').collect();
        let new = spelling.fix_lines(&lines).join("\n");
        if new != text {
            replace(&root.join(path), new.as_bytes())?;
            if !json {
                println!("spelling fixed in {path}");
            }
            fixed.push(path.to_owned());
        }
    }
    Ok(fixed)
}

// writes `bytes` to a new file next to `path` with the permission bits of `path`, then renames it over `path`
fn replace(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let mode = fs::metadata(path)
        .with_context(|| format!("Cannot stat {}", path.display()))?
        .permissions()
        .mode()
        & 0o7777;
    let name = path
        .file_name()
        .with_context(|| format!("{} has no file name", path.display()))?;
    // a name that does not end in .md, which keeps a leftover out of every snapshot
    let tmp = path.with_file_name(format!(
        ".{}.{}.tmp",
        name.to_string_lossy(),
        std::process::id()
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&tmp)
        .with_context(|| format!("Cannot create {}", tmp.display()))?;
    let written = file
        .write_all(bytes)
        // set on the open file, where the umask that applied at creation does not
        .and_then(|()| file.set_permissions(Permissions::from_mode(mode)))
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&tmp, path));
    drop(file);
    let Err(err) = written else {
        return Ok(());
    };
    let left = match fs::remove_file(&tmp) {
        Ok(()) => String::new(),
        Err(gone) if gone.kind() == ErrorKind::NotFound => String::new(),
        Err(kept) => format!(", and {} stays behind: {kept}", tmp.display()),
    };
    Err(err).with_context(|| format!("Cannot write {}{left}", path.display()))
}
