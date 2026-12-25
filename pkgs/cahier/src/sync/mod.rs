//! Bringing the local branch and the remote's together, without ever forcing either
//!
//! A run holds the sync lock throughout and the repository only while it moves the branch, so that no commit waits
//! for a network. Everything else works on fixed commit ids, and a commit that lands meanwhile is found by the
//! comparison with HEAD that starts each move.

pub mod auto;
pub mod replay;
pub mod resolve;
mod secrets;
pub mod state;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, anyhow, bail, ensure};
use serde::Serialize;

use crate::cli::cahier;
use crate::config::Config;
use crate::entry;
use crate::git::{BATCH_LIMIT, Git, Run};
use crate::head::{
    Guard, Moved, answer, branch, contains, failure, records, rev, staged, unfinished,
};
use crate::history::{Depth, check_range};
use crate::lock::{LockError, RepoLock};
use crate::problem::Level;
use crate::snapshot::Snapshot;
use replay::Takes;
use state::{BlockReason, Blocked, Stamp, Status};

/// How long a run waits for another one to end, unless its caller has something better to do
pub const LOCK_WAIT: Duration = Duration::from_secs(30);

/// Moves tried while commits keep landing
const MOVES: usize = 4;

/// Pushes tried while other machines push first
const PUSHES: usize = 3;

