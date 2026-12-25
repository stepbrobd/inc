//! Making the local commits again on top of the remote's tip
//!
//! A replay writes objects and nothing else, so it needs no lock and may stop anywhere. Its last commit counts once
//! the branch moves to it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};

use super::resolve::{conflict_dir, dump_conflict, merge_entry, store};
use super::state::{BlockReason, Blocked, Tips};
use super::{Sync, short};
use crate::cli::quote;
use crate::git::{Git, Run};
use crate::head::{Changes, Scratch, change, failure, line, records, rev};

/// What merges rely on, over anything the user configured for their own
const CONFIG: [&str; 6] = [
    "merge.renames=true",
    // a file stays in the directory its commit put it in
    "merge.directoryRenames=false",
    "merge.renormalize=false",
    "merge.default=text",
    "diff.algorithm=histogram",
    "core.attributesFile=/dev/null",
];

/// The tree without files, in place of the one whose `.gitattributes` could name a merge driver
const NO_FILES: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

/// Mode of a file that a take adds
const FILE: &str = "100644";

/// What a person decided for the conflicts of a replay
#[derive(Debug, Clone)]
pub struct Takes {
    /// The commit of the remote that the files were merged with
    pub onto: String,
    /// In the order of the commits
    pub files: Vec<Take>,
}

/// What a person decided for one path that conflicts at one commit
#[derive(Debug, Clone)]
pub struct Take {
    pub path: String,
    /// The file and its content, `None` for a deletion
    pub file: Option<(PathBuf, Vec<u8>)>,
}

impl Take {
    /// Reads the content of `path` from `file`
    pub fn read(git: &Git, path: &str, file: Option<&Path>) -> anyhow::Result<Take> {
        let read = |file: &Path| -> anyhow::Result<(PathBuf, Vec<u8>)> {
            let dir = conflict_dir(git)?;
            let bytes = fs::read(file).with_context(|| {
                format!(
                    "Cannot read {}. Write it again from the versions below {}, or start over with the first --take alone",
                    file.display(),
                    dir.display()
                )
            })?;
            // resolved like the other one, through the links on the way
            let real = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
            ensure!(
                !real(file).starts_with(real(&dir)),
                "{} may be overwritten by a later sync, copy it to another place first",
                file.display()
            );
            Ok((std::path::absolute(file)?, bytes))
        };
        Ok(Take {
            path: path.to_owned(),
            file: file.map(read).transpose()?,
        })
    }
}

/// How a replay ended
pub enum Replay {
    Done {
        tip: String,
        /// Commits left out because the new history has their change
        applied: usize,
    },
    Conflict(Conflict),
    /// A path that is not a file on every side that has it
    NotAFile {
        commit: String,
        path: String,
    },
    /// The message of git for the commit it could not sign
    SignFailed {
        commit: String,
        error: String,
    },
    MergeCommit(String),
}

/// Paths of one commit that need a [`Take`]
pub struct Conflict {
    pub commit: String,
    pub paths: BTreeMap<String, Versions>,
    /// Which of the takes were used, by this commit or an earlier one
    used: Vec<bool>,
}

/// Mode and object of a file in the base, the new history and the commit, `None` where it does not exist
type Versions = [Option<(String, String)>; 3];

/// Makes `commits`, oldest first, again on top of `onto`
///
/// Each keeps its message, author and author date and gets a new committer and signature. A path that conflicts goes
/// through [`merge_entry`] and then to the first unused take that names it. Every take has to be used.
pub fn replay(git: &Git, commits: &[String], onto: &str, takes: &[Take]) -> anyhow::Result<Replay> {
    let mut args = vec!["rev-list", "--no-walk", "--merges", "--max-count=1"];
    args.extend(commits.iter().map(String::as_str));
    // without a commit git asks for one
    if !commits.is_empty()
        && let Some(merge) = git.ok(&args)?.lines().next()
    {
        return Ok(Replay::MergeCommit(merge.to_owned()));
    }
    let mut used = vec![false; takes.len()];
    let mut applied = 0;
    let mut tip = onto.to_owned();
    let mut tree = tree_of(git, onto)?;
    for commit in commits {
        let original = Original::read(git, commit)?;
        let merge = merge(git, &original.parent, &tip, commit)?;
        if let Some(path) = merge.not_a_file {
            return Ok(Replay::NotAFile {
                commit: commit.clone(),
                path,
            });
        }
        let new = match resolve(git, merge, takes, &mut used)? {
            Ok(tree) => tree,
            Err(paths) => {
                return Ok(Replay::Conflict(Conflict {
                    commit: commit.clone(),
                    paths,
                    used,
                }));
            }
        };
        // one that was empty from the start is not in the new history for that
        if new == tree && tree_of(git, commit)? != tree_of(git, &original.parent)? {
            applied += 1;
            continue;
        }
        tip = match original.commit(git, &new, &tip)? {
            Ok(sha) => sha,
            Err(error) => {
                return Ok(Replay::SignFailed {
                    commit: commit.clone(),
                    error,
                });
            }
        };
        tree = new;
    }
    if let Some((take, _)) = takes.iter().zip(&used).find(|(_, used)| !**used) {
        bail!(
            "No commit conflicts on {} where a --take gives a result for it, leave that one out",
            take.path
        );
    }
    Ok(Replay::Done { tip, applied })
}

