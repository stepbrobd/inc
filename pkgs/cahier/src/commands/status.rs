//! `cahier status`

use std::path::Path;

use serde::Serialize;

use super::{emit, emit_json};
use crate::config::Config;
use crate::exit::Exit;
use crate::git::{BATCH_LIMIT, Git};
use crate::sync;
use crate::sync::state::{Stamp, Status};

#[derive(Serialize)]
struct Report {
    /// Commits the remote lacks as of the last fetch, `None` before the first
    ahead: Option<usize>,
    behind: Option<usize>,
    #[serde(flatten)]
    status: Status,
}

/// Prints the state that the last sync runs stored and how far the branch is from the remote's last known tip
pub fn run(root: &Path, cfg: &Config, json: bool) -> anyhow::Result<Exit> {
    let git = &Git::new(root).limit(BATCH_LIMIT);
    let counts = sync::counts(git, cfg)?;
    let mut report = Report {
        ahead: counts.map(|(ahead, _)| ahead),
        behind: counts.map(|(_, behind)| behind),
        status: Status::load(git)?,
    };
    // of this worktree alone, so no run stores it
    if let Some(stop) = sync::off_branch(git, cfg)? {
        report.status.blocked = Some(stop);
    }
    if json {
        emit_json(&report)?;
        return Ok(Exit::Ok);
    }
    let (branch, remote) = (&cfg.sync.branch, &cfg.sync.remote);
    let mut out = String::new();
    match counts {
        Some((ahead, behind)) => {
            out.push_str(&format!(
                "{branch}: {ahead} ahead, {behind} behind {remote}/{branch}\n"
            ));
        }
        None => out.push_str(&format!(
            "{branch}: nothing to compare with {remote}/{branch} yet\n"
        )),
    }
    push_stamp(&mut out, "fetch", report.status.last_fetch.as_ref());
    push_stamp(&mut out, "push", report.status.last_push.as_ref());
    for (name, stamp) in &report.status.mirrors {
        push_stamp(&mut out, &format!("push to {name}"), Some(stamp));
    }
    match report.status.mirror_failures() {
        0 => {}
        failures => out.push_str(&format!("Mirror failures: {failures}\n")),
    }
    if let Some(blocked) = &report.status.blocked {
        out.push_str(&format!("Blocked at {}: {}\n", blocked.at, blocked.detail));
    }
    if let Some(conflict) = &report.status.conflict {
        out.push_str(&format!(
            "Conflict found at {}: {}\n",
            conflict.at, conflict.detail
        ));
    }
    if let Some(failure) = &report.status.last_failure {
        push_stamp(&mut out, "failure", Some(failure));
    }
    emit(&out)?;
    Ok(Exit::Ok)
}

fn push_stamp(out: &mut String, what: &str, stamp: Option<&Stamp>) {
    match stamp {
        None => out.push_str(&format!("Last {what}: never\n")),
        Some(Stamp { at, error, .. }) => match error {
            None => out.push_str(&format!("Last {what}: {at}\n")),
            Some(error) => out.push_str(&format!("Last {what}: {at}, failed: {error}\n")),
        },
    }
}
