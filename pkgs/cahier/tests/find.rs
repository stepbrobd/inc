//! `find` over the search fixture and over generated entries

mod support;

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use support::TestRepo;

fn fixture() -> TestRepo {
    let repo = TestRepo::new();
    support::copy_fixture("search", &repo);
    repo
}

fn stdout(out: &Output) -> String {
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(0), "{err}");
    assert_eq!(err, "");
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn find(repo: &TestRepo, args: &[&str]) -> Value {
    let out = repo.cahier(&[&["find", "--json"], args].concat());
    serde_json::from_str(&stdout(&out)).unwrap()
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
fn find_identifier_whole() {
    let repo = fixture();
    for query in ["alpha.retryLimit", "retryLimit", r"alpha\.retryLimit"] {
        let found = find(&repo, &[query]);
        let paths = paths(&found);
        assert_eq!(paths[0], "projects/alpha/client_options.md", "{query}");
        // the parts find an entry that holds them apart, below the whole
        assert!(paths.contains(&"projects/alpha/timeouts.md"), "{query}");
    }
    // a line number after a path leaves the path to be found
    let found = find(&repo, &["src/main.rs:12"]);
    assert_eq!(paths(&found), ["projects/alpha/client_options.md"]);
}

#[test]
fn find_filters() {
    let repo = fixture();
    let retry = |args: &[&str]| {
        let found = find(&repo, &[&["retry limit attempts"], args].concat());
        let mut paths: Vec<String> = paths(&found).into_iter().map(str::to_owned).collect();
        paths.sort();
        paths
    };
    assert_eq!(retry(&["-p", "beta"]), ["projects/beta/queue.md"]);
    assert_eq!(
        retry(&["--kind", "reference"]),
        ["projects/alpha/client_options.md"]
    );
    assert_eq!(
        retry(&["--tag", "client"]),
        [
            "projects/alpha/client_options.md",
            "projects/alpha/retry_limits.md"
        ]
    );
    assert_eq!(retry(&["--tag", "client", "--tag", "queue"]), [""; 0]);
    assert_eq!(
        retry(&["--status", "superseded"]),
        ["projects/alpha/old_attempts.md"]
    );
}

#[test]
fn find_quoted_text_is_a_phrase() {
    let repo = fixture();
    let found = find(&repo, &["\"retry limit\""]);
    assert!(!paths(&found).contains(&"projects/alpha/timeouts.md"));
    assert!(paths(&found).contains(&"projects/beta/queue.md"));
}

#[test]
fn find_alternation() {
    let repo = fixture();
    let want = find(&repo, &["retry limit"]);
    assert!(paths(&want).len() > 1);
    for query in [
        "retry|limit",
        r"retry\|limit",
        r"(retry|limit)",
        r"\bretry\b.*limit$",
    ] {
        assert_eq!(find(&repo, &[query]), want, "{query}");
    }
}

#[test]
fn find_in_directory() {
    let repo = fixture();
    let dir = repo.path().join("projects/alpha");
    let in_tool = ["projects/alpha/pkgs/tool/colors.md"];
    let found = find(&repo, &["lantern", "--in", "projects/alpha"]);
    assert_eq!(paths(&found), in_tool);
    // from the caller's directory, where the root does not hold the path
    let out = repo.cahier_in(&dir, &["find", "--json", "lantern", "--in", "pkgs"]);
    let found: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(paths(&found), in_tool);
    let found = find(&repo, &["lantern", "--in", "."]);
    assert_eq!(paths(&found).len(), 2);
}

#[test]
fn find_in_a_path_without_entries() {
    let repo = fixture();
    repo.write("index.md", "lantern\n");
    fs::create_dir(repo.path().join("empty")).unwrap();
    for (path, msg) in [
        ("index.md", "index.md is not an entry\n"),
        ("empty", "empty holds no entry\n"),
        ("..", ".. is outside the root\n"),
    ] {
        let out = repo.cahier(&["find", "lantern", "--in", path]);
        assert_eq!(out.status.code(), Some(2), "{path}");
        assert_eq!(String::from_utf8_lossy(&out.stderr), msg);
    }
}

// an entry named by its path is searched whatever its status
#[test]
fn find_in_a_superseded_entry() {
    let repo = fixture();
    let path = "projects/alpha/old_attempts.md";
    assert_eq!(paths(&find(&repo, &["walrus", "--in", path])), [path]);
}

#[test]
fn find_respects_byte_budget() {
    let repo = TestRepo::new();
    for i in 0..40 {
        let part = "The walrus sleeps on the ice near the lighthouse all day long. ".repeat(6);
        repo.write(
            &format!("projects/alpha/walrus_{i:02}.md"),
            &entry(
                &format!("Walrus {i}"),
                &format!("# One\n\n{part}\n\n# Two\n\n{part}"),
            ),
        );
    }
    let out = stdout(&repo.cahier(&["find", "walrus"]));
    assert!(out.len() <= 6144, "{}", out.len());
    assert!(
        out.contains("\n8 of 40 entries. More: --offset 8\n"),
        "{out}"
    );
    let last = stdout(&repo.cahier(&["find", "walrus", "--offset", "32"]));
    assert!(last.contains("\n8 of 40 entries.\n"), "{last}");
    // the pages cover every entry once
    let mut all = Vec::new();
    for offset in (0..40).step_by(8) {
        let found = find(&repo, &["walrus", "--offset", &offset.to_string()]);
        all.extend(paths(&found).into_iter().map(str::to_owned));
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 40);
    let out = stdout(&repo.cahier(&["find", "walrus", "--offset", "40"]));
    assert_eq!(out, "--offset 40 is past the end, there are 40 entries.\n");
}

#[test]
fn find_in_a_large_entry_is_cut_by_bytes() {
    let repo = TestRepo::new();
    let part = "The walrus sleeps on the ice near the lighthouse all day long. ".repeat(6);
    let body: String = (0..60)
        .map(|i| format!("# Day {i}\n\n{part}\n\n"))
        .collect();
    let path = "projects/alpha/days.md";
    repo.write(path, &entry("Days", &body));
    let out = stdout(&repo.cahier(&["find", "walrus", "--in", path]));
    assert!((5000..=6144).contains(&out.len()), "{}", out.len());
    let shown = out.matches("  more: ").count();
    let footer = format!(
        "\n{shown} of 60 sections. More: --offset {shown}\nWhole entry: cahier read {path} --full\n"
    );
    assert!(out.ends_with(&footer), "{out}");
    // the pages cover every section once
    let mut all = Vec::new();
    while all.len() < 60 {
        let offset = all.len().to_string();
        let out = stdout(&repo.cahier(&["find", "walrus", "--in", path, "--offset", &offset]));
        assert!(out.len() <= 6144, "{}", out.len());
        let before = all.len();
        all.extend(
            out.lines()
                .filter(|line| line.starts_with("  more: "))
                .map(str::to_owned),
        );
        assert!(all.len() > before, "{out}");
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 60);
    let out = stdout(&repo.cahier(&["find", "walrus", "--in", path, "--offset", "60"]));
    assert_eq!(out, "--offset 60 is past the end, there are 60 sections.\n");
}

#[test]
fn find_syntax_characters() {
    let repo = fixture();
    for query in [
        "a:b",
        "\"unbalanced",
        "(xy",
        "ab -y",
        "^20",
        "NOT",
        "a AND",
        "/usr/lib/",
        "xy\\",
        "retry^",
        "title:",
        "a..b",
        "[ab-",
        "C++",
        "\u{e9}t\u{e9}|x",
    ] {
        let out = repo.cahier(&["find", query]);
        assert_eq!(out.status.code(), Some(0), "{query}");
        assert_eq!(out.stderr, b"", "{query}");
        assert!(!out.stdout.is_empty(), "{query}");
    }
    for query in [
        "*", "^2", "(x", "[", "\\", "{", "\"\"", "", "?", "+", "~2", "x|y",
    ] {
        let out = repo.cahier(&["find", query]);
        assert_eq!(out.status.code(), Some(2), "{query}");
        assert_eq!(out.stdout, b"", "{query}");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.starts_with("No searchable word in "), "{err}");
    }
    stdout(&repo.cahier(&["find", "--", "-yes"]));
    let out = repo.cahier(&["find", "-y"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("-- -y"));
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
    assert_eq!(
        more("heron"),
        "cahier read projects/alpha/long.md#short-and-bc"
    );
    assert_eq!(more("pelican"), "cahier read projects/alpha/bare.md");
    let lines = more("walrus");
    assert!(
        lines.starts_with("cahier read projects/alpha/long.md --lines "),
        "{lines}"
    );
    for (query, word) in [
        ("heron", "heron"),
        ("pelican", "Pelican"),
        ("walrus", "walrus"),
    ] {
        let args = more(query);
        let args: Vec<&str> = args.split(' ').skip(1).collect();
        let out = stdout(&repo.cahier(&args));
        assert!(out.contains(word), "{out}");
        assert!(out.len() < 13_000, "{}", out.len());
    }
}

#[test]
fn find_snippets_are_plain_lines() {
    let repo = TestRepo::new();
    let filler = "some.dotted-word and <b>more</b> of it\n".repeat(20);
    repo.write(
        "projects/alpha/a.md",
        &entry(
            "A",
            &format!("# A\n\n{filler}The pelican & the heron.\n{filler}"),
        ),
    );
    let found = find(&repo, &["pelican"]);
    let section = &found["hits"][0]["sections"][0];
    let snippet = section["snippet"].as_str().unwrap();
    assert!(snippet.contains("The pelican & the heron."), "{snippet}");
    assert!(!snippet.contains('\n') && !snippet.contains("&amp;"));
    assert!((200..400).contains(&snippet.len()), "{snippet}");
    let inner = snippet
        .strip_prefix("...")
        .unwrap()
        .strip_suffix("...")
        .unwrap();
    let words: Vec<&str> = filler.split_whitespace().collect();
    for end in [inner.split(' ').next(), inner.split(' ').next_back()] {
        assert!(words.contains(&end.unwrap()), "{snippet}");
    }
    // the line of the match, not that of the section
    assert_eq!(section["line"], 31);
}

#[test]
fn find_names_the_way_out_of_an_unwritable_cache() {
    let repo = fixture();
    let out = Command::new(env!("CARGO_BIN_EXE_cahier"))
        .env_clear()
        .env("XDG_CACHE_HOME", Path::new("/dev/null"))
        .args(["find", "retry", "--root"])
        .arg(repo.path())
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(
        err.contains("set XDG_CACHE_HOME to a writable directory"),
        "{err}"
    );
}

#[test]
fn find_cuts_in_the_middle_of_a_page() {
    let repo = TestRepo::new();
    let long = "very ".repeat(120);
    for i in 0..12 {
        repo.write(
            &format!("projects/alpha/walrus_{i:02}.md"),
            &entry(
                &format!("Walrus {i} {long}"),
                &format!("# {long}\n\nA walrus."),
            ),
        );
    }
    let mut all = Vec::new();
    while all.len() < 12 {
        let offset = all.len().to_string();
        let out = stdout(&repo.cahier(&["find", "walrus", "--offset", &offset]));
        assert!(out.len() <= 6144, "{}", out.len());
        let heads: Vec<_> = out
            .lines()
            .filter(|line| line.starts_with("projects/"))
            .map(|line| line.split(':').next().unwrap().to_owned())
            .collect();
        assert!((1..8).contains(&heads.len()), "{out}");
        all.extend(heads);
        let more = format!(" of 12 entries. More: --offset {}\n", all.len());
        assert_eq!(out.contains(&more), all.len() < 12, "{out}");
    }
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 12);
}

