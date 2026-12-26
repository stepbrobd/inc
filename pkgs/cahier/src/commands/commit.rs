//! `cahier commit`

use std::path::Path;

use super::{emit, emit_json};
use crate::cli::CommitArgs;
use crate::commit::{self, CommitOptions, CommitResult};
use crate::config::Config;
use crate::exit::Exit;
use crate::git::Git;
use crate::sync::auto::{self, Push};

/// Commits the named paths, see [`commit::run`], and pushes them, see [`auto::push`]
///
/// The exit code is that of the commit, whatever becomes of the push. The text output has the commit before the push
/// starts, so that a caller who stops waiting knows it is there.
///
/// The text output prints what was fixed, reformatted and committed to stdout, and each warning and error to stderr.
/// The JSON output is the [`CommitResult`] on stdout in either case.
pub fn run(root: &Path, cfg: &Config, json: bool, args: &CommitArgs) -> anyhow::Result<Exit> {
    let opts = CommitOptions {
        message: args.message.clone(),
        harness: args.harness.clone(),
        model: args.model.clone(),
        manual: args.manual,
        dry_run: args.dry_run,
        strict: args.strict,
        paths: args.paths.clone(),
    };
    let git = Git::new(root);
    let (mut result, exit) = commit::run(&git, root, cfg, &opts)?;
    if !json {
        print_text(&result)?;
    }
    if exit == Exit::Ok
        && let Some(sha) = &result.sha
    {
        let push = auto::push(&git, root, cfg, sha);
        if !json {
            print_push(&push, cfg)?;
        }
        result.push = Some(push);
    }
    if json {
        emit_json(&result)?;
    }
    Ok(exit)
}

fn print_text(result: &CommitResult) -> anyhow::Result<()> {
    for fix in &result.fixed {
        emit(&format!("fixed: {fix}\n"))?;
    }
    let did = if result.dry_run {
        "would reformat"
    } else {
        "reformatted"
    };
    for path in &result.reformatted {
        emit(&format!("{did}: {path}\n"))?;
    }
    for warning in &result.warnings {
        eprintln!("warning: {warning}");
    }
    for error in &result.errors {
        eprintln!("error: {error}");
    }
    if !result.files.is_empty() {
        emit(&format!("files: {}\n", result.files.join(" ")))?;
    }
    let Some(message) = &result.message else {
        return Ok(());
    };
    if let Some(sha) = &result.sha {
        // shown beside errors as well, since the commit is there
        let subject = message.lines().next().unwrap_or_default();
        emit(&format!("committed {} {subject}\n", &sha[..8]))?;
    } else if result.ok && result.dry_run {
        emit(&format!("would commit:\n{}\n", message.trim_end()))?;
    }
    Ok(())
}

fn print_push(push: &Push, cfg: &Config) -> anyhow::Result<()> {
    if push.ok {
        emit(&format!(
            "Pushed to {}/{}\n",
            cfg.sync.remote, cfg.sync.branch
        ))?;
    }
    if let Some(blocked) = &push.blocked {
        eprintln!("warning: Push blocked: {blocked}");
    }
    if let Some(error) = &push.error {
        eprintln!("warning: Push failed: {error}");
    }
    match &push.note {
        Some(note) if push.blocked.is_some() || push.error.is_some() => {
            eprintln!("warning: {note}");
        }
        Some(note) => emit(&format!("{note}\n"))?,
        None => {}
    }
    Ok(())
}
