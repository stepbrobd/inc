//! Checks of existing commits: the message, the identities, the signature, the parents, the scopes against the
//! changed paths, the llm authors an entry gains and, when deep, every entry of the tree

use std::collections::{BTreeMap, HashSet};
use std::fmt;

use anyhow::{Context, bail, ensure};

use crate::config::Config;
use crate::entry::Checker;
use crate::entry::frontmatter::{self, Value};
use crate::git::{Git, Objects, Run};
use crate::head::{failure, records};
use crate::message::{covers, lint_message, parse_message};
use crate::problem::{Level, Problem};
use crate::snapshot::{INDEX, wanted};

// the uncovered files a scope error names before it counts the rest
const SHOWN: usize = 3;

// the mode of the side of a change where the path is absent
const ABSENT: &str = "000000";

/// The commits [`check_range`] checks
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Range {
    /// A revision range as git reads it, such as `A..B`
    Between(String),
    /// Every commit HEAD contains
    All,
}

impl Range {
    /// The commits of HEAD that the sync branch on the sync remote lacks, `<remote>/<branch>..HEAD`
    pub fn unpushed(cfg: &Config) -> Range {
        Range::Between(format!("{}/{}..HEAD", cfg.sync.remote, cfg.sync.branch))
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Range::Between(range) => f.write_str(range),
            Range::All => f.write_str("HEAD"),
        }
    }
}

/// The error of [`check_range`] for a range git cannot list, a usage error
#[derive(Debug)]
pub struct BadRange(pub String);

impl fmt::Display for BadRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadRange {}

/// A commit [`check_range`] checked
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedCommit {
    /// The full id
    pub sha: String,
    /// The lines up to the first blank one as one line, as git log shows them
    pub subject: String,
    pub problems: Vec<Problem>,
}

/// The problems of the commit `sha`, see [`check_range`]
pub fn check_commit(
    git: &Git,
    sha: &str,
    deep: bool,
    cfg: &Config,
) -> anyhow::Result<Vec<Problem>> {
    let checked = check_all(git, &[sha.to_owned()], deep, cfg)?
        .pop()
        .expect("one result per commit");
    Ok(checked.problems)
}

/// The commits of `range`, oldest first, each with its problems
///
/// A commit is checked for the problems of [`lint_message`], an author or committer other than the configured
/// identity or a retired one before its date, a missing signature, where a `gpgsig` header counts and nothing is
/// verified, more than one parent, scopes that name no changed path and changed paths no scope covers, and, as a
/// warning, an llm author an entry lists that it did not list before, without a trailer. An entry that only moved to
/// another path lists nothing new. The changes of a commit are those against its parent, every path for a root
/// commit, and none for a merge. `deep` also runs [`crate::entry::check`] on its tree, without the generated index.
///
/// The error is a [`BadRange`] when git cannot list `range`.
pub fn check_range(
    git: &Git,
    range: Range,
    deep: bool,
    cfg: &Config,
) -> anyhow::Result<Vec<CheckedCommit>> {
    let revision = match &range {
        Range::Between(range) => range.as_str(),
        Range::All => "HEAD",
    };
    let args = ["rev-list", "--reverse", "--end-of-options", revision, "--"];
    let out = git.out(&args, Run::default())?;
    // git dies with 128, and a revision it cannot read is the likely reason here
    if out.code == 128 {
        let why = out.stderr.trim_end();
        return Err(BadRange(format!("{range} is not a range git knows: {why}")).into());
    }
    ensure!(out.code == 0, failure("git rev-list", &out));
    let shas: Vec<String> = String::from_utf8(out.stdout)?
        .lines()
        .map(str::to_owned)
        .collect();
    check_all(git, &shas, deep, cfg)
}

// the problems of each of `shas`, with their changes from one diff-tree and their objects from one cat-file
fn check_all(
    git: &Git,
    shas: &[String],
    deep: bool,
    cfg: &Config,
) -> anyhow::Result<Vec<CheckedCommit>> {
    if shas.is_empty() {
        return Ok(Vec::new());
    }
    let input: String = shas.iter().map(|sha| format!("{sha}\n")).collect();
    let run = Run {
        input: Some(input.into_bytes()),
        ..Run::default()
    };
    // --always prints a commit without changes too, so that the output follows the input one to one
    let args = [
        "diff-tree",
        "--stdin",
        "--always",
        "-r",
        "-z",
        "--raw",
        "--no-renames",
        "--root",
    ];
    let diffs = parse_diffs(&git.ok_bytes(&args, run)?)?;
    ensure!(
        diffs.len() == shas.len(),
        "git diff-tree listed {} commits of {}",
        diffs.len(),
        shas.len()
    );
    let deep = if deep {
        Some(Deep {
            checker: Checker::new(cfg)?,
            last: None,
            tree: BTreeMap::new(),
        })
    } else {
        None
    };
    let mut walk = Walk {
        git,
        cfg,
        objects: git.objects()?,
        deep,
    };
    diffs
        .into_iter()
        .map(|(sha, changes)| {
            walk.check(&sha, &changes)
                .with_context(|| format!("Cannot check commit {sha}"))
        })
        .collect()
}

