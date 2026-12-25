//! `cahier log`

use std::path::Path;

use serde::{Serialize, Serializer};

use crate::cli::LogArgs;
use crate::commands::check::shown;
use crate::config::Config;
use crate::exit::Exit;
use crate::git::Git;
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
    #[serde(serialize_with = "as_shown")]
    problems: &'a [Problem],
}

fn as_shown<S: Serializer>(problems: &[Problem], serializer: S) -> Result<S::Ok, S::Error> {
    shown(problems).serialize(serializer)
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
        let problems = checked.iter().flat_map(|commit| &commit.problems);
        problems.filter(|problem| problem.level == level).count()
    };
    let (errors, warnings) = (count(Level::Error), count(Level::Warning));
    let commits = checked
        .iter()
        .filter(|commit| !commit.problems.is_empty())
        .map(|commit| Found {
            sha: &commit.sha,
            subject: &commit.subject,
            problems: &commit.problems,
        })
        .collect();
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
        for problem in found.problems {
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
