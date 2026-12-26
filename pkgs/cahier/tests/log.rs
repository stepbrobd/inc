//! `log` in temporary repositories that hold the fixture wiki

mod support;

use serde_json::Value;
use support::{TestRepo, expect};

const TEST: &str = "projects/alpha/log_test.md";
const TARGET: &str = "projects/alpha/log_target.md";
const SUBJECT: &str = "projects/alpha: record a test";
const TRAILER: &str = "Assisted-by: Example Editor (model-1)";

// a repository whose HEAD holds the fixture wiki in a commit without a problem
fn wiki() -> TestRepo {
    let repo = TestRepo::fixture();
    repo.commit_all(&format!("treewide: add the fixture\n\n{TRAILER}"));
    repo
}

// an entry of the project alpha by `author` with `text` as its body
fn entry(author: &str, text: &str) -> String {
    format!(
        "---\ntitle: A test entry\nkind: fact\nproject: alpha\ntags: [test]\nauthors:\n  - {author}\ncreated: 2026-01-02\nupdated: 2026-01-02\n---\n\n{text}\n"
    )
}

// what `log` prints about the last commit, with its exit code
#[track_caller]
fn last(repo: &TestRepo, code: i32, fragment: &str) {
    expect(&repo.cahier(&["log", "HEAD~1..HEAD"]), code, fragment);
}

#[test]
fn every_commit_is_checked() {
    let repo = wiki();
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    repo.git(&["add", "-A"]);
    let subject = "projects/beta: record a Test";
    repo.git(&["commit", "-q", "--no-gpg-sign", "-m", subject]);
    let wrong = repo.git(&["rev-parse", "--short=8", "HEAD"]);
    repo.write(TEST, &entry("Test Author", "The test writes another line."));
    repo.commit_all(SUBJECT);
    let text = expect(&repo.cahier(&["log", "--all"]), 1, "");
    let want = [
        &format!("{} {subject}", wrong.trim_end()),
        "  error: commit is not signed",
        "  error: subject must be lowercase outside backticks",
        "  error: scope projects/beta names nothing the commit changes",
        &format!(
            "  error: no scope covers {TEST}, add its path to the scope or commit it on its own"
        ),
        "3 commits checked, 4 errors, 0 warnings",
    ];
    let mut found: Vec<&str> = text.lines().filter(|line| !line.is_empty()).collect();
    found[1..5].sort();
    let mut sorted = want;
    sorted[1..5].sort();
    assert_eq!(found, sorted);
}

#[test]
fn a_merge_commit_fails() {
    let repo = wiki();
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    repo.commit_all(SUBJECT);
    repo.git(&["checkout", "-q", "master"]);
    repo.git(&["merge", "-q", "--no-ff", "-m", SUBJECT, "side"]);
    last(&repo, 1, "error: merge commit, history stays linear");
}

#[test]
fn deep_follows_link_targets_across_commits() {
    let repo = wiki();
    let link = "A link to [the target](log_target.md).";
    repo.write(TEST, &entry("Test Author", link));
    let missing = repo.commit_all(SUBJECT);
    // the entry stays the same while its target comes and goes
    repo.write(TARGET, &entry("Test Author", "The target."));
    repo.commit_all("projects/alpha: add the target");
    repo.git(&["rm", "-q", TARGET]);
    let removed = repo.commit_all("projects/alpha: drop the target");
    let out = repo.cahier(&["log", "--all", "--deep", "--json"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!((out.status.code(), &report["errors"]), (Some(1), &2.into()));
    for (at, sha) in [missing, removed].iter().enumerate() {
        let commit = &report["commits"][at];
        assert_eq!(commit["sha"], *sha);
        let broken = "broken link log_target.md on line 12";
        assert_eq!(commit["problems"][0]["msg"], broken);
    }
    expect(&repo.cahier(&["log", "--all"]), 0, "0 errors");
}

#[test]
fn llm_author_without_trailer_warns() {
    let repo = wiki();
    let text = entry("vendor/model-1", "The test writes this line.");
    repo.write(TEST, &text);
    repo.commit_all(SUBJECT);
    let warning = "warning: adds llm author vendor/model-1 without an Assisted-by trailer";
    last(&repo, 0, warning);
    // an author already there is not added, by a rename as well, and a trailer accounts for a new one
    repo.git(&["mv", TEST, TARGET]);
    repo.commit_all("projects/alpha: rename a test");
    last(&repo, 0, "0 warnings");
    repo.write(TEST, &text);
    repo.commit_all(&format!("{SUBJECT}\n\n{TRAILER}"));
    last(&repo, 0, "0 warnings");
}
