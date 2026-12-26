//! Sections of an entry's body at its headings, their ids and their chunks

use std::collections::HashMap;
use std::sync::LazyLock;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use regex::Regex;
use serde::Serialize;

use crate::entry::trim;

// the id of the text before the first heading
const TOP: &str = "top";

// what an anchor drops, everything but letters, marks, decimal digits, connector punctuation, spaces and hyphens
static DROPPED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{M}\p{Nd}\p{Pc} -]").expect("valid pattern"));

/// The lines from one heading to the next, or the text before the first heading
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Section {
    /// The anchor of the heading, `top` for the text before the first heading
    pub id: String,
    /// The text of the heading and of the headings it sits below, outermost first, empty for `top`
    pub heading_path: Vec<String>,
    /// First line, counted from 1
    pub start: usize,
    /// Last line, inclusive
    pub end: usize,
}

/// A run of a section's lines that ends at a blank line or at the end of the section
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    pub section_id: String,
    /// First line, counted from 1
    pub start: usize,
    /// Last line, inclusive
    pub end: usize,
}

/// The sections of the body that starts at the 0-based index `body_start` into `lines`, in order, covering every line
///
/// Headings are those of CommonMark, so a `#` line in a fenced or indented code block is none, while a setext heading
/// or one in a quote or a list is one. Text before the first heading is the section `top`, and blank lines alone
/// there belong to the first heading's section. Ids are the anchors GitHub gives the headings, see [`slug`], made
/// unique as GitHub does: a repeat gets `-1`, `-2` and so on, skipping ids already taken, and `top` counts as taken
/// when the section exists.
pub fn split(lines: &[&str], body_start: usize) -> Vec<Section> {
    let body = &lines[body_start..];
    let headings = headings(body);
    let first = headings.first().map_or(body.len(), |h| h.line);
    let has_top = body[..first].iter().any(|line| !trim(line).is_empty())
        || (headings.is_empty() && !body.is_empty());
    let mut taken = HashMap::new();
    let mut starts = Vec::new();
    if has_top {
        taken.insert(TOP.to_owned(), 0);
        starts.push((0, TOP.to_owned(), Vec::new()));
    }
    let mut path: Vec<(HeadingLevel, String)> = Vec::new();
    for (i, heading) in headings.into_iter().enumerate() {
        while path
            .last()
            .is_some_and(|(level, _)| *level >= heading.level)
        {
            path.pop();
        }
        let id = unique(slug(&heading.text), &mut taken);
        path.push((heading.level, heading.text));
        let start = if i == 0 && !has_top { 0 } else { heading.line };
        starts.push((start, id, path.iter().map(|(_, t)| t.clone()).collect()));
    }
    let ends: Vec<usize> = starts
        .iter()
        .skip(1)
        .map(|(start, ..)| *start)
        .chain([body.len()])
        .collect();
    starts
        .into_iter()
        .zip(ends)
        .map(|((start, id, heading_path), end)| Section {
            id,
            heading_path,
            start: body_start + start + 1,
            end: body_start + end,
        })
        .collect()
}

/// The anchor GitHub gives a heading whose rendered text is `heading`, before repeats get their suffix
///
/// The text is lowercased, everything but letters, marks, decimal digits, connector punctuation such as `_`, spaces and
/// `-` is dropped, and each space becomes a `-`.
pub fn slug(heading: &str) -> String {
    DROPPED
        .replace_all(&heading.to_lowercase(), "")
        .replace(' ', "-")
}

/// The chunks of `section`, each of at most `max_bytes` unless it is a single longer line
///
/// When the next line would take a chunk past `max_bytes`, the chunk ends at its last blank line, or before that line
/// when it has none. Sizes count a newline after every line.
pub fn chunks(lines: &[&str], section: &Section, max_bytes: usize) -> Vec<Chunk> {
    let chunk = |start, end| Chunk {
        section_id: section.id.clone(),
        start,
        end,
    };
    let mut out = Vec::new();
    let mut start = section.start;
    let mut size = 0;
    // the last blank line of the open chunk and the size up to it
    let mut blank = None;
    for n in section.start..=section.end {
        let line = lines[n - 1];
        // twice at most, since the cut at a blank line may leave too much before this line
        while size + line.len() + 1 > max_bytes && start < n {
            let (at, upto) = blank.take().unwrap_or((n - 1, size));
            out.push(chunk(start, at));
            start = at + 1;
            size -= upto;
        }
        size += line.len() + 1;
        if trim(line).is_empty() {
            blank = Some((n, size));
        }
    }
    out.push(chunk(start, section.end));
    out
}

struct Heading {
    /// Index into the body of the line the heading starts on
    line: usize,
    level: HeadingLevel,
    /// The rendered text, without markup
    text: String,
}

fn headings(body: &[&str]) -> Vec<Heading> {
    let text = body.join("\n");
    // the byte offset where each line starts
    let mut starts = vec![0];
    starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
    let mut out = Vec::new();
    let mut open: Option<Heading> = None;
    // tables keep a rule below a table from making its rows a setext heading
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    for (event, range) in Parser::new_ext(&text, options).into_offset_iter() {
        match (event, &mut open) {
            (Event::Start(Tag::Heading { level, .. }), _) => {
                open = Some(Heading {
                    line: starts.partition_point(|&s| s <= range.start) - 1,
                    level,
                    text: String::new(),
                });
            }
            (Event::Text(t) | Event::Code(t), Some(heading)) => heading.text.push_str(&t),
            (Event::End(TagEnd::Heading(_)), _) => out.extend(open.take()),
            _ => {}
        }
    }
    out
}