// one word in the title, tags and heading of an entry does not outweigh three words of a sentence
#[test]
fn find_prefers_sections_with_more_of_the_words() {
    let repo = TestRepo::new();
    repo.write(
        "projects/alpha/one.md",
        &entry("Walrus", "# Walrus\n\nA walrus.").replace("tags: [", "tags: [walrus, "),
    );
    repo.write(
        "projects/alpha/two.md",
        &entry(
            "Notes",
            &format!(
                "# Birds\n\nThe walrus met a heron and a pelican. {}",
                "Nothing else happened there. ".repeat(20)
            ),
        ),
    );
    let found = find(&repo, &["walrus heron pelican"]);
    assert_eq!(
        paths(&found),
        ["projects/alpha/two.md", "projects/alpha/one.md"]
    );
}

#[test]
fn find_leaves_stop_words_out() {
    let repo = fixture();
    let found = find(&repo, &["what is the lantern for"]);
    assert_eq!(found, find(&repo, &["lantern"]));
    // unless there is nothing else
    assert!(!paths(&find(&repo, &["the"])).is_empty());
    // quoted text is kept as it is
    assert_eq!(
        paths(&find(&repo, &["\"the lantern theme\""])),
        ["projects/alpha/pkgs/tool/colors.md"]
    );
}