fn tree_of(git: &Git, commit: &str) -> anyhow::Result<String> {
    rev(git, &format!("{commit}^{{tree}}"))?.with_context(|| format!("{commit} has no tree"))
}

/// The parts of a commit that a replay keeps
struct Original {
    parent: String,
    /// The variables that make git repeat the author
    author: Vec<(String, String)>,
    encoding: String,
    message: Vec<u8>,
}

impl Original {
    fn read(git: &Git, commit: &str) -> anyhow::Result<Original> {
        let raw = git.ok_bytes(&["cat-file", "commit", commit], Run::default())?;
        let parse = || {
            let end = raw.windows(2).position(|pair| pair == b"\n\n")?;
            let head = std::str::from_utf8(&raw[..end]).ok()?;
            let field = |key: &str| {
                head.lines()
                    .find_map(|line| line.strip_prefix(key)?.strip_prefix(' '))
            };
            let (name, rest) = field("author")?.split_once(" <")?;
            let (email, date) = rest.rsplit_once("> ")?;
            let author = [
                ("GIT_AUTHOR_NAME", name.to_owned()),
                ("GIT_AUTHOR_EMAIL", email.to_owned()),
                // the sign keeps git from reading a small number as a date
                ("GIT_AUTHOR_DATE", format!("@{date}")),
            ];
            Some(Original {
                parent: field("parent")?.to_owned(),
                author: author.map(|(key, value)| (key.to_owned(), value)).into(),
                encoding: field("encoding").unwrap_or("UTF-8").to_owned(),
                message: raw[end + 2..].to_vec(),
            })
        };
        parse().with_context(|| format!("Cannot read the header of commit {commit}"))
    }

    // the new commit, or the message of git when it makes none
    fn commit(
        &self,
        git: &Git,
        tree: &str,
        parent: &str,
    ) -> anyhow::Result<Result<String, String>> {
        let encoding = format!("i18n.commitEncoding={}", self.encoding);
        let args = ["-c", &encoding, "commit-tree", "-S", tree, "-p", parent];
        let run = Run {
            env: self.author.clone(),
            input: Some(self.message.clone()),
            ..Run::default()
        };
        let out = git.out(&args, run)?;
        Ok(match out.code {
            0 => Ok(line(String::from_utf8(out.stdout)?)),
            _ => Err(failure("git commit-tree", &out)),
        })
    }
}

/// A merged tree and the versions of the paths that conflict in it
struct Merge {
    tree: String,
    conflicts: BTreeMap<String, Versions>,
    /// A path that conflicts and has a link, a directory or a repository on some side
    not_a_file: Option<String>,
}

