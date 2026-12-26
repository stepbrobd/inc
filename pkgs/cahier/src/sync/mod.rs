//! Bringing the local branch and the remote's together, without ever forcing either
//!
//! A run holds the sync lock throughout and the repository only while it moves the branch, so that no commit waits
//! for a network. Everything else works on fixed commit ids, and a commit that lands meanwhile is found by the
//! comparison with HEAD that starts each move.

mod advance;
pub mod auto;
mod push;
pub mod replay;
pub mod resolve;
mod secrets;
pub mod state;

use std::collections::BTreeMap;
use std::fmt;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use serde::Serialize;

use crate::config::Config;
use crate::git::{BATCH_LIMIT, Git, Run, answer, contains, failure, rev};
use crate::head::{at_top, branch};
use crate::lock::{LockError, RepoLock};
use crate::shell::cahier;
use replay::Takes;
use state::{BlockReason, Blocked, Stamp, Status};

/// How long a run waits for another one to end, unless its caller has something better to do
pub const LOCK_WAIT: Duration = Duration::from_secs(30);

/// Moves tried while commits keep landing
const MOVES: usize = 4;

/// Pushes tried while other machines push first
const PUSHES: usize = 3;

#[derive(Debug, Clone, Default)]
pub struct SyncOptions {
    /// Limit of each call to the remote
    pub network_timeout: Duration,
    /// How long to wait for another run to end
    pub lock_wait: Duration,
    /// Results for paths that conflict
    pub takes: Option<Takes>,
    /// Goes on from the remote's history when that was rewritten
    pub adopt: bool,
    /// Pushes to every other remote as well
    pub mirror: bool,
    /// Stops short of a replay and of a push
    pub pull: bool,
    /// A tree that passed `check` already
    pub checked: Option<String>,
}

/// What [`run`] did
#[derive(Debug, Serialize)]
pub struct Report {
    #[serde(flatten)]
    pub outcome: Outcome,
    /// The push to each mirror, empty when they were not asked for or had no turn
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub mirrors: BTreeMap<String, Stamp>,
}

/// How the branch and the remote's came together
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    InStep,
    /// The branch and the worktree went forward to the remote's tip
    Moved {
        from: String,
        to: String,
        /// Local commits left out because the remote has their change
        applied: usize,
        /// The local tip before the remote's history was adopted
        #[serde(skip_serializing_if = "Option::is_none")]
        old_tip: Option<String>,
    },
    Pushed {
        commits: usize,
        applied: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        old_tip: Option<String>,
    },
    /// Local commits are left to a run that is not limited to [`SyncOptions::pull`]
    Unpushed,
    /// Somebody has to act first
    Blocked(Blocked),
    /// Another run holds the sync lock, and nothing was done
    Running,
    /// Another process was in the way, and a later run may do better
    Busy {
        detail: String,
    },
}

/// The names of the synced branch
pub struct Refs {
    pub local: String,
    /// Where git keeps the tip of the last fetch
    pub tracking: String,
}

impl Refs {
    pub fn new(cfg: &Config) -> Refs {
        let (remote, branch) = (&cfg.sync.remote, &cfg.sync.branch);
        Refs {
            local: format!("refs/heads/{branch}"),
            tracking: format!("refs/remotes/{remote}/{branch}"),
        }
    }
}

/// Fetches the remote's branch, then moves the local one forward to it or pushes the local commits, which are replayed
/// on top of it first when both have some
///
/// The commits to push have to pass a scan for secrets as a whole, the checks of `log` each and `check` at their tip.
/// The branch and the worktree move together, and only when no uncommitted work is in the way. When either branch lost
/// the last tip they shared, history was rewritten and nothing happens until somebody looks. A push that another
/// machine's overtook starts over with the fetch.
///
/// A conflict stands for every run without takes until one of the branches loses a tip it was found on or the local one
/// gets the remote's, so that its command and the versions it names stay as they were read.
///
/// The state is stored after every run that got the lock. An `Err` is a failed call, one to the remote among them.
///
/// The mirrors follow once the branch and the remote are in step. A mirror that fails changes nothing about the
/// outcome.
pub fn run(git: &Git, root: &Path, cfg: &Config, opts: &SyncOptions) -> anyhow::Result<Report> {
    let git = &git.clone().limit(BATCH_LIMIT);
    at_top(git, root)?;
    let run = Sync {
        git,
        net: git.clone().batch().limit(opts.network_timeout),
        root,
        cfg,
        refs: Refs::new(cfg),
        opts,
    };
    let outcome = run.origin()?;
    let in_step = matches!(
        outcome,
        Outcome::InStep | Outcome::Moved { .. } | Outcome::Pushed { .. }
    );
    let mirrors = if opts.mirror && in_step {
        run.mirrors()?
    } else {
        BTreeMap::new()
    };
    Ok(Report { outcome, mirrors })
}

