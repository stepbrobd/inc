//! `find` over a small wiki and over generated entries

mod support;

use serde_json::Value;
use support::{TestRepo, clean, stderr};

// path, title, kind, tags, status and body of each entry
const WIKI: &str = r"
ideas/gamma/readme.md | Gamma | status | gamma, research | active | # Gamma\n\nA sketch of a scheduler. Nobody works on it.
projects/alpha/client_options.md | Client options | reference | alpha, client | active | # Client options\n\nThe option `alpha.retryLimit` sets the number of attempts, and `src/main.rs`\nreads it.
projects/alpha/old_attempts.md | Old attempts | decision | alpha | superseded | # Old attempts\n\nThe walrus protocol counted attempts on the server.
projects/alpha/pkgs/tool/colors.md | Tool colors | fact | alpha, terminal | active | # Tool colors\n\nThe lantern theme is the default in a dark terminal.
projects/alpha/retry_limits.md | Retry limits | fact | alpha, client | active | # Retry limits\n\nThe client gives up after three attempts.\n\n## Backoff\n\nEach attempt waits twice as long as the one before.
projects/alpha/timeouts.md | Timeouts | fact | alpha, network | active | # Timeouts\n\nA request that times out counts as a retry. The server sets a limit of its own\non open connections.
projects/beta/lamps.md | Lamp manual | howto | beta, hardware | active | Every lantern has a number.\n\n# Lighting\n\nTurn the lantern on.
projects/beta/queue.md | Queue order | decision | beta, queue | active | # Queue order\n\nA job that fails goes to the end, whatever the retry limit says.
";

fn fixture() -> TestRepo {
    let repo = TestRepo::new();
    for line in WIKI.trim().lines() {
        let line = line.replace("\\n", "\n");
        let [path, title, kind, tags, status, body] = line.split(" | ").collect::<Vec<_>>()[..]
        else {
            panic!("{line}");
        };
        let front = format!("title: {title}\nkind: {kind}\ntags: [{tags}]\nstatus: {status}");
        repo.write(path, &format!("---\n{front}\n---\n\n{body}\n"));
    }
    repo
}

fn find(repo: &TestRepo, args: &[&str]) -> Value {
    let out = repo.cahier(&[&["find", "--json"], args].concat());
    serde_json::from_str(&clean(&out)).unwrap()
}

fn paths(found: &Value) -> Vec<&str> {
    let hits = found["hits"].as_array().unwrap();
    hits.iter()
        .map(|hit| hit["path"].as_str().unwrap())
        .collect()
}

fn entry(title: &str, body: &str) -> String {
    format!(
        "---\ntitle: {title}\nkind: fact\nproject: alpha\ntags: [alpha]\nupdated: 2026-01-02\n---\n\n{body}\n"
    )
}

#[test]
fn identifiers_paths_and_phrases() {
    let repo = fixture();
    let options = "projects/alpha/client_options.md";
    for query in [
        "alpha.retryLimit",
        "retryLimit",
        r"alpha\.retryLimit",
        "src/main.rs:12",
        options,
    ] {
        assert_eq!(paths(&find(&repo, &[query]))[0], options, "{query}");
    }
    // the parts of a name find an entry that holds them apart
    let timeouts = "projects/alpha/timeouts.md";
    assert!(paths(&find(&repo, &["retryLimit"])).contains(&timeouts));
    assert!(!paths(&find(&repo, &["\"retry limit\""])).contains(&timeouts));
    let want = find(&repo, &["retry limit"]);
    for query in [
        "retry|limit",
        r"\bretry\b.*limit$",
        "what is the retry limit",
    ] {
        assert_eq!(find(&repo, &[query]), want, "{query}");
    }
}

#[test]
fn filters() {
    let repo = fixture();
    for (args, want) in [
        (
            &["retry", "-p", "beta"][..],
            &["projects/beta/queue.md"][..],
        ),
        (
            &["retry", "--kind", "reference"],
            &["projects/alpha/client_options.md"],
        ),
        (&["retry", "--tag", "client", "--tag", "queue"], &[]),
        (&["walrus"], &[]),
        (
            &["walrus", "--status", "any"],
            &["projects/alpha/old_attempts.md"],
        ),
        // an entry named by its path is searched whatever its status
        (
            &["walrus", "--in", "projects/alpha/old_attempts.md"],
            &["projects/alpha/old_attempts.md"],
        ),
        (
            &["lantern", "--in", "projects/alpha"],
            &["projects/alpha/pkgs/tool/colors.md"],
        ),
    ] {
        assert_eq!(paths(&find(&repo, args)), want, "{args:?}");
    }
}

