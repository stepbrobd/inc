//! `check` over broken entries that the tests write, since a formatter run in the repository would rewrite them

mod support;

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::process::Output;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use support::TestRepo;

// a valid entry, from which the broken ones are made, with the body text on line 14
fn valid(project: &str, kind: &str) -> String {
    format!(
        "---\ntitle: A test entry\nkind: {kind}\nproject: {project}\ntags: [test]\nauthors:\n  - Test Author\ncreated: 2026-01-01\nupdated: 2026-01-02\n---\n\n# A test entry\n\nSome text.\n"
    )
}

fn global() -> String {
    valid("null", "fact")
}

// `text` with `from` replaced once by `to`
fn with(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "{text:?} lacks {from:?}");
    text.replacen(from, to, 1)
}

fn stdout(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8(out.stderr.clone()).unwrap()
}

// one broken entry per problem class, named after it, with the messages it gives in order
fn broken() -> Vec<(&'static str, Vec<u8>, Vec<&'static str>)> {
    // built from parts, which keeps the words out of this repository's own spelling check
    let whilst = ["whil", "st"].concat();
    let colour = ["Col", "our"].concat();
    let spelling_body = [
        format!("Text {whilst} one."),
        format!("Code `{whilst}` stays."),
        "```text".to_owned(),
        format!("{whilst} in a fence"),
        "```".to_owned(),
        format!("Text {whilst} two."),
        format!("Text {whilst} three."),
        format!("Text {whilst} four."),
        format!("Text {whilst} five."),
        format!("Text {whilst} six."),
    ]
    .join("\n");
    let spelling = with(
        &with(
            &global(),
            "title: A test entry",
            &format!("title: {colour} notes"),
        ),
        "Some text.",
        &spelling_body,
    );
    let mut not_utf8 = global().into_bytes();
    let at = not_utf8.len() - 3;
    not_utf8.insert(at, 0xff);
    let text = |s: String| s.into_bytes();
    let alpha = || valid("alpha", "fact");
    vec![
        (
            "global/broken_link.md",
            text(with(
                &global(),
                "Some text.",
                "See [a](missing.md), [b](notes.md#names) and [c](https://example.com/x.md).\nAlso [d](#top), [e](image.png) and [f](../projects/alpha/readme.md).",
            )),
            vec!["broken link missing.md on line 14"],
        ),
        (
            "global/created_after_updated.md",
            text(with(
                &global(),
                "created: 2026-01-01\nupdated: 2026-01-02",
                "created: 2026-03-01\nupdated: 2026-02-01",
            )),
            vec!["created is after updated"],
        ),
        (
            "global/created_not_a_date.md",
            text(with(
                &global(),
                "created: 2026-01-01",
                "created: 2026-02-30",
            )),
            vec!["created is not a date: 2026-02-30"],
        ),
        (
            "global/updated_not_a_date.md",
            text(with(&global(), "updated: 2026-01-02", "updated: soon")),
            vec!["updated is not a date: soon"],
        ),
        (
            "global/disallowed_code_point.md",
            // the frontmatter is not checked for code points
            text(with(
                &with(&global(), "title: A test entry", "title: A\u{a0}test"),
                "Some text.",
                "Some\u{a0}text.",
            )),
            vec!["disallowed code point U+00a0 on line 14"],
        ),
        (
            "global/more_disallowed_code_points.md",
            text(with(
                &global(),
                "Some text.",
                "a\u{2014}b\u{1f600}\nc\u{a0}\u{a0}\u{2010}\u{2027}\u{1faff}",
            )),
            vec![
                "disallowed code point U+2014 on line 14",
                "disallowed code point U+1f600 on line 14",
                "disallowed code point U+00a0 on line 15",
                "disallowed code point U+00a0 on line 15",
                "disallowed code point U+2010 on line 15",
                "2 more disallowed code points",
            ],
        ),
        (
            "global/duplicate_key.md",
            text(with(
                &global(),
                "title: A test entry\n",
                "title: A test entry\ntitle: Again\n",
            )),
            vec!["duplicate key title"],
        ),
        (
            "global/duplicate_tags.md",
            text(with(&global(), "tags: [test]", "tags: [test, other, test]")),
            vec!["duplicate tags"],
        ),
        (
            "global/empty_body.md",
            text(with(
                &global(),
                "\n# A test entry\n\nSome text.\n",
                "\n  \n",
            )),
            vec!["empty body"],
        ),
        (
            "global/empty_value.md",
            text(with(&global(), "tags: [test]", "tags:")),
            vec![
                "empty value for tags",
                "tags must be a non-empty list of strings",
            ],
        ),
        (
            "global/invalid_tag.md",
            text(with(&global(), "tags: [test]", "tags: [test, Bad_Tag]")),
            vec!["invalid tag Bad_Tag"],
        ),
        (
            "global/llm_author.md",
            text(with(
                &global(),
                "  - Test Author\n",
                "  - Test Author\n  - vendor/model-1\n  - Vendor/Model-1\n",
            )),
            vec!["llm author must look like vendor/model-id: Vendor/Model-1"],
        ),
        (
            "global/missing_frontmatter.md",
            text("# No frontmatter\n\nSome text.\n".to_owned()),
            vec!["missing frontmatter"],
        ),
        (
            "global/must_be_non_empty_list.md",
            text(with(
                &global(),
                "authors:\n  - Test Author",
                "authors: Test Author",
            )),
            vec!["authors must be a non-empty list of strings"],
        ),
        (
            "global/must_be_non_empty_string.md",
            text(with(&global(), "title: A test entry", "title: \"\"")),
            vec!["title must be a non-empty string"],
        ),
        (
            "global/not_valid_utf8.md",
            not_utf8,
            vec!["not valid utf-8"],
        ),
        (
            "global/line_endings.md",
            text(global().replace('\n', "\r\n")),
            vec!["line endings must be LF"],
        ),
        (
            "global/project_required.md",
            text(with(&global(), "project: null\n", "")),
            vec![
                "project is required (null for global entries)",
                "project must be a string or null",
            ],
        ),
        (
            "global/project_not_scalar.md",
            text(with(&global(), "project: null", "project:\n  - alpha")),
            vec!["project must be a string or null"],
        ),
        (
            "global/project_for_location.md",
            text(with(&global(), "project: null", "project: alpha")),
            vec!["project must be null for this location"],
        ),
        (
            "projects/beta/project_for_location.md",
            text(alpha()),
            vec!["project must be beta for this location"],
        ),
        (
            "global/plan_outside_project.md",
            text(valid("null", "plan")),
            vec!["kind plan is only valid inside a project"],
        ),
        (
            "projects/alpha/plan_outside_plans.md",
            text(valid("alpha", "plan")),
            vec!["kind plan belongs under plans/"],
        ),
        (
            "projects/alpha/plans/fact_in_plans.md",
            text(alpha()),
            vec!["kind fact belongs directly under the project"],
        ),
        (
            "global/unknown_field.md",
            text(with(
                &global(),
                "tags: [test]\n",
                "tags: [test]\nsummary: extra\n",
            )),
            vec!["unknown field summary"],
        ),
        (
            "global/unknown_kind.md",
            text(valid("null", "essay")),
            vec!["unknown kind essay"],
        ),
        (
            "global/unknown_status.md",
            text(with(
                &global(),
                "updated: 2026-01-02\n",
                "updated: 2026-01-02\nstatus: open\n",
            )),
            vec!["unknown status open"],
        ),
        (
            "global/unparseable_line.md",
            text(with(
                &global(),
                "title: A test entry\n",
                "title: A test entry\nBad line\n",
            )),
            vec!["unparseable frontmatter line 3: Bad line"],
        ),
        (
            "global/unterminated_frontmatter.md",
            text("---\ntitle: A test entry\n\nSome text.\n".to_owned()),
            vec!["unterminated frontmatter"],
        ),
        (
            "global/unterminated_list.md",
            text(with(
                &with(&global(), "tags: [test]\n", ""),
                "updated: 2026-01-02\n",
                "updated: 2026-01-02\ntags: [test, more\n",
            )),
            vec!["unterminated list for tags"],
        ),
        (
            "global/value_needs_quoting.md",
            text(with(
                &global(),
                "title: A test entry",
                "title: Note: quoted",
            )),
            vec!["value needs quoting for yaml: Note: quoted"],
        ),
        (
            "global/british_spelling.md",
            text(spelling),
            vec![
                "british spelling on line 2, run --fix-spelling",
                "british spelling on line 14, run --fix-spelling",
                "british spelling on line 19, run --fix-spelling",
                "british spelling on line 20, run --fix-spelling",
                "british spelling on line 21, run --fix-spelling",
            ],
        ),
        (
            "global/File_Name.md",
            text(global()),
            vec!["file name must be lowercase snake case"],
        ),
        (
            "global/2026_01_02_Dated.md",
            text(global()),
            vec![
                "file name must be lowercase snake case",
                "file names carry no date, created and updated live in the frontmatter",
            ],
        ),
        (
            "global/nested/nested_entry.md",
            text(global()),
            vec!["global entries do not nest"],
        ),
        (
            "other/outside_entry.md",
            text(global()),
            vec!["markdown outside global, projects, ideas or the root is not indexed"],
        ),
        (
            "projects/loose_entry.md",
            text(global()),
            vec!["only readme.md may live directly under projects"],
        ),
        (
            "projects/Bad_Project/readme.md",
            text(valid("Bad_Project", "status")),
            vec!["project directory name is invalid"],
        ),
        (
            "projects/alpha/Bad_Dir/readme.md",
            text(alpha()),
            vec!["component directory name is invalid"],
        ),
        (
            "projects/alpha/plans/sub/readme.md",
            text(alpha()),
            vec!["kind subdirectories hold entries, not components"],
        ),
        (
            "projects/alpha/lib/no_card.md",
            text(alpha()),
            vec![
                "projects/alpha/lib/readme.md is missing, a component directory needs its own card",
            ],
        ),
        (
            "ideas/Bad_Idea/readme.md",
            text(valid("Bad_Idea", "status")),
            vec!["idea directory name is invalid"],
        ),
        (
            "ideas/gamma/part/readme.md",
            text(valid("gamma", "fact")),
            vec!["ideas have no components, promote the idea to a project first"],
        ),
        (
            "ideas/loose_idea.md",
            text(global()),
            vec!["an idea lives in its own ideas/<idea>/"],
        ),
        // valid on its own, the clash is reported after every entry
        (
            "ideas/alpha/readme.md",
            text(valid("alpha", "status")),
            vec![],
        ),
    ]
}

