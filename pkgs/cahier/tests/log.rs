//! `log` in temporary repositories that hold the fixture wiki

mod support;

use std::process::Output;

use serde_json::{Value, json};
use support::{Remote, TestRepo};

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

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

// both streams, since a test looks for a fragment in either
#[track_caller]
fn expect(out: &Output, code: i32, fragment: &str) -> String {
    let text = format!("{}{}", stdout(out), String::from_utf8_lossy(&out.stderr));
    assert_eq!(out.status.code(), Some(code), "{text}");
    assert!(text.contains(fragment), "no {fragment:?} in {text}");
    text
}

// the line that names a commit in the text output
fn label(sha: &str, subject: &str) -> String {
    format!("{} {subject}\n", &sha[..8])
}

#[test]
fn good_commit_passes() {
    let repo = wiki();
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    repo.commit_all(SUBJECT);
    for deep in [&[][..], &["--deep"]] {
        let out = repo.cahier(&[&["log", "--all"][..], deep].concat());
        expect(&out, 0, "");
        assert_eq!(stdout(&out), "2 commits checked, 0 errors, 0 warnings\n");
    }
    let out = repo.cahier(&["log", "--all", "--json"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        report,
        json!({"checked": 2, "errors": 0, "warnings": 0, "commits": []})
    );
}

#[test]
fn capital_subject_fails() {
    let repo = wiki();
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    let subject = "projects/alpha: record a Test";
    let sha = repo.commit_all(subject);
    let out = repo.cahier(&["log", "HEAD~1..HEAD"]);
    let text = expect(&out, 1, &label(&sha, subject));
    assert!(
        text.contains("  error: subject must be lowercase outside backticks\n"),
        "{text}"
    );
    assert!(
        text.ends_with("1 commits checked, 1 errors, 0 warnings\n"),
        "{text}"
    );
    let out = repo.cahier(&["log", "HEAD~1..HEAD", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        report["commits"],
        json!([{
            "sha": sha,
            "subject": subject,
            "problems": [{"path": null, "msg": "subject must be lowercase outside backticks", "level": "error"}],
        }])
    );
}

#[test]
fn unsigned_commit_fails() {
    let repo = wiki();
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    repo.git(&["add", "-A"]);
    repo.git(&["-c", "commit.gpgsign=false", "commit", "-q", "-m", SUBJECT]);
    let out = repo.cahier(&["log", "HEAD~1..HEAD"]);
    expect(&out, 1, "  error: commit is not signed\n");
    // the signed root commit before it passes, every path it holds being a change of its own
    expect(
        &repo.cahier(&["log", "HEAD~1"]),
        0,
        "1 commits checked, 0 errors",
    );
}

#[test]
fn deep_finds_broken_entry_in_tree() {
    let repo = wiki();
    let broken =
        entry("Test Author", "The test writes this line.").replace("title: A test entry\n", "");
    repo.write(TEST, &broken);
    // the generated index is no entry, whatever an old tree holds there
    repo.write("index.md", "not a table\n");
    let bad = repo.commit_all(SUBJECT);
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    let fixed = repo.commit_all("projects/alpha: add the title");
    let out = repo.cahier(&["log", "--all", "--deep"]);
    let text = expect(
        &out,
        1,
        &format!(
            "{}  error: {TEST}: title must be a non-empty string\n",
            label(&bad, SUBJECT)
        ),
    );
    assert!(!text.contains(&fixed[..8]), "{text}");
    assert!(!text.contains("index.md"), "{text}");
    assert!(
        text.ends_with("3 commits checked, 1 errors, 0 warnings\n"),
        "{text}"
    );
    // without --deep the tree is not checked
    expect(&repo.cahier(&["log", "--all"]), 0, "0 errors");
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
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let found: Vec<(&str, &str)> = report["commits"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|commit| {
            let sha = commit["sha"].as_str().unwrap();
            commit["problems"]
                .as_array()
                .unwrap()
                .iter()
                .map(move |problem| (sha, problem["msg"].as_str().unwrap()))
        })
        .collect();
    let broken = "broken link log_target.md on line 12";
    assert_eq!(
        found,
        [(missing.as_str(), broken), (removed.as_str(), broken)]
    );
}

#[test]
fn all_checks_every_commit() {
    let repo = wiki();
    let first = repo.git(&["rev-parse", "HEAD"]).trim_end().to_owned();
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    let subject = "projects/beta: record a test";
    let wrong = repo.commit_all(subject);
    repo.write(TEST, &entry("Test Author", "The test writes another line."));
    repo.commit_all(SUBJECT);
    let out = repo.cahier(&["log", "--all"]);
    let text = expect(
        &out,
        1,
        &format!(
            "{}  error: scope projects/beta names nothing the commit changes\n  error: no scope covers {TEST}, add its path to the scope or commit it on its own\n",
            label(&wrong, subject)
        ),
    );
    assert!(!text.contains(&first[..8]), "{text}");
    assert!(
        text.ends_with("3 commits checked, 2 errors, 0 warnings\n"),
        "{text}"
    );
}

#[test]
fn scope_lists_three_uncovered_files() {
    let repo = wiki();
    for name in ["a", "b", "c", "d", "e"] {
        repo.write(
            &format!("projects/beta/{name}_test.md"),
            &entry("Test Author", "x"),
        );
    }
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    repo.commit_all(SUBJECT);
    expect(
        &repo.cahier(&["log", "HEAD~1..HEAD"]),
        1,
        "  error: no scope covers projects/beta/a_test.md, projects/beta/b_test.md, projects/beta/c_test.md and 2 more, add",
    );
}

#[test]
fn default_range_is_the_unpushed_commits() {
    let (_remote, clones) = Remote::with_clones(1);
    let repo = &clones[0];
    repo.write(
        "global/log_test.md",
        &entry("Test Author", "x").replace("project: alpha", "project: null"),
    );
    let subject = "global: Record a test";
    let sha = repo.commit_all(subject);
    let out = repo.cahier(&["log"]);
    let text = expect(&out, 1, &label(&sha, subject));
    assert!(
        text.ends_with("1 commits checked, 1 errors, 0 warnings\n"),
        "{text}"
    );
}

#[test]
fn missing_remote_branch_for_default_range() {
    let repo = wiki();
    let out = repo.cahier(&["log"]);
    expect(
        &out,
        2,
        "origin/master does not exist, fetch it, name a range or pass --all",
    );
    assert_eq!(stdout(&out), "");
}

#[test]
fn unknown_revision_is_a_usage_error() {
    let repo = wiki();
    let out = repo.cahier(&["log", "nope..HEAD"]);
    expect(
        &out,
        2,
        "nope..HEAD is not a range git knows: fatal: bad revision 'nope..HEAD'",
    );
    // an option is no range
    expect(
        &repo.cahier(&["log", "--", "--all"]),
        2,
        "bad revision '--all'",
    );
}

#[test]
fn empty_range() {
    let repo = wiki();
    let out = repo.cahier(&["log", "HEAD..HEAD"]);
    expect(&out, 0, "");
    assert_eq!(stdout(&out), "no commits in HEAD..HEAD\n");
    let out = repo.cahier(&["log", "HEAD..HEAD", "--json"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        report,
        json!({"checked": 0, "errors": 0, "warnings": 0, "commits": []})
    );
}

#[test]
fn merge_commit_fails() {
    let repo = wiki();
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    repo.commit_all(SUBJECT);
    repo.git(&["checkout", "-q", "master"]);
    repo.write(TARGET, &entry("Test Author", "The target."));
    repo.commit_all("projects/alpha: add the target");
    let subject = "projects/beta: merge the side branch";
    repo.git(&["merge", "-q", "--no-ff", "-m", subject, "side"]);
    let merge = repo.git(&["rev-parse", "HEAD"]).trim_end().to_owned();
    for deep in [&[][..], &["--deep"]] {
        let out = repo.cahier(&[&["log", "--all"][..], deep].concat());
        let text = expect(
            &out,
            1,
            &format!(
                "{}  error: merge commit, history stays linear\n",
                label(&merge, subject)
            ),
        );
        // the changes of a merge have no single parent to compare with, so its scope is not checked
        assert!(!text.contains("names nothing"), "{text}");
        assert!(
            text.ends_with("4 commits checked, 1 errors, 0 warnings\n"),
            "{text}"
        );
    }
}

#[test]
fn retired_identity_until_its_date() {
    let repo = wiki();
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    repo.git(&["add", "-A"]);
    // the author date lies before the retirement and the committer date, now, after it
    repo.git(&[
        "-c",
        "user.email=old@example.com",
        "commit",
        "-q",
        "--date=@1600000000 +0000",
        "-m",
        SUBJECT,
    ]);
    let out = repo.cahier(&["log", "HEAD~1..HEAD"]);
    let text = expect(
        &out,
        1,
        "  error: committer is Test Author <old@example.com>, not Test Author <test@example.com>\n",
    );
    assert!(!text.contains("author is"), "{text}");
}

#[test]
fn llm_author_without_trailer_warns() {
    let repo = wiki();
    repo.write(TEST, &entry("vendor/model-1", "The test writes this line."));
    let sha = repo.commit_all(SUBJECT);
    let out = repo.cahier(&["log", "HEAD~1..HEAD"]);
    let text = expect(
        &out,
        0,
        &format!(
            "{}  warning: adds llm author vendor/model-1 without an Assisted-by trailer\n",
            label(&sha, SUBJECT)
        ),
    );
    assert!(
        text.ends_with("1 commits checked, 0 errors, 1 warnings\n"),
        "{text}"
    );
    // an author already there is not added, and a trailer accounts for a new one
    repo.write(
        TEST,
        &entry("vendor/model-1", "The test writes another line."),
    );
    repo.commit_all(SUBJECT);
    expect(&repo.cahier(&["log", "HEAD~1..HEAD"]), 0, "0 warnings");
    repo.write(TEST, &entry("vendor/model-2", "The test writes this line."));
    repo.commit_all(&format!("{SUBJECT}\n\n{TRAILER}"));
    expect(&repo.cahier(&["log", "HEAD~1..HEAD"]), 0, "0 warnings");
}

#[test]
fn renamed_entry_adds_no_llm_author() {
    let repo = wiki();
    let text = entry("vendor/model-1", "The test writes this line.");
    repo.write(TEST, &text);
    repo.commit_all(&format!("{SUBJECT}\n\n{TRAILER}"));
    repo.git(&["mv", TEST, TARGET]);
    repo.commit_all("projects/alpha: rename a test");
    expect(&repo.cahier(&["log", "HEAD~1..HEAD"]), 0, "0 warnings");
    // a copy is a new entry
    repo.write(TEST, &text);
    repo.commit_all("projects/alpha: copy a test");
    let out = repo.cahier(&["log", "HEAD~1..HEAD"]);
    expect(&out, 0, "warning: adds llm author vendor/model-1 without");
}

#[test]
fn subject_of_several_lines_is_shown_on_one() {
    let repo = wiki();
    repo.write(TEST, &entry("Test Author", "The test writes this line."));
    let sha = repo.commit_all("projects/alpha: record\na test\n\nA body.");
    let out = repo.cahier(&["log", "HEAD~1..HEAD"]);
    expect(&out, 1, &label(&sha, SUBJECT));
    assert_eq!(repo.git(&["log", "-1", "--format=%s"]).trim_end(), SUBJECT);
}
