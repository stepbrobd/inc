//! `index` writing into a copy of the fixture wiki

mod support;

use std::fs;
use std::process::Output;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use support::TestRepo;

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

// the index of the fixture, as `-o -` prints it
fn printed(repo: &TestRepo) -> String {
    let out = repo.cahier(&["index", "-o", "-"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let text = stdout(&out);
    assert!(text.starts_with("# Index\n"), "{text}");
    text
}

#[test]
fn writes_index_md_at_the_root() {
    let repo = TestRepo::fixture();
    let index = repo.path().join("index.md");
    let out = repo.cahier(&["index"]);
    assert_eq!(
        stdout(&out),
        format!("10 entries indexed in {}\n", index.display())
    );
    assert_eq!(stderr(&out), "");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(repo.read("index.md"), printed(&repo));
    // the index is no entry of its own
    assert_eq!(stdout(&repo.cahier(&["check"])), "10 entries ok\n");
}

#[test]
fn an_unchanged_index_is_not_written() {
    let repo = TestRepo::fixture();
    assert_eq!(repo.cahier(&["index"]).status.code(), Some(0));
    let index = repo.path().join("index.md");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    fs::File::options()
        .write(true)
        .open(&index)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let out = repo.cahier(&["index", "--json"]);
    let report: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        report,
        json!({
            "entries": 10,
            "projects": 2,
            "ideas": 1,
            "tags": 14,
            "path": index.to_str().unwrap(),
            "changed": false,
        })
    );
    assert_eq!(fs::metadata(&index).unwrap().modified().unwrap(), old);
}

#[test]
fn output_is_relative_to_the_working_directory() {
    let repo = TestRepo::fixture();
    let dir = repo.path().join("projects");
    let out = repo.cahier_in(&dir, &["index", "-o", "out.txt", "--json"]);
    let report: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        report,
        json!({
            "entries": 10,
            "projects": 2,
            "ideas": 1,
            "tags": 14,
            "path": "out.txt",
            "changed": true,
        })
    );
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        fs::read_to_string(dir.join("out.txt")).unwrap(),
        printed(&repo)
    );
    assert!(!repo.path().join("index.md").exists());
}

#[test]
fn refuses_to_write_when_check_fails() {
    let repo = TestRepo::fixture();
    let notes = repo.read("global/notes.md");
    repo.write(
        "global/unknown_kind.md",
        &notes.replace("kind: preference", "kind: essay"),
    );
    let out = repo.cahier(&["index"]);
    assert_eq!(stdout(&out), "");
    assert_eq!(
        stderr(&out),
        "global/unknown_kind.md: unknown kind essay\n1 problems\n"
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(!repo.path().join("index.md").exists());
    let out = repo.cahier(&["index", "--json", "-o", "x.md"]);
    let report: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        report,
        json!({
            "entries": 10,
            "problems": [
                { "path": "global/unknown_kind.md", "msg": "unknown kind essay", "level": "error" },
            ],
        })
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(!repo.path().join("x.md").exists());
}
