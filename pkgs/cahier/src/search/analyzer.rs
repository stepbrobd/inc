//! The two analyzers of the search index

use std::ops::Range;

use tantivy::Index;
use tantivy::tokenizer::{
    Language, LowerCaser, RegexTokenizer, RemoveLongFilter, SimpleTokenizer, Stemmer, TextAnalyzer,
    Token, TokenFilter, TokenStream, Tokenizer,
};

/// Words of prose, stemmed, with the parts of a camelCase word next to the word
pub const PROSE: &str = "cahier_prose";

/// Identifiers, paths and other tokens that are no plain word, whole
pub const IDENT: &str = "cahier_ident";

// tokens of prose from this many bytes on are dropped, a sha256 in hexadecimal has 64
const LONG: usize = 65;

// `C++` is the one kind that ends in punctuation
const IDENT_PATTERN: &str = r"[A-Za-z0-9_][A-Za-z0-9_.:/@+-]*[A-Za-z0-9_]|[A-Za-z]\+\+";

/// Registers [`PROSE`] and [`IDENT`], which an index needs again each time it is opened
pub fn register(index: &Index) {
    let prose = TextAnalyzer::builder(SimpleTokenizer::default())
        .filter(RemoveLongFilter::limit(LONG))
        .filter(Select(camel_parts))
        .filter(LowerCaser)
        .filter(Stemmer::new(Language::English))
        .build();
    let ident = TextAnalyzer::builder(RegexTokenizer::new(IDENT_PATTERN).expect("valid pattern"))
        .filter(Select(identifier))
        .filter(LowerCaser)
        .build();
    index.tokenizers().register(PROSE, prose);
    index.tokenizers().register(IDENT, ident);
}

// the byte ranges of a token that become tokens, none to drop it
type Ranges = fn(&str, &mut Vec<Range<usize>>);

/// Replaces each token by the parts of it that the function names, all at the position of the token
#[derive(Clone)]
struct Select(Ranges);

impl TokenFilter for Select {
    type Tokenizer<T: Tokenizer> = SelectTokenizer<T>;

    fn transform<T: Tokenizer>(self, inner: T) -> SelectTokenizer<T> {
        SelectTokenizer {
            select: self.0,
            inner,
        }
    }
}

#[derive(Clone)]
struct SelectTokenizer<T> {
    select: Ranges,
    inner: T,
}

impl<T: Tokenizer> Tokenizer for SelectTokenizer<T> {
    type TokenStream<'a> = SelectStream<T::TokenStream<'a>>;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
        SelectStream {
            select: self.select,
            inner: self.inner.token_stream(text),
            ranges: Vec::new(),
            next: 0,
            token: Token::default(),
        }
    }
}

struct SelectStream<T> {
    select: Ranges,
    inner: T,
    /// Of the current token of `inner`, emitted before `next`
    ranges: Vec<Range<usize>>,
    next: usize,
    token: Token,
}

impl<T: TokenStream> TokenStream for SelectStream<T> {
    fn advance(&mut self) -> bool {
        while self.next == self.ranges.len() {
            if !self.inner.advance() {
                return false;
            }
            self.ranges.clear();
            self.next = 0;
            (self.select)(&self.inner.token().text, &mut self.ranges);
        }
        let range = self.ranges[self.next].clone();
        self.next += 1;
        let from = self.inner.token();
        // the filter runs before any that changes the text, so its offsets are those of the source
        self.token.offset_from = from.offset_from + range.start;
        self.token.offset_to = from.offset_from + range.end;
        self.token.position = from.position;
        self.token.position_length = from.position_length;
        self.token.text.clear();
        self.token.text.push_str(&from.text[range]);
        true
    }

    fn token(&self) -> &Token {
        &self.token
    }

    fn token_mut(&mut self) -> &mut Token {
        &mut self.token
    }
}

// the word, and its parts of two letters or more when it has several, as in `retryLimit`, `HTTPServer` and `sha256Sum`
fn camel_parts(word: &str, ranges: &mut Vec<Range<usize>>) {
    ranges.push(0..word.len());
    let mut part = |range: Range<usize>| {
        if word[range.clone()].chars().nth(1).is_some() {
            ranges.push(range);
        }
    };
    let mut start = 0;
    let mut before: Option<char> = None;
    let mut chars = word.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let ends_capitals = chars.peek().is_some_and(|(_, next)| next.is_lowercase());
        if c.is_uppercase() && before.is_some_and(|before| !before.is_uppercase() || ends_capitals)
        {
            part(start..at);
            start = at;
        }
        before = Some(c);
    }
    if start > 0 {
        part(start..word.len());
    }
}

