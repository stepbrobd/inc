//! One entry as styled rows

use std::fs;
use std::ops::Range;
use std::path::Path;

use anyhow::Context;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use super::draw::{BLUE, CODE, CYAN, DIM};
use crate::config::Config;
use crate::entry;
use crate::snapshot::missing;

/// An entry with its place on the screen
pub(super) struct Page {
    pub path: String,
    pub title: String,
    pub meta: String,
    /// The lines of the body, wrapped for `width`
    pub rows: Vec<Row>,
    /// The first row on the screen
    pub top: usize,
    /// Rows on the screen as of the last frame
    pub height: usize,
    width: usize,
    text: String,
    /// The 0-based line where the body starts
    body: usize,
    /// The line to show first, counted from 1
    focus: Option<usize>,
}

pub(super) struct Row {
    /// The line of the entry, counted from 1
    pub line: usize,
    heading: bool,
    pub text: Line<'static>,
}

impl Page {
    /// Reads the entry at `path` as it is now, `None` when it is gone
    pub(super) fn open(
        root: &Path,
        cfg: &Config,
        path: &str,
        focus: Option<usize>,
    ) -> anyhow::Result<Option<Page>> {
        let bytes = match fs::read(root.join(path)) {
            Ok(bytes) => bytes,
            Err(err) if missing(&err) => return Ok(None),
            Err(err) => return Err(err).with_context(|| format!("Cannot read {path}")),
        };
        let text = String::from_utf8_lossy(&bytes).replace('\t', "    ");
        let (title, meta, body) = match entry::metadata(path, &text, cfg) {
            Some((entry, body)) => {
                let mut meta = vec![entry.kind];
                meta.extend(entry.status);
                meta.extend([entry.updated, entry.tags.join(", ")]);
                (entry.title, meta.join("  "), body)
            }
            None => (path.to_owned(), "Invalid frontmatter".to_owned(), 0),
        };
        Ok(Some(Page {
            path: path.to_owned(),
            title,
            meta,
            rows: Vec::new(),
            top: 0,
            height: 0,
            width: 0,
            text,
            body,
            focus,
        }))
    }

    /// Wraps the rows for a screen of this size, keeping the place
    pub(super) fn fit(&mut self, width: usize, height: usize) {
        self.height = height;
        if self.width != width {
            let line = self.rows.get(self.top).map(|row| row.line);
            self.width = width;
            self.rows = rows(&self.text, self.body, width);
            self.top = line.map_or(0, |line| self.row(line));
            if line.is_none()
                && let Some(focus) = self.focus
            {
                self.top = self.around(self.row(focus));
            }
        }
        self.scroll(0);
    }

    // the top that shows `row` with the start of its section, or with some rows above when that is too far
    fn around(&self, row: usize) -> usize {
        let start = (0..=row).rev().find(|&at| at == 0 || self.rows[at].heading);
        let start = start.unwrap_or(0);
        let far = row - start >= self.height * 2 / 3;
        if far { row - self.height / 3 } else { start }
    }

    fn row(&self, line: usize) -> usize {
        let at = self.rows.partition_point(|row| row.line < line);
        at.min(self.rows.len().saturating_sub(1))
    }

    pub(super) fn scroll(&mut self, by: isize) {
        let last = self.rows.len().saturating_sub(self.height);
        self.top = self.top.saturating_add_signed(by).min(last);
    }

    /// The rows of the first paragraph, or of the list or table in its place
    pub(super) fn lead(&self) -> impl Iterator<Item = &Row> {
        let blank = |row: &Row| row.text.width() == 0;
        let rows = self
            .rows
            .iter()
            .skip_while(move |row| row.heading || blank(row));
        rows.take_while(move |row| !blank(row))
    }

    /// The line to edit: the one looked for while it is on the screen, else the first one there
    pub(super) fn line(&self) -> usize {
        let shown = self.rows.iter().skip(self.top).take(self.height);
        let mut lines = shown.map(|row| row.line);
        match self.focus {
            Some(focus) if lines.clone().any(|line| line == focus) => focus,
            _ => lines.next().unwrap_or(1),
        }
    }
}