// what the checks of a series of commits share
struct Walk<'a> {
    git: &'a Git,
    cfg: &'a Config,
    objects: Objects,
    deep: Option<Deep<'a>>,
}

// the tree of the commit checked last and the check of its entries
struct Deep<'a> {
    checker: Checker<'a>,
    last: Option<String>,
    /// Every path of the tree with its object
    tree: BTreeMap<String, Object>,
}

impl Walk<'_> {
    fn check(&mut self, sha: &str, changes: &[Change]) -> anyhow::Result<CheckedCommit> {
        let cfg = self.cfg;
        let raw = String::from_utf8(read(&mut self.objects, sha, "commit")?)
            .context("The commit is not UTF-8")?;
        let (head, message) = raw
            .split_once("\n\n")
            .context("The commit has no message")?;
        let lint = lint_message(message, cfg);
        let mut problems = lint.problems;
        let (mut parents, mut signed) = (Vec::new(), false);
        // a continuation line starts with a space and has no key
        for line in head.lines() {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "author" | "committer" => {
                    let (id, time) = person(value)?;
                    let retired = cfg.commits.retired.get(id);
                    if id != cfg.commits.identity && retired.is_none_or(|until| time >= *until) {
                        let msg = format!("{key} is {id}, not {}", cfg.commits.identity);
                        problems.push(problem(Level::Error, msg));
                    }
                }
                "parent" => parents.push(value),
                "gpgsig" | "gpgsig-sha256" => signed = true,
                _ => {}
            }
        }
        if !signed {
            problems.push(problem(Level::Error, "commit is not signed".to_owned()));
        }
        if parents.len() > 1 {
            let msg = "merge commit, history stays linear".to_owned();
            problems.push(problem(Level::Error, msg));
        }
        let files: Vec<String> = changes.iter().map(|change| change.path.clone()).collect();
        if let Some(scopes) = &lint.scopes
            && !files.is_empty()
        {
            let errors = scope_errors(scopes, &files).into_iter();
            problems.extend(errors.map(|msg| problem(Level::Error, msg)));
        }
        let trailer = &cfg.commits.trailer;
        let models = self.added_models(changes)?;
        let trailered = parse_message(&lint.fixed)
            .trailers
            .iter()
            .any(|(key, _)| key == trailer);
        if !models.is_empty() && !trailered {
            let msg = format!(
                "adds llm author {} without an {trailer} trailer",
                models.join(", ")
            );
            problems.push(problem(Level::Warning, msg));
        }
        problems.extend(self.check_tree(sha, &parents, changes)?);
        Ok(CheckedCommit {
            sha: sha.to_owned(),
            subject: subject(message),
            problems,
        })
    }

    // the llm authors that the changed entries list and did not list before, in the order found
    fn added_models(&mut self, changes: &[Change]) -> anyhow::Result<Vec<String>> {
        let entries: Vec<&Change> = changes
            .iter()
            .filter(|change| wanted(&change.path, self.cfg))
            .collect();
        let before: HashSet<&str> = entries
            .iter()
            .filter_map(|change| change.old.as_ref().filter(|old| is_file(old)))
            .map(|old| old.oid.as_str())
            .collect();
        let mut added = Vec::new();
        for change in entries {
            let Some(new) = change.new.as_ref().filter(|new| is_file(new)) else {
                continue;
            };
            // a renamed entry is an old blob at a new path
            if before.contains(new.oid.as_str()) {
                continue;
            }
            let before = match change.old.as_ref().filter(|old| is_file(old)) {
                Some(old) => {
                    let bytes = read(&mut self.objects, &old.oid, "blob")?;
                    model_authors(&change.path, &bytes, self.cfg)
                }
                None => Vec::new(),
            };
            let bytes = read(&mut self.objects, &new.oid, "blob")?;
            for author in model_authors(&change.path, &bytes, self.cfg) {
                if !before.contains(&author) && !added.contains(&author) {
                    added.push(author);
                }
            }
        }
        Ok(added)
    }

    // the problems of the entries in the tree of `sha` when deep, the tree built from that of the commit checked
    // before when that is its parent
    fn check_tree(
        &mut self,
        sha: &str,
        parents: &[&str],
        changes: &[Change],
    ) -> anyhow::Result<Vec<Problem>> {
        let Walk {
            git,
            cfg,
            objects,
            deep,
        } = self;
        let Some(deep) = deep else {
            return Ok(Vec::new());
        };
        match parents {
            // a root commit lists each of its paths as a change
            [] => deep.tree.clear(),
            [parent] if deep.last.as_deref() == Some(*parent) => {}
            // the listed tree holds the changes already, and a merge lists none
            _ => deep.tree = list_tree(git, sha)?,
        }
        for change in changes {
            match &change.new {
                Some(object) => deep.tree.insert(change.path.clone(), object.clone()),
                None => deep.tree.remove(&change.path),
            };
        }
        deep.last = Some(sha.to_owned());
        let blobs: Vec<(&str, &str)> = deep
            .tree
            .iter()
            .filter(|(path, object)| is_file(object) && wanted(path, cfg))
            .map(|(path, object)| (path.as_str(), object.oid.as_str()))
            .collect();
        deep.checker.check(&blobs, |oid| read(objects, oid, "blob"))
    }
}