#[test]
fn pages_cover_every_entry_once() {
    let repo = TestRepo::new();
    let long = "very ".repeat(120);
    for i in 0..12 {
        let text = entry(
            &format!("Walrus {i} {long}"),
            &format!("# {long}\n\nA walrus."),
        );
        repo.write(&format!("projects/alpha/walrus_{i:02}.md"), &text);
    }
    let mut all: Vec<String> = Vec::new();
    while all.len() < 12 {
        let offset = all.len().to_string();
        let args = ["walrus", "--offset", &offset];
        let out = clean(&repo.cahier(&[&["find"][..], &args].concat()));
        assert!(out.len() <= 6144, "{}", out.len());
        let heads = out.lines().filter(|line| line.starts_with("projects/"));
        let heads: Vec<&str> = heads.map(|line| line.split(':').next().unwrap()).collect();
        // the JSON output is the same page
        let found = find(&repo, &args);
        assert_eq!(paths(&found), heads);
        all.extend(heads.into_iter().map(str::to_owned));
        let next = (all.len() < 12).then_some(all.len());
        assert_eq!(found["next_offset"], serde_json::json!(next));
        let more = format!(" of 12 entries. More: --offset {}\n", all.len());
        assert_eq!(out.contains(&more), all.len() < 12, "{out}");
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 12);
}

#[test]
fn a_snippet_starts_after_a_wide_space() {
    let repo = TestRepo::new();
    let body = format!("{}b\u{2003}walrus", "a ".repeat(99));
    repo.write("projects/alpha/wide.md", &entry("Wide", &body));
    let found = find(&repo, &["walrus"]);
    assert_eq!(found["hits"][0]["sections"][0]["snippet"], "...walrus");
}

