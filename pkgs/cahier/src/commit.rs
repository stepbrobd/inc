//! Building, checking and publishing one commit of named paths
//!
//! A commit is HEAD with the named paths replaced. It is built in an index of its own, which neither includes nor
//! touches the work of other sessions.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use anyhow::{Context, ensure};
use serde::Serialize;

use crate::atomic;
use crate::cli::{cahier, quote};
use crate::config::{Commits, Config};
use crate::entry::{self, trim};
use crate::exit::Exit;
use crate::fmt::format_markdown;
use crate::git::{BATCH_LIMIT, Git, Run, failure, line, records, rev};
use crate::head::{
    Changes, Guard, Moved, Scratch, Staged, branch, change, entries, hold, staged, unfinished,
};
use crate::history::{person, scope_errors};
use crate::lock::RepoLock;
use crate::message::{harness_name, lint_message, model_id};
use crate::problem::Level;
use crate::prose;
use crate::snapshot::{INDEX, Snapshot, Target, below, missing, wanted};
use crate::sync::auto::Push;

/// Builds after the first, each on what moved, before giving up
const REBUILDS: usize = 3;

// modes of a tree entry
const FILE: &str = "100644";
const EXECUTABLE: &str = "100755";
const SYMLINK: &str = "120000";
const GITLINK: &str = "160000";

/// What to commit and how
#[derive(Debug, Clone, Default)]
pub struct CommitOptions {
    /// The subject, without a trailer
    pub message: String,
    /// The harness as the caller names it, where an empty name counts as none
    pub harness: Option<String>,
    /// The model as the caller names it, where an empty name counts as none
    pub model: Option<String>,
    /// Commits without a trailer, whatever `harness` and `model` hold, since both may come from the environment
    pub manual: bool,
    /// Stops before the commit
    pub dry_run: bool,
    pub strict: bool,
    /// Files and directories, absolute or relative to the working directory
    pub paths: Vec<String>,
}

/// What [`run`] did or found
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct CommitResult {
    pub ok: bool,
    pub dry_run: bool,
    /// The commit, set once the branch holds it even when an error follows
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    /// The whole message with its fixes applied
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The paths that differ between HEAD and the commit
    pub files: Vec<String>,
    /// The entries that were formatted on disk, or would be after a dry run
    pub reformatted: Vec<String>,
    /// What was repaired in the message, the harness and the model
    pub fixed: Vec<String>,
    pub warnings: Vec<String>,
    pub errors: Vec<String>,
    /// What became of the push that follows, which [`run`] leaves to its caller
    #[serde(skip_serializing_if = "Option::is_none")]
    pub push: Option<Push>,
}

/// Commits the named paths on top of HEAD as one checked and signed commit
///
/// A directory stands for the files below it that differ from HEAD, ignored ones left out. Named entries are
/// formatted, the resulting tree is checked whole, and so are the message, the scopes against the changed paths, the
/// trailer and the identity. The entries' `authors` and `updated` fields and the prose of added lines give warnings,
/// which `strict` turns into errors. One warning stays a warning then: an entry the formatter refuses is committed as
/// written, and its author cannot always change that.
///
/// The candidate is built and signed without a lock and published under a [`Guard`], when HEAD and the index entries of
/// the committed paths are still what it was built on. Otherwise it is built again from the files as they are then,
/// the last time with the repository locked, so that only plain git can get ahead of it once more.
///
/// The code is [`Exit::Usage`] for bad arguments, [`Exit::Contention`] when the branch kept moving or the lock or
/// the index stayed busy, and [`Exit::Failed`] for any other error. An `Err` means that git or the file system failed
/// before the branch was seen to have moved. Every failure after that is in the result, beside the commit's id.
pub fn run(
    git: &Git,
    root: &Path,
    cfg: &Config,
    opts: &CommitOptions,
) -> anyhow::Result<(CommitResult, Exit)> {
    let mut result = CommitResult {
        dry_run: opts.dry_run,
        ..CommitResult::default()
    };
    let exit = commit(git, root, cfg, opts, &mut result)?;
    result.ok = exit == Exit::Ok;
    Ok((result, exit))
}

