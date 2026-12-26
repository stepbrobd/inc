//! Markdown formatting of entries

use std::fmt;
use std::sync::LazyLock;

use anyhow::Context;
use dprint_plugin_markdown::configuration::{Configuration, ConfigurationBuilder, TextWrap};
use dprint_plugin_markdown::{ArenaPool, format_text};
use pulldown_cmark::{CodeBlockKind, CowStr, Event, Parser, Tag, TagEnd};

use crate::entry::GFM;
use crate::entry::frontmatter::FENCE;

static CONFIG: LazyLock<Configuration> = LazyLock::new(|| {
    ConfigurationBuilder::new()
        .text_wrap(TextWrap::Never)
        // the content of a code block stays as written, a markdown one included, which the formatter would format
        // itself, and its indentation and blank lines
        .code_block_skip_format(true)
        .code_block_preserve_indentation(true)
        .code_block_preserve_blank_lines(true)
        .build()
});

/// The result of [`format_markdown`]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formatted {
    /// The formatted text, or the text as given when formatting was refused
    pub text: String,
    /// Why the text was left as given, `None` when it was formatted
    pub refused: Option<Refusal>,
}

/// Why [`format_markdown`] left a text as given
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The formatted body would parse to other blocks or inlines than the body as given
    Structure,
    /// Formatting the formatted body once more would change it again
    Unstable,
    /// The body holds `$` and the character that stands in for it
    NoStandIn,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::Structure => "formatting would change its structure",
            Refusal::Unstable => "formatting it twice gives two results",
            Refusal::NoStandIn => "it holds both $ and U+00A4, which stands in for it",
        })
    }
}

/// Formats `text` with each paragraph on one line, leaving the frontmatter and the content of code blocks as written
///
/// The frontmatter is the one the entry check reads, from a first line `---` to the next line `---`, and it is kept
/// byte for byte. The body below it is formatted as a document of its own and starts one blank line below the closing
/// fence. Text without a frontmatter is formatted whole, and a first line that is not exactly `---` is body. A `$` is
/// text and never starts math, as in CommonMark. Text with the formatter's ignore-file directive comes back as it is.
///
/// The formatted body has to parse as GFM to the same blocks and inlines as the body as given, up to soft breaks and
/// runs of whitespace in text, and formatting it once more has to give the same bytes. Otherwise the text comes back
/// as given with the reason in [`Formatted::refused`]. Fails on blocks nested deeper than the formatter reads.
pub fn format_markdown(text: &str) -> anyhow::Result<Formatted> {
    let (head, body) = split(text);
    let as_given = |refused| Formatted {
        text: text.to_owned(),
        refused,
    };
    let first = match format_body(body)? {
        Pass::Formatted(first) => first,
        Pass::Ignored => return Ok(as_given(None)),
        Pass::Refused(why) => return Ok(as_given(Some(why))),
    };
    let second = match format_body(&first)? {
        Pass::Formatted(second) => second,
        // the formatted body holds the characters and directives of the body, so neither is reached
        Pass::Ignored | Pass::Refused(_) => return Ok(as_given(Some(Refusal::Unstable))),
    };
    if let Some(why) = verdict(body, &first, &second) {
        return Ok(as_given(Some(why)));
    }
    let mut out = head.to_owned();
    if !head.is_empty() && !head.ends_with('\n') {
        out.push('\n');
    }
    if !first.is_empty() {
        if !head.is_empty() {
            out.push('\n');
        }
        out.push_str(&first);
    }
    Ok(Formatted {
        text: out,
        refused: None,
    })
}

// one run of the formatter over a body
enum Pass {
    Formatted(String),
    /// The body holds the ignore-file directive
    Ignored,
    Refused(Refusal),
}

// takes the place of `$`, since CommonMark counts it as punctuation too and it is one column wide as well
const STAND_IN: &str = "\u{a4}";

fn format_body(body: &str) -> anyhow::Result<Pass> {
    // the formatter reads $...$ as math before code spans, and a backtick inside such a span makes it rewrite the code
    // spans after it, so `$` goes in as another currency symbol, which starts no math
    let dollar = body.contains('$');
    if dollar && body.contains(STAND_IN) {
        return Ok(Pass::Refused(Refusal::NoStandIn));
    }
    // a leading blank line keeps the formatter from reading a fence at the top of the body as a frontmatter
    let input = format!("\n{}", body.replace('$', STAND_IN));
    let Some(out) = format_text(&input, &CONFIG, &ArenaPool::new(), |_, _, _| Ok(None))
        .context("Cannot format the markdown")?
    else {
        return Ok(Pass::Ignored);
    };
    Ok(Pass::Formatted(if dollar {
        out.replace(STAND_IN, "$")
    } else {
        out
    }))
}