#[test]
fn find_syntax_characters() {
    let repo = fixture();
    let read =
        r#"a:b|"unbalanced|(xy|ab -y|^20|NOT|a AND|/usr/lib/|xy\|retry^|title:|a..b|[ab-|C++"#;
    for query in read.split('|') {
        let out = clean(&repo.cahier(&["find", query]));
        assert!(!out.is_empty(), "{query}");
    }
    for query in [
        "*", "^2", "(x", "[", "\\", "{", "\"\"", "", "?", "+", "~2", "x|y",
    ] {
        let out = repo.cahier(&["find", query]);
        assert_eq!(out.status.code(), Some(2), "{query}");
        assert_eq!(out.stdout, b"", "{query}");
        let err = stderr(&out);
        assert!(err.starts_with("No searchable word in "), "{err}");
    }
    clean(&repo.cahier(&["find", "--", "-yes"]));
    let out = repo.cahier(&["find", "-y"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("-- -y"));
}

// every command the output prints reads what it says, from any directory and in each shell
#[test]
fn find_more_commands_run() {
    let repo = TestRepo::new();
    let long = "The walrus sleeps on the ice.\n\n".repeat(600);
    repo.write(
        "projects/alpha/long.md",
        &entry(
            "Long",
            &format!("# Long\n\n{long}# Short and `b.c`\n\nA heron."),
        ),
    );
    let bare = entry("Pelican", "");
    repo.write("projects/alpha/bare.md", bare.trim_end());
    let more = |query: &str| {
        let found = find(&repo, &[query]);
        found["hits"][0]["sections"][0]["more"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    for (query, word) in [
        ("heron", "heron"),
        ("pelican", "Pelican"),
        ("walrus", "walrus"),
    ] {
        let args = more(query);
        let args: Vec<&str> = args.split(' ').skip(1).collect();
        let out = clean(&repo.cahier(&args));
        assert!(out.contains(word), "{out}");
        assert!(out.len() < 13_000, "{}", out.len());
    }
}

#[test]
fn find_expands_words_without_a_match() {
    let repo = fixture();
    let hash = "3f9a".repeat(16);
    repo.write(
        "projects/alpha/hash.md",
        &entry("Pin", &format!("The hash is {hash}, of sha256.")),
    );
    assert_eq!(paths(&find(&repo, &[&hash])), ["projects/alpha/hash.md"]);
    let hashed = format!("3f9a3f9a3 (searched {hash})");
    for (query, path, told) in [
        ("3f9a3f9a3", "projects/alpha/hash.md", hashed.as_str()),
        (
            "alpha.retryLi",
            "projects/alpha/client_options.md",
            "alpha.retryLi (searched alpha.retrylimit)",
        ),
        // a word that is found does not hide one that is not
        (
            "lantern shceduler",
            "ideas/gamma/readme.md",
            "shceduler (searched schedul)",
        ),
        (
            "lantern zzyzx",
            "projects/beta/lamps.md",
            "zzyzx (nothing close)",
        ),
        // a digit in a version is no typo
        (
            "lantern sha257",
            "projects/beta/lamps.md",
            "sha257 (nothing close)",
        ),
    ] {
        let out = clean(&repo.cahier(&["find", query]));
        assert!(
            out.starts_with(&format!("Not found exactly: {told}\n")),
            "{query}: {out}"
        );
        assert!(out.contains(&format!("\n{path}:")), "{query}: {out}");
    }
    let many: Vec<String> = (0..500).map(|i| format!("zzyzx{i}")).collect();
    let out = clean(&repo.cahier(&["find", "lantern", &many.join(" ")]));
    assert!(out.len() <= 6144, "{}", out.len());
}

#[test]
fn unknown_filters_are_usage_errors() {
    let repo = fixture();
    for (flag, value, want) in [
        (
            "-p",
            "alpah",
            "Unknown project or idea alpah, close: alpha\n",
        ),
        (
            "--tag",
            "hardwere",
            "Unknown tag hardwere, close: hardware\n",
        ),
        ("--kind", "facts", "Unknown kind facts, one of: profile, "),
        ("--status", "old", "Unknown status old, one of: any, none, "),
    ] {
        for command in [&["find", "lantern"][..], &["list"]] {
            let out = repo.cahier(&[command, &[flag, value]].concat());
            assert_eq!(out.status.code(), Some(2), "{command:?} {value}");
            assert!(stderr(&out).starts_with(want), "{}", stderr(&out));
        }
    }
    let list = clean(&repo.cahier(&["list", "--tag", "Hardware"]));
    assert!(list.starts_with("projects/beta/lamps.md  "), "{list}");
    assert_eq!(clean(&repo.cahier(&["tags", "Hard"])), "1  hardware\n");
    let found = find(&repo, &["lantern", "--tag", "Hardware"]);
    assert_eq!(paths(&found), ["projects/beta/lamps.md"]);
}

#[test]
fn find_counts_hidden_entries() {
    let repo = fixture();
    let note = "1 stale or superseded entries also match: --status any\n";
    let only = |word: &str| format!("Only in stale or superseded entries: {word} (--status any)\n");
    let out = clean(&repo.cahier(&["find", "protocol"]));
    assert_eq!(out, format!("{}No matches.\n{note}", only("protocol")));
    let out = clean(&repo.cahier(&["find", "attempts"]));
    assert!(out.ends_with(note) && !out.contains("Only in"), "{out}");
    // the words may be in different sections, here the title and the body
    let found = find(&repo, &["attempts protocol"]);
    assert_eq!(found["hidden_entries"], 1);
    assert_eq!(found["only_hidden"][0], "protocol");
    // an entry that lacks one of the words does not count
    let out = clean(&repo.cahier(&["find", "lantern protocol"]));
    assert!(out.starts_with(&only("protocol")), "{out}");
    assert!(!out.contains("also match"), "{out}");
    let out = clean(&repo.cahier(&["find", "attempts lantern zzyzx"]));
    assert!(!out.contains("superseded"), "{out}");
    for args in [["lantern", "--in", "."], ["attempts", "--status", "any"]] {
        let out = clean(&repo.cahier(&[&["find"][..], &args].concat()));
        assert!(!out.contains("superseded entries"), "{out}");
    }
}

#[test]
fn find_tells_words_outside_the_filters() {
    let repo = fixture();
    repo.write(
        "projects/beta/animal.md",
        &entry("Animal", "A quokka.").replace("alpha", "beta"),
    );
    for filter in [
        ["-p", "alpha"],
        ["--tag", "client"],
        ["--in", "projects/alpha"],
    ] {
        let out = clean(&repo.cahier(&["find", "quokka", filter[0], filter[1]]));
        assert_eq!(
            out, "Only outside the filters: quokka\nNo matches.\n",
            "{filter:?}"
        );
    }
    // a word that nothing holds is still not found
    let out = clean(&repo.cahier(&["find", "zzyzx", "-p", "alpha"]));
    assert!(out.starts_with("Not found exactly: zzyzx"), "{out}");
}