fn commit(
    git: &Git,
    root: &Path,
    cfg: &Config,
    opts: &CommitOptions,
    result: &mut CommitResult,
) -> anyhow::Result<Exit> {
    let message = match message(cfg, opts, result) {
        Ok(message) => message,
        Err(usage) => {
            result.errors.push(usage);
            return Ok(Exit::Usage);
        }
    };
    let git = &git.clone().limit(BATCH_LIMIT);
    let branch = preflight(git, root, cfg, &mut result.errors)?;
    let Some(branch) = branch.filter(|_| result.errors.is_empty()) else {
        return Ok(Exit::Failed);
    };
    let plan = Plan {
        git,
        root,
        cfg,
        opts,
        branch,
        message,
    };
    let before = std::mem::take(&mut result.warnings);
    for build in 0..=REBUILDS {
        let held = if build == REBUILDS {
            match hold(git)? {
                Ok(lock) => Some(lock),
                Err(busy) => {
                    result.errors.push(busy);
                    return Ok(Exit::Contention);
                }
            }
        } else {
            None
        };
        let Some(head) = rev(git, "HEAD^{commit}")? else {
            result.errors.push(
                "HEAD has no commit yet, make the first one with git and commit on top of it"
                    .to_owned(),
            );
            return Ok(Exit::Failed);
        };
        let mut candidate = match plan.build(head)? {
            Ok(candidate) => candidate,
            Err(usage) => {
                result.warnings = before;
                result.errors.push(usage);
                // the arguments were right before another session changed the files
                return Ok(if build == 0 {
                    Exit::Usage
                } else {
                    Exit::Failed
                });
            }
        };
        plan.review(&mut candidate)?;
        result.files = candidate.files.clone();
        result.warnings = before.clone();
        result.warnings.append(&mut candidate.warnings);
        result.errors = std::mem::take(&mut candidate.errors);
        if opts.strict {
            let strict = result.warnings.drain(..).map(|w| format!("strict: {w}"));
            result.errors.extend(strict);
        }
        result.warnings.append(&mut candidate.refused);
        if !result.errors.is_empty() {
            return Ok(Exit::Failed);
        }
        if opts.dry_run {
            result.reformatted = candidate.reformatted.into_keys().collect();
            return Ok(Exit::Ok);
        }
        match plan.publish(&candidate, held, result)? {
            Published::Done(exit) => return Ok(exit),
            Published::Moved => {}
        }
    }
    result.errors.push(format!(
        "the branch or the named files in the index moved {} times while committing, try again",
        REBUILDS + 1
    ));
    Ok(Exit::Contention)
}

struct Message {
    /// The subject with its fixes applied and the trailer
    text: String,
    scopes: Option<Vec<String>>,
    /// The bare id of the model in the trailer
    model: Option<String>,
}

// the message that `opts` make, with its problems in `result`, or a usage error
fn message(
    cfg: &Config,
    opts: &CommitOptions,
    result: &mut CommitResult,
) -> Result<Message, String> {
    if opts.message.contains(['\r', '\n']) {
        return Err("the message is the subject alone, a commit has no body".to_owned());
    }
    let lint = lint_message(trim(&opts.message), cfg);
    let mut text = format!("{}\n", lint.subject);
    let mut model = None;
    if !opts.manual {
        let given = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());
        let (Some(harness), Some(named)) = (given(&opts.harness), given(&opts.model)) else {
            return Err(
                "pass --harness and --model for an agent's commit, or --manual for a person's own"
                    .to_owned(),
            );
        };
        let name = harness_name(&harness, &cfg.commits).ok_or_else(|| {
            let known = cfg.commits.harnesses.join(", ");
            format!("unknown harness {harness}, use one of {known}")
        })?;
        let id = model_id(&named, cfg)
            .ok_or_else(|| format!("model must be a bare lowercase identifier: {named}"))?;
        if name != harness {
            result.fixed.push(format!("harness {harness} reads {name}"));
        }
        if id != named {
            result.fixed.push(format!("model {named} reads {id}"));
        }
        text.push_str(&format!("\n{}: {name} ({id})\n", cfg.commits.trailer));
        model = Some(id);
    }
    for problem in lint.problems {
        if problem.fixable {
            result.fixed.push(problem.msg);
        } else if problem.level == Level::Error {
            result.errors.push(problem.msg);
        } else {
            result.warnings.push(problem.msg);
        }
    }
    result.message = Some(text.clone());
    Ok(Message {
        text,
        scopes: lint.scopes,
        model,
    })
}

