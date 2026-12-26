//! British spellings rewritten the American way, outside code, URLs and link targets

use std::borrow::Cow;

use anyhow::Context;
use regex::{Captures, Regex, RegexSet};

use super::SPACE_CLASS;
use crate::config::{self, Prose};
use crate::prose::code_lines;

/// The spelling rewrites of a configuration, ready to apply to lines
#[derive(Debug, Clone)]
pub struct Spelling {
    rules: Vec<config::Spelling>,
    /// The patterns of `rules` in one set, which finds the rules that match a text in one pass
    any: RegexSet,
    /// Code spans, link targets and URLs, whose text stays as it is
    kept: Regex,
}

impl Spelling {
    /// The rewrites of `prose`, applied in their order
    pub fn new(prose: &Prose) -> anyhow::Result<Spelling> {
        let any = RegexSet::new(prose.spelling.iter().map(|rule| rule.pattern.as_str()))
            .context("Cannot combine the patterns of prose.spelling")?;
        Ok(Spelling {
            rules: prose.spelling.clone(),
            any,
            kept: Regex::new(&format!(r"`[^`]*`|\]\([^)]*\)|https?://[^{SPACE_CLASS}]+"))?,
        })
    }

    /// `lines` of a markdown text with every rewrite applied outside code, URLs and link targets
    pub fn fix_lines(&self, lines: &[&str]) -> Vec<String> {
        // most texts have nothing to rewrite, and one pass over the whole is much faster than one for each line
        // a word ends where a URL starts, even without a space between them
        if !self
            .any
            .is_match(&lines.join("\n").replace("http", " http"))
        {
            return lines.iter().map(|&line| line.to_owned()).collect();
        }
        let mut fixed: Vec<String> = lines.iter().map(|line| self.fix_line(line)).collect();
        // few texts change, and the parser is asked for those alone
        if fixed.iter().zip(lines).any(|(fixed, line)| fixed != line) {
            for (at, code) in code_lines(&lines.join("\n")).into_iter().enumerate() {
                if code {
                    fixed[at] = lines[at].to_owned();
                }
            }
        }
        fixed
    }

    fn fix_line(&self, line: &str) -> String {
        let mut out = String::with_capacity(line.len());
        let mut at = 0;
        for kept in self.kept.find_iter(line) {
            out.push_str(&self.fix_text(&line[at..kept.start()]));
            out.push_str(kept.as_str());
            at = kept.end();
        }
        out.push_str(&self.fix_text(&line[at..]));
        out
    }

    // the text between two kept parts is rewritten on its own, where a word ends at a kept part even when a letter follows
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
    fn fixes_outside_code() {
        let british = word("organ", "ise");
        let american = word("organ", "ize");
        let line =
            format!("We {british} it, `{british}` stays, as does https://example.com/{british}.");
        let fixed =
            format!("We {american} it, `{british}` stays, as does https://example.com/{british}.");
        assert_eq!(spelling().fix_lines(&[&line]), [fixed]);
        // the text between two kept parts is fixed on its own
        let between = format!("`a`{british}`b`");
        assert_eq!(
            spelling().fix_lines(&[&between]),
            [format!("`a`{american}`b`")]
        );
    }

    #[test]
    fn keeps_fenced_blocks() {
        let british = word("whil", "st");
        let lines = [
            british.as_str(),
            "```rust",
            british.as_str(),
            "```",
            british.as_str(),
            "  ~~~",
            british.as_str(),
            "~~~",
        ];
        assert_eq!(
            spelling().fix_lines(&lines),
            [
                "while", "```rust", &british, "```", "while", "  ~~~", &british, "~~~"
            ]
        );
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

    #[test]
    fn later_rules_see_earlier_rewrites() {
        let rule = |pattern: &str, replace: &str| config::Spelling {
            pattern: regex::Regex::new(pattern).unwrap(),
            replace: replace.to_owned(),
        };
        let cfg = Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki"))
            .unwrap();
        let mut prose = cfg.prose;
        prose.spelling = vec![rule(r"(?i-u)\bab\b", "cd"), rule(r"(?i-u)\bcd\b", "ef")];
        // the second rule matches only the text the first one wrote
        let chained = Spelling::new(&prose).unwrap();
        assert_eq!(chained.fix_lines(&["ab x"]), ["ef x"]);
        prose.spelling.reverse();
        let reversed = Spelling::new(&prose).unwrap();
        assert_eq!(reversed.fix_lines(&["ab x"]), ["cd x"]);
    }

    #[test]
    fn text_before_a_url_ends_at_it() {
        let british = word("whil", "st");
        let line = format!("{british}https://example.com/{british}");
        assert_eq!(
            spelling().fix_lines(&[&line]),
            [format!("whilehttps://example.com/{british}")]
        );
        assert_eq!(
            spelling().fix_lines(&[&format!("{british}https://example.com")]),
            ["whilehttps://example.com"]
        );
    }

    #[test]
    fn lines_without_a_match_stay() {
        let lines = ["", "plain text", "\r", "`open code"];
        assert_eq!(spelling().fix_lines(&lines), lines);
    }
}
