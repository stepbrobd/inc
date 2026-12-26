//! `graph` over the fixture wiki, and the completions

mod support;

use std::process::{Command, Output};

use serde_json::Value;
use support::TestRepo;

fn stdout(out: &Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{err}");
    assert_eq!(err, "");
    String::from_utf8(out.stdout.clone()).unwrap()
}

#[test]
fn an_entry_with_its_links() {
    let repo = TestRepo::fixture();
    let out = stdout(&repo.cahier(&["graph", "projects/alpha/fact_one.md", "--depth", "2"]));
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
    let missing = repo.cahier(&["graph", "projects/alpha/gone.md"]);
    assert_eq!(missing.status.code(), Some(2));
}

#[test]
fn a_project_with_what_it_touches() {
    let repo = TestRepo::fixture();
    let out = stdout(&repo.cahier(&["graph", "-p", "beta", "--json"]));
    let rows: Vec<Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let of = |key: &str| -> Vec<&str> { rows.iter().filter_map(|row| row[key].as_str()).collect() };
    let around = [
        "projects/alpha/readme.md",
        "projects/beta/readme.md",
        "projects/readme.md",
    ];
    assert_eq!(of("path"), around);
    // the link from the list of projects to alpha has no end in beta
    assert_eq!(of("from"), [around[1], around[2]]);
    assert_eq!(of("to"), [around[0], around[1]]);
}

#[test]
fn a_hub_comes_in_pages() {
    let repo = TestRepo::fixture();
    let front = "---\ntitle: A long invented title for a row\nkind: fact\n---\n";
    for i in 0..400 {
        let path = format!("projects/beta/fact_{i:03}.md");
        repo.write(&path, &format!("{front}[alpha](../alpha/readme.md)\n"));
    }
    let hub = ["graph", "projects/alpha/readme.md"];
    let first = stdout(&repo.cahier(&hub));
    assert!(first.len() < 16 * 1024 + 400, "{}", first.len());
    let (_, next) = first.trim_end().rsplit_once(" --offset ").unwrap();
    let rest = stdout(&repo.cahier(&[&hub[..], &["--offset", next]].concat()));
    let rows = |text: &str| text.matches("\n<-  projects/beta/fact_").count();
    assert_eq!(rows(&first) + rows(&rest), 400);
    let summary = stdout(&repo.cahier(&["graph"]));
    assert!(summary.lines().count() < 60, "{summary}");
    assert!(summary.ends_with("More: cahier graph --offset 15\n"));
}

#[test]
fn completions_need_no_wiki() {
    for shell in ["bash", "fish", "nushell", "zsh"] {
        let out = Command::new(env!("CARGO_BIN_EXE_cahier"))
            .env_clear()
            .args(["completions", shell])
            .output()
            .unwrap();
        assert!(stdout(&out).contains("completions"), "{shell}");
    }
}