// the checked out branch, with whatever keeps a commit from being made on it in `errors`
fn preflight(
    git: &Git,
    root: &Path,
    cfg: &Config,
    errors: &mut Vec<String>,
) -> anyhow::Result<Option<String>> {
    let prefix = git.ok(&["rev-parse", "--show-prefix"])?;
    ensure!(
        prefix.trim_end().is_empty(),
        "{} is not the top of its git worktree",
        root.display()
    );
    check_identity(git, &cfg.commits, errors)?;
    let branch = branch(git)?;
    if branch.is_none() {
        errors.push("HEAD is detached. If you did not detach it, another session may be in the middle of a rebase, so leave it alone and commit once a branch is checked out".to_owned());
    }
    errors.extend(unfinished(git, &staged(git)?)?);
    Ok(branch)
}

// what stays the same over the rebuilds of one commit
struct Plan<'a> {
    git: &'a Git,
    root: &'a Path,
    cfg: &'a Config,
    opts: &'a CommitOptions,
    /// Full name of the checked out branch
    branch: String,
    message: Message,
}

// one tree built on one HEAD, with what was found on the way
struct Candidate {
    head: String,
    /// The entries of the worktree's index as they were before any file was read
    staged: Vec<Staged>,
    tree: String,
    changes: Changes,
    files: Vec<String>,
    /// The bytes read and the formatted text of every file the formatter changed
    reformatted: BTreeMap<String, (Vec<u8>, String)>,
    warnings: Vec<String>,
    /// Warnings of files the formatter refused, which stay warnings under `strict`
    refused: Vec<String>,
    errors: Vec<String>,
}

enum Published {
    /// The result holds what happened
    Done(Exit),
    /// HEAD or a committed path in the index is not what the candidate was built on, and nothing changed
    Moved,
}

