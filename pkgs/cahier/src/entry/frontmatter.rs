//! The restricted frontmatter of an entry, one scalar or one list of scalars per key and nothing else of YAML

use std::sync::LazyLock;

use anyhow::bail;
use regex::Regex;

use super::{trim, trim_end};
use crate::problem::{Level, Problem};

/// Text, or `None` for `null` and `~`
pub type Scalar = Option<String>;

/// The value of one key
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Scalar(Scalar),
    List(Vec<Scalar>),
}

/// The fields of a frontmatter block in source order
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Frontmatter {
    pub fields: Vec<(String, Value)>,
}

impl Frontmatter {
    /// The value of `key`, when the block has it
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.fields
            .iter()
            .find(|(seen, _)| seen == key)
            .map(|(_, value)| value)
    }

    // a later value of a key replaces the earlier one in its place
    fn set(&mut self, key: &str, value: Value) {
        match self.fields.iter_mut().find(|(seen, _)| seen == key) {
            Some((_, old)) => *old = value,
            None => self.fields.push((key.to_owned(), value)),
        }
    }
}

/// The line that opens and closes a frontmatter block
pub const FENCE: &str = "---";

// the one key whose list is written on one line
const FLOW_KEY: &str = "tags";

// a plain scalar starting with one of these needs quotes
const FLAGGED_FIRST: [char; 15] = [
    '[', ']', '{', '}', '*', '&', '!', '%', '@', '`', '#', '|', '>', '\'', '"',
];

// the line breaks, which a value never holds and which end a key line
const LINE_BREAKS: [char; 4] = ['\n', '\r', '\u{2028}', '\u{2029}'];

static KEY_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([a-z_]+):(?:[ \t]+([^\n\r\x{2028}\x{2029}]*))?$").expect("valid pattern")
});

static ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]+-[ \t]+").expect("valid pattern"));

/// Parses the frontmatter at the top of `lines` and returns it with the 0-based index into `lines` where the body starts
///
/// Reads `key: value`, `key: [a, b]`, possibly spread over several lines, and `key:` followed by `  - item` lines,
/// with values plain, in double quotes with `\"` for a quote or in single quotes with `''` for one. Every problem
/// goes to `problems`, and the frontmatter is still read past it, except when the opening or closing fence is missing,
/// which returns `None`. A key given twice keeps the place of the first and the value of the second. Trimming removes
/// Unicode White_Space other than U+0085, and U+FEFF. It applies to values, and a line that trims to nothing is blank,
/// while indentation and the space after a colon are only spaces and tabs, and a key line holds no line break.
pub fn parse(
    path: &str,
    lines: &[&str],
    problems: &mut Vec<Problem>,
) -> Option<(Frontmatter, usize)> {
    if lines.first() != Some(&FENCE) {
        problems.push(problem(path, "missing frontmatter".to_owned()));
        return None;
    }
    let Some(end) = lines
        .iter()
        .skip(1)
        .position(|line| *line == FENCE)
        .map(|at| at + 1)
    else {
        problems.push(problem(path, "unterminated frontmatter".to_owned()));
        return None;
    };
    let mut fm = Frontmatter::default();
    let mut i = 1;
    while i < end {
        let line = lines[i];
        if trim(line).is_empty() {
            i += 1;
            continue;
        }
        let Some(caps) = KEY_LINE.captures(line) else {
            problems.push(problem(
                path,
                format!("unparseable frontmatter line {}: {line}", i + 1),
            ));
            i += 1;
            continue;
        };
        let key = &caps[1];
        let rest = trim(caps.get(2).map_or("", |value| value.as_str()));
        if fm.fields.iter().any(|(seen, _)| seen == key) {
            problems.push(problem(path, format!("duplicate key {key}")));
        }
        if rest.is_empty() {
            let mut items = Vec::new();
            i += 1;
            while i < end {
                let Some(marker) = ITEM.find(lines[i]) else {
                    break;
                };
                items.push(scalar(&lines[i][marker.end()..], path, problems));
                i += 1;
            }
            if items.is_empty() {
                problems.push(problem(path, format!("empty value for {key}")));
            }
            fm.set(key, Value::List(items));
            continue;
        }
        if rest.starts_with('[') {
            // a formatter may spread a long flow list over several lines
            let mut flow = rest.to_owned();
            while !trim_end(&flow).ends_with(']') && i + 1 < end {
                i += 1;
                flow.push(' ');
                flow.push_str(trim(lines[i]));
            }
            if !trim_end(&flow).ends_with(']') {
                problems.push(problem(path, format!("unterminated list for {key}")));
            }
            let body = trim(&flow);
            // the opening bracket is one byte, and an unterminated list keeps everything after it
            let inner = trim(body[1..].strip_suffix(']').unwrap_or(&body[1..]));
            let mut items = Vec::new();
            // split before unquoting, which keeps commas out of every item
            for item in inner.split(',').map(trim).filter(|item| !item.is_empty()) {
                items.push(scalar(item, path, problems));
            }
            fm.set(key, Value::List(items));
        } else {
            fm.set(key, Value::Scalar(scalar(rest, path, problems)));
        }
        i += 1;
    }
    Some((fm, end + 1))
}

