//! The words and phrases of a query text

use std::fmt;
use std::sync::LazyLock;

use regex::{Captures, Regex};

// the syntax of regular expressions, an escaped character first so that `\[` opens no class
static REGEX_SYNTAX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        \\(?<escaped>.)
        | \[(?<class>[^\]]*)\]
        | \(\?(?:P?<\w+>|[a-zA-Z-]*:|[a-zA-Z-]+\)|<?[=!])
        | \.[*+?]
        | \{\d*,?\d*\}
        | [?|(){}^$*\[\]]",
    )
    .expect("valid pattern")
});

/// A part of the query text
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Word {
    pub(super) text: String,
    /// Whether the user quoted it, so that its parts alone do not match
    pub(super) quoted: bool,
}

impl fmt::Display for Word {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let quote = if self.quoted { "\"" } else { "" };
        write!(f, "{quote}{}{quote}", self.text)
    }
}

// quoted phrases and the words around them, without the regex syntax that agents carry over from rg
//
// what is left of the syntax, such as a `+` or a `:`, is no part of any token
pub(super) fn words(query: &str) -> Vec<Word> {
    let query = query.replace("\\\"", "\"");
    let parts: Vec<&str> = query.split('"').collect();
    let mut words = Vec::new();
    let mut push = |text: &str, quoted| {
        let word = Word {
            text: text.to_owned(),
            quoted,
        };
        if !words.contains(&word) {
            words.push(word);
        }
    };
    for (i, part) in parts.iter().enumerate() {
        // an unbalanced quote quotes nothing
        if i % 2 == 1 && i + 1 < parts.len() {
            push(part, true);
        } else {
            for word in without_regex(part).split_whitespace() {
                push(word, false);
            }
        }
    }
    words
}

fn without_regex(text: &str) -> String {
    let plain = REGEX_SYNTAX.replace_all(text, |found: &Captures| {
        if let Some(escaped) = found.name("escaped") {
            // `\.` stands for the character, `\b` and `\s` for a boundary, `\|` for an alternative
            return match escaped.as_str() {
                c @ ("." | "-" | "/" | "_" | "@" | ":" | "+") => c.to_owned(),
                _ => " ".to_owned(),
            };
        }
        if let Some(class) = found.name("class") {
            return class_text(class.as_str());
        }
        // `colou?r` is one word
        if &found[0] == "?" { "" } else { " " }.to_owned()
    });
    plain.into_owned()
}

// `[Rr]` stands for its letter and `[search]` is likely a name, while other classes separate words
fn class_text(class: &str) -> String {
    let chars: Vec<char> = class.chars().collect();
    match chars[..] {
        [a, b] if a != b && a.eq_ignore_ascii_case(&b) => b.to_string(),
        _ if chars.len() > 2
            && chars
                .iter()
                .all(|c| c.is_alphanumeric() || "_.".contains(*c)) =>
        {
            format!(" {class} ")
        }
        _ => " ".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(query: &str) -> Vec<String> {
        words(query)
            .into_iter()
            .map(|word| {
                if word.quoted {
                    format!("<{}>", word.text)
                } else {
                    word.text
                }
            })
            .collect()
    }

    #[test]
    fn regex_syntax_is_dropped() {
        for (query, want) in [
            ("a1|b2|a1", &["a1", "b2"][..]),
            (r"a1\|b2", &["a1", "b2"]),
            (r"\balpha\b.*beta$", &["alpha", "beta"]),
            (r"^\s*alpha\s+beta", &["alpha", "+beta"]),
            (r"(?i)(?:alpha|beta)", &["alpha", "beta"]),
            (r"[Rr]etry[-_ ]limit", &["retry", "limit"]),
            // the character before `?` may be there
            (r"colou?r", &["colour"]),
            (r"\[search\]", &["search"]),
            ("[search]", &["search"]),
            (r"v[0-9]{2,3}x", &["v", "x"]),
            (r"alpha\(beta\)", &["alpha", "beta"]),
        ] {
            assert_eq!(plain(query), want, "{query}");
        }
    }

    #[test]
    fn names_stay_whole() {
        for name in [
            "alpha.retryLimit",
            "src/main.rs:12",
            "/usr/lib/",
            "v1.2.3-rc.1",
            "C++",
            ".env",
            "foo.bar",
            "user@example.com",
            "x86_64",
            "alpha-beta-gamma",
        ] {
            assert_eq!(plain(name), [name]);
        }
        assert_eq!(plain(r"foo\.bar"), ["foo.bar"]);
    }

    #[test]
    fn quotes_make_phrases() {
        assert_eq!(plain(r#"a1 "b2 c3" d4"#), ["a1", "<b2 c3>", "d4"]);
        assert_eq!(plain(r#"\"b2 c3\""#), ["<b2 c3>"]);
        assert_eq!(plain(r#"a1 "b2 c3"#), ["a1", "b2", "c3"]);
    }
}