// `id`, or the first of `id-1`, `id-2` and so on not yet taken, which is then taken
fn unique(id: String, taken: &mut HashMap<String, usize>) -> String {
    let mut out = id.clone();
    while taken.contains_key(&out) {
        let repeats = taken.get_mut(&id).expect("the id was taken");
        *repeats += 1;
        out = format!("{id}-{repeats}");
    }
    taken.insert(out.clone(), 0);
    out
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    fn sections(text: &str) -> Vec<(String, Vec<String>, usize, usize)> {
        let lines: Vec<&str> = text.lines().collect();
        split(&lines, 0)
            .into_iter()
            .map(|s| (s.id, s.heading_path, s.start, s.end))
            .collect()
    }

    fn ids(text: &str) -> Vec<String> {
        sections(text).into_iter().map(|s| s.0).collect()
    }

    #[test]
    fn slug_matches_link_anchors() {
        assert_eq!(slug("Numbers, 2020-01-02"), "numbers-2020-01-02");
        assert_eq!(slug("The small example"), "the-small-example");
        assert_eq!(slug("snake_case and a/b: (c)"), "snake_case-and-ab-c");
        assert_eq!(slug("Two  spaces"), "two--spaces");
        // decimal digits stay, other numbers go
        assert_eq!(slug("Step 2\u{b2} \u{bd}"), "step-2-");
        // letters and marks outside ASCII stay, lowercased
        assert_eq!(
            slug("\u{dc}ber Stra\u{df}e e\u{301}"),
            "\u{fc}ber-stra\u{df}e-e\u{301}"
        );
        // the slug is of the rendered text, without code, link and emphasis markup or a closing sequence
        assert_eq!(
            ids("# The `cahier` binary\n## [Link](x.md#y) *and* text ##\n"),
            ["the-cahier-binary", "link-and-text"]
        );
    }

    #[test]
    fn repeated_headings_get_suffixes() {
        assert_eq!(
            ids("# A\n## A\ntext\n## A\n# A-1\n"),
            ["a", "a-1", "a-2", "a-1-1"]
        );
        // text before the first heading takes `top`, which a heading then cannot
        assert_eq!(ids("intro\n# Top\n"), ["top", "top-1"]);
        assert_eq!(ids("# Top\n"), ["top"]);
    }

    #[test]
    fn fenced_hash_is_not_heading() {
        let text = "# One\n```sh\n# a comment\n```\n~~~\n# tilde\n```\n# still inside\n~~~\n````md\n```\n# in the longer fence\n````\n    # indented\n#not a heading\n## Two";
        assert_eq!(ids(text), ["one", "two"]);
    }

    #[test]
    fn heading_paths_and_top() {
        let text = "---\ntitle: x\n---\n\nIntro.\n\n# A\n## B\n### C\n## D\n# E\n";
        let lines: Vec<&str> = text.lines().collect();
        let got: Vec<(String, String, usize, usize)> = split(&lines, 3)
            .into_iter()
            .map(|s| (s.id, s.heading_path.join(" > "), s.start, s.end))
            .collect();
        let want = [
            ("top", "", 4, 6),
            ("a", "A", 7, 7),
            ("b", "A > B", 8, 8),
            ("c", "A > B > C", 9, 9),
            ("d", "A > D", 10, 10),
            ("e", "E", 11, 11),
        ];
        let want: Vec<(String, String, usize, usize)> = want
            .into_iter()
            .map(|(id, path, start, end)| (id.to_owned(), path.to_owned(), start, end))
            .collect();
        assert_eq!(got, want);
        // blank lines alone before the first heading belong to it
        let lines = ["---", "---", "", "# A", "text"];
        let got = split(&lines, 2);
        assert_eq!((got[0].id.as_str(), got[0].start, got[0].end), ("a", 3, 5));
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn chunks_split_at_blank_lines() {
        let lines = ["# A", "aaaa", "", "bbbb", "", "cccc", "dddd"];
        let section = &split(&lines, 0)[0];
        let got: Vec<(usize, usize)> = chunks(&lines, section, 12)
            .into_iter()
            .map(|c| (c.start, c.end))
            .collect();
        assert_eq!(got, [(1, 3), (4, 5), (6, 7)]);
        // without a blank line the cut comes before the line that would pass the limit
        let lines = ["# A", "aaaa", "bbbb", "cccc"];
        let section = &split(&lines, 0)[0];
        let got: Vec<(usize, usize)> = chunks(&lines, section, 10)
            .into_iter()
            .map(|c| (c.start, c.end))
            .collect();
        assert_eq!(got, [(1, 2), (3, 4)]);
    }

    // over every text of five of these lines, with the body from its first and from its second line
    #[test]
    fn sections_and_chunks_cover_every_line_once() {
        const LINES: [&str; 8] = ["# A", "## A", "### a-1", "# Top", "text", "", "```", "==="];
        for n in 0..LINES.len().pow(5) {
            let lines: Vec<&str> = (0..5).map(|at| LINES[n >> (3 * at) & 7]).collect();
            let sections = split(&lines, n % 2);
            let ids: HashSet<&str> = sections.iter().map(|s| s.id.as_str()).collect();
            assert_eq!(ids.len(), sections.len(), "{lines:?}");
            let mut next = n % 2 + 1;
            for section in &sections {
                assert_eq!(section.start, next, "{lines:?}");
                for chunk in chunks(&lines, section, 8) {
                    assert_eq!(chunk.start, next, "{lines:?}");
                    let size: usize = lines[next - 1..chunk.end].iter().map(|l| l.len() + 1).sum();
                    assert!(chunk.start == chunk.end || size <= 8, "{lines:?}");
                    next = chunk.end + 1;
                }
                assert_eq!(next, section.end + 1, "{lines:?}");
            }
            assert_eq!(next, 6, "{lines:?}");
        }
    }
}
