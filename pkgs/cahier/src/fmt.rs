//! Markdown formatting of entries

use std::fmt;
use std::sync::LazyLock;

use anyhow::Context;
use dprint_plugin_markdown::configuration::{Configuration, ConfigurationBuilder, TextWrap};
use dprint_plugin_markdown::{ArenaPool, format_text};
use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd};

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
    /// The body holds `$` and every character that can stand in for it
    NoStandIn,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Refusal::Structure => "formatting would change its structure",
            Refusal::Unstable => "formatting it twice gives two results",
            Refusal::NoStandIn => "it holds $ and every stand-in for it",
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

// characters of the category of `$`, which CommonMark counts as punctuation as it does `$` and which are one column
// wide like it, the first that a body lacks taking its place
fn stand_ins() -> impl Iterator<Item = char> {
    std::iter::once('\u{a4}').chain('\u{20a0}'..='\u{20c0}')
}

fn format_body(body: &str) -> anyhow::Result<Pass> {
    // the formatter reads $...$ as math before code spans, and a backtick inside such a span makes it rewrite the code
    // spans after it, so `$` goes in as another currency symbol, which starts no math
    let stand_in = match body.contains('$') {
        true => match stand_ins().find(|c| !body.contains(*c)) {
            Some(c) => Some(c),
            None => return Ok(Pass::Refused(Refusal::NoStandIn)),
        },
        false => None,
    };
    // a leading blank line keeps the formatter from reading a fence at the top of the body as a frontmatter
    let input = match stand_in {
        Some(c) => format!("\n{}", body.replace('$', c.encode_utf8(&mut [0; 4]))),
        None => format!("\n{body}"),
    };
    let Some(out) = format_text(&input, &CONFIG, &ArenaPool::new(), |_, _, _| Ok(None))
        .context("Cannot format the markdown")?
    else {
        return Ok(Pass::Ignored);
    };
    Ok(Pass::Formatted(match stand_in {
        Some(c) => out.replace(c, "$"),
        None => out,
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

/// The events of `markdown` as GFM with tables, footnotes, strikethrough, task lists and alerts reads it, without
/// what formatting may change
///
/// Outside code blocks a soft break is a space, adjacent text is one text and a run of spaces, tabs and line breaks
/// in it is one space. A code span that wraps onto further lines is read from its source as CommonMark reads it, see
/// [`wrapped_code`]. An indented code block is a fenced one without an info string, which renders the same. Text
/// inside a code block and HTML lines are joined as they are. Everything else compares exactly: code, link targets
/// and titles, HTML, hard breaks, the space beside inline markup, list starts and tightness, and nesting.
fn structure(markdown: &str) -> Vec<Event<'_>> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    let mut out = Vec::new();
    let mut text = String::new();
    let mut code = false;
    let mut quotes = 0;
    for (event, range) in Parser::new_ext(markdown, options).into_offset_iter() {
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
    use proptest::prelude::*;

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
    fn leaves_markdown_fences() {
        for tag in ["md", "markdown"] {
            let text = format!("{FM}\n```{tag}\n#  Title\nwrapped\ntext\n* a\n```\n");
            assert_eq!(formatted(&text), text, "{tag}");
        }
        // a fence inside that never closes stays code, and the outer fence grows past it
        assert_eq!(
            formatted("~~~md\n```\ncode\n~~~\n"),
            "````md\n```\ncode\n````\n"
        );
    }

    #[test]
    fn refuses_to_move_a_quote_out_of_its_item() {
        for text in ["> - item\n>\n>   > quoted\n", "> 1. a\n>    > b\n"] {
            assert_eq!(refused(text), Refusal::Structure, "{text:?}");
        }
    }

    #[test]
    fn refuses_to_pull_a_paragraph_into_a_table() {
        // GFM ends a table in a container at the first line outside the container, and a paragraph follows
        for text in [
            "- | a | b |\n  | - | - |\n  | c | d |\nNext paragraph.\n",
            "> | a | b |\n> | - | - |\n> | c | d |\nNext paragraph.\n",
            // found by the proptest, the line in the quote but outside the item would become a row
            "> 1. | a |\n>    |-|\n>    | a |\n>    | a |\n> a\n",
        ] {
            assert_eq!(refused(text), Refusal::Structure, "{text:?}");
        }
        // outside every container the line is a row of the table, as the formatter keeps it
        assert_eq!(
            formatted("| a | b |\n| - | - |\n| c | d |\nNext paragraph.\n"),
            concat!(
                "| a               | b |\n",
                "| --------------- | - |\n",
                "| c               | d |\n",
                "| Next paragraph. |   |\n",
            )
        );
    }

    #[test]
    fn joins_a_code_span_wrapped_in_a_list_item() {
        assert_eq!(
            formatted("- [ ] Read the `first\n      second` words and `x`.\n"),
            "- [ ] Read the `first second` words and `x`.\n"
        );
        assert_eq!(
            formatted("1. A `long\n   span` and\n   `two\n\t  more` here.\n"),
            "1. A `long span` and `two more` here.\n"
        );
    }

    #[test]
    fn joins_a_code_span_wrapped_in_a_quote() {
        assert_eq!(
            formatted("> A `wrapped\n>    span` here.\n"),
            "> A `wrapped span` here.\n"
        );
        assert_eq!(
            formatted("> - A `wrapped\n>   span` and a lazy `one\nline`.\n"),
            "> - A `wrapped span` and a lazy `one line`.\n"
        );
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

    #[test]
    fn refuses_to_drop_a_hard_break_in_a_heading() {
        assert_eq!(refused("one\\\ntwo\n---\n"), Refusal::Structure);
    }

    #[test]
    fn refuses_to_drop_the_space_before_a_footnote_reference() {
        assert_eq!(refused("`x` [^1]\n\n[^1]: note\n"), Refusal::Structure);
    }

    #[test]
    fn refuses_to_break_a_lowercase_alert() {
        // the formatter joins the marker of a lowercase alert with its text, which GFM then reads as a plain quote
        assert_eq!(refused("> [!note]\n> text\n"), Refusal::Structure);
        let upper = "> [!NOTE]\n> text\n";
        assert_eq!(formatted(upper), upper);
    }

    #[test]
    fn stand_ins_reach_past_the_first_four() {
        let taken = "\u{a4}\u{20b0}\u{20af}\u{20a0}";
        let text = format!("{taken} and $a `$` b `c`\n");
        assert_eq!(formatted(&text), text);
        // whichever stand-in is free, a table is aligned as it is around a letter
        let table = "|q|qb|\n|-|-|\n|qcc|d|\n";
        let all: Vec<char> = stand_ins().collect();
        for at in 0..all.len() {
            let taken: String = all[..at].iter().collect();
            assert_eq!(
                formatted(&format!("{taken}\n\n{}", table.replace('q', "$"))),
                formatted(&format!("{taken}\n\n{table}")).replace('q', "$"),
                "{:?}",
                all[at]
            );
        }
        // with every stand-in taken the text is left as given
        let taken: String = all.iter().collect();
        assert_eq!(refused(&format!("{taken} and $\n")), Refusal::NoStandIn);
    }

    #[test]
    fn verdict_needs_the_same_structure_and_a_fixed_point() {
        assert_eq!(verdict("a\nb\n", "a b\n", "a b\n"), None);
        assert_eq!(verdict("a\n", "b\n", "b\n"), Some(Refusal::Structure));
        assert_eq!(verdict("a\n", "a\n", "a\n\n---\n"), Some(Refusal::Unstable));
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
    fn joins_wrapped_paragraph() {
        let text = format!(
            "{FM}\n# Notes\n\nOne paragraph\nwrapped onto\nthree lines.\n\n- An item\n  wrapped too.\n"
        );
        assert_eq!(
            formatted(&text),
            format!(
                "{FM}\n# Notes\n\nOne paragraph wrapped onto three lines.\n\n- An item wrapped too.\n"
            )
        );
    }

    #[test]
    fn is_idempotent() {
        let text = format!(
            concat!(
                "{}\n",
                "Title\n=====\n\n",
                "* one\n* two\n    * nested\n\n",
                "3) three\n7) four\n\n",
                "|a|b|\n|-|:-:|\n|long cell|x|\n\n",
                "> quoted\ntext\n\n",
                "*emphasis* and __strong__ with a\\\nhard break\n\n",
                "***\n\n",
                "<div>\n  <p>html</p>\n</div>\n\n\n\n",
                "Text [a link]( https://example.com/x ) here.\n",
            ),
            FM
        );
        let once = formatted(&text);
        assert_ne!(once, text);
        assert_eq!(formatted(&once), once);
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
    fn one_blank_line_below_the_frontmatter() {
        for gap in ["", "\n", "\n\n\n"] {
            let text = format!("{FM}{gap}# Notes\n");
            assert_eq!(formatted(&text), format!("{FM}\n# Notes\n"), "{gap:?}");
        }
    }

    #[test]
    fn a_fence_below_the_frontmatter_is_body() {
        // a thematic break and a setext heading, which a formatter could take for a second frontmatter
        let text = format!("{FM}---\ntext\n---\n");
        assert_eq!(formatted(&text), format!("{FM}\n---\n\n## text\n"));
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
        // a stand-in the text holds already is left as it is, and the next one takes the place of the dollar
        let text = "\u{a4} and $a `$` b `c`\n";
        assert_eq!(formatted(text), text);
        // a dollar is one column wide in a table, as a letter is
        let table = "|q|qb|\n|-|-|\n|qcc|d|\n";
        assert_eq!(
            formatted(&table.replace('q', "$")),
            formatted(table).replace('q', "$")
        );
    }

    #[test]
    fn ignore_file_directive_leaves_the_text() {
        let text = format!(
            "{FM}\n<!-- dprint-ignore-file -->\n\n#  Notes\nwrapped\nline at $a `$` b `c`\n"
        );
        assert_eq!(formatted(&text), text);
    }

    #[test]
    fn blocks_nested_too_deep_are_an_error() {
        let text = format!("{FM}\n{} x\n", ">".repeat(100));
        let err = format!("{:#}", format_markdown(&text).unwrap_err());
        assert!(err.starts_with("Cannot format the markdown: "), "{err}");
    }

    #[test]
    fn text_without_frontmatter_is_formatted_whole() {
        assert_eq!(formatted("#  Title\n\nA\nb.\n"), "# Title\n\nA b.\n");
        // a first line other than the fence is no frontmatter
        let text = "--- \ntitle:  x\n---\n";
        assert!(!formatted(text).starts_with("--- \n"), "{text:?}");
        assert_eq!(formatted(""), "");
    }

    // a few words and inline markup, `$` among them, joined by spaces and line breaks
    fn inline() -> BoxedStrategy<String> {
        let word = prop::sample::select(vec![
            "a", "word", "$", "$x", "x$", "`c`", "`$`", "`a  b`", "*e*", "_e_", "**s**", "~~d~~",
            "[l](u)", "<b>", "\\$", "\\*", "|", "[^1]", "#", "1.", "-", "\\",
        ]);
        let gap = prop::sample::select(vec![" ", " ", "  ", "\n"]);
        prop::collection::vec((word, gap), 1..7)
            .prop_map(|parts| {
                let mut out = String::new();
                for (word, gap) in parts {
                    out.push_str(word);
                    out.push_str(gap);
                }
                out.trim_end().to_owned()
            })
            .boxed()
    }

    fn cell() -> impl Strategy<Value = String> {
        prop::sample::select(vec!["a", "$", "`x`", "long cell", "*e*", "\\|", ""])
            .prop_map(str::to_owned)
    }

    // `block` with each line behind `first` on the first line and `rest` on the others, blank lines kept bare
    fn nest(block: &str, first: &str, rest: &str) -> String {
        block
            .split('\n')
            .enumerate()
            .map(|(at, line)| match (at, line.is_empty()) {
                (0, _) => format!("{first}{line}"),
                (_, true) => rest.trim_end().to_owned(),
                (_, false) => format!("{rest}{line}"),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    // paragraphs, headings, tables, fences and breaks, inside lists and quotes up to two deep
    fn block() -> BoxedStrategy<String> {
        let table = (1..4usize, prop::collection::vec(cell(), 9)).prop_map(|(cols, cells)| {
            let row = |cells: &[String]| format!("| {} |", cells.join(" | "));
            let rows: Vec<String> = cells.chunks(cols).take(3).map(row).collect();
            let delimiter = format!("|{}", "-|".repeat(cols));
            format!("{}\n{delimiter}\n{}", rows[0], rows[1..].join("\n"))
        });
        let fence = (
            prop::sample::select(vec!["```", "~~~"]),
            prop::sample::select(vec!["", "md", "text"]),
            prop::collection::vec(
                prop::sample::select(vec!["x  =  $1", "  indented", "", "```", "* item"]),
                0..3,
            ),
        )
            .prop_map(|(fence, tag, lines)| {
                let lines: Vec<&str> = lines.into_iter().filter(|line| *line != fence).collect();
                format!(
                    "{fence}{tag}\n{}{fence}",
                    lines.iter().map(|l| format!("{l}\n")).collect::<String>()
                )
            });
        let leaf = prop_oneof![
            4 => inline(),
            1 => inline().prop_map(|text| format!("# {}", text.replace('\n', " "))),
            1 => inline().prop_map(|text| format!("{text}\n---")),
            2 => table,
            1 => fence,
            1 => Just("***".to_owned()),
        ];
        leaf.prop_recursive(2, 12, 3, |inner| {
            let blocks =
                prop::collection::vec((inner, prop::sample::select(vec!["\n\n", "\n"])), 1..3)
                    .prop_map(|blocks| {
                        let mut out = String::new();
                        for (block, gap) in blocks {
                            out.push_str(&block);
                            out.push_str(gap);
                        }
                        out.trim_end().to_owned()
                    });
            prop_oneof![
                blocks.clone().prop_map(|text| nest(&text, "- ", "  ")),
                blocks.clone().prop_map(|text| nest(&text, "1. ", "   ")),
                blocks.prop_map(|text| nest(&text, "> ", "> ")),
            ]
        })
        .boxed()
    }

    fn document() -> impl Strategy<Value = String> {
        prop::collection::vec((block(), prop::sample::select(vec!["\n\n", "\n"])), 1..5).prop_map(
            |blocks| {
                let mut out = format!("{FM}\n");
                for (block, gap) in blocks {
                    out.push_str(&block);
                    out.push_str(gap);
                }
                out
            },
        )
    }

    proptest! {
        #[test]
        fn formatting_settles_and_keeps_structure(text in document()) {
            let once = format_markdown(&text).unwrap();
            let twice = format_markdown(&once.text).unwrap();
            prop_assert_eq!(&twice.text, &once.text, "{:?}", text);
            prop_assert_eq!(structure(split(&text).1), structure(split(&once.text).1), "{:?}", text);
            prop_assert_eq!(text.matches('$').count(), once.text.matches('$').count(), "{:?}", text);
            prop_assert!(once.text.starts_with(FM));
        }
    }
}
