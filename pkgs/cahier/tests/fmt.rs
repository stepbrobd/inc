//! `fmt` over entries that the tests write into a copy of the fixture wiki

mod support;

use std::fs;

use support::{TestRepo, expect, stderr, stdout};

const NOTES: &str = "global/notes.md";
const LINE: &str = "An entry joins its words with a bar, as in `fact_one.md`.";
const WRAPPED: &str = "An entry joins its words with a bar,\nas in `fact_one.md`.";

// the fixture with the paragraph of `global/notes.md` wrapped onto two lines, and the text it had before
fn wrapped() -> (TestRepo, String) {
    let repo = TestRepo::fixture();
    let before = repo.read(NOTES);
    assert!(before.contains(LINE));
    repo.write(NOTES, &before.replace(LINE, WRAPPED));
    (repo, before)
}

#[test]
fn named_paths_alone_are_formatted() {
    let (repo, before) = wrapped();
    let other = "global/other.md";
    repo.write(other, &repo.read(NOTES));
    // what check reports is left as it is
    let crlf = repo.read(NOTES).replace('\n', "\r\n");
    repo.write("global/crlf.md", &crlf);
    let out = repo.cahier_in(&repo.path().join("global"), &["fmt", "notes.md", "crlf.md"]);
    expect(&out, 1, "formatted global/notes.md\n");
    assert_eq!(repo.read(NOTES), before);
    assert_eq!(repo.read(other), before.replace(LINE, WRAPPED));
    assert_eq!(repo.read("global/crlf.md"), crlf);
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
    let entry = "names no entry";
    let root = "is outside the root";
    for (path, what) in [
        ("missing.md", entry),
        ("notes.txt", entry),
        ("tools/x.md", entry),
        ("global/link.md", entry),
        ("empty", entry),
        ("../outside.md", root),
    ] {
        let out = repo.cahier(&["fmt", NOTES, path]);
        expect(&out, 2, &format!("/{path} {what}\n"));
        assert_eq!(repo.read(NOTES), wrapped_notes, "{path}");
    }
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
}
