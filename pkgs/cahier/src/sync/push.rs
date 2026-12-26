//! The checks that commits have to pass before a push, and the push

use std::collections::BTreeSet;

use anyhow::anyhow;

use super::state::{BlockReason, Status};
use super::{Outcome, Progress, Step, Stop, Sync, secrets, short, stamp};
use crate::cli::cahier;
use crate::entry;
use crate::git::{Run, failure, rev};
use crate::history::{Depth, check_range};
use crate::problem::Level;
use crate::snapshot::Snapshot;

impl Sync<'_> {
    // pushes `ours`, which contains `theirs`, once it passes
    pub(super) fn push(
        &self,
        theirs: &str,
        ours: &str,
        status: &mut Status,
        progress: &mut Progress,
    ) -> anyhow::Result<Step> {
        // first, since the errors of the check quote the entries
        secrets::scan(self.git, self.root, theirs, ours)?;
        self.check_commits(theirs, ours)?;
        let tree = rev(self.git, &format!("{ours}^{{tree}}"))?;
        if tree.is_none() || tree != self.opts.checked {
            self.check_tree(ours)?;
        }
        let (pushed, refused) = self.send(&self.cfg.sync.remote, ours)?;
        status.last_push = Some(stamp(&pushed));
        match pushed {
            Err(err) if refused => return Ok(Step::Refused(err)),
            pushed => pushed?,
        }
        status.joined_origin = Some(ours.to_owned());
        let range = format!("{theirs}..{ours}");
        let commits = self.git.ok(&["rev-list", "--count", &range])?;
        Ok(Step::Done(Outcome::Pushed {
            commits: commits.trim_end().parse()?,
            applied: progress.applied,
            old_tip: progress.old_tip.take(),
        }))
    }

    // pushes `tip` to the branch at `remote`, and tells beside an error whether the branch was refused
    pub(super) fn send(
        &self,
        remote: &str,
        tip: &str,
    ) -> anyhow::Result<(anyhow::Result<()>, bool)> {
        let refspec = format!("{tip}:{}", self.refs.local);
        // the hint of git names commands that are not for here, and a tag would leave without a scan
        let args = [
            &["-c", "advice.pushUpdateRejected=false"][..],
            &["push", "--quiet", "--porcelain", "--no-follow-tags"],
            &[remote, &refspec],
        ]
        .concat();
        let out = self.net.out(&args, Run::default())?;
        // the line of a branch the remote or git itself refused, which is not among the errors
        let stdout = String::from_utf8_lossy(&out.stdout);
        let refused = stdout.lines().find(|line| line.starts_with('!'));
        let pushed = match out.code {
            0 => Ok(()),
            _ => {
                let why = refused.unwrap_or_default().replace('\t', " ");
                let message = format!("{}\n{why}", failure("git push", &out));
                Err(anyhow!(message.trim_end().to_owned()))
            }
        };
        Ok((pushed, refused.is_some()))
    }

    // stops when a commit of `theirs..ours` has an error, since what is pushed is not rewritten
    fn check_commits(&self, theirs: &str, ours: &str) -> anyhow::Result<()> {
        // a scope can name too much once the remote has a part of the change, which no session can repair on top
        let range = format!("{theirs}..{ours}");
        let commits = check_range(self.git, &range, Depth::Commit, self.cfg)?;
        let errors: Vec<String> = commits
            .iter()
            .filter_map(|commit| {
                let mut problems = commit.problems.iter();
                let error = problems.find(|problem| problem.level == Level::Error)?;
                Some(format!(
                    "{} ({}): {error}",
                    short(&commit.sha),
                    commit.subject
                ))
            })
            .collect();
        let Some(first) = errors.first() else {
            return Ok(());
        };
        let detail = format!(
            "{} of the commits to push cannot go out as they are, the first is {first}. {} log lists every problem. The repair rewrites local commits, so leave it to the owner unless all unpushed commits, {} in all, are your own. If they are, run git reset --soft {theirs} and commit again only the files those commits changed",
            errors.len(),
            cahier(),
            commits.len()
        );
        Err(Stop::blocked(BlockReason::BadCommit, detail, Vec::new()))
    }

    fn check_tree(&self, commit: &str) -> anyhow::Result<()> {
        let snapshot = Snapshot::from_tree(self.git, commit, self.cfg)?;
        let mut errors = entry::check(&snapshot, self.cfg)?.problems;
        errors.retain(|problem| problem.level == Level::Error);
        let Some(first) = errors.first() else {
            return Ok(());
        };
        let detail = format!(
            "The check of {} finds {} errors, the first is {first}. Commit a fix on top",
            short(commit),
            errors.len()
        );
        let paths: BTreeSet<String> = errors.into_iter().filter_map(|error| error.path).collect();
        let paths = paths.into_iter().collect();
        Err(Stop::blocked(BlockReason::CheckFailed, detail, paths))
    }
}
