//! What a replay does with a file both sides changed, the merge of two frontmatter fields and the dump of the rest

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use chrono::NaiveDate;

use crate::entry::frontmatter::{self, FENCE, Value};
use crate::git::{Git, Run};
use crate::head::{failure, line};

/// The names of the three versions of a file, in the order used throughout
const VERSIONS: [&str; 3] = ["base", "origin", "local"];

/// Merges the versions of an entry when nothing conflicts but its `updated` and `authors`, and returns `None` otherwise
///
/// `updated` becomes the latest date, and `authors` the base's followed by those each side added. Only the lines of
/// these two change, and they are the same in all three versions before git merges them, so that a line next to them
/// that one side changed does not conflict. A side that took an author away is left to a person.
pub fn merge_entry(
    git: &Git,
    base: &[u8],
    origin: &[u8],
    local: &[u8],
) -> anyhow::Result<Option<Vec<u8>>> {
    let versions = [base, origin, local].map(Fields::read);
    let [Some(base), Some(origin), Some(local)] = &versions else {
        return Ok(None);
    };
    let all = [base, origin, local];
    let kept = |side: &Fields| base.authors.iter().all(|had| side.authors.contains(had));
    if !kept(origin) || !kept(local) {
        return Ok(None);
    }
    let updated = all
        .iter()
        .max_by_key(|side| side.date)
        .map(|side| side.lines[side.updated])
        .expect("there are three");
    let mut seen = BTreeSet::new();
    let authors: String = all
        .iter()
        .flat_map(|side| side.authors.iter().zip(&side.lines[side.first_author..]))
        .filter(|(author, _)| seen.insert(*author))
        .map(|(_, line)| *line)
        .collect();
    let store = |side: &Fields| store(git, side.with(updated, &authors).into_bytes());
    let (base, origin, local) = (store(base)?, store(origin)?, store(local)?);
    // the algorithm of merge-tree, since another one may merge a body that conflicts there
    let args = [
        "merge-file",
        "-p",
        "-q",
        "--object-id",
        "--diff-algorithm=histogram",
        &local,
        &base,
        &origin,
    ];
    let out = git.out(&args, Run::default())?;
    match out.code {
        0 => Ok(Some(out.stdout)),
        // the number of conflicts, at most this one
        1..=127 => Ok(None),
        _ => bail!(failure("git merge-file", &out)),
    }
}

/// Stores `bytes` as a blob and returns its id
pub fn store(git: &Git, bytes: Vec<u8>) -> anyhow::Result<String> {
    let run = Run {
        input: Some(bytes),
        ..Run::default()
    };
    let out = git.ok_bytes(&["hash-object", "-w", "--stdin"], run)?;
    Ok(line(String::from_utf8(out)?))
}

/// The lines of an entry, each with its newline, and where the two fields are
struct Fields<'a> {
    lines: Vec<&'a str>,
    updated: usize,
    date: NaiveDate,
    first_author: usize,
    authors: Vec<String>,
}

impl Fields<'_> {
    // `None` for a file without readable frontmatter, or with either field in another form than `commit` writes
    fn read(bytes: &[u8]) -> Option<Fields<'_>> {
        // git takes a file with a NUL for binary
        let text = std::str::from_utf8(bytes)
            .ok()
            .filter(|text| !text.contains('\0'))?;
        let bare: Vec<&str> = text.split('\n').collect();
        let mut problems = Vec::new();
        let (fields, body) = frontmatter::parse("", &bare, &mut problems)?;
        if !problems.is_empty() || bare.get(body - 1) != Some(&FENCE) {
            return None;
        }
        let line_of = |key: &str| bare[..body].iter().position(|line| line.starts_with(key));
        let Value::Scalar(Some(updated)) = fields.get("updated")? else {
            return None;
        };
        let Value::List(authors) = fields.get("authors")? else {
            return None;
        };
        let key = line_of("authors:")?;
        if bare[key].trim_end() != "authors:" {
            return None;
        }
        Some(Fields {
            lines: text.split_inclusive('\n').collect(),
            updated: line_of("updated:")?,
            date: NaiveDate::parse_from_str(updated, "%Y-%m-%d").ok()?,
            first_author: key + 1,
            authors: authors.iter().cloned().collect::<Option<_>>()?,
        })
    }

    // the text with other lines for the two fields
    fn with(&self, updated: &str, authors: &str) -> String {
        let old = self.first_author..self.first_author + self.authors.len();
        let mut text = String::new();
        for (at, line) in self.lines.iter().enumerate() {
            if at == old.start {
                text.push_str(authors);
            }
            if at == self.updated {
                text.push_str(updated);
            } else if !old.contains(&at) {
                text.push_str(line);
            }
        }
        text
    }
}

/// Where the versions of conflicting files are, below one directory per commit
pub fn conflict_dir(git: &Git) -> anyhow::Result<PathBuf> {
    Ok(std::path::absolute(
        git.common_dir()?.join("cahier/conflict"),
    )?)
}