// the lines of `text` from the 0-based line `body` on, without the blank ones at the start
fn rows(text: &str, body: usize, width: usize) -> Vec<Row> {
    let starts = text.split_inclusive('\n').take(body).map(str::len);
    let text = &text[starts.sum()..];
    let paint = Paint::of(text);
    let mut out = Vec::new();
    let mut at = 0;
    for (i, line) in text.split_inclusive('\n').enumerate() {
        let range = at..at + line.trim_end().len();
        at += line.len();
        if out.is_empty() && range.is_empty() {
            continue;
        }
        let heading = paint.headings.binary_search(&range.start).is_ok();
        for text in wrap(&paint.spans(text, range), indent(line), width) {
            out.push(Row {
                line: body + i + 1,
                heading,
                text,
            });
        }
    }
    out
}

/// The style of each byte of a markdown text, `None` for markup that is not shown
struct Paint {
    styles: Vec<Option<Style>>,
    /// Where the lines with a heading start
    headings: Vec<usize>,
}

impl Paint {
    fn of(text: &str) -> Paint {
        let mut paint = Paint {
            styles: vec![Some(Style::new()); text.len()],
            headings: Vec::new(),
        };
        let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
        // the cells of a table keep their markup, which its columns are aligned with
        let mut table = false;
        for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
            let bold = Style::new().add_modifier(Modifier::BOLD);
            match event {
                Event::Start(Tag::Heading { level, .. }) => {
                    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
                    paint.headings.push(start);
                    let first = level == HeadingLevel::H1;
                    paint.add(range, bold.fg(if first { CYAN } else { BLUE }));
                }
                Event::Start(Tag::CodeBlock(_)) => paint.add(range, Style::new().fg(CODE)),
                Event::Start(Tag::BlockQuote(_)) | Event::Rule => {
                    paint.add(range, Style::new().fg(DIM));
                }
                Event::Start(Tag::Item) => {
                    let marker = text[range.clone()].find(char::is_whitespace);
                    let end = marker.map_or(range.end, |len| range.start + len);
                    paint.add(range.start..end, Style::new().fg(BLUE));
                }
                Event::Start(Tag::Table(_)) => table = true,
                Event::End(TagEnd::Table) => table = false,
                Event::Start(Tag::TableHead) => paint.add(range, bold),
                Event::Start(tag @ (Tag::Strong | Tag::Emphasis | Tag::Strikethrough)) => {
                    let (len, modifier) = match tag {
                        Tag::Strong => (2, Modifier::BOLD),
                        Tag::Emphasis => (1, Modifier::ITALIC),
                        _ => (0, Modifier::CROSSED_OUT),
                    };
                    paint.add(range.clone(), Style::new().add_modifier(modifier));
                    paint.hide_ends(range, len, table);
                }
                Event::Code(_) => {
                    let ticks = text[range.clone()].bytes().take_while(|&b| b == b'`');
                    let ticks = ticks.count();
                    paint.add(range.clone(), Style::new().fg(CODE));
                    paint.hide_ends(range, ticks, table);
                }
                Event::Start(Tag::Link { .. }) => {
                    let link = Style::new().fg(CYAN).add_modifier(Modifier::UNDERLINED);
                    paint.add(range, link);
                }
                _ => {}
            }
        }
        paint
    }

    fn add(&mut self, range: Range<usize>, style: Style) {
        for at in self.styles[range].iter_mut().flatten() {
            *at = at.patch(style);
        }
    }

    fn hide(&mut self, range: Range<usize>) {
        self.styles[range].fill(None);
    }

    fn hide_ends(&mut self, range: Range<usize>, len: usize, table: bool) {
        if !table {
            self.hide(range.start..range.start + len);
            self.hide(range.end - len..range.end);
        }
    }

    // the shown text of `range`, one span per style
    fn spans<'a>(&self, text: &'a str, range: Range<usize>) -> Vec<Span<'a>> {
        let mut out = Vec::new();
        let mut at = range.start;
        for run in self.styles[range].chunk_by(|a, b| a == b) {
            let end = at + run.len();
            if let Some(style) = run[0] {
                out.push(Span::styled(&text[at..end], style));
            }
            at = end;
        }
        out
    }
}