#[test]
fn find_by_path() {
    let repo = fixture();
    let path = "projects/alpha/quokka_notes.md";
    repo.write(path, &entry("Unrelated", "Nothing here."));
    for query in [
        "quokka",
        "quokka_notes",
        "quokka_notes.md",
        "alpha/quokka_notes.md",
        path,
    ] {
        let found = find(&repo, &[query]);
        assert_eq!(paths(&found)[0], path, "{query}");
        assert_eq!(found["expanded"], Value::Array(vec![]), "{query}");
    }
}

#[test]
fn find_says_when_more_sections_match_than_it_ranks() {
    let repo = TestRepo::new();
    let body: String = (0..10)
        .map(|i| format!("# Day {i}\n\nA walrus.\n\n"))
        .collect();
    for i in 0..30 {
        repo.write(&format!("projects/alpha/w_{i}.md"), &entry("Days", &body));
    }
    let out = stdout(&repo.cahier(&["find", "walrus"]));
    assert!(
        out.contains(", from the best 200 of 300 sections."),
        "{out}"
    );
    let found = find(&repo, &["walrus"]);
    assert_eq!(found["ranked_sections"], 200);
    assert_eq!(found["matching_sections"], 300);
}

#[test]
fn find_in_an_entry_leaves_its_metadata_out() {
    let repo = fixture();
    let path = "projects/beta/lamps.md";
    for query in ["manual", "hardware", "lamps"] {
        assert_eq!(paths(&find(&repo, &[query])), [path], "{query}");
        assert_eq!(
            paths(&find(&repo, &[query, "--in", path])),
            [""; 0],
            "{query}"
        );
    }
    let found = find(&repo, &["hardware|cloth", "--in", path]);
    assert_eq!(found["hits"][0]["sections"].as_array().unwrap().len(), 1);
}

