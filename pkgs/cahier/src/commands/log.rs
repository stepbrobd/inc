//! `cahier log`

use std::collections::HashMap;
use std::path::Path;

use anyhow::Context;
use serde::Serialize;

use crate::cli::LogArgs;
use crate::commands::check::{Shown, shown};
use crate::config::Config;
use crate::exit::Exit;
use crate::git::{Git, Run};
use crate::head::rev;
use crate::history::{self, BadRange, Range};
use crate::problem::{Level, Problem};

#[derive(Serialize)]
struct Report<'a> {
    checked: usize,
    errors: usize,
    warnings: usize,
    /// The commits with a problem, oldest first
    commits: Vec<Found<'a>>,
}

#[derive(Serialize)]
struct Found<'a> {
    sha: &'a str,
    subject: &'a str,
    problems: Vec<Shown<'a>>,
    /// The problems as the text output prints them
    #[serde(skip)]
    listed: &'a [Problem],
}

/// Checks the commits of the range, see [`history::check_range`], and fails on any error
///
/// The text output prints each commit with a problem, its problems and then the counts to stdout. The JSON output is
/// one object on stdout. A range git cannot list, and a default range whose remote branch is missing, are usage
/// errors on stderr.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &LogArgs) -> anyhow::Result<Exit> {
    let git = Git::new(root);
    let range = match (&args.range, args.all) {
        (Some(range), _) => Range::Between(range.clone()),
        (None, true) => Range::All,
        (None, false) => {
            let (remote, branch) = (&cfg.sync.remote, &cfg.sync.branch);
            if rev(&git, &format!("refs/remotes/{remote}/{branch}"))?.is_none() {
                eprintln!("{remote}/{branch} does not exist, fetch it, name a range or pass --all");
                return Ok(Exit::Usage);
            }
            Range::unpushed(cfg)
        }
    };
    let shown_range = range.to_string();
    let checked = match history::check_range(&git, range, args.deep, cfg) {
        Ok(checked) => checked,
        Err(err) if err.is::<BadRange>() => {
            eprintln!("{err}");
            return Ok(Exit::Usage);
        }
        Err(err) => return Err(err),
    };
    let count = |level: Level| {
        let problems = checked.iter().flat_map(|(_, problems)| problems);
        problems.filter(|problem| problem.level == level).count()
    };
    let (errors, warnings) = (count(Level::Error), count(Level::Warning));
    let failed: Vec<&(String, Vec<Problem>)> = checked
        .iter()
        .filter(|(_, problems)| !problems.is_empty())
        .collect();
    let subjects = subjects(&git, failed.iter().map(|(sha, _)| sha.as_str()))?;
    let commits = failed
        .iter()
        .map(|(sha, problems)| {
            let subject = subjects
                .get(sha)
                .with_context(|| format!("git log printed no subject for {sha}"))?;
            Ok(Found {
                sha,
                subject,
                problems: shown(problems),
                listed: problems,
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let report = Report {
        checked: checked.len(),
        errors,
        warnings,
        commits,
    };
    if json {
        println!("{}", serde_json::to_string(&report)?);
    } else if checked.is_empty() {
        println!("no commits in {shown_range}");
    } else {
        print_text(&report);
    }
    Ok(if errors > 0 { Exit::Failed } else { Exit::Ok })
}

fn print_text(report: &Report) {
    for found in &report.commits {
        println!("{} {}", &found.sha[..8], found.subject);
        for problem in found.listed {
            let level = match problem.level {
                Level::Error => "error",
                Level::Warning => "warning",
            };
            println!("  {level}: {problem}");
        }
    }
    println!(
        "{} commits checked, {} errors, {} warnings",
        report.checked, report.errors, report.warnings
    );
}

// the subject of each of `shas`, by full id, from one git log
fn subjects<'a>(
    git: &Git,
    shas: impl Iterator<Item = &'a str>,
) -> anyhow::Result<HashMap<String, String>> {
    let input: String = shas.map(|sha| format!("{sha}\n")).collect();
    if input.is_empty() {
        return Ok(HashMap::new());
    }
    let run = Run {
        input: Some(input.into_bytes()),
        ..Run::default()
    };
    let args = [
        "log",
        "--no-walk=unsorted",
        "--stdin",
        "--no-show-signature",
        "-z",
        "--format=%H %s",
    ];
    let out = git.ok_bytes(&args, run)?;
    out.split(|&b| b == 0)
        .filter(|record| !record.is_empty())
        .map(|record| {
            // for display only, so a subject that is not UTF-8 is shown with replacement characters
            let record = String::from_utf8_lossy(record);
            let (sha, subject) = record
                .split_once(' ')
                .with_context(|| format!("Unexpected line {record:?} from git log"))?;
            Ok((sha.to_owned(), subject.to_owned()))
        })
        .collect()
}