// why `first`, `body` formatted once, may not replace it, given `second`, `first` formatted once more
fn verdict(body: &str, first: &str, second: &str) -> Option<Refusal> {
    if structure(body) != structure(first) {
        Some(Refusal::Structure)
    } else if first != second {
        Some(Refusal::Unstable)
    } else {
        None
    }
}

/// The events of `markdown` read as [`GFM`], without what formatting may change
///
/// Outside code blocks a soft break is a space, adjacent text is one text and a run of spaces, tabs and line breaks
/// in it is one space. A code span that wraps onto further lines is read from its source as CommonMark reads it, see
/// [`wrapped_code`]. An indented code block is a fenced one without an info string, which renders the same. Text
/// inside a code block and HTML lines are joined as they are. Everything else compares exactly: code, link targets
/// and titles, HTML, hard breaks, the space beside inline markup, list starts and tightness, and nesting.
fn structure(markdown: &str) -> Vec<Event<'_>> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut code = false;
    let mut quotes = 0;
    for (event, range) in Parser::new_ext(markdown, GFM).into_offset_iter() {
        let event = match event {
            Event::Text(t) if !code => {
                text.push_str(&t);
                continue;
            }
            Event::SoftBreak => {
                text.push(' ');
                continue;
            }
            Event::Code(content) => match wrapped_code(&markdown[range], quotes) {
                Some(read) => Event::Code(read.into()),
                None => Event::Code(content),
            },
            Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => {
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(CowStr::Borrowed(""))))
            }
            event => event,
        };
        flush(&mut text, &mut out);
        match &event {
            Event::Start(Tag::CodeBlock(_)) => code = true,
            Event::End(TagEnd::CodeBlock) => code = false,
            Event::Start(Tag::BlockQuote(_)) => quotes += 1,
            Event::End(TagEnd::BlockQuote(_)) => quotes -= 1,
            _ => {}
        }
        // the parser splits code and html into pieces of its choosing
        match (out.last_mut(), event) {
            (Some(Event::Text(prev)), Event::Text(next)) => *prev = format!("{prev}{next}").into(),
            (Some(Event::Html(prev)), Event::Html(next)) => *prev = format!("{prev}{next}").into(),
            (_, event) => out.push(event),
        }
    }
    flush(&mut text, &mut out);
    out
}

/// The content of the code span written as `source`, its backticks included, when it wraps onto further lines inside
/// `quotes` open block quotes, `None` for a span on one line
///
/// CommonMark strips the container prefixes and the leading whitespace of each continuation line of a paragraph and
/// reads a line ending in a span as a space, where the parser keeps the indentation past the container. Each line
/// ending, together with the spaces, tabs and up to `quotes` quote markers after it, is therefore one space, and then
/// one space comes off each end when both ends have one and the content is not spaces alone. Spaces within a line
/// stay as written. A `>` past the markers of the open quotes is text, which misreads only a lazy continuation line
/// whose text starts with `>` after an indentation of four or more.
fn wrapped_code(source: &str, quotes: usize) -> Option<String> {
    let ticks = source.len() - source.trim_start_matches('`').len();
    let inner = source.get(ticks..source.len().checked_sub(ticks)?)?;
    if ticks == 0 || !source[ticks..].ends_with(&source[..ticks]) || !inner.contains(['\n', '\r']) {
        return None;
    }
    let mut read = String::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\n' && c != '\r' {
            read.push(c);
            continue;
        }
        if c == '\r' {
            chars.next_if_eq(&'\n');
        }
        let mut markers = 0;
        while let Some(next) = chars.next_if(|next| match next {
            ' ' | '\t' => true,
            '>' => markers < quotes,
            _ => false,
        }) {
            markers += usize::from(next == '>');
        }
        read.push(' ');
    }
    if read.len() >= 2
        && read.starts_with(' ')
        && read.ends_with(' ')
        && read.bytes().any(|b| b != b' ')
    {
        read = read[1..read.len() - 1].to_owned();
    }
    Some(read)
}

// moves the text gathered outside code blocks to `out`, each run of whitespace as one space
fn flush(text: &mut String, out: &mut Vec<Event<'_>>) {
    if text.is_empty() {
        return;
    }
    let mut collapsed = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        let blank = matches!(c, ' ' | '\t' | '\n' | '\r');
        if !blank {
            collapsed.push(c);
        } else if !space {
            collapsed.push(' ');
        }
        space = blank;
    }
    out.push(Event::Text(collapsed.into()));
    text.clear();
}