impl Plan<'_> {
    // builds the candidate on `head`, which is read before any file, so that a commit made in between fails the
    // compare-and-swap instead of being undone, or returns the message of a usage error
    fn build(&self, head: String) -> anyhow::Result<Result<Candidate, String>> {
        let mut out = Candidate {
            head,
            staged: staged(self.git)?,
            tree: String::new(),
            changes: Changes::new(),
            files: Vec::new(),
            reformatted: BTreeMap::new(),
            warnings: Vec::new(),
            refused: Vec::new(),
            errors: Vec::new(),
        };
        // signals wait while a scratch index exists, so there is none while files are read
        let (tracked, named) = {
            let scratch = Scratch::new(self.git)?;
            scratch.git.ok(&["read-tree", &out.head])?;
            let tracked: BTreeMap<String, String> = staged(&scratch.git)?
                .into_iter()
                .map(|entry| (entry.path.clone(), entry.mode().to_owned()))
                .collect();
            let named = self.named(&scratch.git, &tracked, &mut out)?;
            (tracked, named)
        };
        let named = match named {
            Ok(named) => named,
            Err(usage) => return Ok(Err(usage)),
        };
        for path in named {
            let old = tracked.get(&path).map(String::as_str);
            let entry = self.read(&path, old, &mut out)?;
            out.changes.insert(path, entry);
        }
        out.tree = {
            let scratch = Scratch::new(self.git)?;
            scratch.git.ok(&["read-tree", &out.head])?;
            change(&scratch.git, &out.changes)?;
            line(scratch.git.ok(&["write-tree"])?)
        };
        out.files = changed(self.git, &out.head, &out.tree)?;
        Ok(Ok(out))
    }

    // the paths that `paths` name and that differ from HEAD, compared through `index`, which holds HEAD
    fn named(
        &self,
        index: &Git,
        tracked: &BTreeMap<String, String>,
        out: &mut Candidate,
    ) -> anyhow::Result<Result<BTreeSet<String>, String>> {
        let root = fs::canonicalize(self.root)
            .with_context(|| format!("Cannot resolve the root {}", self.root.display()))?;
        let has_index = match fs::symlink_metadata(root.join(INDEX)) {
            Ok(_) => true,
            Err(err) if err.kind() == ErrorKind::NotFound => false,
            Err(err) => return Err(err).with_context(|| format!("Cannot stat {INDEX}")),
        };
        let removed = !has_index && tracked.contains_key(INDEX);
        let generated = format!("{INDEX} is generated and not tracked, leave it out");
        let mut named = BTreeSet::new();
        for arg in &self.opts.paths {
            let (path, dir, there) = match below(&root, Path::new(arg)) {
                Ok(Some(Target::Dir(path))) => (path, true, true),
                Ok(Some(Target::File(path))) => (path, false, true),
                Ok(Some(Target::Missing(path))) => (path, false, false),
                Ok(None) => return Ok(Err(format!("{arg} is outside the root"))),
                Err(message) => return Ok(Err(message)),
            };
            // git lists nothing of a worktree or another repository below the root
            let own = |dir: &&Path| *dir != Path::new("") && root.join(dir).join(".git").exists();
            if let Some(top) = Path::new(&path).ancestors().find(own) {
                return Ok(Err(format!(
                    "{arg} is in another checkout, pass --root {} to commit there",
                    quote(&root.join(top).to_string_lossy())
                )));
            }
            if path == INDEX && !dir {
                if removed {
                    named.insert(path);
                } else {
                    out.errors.push(generated.clone());
                }
                continue;
            }
            let listed = differing(index, &path, dir)?;
            if listed.is_empty() {
                if dir {
                    out.warnings.push(format!("{arg} has no changed files"));
                } else if tracked.contains_key(&path) {
                    out.warnings.push(format!("{path} is unchanged from HEAD"));
                } else if there {
                    return Ok(Err(format!(
                        "git lists no file {path}, check the case of its name"
                    )));
                } else {
                    return Ok(Err(format!(
                        "{path} does not exist and HEAD does not have it"
                    )));
                }
            }
            for file in listed.into_iter().filter(|file| !atomic::temporary(file)) {
                if file == INDEX && !removed {
                    out.warnings.push(generated.clone());
                } else if file.ends_with('/') {
                    out.warnings
                        .push(format!("{file} is a repository of its own, left out"));
                } else {
                    named.insert(file);
                }
            }
        }
        Ok(Ok(named))
    }

    // stores the worktree's version of `path`, formatted when it is an entry, and returns its mode and object, `None`
    // when it is gone, where HEAD has it with mode `old`
    fn read(
        &self,
        path: &str,
        old: Option<&str>,
        out: &mut Candidate,
    ) -> anyhow::Result<Option<(String, String)>> {
        let abs = self.root.join(path);
        let cannot = || format!("Cannot read {}", abs.display());
        let meta = match fs::symlink_metadata(&abs) {
            Ok(meta) => meta,
            // gone since it was listed, or for the commit to remove
            Err(err) if missing(&err) => return Ok(None),
            Err(err) => return Err(err).with_context(cannot),
        };
        if meta.is_dir() {
            ensure!(old != Some(GITLINK), "{path} is a submodule");
            // a directory took the place of the file, and the files in it are named on their own
            return Ok(None);
        }
        if meta.is_symlink() {
            let target = fs::read_link(&abs).with_context(cannot)?;
            let oid = self.store(target.as_os_str().as_bytes(), "--no-filters")?;
            return Ok(Some((SYMLINK.to_owned(), oid)));
        }
        ensure!(meta.is_file(), "{path} is not a regular file");
        let raw = fs::read(&abs).with_context(cannot)?;
        let mode = if meta.permissions().mode() & 0o100 != 0 {
            EXECUTABLE
        } else {
            FILE
        };
        let formatted = self.format(path, &raw, out);
        let bytes = formatted.as_ref().map_or(&raw[..], String::as_bytes);
        // with the filters git applies to a file at this path
        let oid = self.store(bytes, &format!("--path={path}"))?;
        if let Some(text) = formatted {
            out.reformatted.insert(path.to_owned(), (raw, text));
        }
        Ok(Some((mode.to_owned(), oid)))
    }

    // the formatted text of the entry at `path`, `None` when `raw` is no entry or stays as it is
    fn format(&self, path: &str, raw: &[u8], out: &mut Candidate) -> Option<String> {
        // the check of the tree reports an entry that is not UTF-8 or has CRLF line endings
        let text = std::str::from_utf8(raw)
            .ok()
            .filter(|text| wanted(path, self.cfg) && !text.contains("\r\n"))?;
        match format_markdown(text) {
            Ok(new) => {
                if let Some(why) = new.refused {
                    out.refused.push(format!("{path}: left as written, {why}"));
                }
                (new.text != text).then_some(new.text)
            }
            Err(err) => {
                out.errors.push(format!("{path}: {err:#}"));
                None
            }
        }
    }

    fn store(&self, bytes: &[u8], filters: &str) -> anyhow::Result<String> {
        let run = Run {
            input: Some(bytes.to_vec()),
            ..Run::default()
        };
        let args = ["hash-object", "-w", "--stdin", filters];
        Ok(line(String::from_utf8(self.git.ok_bytes(&args, run)?)?))
    }

    // checks the candidate's scopes, its whole tree and the entries it changes
    fn review(&self, out: &mut Candidate) -> anyhow::Result<()> {
        if out.files.is_empty() {
            let undone: Vec<String> = out.reformatted.keys().map(|path| quote(path)).collect();
            out.errors.push(if undone.is_empty() {
                "nothing to commit, the named paths match HEAD".to_owned()
            } else {
                format!(
                    "nothing to commit, the formatter takes the changes back, run {} fmt {}",
                    cahier(),
                    undone.join(" ")
                )
            });
            return Ok(());
        }
        if let Some(scopes) = &self.message.scopes {
            out.errors.extend(scope_errors(scopes, &out.files));
        }
        let snapshot = Snapshot::from_tree(self.git, &out.tree, self.cfg)?;
        let mut broken_link = false;
        for problem in entry::check(&snapshot, self.cfg)?.problems {
            broken_link |= problem.msg.contains("broken link");
            match problem.level {
                Level::Error => out.errors.push(problem.to_string()),
                Level::Warning => out.warnings.push(problem.to_string()),
            }
        }
        if broken_link {
            out.errors.push(
                "a broken link to a file you wrote means that file is not among the named paths"
                    .to_owned(),
            );
        }
        let files = out.files.clone();
        let entries: Vec<(&str, &str)> = files
            .iter()
            .filter_map(|path| {
                // an entry that is not UTF-8 has its error from the check
                let text = std::str::from_utf8(snapshot.bytes(path)?).ok()?;
                Some((path.as_str(), text))
            })
            .collect();
        if entries.is_empty() {
            return Ok(());
        }
        let old = snapshot.at(self.git, &out.head, &files, self.cfg)?;
        // text HEAD holds anywhere is not new prose, so moving it warns about nothing
        let seen: HashSet<&str> = old
            .paths()
            .filter_map(|path| std::str::from_utf8(old.bytes(path)?).ok())
            .flat_map(|text| text.split('\n').map(trim))
            .collect();
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        for (path, text) in entries {
            // a renamed entry is an old text at a new path
            let renamed = || {
                files
                    .iter()
                    .any(|from| old.bytes(from) == Some(text.as_bytes()))
            };
            let old = match old.bytes(path) {
                Some(bytes) => std::str::from_utf8(bytes).unwrap_or_default(),
                None if renamed() => text,
                None => "",
            };
            self.review_entry(path, text, old, &seen, &today, out);
        }
        Ok(())
    }

    fn review_entry(
        &self,
        path: &str,
        text: &str,
        old: &str,
        seen: &HashSet<&str>,
        today: &str,
        out: &mut Candidate,
    ) {
        // an entry without readable fields has its errors from the check
        let Some((entry, start)) = entry::metadata(path, text, self.cfg) else {
            return;
        };
        let (old_authors, old_start) = match entry::metadata(path, old, self.cfg) {
            Some((entry, start)) => (entry.authors, start),
            None => (Vec::new(), 0),
        };
        let body = after_lines(text, start);
        let old_body = after_lines(old, old_start);
        let models: Vec<&str> = entry
            .authors
            .iter()
            .map(String::as_str)
            .filter(|author| self.cfg.schema.is_llm_author(author))
            .collect();
        let added: Vec<&str> = models
            .iter()
            .copied()
            .filter(|author| !old_authors.iter().any(|old| old == author))
            .collect();
        if self.message.model.is_none() && !added.is_empty() {
            out.errors.push(format!(
                "{path} adds the llm author {}, so the commit needs --harness and --model",
                added.join(", ")
            ));
        }
        if body == old_body {
            return;
        }
        if let Some(model) = &self.message.model
            && !models
                .iter()
                .any(|author| author.rsplit('/').next() == Some(model))
        {
            out.warnings.push(format!(
                "{path}: authors does not list {model}, add <vendor>/{model} when you changed the text"
            ));
        }
        if entry.updated != today {
            out.warnings.push(format!(
                "{path}: updated is {}, set it to {today} since the body changed",
                entry.updated
            ));
        }
        for (line, code) in body.split('\n').zip(prose::code_lines(body)) {
            if code || trim(line).is_empty() || seen.contains(trim(line)) {
                continue;
            }
            for warning in prose::warnings(line, &self.cfg.prose) {
                out.warnings.push(format!("{path}: {warning}"));
            }
        }
    }

    // signs the candidate, moves the branch to it and brings the index and the worktree along
    fn publish(
        &self,
        candidate: &Candidate,
        held: Option<RepoLock>,
        result: &mut CommitResult,
    ) -> anyhow::Result<Published> {
        let run = Run {
            input: Some(self.message.text.clone().into_bytes()),
            ..Run::default()
        };
        let args = ["commit-tree", "-S", &candidate.tree, "-p", &candidate.head];
        let made = self.git.out(&args, run)?;
        if made.code != 0 {
            result.errors.push(failure("git commit-tree", &made));
            return Ok(Published::Done(Exit::Failed));
        }
        let sha = line(String::from_utf8(made.stdout)?);

        let guard = match held {
            Some(lock) => Guard::with(self.git, lock)?,
            None => Guard::acquire(self.git)?,
        };
        let guard = match guard {
            Ok(guard) => guard,
            Err(busy) => {
                result.errors.push(busy);
                return Ok(Published::Done(Exit::Contention));
            }
        };
        // a session that switched branches moves HEAD as a commit does
        if branch(&guard.git)?.as_ref() != Some(&self.branch) {
            result.errors.push(
                "another branch was checked out while committing, nothing was committed".to_owned(),
            );
            return Ok(Published::Done(Exit::Failed));
        }
        let now = staged(&guard.git)?;
        if let Some(unfinished) = unfinished(&guard.git, &now)? {
            result.errors.push(unfinished);
            return Ok(Published::Done(Exit::Failed));
        }
        // git merge writes the index before it records that a merge is under way, and other sessions stage files
        let same = |path: &String| entries(&now, path) == entries(&candidate.staged, path);
        if !candidate.files.iter().all(same) {
            return Ok(Published::Moved);
        }
        let subject = self.message.text.lines().next().unwrap_or_default();
        let reflog = format!("cahier commit: {subject}");
        let committed: Changes = candidate
            .changes
            .iter()
            .filter(|(path, _)| candidate.files.contains(path))
            .map(|(path, entry)| (path.clone(), entry.clone()))
            .collect();
        let edit = |index: &Git| change(index, &committed);
        match guard.move_head(&candidate.head, &sha, &reflog, edit)? {
            Moved::Landed => {}
            Moved::Elsewhere => return Ok(Published::Moved),
            Moved::Refused(why) => {
                result.errors.push(why);
                return Ok(Published::Done(Exit::Failed));
            }
        }
        // from here on the commit is there, and every failure is reported beside its id
        result.sha = Some(sha.clone());
        for (path, (raw, text)) in &candidate.reformatted {
            match atomic::replace(&self.root.join(path), raw, text.as_bytes()) {
                Ok(true) => result.reformatted.push(path.clone()),
                Ok(false) => result.warnings.push(format!(
                    "{path} changed while the commit was made, the file keeps its newer content"
                )),
                Err(err) => result.errors.push(format!("after commit: {err:#}")),
            }
        }
        // a signal that waited ends the process here
        drop(guard);
        match branch(self.git) {
            Ok(Some(now)) if now == self.branch => {}
            Ok(now) => result.warnings.push(format!(
                "another branch was checked out while committing, the commit is on {}",
                now.as_deref().unwrap_or("a detached HEAD")
            )),
            Err(err) => result.errors.push(format!("after commit: {err:#}")),
        }
        Ok(Published::Done(if result.errors.is_empty() {
            Exit::Ok
        } else {
            Exit::Failed
        }))
    }
}

