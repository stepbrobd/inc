//! What the last sync runs did, in `cahier/status.json` of the git directory all worktrees share

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use anyhow::Context;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use crate::atomic;
use crate::git::Git;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Status {
    pub last_fetch: Option<Stamp>,
    pub last_push: Option<Stamp>,
    /// The last push to each other remote
    pub mirrors: BTreeMap<String, Stamp>,
    /// The last tip of the remote that the local branch contained, from which both have to descend
    pub joined_origin: Option<String>,
    /// Why the last run that got as far as a decision stopped, `None` when it finished or a conflict stopped it
    pub blocked: Option<Blocked>,
    /// The conflict to settle with takes, which no other block replaces, since its command holds for its tips alone
    pub conflict: Option<Blocked>,
    /// The last run that failed or found another process in the way, until one ends well
    pub last_failure: Option<Stamp>,
}

/// Time and result of a call to a remote or of a whole run
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// Local time with its offset
    pub at: String,
    pub ok: bool,
    pub error: Option<String>,
}

impl Stamp {
    /// A stamp of now for a call that failed with `error`, or did not
    pub fn now(error: Option<String>) -> Stamp {
        Stamp {
            at: now(),
            ok: error.is_none(),
            error,
        }
    }

    pub fn time(&self) -> anyhow::Result<DateTime<Local>> {
        let at = DateTime::parse_from_rfc3339(&self.at)
            .with_context(|| format!("Unexpected time {}", self.at))?;
        Ok(at.into())
    }
}

/// A stop that lasts until somebody acts
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Blocked {
    /// Local time of the last run that stopped here, for a conflict of the one that found it
    pub at: String,
    pub reason: BlockReason,
    pub detail: String,
    pub paths: Vec<String>,
    /// The tips that conflict, when takes can settle it
    pub tips: Option<Tips>,
}

/// The commits that conflict, whatever the local branch has after the first
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tips {
    /// The local commit
    pub commit: String,
    /// The tip of the remote
    pub onto: String,
}

impl Blocked {
    pub fn now(reason: BlockReason, detail: String, paths: Vec<String>) -> Blocked {
        Blocked {
            at: now(),
            reason,
            detail,
            paths,
            tips: None,
        }
    }
}

fn now() -> String {
    let now = Local::now();
    now.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockReason {
    /// The tip has errors that `check` reports
    CheckFailed,
    /// A commit to push has an error that `log` reports
    BadCommit,
    /// The commits to push hold a secret, or could not be scanned for one
    Secrets,
    /// Uncommitted work is in the way of the move, or changes the rules a push has to pass
    Dirty,
    /// The local or the remote branch no longer holds the last tip they shared
    Rewritten,
    HeadNotOnBranch,
    /// Both sides changed a file in ways only a person can bring together
    Conflict,
    /// A commit could not be signed again
    SignFailed,
    /// One of the commits to replay is a merge
    MergeCommit,
}

impl Status {
    /// The stored state, the default before the first run
    pub fn load(git: &Git) -> anyhow::Result<Status> {
        let path = path(git)?;
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Status::default()),
            Err(err) => return Err(err).with_context(|| format!("Cannot read {}", path.display())),
        };
        serde_json::from_slice(&bytes).with_context(|| format!("Invalid {}", path.display()))
    }

    pub fn mirror_failures(&self) -> usize {
        self.mirrors.values().filter(|stamp| !stamp.ok).count()
    }

    pub fn save(&self, git: &Git) -> anyhow::Result<()> {
        let path = path(git)?;
        let dir = path.parent().expect("the path has a directory");
        fs::create_dir_all(dir).with_context(|| format!("Cannot create {}", dir.display()))?;
        atomic::write(&path, &serde_json::to_vec_pretty(self)?)
    }
}

fn path(git: &Git) -> anyhow::Result<PathBuf> {
    Ok(git.common_dir()?.join("cahier/status.json"))
}
