//! The checks that commits have to pass before a push, and the push

use std::collections::BTreeSet;
use std::fs;
use std::path::{self, PathBuf};

use anyhow::{Context, anyhow};

use super::state::{BlockReason, Status};
use super::{Outcome, Progress, Step, Stop, Sync, secrets, short, stamp};
use crate::atomic;
use crate::config::{self, Config};
use crate::entry;
use crate::git::{Run, failure, rev};
use crate::history::{Depth, check_range};
use crate::problem::Level;
use crate::shell::cahier;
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
        let cfg = &self.vet(&format!("{theirs}..{ours}"), ours)?;
        let tree = rev(self.git, &format!("{ours}^{{tree}}"))?;
        // the commit may have been checked under an edit of the configuration that is gone by now
        if tree.is_none() || tree != self.opts.checked || cfg.text != self.cfg.text {
            self.check_tree(ours, cfg)?;
        }
        let (pushed, refused) = self.send(&self.cfg.sync.remote, ours, Some(theirs))?;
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

    // stops when a commit of `range`, which ends at `tip`, holds a secret or has an error, else returns the
    // configuration of `tip`
    pub(super) fn vet(&self, range: &str, tip: &str) -> anyhow::Result<Config> {
        let rules = self.rules(tip)?;
        // first, since the errors of the check quote the entries
        secrets::scan(self.git, &rules, range)?;
        let cfg = Config::load(&rules)?;
        self.check_commits(range, &cfg)?;
        Ok(cfg)
    }

    // a directory with the scan rules and the configuration of `ours`, which no edit reaches, once the worktree has both
    // as they are there
    fn rules(&self, ours: &str) -> anyhow::Result<PathBuf> {
        let dir = path::absolute(self.git.common_dir()?.join("cahier/rules"))?;
        fs::create_dir_all(&dir).with_context(|| format!("Cannot create {}", dir.display()))?;
        let mut objects = self.git.objects()?;
        for name in [secrets::CONFIG, config::FILE] {
            let blob = objects.read(&format!("{ours}:{name}"))?;
            let bytes = blob.map(|(_, bytes)| bytes);
            // a file that cannot be read is another one too
            if fs::read(self.root.join(name)).ok() != bytes {
                let detail = format!(
                    "{name} in the worktree is not the one of {}, whose rules the push has to pass. Commit or restore it if the edit is yours, a later sync pushes",
                    short(ours)
                );
                return Err(Stop::blocked(
                    BlockReason::Dirty,
                    detail,
                    vec![name.to_owned()],
                ));
            }
            let Some(bytes) = bytes else {
                let detail = format!("{name} is missing, and nothing is pushed without it");
                return Err(Stop::blocked(BlockReason::Secrets, detail, Vec::new()));
            };
            atomic::write(&dir.join(name), &bytes)?;
        }
        Ok(dir)
    }

    // pushes `tip` to the branch at `remote`, and tells beside an error whether the branch was refused
    //
    // with `held`, which `tip` contains, only while the branch is still there, since a plain push brings back what was
    // taken off the remote after the fetch
    pub(super) fn send(
        &self,
        remote: &str,
        tip: &str,
        held: Option<&str>,
    ) -> anyhow::Result<(anyhow::Result<()>, bool)> {
        let lease = held.map(|held| format!("--force-with-lease={}:{held}", self.refs.local));
        let refspec = format!("{tip}:{}", self.refs.local);
        // the hint of git names commands that are not for here, and a tag would leave without a scan
        let args = [
            &["-c", "advice.pushUpdateRejected=false"][..],
            &["push", "--quiet", "--porcelain", "--no-follow-tags"],
            &lease.as_deref().into_iter().collect::<Vec<_>>(),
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

    // stops when a commit of `range` has an error, since what is pushed is not rewritten
    fn check_commits(&self, range: &str, cfg: &Config) -> anyhow::Result<()> {
        // a scope can name too much once the remote has a part of the change, which no session can repair on top
        let commits = check_range(self.git, range, Depth::Commit, cfg)?;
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
        let theirs = range.split("..").next().unwrap_or_default();
        let detail = format!(
            "{} of the commits to push cannot go out as they are, the first is {first}. {} log lists every problem. The repair rewrites local commits, so leave it to the owner unless all unpushed commits, {} in all, are your own. If they are, run git reset --soft {theirs} and commit again only the files those commits changed",
            errors.len(),
            cahier(),
            commits.len()
        );
        Err(Stop::blocked(BlockReason::BadCommit, detail, Vec::new()))
    }

    fn check_tree(&self, commit: &str, cfg: &Config) -> anyhow::Result<()> {
        let snapshot = Snapshot::from_tree(self.git, commit, cfg)?;
        let mut errors = entry::check(&snapshot, cfg)?.problems;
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
