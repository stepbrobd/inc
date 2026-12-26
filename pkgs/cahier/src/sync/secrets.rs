//! The scan of outgoing commits with gitleaks

use std::collections::BTreeSet;
use std::io::{self, ErrorKind};
use std::path::Path;

use anyhow::Context;
use serde::Deserialize;

use super::Stop;
use super::state::BlockReason;
use crate::git::{Git, Run};
use crate::shell::quote;

/// The rules, at the root of the wiki
pub const CONFIG: &str = ".gitleaks.toml";

// told apart from 1, with which gitleaks ends on an error
const FOUND: i32 = 9;

// a merge is shown as what it changes on its first parent and a binary file as text, and the text is what git stores,
// free of the colors, signatures, filters and formats the user may have configured
const LOG_OPTS: &str = "--diff-merges=first-parent --text --no-color --no-show-signature --no-textconv --no-renames --default-prefix --pretty=medium";

/// The fields of a finding that hold no part of the secret
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Finding {
    #[serde(rename = "RuleID")]
    rule: String,
    file: String,
    start_line: usize,
    commit: String,
}

/// Stops when the commits of `range` hold a secret, or when the scan did not finish
///
/// The rules are the [`CONFIG`] in `rules`. Nothing else that gitleaks prints is passed on. It runs under the limit of
/// `git`.
pub fn scan(git: &Git, rules: &Path, range: &str) -> anyhow::Result<()> {
    let block = |detail, paths| Err(Stop::blocked(BlockReason::Secrets, detail, paths));
    let exit = FOUND.to_string();
    let log_opts = format!("--log-opts={LOG_OPTS} {range}");
    // gitleaks allows what a .gitleaksignore in its source or its working directory lists, and nobody commits that
    // file, so it reads the git directory, which has none
    let dir = std::path::absolute(git.common_dir()?)?;
    let utf8 = |path: &Path| {
        let path = path.to_str().map(str::to_owned);
        path.with_context(|| format!("The path of {CONFIG} is not UTF-8"))
    };
    let (dir, rules) = (&*utf8(&dir)?, &*utf8(&rules.join(CONFIG))?);
    let args = [
        &["git", "--no-banner", "--redact", "--config", rules][..],
        // a comment in an entry allows nothing, the rules do
        &[
            "--log-level",
            "error",
            "--exit-code",
            &exit,
            "--ignore-gitleaks-allow",
        ],
        &["--report-format", "json", "--report-path", "-"],
        &["--gitleaks-ignore-path", dir, &log_opts, dir],
    ];
    let runner = git.clone().program("gitleaks");
    let out = match runner.out(&args.concat(), Run::default()) {
        Ok(out) => out,
        Err(err)
            if err
                .downcast_ref::<io::Error>()
                .is_some_and(|err| err.kind() == ErrorKind::NotFound) =>
        {
            let detail = "gitleaks is not on PATH, and nothing is pushed without a scan";
            return block(detail.to_owned(), Vec::new());
        }
        Err(err) => return Err(err).context("Cannot run gitleaks"),
    };
    // gitleaks exits with 0 when the git it runs fails, and then only its log tells
    if out.code == 0 && out.stderr.is_empty() {
        return Ok(());
    }
    let findings: Vec<Finding> = match out.code {
        // the error of a parser can quote its input
        FOUND => serde_json::from_slice(&out.stdout)
            .ok()
            .context("Unexpected report from gitleaks")?,
        _ => {
            let why = match out.code {
                -1 => "killed or out of time".to_owned(),
                code => format!("exit code {code}"),
            };
            let detail = format!(
                "The scan for secrets did not finish ({why}), run gitleaks git --redact --ignore-gitleaks-allow --gitleaks-ignore-path {dir} --config {rules} '{log_opts}' {dir} to see why",
                dir = quote(dir),
                rules = quote(rules)
            );
            return block(detail, Vec::new());
        }
    };
    let found: Vec<String> = findings
        .iter()
        .map(|f| {
            let commit = f.commit.get(..8).unwrap_or(&f.commit);
            format!("{} in {}:{} of {commit}", f.rule, f.file, f.start_line)
        })
        .collect();
    let paths: BTreeSet<String> = findings.into_iter().map(|f| f.file).collect();
    let commits = git.ok(&["rev-list", "--count", range])?;
    let from = range.split("..").next().unwrap_or_default();
    let detail = format!(
        "The commits to push hold secrets: {}. Leave this to the owner unless all unpushed commits, {} in all, are your own. If they are, run git reset --soft {from}, remove the secret and commit all of it again. A false finding can be allowed in {CONFIG}",
        found.join(", "),
        commits.trim_end()
    );
    block(detail, paths.into_iter().collect())
}