// the token when it is no plain word or number
fn identifier(token: &str, ranges: &mut Vec<Range<usize>>) {
    let has = |test: fn(char) -> bool| token.contains(test);
    if has(|c| "._/:@+-".contains(c))
        || (has(|c| c.is_ascii_alphabetic()) && has(|c| c.is_ascii_digit()))
        || token[1..].contains(|c: char| c.is_ascii_uppercase())
    {
        ranges.push(0..token.len());
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use tantivy::schema::Schema;

    use super::*;

    fn tokens(analyzer: &mut TextAnalyzer, text: &str) -> Vec<(String, usize)> {
        let mut stream = analyzer.token_stream(text);
        let mut out = Vec::new();
        stream.process(&mut |token| {
            // offsets point at the source of the token, which snippets highlight
            let source = &text[token.offset_from..token.offset_to];
            assert_eq!(source.to_lowercase(), token.text);
            out.push((token.text.clone(), token.position));
        });
        out
    }

    fn texts(analyzer: &mut TextAnalyzer, text: &str) -> Vec<String> {
        tokens(analyzer, text).into_iter().map(|t| t.0).collect()
    }

    fn registered(name: &str) -> TextAnalyzer {
        let index = Index::create_in_ram(Schema::builder().build());
        register(&index);
        index.tokenizers().get(name).unwrap()
    }

    #[test]
    fn camel_split_emits_parts() {
        let mut camel = TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(Select(camel_parts))
            .filter(LowerCaser)
            .build();
        // the parts share the position of the word, so a phrase counts the word once
        assert_eq!(
            tokens(&mut camel, "a retryLimit here"),
            [
                ("a".to_owned(), 0),
                ("retrylimit".to_owned(), 1),
                ("retry".to_owned(), 1),
                ("limit".to_owned(), 1),
                ("here".to_owned(), 2),
            ]
        );
        for (word, want) in [
            ("Retry", &["retry"][..]),
            ("HTTP", &["http"]),
            ("HTTPServer", &["httpserver", "http", "server"]),
            ("sha256Sum", &["sha256sum", "sha256", "sum"]),
            // no part of one letter
            ("IPv6", &["ipv6", "pv6"]),
            ("OAuth2", &["oauth2", "auth2"]),
            ("planB", &["planb", "plan"]),
            (
                "\u{e9}t\u{e9}Limit",
                &["\u{e9}t\u{e9}limit", "\u{e9}t\u{e9}", "limit"],
            ),
        ] {
            assert_eq!(texts(&mut camel, word), want, "{word}");
        }
    }

    #[test]
    fn prose_is_stemmed_without_long_tokens() {
        let mut prose = registered(PROSE);
        let long = "x".repeat(LONG);
        let mut stream = prose.token_stream(&long);
        assert!(!stream.advance());
        drop(stream);
        let mut stem = |text| prose.token_stream(text).next().unwrap().text.clone();
        assert_eq!(stem("Limits"), stem("limited"));
    }

    #[test]
    fn ident_drops_plain_words() {
        let mut ident = registered(IDENT);
        assert_eq!(texts(&mut ident, "plain Plain 42 x (word)."), [""; 0]);
        assert_eq!(
            texts(
                &mut ident,
                "Set `alpha.retryLimit`, X_1 and v2 in src/a.rs."
            ),
            ["alpha.retrylimit", "x_1", "v2", "src/a.rs"]
        );
        assert_eq!(texts(&mut ident, "retryLimit"), ["retrylimit"]);
    }

    proptest! {
        #[test]
        fn ident_tokens_stay_whole(
            first in "[a-z0-9]{1,6}",
            rest in prop::collection::vec(("[._/-]", "[a-z0-9]{1,6}"), 1..4),
        ) {
            let name: String = [first]
                .into_iter()
                .chain(rest.into_iter().map(|(join, part)| join + &part))
                .collect();
            prop_assert_eq!(texts(&mut registered(IDENT), &name.to_uppercase()), [name]);
        }
    }
}