// applies the change from `parent` to `commit` to `tip`
fn merge(git: &Git, parent: &str, tip: &str, commit: &str) -> anyhow::Result<Merge> {
    let base = format!("--merge-base={parent}");
    let mut args: Vec<&str> = CONFIG.iter().flat_map(|set| ["-c", set]).collect();
    // the versions come with the paths, since a renamed file has another name in some of them
    args.extend(["merge-tree", "--write-tree", "-z", "--no-messages"]);
    args.extend([&base, tip, commit]);
    let run = Run {
        env: [("GIT_ATTR_SOURCE", NO_FILES), ("GIT_ATTR_NOSYSTEM", "1")]
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .into(),
        ..Run::default()
    };
    let out = git.out(&args, run)?;
    if !matches!(out.code, 0 | 1) {
        bail!(failure("git merge-tree", &out));
    }
    let mut records = records(&out.stdout)?.into_iter();
    let tree = records.next().context("git merge-tree printed no tree")?;
    let mut conflicts: BTreeMap<String, Versions> = BTreeMap::new();
    let mut not_a_file = None;
    for record in records {
        let parse = || {
            let (meta, path) = record.split_once('\t')?;
            let [mode, object, stage] = meta.split(' ').collect::<Vec<_>>()[..] else {
                return None;
            };
            let stage = stage.parse::<usize>().ok()?.checked_sub(1)?;
            Some((path, stage, (mode.to_owned(), object.to_owned())))
        };
        let (path, stage, version) =
            parse().with_context(|| format!("Unexpected line from git merge-tree: {record:?}"))?;
        // git makes up a name for a file that cannot stay where it is
        let moved = [tip, commit]
            .iter()
            .find_map(|side| path.strip_suffix(&format!("~{side}")));
        if moved.is_some() || !regular(&version.0) {
            not_a_file.get_or_insert_with(|| moved.unwrap_or(path).to_owned());
        }
        let versions = conflicts.entry(path.to_owned()).or_default();
        *versions
            .get_mut(stage)
            .with_context(|| format!("Unexpected stage of {path}"))? = Some(version);
    }
    ensure!(
        conflicts.is_empty() == (out.code == 0),
        "git merge-tree exited with {} and named {} conflicts at commit {}",
        out.code,
        conflicts.len(),
        short(commit)
    );
    Ok(Merge {
        tree: tree.to_owned(),
        conflicts,
        not_a_file,
    })
}

// the tree with a result for every conflict, or those that have none
fn resolve(
    git: &Git,
    merge: Merge,
    takes: &[Take],
    used: &mut [bool],
) -> anyhow::Result<Result<String, BTreeMap<String, Versions>>> {
    if merge.conflicts.is_empty() {
        return Ok(Ok(merge.tree));
    }
    let mut changes = Changes::new();
    let mut open = BTreeMap::new();
    for (path, versions) in merge.conflicts {
        let mode = mode(&versions);
        if let Some(bytes) = merge_fields(git, &versions)? {
            changes.insert(path, Some((mode, store(git, bytes)?)));
            continue;
        }
        let next = (0..takes.len()).find(|&at| !used[at] && takes[at].path == path);
        let Some(at) = next else {
            open.insert(path, versions);
            continue;
        };
        used[at] = true;
        let entry = match &takes[at].file {
            Some((_, bytes)) => Some((mode, store(git, bytes.clone())?)),
            None => None,
        };
        changes.insert(path, entry);
    }
    if !open.is_empty() {
        return Ok(Err(open));
    }
    let scratch = Scratch::new(git)?;
    scratch.git.ok(&["read-tree", &merge.tree])?;
    change(&scratch.git, &changes)?;
    Ok(Ok(line(scratch.git.ok(&["write-tree"])?)))
}

fn regular(mode: &str) -> bool {
    mode.starts_with("100")
}

// the mode one side changed, else the one there is
fn mode(versions: &Versions) -> String {
    let [base, origin, local] = versions
        .each_ref()
        .map(|version| version.as_ref().map(|(mode, _)| mode.as_str()));
    let mode = if origin == base {
        local.or(base)
    } else {
        origin.or(local)
    };
    mode.unwrap_or(FILE).to_owned()
}

fn merge_fields(git: &Git, versions: &Versions) -> anyhow::Result<Option<Vec<u8>>> {
    match contents(git, versions)? {
        [Some(base), Some(origin), Some(local)] => merge_entry(git, &base, &origin, &local),
        _ => Ok(None),
    }
}

fn contents(git: &Git, versions: &Versions) -> anyhow::Result<[Option<Vec<u8>>; 3]> {
    let mut contents = [None, None, None];
    for (content, version) in contents.iter_mut().zip(versions) {
        if let Some((_, object)) = version {
            *content = Some(git.ok_bytes(&["cat-file", "blob", object], Run::default())?);
        }
    }
    Ok(contents)
}