// the subject of `message` as the `%s` of git log prints it
fn subject(message: &str) -> String {
    let lines: Vec<&str> = message
        .lines()
        .map(str::trim_ascii_end)
        .skip_while(|line| line.is_empty())
        .take_while(|line| !line.is_empty())
        .collect();
    lines.join(" ")
}

fn problem(level: Level, msg: String) -> Problem {
    Problem {
        level,
        path: None,
        msg,
        fixable: false,
    }
}

// the bytes of the object `oid`, which has to be of type `kind`
fn read(objects: &mut Objects, oid: &str, kind: &str) -> anyhow::Result<Vec<u8>> {
    match objects.read(oid)? {
        Some((found, bytes)) if found == kind => Ok(bytes),
        Some((found, _)) => bail!("Object {oid} is a {found}, not a {kind}"),
        None => bail!("Object {oid} is missing"),
    }
}

// whether `object` is a regular file, and not a symbolic link or a submodule
fn is_file(object: &Object) -> bool {
    object.mode.starts_with("100")
}

// the authors in the frontmatter of the entry at `path` that name a model, none without a readable frontmatter
fn model_authors(path: &str, bytes: &[u8], cfg: &Config) -> Vec<String> {
    // the deep check reports an entry that is not UTF-8 or has no frontmatter
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Vec::new();
    };
    let lines: Vec<&str> = text.split('\n').collect();
    let Some((fm, _)) = frontmatter::parse(path, &lines, &mut Vec::new()) else {
        return Vec::new();
    };
    match fm.get("authors") {
        Some(Value::List(authors)) => authors
            .iter()
            .flatten()
            .filter(|author| cfg.schema.is_llm_author(author))
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
}

// every path of the tree of `sha` with its object
fn list_tree(git: &Git, sha: &str) -> anyhow::Result<BTreeMap<String, Object>> {
    let out = git.ok_bytes(&["ls-tree", "-r", "-z", "--full-tree", sha], Run::default())?;
    records(&out)?
        .into_iter()
        .map(|record| {
            let parsed = record.split_once('\t').and_then(|(meta, path)| {
                let [mode, _, oid] = meta.split(' ').collect::<Vec<_>>()[..] else {
                    return None;
                };
                let object = Object {
                    mode: mode.to_owned(),
                    oid: oid.to_owned(),
                };
                Some((path.to_owned(), object))
            });
            parsed.with_context(|| format!("Unexpected entry {record:?} from git ls-tree {sha}"))
        })
        .collect()
}

// a blob or a commit in a tree, as its mode and id
#[derive(Debug, Clone, PartialEq, Eq)]
struct Object {
    mode: String,
    oid: String,
}

// one path a commit changes, `None` on the side where the path is absent
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    path: String,
    old: Option<Object>,
    new: Option<Object>,
}

