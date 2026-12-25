//! How the output of the commands ends: a reader that stops early, and a listing past its limit

mod support;

use std::process::Output;

use serde_json::Value;
use support::TestRepo;

fn stdout(out: &Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{err}");
    assert_eq!(err, "");
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn a_reader_that_stops_early_is_no_failure() {
    let repo = TestRepo::fixture();
    repo.commit_all("treewide: add the fixture");
    let commands: [&[&str]; 12] = [
        &["read", "global/notes.md", "--full"],
        &["read", "global/notes.md", "--json"],
        &["find", "retry"],
        &["find", "retry", "--json"],
        &["check"],
        &["check", "--json"],
        &["fmt"],
        &["index"],
        &["index", "-o", "-"],
        &["log", "--all"],
        &["status"],
        &["list"],
    ];
    for args in commands {
        let mut child = repo.start(args);
        drop(child.stdout.take());
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "{args:?}: {err}");
        assert_eq!(err, "", "{args:?}");
    }
}

#[test]
fn a_closed_stderr_is_no_failure() {
    let repo = TestRepo::fixture();
    repo.write("global/broken.md", "no frontmatter\n");
    let mut child = repo.start(&["check"]);
    drop(child.stderr.take());
    assert_eq!(child.wait().unwrap().code(), Some(1));
}

// a wiki whose listings take several pages, with a tag of its own per entry
fn large() -> TestRepo {
    let repo = TestRepo::new();
    for i in 0..600 {
        let title = "Invented title ".repeat(4);
        repo.write(
            &format!("projects/alpha/fact_{i:03}.md"),
            &format!(
                "---\ntitle: {title}{i}\nkind: fact\nproject: alpha\ntags: [alpha, a-rather-long-invented-tag-{i:03}]\nauthors:\n  - Test Author\ncreated: 2026-01-01\nupdated: 2026-01-02\n---\n"
            ),
        );
    }
    repo
}

// runs the command a page ends with
fn follow(repo: &TestRepo, command: &str) -> String {
    let args: Vec<&str> = command.split(' ').collect();
    assert_eq!(args[0], "cahier");
    stdout(&repo.cahier(&args[1..]))
}

#[test]
fn a_long_listing_comes_in_pages() {
    let repo = large();
    for (command, total, what) in [
        ("cahier list -p alpha --kind fact", 600, "entries"),
        ("cahier tags a", 601, "tags"),
    ] {
        let whole = follow(&repo, &format!("{command} --all"));
        assert_eq!(whole.lines().count(), total);
        let (mut rows, mut next) = (String::new(), command.to_owned());
        loop {
            let page = follow(&repo, &next);
            assert!(page.len() < 16 * 1024 + 200, "{}", page.len());
            let (shown, end) = page.trim_end().rsplit_once('\n').unwrap();
            rows.push_str(&format!("{shown}\n"));
            let count = shown.lines().count();
            let Some((counts, more)) = end.split_once(" More: ") else {
                assert_eq!(end, format!("{count} of {total} {what}."));
                break;
            };
            assert_eq!(counts, format!("{count} of {total} {what}."));
            assert!(more.starts_with(command), "{more}");
            next = more.to_owned();
        }
        assert_eq!(rows, whole);
    }
}

#[test]
fn a_long_json_listing_tells_the_total() {
    let repo = large();
    let page = follow(&repo, "cahier list --json");
    assert!(page.len() < 16 * 1024 + 200, "{}", page.len());
    let lines: Vec<Value> = page
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let (end, rows) = lines.split_last().unwrap();
    assert_eq!(end["shown"], rows.len());
    assert_eq!(end["total"], 600);
    let next = format!("cahier list --json --offset {}", rows.len());
    assert_eq!(end["next"], next);
    assert_eq!(
        follow(&repo, "cahier list --json --all").lines().count(),
        600
    );
}

#[test]
fn an_offset_past_the_end_says_so() {
    let repo = TestRepo::fixture();
    let out = stdout(&repo.cahier(&["list", "-p", "beta", "--offset", "50"]));
    assert_eq!(out, "--offset 50 is past the end, there are 1 entries.\n");
    let out = stdout(&repo.cahier(&["find", "retry", "--offset", "50"]));
    assert!(
        out.contains("--offset 50 is past the end, there are "),
        "{out}"
    );
}

#[test]
fn printed_commands_carry_the_root() {
    let repo = TestRepo::fixture();
    let root = repo.path().to_str().unwrap();
    let start = format!("cahier --root {root} ");
    let elsewhere = repo.path().parent().unwrap();
    for args in [
        &["find", "retry"][..],
        &["read", "global/notes.md", "--lines", "1-2"],
        &["context", "alpha"],
    ] {
        let out = repo.cahier_in(elsewhere, &[args, &["--root", root]].concat());
        let out = stdout(&out);
        assert!(out.contains(&start), "{out}");
        assert_eq!(
            (out.matches(": cahier ").count() + out.matches(" or cahier ").count()),
            out.matches(&start).count(),
            "{out}"
        );
    }
}
