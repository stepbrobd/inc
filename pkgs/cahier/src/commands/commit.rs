//! `cahier commit`

use std::path::Path;

use crate::cli::CommitArgs;
use crate::commit::{self, CommitOptions, CommitResult};
use crate::config::Config;
use crate::exit::Exit;
use crate::git::Git;

/// Commits the named paths, see [`commit::run`]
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
    let (result, exit) = commit::run(&Git::new(root), root, cfg, &opts)?;
    if json {
        println!("{}", serde_json::to_string(&result)?);
    } else {
        print_text(&result);
    }
    Ok(exit)
}

fn print_text(result: &CommitResult) {
    for fix in &result.fixed {
        println!("fixed: {fix}");
    }
    for path in &result.reformatted {
        println!("reformatted: {path}");
    }
    for warning in &result.warnings {
        eprintln!("warning: {warning}");
    }
    for error in &result.errors {
        eprintln!("error: {error}");
    }
    if !result.files.is_empty() {
        println!("files: {}", result.files.join(" "));
    }
    let Some(message) = &result.message else {
        return;
    };
    if let Some(sha) = &result.sha {
        // shown beside errors as well, since the commit is there
        let subject = message.lines().next().unwrap_or_default();
        println!("committed {} {subject}", &sha[..8]);
    } else if result.ok && result.dry_run {
        println!("would commit:\n{}", message.trim_end());
    }
}