// the frontmatter with the newline after its closing fence, and the rest, or an empty frontmatter
fn split(text: &str) -> (&str, &str) {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines
        .next()
        .filter(|line| line.strip_suffix('\n') == Some(FENCE))
    else {
        return ("", text);
    };
    let mut end = first.len();
    for line in lines {
        end += line.len();
        if line.strip_suffix('\n').unwrap_or(line) == FENCE {
            return text.split_at(end);
        }
    }
    ("", text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FM: &str = "---\ntitle: Notes\nkind: fact\n---\n";

    fn formatted(text: &str) -> String {
        let out = format_markdown(text).unwrap();
        assert_eq!(out.refused, None, "{text:?}");
        out.text
    }

    // the reason `text` is left as given, which it must be
    fn refused(text: &str) -> Refusal {
        let out = format_markdown(text).unwrap();
        assert_eq!(out.text, text);
        out.refused
            .unwrap_or_else(|| panic!("{text:?} was formatted"))
    }

    #[test]
    fn spaces_inside_a_code_span_still_count() {
        assert!(!same("`a  b`\n", "`a b`\n"));
        // a wrapped span keeps the spaces on each of its lines
        assert!(!same("- `a\n  b  c`\n", "- `a b c`\n"));
        assert!(same("- `a\n  b  c`\n", "- `a b  c`\n"));
        assert!(!same("- `a  \n  b`\n", "- `a b`\n"));
        // the markers of the open quotes, a lazy line without them included, and a `>` past them is text
        assert!(same("> > `a\n> >  b`\n", "> > `a b`\n"));
        assert!(same("> > `a\n>  b`\n", "> > `a b`\n"));
        assert!(same("> `a\n>     >b`\n", "> `a >b`\n"));
        assert!(same("`a\n    >b`\n", "`a >b`\n"));
        assert!(!same("`a\n    >b`\n", "`a b`\n"));
        // the code of a block keeps every line as written
        assert!(!same(
            "- ```\n  a\n    b\n  ```\n",
            "- ```\n  a\n  b\n  ```\n"
        ));
    }

    // the structure of `a` and of `b` compared
    fn same(a: &str, b: &str) -> bool {
        structure(a) == structure(b)
    }

    #[test]
    fn structure_ignores_what_formatting_may_change() {
        // a soft break is a space, runs of whitespace are one, and text split by the parser is one text
        assert!(same("a  b\nc *d*\n", "a b c *d*\n"));
        assert!(same("a\\*b\n", "a*b\n"));
        assert!(same("a [b]\n", "a \\[b\\]\n"));
        // the markers of lists, emphasis, headings, breaks and fences
        assert!(same("* a\n* b\n", "- a\n- b\n"));
        assert!(same("*a* __b__\n", "_a_ **b**\n"));
        assert!(same("T\n=\n", "# T\n"));
        assert!(same("a  \nb\n", "a\\\nb\n"));
        assert!(same("~~~rust\nx\n~~~\n", "```rust\nx\n```\n"));
        // an indented code block renders as a fence without an info string
        assert!(same("    x\n", "```\nx\n```\n"));
        // table padding
        assert!(same(
            "|a|b|\n|-|-|\n|c|d|\n",
            "| a | b |\n| - | - |\n| c | d |\n"
        ));
    }

    #[test]
    fn structure_keeps_what_formatting_must_not_change() {
        for (a, b) in [
            // code content, link targets, html and hard breaks
            ("`a  b`\n", "`a b`\n"),
            ("```\na  b\n```\n", "```\na b\n```\n"),
            ("[a](x)\n", "[a](y)\n"),
            ("[a](x \"t\")\n", "[a](x)\n"),
            ("<div>\n  x\n</div>\n", "<div>\nx\n</div>\n"),
            ("a <b>x</b>\n", "a <b> x</b>\n"),
            ("a\\\nb\n", "a\nb\n"),
            // a space next to inline markup
            ("a `x` [^1]\n\n[^1]: n\n", "a `x`[^1]\n\n[^1]: n\n"),
            ("a *b*\n", "a*b*\n"),
            // nesting, ordered starts and tight against loose lists
            ("> - a\n>\n>   > b\n", "> - a\n>\n> > b\n"),
            ("3. a\n", "1. a\n"),
            ("- a\n- b\n", "- a\n\n- b\n"),
            ("# a\n", "## a\n"),
            ("- [ ] a\n", "- [x] a\n"),
        ] {
            assert!(!same(a, b), "{a:?} and {b:?}");
        }
    }

    #[test]
    fn leaves_code_blocks() {
        let text = format!(
            concat!(
                "{}\n",
                "# Code\n\n",
                "```text\n\n  indented\n  both lines   \n\ttab\n\n```\n\n",
                "```\nlong line that runs past every line width a formatter could choose for prose, and on\n```\n\n",
                "- An item\n\n  ```toml\n    [a]\n    b = 1\n  ```\n\n",
                "Indented code:\n\n    x  =  1\n\n        y\n",
            ),
            FM
        );
        assert_eq!(formatted(&text), text);
    }

    #[test]
    fn keeps_frontmatter_bytes() {
        for fm in [
            "---\n---\n",
            "---\ntitle:  x  \n\n\t\n---\n",
            "---\ntags: [a,\n  b]\n...\nkind:\tfact\n---\n",
            "---\n# not a heading\n- not an item\n---\n",
        ] {
            let text = format!("{fm}\n#  Title\n");
            assert_eq!(formatted(&text), format!("{fm}\n# Title\n"), "{fm:?}");
        }
        // the frontmatter of a file without a body comes back as written
        assert_eq!(formatted("---\ntitle:  x\n---\n"), "---\ntitle:  x\n---\n");
        assert_eq!(formatted("---\ntitle:  x\n---"), "---\ntitle:  x\n---\n");
    }

    #[test]
    fn dollar_signs_are_text() {
        // a formatter that reads $...$ as math would merge the two code spans after the dollar
        for text in [
            "Set $a `$` b `c` here.\n",
            "From $HOME (see `$HOME/x`) to `y`.\n",
            "Escaped \\$a `$` b `c` and \\\\$ too.\n",
            "Prices $5 and $6, with `x` and `y`.\n",
        ] {
            assert_eq!(formatted(text), text, "{text:?}");
        }
        // the dollar parses as the punctuation it is, so emphasis beside it is still emphasis
        assert_eq!(formatted("$*x* and *y*$\n"), "$_x_ and _y_$\n");
        assert_eq!(formatted("$x\nand y$\n"), "$x and y$\n");
        // the stand-in is left as it is without a dollar, and the two together are refused
        assert_eq!(formatted("\u{a4}  5\n"), "\u{a4} 5\n");
        assert_eq!(refused("\u{a4}  5 and $\n"), Refusal::NoStandIn);
        // a dollar is one column wide in a table, as a letter is
        let table = "|q|qb|\n|-|-|\n|qcc|d|\n";
        assert_eq!(
            formatted(&table.replace('q', "$")),
            formatted(table).replace('q', "$")
        );
    }

    #[test]
    fn joins_wrapped_text_and_code_spans() {
        for (text, want) in [
            (
                "One\nwrapped\n\n- An item\n  too.\n",
                "One wrapped\n\n- An item too.\n",
            ),
            (
                "- [ ] A `first\n      second` `x`.\n",
                "- [ ] A `first second` `x`.\n",
            ),
            ("> A `wrapped\n>    span`.\n", "> A `wrapped span`.\n"),
            (
                "> - A `one\n>   two` `three\nfour`.\n",
                "> - A `one two` `three four`.\n",
            ),
            // a fence inside that never closes stays code, and the outer fence grows past it
            ("~~~md\n```\ncode\n~~~\n", "````md\n```\ncode\n````\n"),
            // a thematic break and a setext heading, no second frontmatter
            ("---\ntext\n---\n", "---\n\n## text\n"),
        ] {
            assert_eq!(formatted(&format!("{FM}{text}")), format!("{FM}\n{want}"));
        }
        // a first line other than the fence is no frontmatter
        assert_eq!(formatted("#  Title\n\nA\nb.\n"), "# Title\n\nA b.\n");
        let ignored = format!("{FM}\n<!-- dprint-ignore-file -->\n\n#  Notes\nwrapped\nline\n");
        assert_eq!(formatted(&ignored), ignored);
    }

    // where the formatter itself would change what the text means
    #[test]
    fn refuses_to_change_the_structure() {
        for text in [
            // a quote moves out of its item
            "> - item\n>\n>   > quoted\n",
            "> 1. a\n>    > b\n",
            // GFM ends a table in a container at the first line outside it, and a paragraph follows
            "- | a | b |\n  | - | - |\n  | c | d |\nNext paragraph.\n",
            "> 1. | a |\n>    |-|\n>    | a |\n>    | a |\n> a\n",
            // a hard break in a heading, the space before a footnote reference and a lowercase alert are lost
            "one\\\ntwo\n---\n",
            "`x` [^1]\n\n[^1]: note\n",
            "> [!note]\n> text\n",
        ] {
            assert_eq!(refused(text), Refusal::Structure, "{text:?}");
        }
    }

    #[test]
    fn verdict_needs_the_same_structure_and_a_fixed_point() {
        assert_eq!(verdict("a\nb\n", "a b\n", "a b\n"), None);
        assert_eq!(verdict("a\n", "b\n", "b\n"), Some(Refusal::Structure));
        assert_eq!(verdict("a\n", "a\n", "a\n\n"), Some(Refusal::Unstable));
    }
}
