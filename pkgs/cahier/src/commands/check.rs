//! `cahier check`

use std::path::Path;

use anyhow::Context;
use serde::Serialize;

use super::{emit, emit_json};
use crate::atomic;
use crate::cli::CheckArgs;
use crate::config::Config;
use crate::entry::{self, Checked, spelling::Spelling};
use crate::exit::Exit;
use crate::problem::{Level, Problem};
use crate::snapshot::Snapshot;

#[derive(Serialize)]
struct Report<'a> {
    /// The entries without a problem
    entries: usize,
    problems: Vec<Shown<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fixed: Option<&'a [String]>,
}

/// Why a file that somebody saved after it was read is not rewritten
pub(crate) const EDITED: &str = "left as it is, it changed in the meantime, run the command again";

/// A problem as the JSON output of a command shows it
#[derive(Serialize)]
pub(crate) struct Shown<'a> {
    path: Option<&'a str>,
    msg: &'a str,
    level: Level,
}

/// Checks every entry below `root`, after fixing spelling when asked, and fails on any error
///
/// The text output prints each problem and then their count to stderr, or the count of entries to stdout. The JSON
/// output is one object on stdout in either case.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &CheckArgs) -> anyhow::Result<Exit> {
    let fixed = if args.fix_spelling {
        let snapshot = Snapshot::from_worktree(root, cfg)?;
        Some(fix_spelling(root, &snapshot, cfg, json)?)
    } else {
        None
    };
    let checked = entry::check(&Snapshot::from_worktree(root, cfg)?, cfg)?;
    if json {
        let report = Report {
            entries: checked.entries.len(),
            problems: shown(&checked.problems),
            fixed: fixed.as_deref(),
        };
        emit_json(&report)?;
    } else {
        print_text(&checked)?;
    }
    Ok(outcome(&checked.problems))
}

/// The problems as the JSON output shows them
pub(crate) fn shown(problems: &[Problem]) -> Vec<Shown<'_>> {
    problems
        .iter()
        .map(|problem| Shown {
            path: problem.path.as_deref(),
            msg: &problem.msg,
            level: problem.level,
        })
        .collect()
}

/// Prints each problem and their count to stderr, or the count of entries to stdout when there is none
pub(crate) fn print_text(checked: &Checked) -> anyhow::Result<()> {
    if checked.problems.is_empty() {
        return emit(&format!("{} entries ok\n", checked.entries.len()));
    } else {
        for problem in &checked.problems {
            eprintln!("{problem}");
        }
        eprintln!("{} problems", checked.problems.len());
    }
    Ok(())
}

/// Fails when one of `problems` is an error, warnings alone pass
pub(crate) fn outcome(problems: &[Problem]) -> Exit {
    if problems.iter().any(|problem| problem.level == Level::Error) {
        Exit::Failed
    } else {
        Exit::Ok
    }
}

// rewrites every entry of `snapshot` whose spelling changes, in the order of check, and returns their paths
//
// an entry that was edited since the snapshot keeps the edit
fn fix_spelling(
    root: &Path,
    snapshot: &Snapshot,
    cfg: &Config,
    json: bool,
) -> anyhow::Result<Vec<String>> {
    let spelling = Spelling::new(&cfg.prose)?;
    let mut fixed = Vec::new();
    for path in snapshot.paths() {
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
            if !atomic::replace(&root.join(path), bytes, new.as_bytes())
                .map_err(|err| atomic::after(err, &fixed))?
            {
                eprintln!("{path}: {EDITED}");
                continue;
            }
            if !json {
                emit(&format!("spelling fixed in {path}\n"))?;
            }
            fixed.push(path.to_owned());
        }
    }
    Ok(fixed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(level: Level) -> Problem {
        Problem {
            level,
            path: Some("global/notes.md".to_owned()),
            msg: "a finding".to_owned(),
            fixable: false,
        }
    }

    #[test]
    fn an_edit_since_the_snapshot_is_kept() {
        let dir = tempfile::TempDir::new().unwrap();
        let cfg = Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki"))
            .unwrap();
        let british = ["whil", "st"].concat();
        for name in ["a.md", "b.md"] {
            std::fs::write(dir.path().join(name), format!("{british}\n")).unwrap();
        }
        let snapshot = Snapshot::from_worktree(dir.path(), &cfg).unwrap();
        let edited = format!("{british}\nedit\n");
        std::fs::write(dir.path().join("a.md"), &edited).unwrap();
        assert_eq!(
            fix_spelling(dir.path(), &snapshot, &cfg, true).unwrap(),
            ["b.md"]
        );
        let read = |name: &str| std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(read("a.md"), edited);
        assert_eq!(read("b.md"), "while\n");
    }

    #[test]
    fn only_errors_fail() {
        assert_eq!(outcome(&[]), Exit::Ok);
        assert_eq!(outcome(&[problem(Level::Warning)]), Exit::Ok);
        assert_eq!(
            outcome(&[problem(Level::Warning), problem(Level::Error)]),
            Exit::Failed
        );
    }
}