#[test]
fn find_expands_words_without_a_match() {
    let repo = fixture();
    let hash = "3f9a".repeat(16);
    repo.write(
        "projects/alpha/hash.md",
        &entry("Pin", &format!("The hash is {hash}.")),
    );
    assert_eq!(paths(&find(&repo, &[&hash])), ["projects/alpha/hash.md"]);
    for (query, path, line) in [
        (
            &hash[..9],
            "projects/alpha/hash.md",
            format!("Not found exactly: {} (searched {hash})\n", &hash[..9]),
        ),
        (
            "alpha.retryLi",
            "projects/alpha/client_options.md",
            "Not found exactly: alpha.retryLi (searched alpha.retrylimit)\n".to_owned(),
        ),
        // a word that is found does not hide one that is not
        (
            "lantern shceduler",
            "ideas/gamma/readme.md",
            "Not found exactly: shceduler (searched schedul)\n".to_owned(),
        ),
        (
            "lantern zzyzx",
            "projects/beta/lamps.md",
            "Not found exactly: zzyzx (nothing close)\n".to_owned(),
        ),
        (
            "\"lantern scheduler\"",
            "ideas/gamma/readme.md",
            "Not found exactly: \"lantern scheduler\" (searched lantern, schedul)\n".to_owned(),
        ),
    ] {
        let out = stdout(&repo.cahier(&["find", query]));
        assert!(out.starts_with(&line), "{query}: {out}");
        assert!(out.contains(&format!("\n{path}:")), "{query}: {out}");
        let found = find(&repo, &[query]);
        assert_eq!(found["expanded"].as_array().unwrap().len(), 1, "{query}");
    }
    let many: Vec<String> = (0..500).map(|i| format!("zzyzx{i}")).collect();
    let out = stdout(&repo.cahier(&["find", "lantern", &many.join(" ")]));
    assert!(out.len() <= 6144, "{}", out.len());
}

#[test]
fn find_unknown_filters_are_usage_errors() {
    let repo = fixture();
    for (args, want) in [
        (["-p", "alpah"], "Unknown project alpah, close: alpha\n"),
        (["-p", "zzyzx"], "Unknown project zzyzx\n"),
        (
            ["--tag", "hardwere"],
            "Unknown tag hardwere, close: hardware\n",
        ),
        (
            ["--kind", "facts"],
            "Unknown kind facts, one of: profile, preference, ",
        ),
        (
            ["--status", "old"],
            "Unknown status old, one of: any, none, active, ",
        ),
    ] {
        let out = repo.cahier(&["find", "lantern", args[0], args[1]]);
        assert_eq!(out.status.code(), Some(2), "{args:?}");
        assert_eq!(out.stdout, b"");
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(err.starts_with(want), "{err}");
    }
    let found = find(&repo, &["lantern", "--tag", "Hardware"]);
    assert_eq!(paths(&found), ["projects/beta/lamps.md"]);
}

