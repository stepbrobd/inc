//! `context` run from inside checkouts of a project

mod support;

use std::fs;
use std::path::{Path, PathBuf};

use support::{TestRepo, stderr, stdout};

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

// a git repository next to the wiki, named `name`, with the directory `sub` inside it
fn checkout(repo: &TestRepo, name: &str, sub: &str) -> PathBuf {
    let dir = repo.path().parent().unwrap().join(name);
    repo.git(&["init", "-q", dir.to_str().unwrap()]);
    fs::create_dir_all(dir.join(sub)).unwrap();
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
    let outside = context_in(&repo, repo.path().parent().unwrap(), &["context"]);
    assert!(
        outside.contains("\nNo project card for this directory\n"),
        "{outside}"
    );
    // in a linked worktree the name of the main one counts, and its own names the card of beta
    let tree = repo.git(&["-C", alpha.to_str().unwrap(), "mktree"]);
    let beta = repo.path().with_file_name("beta");
    let git = [
        "-C",
        alpha.to_str().unwrap(),
        "-c",
        "user.name=a",
        "-c",
        "user.email=a",
    ];
    let first = [&git[..], &["commit-tree", tree.trim_end(), "-m", "init"]].concat();
    let first = repo.git(&first);
    let add = [
        "worktree",
        "add",
        "-q",
        beta.to_str().unwrap(),
        first.trim_end(),
    ];
    repo.git(&[&git[..], &add].concat());
    fs::create_dir_all(beta.join("pkgs/tool")).unwrap();
    let text = context_in(&repo, &beta.join("pkgs/tool"), &["context"]);
    assert_eq!(text, alpha_tool());
    // the argument names the project and the working directory still picks the component
    assert_eq!(
        context_in(&repo, &alpha.join("pkgs/tool"), &["context", "alpha"]),
        alpha_tool()
    );
}

#[test]
fn context_stays_within_budget() {
    let repo = TestRepo::new();
    let entry = |path: &str, kind: &str, project: &str, body: &str| {
        let text = format!(
            "---\ntitle: A title of some length for {path}\nkind: {kind}\nproject: {project}\ntags: [x]\nupdated: 2026-01-02\n---\n\n{body}\n"
        );
        repo.write(path, &text);
    };
    let headings: String = (0..300)
        .map(|i| format!("\n## Heading {i}\n\nText.\n"))
        .collect();
    let card = format!("# Card\n\n{}\n{headings}", "word ".repeat(1000));
    for path in [
        "projects/alpha/readme.md",
        "projects/alpha/pkgs/tool/readme.md",
    ] {
        entry(path, "status", "alpha", &card);
    }
    for i in 0..60 {
        entry(
            &format!("projects/alpha/part{i:02}/readme.md"),
            "status",
            "alpha",
            "Text.",
        );
        entry(
            &format!("projects/alpha/pref_{i:02}.md"),
            "preference",
            "alpha",
            "Text.",
        );
        entry(
            &format!("projects/alpha/fact_{i:02}.md"),
            "fact",
            "alpha",
            "Text.",
        );
        entry(
            &format!("global/pref_{i:02}.md"),
            "preference",
            "null",
            "Text.",
        );
        // sorts after the preferences, so a cut takes it first
        entry(&format!("global/a_fact_{i:02}.md"), "fact", "null", "Text.");
    }
    let tool = checkout(&repo, "alpha", "pkgs/tool").join("pkgs/tool");
    let text = context_in(&repo, &tool, &["context"]);
    assert!(text.len() <= BUDGET, "{} bytes:\n{text}", text.len());
    // each part keeps its start, and a cut one names the command that shows the rest
    for part in [
        "== projects/alpha/readme.md  ",
        "== projects/alpha/pkgs/tool/readme.md  ",
        "\n  heading-0  lines ",
        "more headings from line ",
        "\nprojects/alpha/part00/readme.md  ",
        "more cards: cahier list -p alpha --all | grep '/readme.md '\n",
        "\nprojects/alpha/pref_00.md  ",
        "more preferences: cahier list -p alpha --kind preference\n",
        "\nEntries: 60 preference, 60 fact, 62 status\n",
        "\nglobal/pref_00.md  ",
        "more entries: cahier list --all | grep '^global/'\n",
    ] {
        assert!(text.contains(part), "{part:?} missing:\n{text}");
    }
    assert!(!text.contains("global/a_fact_"), "{text}");
    let json = context_in(&repo, &tool, &["context", "--json"]);
    assert!(json.len() <= BUDGET, "{} bytes:\n{json}", json.len());
}