// the changes of each commit in the output of `git diff-tree --stdin --always -r -z --raw`, in its order
fn parse_diffs(out: &[u8]) -> anyhow::Result<Vec<(String, Vec<Change>)>> {
    let mut diffs: Vec<(String, Vec<Change>)> = Vec::new();
    let mut records = records(out)?.into_iter();
    while let Some(record) = records.next() {
        // a record after a status is a path, whatever it starts with
        let Some(status) = record.strip_prefix(':') else {
            diffs.push((record.to_owned(), Vec::new()));
            continue;
        };
        let Some((_, changes)) = diffs.last_mut() else {
            bail!("git diff-tree printed {record:?} before a commit");
        };
        let [old_mode, new_mode, old, new, _] = status.split(' ').collect::<Vec<_>>()[..] else {
            bail!("Unexpected change {record:?} from git diff-tree");
        };
        let path = records
            .next()
            .with_context(|| format!("git diff-tree printed no path after {record:?}"))?;
        let side = |mode: &str, oid: &str| {
            (mode != ABSENT).then(|| Object {
                mode: mode.to_owned(),
                oid: oid.to_owned(),
            })
        };
        changes.push(Change {
            path: path.to_owned(),
            old: side(old_mode, old),
            new: side(new_mode, new),
        });
    }
    Ok(diffs)
}

/// The scopes that name no file of `files`, and the files no scope covers apart from the generated index
pub(crate) fn scope_errors(scopes: &[String], files: &[String]) -> Vec<String> {
    let mut errors: Vec<String> = scopes
        .iter()
        .filter(|scope| !files.iter().any(|file| covers(scope, file)))
        .map(|scope| format!("scope {scope} names nothing the commit changes"))
        .collect();
    let uncovered: Vec<&str> = files
        .iter()
        .map(String::as_str)
        .filter(|file| *file != INDEX && !scopes.iter().any(|scope| covers(scope, file)))
        .collect();
    if !uncovered.is_empty() {
        let mut shown = uncovered[..uncovered.len().min(SHOWN)].join(", ");
        if uncovered.len() > SHOWN {
            shown.push_str(&format!(" and {} more", uncovered.len() - SHOWN));
        }
        errors.push(format!(
            "no scope covers {shown}, add its path to the scope or commit it on its own"
        ));
    }
    errors
}

/// `Name <email>` and the unix time of an author or committer line
pub(crate) fn person(line: &str) -> anyhow::Result<(&str, i64)> {
    let parsed = line.rfind('>').and_then(|end| {
        let time = line[end + 1..].split_whitespace().next()?;
        Some((&line[..=end], time.parse().ok()?))
    });
    parsed.with_context(|| format!("Unexpected identity {line:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(mode: &str, oid: &str) -> Option<Object> {
        Some(Object {
            mode: mode.to_owned(),
            oid: oid.to_owned(),
        })
    }

    #[test]
    fn diffs_by_commit() {
        let (a, b, c) = ("a".repeat(40), "b".repeat(40), "c".repeat(40));
        let zero = "0".repeat(40);
        // b has no changes, and a path may start with the colon of a status
        let out = format!(
            "{a}\0:000000 100644 {zero} {b} A\0global/new.md\0:100644 000000 {b} {zero} D\0:odd.md\0{b}\0{c}\0:100644 100755 {a} {b} M\0x y.md\0"
        );
        let change = |path: &str, old, new| Change {
            path: path.to_owned(),
            old,
            new,
        };
        assert_eq!(
            parse_diffs(out.as_bytes()).unwrap(),
            [
                (
                    a.clone(),
                    vec![
                        change("global/new.md", None, object("100644", &b)),
                        change(":odd.md", object("100644", &b), None),
                    ]
                ),
                (b.clone(), vec![]),
                (
                    c,
                    vec![change("x y.md", object("100644", &a), object("100755", &b))]
                ),
            ]
        );
        assert!(parse_diffs(b"").unwrap().is_empty());
        for bad in [
            format!(":000000 100644 {zero} {b} A\0x.md\0"),
            format!("{a}\0:000000 100644 {zero} A\0x.md\0"),
            format!("{a}\0:000000 100644 {zero} {b} A\0"),
        ] {
            assert!(parse_diffs(bad.as_bytes()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn person_reads_identity_and_time() {
        assert_eq!(
            person("Test Author <test@example.com> 1700000000 +0100").unwrap(),
            ("Test Author <test@example.com>", 1700000000)
        );
        assert!(person("Test Author <test@example.com>").is_err());
        assert!(person("Test Author 1700000000 +0100").is_err());
    }

    #[test]
    fn scopes_list_three_uncovered_files() {
        let files: Vec<String> = ["index.md", "a/1", "a/2", "b/1", "b/2", "b/3", "b/4", "b/5"]
            .map(str::to_owned)
            .to_vec();
        let scopes = ["a".to_owned(), "c".to_owned()];
        assert_eq!(
            scope_errors(&scopes, &files),
            [
                "scope c names nothing the commit changes",
                "no scope covers b/1, b/2, b/3 and 2 more, add its path to the scope or commit it on its own",
            ]
        );
    }
}
