//! British spellings rewritten the American way, outside code, URLs and link targets

use std::borrow::Cow;
use std::ops::Range;

use anyhow::Context;
use pulldown_cmark::{Event, LinkType, Parser, Tag};
use regex::{Captures, Regex, RegexSet};

use super::{GFM, SPACE_CLASS};
use crate::config::{self, Prose};

/// The spelling rewrites of a configuration, ready to apply to lines
#[derive(Debug, Clone)]
pub struct Spelling {
    rules: Vec<config::Spelling>,
    /// The patterns of `rules` in one set, which finds the rules that match a text in one pass
    any: RegexSet,
    /// The bare URLs in a line, whose text stays as it is, as that of [`kept`] does
    url: Regex,
}

impl Spelling {
    /// The rewrites of `prose`, applied in their order
    pub fn new(prose: &Prose) -> anyhow::Result<Spelling> {
        let any = RegexSet::new(prose.spelling.iter().map(|rule| rule.pattern.as_str()))
            .context("Cannot combine the patterns of prose.spelling")?;
        Ok(Spelling {
            rules: prose.spelling.clone(),
            any,
            url: Regex::new(&format!("(?i)https?://[^{SPACE_CLASS}]+"))?,
        })
    }

    /// `lines` of a markdown text with every rewrite applied outside what [`kept`] finds and URLs
    pub fn fix_lines(&self, lines: &[&str]) -> Vec<String> {
        // most texts and lines have nothing to rewrite, and one pass over the whole text is much faster than one for each
        // line. a word ends where a URL starts, even without a space between them
        let matches = |text: &str| self.any.is_match(&text.replace("http", " http"));
        let text = lines.join("\n");
        if !matches(&text) {
            return lines.iter().map(|&line| line.to_owned()).collect();
        }
        let kept = kept(&text);
        let mut start = 0;
        let fix = |line: &&str| {
            let (from, to) = (start, start + line.len());
            start = to + 1;
            if !matches(line) {
                return line.to_string();
            }
            let inside = kept
                .iter()
                .filter(|kept| kept.start < to && kept.end > from);
            let mut kept: Vec<Range<usize>> = inside
                .map(|kept| kept.start.max(from) - from..kept.end.min(to) - from)
                .collect();
            kept.extend(self.url.find_iter(line).map(|m| m.range()));
            kept.sort_by_key(|kept| kept.start);
            self.fix_line(line, &kept)
        };
        lines.iter().map(fix).collect()
    }

    // `line` with the text outside the ranges `kept` rewritten, which come in order and may overlap
    fn fix_line(&self, line: &str, kept: &[Range<usize>]) -> String {
        let mut out = String::with_capacity(line.len());
        let mut at = 0;
        for kept in kept {
            let start = kept.start.max(at);
            let end = kept.end.max(start);
            out.push_str(&self.fix_text(&line[at..start]));
            out.push_str(&line[start..end]);
            at = end;
        }
        out.push_str(&self.fix_text(&line[at..]));
        out
    }

    // a word ends at a kept part even when a letter follows
    fn fix_text(&self, text: &str) -> String {
        let mut out = Cow::Borrowed(text);
        let mut matching = self.any.matches(text);
        for (i, rule) in self.rules.iter().enumerate() {
            if !matching.matched(i) {
                continue;
            }
            let replaced = rule.pattern.replace_all(&out, |caps: &Captures| {
                let mut replacement = String::new();
                caps.expand(&rule.replace, &mut replacement);
                follow_case(&caps[0], replacement)
            });
            if let Cow::Owned(replaced) = replaced {
                // a rewrite may make a later rule match, or stop one from matching
                matching = self.any.matches(&replaced);
                out = Cow::Owned(replaced);
            }
        }
        out.into_owned()
    }
}

// the code, HTML, link reference definitions, link targets and reference labels of a markdown text
fn kept(text: &str) -> Vec<Range<usize>> {
    let events = Parser::new_ext(text, GFM).into_offset_iter();
    let definitions = events.reference_definitions().iter();
    let mut out: Vec<Range<usize>> = definitions.map(|(_, found)| found.span.clone()).collect();
    out.extend(events.filter_map(|(event, range)| match event {
        Event::Start(Tag::CodeBlock(_))
        | Event::Code(_)
        | Event::Html(_)
        | Event::InlineHtml(_) => Some(range),
        Event::Start(Tag::Link { link_type, .. } | Tag::Image { link_type, .. }) => {
            // from the first end of a label, which may be that of an image or code in the label
            let target = match link_type {
                LinkType::Inline => text[range.clone()].find("]("),
                LinkType::Reference => text[range.clone()].find("]["),
                // the text is the target
                _ => Some(0),
            };
            Some(range.start + target?..range.end)
        }
        _ => None,
    }));
    out
}

// `replacement` in capitals when `sample` holds at least two capitals and no small letter, with a capital first letter
// when `sample` starts with one, as it is otherwise
fn follow_case(sample: &str, replacement: String) -> String {
    let capitals = sample.chars().filter(|c| c.is_uppercase()).count();
    if capitals >= 2 && !sample.chars().any(char::is_lowercase) {
        return replacement.to_uppercase();
    }
    if !sample.chars().next().is_some_and(char::is_uppercase) {
        return replacement;
    }
    let mut chars = replacement.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => replacement,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::config::Config;

    fn spelling() -> Spelling {
        let cfg = Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki"))
            .unwrap();
        Spelling::new(&cfg.prose).unwrap()
    }

    // the words are built from parts, which keeps them out of this repository's own spelling check
    fn word(stem: &str, suffix: &str) -> String {
        [stem, suffix].concat()
    }

    #[test]
    fn capitalization_follows_sample() {
        let lower = word("col", "ours");
        let capital = word("Col", "our");
        let caps = word("COL", "OUR");
        let line = format!("{lower}, {capital} and {caps}");
        assert_eq!(spelling().fix_lines(&[&line]), ["colors, Color and COLOR"]);
        let caps = word("WHIL", "ST");
        assert_eq!(spelling().fix_lines(&[&caps]), ["WHILE"]);
    }
}
