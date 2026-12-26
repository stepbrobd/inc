//! The commands that read: the root, `read`, `index`, `graph` and listings past their limit

mod support;

use serde_json::Value;
use support::{TestRepo, clean, expect, stdout};

const NOTES: &str = "global/notes.md";

#[test]
fn the_root_is_the_flag_then_the_variable() {
    let repo = TestRepo::fixture();
    let root = repo.path().to_str().unwrap();
    let gone = [("CAHIER_ROOT", "/nonexistent")];
    let missing = "Cannot read /nonexistent/cahier.toml";
    expect(&repo.cahier_env(&gone, &["check"]), 2, missing);
    let out = repo.cahier_env(&gone, &["check", "--root", root]);
    expect(&out, 0, "10 entries ok");
    // an empty variable is an absent one, and the checkout sits at the default root
    let out = repo.cahier_env(&[("CAHIER_ROOT", "")], &["check"]);
    expect(&out, 0, "10 entries ok");
}

#[test]
fn read_takes_sections_and_lines() {
    let repo = TestRepo::fixture();
    let dates =
        "## Dates\n\nDates use the form `2026-01-02`, and `updated` is never before `created`.\n";
    let section = clean(&repo.cahier(&["read", "global/notes.md#dates"]));
    assert!(
        section.contains(dates) && !section.contains("## Names"),
        "{section}"
    );
    assert!(section.contains(" More: cahier read "), "{section}");
    // a section ends at a subheading, and both outputs name the command for it
    let parent = ["read", "global/notes.md#notes-on-conventions"];
    let next = "cahier read global/notes.md#names";
    let text = clean(&repo.cahier(&parent));
    let end = format!("Subsections start next: {next}\n");
    assert!(text.ends_with(&end) && !text.contains("## Names"), "{text}");
    let json = clean(&repo.cahier(&[&parent[..], &["--json"]].concat()));
    let json: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(json["subsections"], next);
    // relative to the working directory, below the root
    let inside = repo.path().join("projects/alpha");
    let lines = ["read", "../../global/notes.md", "--lines", "19-21"];
    assert_eq!(clean(&repo.cahier_in(&inside, &lines)), section);
    let whole = clean(&repo.cahier(&["read", NOTES]));
    assert!(whole.ends_with(&repo.read(NOTES)), "{whole}");
    let out = repo.cahier(&["read", "global/notes.md#nope", "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(report["error"], "global/notes.md has no section nope");
    assert_eq!(report["outline"][1]["id"], "names");
    let old = repo.cahier(&["read", "projects/alpha/pkgs/tool/fact_two.md"]);
    expect(&old, 0, "\nStatus: superseded\n");
    expect(&repo.cahier(&["read", "/dev/null"]), 2, "outside the root");
}

#[test]
fn index_writes_the_table_only_when_the_check_passes() {
    let repo = TestRepo::fixture();
    expect(&repo.cahier(&["index"]), 0, "10 entries indexed in ");
    let table = repo.read("index.md");
    assert_eq!(clean(&repo.cahier(&["index", "-o", "-"])), table);
    let row =
        "| [Alpha](projects/alpha/readme.md) | status (active) | alpha, library | 2026-01-06 |";
    let mut alpha = table.lines().skip_while(|line| *line != "### alpha");
    assert!(alpha.any(|line| line == row), "{table}");
    let broken = repo.read(NOTES).replace("kind: preference", "kind: essay");
    repo.write(NOTES, &broken);
    expect(&repo.cahier(&["index"]), 1, "unknown kind essay");
    assert_eq!(repo.read("index.md"), table);
}

#[test]
fn graph_follows_links_both_ways() {
    let repo = TestRepo::fixture();
    let out = clean(&repo.cahier(&["graph", "projects/alpha/fact_one.md", "--depth", "2"]));
    assert_eq!(
        out,
        "\
== projects/alpha/fact_one.md  fact  2026-01-03  Retry limits
Links to 0 (->), linked from 2 (<-)
<-  projects/alpha/plans/plan_one.md  plan active  2026-01-07  The first plan
<-  projects/alpha/readme.md  status active  2026-01-06  Alpha
<-2 projects/beta/readme.md  status draft  2026-01-06  Beta  (via projects/alpha/readme.md)
<-2 projects/readme.md  reference  2026-01-03  Projects  (via projects/alpha/readme.md)
"
    );
}

// runs the command a page ends with
fn follow(repo: &TestRepo, command: &str) -> String {
    let args: Vec<&str> = command.split(' ').collect();
    assert_eq!(args[0], "cahier");
    clean(&repo.cahier(&args[1..]))
}

#[test]
fn a_long_listing_comes_in_pages() {
    let repo = TestRepo::new();
    let title = "Invented title ".repeat(4);
    for i in 0..600 {
        let text =
            format!("---\ntitle: {title}{i}\nkind: fact\nproject: alpha\ntags: [tag-{i}]\n---\n");
        repo.write(&format!("projects/alpha/fact_{i:03}.md"), &text);
    }
    let command = "cahier list -p alpha --kind fact";
    let whole = follow(&repo, &format!("{command} --all"));
    assert_eq!(whole.lines().count(), 600);
    let (mut rows, mut next) = (String::new(), Some(command.to_owned()));
    while let Some(command) = next {
        let page = follow(&repo, &command);
        assert!(page.len() < 16 * 1024 + 200, "{}", page.len());
        let (shown, end) = page.trim_end().rsplit_once('\n').unwrap();
        rows.push_str(&format!("{shown}\n"));
        next = end.split_once(" More: ").map(|(_, more)| more.to_owned());
    }
    assert_eq!(rows, whole);
}