#[test]
fn find_counts_hidden_entries() {
    let repo = fixture();
    let note = "1 stale or superseded entries also match: --status any\n";
    let only = |word: &str| format!("Only in stale or superseded entries: {word} (--status any)\n");
    let out = stdout(&repo.cahier(&["find", "protocol"]));
    assert_eq!(out, format!("{}No matches.\n{note}", only("protocol")));
    let out = stdout(&repo.cahier(&["find", "attempts"]));
    assert!(out.ends_with(note) && !out.contains("Only in"), "{out}");
    // the words may be in different sections, here the title and the body
    let found = find(&repo, &["attempts protocol"]);
    assert_eq!(found["hidden_entries"], 1);
    assert_eq!(found["only_hidden"][0], "protocol");
    // an entry that lacks one of the words does not count
    let out = stdout(&repo.cahier(&["find", "lantern protocol"]));
    assert!(out.starts_with(&only("protocol")), "{out}");
    assert!(!out.contains("also match"), "{out}");
    let out = stdout(&repo.cahier(&["find", "attempts lantern zzyzx"]));
    assert!(!out.contains("superseded"), "{out}");
    for args in [["lantern", "--in", "."], ["attempts", "--status", "any"]] {
        let out = stdout(&repo.cahier(&[&["find"][..], &args].concat()));
        assert!(!out.contains("superseded entries"), "{out}");
    }
}

#[test]
fn find_hidden_words_in_different_sections() {
    let repo = fixture();
    let body = "# One\n\nA quokka.\n\n# Two\n\nA lantern.";
    let text = entry("Old", body).replace("kind: fact", "kind: fact\nstatus: stale");
    repo.write("projects/alpha/old.md", &text);
    assert_eq!(find(&repo, &["quokka lantern"])["hidden_entries"], 1);
}

// a digit in a version is no typo
#[test]
fn find_expands_a_word_with_a_digit_by_prefix_only() {
    let repo = fixture();
    let path = "projects/alpha/pin.md";
    repo.write(path, &entry("Pin", "Pinned to v0.22.1 in config2024."));
    for (query, searched) in [
        ("v0.27", ""),
        ("config2025", ""),
        ("config20", "config2024"),
    ] {
        let found = find(&repo, &[query]);
        let searched: Vec<&str> = searched.split_terminator(' ').collect();
        let terms = found["expanded"][0]["searched"].as_array().unwrap();
        let close: Vec<_> = terms.iter().filter(|term| *term != "v0").collect();
        assert_eq!(close, searched, "{query}");
    }
}

#[test]
fn find_without_a_word_in_an_entry_names_the_outline() {
    let repo = fixture();
    let path = "projects/beta/lamps.md";
    let err = |args: &[&str]| {
        let out = repo.cahier(&[&["find", "^## "], args].concat());
        assert_eq!(out.status.code(), Some(2));
        String::from_utf8(out.stderr).unwrap()
    };
    let end = format!(". For the outline: cahier read {path}\n");
    assert!(err(&["--in", path]).ends_with(&end));
    for args in [&[][..], &["--in", "projects/beta"]] {
        assert!(!err(args).contains("cahier read"));
    }
}

#[test]
fn find_takes_the_case_flag_of_rg_and_finds_cpp() {
    let repo = fixture();
    repo.write(
        "projects/alpha/lang.md",
        &entry("Languages", "Written in C++."),
    );
    let found = find(&repo, &["-i", "c++"]);
    assert_eq!(paths(&found), ["projects/alpha/lang.md"]);
    let help = stdout(&repo.cahier(&["find", "--help"]));
    assert!(!help.contains("  -i"), "{help}");
}

#[test]
fn find_tells_words_outside_the_filters() {
    let repo = fixture();
    repo.write(
        "projects/beta/animal.md",
        &entry("Animal", "A quokka.").replace("alpha", "beta"),
    );
    let line = "Only outside the filters: quokka\n";
    for filter in [
        ["-p", "alpha"],
        ["--kind", "reference"],
        ["--tag", "client"],
        ["--status", "superseded"],
        ["--in", "projects/alpha"],
        ["--in", "projects/beta/lamps.md"],
    ] {
        let out = stdout(&repo.cahier(&["find", "quokka", filter[0], filter[1]]));
        assert_eq!(out, format!("{line}No matches.\n"), "{filter:?}");
        let found = find(&repo, &["quokka", filter[0], filter[1]]);
        assert_eq!(found["only_outside"][0], "quokka");
        assert_eq!(found["expanded"], serde_json::json!([]));
    }
    // a word that nothing holds is still not found
    let out = stdout(&repo.cahier(&["find", "zzyzx", "-p", "alpha"]));
    assert!(out.starts_with("Not found exactly: zzyzx"), "{out}");
}
