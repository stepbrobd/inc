//! `context` run from inside checkouts of a project, which trycmd cannot create

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use support::TestRepo;

const BUDGET: usize = 8192;

// the digest of alpha's card, which every output for alpha starts with
const ALPHA_CARD: &str = "\
Sync: automatic sync is off, fetched never, nothing to compare with origin/master

== projects/alpha/readme.md  Alpha  [status active, 329 B, 21 lines]
A library that parses configuration files.
alpha  lines 12-16  54 B
  layout  lines 17-21  123 B
More: cahier read projects/alpha/readme.md#id or cahier read projects/alpha/readme.md --lines A-B or cahier read projects/alpha/readme.md --full
";

const TOOL_CARD: &str = "
== projects/alpha/pkgs/tool/readme.md  The tool component  [status active, 273 B, 17 lines]
A command line front end of alpha, built from `pkgs/tool`.
the-tool-component  lines 12-17  111 B
More: cahier read projects/alpha/pkgs/tool/readme.md#id or cahier read projects/alpha/pkgs/tool/readme.md --lines A-B or cahier read projects/alpha/pkgs/tool/readme.md --full
";

const ALPHA_REST: &str = "
Components:
projects/alpha/pkgs/tool/readme.md  The tool component

Entries: 1 fact, 2 status, 1 plan
Recently updated:
projects/alpha/plans/plan_one.md  plan active  2026-01-07  The first plan
projects/alpha/fact_one.md  fact  2026-01-03  Retry limits

Global:
global/notes.md  Notes on conventions
";

