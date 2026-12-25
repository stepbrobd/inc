//! Sync as `commit` and `context` start it, whose own work does not depend on how it ends

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Local};
use serde::Serialize;

use super::state::{BlockReason, Status};
use super::{Outcome, Refs, SyncOptions, counts, run};
use crate::cli::cahier;
use crate::config::Config;
use crate::git::{BATCH_LIMIT, Git};
use crate::head::{contains, rev};

/// Age from which `context` fetches again
const STALE: Duration = Duration::from_secs(60);

/// Limit of the fetch of `context`
const FETCH_LIMIT: Duration = Duration::from_secs(10);

/// Characters of a block or a failure in the sync line
const DETAIL: usize = 500;

const STAYS: &str = "The commit is in the local branch, do not commit it again.";

/// What became of a commit's push
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Push {
    /// The remote has the commit
    pub ok: bool,
    /// What somebody has to solve first
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    /// Why the push failed
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Where the commit is, unless the push went as usual
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Push {
    fn failed(error: String) -> Push {
        Push {
            error: Some(error),
            note: Some(format!("{STAYS} A later sync pushes it")),
            ..Push::default()
        }
    }

    fn skipped(why: String) -> Push {
        Push {
            note: Some(why),
            ..Push::default()
        }
    }
}

/// Syncs after the commit `sha`, whose tree has passed `check`, when automatic sync is on and the synced branch has it
///
/// It does not wait for another sync, which takes the commit along or leaves it to the next one.
pub fn push(git: &Git, root: &Path, cfg: &Config, sha: &str) -> Push {
    let git = &git.clone().limit(BATCH_LIMIT);
    try_push(git, root, cfg, sha).unwrap_or_else(|err| Push::failed(format!("{err:#}")))
}

fn try_push(git: &Git, root: &Path, cfg: &Config, sha: &str) -> anyhow::Result<Push> {
    let (remote, branch) = (&cfg.sync.remote, &cfg.sync.branch);
    if !cfg.sync.automatic {
        return Ok(Push::skipped(
            "Not pushed, automatic sync is off".to_owned(),
        ));
    }
    let local = Refs::new(cfg).local;
    let on_branch = || match rev(git, &local)? {
        Some(tip) => contains(git, &tip, sha),
        None => Ok(false),
    };
    // another branch may have been made or checked out while the commit was made
    if !on_branch()? {
        return Ok(Push::skipped(format!(
            "Not pushed, the commit is not on {branch}"
        )));
    }
    let opts = SyncOptions {
        network_timeout: BATCH_LIMIT,
        checked: rev(git, &format!("{sha}^{{tree}}"))?,
        ..SyncOptions::default()
    };
    let mut push = match run(git, root, cfg, &opts) {
        Ok(Outcome::Blocked(stop)) => Push {
            blocked: Some(stop.detail),
            note: Some(format!("{STAYS} It is pushed once this is solved")),
            ..Push::default()
        },
        Ok(Outcome::Running) => Push::skipped(
            "Not pushed yet, another sync is running. This commit goes out with it or with the next one. Do not commit it again"
                .to_owned(),
        ),
        Ok(Outcome::Busy { detail }) => Push::failed(detail),
        Err(err) => Push::failed(format!("{err:#}")),
        Ok(_) => Push {
            ok: true,
            ..Push::default()
        },
    };
    if !on_branch()? {
        let replayed = format!(
            "The commit has another id on top of {remote}/{branch}, or was left out because the remote has its change, see git log"
        );
        push.note = Some(match push.note {
            Some(note) => format!("{note}. {replayed}"),
            None => replayed,
        });
    }
    Ok(push)
}

/// The sync line of `context`, after a fetch and a move forward when automatic sync is on and the last fetch is old
///
/// Local commits are not replayed or pushed here, since the scan, the check and the signatures take longer than the
/// caller should wait. When another run is under way, the line tells what is known without it.
pub fn line(git: &Git, root: &Path, cfg: &Config) -> String {
    let git = &git.clone().limit(BATCH_LIMIT);
    describe(git, root, cfg)
        .unwrap_or_else(|err| format!("unknown, {}", brief(&format!("{err:#}"))))
}

fn describe(git: &Git, root: &Path, cfg: &Config) -> anyhow::Result<String> {
    let mut parts = Vec::new();
    let mut failed = None;
    if !cfg.sync.automatic {
        parts.push("automatic sync is off".to_owned());
    } else if stale(git)? {
        let opts = SyncOptions {
            network_timeout: FETCH_LIMIT,
            pull: true,
            ..SyncOptions::default()
        };
        failed = match run(git, root, cfg, &opts) {
            Ok(Outcome::Running) => Some("another sync is running".to_owned()),
            Ok(Outcome::Busy { detail }) => Some(detail),
            // not in the state, since it is about this worktree
            Ok(Outcome::Blocked(stop)) if stop.reason == BlockReason::HeadNotOnBranch => {
                Some(format!("blocked: {}", stop.detail))
            }
            Ok(_) => None,
            Err(err) => Some(format!("failed: {err:#}")),
        };
    }
    let status = Status::load(git)?;
    let failures = status.mirror_failures();
    for stop in status.blocked.iter().chain(&status.conflict) {
        parts.push(format!("blocked: {}", brief(&stop.detail)));
    }
    let earlier = || Some(format!("failed: {}", status.last_failure?.error?));
    parts.extend(failed.or_else(earlier).map(|failed| brief(&failed)));
    if parts.is_empty() {
        parts.push("ok".to_owned());
    }
    let time = |at| DateTime::<Local>::from(at).format("%Y-%m-%d %H:%M");
    parts.push(match fetched(git)? {
        Some(at) => format!("fetched {}", time(at)),
        None => "fetched never".to_owned(),
    });
    parts.push(match counts(git, cfg)? {
        Some((ahead, behind)) => format!("{ahead} ahead, {behind} behind"),
        None => format!(
            "nothing to compare with {}/{}",
            cfg.sync.remote, cfg.sync.branch
        ),
    });
    if failures > 0 {
        parts.push(format!("mirror failures: {failures}"));
    }
    Ok(parts.join(", "))
}

// when git last fetched or tried to, `None` before the first time
fn fetched(git: &Git) -> anyhow::Result<Option<SystemTime>> {
    let file = fs::metadata(git.git_dir()?.join("FETCH_HEAD"));
    Ok(file.and_then(|file| file.modified()).ok())
}

// a fetch that failed counts too, so that the sessions starting while the remote is away do not all wait for it
fn stale(git: &Git) -> anyhow::Result<bool> {
    let recent = |at: SystemTime| at.elapsed().is_ok_and(|age| age <= STALE);
    Ok(!fetched(git)?.is_some_and(recent))
}

// `text` on one line, cut past `DETAIL` characters
fn brief(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(DETAIL) {
        Some((end, _)) => format!("{} ... ({} status has the rest)", &line[..end], cahier()),
        None => line,
    }
}
