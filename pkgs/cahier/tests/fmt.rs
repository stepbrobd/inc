//! `fmt` over entries that the tests write into a copy of the fixture wiki

mod support;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::process::Output;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use support::TestRepo;

const NOTES: &str = "global/notes.md";
const LINE: &str = "An entry joins its words with a bar, as in `fact_one.md`.";
const WRAPPED: &str = "An entry joins its words with a bar,\nas in `fact_one.md`.";

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

// the fixture with the paragraph of `global/notes.md` wrapped onto two lines, and the text it had before
fn wrapped() -> (TestRepo, String) {
    let repo = TestRepo::fixture();
    let before = repo.read(NOTES);
    assert!(before.contains(LINE));
    repo.write(NOTES, &before.replace(LINE, WRAPPED));
    (repo, before)
}

fn set_old_mtime(path: &Path) -> SystemTime {
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(old)
        .unwrap();
    old
}

#[test]
fn joins_a_wrapped_paragraph() {
    let (repo, before) = wrapped();
    let out = repo.cahier(&["fmt"]);
    assert_eq!(stdout(&out), "formatted global/notes.md\n10 entries ok\n");
    assert_eq!(stderr(&out), "");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(repo.read(NOTES), before);
}

#[test]
fn second_run_writes_nothing() {
    let (repo, _) = wrapped();
    assert_eq!(repo.cahier(&["fmt"]).status.code(), Some(0));
    let notes = repo.path().join(NOTES);
    let old = set_old_mtime(&notes);
    let out = repo.cahier(&["fmt"]);
    assert_eq!(stdout(&out), "10 entries ok\n");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(fs::metadata(&notes).unwrap().modified().unwrap(), old);
}

