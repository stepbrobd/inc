//! Prose warnings for the lines a commit adds

use std::sync::LazyLock;

use pulldown_cmark::{Event, Parser, Tag};
use regex::{Match, Regex};

use crate::config::Prose;
use crate::entry::{SPACE_CLASS, trim, trim_end};

// characters of the line shown before and after a match
const BEFORE: usize = 40;
const AFTER: usize = 30;

static CODE_SPAN: LazyLock<Regex> = LazyLock::new(|| Regex::new("`[^`]*`").expect("valid pattern"));

static SPACED_DASH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!("[^{SPACE_CLASS}] - [^{SPACE_CLASS}]")).expect("valid pattern")
});

// everything up to the last quote marker a line starts with, the list markers between quote markers included
static QUOTE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        "^(?:[{SPACE_CLASS}]*(?:(?:[-*+]|[0-9]+[.)])[{SPACE_CLASS}]+)?>)+"
    ))
    .expect("valid pattern")
});

static SEMICOLON: LazyLock<Regex> = LazyLock::new(|| Regex::new(";").expect("valid pattern"));

/// The warnings for one line, each with its match and the text around it, at most one per rule
///
/// Code spans are blanked first. A line that starts with `|`, a table row, may hold semicolons, and an item of a
/// list may end in one.
pub fn warnings(line: &str, prose: &Prose) -> Vec<String> {
    let text = CODE_SPAN.replace_all(line, "``");
    let text = text.as_ref();
    let mut out = Vec::new();
    let mut at = |found: Option<Match>, what: &str| {
        if let Some(found) = found {
            out.push(format!(
                "{what} \"{}\" in \"{}\"",
                found.as_str(),
                around(text, &found)
            ));
        }
    };
    at(prose.banned.find(text), "banned word");
    for rule in &prose.rules {
        if !rule.unless.as_ref().is_some_and(|re| re.is_match(text)) {
            at(rule.pattern.find(text), &rule.label);
        }
    }
    at(prose.spelled_durations.find(text), "spelled duration");
    at(
        prose.abbreviated_durations.find(text),
        "abbreviated duration",
    );
    at(prose.typographic.find(text), "typographic character");
    // a list marker after quote markers is no dash
    let quote = QUOTE.find(text).map_or(0, |quote| quote.end());
    at(SPACED_DASH.find_at(text, quote), "spaced dash");
    let mut body = trim_end(text);
    let start = trim(body);
    if start.starts_with("- ") {
        body = body.strip_suffix(';').unwrap_or(body);
    }
    if !start.starts_with('|') {
        at(SEMICOLON.find(body), "semicolon");
    }
    out
}

// the match with the characters before and after it
fn around<'a>(text: &'a str, found: &Match) -> &'a str {
    let start = text[..found.start()]
        .char_indices()
        .rev()
        .nth(BEFORE - 1)
        .map_or(0, |(at, _)| at);
    let end = text[found.end()..]
        .char_indices()
        .nth(AFTER)
        .map_or(text.len(), |(at, _)| found.end() + at);
    trim(&text[start..end])
}

/// Whether each line of the markdown `body`, split at newlines, lies in a code block, the fences included
pub fn code_lines(body: &str) -> Vec<bool> {
    let mut code = vec![false; body.split('\n').count()];
    for (event, range) in Parser::new(body).into_offset_iter() {
        if let Event::Start(Tag::CodeBlock(_)) = event {
            let line = |at: usize| body[..at].matches('\n').count();
            // the range may end after the newline of the last line, which is not the next line's
            let last = line(range.end - usize::from(body[range.clone()].ends_with('\n')));
            code[line(range.start)..=last].fill(true);
        }
    }
    code
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::config::Config;

    #[test]
    fn code_follows_commonmark() {
        let body = "a\n````text\n```\nb\n````\nc `x`\n\n- d\n\n  ~~~\n  e\n  ~~~\n- f\n\n```\ng";
        let inside: Vec<&str> = body
            .split('\n')
            .zip(code_lines(body))
            .filter_map(|(line, code)| code.then_some(line))
            .collect();
        assert_eq!(
            inside,
            [
                "````text", "```", "b", "````", "  ~~~", "  e", "  ~~~", "```", "g"
            ]
        );
        assert_eq!(code_lines("```\na\n```\n"), [true, true, true, false]);
        // indented lines are code after a blank one, and not in a list or a paragraph
        assert_eq!(
            code_lines("a\n    b\n\n    c\n\n    d\n\n- e\n\n    f\n"),
            [
                false, false, false, true, true, true, false, false, false, false, false
            ]
        );
        assert_eq!(code_lines(""), [false]);
    }

    #[test]
    fn each_rule_reports_its_match() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki");
        let cfg = Config::load(&root).unwrap();
        for (line, found) in [
            ("A paradigm here.", "banned word \"paradigm\""),
            ("One widget.", "widget standing for a part \"widget\""),
            ("Wait ten minutes.", "spelled duration \"ten minutes\""),
            ("Wait 10 min.", "abbreviated duration \"10 min\""),
            ("An \u{2026} here.", "typographic character \"\u{2026}\""),
            ("> - one - two.", "spaced dash \"e - t\""),
            ("- one; two;", "semicolon \";\""),
        ] {
            let want = format!("{found} in \"{line}\"");
            assert_eq!(warnings(line, &cfg.prose), [want]);
        }
        // code, tables, an exception, the end of a list item and the markers of nested lists
        for line in [
            "`a; b - c`",
            "| a; b |",
            "A widget toolkit.",
            "- one;",
            "> - > - item",
        ] {
            assert_eq!(warnings(line, &cfg.prose), [""; 0], "{line}");
        }
    }
}