/// Writes the versions of `path` that exist to `<path>.{base,origin,local}` below `dir`
pub fn dump_conflict(
    dir: &Path,
    path: &str,
    versions: &[Option<Vec<u8>>; 3],
) -> anyhow::Result<()> {
    for (name, version) in VERSIONS.iter().zip(versions) {
        let to = dir.join(format!("{path}.{name}"));
        let parent = to.parent().expect("it is below dir");
        fs::create_dir_all(parent)
            .and_then(|()| match version {
                Some(bytes) => fs::write(&to, bytes),
                // from a run before the remote deleted it
                None => gone(fs::remove_file(&to)),
            })
            .with_context(|| format!("Cannot write {}", to.display()))?;
    }
    Ok(())
}

/// Removes what [`dump_conflict`] wrote
pub fn clear_conflicts(git: &Git) -> anyhow::Result<()> {
    let dir = conflict_dir(git)?;
    gone(fs::remove_dir_all(&dir)).with_context(|| format!("Cannot remove {}", dir.display()))
}

fn gone(removed: std::io::Result<()>) -> std::io::Result<()> {
    match removed {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn entry(authors: &[&str], updated: &str, body: &str) -> String {
        let authors: String = authors.iter().map(|a| format!("  - {a}\n")).collect();
        format!(
            "---\ntitle: \"Alpha: notes\"\nauthors:\n{authors}created: 2026-01-01\nupdated: {updated}\nstatus: active\n---\n\n{body}\n"
        )
    }

    fn merge(base: &str, origin: &str, local: &str) -> Option<String> {
        let dir = TempDir::new().unwrap();
        let git = Git::new(dir.path())
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1");
        git.ok(&["init", "-q"]).unwrap();
        let merged =
            merge_entry(&git, base.as_bytes(), origin.as_bytes(), local.as_bytes()).unwrap();
        merged.map(|bytes| String::from_utf8(bytes).unwrap())
    }

    #[test]
    fn authors_union_keeps_order() {
        let day = "2026-01-01";
        assert_eq!(
            merge(
                &entry(&["Z", "\"A: b\""], day, "One."),
                &entry(&["Z", "\"A: b\"", "x/2", "x/1"], day, "One."),
                &entry(&["x/3", "Z", "'A: b'", "x/1"], day, "One."),
            ),
            Some(entry(&["Z", "\"A: b\"", "x/2", "x/1", "x/3"], day, "One."))
        );
    }

    #[test]
    fn later_updated_wins() {
        let at = |day| entry(&["A"], day, "One.");
        let (old, mid, new) = (at("2026-01-01"), at("2026-01-02"), at("2026-01-03"));
        assert_eq!(merge(&old, &mid, &new), Some(new.clone()));
        assert_eq!(merge(&old, &new, &mid), Some(new.clone()));
        // a side that went back
        assert_eq!(merge(&new, &old, &mid), Some(new));
    }

    #[test]
    fn a_neighbouring_line_of_one_side_merges() {
        let base = entry(&["A"], "2026-01-01", "One.");
        let origin = entry(&["A", "B"], "2026-01-03", "One.\n\nTwo.");
        let local = entry(&["A", "C"], "2026-01-02", "One.");
        let done = |text: &str| text.replace("active", "done");
        assert_eq!(
            merge(&base, &origin, &done(&local)),
            Some(done(&entry(&["A", "B", "C"], "2026-01-03", "One.\n\nTwo.")))
        );
        // and one that both changed does not
        let stale = origin.replace("active", "stale");
        assert_eq!(merge(&base, &stale, &done(&local)), None);
    }

    #[test]
    fn body_conflict_returns_none() {
        let at = |day, body| entry(&["A"], day, body);
        assert_eq!(
            merge(
                &at("2026-01-01", "One."),
                &at("2026-01-02", "Two."),
                &at("2026-01-03", "Three.")
            ),
            None
        );
    }

    // git's default algorithm merges this one, and that of merge-tree finds a conflict
    #[test]
    fn a_body_conflicts_as_in_the_tree() {
        let at = |day, body| entry(&["A"], day, body);
        assert_eq!(
            merge(
                &at("2026-01-01", "\n- b\n```"),
                &at("2026-01-02", "\n- b\n```\n"),
                &at("2026-01-03", "- b\n```\n\n- b\ntext\n```"),
            ),
            None
        );
    }

    #[test]
    fn other_forms_return_none() {
        let good = |day| entry(&["A", "B"], day, "One.");
        let (base, origin) = (good("2026-01-01"), good("2026-01-02"));
        let local = good("2026-01-03");
        for bad in [
            entry(&["A"], "2026-01-03", "One."),
            good("yesterday"),
            local.replace("authors:\n  - A\n  - B\n", "authors: [A, B]\n"),
            local.replace("status", "updated"),
            local.replace('\n', "\r\n"),
            local.replace("One.", "\0"),
            "No frontmatter.\n".to_owned(),
        ] {
            assert_eq!(merge(&base, &origin, &bad), None, "{bad}");
        }
    }
}