// the files at or below `path` that differ from `index`, a repository of its own among them with a `/` at its end
fn differing(index: &Git, path: &str, dir: bool) -> anyhow::Result<Vec<String>> {
    let mut args = vec!["ls-files", "-z", "--modified", "--deleted", "--others"];
    // a file named by itself is committed even when it is ignored
    if dir {
        args.push("--exclude-standard");
    }
    args.extend(["--", if path.is_empty() { "." } else { path }]);
    let run = Run {
        // a name may hold the characters of a pattern
        env: vec![("GIT_LITERAL_PATHSPECS".to_owned(), "1".to_owned())],
        ..Run::default()
    };
    let out = index.ok_bytes(&args, run)?;
    // a deleted file is listed as modified too
    let files: BTreeSet<&str> = records(&out)?.into_iter().collect();
    Ok(files.into_iter().map(str::to_owned).collect())
}

fn changed(git: &Git, from: &str, to: &str) -> anyhow::Result<Vec<String>> {
    let args = [
        "diff-tree",
        "-r",
        "-z",
        "--name-only",
        "--no-renames",
        from,
        to,
    ];
    let out = git.ok_bytes(&args, Run::default())?;
    Ok(records(&out)?.into_iter().map(str::to_owned).collect())
}

// reports an author or committer other than the configured identity, before a commit carries it
fn check_identity(git: &Git, cfg: &Commits, errors: &mut Vec<String>) -> anyhow::Result<()> {
    for variable in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
        let out = git.out(&["var", variable], Run::default())?;
        let error = if out.code != 0 {
            failure(&format!("git var {variable}"), &out)
        } else {
            let ident = String::from_utf8_lossy(&out.stdout);
            let (id, _) = person(&ident)?;
            if id == cfg.identity {
                continue;
            }
            format!("git identity is {id}, commits here are by {}", cfg.identity)
        };
        if !errors.contains(&error) {
            errors.push(error);
        }
    }
    Ok(())
}

// `text` without its first `n` lines
fn after_lines(text: &str, n: usize) -> &str {
    match n {
        0 => text,
        n => text
            .match_indices('\n')
            .nth(n - 1)
            .map_or("", |(at, _)| &text[at + 1..]),
    }
}