#[test]
fn reports_every_problem_class() {
    let repo = TestRepo::fixture();
    let mut cases = broken();
    for (path, bytes, _) in &cases {
        let abs = repo.path().join(path);
        fs::create_dir_all(abs.parent().unwrap()).unwrap();
        fs::write(abs, bytes).unwrap();
    }
    // ASCII paths, whose byte order is the order of the report
    cases.sort_by(|a, b| a.0.cmp(b.0));
    let mut expected: Vec<String> = cases
        .iter()
        .flat_map(|(path, _, msgs)| msgs.iter().map(move |msg| format!("{path}: {msg}")))
        .collect();
    expected.push(
        "ideas/alpha: idea shares its name with projects/alpha, move it there or rename it"
            .to_owned(),
    );
    let count = expected.len();
    expected.push(format!("{count} problems"));
    let out = repo.cahier(&["check"]);
    assert_eq!(stderr(&out).lines().collect::<Vec<_>>(), expected);
    assert_eq!(stdout(&out), "");
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn json_reports_problems() {
    let repo = TestRepo::fixture();
    repo.write("global/unknown_kind.md", &valid("null", "essay"));
    let out = repo.cahier(&["check", "--json"]);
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
    assert_eq!(stderr(&out), "");
    assert_eq!(out.status.code(), Some(1));
}

// a prose line and a code span with the same British word, and the line as it reads fixed
fn spelling_lines() -> (String, String) {
    let british = ["organ", "ise"].concat();
    let american = ["organ", "ize"].concat();
    (
        format!("We {british} it, `{british}` stays."),
        format!("We {american} it, `{british}` stays."),
    )
}

#[test]
fn fix_spelling_rewrites_changed_files() {
    let repo = TestRepo::fixture();
    let (british, american) = spelling_lines();
    let lf = with(&global(), "Some text.", &british);
    let crlf = lf.replace('\n', "\r\n");
    repo.write("global/spelling_lf.md", &lf);
    repo.write("global/spelling_crlf.md", &crlf);
    let lf_path = repo.path().join("global/spelling_lf.md");
    fs::set_permissions(&lf_path, fs::Permissions::from_mode(0o640)).unwrap();
    let inode = fs::metadata(&lf_path).unwrap().ino();
    // an unchanged file keeps an old modification time
    let untouched = repo.path().join("global/notes.md");
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    fs::File::options()
        .write(true)
        .open(&untouched)
        .unwrap()
        .set_modified(old)
        .unwrap();

    let out = repo.cahier(&["check", "--fix-spelling"]);
    assert_eq!(
        stdout(&out),
        "spelling fixed in global/spelling_crlf.md\nspelling fixed in global/spelling_lf.md\n"
    );
    assert_eq!(
        stderr(&out),
        "global/spelling_crlf.md: line endings must be LF\n1 problems\n"
    );
    assert_eq!(out.status.code(), Some(1));

    assert_eq!(
        fs::read_to_string(&lf_path).unwrap(),
        with(&lf, &british, &american)
    );
    assert_eq!(
        fs::read_to_string(repo.path().join("global/spelling_crlf.md")).unwrap(),
        with(&crlf, &british, &american)
    );
    let meta = fs::metadata(&lf_path).unwrap();
    assert_eq!(meta.permissions().mode() & 0o7777, 0o640);
    assert_ne!(meta.ino(), inode, "the fix replaces the file by a rename");
    assert_eq!(fs::metadata(&untouched).unwrap().modified().unwrap(), old);
    let mut left: Vec<String> = fs::read_dir(repo.path().join("global"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, ["notes.md", "spelling_crlf.md", "spelling_lf.md"]);
}

#[test]
fn fix_spelling_json_lists_fixed() {
    let repo = TestRepo::fixture();
    let (british, _) = spelling_lines();
    repo.write(
        "global/spelling_lf.md",
        &with(&global(), "Some text.", &british),
    );
    let out = repo.cahier(&["check", "--fix-spelling", "--json"]);
    let report: Value = serde_json::from_str(&stdout(&out)).unwrap();
    assert_eq!(
        report,
        json!({ "entries": 11, "problems": [], "fixed": ["global/spelling_lf.md"] })
    );
    assert_eq!(stderr(&out), "");
    assert_eq!(out.status.code(), Some(0));
    let again = repo.cahier(&["check", "--fix-spelling", "--json"]);
    let report: Value = serde_json::from_str(&stdout(&again)).unwrap();
    assert_eq!(
        report,
        json!({ "entries": 11, "problems": [], "fixed": [] })
    );
}

#[test]
fn fix_spelling_failure_names_rewritten_files() {
    let repo = TestRepo::fixture();
    let (british, american) = spelling_lines();
    let text = with(&global(), "Some text.", &british);
    repo.write("global/spelling_a.md", &text);
    repo.write("ideas/gamma/spelling_b.md", &text);
    // the second file cannot be replaced, since nothing can be created next to it
    let locked = repo.path().join("ideas/gamma");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let out = repo.cahier(&["check", "--fix-spelling", "--json"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

    assert_eq!(stdout(&out), "");
    let err = stderr(&out);
    assert!(
        err.starts_with("Stopped after writing global/spelling_a.md: Cannot create "),
        "{err}"
    );
    assert!(err.contains("ideas/gamma/.spelling_b.md."), "{err}");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(
        repo.read("global/spelling_a.md"),
        with(&text, &british, &american)
    );
    assert_eq!(repo.read("ideas/gamma/spelling_b.md"), text);
}

#[test]
fn fix_spelling_keeps_code_and_link_targets() {
    let repo = TestRepo::fixture();
    let british = ["gr", "ey"].concat();
    let kept = format!(
        "````text\n```\n{british}\n```\n{british}\n````\n\n    let x = {british};\n\nSee [a page]({british}.md)."
    );
    let text = with(&global(), "Some text.", &format!("{kept} A {british} one."));
    repo.write("global/code.md", &text);
    repo.write(&format!("global/{british}.md"), &global());
    let out = repo.cahier(&["check", "--fix-spelling"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let fixed = with(&global(), "Some text.", &format!("{kept} A gray one."));
    assert_eq!(repo.read("global/code.md"), fixed);
}
