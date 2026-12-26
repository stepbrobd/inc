//! `cahier sync`

use std::path::Path;

use super::{emit, emit_json};
use crate::cli::SyncArgs;
use crate::config::Config;
use crate::exit::Exit;
use crate::git::{BATCH_LIMIT, Git};
use crate::sync::replay::{Take, Takes};
use crate::sync::{self, LOCK_WAIT, Outcome, SyncOptions};

/// Syncs the branch with the remote, see [`sync::run`]
///
/// The text output prints what was done to stdout and a stop to stderr. The JSON output is the [`sync::Report`] on
/// stdout. `--quiet` leaves out an outcome that needs nobody's attention in both. A mirror that failed is a line on
/// stderr as well.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &SyncArgs) -> anyhow::Result<Exit> {
    let git = Git::new(root);
    let read = |(path, file): &(String, _)| Take::read(&git, path, Option::as_deref(file));
    let files = match args.takes.iter().map(read).collect() {
        Ok(files) => files,
        Err(err) => {
            eprintln!("{err:#}");
            return Ok(Exit::Usage);
        }
    };
    let opts = SyncOptions {
        network_timeout: BATCH_LIMIT,
        takes: args.onto.clone().map(|onto| Takes { onto, files }),
        lock_wait: LOCK_WAIT,
        adopt: args.adopt,
        mirror: args.mirror,
        ..SyncOptions::default()
    };
    let report = sync::run(&git, root, cfg, &opts)?;
    let exit = match report.outcome {
        Outcome::Blocked(_) => Exit::Failed,
        Outcome::Running | Outcome::Busy { .. } => Exit::Contention,
        _ => Exit::Ok,
    };
    for (name, stamp) in &report.mirrors {
        if let Some(error) = &stamp.error {
            eprintln!("Push to {name} failed: {error}");
        }
    }
    if args.quiet && exit == Exit::Ok {
        return Ok(exit);
    }
    if json {
        emit_json(&report)?;
        return Ok(exit);
    }
    let branch = &cfg.sync.branch;
    let remote = format!("{}/{branch}", cfg.sync.remote);
    match report.outcome {
        Outcome::InStep => emit(&format!("In step with {remote}\n"))?,
        Outcome::Moved {
            from,
            to,
            applied,
            old_tip,
        } => {
            let more = more(applied, old_tip);
            emit(&format!(
                "Moved {branch} from {} to {}{more}\n",
                &from[..8],
                &to[..8]
            ))?;
        }
        Outcome::Pushed {
            commits,
            applied,
            old_tip,
        } => {
            let s = if commits == 1 { "" } else { "s" };
            let more = more(applied, old_tip);
            emit(&format!("Pushed {commits} commit{s} to {remote}{more}\n"))?;
        }
        Outcome::Unpushed => emit(&format!("Local commits wait for a push to {remote}\n"))?,
        Outcome::Blocked(blocked) => eprintln!("Blocked: {}", blocked.detail),
        Outcome::Running => eprintln!("Another sync is running, try again"),
        Outcome::Busy { detail } => eprintln!("{detail}"),
    }
    Ok(exit)
}

// the commits a replay left out and the tip an adopt left behind, for the end of a line
fn more(applied: usize, old_tip: Option<String>) -> String {
    let mut more = match applied {
        0 => String::new(),
        n => format!(", {n} already applied"),
    };
    if let Some(old) = old_tip {
        more.push_str(&format!(", the old tip was {}", &old[..8]));
    }
    more
}