/// Commits that the remote lacks and that the local branch lacks as of the last fetch, `None` before the first
pub fn counts(git: &Git, cfg: &Config) -> anyhow::Result<Option<(usize, usize)>> {
    let refs = Refs::new(cfg);
    let (Some(ours), Some(theirs)) = (rev(git, &refs.local)?, rev(git, &refs.tracking)?) else {
        return Ok(None);
    };
    let range = format!("{ours}...{theirs}");
    let out = git.ok(&["rev-list", "--count", "--left-right", &range])?;
    let (ahead, behind) = out
        .trim_end()
        .split_once('\t')
        .with_context(|| format!("Unexpected output from git rev-list: {out:?}"))?;
    Ok(Some((ahead.parse()?, behind.parse()?)))
}

/// The stop of a run in a worktree whose HEAD is not on the synced branch
pub fn off_branch(git: &Git, cfg: &Config) -> anyhow::Result<Option<Blocked>> {
    let synced = Refs::new(cfg).local;
    let at = branch(git)?;
    if at.as_ref() == Some(&synced) {
        return Ok(None);
    }
    let detail = format!(
        "HEAD is {}, and sync works on {synced} alone. If you did not check it out, leave it alone, the sync goes on once {synced} is checked out again",
        at.as_deref().unwrap_or("detached")
    );
    Ok(Some(Blocked::now(
        BlockReason::HeadNotOnBranch,
        detail,
        Vec::new(),
    )))
}

// the lock of a whole run, `None` when another one kept it for `wait`
fn lock(git: &Git, wait: Duration) -> anyhow::Result<Option<RepoLock>> {
    match RepoLock::acquire_sync(&git.common_dir()?, wait) {
        Ok(lock) => Ok(Some(lock)),
        Err(LockError::Busy) => Ok(None),
        Err(LockError::Io(err)) => Err(err).context("Cannot take the sync lock"),
    }
}

struct Sync<'a> {
    git: &'a Git,
    /// git for calls to the remote, which never prompt
    net: Git,
    root: &'a Path,
    cfg: &'a Config,
    refs: Refs,
    opts: &'a SyncOptions,
}

/// The error that ends a run early with an outcome, raised at any depth and caught in [`Sync::origin`]
#[derive(Debug)]
struct Stop(Outcome);

impl Stop {
    fn blocked(reason: BlockReason, detail: String, paths: Vec<String>) -> anyhow::Error {
        Blocked::now(reason, detail, paths).into()
    }

    fn busy(detail: String) -> anyhow::Error {
        Stop(Outcome::Busy { detail }).into()
    }
}

impl From<Blocked> for anyhow::Error {
    fn from(stop: Blocked) -> anyhow::Error {
        anyhow::Error::new(Stop(Outcome::Blocked(stop)))
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "The sync stops: {:?}", self.0)
    }
}

impl std::error::Error for Stop {}

/// How a try with one tip of the remote ended
enum Step {
    Done(Outcome),
    /// The remote refused the push, which a push from elsewhere may explain
    Refused(anyhow::Error),
}

/// What the tries of one run share
struct Progress {
    /// Used up by the replay that lands
    takes: Option<Takes>,
    /// Commits left out so far
    applied: usize,
    /// The local tip that an adopt left behind
    old_tip: Option<String>,
}

