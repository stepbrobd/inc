//! The restricted frontmatter of an entry, one scalar or one list of scalars per key and nothing else of YAML

use std::sync::LazyLock;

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

// a plain scalar starting with one of these needs quotes
const FLAGGED_FIRST: [char; 15] = [
    '[', ']', '{', '}', '*', '&', '!', '%', '@', '`', '#', '|', '>', '\'', '"',
];

static KEY_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([a-z_]+):(?:[ \t]+([^\n\r\x{2028}\x{2029}]*))?$").expect("valid pattern")
});

static ITEM: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[ \t]+-[ \t]+").expect("valid pattern"));

/// Parses the frontmatter at the top of `lines` and returns it with the 0-based index of the line where the body starts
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

#[cfg(test)]
mod tests {
    use super::*;

    // the fields as `key=value` with `~` for null, the line where the body starts, and the problems
    fn read(text: &str) -> (String, Option<usize>, Vec<String>) {
        let lines: Vec<&str> = text.split('\n').collect();
        let mut problems = Vec::new();
        let out = parse("a.md", &lines, &mut problems);
        let show = |scalar: &Scalar| scalar.clone().unwrap_or("~".to_owned());
        let field = |(key, value): &(String, Value)| match value {
            Value::Scalar(scalar) => format!("{key}={}", show(scalar)),
            Value::List(items) => {
                let items: Vec<String> = items.iter().map(show).collect();
                format!("{key}=[{}]", items.join("|"))
            }
        };
        let fields = out.iter().flat_map(|(fm, _)| fm.fields.iter().map(field));
        (
            fields.collect::<Vec<_>>().join(" "),
            out.as_ref().map(|(_, body)| *body),
            problems.into_iter().map(|problem| problem.msg).collect(),
        )
    }

    #[test]
    fn fields_are_read_past_every_problem() {
        let quoting = |value: &str| format!("value needs quoting for yaml: {value}");
        let line = |n: usize, text: &str| format!("unparseable frontmatter line {n}: {text}");
        let cases = [
            // lists as items and in brackets, which may spread over lines
            ("a:\n  - x y\n\t-\tz\n  \nb: c", "a=[x y|z] b=c", vec![]),
            (
                "a: [ x , y,\n  z ]\nb: [,]\nc: []",
                "a=[x|y|z] b=[] c=[]",
                vec![],
            ),
            // quotes keep what would need them, and a comma splits before they are read
            (r#"a: "x: \"y\" z""#, "a=x: \"y\" z", vec![]),
            (
                "a: 'it''s: x'\nb: ['#c', \"\"]",
                "a=it's: x b=[#c|]",
                vec![],
            ),
            ("a: null\nb: [~, 'null']", "a=~ b=[~|null]", vec![]),
            // the later value wins and keeps the place of the first
            (
                "a: x\nb: y\na:\n  - z",
                "a=[z] b=y",
                vec!["duplicate key a".to_owned()],
            ),
            ("a:\nb: x", "a=[] b=x", vec!["empty value for a".to_owned()]),
            (
                "A: x\na:x\na-b: y\na: z",
                "a=z",
                vec![line(2, "A: x"), line(3, "a:x"), line(4, "a-b: y")],
            ),
            // an unterminated list takes every line up to the fence
            (
                "a: [x, y\nb: z",
                "a=[x|y b: z]",
                vec!["unterminated list for a".to_owned(), quoting("y b: z")],
            ),
            // values lose Unicode space and a byte order mark, while a carriage return makes no key line
            (
                "a: \u{feff}x\u{3000}\nb: y\r",
                "a=x",
                vec![line(3, "b: y\r")],
            ),
        ];
        for (text, fields, problems) in cases {
            let body = Some(text.split('\n').count() + 2);
            let want = (fields.to_owned(), body, problems);
            assert_eq!(read(&format!("---\n{text}\n---\nbody")), want, "{text:?}");
        }
    }

    #[test]
    fn a_missing_fence_reads_nothing() {
        for (text, problem) in [
            ("a: x\n---\n", "missing frontmatter"),
            (" ---\n---\n", "missing frontmatter"),
            ("---\r\na: x\r\n---\r\n", "missing frontmatter"),
            ("---\na: x\n", "unterminated frontmatter"),
        ] {
            let want = (String::new(), None, vec![problem.to_owned()]);
            assert_eq!(read(text), want, "{text:?}");
        }
    }

    #[test]
    fn values_that_need_quoting() {
        let flagged = [
            "]x", "{x", "}x", "*x", "&x", "!x", "%x", "@x", "`x", "#x", "|x", ">x", "'x", "\"x",
            "x #y", "x:", "x: y",
        ];
        // a quote at the end alone, a hash without a space before it and a colon without one after it are plain
        let plain = ["x'", "x\"", "x#y", "a:b", "-x", "a:\tb", "a\t#b"];
        for (values, count) in [(&flagged[..], 1), (&plain[..], 0)] {
            for value in values {
                let (fields, _, problems) = read(&format!("---\na: {value}\n---\n"));
                assert_eq!((fields, problems.len()), (format!("a={value}"), count));
            }
        }
    }
}