/// Writes `fm` between `---` fences, every line ending in a newline, as text [`parse`] reads back as `fm` without a problem
///
/// `tags` becomes a flow list unless one of its items holds a comma, any other list a block list, and an empty list
/// `[]`. A value goes in quotes when `parse` would read it back changed or with a problem, and when another YAML reader
/// would take it for structure: a leading `-` or `?` followed by a space, a tab or nothing, a leading `,`, a colon
/// before a tab or a `#` after one, and a bracket or a brace anywhere in an item of the flow list. The quotes are
/// double unless the value holds a backslash, which YAML would read as an escape there, and single then. Fails on a
/// key outside `[a-z_]+`, a key given twice and a value with a line break, none of which `parse` can read back.
pub fn render(fm: &Frontmatter) -> anyhow::Result<String> {
    let mut out = format!("{FENCE}\n");
    for (at, (key, value)) in fm.fields.iter().enumerate() {
        if key.is_empty() || !key.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
            bail!("Frontmatter key {key:?} does not match [a-z_]+");
        }
        if fm.fields[..at].iter().any(|(seen, _)| seen == key) {
            bail!("Duplicate frontmatter key {key}");
        }
        match value {
            Value::Scalar(value) => {
                out.push_str(&format!("{key}: {}\n", written(key, value, false)?));
            }
            Value::List(items) if items.is_empty() => out.push_str(&format!("{key}: []\n")),
            Value::List(items)
                if key == FLOW_KEY && !items.iter().flatten().any(|item| item.contains(',')) =>
            {
                let items = items
                    .iter()
                    .map(|item| written(key, item, true))
                    .collect::<anyhow::Result<Vec<_>>>()?;
                out.push_str(&format!("{key}: [{}]\n", items.join(", ")));
            }
            Value::List(items) => {
                out.push_str(&format!("{key}:\n"));
                for item in items {
                    out.push_str(&format!("  - {}\n", written(key, item, false)?));
                }
            }
        }
    }
    out.push_str(&format!("{FENCE}\n"));
    Ok(out)
}

fn problem(path: &str, msg: String) -> Problem {
    Problem {
        level: Level::Error,
        path: Some(path.to_owned()),
        msg,
        fixable: false,
    }
}

fn scalar(raw: &str, path: &str, problems: &mut Vec<Problem>) -> Scalar {
    let s = trim(raw);
    if s == "null" || s == "~" {
        return None;
    }
    // the slices fall on character boundaries because both quotes are one byte
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        return Some(s[1..s.len() - 1].replace("\\\"", "\""));
    }
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return Some(s[1..s.len() - 1].replace("''", "'"));
    }
    if flagged(s) {
        problems.push(problem(path, format!("value needs quoting for yaml: {s}")));
    }
    Some(s.to_owned())
}

// a plain value YAML would read as something else
fn flagged(s: &str) -> bool {
    s.starts_with(FLAGGED_FIRST) || s.contains(": ") || s.contains(" #") || s.ends_with(':')
}