fn alpha_tool() -> String {
    [ALPHA_CARD, TOOL_CARD, ALPHA_REST].concat()
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

// a git repository next to the wiki, named `name`, with the directory `sub` inside it
fn checkout(repo: &TestRepo, name: &str, sub: &str) -> PathBuf {
    let dir = repo.path().parent().unwrap().join(name);
    repo.git(&["init", "-q", dir.to_str().unwrap()]);
    fs::create_dir_all(dir.join(sub)).unwrap();
    dir
}

// a worktree named `name` of a new checkout `alpha`, with the directory `pkgs/tool` inside it
fn linked(repo: &TestRepo, name: &str) -> PathBuf {
    let alpha = checkout(repo, "alpha", "");
    let alpha = alpha.to_str().unwrap();
    repo.git(&[
        "-C",
        alpha,
        "-c",
        "user.name=Test Author",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "init",
    ]);
    let dir = repo.path().parent().unwrap().join(name);
    repo.git(&["-C", alpha, "worktree", "add", "-q", dir.to_str().unwrap()]);
    fs::create_dir_all(dir.join("pkgs/tool")).unwrap();
    dir
}

fn context_in(repo: &TestRepo, dir: &Path, args: &[&str]) -> String {
    let out = repo.cahier_in(dir, args);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    assert_eq!(stderr(&out), "");
    stdout(&out)
}

#[test]
fn context_component_from_cwd() {
    let repo = TestRepo::fixture();
    let alpha = checkout(&repo, "alpha", "pkgs/tool/src");
    assert_eq!(
        context_in(&repo, &alpha.join("pkgs/tool"), &["context"]),
        alpha_tool()
    );
    // the longest prefix with a card wins, and a deeper directory without one keeps it
    assert_eq!(
        context_in(&repo, &alpha.join("pkgs/tool/src"), &["context"]),
        alpha_tool()
    );
    // the argument names the project and the working directory still picks the component
    assert_eq!(
        context_in(&repo, &alpha.join("pkgs/tool"), &["context", "alpha"]),
        alpha_tool()
    );
}

#[test]
fn context_linked_worktree_uses_the_main_name() {
    let repo = TestRepo::fixture();
    let work = linked(&repo, "alpha-work");
    assert_eq!(
        context_in(&repo, &work.join("pkgs/tool"), &["context"]),
        alpha_tool()
    );
}

#[test]
fn context_worktree_named_after_another_project() {
    // the main worktree's name wins over the worktree's own, which names beta's card
    let repo = TestRepo::fixture();
    let work = linked(&repo, "beta");
    assert_eq!(
        context_in(&repo, &work.join("pkgs/tool"), &["context"]),
        alpha_tool()
    );
}

#[test]
fn context_outside_checkout() {
    let repo = TestRepo::fixture();
    let want = "\
Sync: automatic sync is off, fetched never, nothing to compare with origin/master

No project card for this directory

Global:
global/notes.md  Notes on conventions
";
    // the directory above the wiki is no checkout
    let outside = repo.path().parent().unwrap();
    assert_eq!(context_in(&repo, outside, &["context"]), want);
    // a checkout without a card is treated the same
    let delta = checkout(&repo, "delta", "src");
    assert_eq!(context_in(&repo, &delta.join("src"), &["context"]), want);
}

const FM: &str = "---\ntitle: {title}\nkind: {kind}\nproject: {project}\ntags: [x]\nauthors:\n  - Test Author\ncreated: {created}\nupdated: {updated}\nstatus: active\n---\n";

fn dated(title: &str, kind: &str, project: &str, created: &str, updated: &str) -> String {
    FM.replace("{title}", title)
        .replace("{kind}", kind)
        .replace("{project}", project)
        .replace("{created}", created)
        .replace("{updated}", updated)
        + "\nText.\n"
}

fn entry(title: &str, kind: &str, project: &str, updated: &str, body: &str) -> String {
    dated(title, kind, project, "2026-01-01", updated).replace("\nText.\n", body)
}

#[test]
fn context_lists_preferences() {
    let repo = TestRepo::fixture();
    let write = |path: &str, title, kind, project, created, updated| {
        repo.write(path, &dated(title, kind, project, created, updated));
    };
    write(
        "projects/alpha/style.md",
        "Style of alpha",
        "preference",
        "alpha",
        "2026-01-09",
        "2026-01-09",
    );
    write(
        "global/a_first.md",
        "A first fact",
        "fact",
        "null",
        "2026-01-01",
        "2026-01-01",
    );
    // a tie on updated goes to the one created later, then to path order
    write(
        "projects/alpha/fact_late.md",
        "Created late",
        "fact",
        "alpha",
        "2026-01-06",
        "2026-01-07",
    );
    write(
        "projects/alpha/fact_early.md",
        "Created early",
        "fact",
        "alpha",
        "2026-01-04",
        "2026-01-07",
    );
    let want = [
        ALPHA_CARD,
        "
Components:
projects/alpha/pkgs/tool/readme.md  The tool component

Preferences:
projects/alpha/style.md  Style of alpha

Entries: 1 preference, 3 fact, 2 status, 1 plan
Recently updated:
projects/alpha/fact_late.md  fact active  2026-01-07  Created late
projects/alpha/fact_early.md  fact active  2026-01-07  Created early
projects/alpha/plans/plan_one.md  plan active  2026-01-07  The first plan
projects/alpha/fact_one.md  fact  2026-01-03  Retry limits

Global:
global/notes.md  Notes on conventions
global/a_first.md  A first fact
",
    ]
    .concat();
    assert_eq!(context_in(&repo, repo.path(), &["context", "alpha"]), want);
}

// a card of `headings` sections after a first paragraph of `paragraph` bytes
fn card(title: &str, paragraph: usize, headings: usize) -> String {
    let mut body = format!("\n# {title}\n\n{}\n", "word ".repeat(paragraph / 5));
    for i in 0..headings {
        body.push_str(&format!("\n## Heading {i}\n\nText of section {i}.\n"));
    }
    entry(title, "status", "alpha", "2026-02-01", &body)
}

#[test]
fn context_stays_within_budget() {
    let repo = TestRepo::new();
    repo.write("projects/alpha/readme.md", &card("Alpha", 5000, 300));
    repo.write(
        "projects/alpha/pkgs/tool/readme.md",
        &card("Tool", 5000, 300),
    );
    for i in 0..60 {
        repo.write(
            &format!("projects/alpha/part{i:02}/readme.md"),
            &card(&format!("Part {i:02}"), 10, 0),
        );
    }
    for i in 0..30 {
        repo.write(
            &format!("projects/alpha/pref_{i:02}.md"),
            &entry(
                &format!("Preference of alpha {i:02}"),
                "preference",
                "alpha",
                "2026-03-01",
                "\nText.\n",
            ),
        );
    }
    for i in 0..40 {
        let updated = format!("2026-01-{:02}", i % 28 + 1);
        repo.write(
            &format!("projects/alpha/fact_{i:02}.md"),
            &entry(
                &format!("Fact {i:02}"),
                "fact",
                "alpha",
                &updated,
                "\nText.\n",
            ),
        );
    }
    for i in 0..200 {
        repo.write(
            &format!("global/pref_{i:03}.md"),
            &entry(
                &format!("Preference {i:03} {}", "of some length ".repeat(5)),
                "preference",
                "null",
                "2026-01-01",
                "\nText.\n",
            ),
        );
    }
    // global entries of other kinds sort after the preferences, so a cut takes them first
    for i in 0..20 {
        repo.write(
            &format!("global/a_fact_{i:02}.md"),
            &entry(
                &format!("Fact {i:02}"),
                "fact",
                "null",
                "2026-01-01",
                "\nText.\n",
            ),
        );
    }
    let alpha = checkout(&repo, "alpha", "pkgs/tool");
    let text = context_in(&repo, &alpha.join("pkgs/tool"), &["context"]);
    assert!(text.len() <= BUDGET, "{} bytes:\n{text}", text.len());
    for part in [
        "Sync: automatic sync is off, fetched never, nothing to compare with origin/master\n",
        "== projects/alpha/readme.md  Alpha  [status active, ",
        "== projects/alpha/pkgs/tool/readme.md  Tool  [status active, ",
        "\nComponents:\n",
        "\nPreferences:\n",
        "\nEntries: 30 preference, 40 fact, 62 status\n",
        "\nRecently updated:\n",
        "\nGlobal:\n",
    ] {
        assert!(text.contains(part), "{part:?} missing:\n{text}");
    }
    // each cut part keeps its start and names the command that shows the rest
    for kept in [
        "\n  heading-0  lines ",
        "\nprojects/alpha/part00/readme.md  Part 00\n",
        "\nprojects/alpha/pref_00.md  Preference of alpha 00\n",
        "\nprojects/alpha/fact_27.md  fact active  2026-01-28  Fact 27\n",
        "\nglobal/pref_000.md  Preference 000 ",
    ] {
        assert!(text.contains(kept), "{kept:?} missing:\n{text}");
    }
    for cut in [
        "more headings from line ",
        "\nMore: cahier read projects/alpha/readme.md#id or cahier read projects/alpha/readme.md --lines A-B or cahier read projects/alpha/readme.md --full\n",
        "\nMore: cahier read projects/alpha/pkgs/tool/readme.md#id or cahier read projects/alpha/pkgs/tool/readme.md --lines A-B or cahier read projects/alpha/pkgs/tool/readme.md --full\n",
        "more cards: cahier list -p alpha --all | grep '/readme.md '\n",
        "more preferences: cahier list -p alpha --kind preference\n",
        "more entries, --kind or --since narrows them: cahier list -p alpha\n",
        "more entries: cahier list --all | grep '^global/'\n",
    ] {
        assert!(text.contains(cut), "{cut:?} missing:\n{text}");
    }
    for gone in [
        "heading-299",
        "pref_199",
        "global/a_fact_",
        "Preference of alpha 29",
    ] {
        assert!(!text.contains(gone), "{gone:?} present:\n{text}");
    }
    // the preferences are not repeated among the recent entries
    let recent = text.split("\nRecently updated:\n").nth(1).unwrap();
    let recent = recent.split("\n\n").next().unwrap();
    assert!(!recent.contains("preference"), "{recent}");
    // the first paragraph is cut and says so
    assert!(text.contains(" ...\n"), "{text}");

    let json = context_in(&repo, &alpha.join("pkgs/tool"), &["context", "--json"]);
    assert!(json.len() <= BUDGET, "{} bytes:\n{json}", json.len());
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert!(value["global"]["dropped"].as_u64().unwrap() > 0, "{json}");
    assert!(
        value["project"]["preferences"]["dropped"].as_u64().unwrap() > 0,
        "{json}"
    );
    assert_eq!(value["project"]["name"], "alpha");
}