#[test]
fn keeps_the_mode_and_replaces_by_rename() {
    let (repo, _) = wrapped();
    let notes = repo.path().join(NOTES);
    fs::set_permissions(&notes, fs::Permissions::from_mode(0o640)).unwrap();
    let inode = fs::metadata(&notes).unwrap().ino();
    assert_eq!(repo.cahier(&["fmt"]).status.code(), Some(0));
    let meta = fs::metadata(&notes).unwrap();
    assert_eq!(meta.permissions().mode() & 0o7777, 0o640);
    assert_ne!(meta.ino(), inode);
    let mut left: Vec<String> = fs::read_dir(repo.path().join("global"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["notes.md"]);
}

#[test]
fn named_paths_are_relative_to_the_working_directory() {
    let (repo, before) = wrapped();
    let fact = "projects/alpha/fact_one.md";
    let fact_before = repo.read(fact);
    let wrapped_fact = fact_before.replace("three times, then", "three times,\nthen");
    repo.write(fact, &wrapped_fact);
    let global = repo.path().join("global");
    // a path relative to global/ alone leaves the other entry as it is
    let out = repo.cahier_in(&global, &["fmt", "notes.md"]);
    assert_eq!(stdout(&out), "formatted global/notes.md\n10 entries ok\n");
    assert_eq!(repo.read(NOTES), before);
    assert_eq!(repo.read(fact), wrapped_fact);
    // an absolute directory takes every entry below it
    let alpha = repo.path().join("projects/alpha");
    let out = repo.cahier_in(&global, &["fmt", alpha.to_str().unwrap()]);
    assert_eq!(
        stdout(&out),
        "formatted projects/alpha/fact_one.md\n10 entries ok\n"
    );
    assert_eq!(repo.read(fact), fact_before);
}

#[test]
fn a_path_named_twice_is_formatted_once() {
    let (repo, before) = wrapped();
    let out = repo.cahier(&["fmt", "global", NOTES, "./global/notes.md"]);
    assert_eq!(stdout(&out), "formatted global/notes.md\n10 entries ok\n");
    assert_eq!(repo.read(NOTES), before);
}

#[test]
fn a_bad_path_changes_nothing() {
    let (repo, _) = wrapped();
    let wrapped_notes = repo.read(NOTES);
    fs::write(repo.path().join("notes.txt"), "not markdown\n").unwrap();
    fs::create_dir_all(repo.path().join("tools")).unwrap();
    fs::write(repo.path().join("tools/x.md"), "skipped\n").unwrap();
    fs::create_dir_all(repo.path().join("empty")).unwrap();
    let outside = repo.path().parent().unwrap().join("outside.md");
    fs::write(&outside, "# Outside\n").unwrap();
    std::os::unix::fs::symlink("notes.md", repo.path().join("global/link.md")).unwrap();
    let cases = [
        ("missing.md", "missing.md does not exist\n"),
        ("notes.txt", "notes.txt is not an entry\n"),
        ("cahier.toml", "cahier.toml is not an entry\n"),
        ("tools/x.md", "tools/x.md is not an entry\n"),
        ("global/link.md", "global/link.md is not an entry\n"),
        ("empty", "empty holds no entry\n"),
        ("tools", "tools holds no entry\n"),
        ("../outside.md", "../outside.md is outside the root\n"),
        ("..", ".. is outside the root\n"),
    ];
    for (path, msg) in cases {
        let out = repo.cahier(&["fmt", NOTES, path]);
        assert_eq!(stderr(&out), msg, "{path}");
        assert_eq!(stdout(&out), "", "{path}");
        assert_eq!(out.status.code(), Some(2), "{path}");
        assert_eq!(repo.read(NOTES), wrapped_notes, "{path}");
    }
}

#[test]
fn skips_entries_check_reports() {
    let (repo, before) = wrapped();
    let crlf = before.replace(LINE, WRAPPED).replace('\n', "\r\n");
    repo.write("global/crlf.md", &crlf);
    let mut latin = before.replace(LINE, WRAPPED).into_bytes();
    latin.push(0xff);
    fs::write(repo.path().join("global/latin.md"), &latin).unwrap();
    let out = repo.cahier(&["fmt"]);
    assert_eq!(stdout(&out), "formatted global/notes.md\n");
    assert_eq!(
        stderr(&out),
        "global/crlf.md: line endings must be LF\nglobal/latin.md: not valid utf-8\n2 problems\n"
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(repo.read("global/crlf.md"), crlf);
    assert_eq!(
        fs::read(repo.path().join("global/latin.md")).unwrap(),
        latin
    );
    assert_eq!(repo.read(NOTES), before);
}

#[test]
fn a_failure_writes_nothing() {
    let (repo, _) = wrapped();
    let wrapped_notes = repo.read(NOTES);
    // the formatter refuses blocks nested this deep, and the entry sorts after the wrapped one
    let deep = repo
        .read("projects/beta/readme.md")
        .replace("A service", &format!("{} A service", ">".repeat(100)));
    repo.write("projects/beta/readme.md", &deep);
    let out = repo.cahier(&["fmt"]);
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).starts_with("Cannot format projects/beta/readme.md: "),
        "{}",
        stderr(&out)
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(repo.read(NOTES), wrapped_notes);
}

#[test]
fn a_refused_entry_is_left_with_a_warning() {
    let (repo, before) = wrapped();
    // a quote in an item in a quote, which the formatter would move out of the item, and a wrapped line
    let nested = before.replace(LINE, &format!("{WRAPPED}\n\n> - item\n>\n>   > quoted"));
    repo.write("global/nested.md", &nested);
    let warning = "left as written, formatting would change its structure";
    let out = repo.cahier(&["fmt"]);
    assert_eq!(stdout(&out), "formatted global/notes.md\n11 entries ok\n");
    assert_eq!(stderr(&out), format!("global/nested.md: {warning}\n"));
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(repo.read("global/nested.md"), nested);
    let out = repo.cahier(&["fmt", "--json", "global/nested.md"]);
    let report: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        report,
        json!({
            "entries": 11,
            "problems": [],
            "formatted": [],
            "refused": [{ "path": "global/nested.md", "msg": warning }],
        })
    );
    assert_eq!(stderr(&out), "");
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(repo.read("global/nested.md"), nested);
}

#[test]
fn json_lists_formatted_paths_and_problems() {
    let (repo, _) = wrapped();
    let out = repo.cahier(&["fmt", "--json"]);
    let report: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        report,
        json!({ "entries": 10, "problems": [], "formatted": ["global/notes.md"], "refused": [] })
    );
    assert_eq!(stderr(&out), "");
    assert_eq!(out.status.code(), Some(0));
    repo.write(
        "global/unknown_kind.md",
        &repo.read(NOTES).replace("kind: preference", "kind: essay"),
    );
    let out = repo.cahier(&["fmt", "--json", "global"]);
    let report: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        report,
        json!({
            "entries": 10,
            "problems": [
                { "path": "global/unknown_kind.md", "msg": "unknown kind essay", "level": "error" },
            ],
            "formatted": [],
            "refused": [],
        })
    );
    assert_eq!(out.status.code(), Some(1));
}
