//! `check` over broken entries that the tests write, since a formatter run in the repository would rewrite them

mod support;

use std::fs;

use support::{TestRepo, stderr, stdout};

// a valid entry, from which the broken ones are made, with the body text on line 14
const VALID: &str = "---\ntitle: A test entry\nkind: fact\nproject: null\ntags: [test]\nauthors:\n  - Test Author\ncreated: 2026-01-01\nupdated: 2026-01-02\n---\n\n# A test entry\n\nSome text.\n";

// one broken entry per problem class: its path, what is replaced in `VALID`, and the messages it gives in order
const BROKEN: &str = r"
global/2026_01_02_Dated.md |  | file name must be lowercase snake case & file names carry no date, created and updated live in the frontmatter
global/broken_link.md | Some text. => See [a](missing.md), [b](notes.md#names) and [c](https://example.com/x.md).\nAlso [d](#top), [e](image.png) and [f](../projects/alpha/readme.md). | broken link missing.md on line 14
global/created_after_updated.md | 2026-01-01 => 2026-03-01 | created is after updated
global/created_not_a_date.md | 2026-01-01 => 2026-02-30 | created is not a date: 2026-02-30
global/disallowed_code_point.md | Some text. => aDASHb | disallowed code point U+2014 on line 14
global/duplicate_key.md | kind: => title: Again\nkind: | duplicate key title
global/duplicate_tags.md | [test] => [test, other, test] | duplicate tags
global/empty_body.md | # A test entry\n\nSome text. =>   | empty body
global/empty_value.md | tags: [test] => tags: | empty value for tags & tags must be a non-empty list of strings
global/invalid_tag.md | [test] => [test, Bad_Tag] | invalid tag Bad_Tag
global/llm_author.md | Test Author => vendor/model-1\n  - Vendor/Model-1 | llm author must look like vendor/model-id: Vendor/Model-1
global/missing_frontmatter.md | ---\ntitle => title | missing frontmatter
global/must_be_non_empty_string.md | title: A test entry => title: '' | title must be a non-empty string
global/nested/nested_entry.md |  | global entries do not nest
global/plan_outside_project.md | kind: fact => kind: plan | kind plan is only valid inside a project
global/project_for_location.md | project: null => project: alpha | project must be null for this location
global/project_required.md | project: null\n =>  | project is required (null for global entries) & project must be a string or null
global/unknown_field.md | kind: => summary: extra\nkind: | unknown field summary
global/unknown_kind.md | kind: fact => kind: essay | unknown kind essay
global/unknown_status.md | tags: => status: open\ntags: | unknown status open
global/unparseable_line.md | kind: => Bad line\nkind: | unparseable frontmatter line 3: Bad line
global/unterminated_frontmatter.md | 2026-01-02\n--- => 2026-01-02 | unterminated frontmatter
global/value_needs_quoting.md | title: A => title: Note: a | value needs quoting for yaml: Note: a test entry
ideas/Bad_Idea/readme.md | null => Bad_Idea | idea directory name is invalid
ideas/alpha/readme.md | null => alpha |
ideas/gamma/part/readme.md | null => gamma | ideas have no components, promote the idea to a project first
ideas/loose_idea.md |  | an idea lives in its own ideas/<idea>/
other/outside_entry.md |  | markdown outside global, projects, ideas or the root is not indexed
projects/Bad_Project/readme.md | null => Bad_Project | project directory name is invalid
projects/alpha/Bad_Dir/readme.md | null => alpha | component directory name is invalid
projects/alpha/lib/no_card.md | null => alpha | projects/alpha/lib/readme.md is missing, a component directory needs its own card
projects/alpha/plan_outside_plans.md | fact\nproject: null => plan\nproject: alpha | kind plan belongs under plans/
projects/alpha/plans/fact_in_plans.md | null => alpha | kind fact belongs directly under the project
projects/alpha/plans/sub/readme.md | null => alpha | kind subdirectories hold entries, not components
projects/beta/project_for_location.md | null => alpha | project must be beta for this location
projects/loose_entry.md |  | only readme.md may live directly under projects
";

#[test]
fn reports_every_problem_class() {
    let repo = TestRepo::fixture();
    let mut expected = Vec::new();
    for case in BROKEN.trim().lines() {
        let case = case.replace("\\n", "\n").replace("DASH", "\u{2014}");
        let [path, edit, msgs] = case.splitn(3, " |").collect::<Vec<_>>()[..] else {
            panic!("{case}");
        };
        let (from, to) = edit[1..].split_once(" => ").unwrap_or_default();
        assert!(VALID.contains(from), "{case}");
        repo.write(path, &VALID.replacen(from, to, 1));
        let msgs = msgs
            .split(" & ")
            .map(str::trim)
            .filter(|msg| !msg.is_empty());
        expected.extend(msgs.map(|msg| format!("{path}: {msg}")));
    }
    let mut latin = VALID.as_bytes().to_vec();
    latin.insert(latin.len() - 3, 0xff);
    fs::write(repo.path().join("global/latin.md"), latin).unwrap();
    expected.push("global/latin.md: not valid utf-8".to_owned());
    repo.write("global/crlf.md", &VALID.replace('\n', "\r\n"));
    expected.push("global/crlf.md: line endings must be LF".to_owned());
    // built from parts, which keeps the word out of this repository's own spelling check
    let british = ["whil", "st"].concat();
    repo.write("global/spelling.md", &VALID.replace("Some", &british));
    expected.push("global/spelling.md: british spelling on line 14, edit the line, or run cahier check --fix-spelling for the whole wiki".to_owned());
    // by path, and the messages of an entry in the order given
    expected.sort_by(|a, b| a.split(':').next().cmp(&b.split(':').next()));
    let clash = "ideas/alpha: idea shares its name with projects/alpha, move it there or rename it";
    expected.push(clash.to_owned());
    expected.push(format!("{} problems", expected.len()));
    let out = repo.cahier(&["check"]);
    assert_eq!(stderr(&out).lines().collect::<Vec<_>>(), expected);
    assert_eq!((stdout(&out).as_str(), out.status.code()), ("", Some(1)));
}

#[test]
fn links_are_those_that_markdown_reads() {
    let repo = TestRepo::fixture();
    let body = "```md\n[x](gone1.md)\n```\n\n`[y](gone2.md)` [z](gone3.md \"title\")\n[q][r] ![i](gone4.md) [^n]\n\n[r]: gone5.md\n[^n]: [w](gone6.md)";
    repo.write("global/links.md", &VALID.replace("Some text.", body));
    let broken = [
        "3.md on line 18",
        "5.md on line 19",
        "4.md on line 19",
        "6.md on line 22",
    ];
    let broken = broken.map(|link| format!("global/links.md: broken link gone{link}\n"));
    let out = repo.cahier(&["check"]);
    assert_eq!(stderr(&out), broken.concat() + "4 problems\n");
}

#[test]
fn fix_spelling_keeps_code_and_link_targets() {
    let repo = TestRepo::fixture();
    let british = ["gr", "ey"].concat();
    let kept = format!(
        "````text\n```\n{british}\n```\n{british}\n````\n\n    let x = {british};\n\nSee [a page]({british}.md).\n\n[a reference][r]\n\n[r]: {british}.md\n\n<!-- {british} --> <a href=\"{british}.html\">\n\nA `wrapped\n{british}` span,"
    );
    // a label names its definition, and two of them stay two
    let targets = format!(
        "[one][{british}] ![{british}] [{british}][]\n[a](\n{british}.html\n) [b](a(b)/{british}.html) [c](<a)/{british}.html>)\n<mailto:{british}@example.com> <HTTPS://example.com/{british}> HTTPS://example.com/{british}\n\n[{british}]: {british}.md\n[gray]: code.md"
    );
    let label = |word| format!("a {word} [{word} page](x.html) [{word}][r]\n{targets}");
    let text = format!("{kept} {}", label(british.as_str()));
    repo.write("global/code.md", &VALID.replace("Some text.", &text));
    repo.write(&format!("global/{british}.md"), VALID);
    let out = repo.cahier(&["check", "--fix-spelling"]);
    assert_eq!(out.status.code(), Some(0), "{}", stderr(&out));
    let fixed = format!("{kept} {}", label("gray"));
    assert_eq!(
        repo.read("global/code.md"),
        VALID.replace("Some text.", &fixed)
    );
}