// the columns before the text of a list item, a quote or an indented line
fn indent(line: &str) -> usize {
    let rest = line.trim_start_matches([' ', '>']);
    let marker = rest.split(' ').next().unwrap_or_default();
    let number = marker.trim_end_matches(['.', ')']);
    let item = matches!(marker, "-" | "*" | "+")
        || (number.len() < marker.len() && number.parse::<u32>().is_ok());
    line.len() - rest.len() + if item { marker.len() + 1 } else { 0 }
}

/// A grapheme with its columns
type Glyph<'a> = (&'a str, usize, Style);

/// The rows of a line, broken after a space or in a word longer than a row, those after the first indented
pub(super) fn wrap(spans: &[Span], indent: usize, width: usize) -> Vec<Line<'static>> {
    let indent = indent.min(width / 3);
    let glyphs: Vec<Glyph> = spans
        .iter()
        .flat_map(|span| span.styled_graphemes(Style::new()))
        .map(|glyph| (glyph.symbol, Span::raw(glyph.symbol).width(), glyph.style))
        .collect();
    let mut rows = Vec::new();
    let (mut start, mut used) = (0, 0);
    // the glyph after the last space of the open row
    let mut word = None;
    for (i, &(symbol, columns, _)) in glyphs.iter().enumerate() {
        while used + columns > width && start < i {
            let next = word.take().unwrap_or(i);
            rows.push(row(&glyphs[start..next], rows.len().min(1) * indent));
            start = next;
            used = indent + glyphs[start..i].iter().map(|glyph| glyph.1).sum::<usize>();
        }
        used += columns;
        if symbol == " " && i >= indent {
            word = Some(i + 1);
        }
    }
    rows.push(row(&glyphs[start..], rows.len().min(1) * indent));
    rows
}

fn row(glyphs: &[Glyph], indent: usize) -> Line<'static> {
    let runs = glyphs.chunk_by(|a, b| a.2 == b.2).map(|run| {
        let text: String = run.iter().map(|glyph| glyph.0).collect();
        Span::styled(text, run[0].2)
    });
    let pad = (indent > 0).then(|| Span::raw(" ".repeat(indent)));
    pad.into_iter().chain(runs).collect()
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn shown(text: &str, width: usize) -> Vec<(usize, String)> {
        let rows = rows(text, 0, width);
        rows.iter()
            .map(|row| (row.line, row.text.to_string()))
            .collect()
    }

    #[test]
    fn markup_goes_but_for_links_and_tables() {
        let text = "\n# A **b**\n\n[one](two.md) `x`\n| `c` | d |\n| --- | - |\n";
        let want = [
            (2, "# A b"),
            (3, ""),
            (4, "[one](two.md) x"),
            (5, "| `c` | d |"),
            (6, "| --- | - |"),
        ];
        let want = want.map(|(line, text)| (line, text.to_owned()));
        assert_eq!(shown(text, 40), want);
    }

    #[test]
    fn long_lines_wrap_below_their_text() {
        let want = [
            (1, "- one two "),
            (1, "  three"),
            (2, "abcdefghij"),
            (2, "kl"),
        ];
        let want = want.map(|(line, text)| (line, text.to_owned()));
        assert_eq!(shown("- one two three\nabcdefghijkl\n", 10), want);
        // two columns each, so that five fill a row of eleven
        let wide = "\u{5b57}".repeat(6);
        let want = [(1, "\u{5b57}".repeat(5)), (1, "\u{5b57}".to_owned())];
        assert_eq!(shown(&wide, 11), want);
    }

    proptest! {
        #[test]
        fn any_text_fits_its_width(
            parts in prop::collection::vec(
                prop::sample::select(vec![
                    "[", "](", "](a.md)", "]", ")", "![", "**", "*", "`", "``", "~~", "<", ">", "- ", "1. ", "# ",
                    "| ", "\n", "\n\n", "\n| - |\n", "```\n", "    ", " ", "word", "\u{e9}", "\u{a0}", "\u{5b57}",
                    "http://example.com", "&amp;", "\\",
                ]),
                0..40,
            ),
            width in 4..30usize,
        ) {
            let text = parts.concat();
            for row in rows(&text, 0, width) {
                prop_assert!(row.text.width() <= width, "{:?}", row.text);
            }
        }
    }
}