impl Sync<'_> {
    // one run with the remote, with its result in the state
    fn origin(&self) -> anyhow::Result<Outcome> {
        let Some(_lock) = lock(self.git, self.opts.lock_wait)? else {
            return Ok(Outcome::Running);
        };
        let mut status = Status::load(self.git)?;
        let outcome = self
            .steps(&mut status)
            .or_else(|err| err.downcast::<Stop>().map(|Stop(outcome)| outcome));
        // a failed run decided nothing, so an earlier block stands
        match &outcome {
            // the run got past whatever stopped or failed before
            Ok(Outcome::Blocked(stop)) if stop.tips.is_some() => {
                status.conflict = Some(stop.clone());
                (status.blocked, status.last_failure) = (None, None);
            }
            // of this worktree alone, while the state belongs to all of them
            Ok(Outcome::Blocked(stop)) if stop.reason == BlockReason::HeadNotOnBranch => {}
            Ok(Outcome::Blocked(stop)) => {
                (status.blocked, status.last_failure) = (Some(stop.clone()), None);
            }
            Ok(Outcome::Running) => {}
            Ok(Outcome::Busy { detail }) => {
                status.last_failure = Some(Stamp::now(Some(detail.clone())));
            }
            Err(err) => status.last_failure = Some(Stamp::now(Some(format!("{err:#}")))),
            // whatever stopped the push still does, unless this run went past it
            Ok(Outcome::Unpushed) => {
                let rewritten = |stop: &mut Blocked| stop.reason == BlockReason::Rewritten;
                status.blocked.take_if(rewritten);
                if status.last_push.as_ref().is_none_or(|push| push.ok) {
                    status.last_failure = None;
                }
            }
            Ok(_) => (status.blocked, status.last_failure) = (None, None),
        }
        match (outcome, status.save(self.git)) {
            (Err(err), Err(unsaved)) => Err(err.context(format!("{unsaved:#}"))),
            (outcome, saved) => outcome.and_then(|outcome| saved.map(|()| outcome)),
        }
    }

    // pushes the tip the remote has to the mirrors, once what each lacks passes, since plain git may have put it on the
    // remote. it pushes without the lock, since one may be slow
    fn mirrors(&self) -> anyhow::Result<BTreeMap<String, Stamp>> {
        let mut stamps = BTreeMap::new();
        let Some(tip) = Status::load(self.git)?.joined_origin else {
            return Ok(stamps);
        };
        let names = self.git.ok(&["remote"])?;
        let names = names.lines().filter(|name| *name != self.cfg.sync.remote);
        let Some(vetting) = lock(self.git, self.opts.lock_wait)? else {
            eprintln!("The mirrors are left out, another sync is running");
            return Ok(stamps);
        };
        let vetted: Vec<_> = names
            .map(|name| (name, self.vet_mirror(name, &tip)))
            .collect();
        drop(vetting);
        for (name, vetted) in vetted {
            let pushed = match vetted {
                Ok(()) => self.send(name, &tip, None)?.0,
                refused => refused,
            };
            stamps.insert(name.to_owned(), stamp(&pushed));
        }
        // the mirrors have what they got, and the next run finds out again
        let Some(_lock) = lock(self.git, self.opts.lock_wait)? else {
            eprintln!("The results of the mirrors are not stored, another sync is running");
            return Ok(stamps);
        };
        let mut status = Status::load(self.git)?;
        status.mirrors = stamps.clone();
        status.save(self.git)?;
        Ok(stamps)
    }

    // checks what the mirror `name` lacks of `tip`, by what the last push or fetch left there
    fn vet_mirror(&self, name: &str, tip: &str) -> anyhow::Result<()> {
        let range = match rev(
            self.git,
            &format!("refs/remotes/{name}/{}", self.cfg.sync.branch),
        )? {
            Some(has) if has == tip => return Ok(()),
            Some(has) => format!("{has}..{tip}"),
            None => tip.to_owned(),
        };
        let Err(err) = self.vet(&range, tip) else {
            return Ok(());
        };
        // without the advice after it, which is for commits that no remote has
        let why = format!("{err:#}");
        let why = why.split(". ").next().unwrap_or_default();
        bail!(
            "{why}. {} has them already, leave this to the owner",
            self.cfg.sync.remote
        )
    }

    fn steps(&self, status: &mut Status) -> anyhow::Result<Outcome> {
        if let Some(stop) = off_branch(self.git, self.cfg)? {
            return Err(stop.into());
        }
        let mut progress = Progress {
            takes: self.opts.takes.clone(),
            applied: 0,
            old_tip: None,
        };
        self.join_pulled(status)?;
        let mut refused: Option<(String, anyhow::Error)> = None;
        for push in 0..=PUSHES {
            let fetched = self.fetch();
            status.last_fetch = Some(stamp(&fetched));
            fetched?;
            let theirs = self.tip(&self.refs.tracking)?;
            match refused.take() {
                // nobody else pushed, so the next try would end the same way
                Some((tip, err)) if tip == theirs => return Err(err),
                _ if push == PUSHES => break,
                _ => {}
            }
            match self.settle(&theirs, status, &mut progress) {
                Ok(Step::Done(outcome)) => return Ok(outcome),
                Ok(Step::Refused(err)) => refused = Some((theirs, err)),
                Err(mut err) => {
                    if progress.takes.is_some()
                        && let Some(Stop(Outcome::Blocked(stop))) = err.downcast_mut()
                        && matches!(stop.reason, BlockReason::Dirty | BlockReason::SignFailed)
                    {
                        stop.detail.push_str(". Then run the same command again");
                    }
                    return Err(err);
                }
            }
        }
        Err(Stop::busy(format!(
            "Other machines pushed first {PUSHES} times, try again"
        )))
    }

    // counts what git clone, git pull or another plain git command brought since the last run as shared, so that a
    // rewrite of it is noticed
    fn join_pulled(&self, status: &mut Status) -> anyhow::Result<()> {
        let ours = rev(self.git, &self.refs.local)?;
        let known = rev(self.git, &self.refs.tracking)?;
        if let (Some(ours), Some(known)) = (ours, known)
            && contains(self.git, &ours, &known)?
            && match &status.joined_origin {
                Some(joined) => contains(self.git, &known, joined)?,
                None => true,
            }
        {
            status.joined_origin = Some(known);
        }
        Ok(())
    }

    // brings the local branch and `theirs` together
    fn settle(
        &self,
        theirs: &str,
        status: &mut Status,
        progress: &mut Progress,
    ) -> anyhow::Result<Step> {
        for _ in 0..MOVES {
            let ours = self.tip(&self.refs.local)?;
            if progress.takes.is_none()
                && let Some(stop) = self.standing(&ours, theirs, status)?
            {
                return Err(stop.into());
            }
            // the last shared tip, when the commits up to it are left behind
            let left = self.rewritten(&ours, theirs, status)?;
            let (target, takes) = match &progress.takes {
                Some(takes) => (self.target(theirs, &takes.onto)?, &takes.files[..]),
                None => (theirs.to_owned(), &[][..]),
            };
            let ahead = left.is_none() && contains(self.git, &ours, &target)?;
            let behind = contains(self.git, &target, &ours)?;
            ensure!(
                !(ahead || behind) || progress.takes.is_none(),
                "There is nothing to replay, leave --take and --onto out"
            );
            if ahead {
                status.joined_origin = Some(target);
                if ours == theirs {
                    return Ok(Step::Done(Outcome::InStep));
                }
                if self.opts.pull {
                    return Ok(Step::Done(Outcome::Unpushed));
                }
                return self.push(theirs, &ours, status, progress);
            }
            let (new, applied) = if behind {
                (target.clone(), 0)
            } else if self.opts.pull {
                return Ok(Step::Done(Outcome::Unpushed));
            } else {
                self.replay(&ours, &target, left.as_deref(), takes)?
            };
            let reflog = match behind {
                true => "cahier sync: fast-forward".to_owned(),
                false => format!("cahier sync: replay, {applied} already applied"),
            };
            if !self.move_to(&ours, &new, &reflog)? {
                continue;
            }
            status.joined_origin = Some(target.clone());
            if !behind {
                resolve::clear_conflicts(self.git)?;
                status.conflict = None;
            }
            if left.is_some() {
                progress.old_tip = Some(ours.clone());
            }
            progress.takes = None;
            progress.applied += applied;
            if new == theirs {
                return Ok(Step::Done(Outcome::Moved {
                    from: ours,
                    to: new,
                    applied: progress.applied,
                    old_tip: progress.old_tip.take(),
                }));
            }
            if target == theirs {
                return self.push(theirs, &new, status, progress);
            }
        }
        Err(Stop::busy(format!(
            "The branch moved {MOVES} times during the sync, try again"
        )))
    }

    // the conflict an earlier run found, as long as `ours` and `theirs` still have it, and forgotten after that
    //
    // One from before a rewrite is over, since its tip of the remote descends from the lost one. One that an adopt found
    // stands before the rewrite is reported again, since its command is what finishes the adopt.
    fn standing(
        &self,
        ours: &str,
        theirs: &str,
        status: &mut Status,
    ) -> anyhow::Result<Option<Blocked>> {
        let Some(tips) = status.conflict.as_ref().and_then(|stop| stop.tips.as_ref()) else {
            return Ok(None);
        };
        let stands = contains(self.git, ours, &tips.commit)?
            && contains(self.git, theirs, &tips.onto)?
            && !contains(self.git, ours, &tips.onto)?
            && !contains(self.git, theirs, ours)?;
        status.conflict.take_if(|_| !stands);
        Ok(status.conflict.clone())
    }

    // the commit takes were made for, which `theirs` has to contain
    fn target(&self, theirs: &str, onto: &str) -> anyhow::Result<String> {
        match rev(self.git, &format!("{onto}^{{commit}}"))? {
            Some(target) if contains(self.git, theirs, &target)? => Ok(target),
            _ => bail!("{onto} is no commit of {}", self.refs.tracking),
        }
    }

    fn fetch(&self) -> anyhow::Result<()> {
        // the plus lets a rewritten branch in, for the comparison to find
        let refspec = format!("+{}:{}", self.refs.local, self.refs.tracking);
        let remote = &self.cfg.sync.remote;
        self.call(&["fetch", "--quiet", "--no-tags", remote, &refspec])
    }

    // one call to the remote, without the output of git beside its error
    fn call(&self, args: &[&str]) -> anyhow::Result<()> {
        let out = self.net.out(args, Run::default())?;
        if out.code != 0 {
            bail!(failure(&format!("git {}", args[0]), &out));
        }
        Ok(())
    }

    fn tip(&self, name: &str) -> anyhow::Result<String> {
        rev(self.git, name)?.with_context(|| format!("{name} has no commit"))
    }

    // stops when one of the two tips does not descend from the last one they shared, which is returned instead when the
    // remote's history is adopted and the local branch still has the old one
    fn rewritten(
        &self,
        ours: &str,
        theirs: &str,
        status: &mut Status,
    ) -> anyhow::Result<Option<String>> {
        if status.joined_origin.is_none() {
            status.joined_origin = answer(self.git, &["merge-base", ours, theirs])?;
        }
        let (what, next) = match &status.joined_origin {
            None => (
                "share no commit".to_owned(),
                "Check that this is the right remote".to_owned(),
            ),
            Some(joined) => {
                let adopt = format!(
                    "Run {} sync --adopt to go on from the remote's history",
                    cahier()
                );
                // no step here overwrites the remote, which may hold commits of another machine by now
                let (lost, next) = match (
                    contains(self.git, ours, joined)?,
                    contains(self.git, theirs, joined)?,
                ) {
                    (true, true) => return Ok(None),
                    // commits were dropped and none was made, so nothing is lost by going back
                    (false, true) if contains(self.git, joined, ours)? => (
                        "the local branch",
                        format!("Run git merge --ff-only {joined} and sync again"),
                    ),
                    (false, true) => (
                        "the local branch",
                        format!(
                            "Run git reset --soft {joined}, commit only your own change, since whatever else differs would undo commits of others, and sync again"
                        ),
                    ),
                    (true, false) if self.opts.adopt => return Ok(Some(joined.clone())),
                    (true, false) => ("the remote", adopt),
                    // the rewrite is on both sides already
                    (false, false)
                        if contains(self.git, ours, theirs)?
                            || contains(self.git, theirs, ours)? =>
                    {
                        if self.opts.adopt {
                            return Ok(None);
                        }
                        ("each of them", adopt)
                    }
                    (false, false) => (
                        "each of them",
                        "The owner of the wiki has to decide which history stays".to_owned(),
                    ),
                };
                let what = format!(
                    "last shared {}, which {lost} no longer holds",
                    short(joined)
                );
                (what, next)
            }
        };
        let detail = format!(
            "History was rewritten: {} at {} and {} at {} {what}. {next}",
            self.refs.local,
            short(ours),
            self.refs.tracking,
            short(theirs)
        );
        Err(Stop::blocked(BlockReason::Rewritten, detail, Vec::new()))
    }
}

fn stamp(result: &anyhow::Result<()>) -> Stamp {
    Stamp::now(result.as_ref().err().map(|err| format!("{err:#}")))
}

fn short(sha: &str) -> &str {
    &sha[..8]
}