impl Sync<'_> {
    /// Replays what `ours` has over `onto`, and over `left` when that is given
    ///
    /// Returns the new tip and the number of commits left out, or the stop.
    pub(super) fn replay(
        &self,
        ours: &str,
        onto: &str,
        left: Option<&str>,
        takes: &[Take],
    ) -> anyhow::Result<Result<(String, usize), Blocked>> {
        let mut args = vec!["rev-list", "--reverse", ours, "--not", onto];
        args.extend(left);
        let commits = self.git.ok(&args)?;
        let commits: Vec<String> = commits.lines().map(str::to_owned).collect();
        let remote = format!("{}/{}", self.cfg.sync.remote, self.cfg.sync.branch);
        // a stash would take the edits of other sessions along
        let rebase = match left {
            Some(left) => format!("git rebase --no-autostash --onto {remote} {}", short(left)),
            None => format!("git rebase --no-autostash {remote}"),
        };
        let (reason, detail, paths) = match replay(self.git, &commits, onto, takes)? {
            Replay::Done { tip, applied } => return Ok(Ok((tip, applied))),
            Replay::Conflict(conflict) => {
                let detail = self.report(&conflict, onto, left.is_some(), takes)?;
                let paths = conflict.paths.into_keys().collect();
                let mut stop = Blocked::now(BlockReason::Conflict, detail, paths);
                stop.tips = Some(Tips {
                    commit: conflict.commit,
                    onto: onto.to_owned(),
                });
                return Ok(Err(stop));
            }
            // without the tips, so that the next run sees a change on the remote's side
            Replay::NotAFile { commit, path } => {
                let detail = format!(
                    "{} conflicts with the remote on {path}, which is a link or a directory on one side and cannot be taken from a file. Rename it on the remote's side or run {rebase} by hand",
                    self.name(&commit)?
                );
                (BlockReason::Conflict, detail, vec![path])
            }
            Replay::SignFailed { commit, error } => {
                let what = self.name(&commit)?;
                let detail = format!("Cannot sign {what} again on top of the remote: {error}");
                (BlockReason::SignFailed, detail, Vec::new())
            }
            Replay::MergeCommit(commit) => {
                let what = self.name(&commit)?;
                let detail =
                    format!("{what} is a merge, which cannot be replayed, run {rebase} by hand");
                (BlockReason::MergeCommit, detail, Vec::new())
            }
        };
        Ok(Err(Blocked::now(reason, detail, paths)))
    }

    // a commit as messages name it
    fn name(&self, commit: &str) -> anyhow::Result<String> {
        let subject = self.git.ok_bytes(
            &["log", "-1", "--no-show-signature", "--format=%s", commit],
            Run::default(),
        )?;
        let subject = String::from_utf8_lossy(&subject);
        Ok(format!("{} ({})", short(commit), subject.trim_end()))
    }

    // writes the versions of the open paths down and says how to go on, with the command to paste at the end
    fn report(
        &self,
        conflict: &Conflict,
        onto: &str,
        adopt: bool,
        takes: &[Take],
    ) -> anyhow::Result<String> {
        let dir = conflict_dir(self.git)?.join(short(&conflict.commit));
        for (path, versions) in &conflict.paths {
            dump_conflict(&dir, path, &contents(self.git, versions)?)?;
        }
        let root = std::path::absolute(self.root)?;
        let mut command = format!(
            "cahier sync --root {} --onto {onto}",
            quote(&root.to_string_lossy())
        );
        if adopt {
            command.push_str(" --adopt");
        }
        // one that no commit needed so far is asked for again when a later one does
        for (take, _) in takes.iter().zip(&conflict.used).filter(|(_, used)| **used) {
            let file = take.file.as_ref().map(|(file, _)| file.to_string_lossy());
            let arg = format!("{}={}", take.path, file.unwrap_or_default());
            command.push_str(&format!(" --take {}", quote(&arg)));
        }
        for path in conflict.paths.keys() {
            command.push_str(&format!(" --take {}", quote(&format!("{path}=FILE"))));
        }
        let paths: Vec<&str> = conflict.paths.keys().map(String::as_str).collect();
        Ok(format!(
            "{} conflicts with the remote on {}. The .base, .origin and .local versions are below {}, without those of a side that has no such file. Write each merged file to another place and put its path for FILE, or nothing to delete the file: {command}",
            self.name(&conflict.commit)?,
            paths.join(", "),
            dir.display()
        ))
    }
}