// a plain value that starts with a sequence entry, a mapping key or a flow separator for a YAML reader
fn indicator(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some('-' | '?') => matches!(chars.next(), None | Some(' ' | '\t')),
        Some(',') => true,
        _ => false,
    }
}

// one value as `render` writes it, quoted when `parse` would otherwise change or flag it or a YAML reader misread it
fn written(key: &str, value: &Scalar, flow: bool) -> anyhow::Result<String> {
    let Some(text) = value else {
        return Ok("null".to_owned());
    };
    if text.contains(LINE_BREAKS) {
        bail!("Frontmatter value of {key} holds a line break: {text:?}");
    }
    let quote = text.is_empty()
        || text == "null"
        || text == "~"
        || trim(text) != text
        || text.starts_with(['"', '\''])
        || text.ends_with(['"', '\''])
        || flagged(text)
        || indicator(text)
        || text.contains(":\t")
        || text.contains("\t#")
        || (flow && text.contains(['[', ']', '{', '}']));
    Ok(if !quote {
        text.clone()
    } else if text.contains('\\') {
        format!("'{}'", text.replace('\'', "''"))
    } else {
        format!("\"{}\"", text.replace('"', "\\\""))
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const PATH: &str = "projects/alpha/notes.md";

    // the parse of `text` split at newlines, and the messages of its problems
    fn parsed(text: &str) -> (Option<(Frontmatter, usize)>, Vec<String>) {
        let lines: Vec<&str> = text.split('\n').collect();
        let mut problems = Vec::new();
        let out = parse(PATH, &lines, &mut problems);
        for problem in &problems {
            assert_eq!(problem.level, Level::Error, "{problem}");
            assert_eq!(problem.path.as_deref(), Some(PATH), "{problem}");
            assert!(!problem.fixable, "{problem}");
        }
        (
            out,
            problems.into_iter().map(|problem| problem.msg).collect(),
        )
    }

    fn text(value: &str) -> Scalar {
        Some(value.to_owned())
    }

    fn scalar(value: &str) -> Value {
        Value::Scalar(text(value))
    }

    fn list(items: &[Option<&str>]) -> Value {
        Value::List(items.iter().map(|item| item.map(str::to_owned)).collect())
    }

    fn fm(fields: Vec<(&str, Value)>) -> Frontmatter {
        Frontmatter {
            fields: fields
                .into_iter()
                .map(|(key, value)| (key.to_owned(), value))
                .collect(),
        }
    }

    #[test]
    fn block_list() {
        let (out, problems) = parsed(
            "---\nauthors:\n  - Test Author\n  - model-1\n\t-\ttabbed\n  \ntitle: Notes\n---\nbody",
        );
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(
            out,
            Some((
                fm(vec![
                    (
                        "authors",
                        list(&[Some("Test Author"), Some("model-1"), Some("tabbed")])
                    ),
                    ("title", scalar("Notes")),
                ]),
                8
            ))
        );
    }

    #[test]
    fn flow_list_spread_over_lines() {
        let (out, problems) =
            parsed("---\ntags: [ alpha , beta,\n  gamma,\n\tdelta ]\ntitle: Notes\n---\n");
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(
            out,
            Some((
                fm(vec![
                    (
                        "tags",
                        list(&[Some("alpha"), Some("beta"), Some("gamma"), Some("delta")])
                    ),
                    ("title", scalar("Notes")),
                ]),
                6
            ))
        );
    }

    #[test]
    fn double_and_single_quoted() {
        let (out, problems) = parsed(concat!(
            "---\n",
            "title: \"a: \\\"b\\\" c\"\n",
            "summary: 'it''s: here'\n",
            "path: \"a\\b\"\n",
            "items:\n",
            "  - \"x, y\"\n",
            "  - '#z'\n",
            "tags: [\"[a\", 'b c', \"\"]\n",
            "---\n",
        ));
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(
            out,
            Some((
                fm(vec![
                    ("title", scalar("a: \"b\" c")),
                    ("summary", scalar("it's: here")),
                    ("path", scalar("a\\b")),
                    ("items", list(&[Some("x, y"), Some("#z")])),
                    ("tags", list(&[Some("[a"), Some("b c"), Some("")])),
                ]),
                9
            ))
        );
    }

    #[test]
    fn unquoted_colon_space_needs_quoting() {
        let (out, problems) = parsed("---\ntitle: a: b\n---\n");
        assert_eq!(problems, ["value needs quoting for yaml: a: b"]);
        assert_eq!(out, Some((fm(vec![("title", scalar("a: b"))]), 3)));
    }

    #[test]
    fn other_values_that_need_quoting() {
        for value in [
            "]x", "{x", "}x", "*x", "&x", "!x", "%x", "@x", "`x", "#x", "|x", ">x", "'x", "\"x",
            "x #y", "x:",
        ] {
            let (out, problems) = parsed(&format!("---\nsummary: {value}\n---\n"));
            assert_eq!(
                problems,
                [format!("value needs quoting for yaml: {value}")],
                "{value}"
            );
            assert_eq!(out, Some((fm(vec![("summary", scalar(value))]), 3)));
        }
        // a quote at the end alone, a hash without a space before it and a colon without one after it are plain,
        // and a tab in place of the space is left to render to quote
        for value in ["x'", "x\"", "x#y", "a:b", "-x", "a:\tb", "a\t#b"] {
            let (out, problems) = parsed(&format!("---\nsummary: {value}\n---\n"));
            assert_eq!(problems, Vec::<String>::new(), "{value}");
            assert_eq!(out, Some((fm(vec![("summary", scalar(value))]), 3)));
        }
    }

    #[test]
    fn items_that_need_quoting() {
        let (out, problems) = parsed("---\nlist:\n  - a: b\ntags: [x #y, `z]\n---\n");
        assert_eq!(
            problems,
            [
                "value needs quoting for yaml: a: b",
                "value needs quoting for yaml: x #y",
                "value needs quoting for yaml: `z",
            ]
        );
        assert_eq!(
            out,
            Some((
                fm(vec![
                    ("list", list(&[Some("a: b")])),
                    ("tags", list(&[Some("x #y"), Some("`z")])),
                ]),
                5
            ))
        );
    }

    #[test]
    fn null_and_tilde() {
        let (out, problems) = parsed(concat!(
            "---\n",
            "status: null\n",
            "project: ~\n",
            "list:\n",
            "  - null\n",
            "  - ~\n",
            "  - \"null\"\n",
            "tags: [null, ~, '~']\n",
            "---\n",
        ));
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(
            out,
            Some((
                fm(vec![
                    ("status", Value::Scalar(None)),
                    ("project", Value::Scalar(None)),
                    ("list", list(&[None, None, Some("null")])),
                    ("tags", list(&[None, None, Some("~")])),
                ]),
                9
            ))
        );
    }

    #[test]
    fn duplicate_key() {
        let (out, problems) = parsed("---\ntitle: first\ntags: [a]\ntitle:\n  - second\n---\n");
        assert_eq!(problems, ["duplicate key title"]);
        // the later value wins and keeps the place of the first
        assert_eq!(
            out,
            Some((
                fm(vec![
                    ("title", list(&[Some("second")])),
                    ("tags", list(&[Some("a")])),
                ]),
                6
            ))
        );
    }

    #[test]
    fn unterminated_frontmatter() {
        let (out, problems) = parsed("---\ntitle: x\n");
        assert_eq!(problems, ["unterminated frontmatter"]);
        assert_eq!(out, None);
    }

    #[test]
    fn missing_frontmatter() {
        for text in [
            "title: x\n---\n",
            " ---\n---\n",
            "",
            "---\r\ntitle: x\r\n---\r\n",
        ] {
            let (out, problems) = parsed(text);
            assert_eq!(problems, ["missing frontmatter"], "{text:?}");
            assert_eq!(out, None);
        }
        let mut problems = Vec::new();
        assert_eq!(parse(PATH, &[], &mut problems), None);
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].msg, "missing frontmatter");
    }

    #[test]
    fn unparseable_line() {
        let (out, problems) = parsed("---\nTitle: x\ntitle:x\ntitle: x\nkey-name: y\n---\n");
        assert_eq!(
            problems,
            [
                "unparseable frontmatter line 2: Title: x",
                "unparseable frontmatter line 3: title:x",
                "unparseable frontmatter line 5: key-name: y",
            ]
        );
        assert_eq!(out, Some((fm(vec![("title", scalar("x"))]), 6)));
    }

    #[test]
    fn empty_value() {
        let (out, problems) = parsed("---\nauthors:\ncreated: \t \ntitle: x\n---\n");
        assert_eq!(
            problems,
            ["empty value for authors", "empty value for created"]
        );
        assert_eq!(
            out,
            Some((
                fm(vec![
                    ("authors", Value::List(Vec::new())),
                    ("created", Value::List(Vec::new())),
                    ("title", scalar("x")),
                ]),
                5
            ))
        );
    }

    #[test]
    fn empty_flow_list() {
        let (out, problems) = parsed("---\ntags: []\nother: [ ]\nthird: [,]\n---\n");
        assert_eq!(problems, Vec::<String>::new());
        let empty = || Value::List(Vec::new());
        assert_eq!(
            out,
            Some((
                fm(vec![
                    ("tags", empty()),
                    ("other", empty()),
                    ("third", empty())
                ]),
                5
            ))
        );
    }

    #[test]
    fn unterminated_flow_list() {
        // the list takes every line up to the fence, and its items are still read
        let (out, problems) = parsed("---\ntags: [a, b\ntitle: x\n---\nbody");
        assert_eq!(
            problems,
            [
                "unterminated list for tags",
                "value needs quoting for yaml: b title: x",
            ]
        );
        assert_eq!(
            out,
            Some((
                fm(vec![("tags", list(&[Some("a"), Some("b title: x")]))]),
                4
            ))
        );
    }

    #[test]
    fn trims_unicode_space_and_bom_but_not_nel() {
        let (out, problems) = parsed(concat!(
            "---\n",
            "title: \u{feff}x\u{3000}\n",
            "summary: x\u{85}\n",
            "\u{feff}\n",
            "list:\n",
            "\u{a0}- y\n",
            "other:\u{a0}z\n",
            "\u{85}\n",
            "line: a\r\n",
            "sep: a\u{2028}b\n",
            "---\n",
        ));
        assert_eq!(
            problems,
            [
                "empty value for list",
                "unparseable frontmatter line 6: \u{a0}- y",
                "unparseable frontmatter line 7: other:\u{a0}z",
                "unparseable frontmatter line 8: \u{85}",
                "unparseable frontmatter line 9: line: a\r",
                "unparseable frontmatter line 10: sep: a\u{2028}b",
            ]
        );
        assert_eq!(
            out,
            Some((
                fm(vec![
                    ("title", scalar("x")),
                    ("summary", scalar("x\u{85}")),
                    ("list", Value::List(Vec::new())),
                ]),
                11
            ))
        );
    }

    #[test]
    fn body_start_follows_the_closing_fence() {
        let (out, problems) = parsed("---\n---\n# Heading\n");
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(out, Some((Frontmatter::default(), 2)));
    }

    #[test]
    fn render_writes_fences_and_list_styles() {
        let fm = fm(vec![
            ("title", scalar("Notes")),
            ("tags", list(&[Some("alpha"), Some("beta")])),
            ("authors", list(&[Some("Test Author"), Some("model-1")])),
            ("status", Value::Scalar(None)),
            ("aliases", Value::List(Vec::new())),
            ("labels", Value::List(Vec::new())),
            ("tags_old", list(&[Some("x")])),
        ]);
        assert_eq!(
            render(&fm).unwrap(),
            concat!(
                "---\n",
                "title: Notes\n",
                "tags: [alpha, beta]\n",
                "authors:\n",
                "  - Test Author\n",
                "  - model-1\n",
                "status: null\n",
                "aliases: []\n",
                "labels: []\n",
                "tags_old:\n",
                "  - x\n",
                "---\n",
            )
        );
        assert_eq!(render(&Frontmatter::default()).unwrap(), "---\n---\n");
    }

    #[test]
    fn render_quotes_what_parse_would_change() {
        let cases = [
            ("", "\"\""),
            ("null", "\"null\""),
            ("~", "\"~\""),
            (" a", "\" a\""),
            ("a\t", "\"a\t\""),
            ("a\u{feff}", "\"a\u{feff}\""),
            ("'x'", "\"'x'\""),
            ("x'", "\"x'\""),
            ("\"hi\" there", "\"\\\"hi\\\" there\""),
            ("a: b", "\"a: b\""),
            ("x:", "\"x:\""),
            ("[x", "\"[x\""),
            ("x #y", "\"x #y\""),
            // a backslash takes single quotes, whose only escape is a doubled quote
            ("a\\b: c", "'a\\b: c'"),
            ("it's: \\", "'it''s: \\'"),
            // plain
            ("a\\b", "a\\b"),
            ("say \"hi\" now", "say \"hi\" now"),
            ("x]", "x]"),
            ("a, b", "a, b"),
            ("x\u{85}", "x\u{85}"),
        ];
        for (value, written) in cases {
            let rendered = render(&fm(vec![("summary", scalar(value))])).unwrap();
            assert_eq!(
                rendered,
                format!("---\nsummary: {written}\n---\n"),
                "{value:?}"
            );
        }
    }

    #[test]
    fn render_quotes_brackets_in_a_flow_list() {
        let fm = fm(vec![(
            "tags",
            list(&[
                Some("a"),
                Some("x]"),
                Some("[y"),
                Some(""),
                None,
                Some("null"),
            ]),
        )]);
        assert_eq!(
            render(&fm).unwrap(),
            "---\ntags: [a, \"x]\", \"[y\", \"\", null, \"null\"]\n---\n"
        );
    }

    #[test]
    fn render_quotes_yaml_indicators() {
        let cases = [
            ("- x", "\"- x\""),
            ("-\tx", "\"-\tx\""),
            ("-", "\"-\""),
            ("? x", "\"? x\""),
            ("?", "\"?\""),
            (",x", "\",x\""),
            (", x", "\", x\""),
            // a tab separates a mapping value and starts a comment as a space does
            ("a:\tb", "\"a:\tb\""),
            ("a\t#b", "\"a\t#b\""),
            // plain, since a reader takes them as text
            ("-x", "-x"),
            ("?x", "?x"),
            ("x -", "x -"),
            ("a{b}", "a{b}"),
        ];
        for (value, written) in cases {
            let rendered = render(&fm(vec![("summary", scalar(value))])).unwrap();
            assert_eq!(
                rendered,
                format!("---\nsummary: {written}\n---\n"),
                "{value:?}"
            );
            let rendered = render(&fm(vec![("authors", list(&[Some(value)]))])).unwrap();
            assert_eq!(
                rendered,
                format!("---\nauthors:\n  - {written}\n---\n"),
                "{value:?}"
            );
        }
    }

    #[test]
    fn render_quotes_braces_in_a_flow_list() {
        let fm = fm(vec![(
            "tags",
            list(&[Some("a{b"), Some("c}"), Some("d"), Some("- e")]),
        )]);
        assert_eq!(
            render(&fm).unwrap(),
            "---\ntags: [\"a{b\", \"c}\", d, \"- e\"]\n---\n"
        );
    }

    #[test]
    fn render_writes_tags_with_a_comma_as_block_list() {
        let fm = fm(vec![("tags", list(&[Some("a, b"), Some("c")]))]);
        assert_eq!(render(&fm).unwrap(), "---\ntags:\n  - a, b\n  - c\n---\n");
    }

    #[test]
    fn render_refuses_line_breaks() {
        for brk in ['\n', '\r', '\u{2028}', '\u{2029}'] {
            let value = format!("a{brk}b");
            let expected = format!("Frontmatter value of summary holds a line break: {value:?}");
            for field in [
                Value::Scalar(Some(value.clone())),
                Value::List(vec![Some(value.clone())]),
            ] {
                let err = render(&fm(vec![("summary", field)])).unwrap_err();
                assert_eq!(format!("{err:#}"), expected);
            }
            let tags = fm(vec![("tags", Value::List(vec![Some(value.clone())]))]);
            assert_eq!(
                format!("{:#}", render(&tags).unwrap_err()),
                format!("Frontmatter value of tags holds a line break: {value:?}")
            );
        }
    }

    #[test]
    fn render_refuses_keys_parse_cannot_read() {
        for key in ["", "Title", "key-name", "a b", "x1"] {
            let err = render(&fm(vec![(key, scalar("x"))])).unwrap_err();
            assert_eq!(
                format!("{err:#}"),
                format!("Frontmatter key {key:?} does not match [a-z_]+")
            );
        }
        let twice = fm(vec![("title", scalar("x")), ("title", scalar("y"))]);
        assert_eq!(
            format!("{:#}", render(&twice).unwrap_err()),
            "Duplicate frontmatter key title"
        );
    }

    // every key once, in the order generated, `tags` among them often
    fn frontmatter(text: BoxedStrategy<String>) -> impl Strategy<Value = Frontmatter> {
        let key = prop_oneof![Just("tags".to_owned()), "[a-z_]{1,12}"];
        let scalar = prop_oneof![1 => Just(None), 4 => text.prop_map(Some)].boxed();
        let value = prop_oneof![
            scalar.clone().prop_map(Value::Scalar),
            prop::collection::vec(scalar, 1..=4).prop_map(Value::List),
        ];
        prop::collection::vec((key, value), 0..8).prop_map(|pairs| {
            let mut fm = Frontmatter::default();
            for (key, value) in pairs {
                if !fm.fields.iter().any(|(seen, _)| *seen == key) {
                    fm.fields.push((key, value));
                }
            }
            fm
        })
    }

    fn plain_text() -> BoxedStrategy<String> {
        "[a-z0-9 ./-]{1,20}"
            .prop_filter("needs no quoting", |text| {
                text.trim() == text && text != "null"
            })
            .boxed()
    }

    // printable text without line breaks, weighted towards the characters the parser treats specially
    fn any_text() -> BoxedStrategy<String> {
        let special = prop::sample::select(vec![
            ' ', '\t', '"', '\'', ',', '[', ']', '{', '}', ':', '#', '\\', '~', '-', '?', '|', '`',
            '\u{a0}', '\u{85}', '\u{feff}', '\u{3000}',
        ]);
        let printable = any::<char>().prop_filter("printable", |c| {
            !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}')
        });
        let ch = prop_oneof![3 => special, 2 => printable, 2 => prop::char::range('a', 'z')];
        let words = prop::sample::select(vec!["", "null", "~", "a: b", "x:", "it's", "\"x\""]);
        prop_oneof![
            1 => words.prop_map(str::to_owned),
            6 => prop::collection::vec(ch, 0..16).prop_map(|chars| chars.into_iter().collect()),
        ]
        .boxed()
    }

    fn roundtrip(fm: &Frontmatter) -> Result<(), TestCaseError> {
        let rendered = render(fm).map_err(|err| TestCaseError::fail(format!("{err:#}")))?;
        let lines: Vec<&str> = rendered.split('\n').collect();
        let mut problems = Vec::new();
        let out = parse(PATH, &lines, &mut problems);
        let msgs: Vec<&str> = problems
            .iter()
            .map(|problem| problem.msg.as_str())
            .collect();
        prop_assert_eq!(msgs, Vec::<&str>::new(), "{}", rendered);
        prop_assert_eq!(out, Some((fm.clone(), lines.len() - 1)), "{}", rendered);
        Ok(())
    }

    proptest! {
        #[test]
        fn render_then_parse_roundtrips(fm in frontmatter(plain_text())) {
            roundtrip(&fm)?;
        }

        #[test]
        fn render_then_parse_roundtrips_any_text(fm in frontmatter(any_text())) {
            roundtrip(&fm)?;
        }
    }
}