/// Limit of the calls that write the worktree, since one that is killed leaves part of the files written
const WORKTREE_LIMIT: Duration = Duration::from_secs(120);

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "camelCase")]
pub enum Outcome {
    InStep,
    /// The branch and the worktree went forward to the remote's tip
    Moved {
        from: String,
        to: String,
        /// Local commits left out because the remote has their change
        applied: usize,
        /// The local tip before the remote's history was adopted
        #[serde(rename = "oldTip", skip_serializing_if = "Option::is_none")]
        old_tip: Option<String>,
    },
    Pushed {
        commits: usize,
        applied: usize,
        #[serde(rename = "oldTip", skip_serializing_if = "Option::is_none")]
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
/// The mirrors follow once the branch and the remote are in step. A mirror that fails has its stamp in the state and
/// changes nothing about the outcome.
pub fn run(git: &Git, root: &Path, cfg: &Config, opts: &SyncOptions) -> anyhow::Result<Outcome> {
    let git = &git.clone().limit(BATCH_LIMIT);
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
    if opts.mirror && in_step {
        run.mirrors()?;
    }
    Ok(outcome)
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

/// How a move of the branch ended
enum Move {
    Done,
    /// HEAD was not where the move starts, and nothing changed
    Elsewhere,
    Stopped(Outcome),
}

fn blocked(reason: BlockReason, detail: String, paths: Vec<String>) -> Outcome {
    Outcome::Blocked(Blocked::now(reason, detail, paths))
}

impl Sync<'_> {
    // one run with the remote, with its result in the state
    fn origin(&self) -> anyhow::Result<Outcome> {
        let Some(_lock) = lock(self.git, self.opts.lock_wait)? else {
            return Ok(Outcome::Running);
        };
        let mut status = Status::load(self.git)?;
        let outcome = self.steps(&mut status);
        // a failed run decided nothing, so an earlier block stands
        match &outcome {
            // the run got past whatever stopped or failed before
            Ok(Outcome::Blocked(stop)) if stop.tips.is_some() => {
                status.conflict = Some(stop.clone());
                (status.blocked, status.last_failure) = (None, None);
            }
            // of this worktree alone, while the state belongs to all of them
            Ok(Outcome::Blocked(stop)) if stop.reason == BlockReason::HeadNotOnBranch => {}
            Ok(Outcome::Blocked(stop)) => status.blocked = Some(stop.clone()),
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

    // pushes the tip the remote has to the mirrors that lack it, without the lock, since one may be slow
    fn mirrors(&self) -> anyhow::Result<()> {
        let Some(tip) = Status::load(self.git)?.joined_origin else {
            return Ok(());
        };
        let names = self.git.ok(&["remote"])?;
        let mut stamps = BTreeMap::new();
        for name in names.lines().filter(|name| *name != self.cfg.sync.remote) {
            let tracking = format!("refs/remotes/{name}/{}", self.cfg.sync.branch);
            let pushed = match rev(self.git, &tracking)? {
                Some(has) if contains(self.git, &has, &tip)? => Ok(()),
                _ => self.send(name, &tip)?.0,
            };
            stamps.insert(name.to_owned(), stamp(&pushed));
        }
        // the mirrors have what they got, and the next run finds out again
        let Some(_lock) = lock(self.git, self.opts.lock_wait)? else {
            eprintln!("The results of the mirrors are not stored, another sync is running");
            return Ok(());
        };
        let mut status = Status::load(self.git)?;
        status.mirrors = stamps;
        status.save(self.git)
    }

    fn steps(&self, status: &mut Status) -> anyhow::Result<Outcome> {
        if let Some(stop) = off_branch(self.git, self.cfg)? {
            return Ok(Outcome::Blocked(stop));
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
            match self.settle(&theirs, status, &mut progress)? {
                Step::Done(Outcome::Blocked(mut stop)) => {
                    let again = matches!(stop.reason, BlockReason::Dirty | BlockReason::SignFailed);
                    if again && progress.takes.is_some() {
                        stop.detail.push_str(". Then run the same command again");
                    }
                    return Ok(Outcome::Blocked(stop));
                }
                Step::Done(outcome) => return Ok(outcome),
                Step::Refused(err) => refused = Some((theirs, err)),
            }
        }
        Ok(Outcome::Busy {
            detail: format!("Other machines pushed first {PUSHES} times, try again"),
        })
    }

    // counts what git pull or another plain git command brought since the last run as shared, so that a rewrite of it
    // is noticed
    fn join_pulled(&self, status: &mut Status) -> anyhow::Result<()> {
        let ours = rev(self.git, &self.refs.local)?;
        let known = rev(self.git, &self.refs.tracking)?;
        if let (Some(ours), Some(known), Some(joined)) = (ours, known, &status.joined_origin)
            && contains(self.git, &ours, &known)?
            && contains(self.git, &known, joined)?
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
                return Ok(Step::Done(Outcome::Blocked(stop)));
            }
            // the last shared tip, when the commits up to it are left behind
            let left = match self.rewritten(&ours, theirs, status)? {
                Ok(left) => left,
                Err(stop) => return Ok(Step::Done(stop)),
            };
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
                match self.replay(&ours, &target, left.as_deref(), takes)? {
                    Ok(replayed) => replayed,
                    Err(stop) => return Ok(Step::Done(Outcome::Blocked(stop))),
                }
            };
            let reflog = match behind {
                true => "cahier sync: fast-forward".to_owned(),
                false => format!("cahier sync: replay, {applied} already applied"),
            };
            match self.move_to(&ours, &new, &reflog)? {
                Move::Done => {}
                Move::Elsewhere => continue,
                Move::Stopped(outcome) => return Ok(Step::Done(outcome)),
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
        Ok(Step::Done(Outcome::Busy {
            detail: format!("The branch moved {MOVES} times during the sync, try again"),
        }))
    }

    // the conflict an earlier run found, as long as `ours` and `theirs` still have it, and forgotten after that
    //
    // One from before a rewrite is over, since its tip of the remote descends from the lost one. One that an adopt found stands
    // before the rewrite is reported again, since its command is what finishes the adopt.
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

    // the stop when one of the two tips does not descend from the last one they shared, which is returned instead when
    // the remote's history is adopted and the local branch still has the old one
    fn rewritten(
        &self,
        ours: &str,
        theirs: &str,
        status: &mut Status,
    ) -> anyhow::Result<Result<Option<String>, Outcome>> {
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
                    (true, true) => return Ok(Ok(None)),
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
                    (true, false) if self.opts.adopt => return Ok(Ok(Some(joined.clone()))),
                    (true, false) => ("the remote", adopt),
                    // the rewrite is on both sides already
                    (false, false)
                        if contains(self.git, ours, theirs)?
                            || contains(self.git, theirs, ours)? =>
                    {
                        if self.opts.adopt {
                            return Ok(Ok(None));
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
        Ok(Err(blocked(BlockReason::Rewritten, detail, Vec::new())))
    }

    // pushes `ours`, which contains `theirs`, once it passes
    fn push(
        &self,
        theirs: &str,
        ours: &str,
        status: &mut Status,
        progress: &mut Progress,
    ) -> anyhow::Result<Step> {
        // first, since the errors of the check quote the entries
        if let Some(found) = secrets::scan(self.git, self.root, theirs, ours)? {
            return Ok(Step::Done(Outcome::Blocked(found)));
        }
        if let Some(stop) = self.malformed(theirs, ours)? {
            return Ok(Step::Done(stop));
        }
        let tree = rev(self.git, &format!("{ours}^{{tree}}"))?;
        if (tree.is_none() || tree != self.opts.checked)
            && let Some(stop) = self.check(ours)?
        {
            return Ok(Step::Done(stop));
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
    fn send(&self, remote: &str, tip: &str) -> anyhow::Result<(anyhow::Result<()>, bool)> {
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

    // the stop when a commit of `theirs..ours` has an error, since what is pushed is not rewritten
    fn malformed(&self, theirs: &str, ours: &str) -> anyhow::Result<Option<Outcome>> {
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
            return Ok(None);
        };
        let detail = format!(
            "{} of the commits to push cannot go out as they are, the first is {first}. {} log lists every problem. The repair rewrites local commits, so leave it to the owner unless all unpushed commits, {} in all, are your own. If they are, run git reset --soft {theirs} and commit again only the files those commits changed",
            errors.len(),
            cahier(),
            commits.len()
        );
        Ok(Some(blocked(BlockReason::BadCommit, detail, Vec::new())))
    }

    fn check(&self, commit: &str) -> anyhow::Result<Option<Outcome>> {
        let snapshot = Snapshot::from_tree(self.git, commit, self.cfg)?;
        let mut errors = entry::check(&snapshot, self.cfg)?.problems;
        errors.retain(|problem| problem.level == Level::Error);
        let Some(first) = errors.first() else {
            return Ok(None);
        };
        let detail = format!(
            "The check of {} finds {} errors, the first is {first}. Commit a fix on top",
            short(commit),
            errors.len()
        );
        let paths: BTreeSet<String> = errors.into_iter().filter_map(|error| error.path).collect();
        let paths = paths.into_iter().collect();
        Ok(Some(blocked(BlockReason::CheckFailed, detail, paths)))
    }

    /// Moves the branch, the index and the worktree from `old` to `new`, or changes nothing
    fn move_to(&self, old: &str, new: &str, reflog: &str) -> anyhow::Result<Move> {
        let guard = match Guard::acquire(self.git)? {
            Ok(guard) => guard,
            Err(detail) => return Ok(Move::Stopped(Outcome::Busy { detail })),
        };
        if let Some(stop) = off_branch(&guard.git, self.cfg)? {
            return Ok(Move::Stopped(Outcome::Blocked(stop)));
        }
        if rev(&guard.git, "HEAD")?.as_deref() != Some(old) {
            return Ok(Move::Elsewhere);
        }
        let dirty = |detail, paths| blocked(BlockReason::Dirty, detail, paths);
        if let Some(detail) = unfinished(&guard.git, &staged(&guard.git)?)? {
            return Ok(Move::Stopped(dirty(detail, Vec::new())));
        }
        let mut stop = None;
        let edit = |index: &Git| {
            let index = index.clone().limit(WORKTREE_LIMIT);
            // read-tree takes a file for changed when its time is, and the code only says that some file differs
            index.out(&["update-index", "-q", "--refresh"], Run::default())?;
            let paths = in_the_way(&index, old, new)?;
            if !paths.is_empty() {
                let detail = format!(
                    "Uncommitted work is in the way of {} in {}. Commit what is yours. Leave a file of another session alone, the sync goes on once that session commits it",
                    short(new),
                    paths.join(", ")
                );
                stop = Some(dirty(detail, paths));
                bail!("Uncommitted work is in the way");
            }
            // refuses before it writes anything, for an edit made since or a file marked as unchanged
            let out = index.out(&["read-tree", "-m", "-u", old, new], Run::default())?;
            if out.code != 0 {
                let detail = failure("git read-tree", &out);
                stop = Some(dirty(detail.clone(), Vec::new()));
                bail!(detail);
            }
            Ok(())
        };
        // exact, since every path that changes held what `old` has
        let undo = |index: &Git| {
            let index = index.clone().limit(WORKTREE_LIMIT);
            index
                .ok(&["read-tree", "-m", "-u", new, old])
                .context("The worktree stays at the new commit")?;
            Ok(())
        };
        let moved = guard.move_with(old, new, reflog, edit, undo);
        if let Some(stop) = stop {
            return Ok(Move::Stopped(stop));
        }
        match moved? {
            Moved::Landed => {}
            Moved::Elsewhere => return Ok(Move::Elsewhere),
            Moved::Refused(why) => bail!(why),
        }
        // git checkout -b and git branch -m do not wait for the index, and what moved is the branch HEAD named then
        if let Some(ours) = rev(&guard.git, &self.refs.local)?
            && contains(&guard.git, &ours, new)?
        {
            return Ok(Move::Done);
        }
        let detail = format!(
            "Another branch was checked out during the move, and {} is at {} in place of {}",
            branch(&guard.git)?.as_deref().unwrap_or("a detached HEAD"),
            short(new),
            self.refs.local
        );
        let stop = blocked(BlockReason::HeadNotOnBranch, detail, Vec::new());
        Ok(Move::Stopped(stop))
    }
}

fn stamp(result: &anyhow::Result<()>) -> Stamp {
    Stamp::now(result.as_ref().err().map(|err| format!("{err:#}")))
}

fn short(sha: &str) -> &str {
    &sha[..8]
}

/// The paths that a move from `old` to `new` would write and that hold uncommitted work, staged, edited, deleted or
/// untracked, where `index` is git with a refreshed index
///
/// read-tree refuses most of them itself, but it writes over ignored files and brings deleted ones back.
fn in_the_way(index: &Git, old: &str, new: &str) -> anyhow::Result<Vec<String>> {
    let list = |args: &[&str]| -> anyhow::Result<BTreeSet<String>> {
        let out = index.ok_bytes(args, Run::default())?;
        Ok(records(&out)?.into_iter().map(str::to_owned).collect())
    };
    let names = ["-z", "--name-only", "--no-renames"];
    let changes = list(&[&["diff-tree", "-r"], &names[..], &[old, new]].concat())?;
    let edited = list(&[&["diff-index"], &names[..], &[old]].concat())?;
    let untracked = list(&["ls-files", "-z", "--others"])?;
    // a file in place of a directory, or the other way around
    let below = |path: &str, dir: &str| {
        path.strip_prefix(dir)
            .is_some_and(|rest| rest.starts_with('/'))
    };
    let blocks = |path: &str| {
        let path = path.trim_end_matches('/');
        changes
            .iter()
            .any(|change| change == path || below(change, path) || below(path, change))
    };
    let work = edited.union(&untracked);
    Ok(work.filter(|path| blocks(path)).cloned().collect())
}
