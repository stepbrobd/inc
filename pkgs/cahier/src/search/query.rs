//! Queries over the search index

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::ops::Bound;
use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde::Serialize;
use tantivy::collector::{Count, DocSetCollector, TopDocs};
use tantivy::query::{
    BooleanQuery, BoostQuery, ConstScoreQuery, DisjunctionMaxQuery, FuzzyTermQuery, Occur,
    PhraseQuery, Query, QueryClone, RangeQuery, TermQuery,
};
use tantivy::schema::{Field, IndexRecordOption, Value};
use tantivy::snippet::SnippetGenerator;
use tantivy::{Searcher, TantivyDocument, Term};

use super::SearchIndex;
use super::schema::NO_STATUS;
use crate::commands::read::WHOLE_BYTES;
use crate::config::{Boost, Schema, SearchCfg};
use crate::sections::slug;

// weight of the parts of a word such as `alpha.retryLimit` next to the whole, the same in every field, since with the
// weight of a title they would outrank the whole word in a body
const PART: f32 = 0.3;

// shorter words stand for no other, since most of their length are near them
const CLOSE_CHARS: usize = 4;

// terms that stand for a word without a match
const EXPANSIONS: usize = 20;

const HIDDEN: [&str; 2] = ["stale", "superseded"];

const STOP_WORDS: [&str; 57] = [
    "a", "an", "and", "are", "as", "at", "be", "been", "but", "by", "can", "did", "do", "does",
    "for", "from", "had", "has", "have", "how", "i", "if", "in", "into", "is", "it", "its", "my",
    "no", "not", "of", "on", "or", "our", "should", "so", "such", "that", "the", "their", "then",
    "there", "these", "they", "this", "to", "was", "we", "were", "what", "when", "where", "which",
    "who", "why", "will", "with",
];

const SUGGESTIONS: usize = 5;

// how far the end of a snippet moves to reach the end of a word
const WORD_BYTES: usize = 60;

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

/// What to look for and where
#[derive(Debug, Clone, Default)]
pub struct FindQuery {
    pub text: String,
    pub project: Option<String>,
    pub kind: Option<String>,
    /// An entry has to have all of them
    pub tags: Vec<String>,
    pub status: StatusFilter,
    /// The path of an entry, or of a directory with a `/` at its end
    pub within: Option<String>,
    /// Entries to skip
    pub offset: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum StatusFilter {
    /// Neither `stale` nor `superseded`, except in an entry that [`FindQuery::within`] names
    #[default]
    Default,
    Any,
    Only(String),
}

/// One page of entries, the best first
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub hits: Vec<Hit>,
    /// Entries on all pages, those of the ranked sections
    pub total_entries: usize,
    /// Sections of the entry that [`FindQuery::within`] names, on all pages, which are then pages of sections
    pub entry_sections: Option<usize>,
    /// Sections the pages are made from, at most `top_sections`
    pub ranked_sections: usize,
    /// Sections that match, a long one counted once per chunk as in `ranked_sections`
    pub matching_sections: usize,
    /// Entries that hold every word and that [`StatusFilter::Default`] leaves out
    pub hidden_entries: usize,
    /// Words that only entries left out hold
    pub only_hidden: Vec<String>,
    /// The words that nothing matches as they are
    pub expanded: Vec<Expanded>,
    /// Tags close to the words when none of them matches as it is
    pub suggestions: Vec<String>,
    pub next_offset: Option<usize>,
}

/// A word without a match
#[derive(Debug, Clone, Serialize)]
pub struct Expanded {
    pub word: String,
    /// The indexed terms searched instead, stemmed where prose is, none when nothing is close
    pub searched: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub path: String,
    pub title: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub updated: Option<String>,
    pub entry_bytes: u64,
    pub sections: Vec<SectionHit>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SectionHit {
    /// Absent for an entry without a body
    pub id: Option<String>,
    /// The headings joined by ` > `, empty for text before the first one
    pub heading_path: String,
    /// The line of the first match in the snippet, or of its start when only metadata matches
    pub line: u64,
    /// Text of the entry on one line
    pub snippet: String,
    /// The command that prints the section, or the lines around the match when the section is large
    pub more: String,
}

/// A part of the query text
#[derive(Debug, PartialEq, Eq)]
struct Word {
    text: String,
    /// Whether the user quoted it, so that its parts alone do not match
    quoted: bool,
}

impl fmt::Display for Word {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let quote = if self.quoted { "\"" } else { "" };
        write!(f, "{quote}{}{quote}", self.text)
    }
}

type Clause = (Occur, Box<dyn Query>);

/// The path of an entry and its chunks that match, the best first
type Entry = (String, Vec<TantivyDocument>);

impl SearchIndex {
    /// What makes `q` a usage error: no word to search for, or a filter that no entry can pass
    pub fn problem(&self, q: &FindQuery, schema: &Schema) -> anyhow::Result<Option<String>> {
        if self.words(&q.text)?.is_empty() {
            let text = &q.text;
            let outline = match &q.within {
                Some(path) if !is_dir(path) => format!(". For the outline: cahier read {path}"),
                _ => String::new(),
            };
            return Ok(Some(format!(
                "No searchable word in {text:?}, a word has two letters or digits{outline}"
            )));
        }
        let status = match &q.status {
            StatusFilter::Only(status) if status != NO_STATUS => Some(status),
            _ => None,
        };
        let statuses = ["any", NO_STATUS].map(str::to_owned);
        let statuses = [&statuses[..], &schema.statuses].concat();
        for (what, value, valid) in [
            ("kind", q.kind.as_ref(), &schema.kinds),
            ("status", status, &statuses),
        ] {
            if let Some(value) = value.filter(|value| !valid.contains(value)) {
                let valid = valid.join(", ");
                return Ok(Some(format!("Unknown {what} {value}, one of: {valid}")));
            }
        }
        let project = q
            .project
            .iter()
            .map(|name| ("project", self.fields.project, name));
        let tags = q.tags.iter().map(|name| ("tag", self.fields.tag, name));
        for (what, field, name) in project.chain(tags) {
            let name = Term::from_field_text(field, name);
            if self.searcher.search(&term(name.clone()), &Count)? == 0 {
                let name = text(&name);
                let close = self.close_names(field, &[&name])?;
                let close = match close.is_empty() {
                    true => String::new(),
                    false => format!(", close: {}", close.join(", ")),
                };
                return Ok(Some(format!("Unknown {what} {name}{close}")));
            }
        }
        Ok(None)
    }

    /// The entries whose sections hold the most words of the query, the best first
    ///
    /// A word that nothing below the filters holds stands for the terms close to it, see [`Expanded`].
    pub fn find(&self, q: &FindQuery, cfg: &SearchCfg) -> anyhow::Result<Found> {
        let entry = q.within.as_deref().filter(|path| !is_dir(path));
        let words = self.words(&q.text)?;
        let fields = self.searched(&cfg.boost, entry.is_some());
        let filters = self.filters(q, false);
        let hides = q.status == StatusFilter::Default && entry.is_none();
        let hidden = self.filters(q, true);
        // the parts of a word weigh the same in every field
        let flat: Vec<_> = fields.iter().map(|&(field, _)| (field, PART)).collect();
        let (mut clauses, mut expanded, mut only_hidden) = (Vec::new(), Vec::new(), Vec::new());
        // the hidden entries that hold every word so far
        let mut holders: Option<HashSet<String>> = None;
        for word in &words {
            let whole = self.whole(word, &fields)?;
            let visible = self.count(&filters, whole.clone())? > 0;
            let mut found = visible;
            if hides {
                let paths = self.paths(&hidden, whole.clone())?;
                if !visible && !paths.is_empty() {
                    only_hidden.push(word.to_string());
                    found = true;
                }
                holders = Some(match holders {
                    Some(holders) => &holders & &paths,
                    None => paths,
                });
            }
            let parts = self.parts(word)?;
            if found {
                clauses.push(scored(whole, cfg.word_score));
            } else {
                let mut searched = self.close_words(word, &fields, &filters)?;
                if !searched.is_empty() {
                    clauses.push(scored(terms(&searched, &fields), cfg.word_score));
                } else {
                    for part in &parts {
                        if self.count(&filters, terms([part], &fields))? > 0 {
                            searched.push(part.clone());
                        }
                    }
                }
                expanded.push(Expanded {
                    word: word.to_string(),
                    searched,
                });
            }
            if !(found && word.quoted) {
                let score = cfg.word_score * PART / parts.len() as f32;
                clauses.extend(parts.iter().map(|part| scored(terms([part], &flat), score)));
            }
        }
        let suggestions = if expanded.len() == words.len() {
            let words: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
            self.close_names(self.fields.tag, &words)?
        } else {
            Vec::new()
        };
        let query = BooleanQuery::from(clauses);
        let matching_sections = self.count(&filters, query.clone())?;
        let (ranked_sections, entries) = self.entries(&query, &filters, cfg.top_sections)?;
        let mut snippets = SnippetGenerator::create(&self.searcher, &query, self.fields.body)?;
        snippets.set_max_num_chars(cfg.snippet_chars);
        let total_entries = entries.len();
        let mut entry_sections = None;
        let mut hits = Vec::new();
        if entry.is_some() {
            entry_sections = Some(0);
            for (path, chunks) in entries {
                let (total, hit) = self.hit(path, &chunks, &snippets, cfg, q.offset, usize::MAX)?;
                entry_sections = Some(total);
                hits.extend((!hit.sections.is_empty()).then_some(hit));
            }
        } else {
            for (path, chunks) in entries
                .into_iter()
                .skip(q.offset)
                .take(cfg.entries_per_page)
            {
                let limit = cfg.sections_per_entry;
                hits.push(self.hit(path, &chunks, &snippets, cfg, 0, limit)?.1);
            }
        }
        let next = q.offset.saturating_add(hits.len());
        Ok(Found {
            next_offset: (entry.is_none() && !hits.is_empty() && next < total_entries)
                .then_some(next),
            hits,
            total_entries,
            entry_sections,
            ranked_sections,
            matching_sections,
            hidden_entries: holders.map_or(0, |holders| holders.len()),
            only_hidden,
            expanded,
            suggestions,
        })
    }

    /// Whether the index has an entry at or below `within`, see [`FindQuery::within`]
    pub fn holds(&self, within: &str) -> anyhow::Result<bool> {
        Ok(self.searcher.search(&*self.inside(within), &Count)? > 0)
    }

    // the words of a query that can match, without stop words unless nothing else is left
    fn words(&self, text: &str) -> anyhow::Result<Vec<Word>> {
        let mut searchable = Vec::new();
        for word in words(text) {
            let prose = self.tokens(self.fields.body, &word.text)?;
            if prose.len() > 1
                || prose.iter().any(|(_, term)| chars(term) > 1)
                || !self.tokens(self.fields.ident, &word.text)?.is_empty()
            {
                searchable.push(word);
            }
        }
        let mut words = searchable;
        let stop = |word: &Word| {
            !word.quoted && STOP_WORDS.contains(&bare(&word.text).to_lowercase().as_str())
        };
        if !words.iter().all(stop) {
            words.retain(|word| !stop(word));
        }
        Ok(words)
    }

    // the word as a term, or as a phrase when it has several tokens, in each of `fields`
    fn whole(&self, word: &Word, fields: &[(Field, f32)]) -> anyhow::Result<DisjunctionMaxQuery> {
        let mut out = Vec::new();
        for &(field, boost) in fields {
            let mut tokens = self.tokens(field, &word.text)?;
            if field == self.fields.ident || field == self.fields.path_ident {
                // an identifier inside a quoted phrase does not stand for the phrase
                if !word.quoted || !word.text.contains(char::is_whitespace) {
                    out.extend(tokens.into_iter().map(|(_, t)| boosted(term(t), boost)));
                }
                continue;
            }
            // the first token at a position is the word, the others are its camelCase parts
            tokens.dedup_by_key(|(position, _)| *position);
            match tokens.len() {
                0 => {}
                1 => out.push(boosted(term(tokens.remove(0).1), boost)),
                _ => out.push(boosted(PhraseQuery::new_with_offset(tokens), boost)),
            }
        }
        Ok(any(out))
    }

    // the terms of a word that has several, those of one letter left out
    fn parts(&self, word: &Word) -> anyhow::Result<Vec<String>> {
        let tokens = self.tokens(self.fields.body, &word.text)?;
        let mut parts = Vec::new();
        if tokens.len() > 1 {
            for (_, part) in tokens {
                let text = text(&part);
                let stop = STOP_WORDS.contains(&text.as_str());
                if chars(&part) > 1 && !stop && !parts.contains(&text) {
                    parts.push(text);
                }
            }
        }
        Ok(parts)
    }

    // the terms that start with a word, else those one edit away, which match below `filters`, the shortest first
    //
    // a word with a digit is a version, a date or a hash, whose neighbors are other ones and no typos
    fn close_words(
        &self,
        word: &Word,
        fields: &[(Field, f32)],
        filters: &[Clause],
    ) -> anyhow::Result<Vec<String>> {
        let prefix = bare(&word.text).to_lowercase();
        if prefix.chars().count() < CLOSE_CHARS || prefix.contains(char::is_whitespace) {
            return Ok(Vec::new());
        }
        let edits = !prefix.contains(|c: char| c.is_ascii_digit());
        for edits in [false, true].into_iter().take(1 + usize::from(edits)) {
            let mut close = BTreeSet::new();
            for &(field, _) in fields {
                if !edits {
                    close.extend(self.terms_from(field, &prefix)?);
                } else if let [(_, token)] = &self.tokens(field, &word.text)?[..] {
                    close.extend(close_terms(&self.searcher, token.clone(), 1)?);
                }
            }
            let mut close: Vec<String> = close.into_iter().collect();
            close.sort_by_key(String::len);
            let mut out = Vec::new();
            for text in close {
                if out.len() == EXPANSIONS {
                    break;
                }
                if self.count(filters, terms([&text], fields))? > 0 {
                    out.push(text);
                }
            }
            if !out.is_empty() {
                return Ok(out);
            }
        }
        Ok(Vec::new())
    }

    // names in a raw field close to one of `words`, the nearest first
    fn close_names(&self, field: Field, words: &[&str]) -> anyhow::Result<Vec<String>> {
        let mut names = Vec::new();
        for distance in 0..=2 {
            for word in words {
                let word = bare(word);
                if word.chars().count() < CLOSE_CHARS {
                    continue;
                }
                let word = Term::from_field_text(field, &word.to_lowercase());
                for name in close_terms(&self.searcher, word, distance)? {
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
        }
        names.truncate(SUGGESTIONS);
        Ok(names)
    }

    // the entries with a match
    fn paths(&self, filters: &[Clause], query: impl Query) -> anyhow::Result<HashSet<String>> {
        let mut paths = HashSet::new();
        for address in self
            .searcher
            .search(&with(filters, query), &DocSetCollector)?
        {
            let chunk: TantivyDocument = self.searcher.doc(address)?;
            paths.extend(string(&chunk, self.fields.path));
        }
        Ok(paths)
    }

    // the fields a query looks at with their boosts, for one entry those that differ between its sections
    fn searched(&self, boost: &Boost, one_entry: bool) -> Vec<(Field, f32)> {
        let f = &self.fields;
        let mut fields = vec![
            (f.headings, boost.headings),
            (f.body, boost.body),
            (f.ident, boost.ident),
        ];
        if !one_entry {
            fields.extend([
                (f.title, boost.title),
                (f.tags_text, boost.tags),
                (f.path_text, boost.title),
                (f.path_ident, boost.title),
            ]);
        }
        fields
    }

    fn count(&self, filters: &[Clause], query: impl Query) -> anyhow::Result<usize> {
        Ok(self.searcher.search(&with(filters, query), &Count)?)
    }

    // the indexed terms of `field` that start with `prefix`
    fn terms_from(&self, field: Field, prefix: &str) -> anyhow::Result<BTreeSet<String>> {
        let mut out = BTreeSet::new();
        for segment in self.searcher.segment_readers() {
            let index = segment.inverted_index(field)?;
            let mut stream = index.terms().range().ge(prefix).into_stream()?;
            while stream.advance() && stream.key().starts_with(prefix.as_bytes()) {
                out.insert(String::from_utf8_lossy(stream.key()).into_owned());
            }
        }
        Ok(out)
    }

    // the terms of `text` in `field` with their positions
    fn tokens(&self, field: Field, text: &str) -> anyhow::Result<Vec<(usize, Term)>> {
        let mut analyzer = self.index.tokenizer_for_field(field)?;
        let mut stream = analyzer.token_stream(text);
        let mut out = Vec::new();
        stream.process(&mut |token| {
            out.push((token.position, Term::from_field_text(field, &token.text)));
        });
        Ok(out)
    }

    // the number of the best chunks, at most `limit`, and their entries, each with its chunks, in the order of their
    // scores
    fn entries(
        &self,
        query: &BooleanQuery,
        filters: &[Clause],
        limit: usize,
    ) -> anyhow::Result<(usize, Vec<Entry>)> {
        let top = TopDocs::with_limit(limit).order_by_score();
        let top = self.searcher.search(&with(filters, query.clone()), &top)?;
        let ranked = top.len();
        let mut entries: Vec<Entry> = Vec::new();
        let mut places = HashMap::new();
        for (_, address) in top {
            let chunk: TantivyDocument = self.searcher.doc(address)?;
            let path = string(&chunk, self.fields.path).unwrap_or_default();
            let place = *places.entry(path.clone()).or_insert(entries.len());
            if place == entries.len() {
                entries.push((path, Vec::new()));
            }
            entries[place].1.push(chunk);
        }
        Ok((ranked, entries))
    }

    // clauses that leave the score alone, with `hidden` for the entries that the default status leaves out
    fn filters(&self, q: &FindQuery, hidden: bool) -> Vec<Clause> {
        let f = &self.fields;
        let is = |field, value: &str| -> Box<dyn Query> {
            Box::new(term(Term::from_field_text(field, value)))
        };
        let mut must: Vec<Box<dyn Query>> = Vec::new();
        must.extend(q.project.iter().map(|project| is(f.project, project)));
        must.extend(q.kind.iter().map(|kind| is(f.kind, kind)));
        must.extend(q.tags.iter().map(|tag| is(f.tag, tag)));
        must.extend(q.within.iter().map(|within| self.inside(within)));
        let mut clauses: Vec<Clause> = Vec::new();
        match &q.status {
            StatusFilter::Only(status) => must.push(is(f.status, status)),
            StatusFilter::Default if q.within.as_deref().is_none_or(is_dir) => {
                let old = any(HIDDEN.map(|status| is(f.status, status)).into());
                if hidden {
                    must.push(Box::new(old));
                } else {
                    clauses.push((Occur::MustNot, Box::new(old)));
                }
            }
            StatusFilter::Default | StatusFilter::Any => {}
        }
        clauses.extend(
            must.into_iter().map(|query| -> Clause {
                (Occur::Must, Box::new(ConstScoreQuery::new(query, 0.0)))
            }),
        );
        clauses
    }

    // a directory is the range of the paths that start with it, `0` being the character after `/`
    fn inside(&self, within: &str) -> Box<dyn Query> {
        let path = |path: &str| Term::from_field_text(self.fields.path, path);
        match within.strip_suffix('/') {
            Some(dir) => Box::new(RangeQuery::new(
                Bound::Included(path(within)),
                Bound::Excluded(path(&format!("{dir}0"))),
            )),
            None => Box::new(term(path(within))),
        }
    }

    // the entry with `limit` of its sections after `offset`, and the number of all of them
    fn hit(
        &self,
        path: String,
        chunks: &[TantivyDocument],
        snippets: &SnippetGenerator,
        cfg: &SearchCfg,
        offset: usize,
        limit: usize,
    ) -> anyhow::Result<(usize, Hit)> {
        let f = &self.fields;
        let first = &chunks[0];
        let entry_bytes = number(first, f.entry_bytes);
        let sizes = if entry_bytes > WHOLE_BYTES as u64 {
            self.section_sizes(&path)?
        } else {
            HashMap::new()
        };
        // the best chunk for each command, as chunks of a section that prints whole have the same
        let mut places: Vec<(String, &TantivyDocument)> = Vec::new();
        for chunk in chunks {
            let more = match string(chunk, f.section_id) {
                None => format!("cahier read {path}"),
                Some(id) if sizes.get(&id).is_none_or(|size| *size <= WHOLE_BYTES) => {
                    format!("cahier read {path}#{id}")
                }
                Some(_) => {
                    let start = number(chunk, f.start_line);
                    let body = string(chunk, f.body).unwrap_or_default();
                    let end = start + newlines(&body);
                    format!("cahier read {path} --lines {start}-{end}")
                }
            };
            if places.iter().all(|(known, _)| *known != more) {
                places.push((more, chunk));
            }
        }
        let total = places.len();
        let sections = places
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(more, chunk)| {
                let id = string(chunk, f.section_id);
                let body = string(chunk, f.body).unwrap_or_default();
                let (at, snippet) = snippet(&body, id.as_deref(), snippets, cfg.snippet_chars);
                SectionHit {
                    id,
                    heading_path: string(chunk, f.headings).unwrap_or_default(),
                    line: number(chunk, f.start_line) + newlines(&body[..at]),
                    snippet,
                    more,
                }
            })
            .collect();
        let hit = Hit {
            title: string(first, f.title),
            kind: string(first, f.kind),
            status: string(first, f.status).filter(|status| status != NO_STATUS),
            updated: string(first, f.updated),
            path,
            entry_bytes,
            sections,
        };
        Ok((total, hit))
    }

    // the bytes of each section of an entry, which its chunks cover
    fn section_sizes(&self, path: &str) -> anyhow::Result<HashMap<String, usize>> {
        let mut sizes = HashMap::new();
        for address in self
            .searcher
            .search(&*self.inside(path), &DocSetCollector)?
        {
            let chunk: TantivyDocument = self.searcher.doc(address)?;
            if let Some(id) = string(&chunk, self.fields.section_id) {
                let body = string(&chunk, self.fields.body).unwrap_or_default();
                *sizes.entry(id).or_insert(0) += body.len() + 1;
            }
        }
        Ok(sizes)
    }
}

fn is_dir(within: &str) -> bool {
    within.ends_with('/')
}

fn term(term: Term) -> TermQuery {
    TermQuery::new(term, IndexRecordOption::WithFreqs)
}

fn boosted(query: impl Query, boost: f32) -> Box<dyn Query> {
    Box::new(BoostQuery::new(Box::new(query), boost))
}

// the score of the best of `queries`, not their sum
fn any(queries: Vec<Box<dyn Query>>) -> DisjunctionMaxQuery {
    DisjunctionMaxQuery::new(queries)
}

// any of `texts` as a term in any of `fields`
fn terms<'a>(
    texts: impl IntoIterator<Item = &'a String>,
    fields: &[(Field, f32)],
) -> DisjunctionMaxQuery {
    let mut out = Vec::new();
    for text in texts {
        for &(field, boost) in fields {
            out.push(boosted(term(Term::from_field_text(field, text)), boost));
        }
    }
    any(out)
}

// `score` for a match and the score of `best` on top, so that more words beat a better word
fn scored(best: DisjunctionMaxQuery, score: f32) -> Clause {
    let matched = ConstScoreQuery::new(Box::new(best.clone()), score);
    let both = BooleanQuery::union(vec![Box::new(best), Box::new(matched)]);
    (Occur::Should, Box::new(both))
}

fn with(filters: &[Clause], query: impl Query) -> BooleanQuery {
    let clause = |(occur, query): &Clause| (*occur, query.box_clone());
    let mut clauses: Vec<Clause> = filters.iter().map(clause).collect();
    clauses.push((Occur::Must, Box::new(query)));
    BooleanQuery::from(clauses)
}

fn text(term: &Term) -> String {
    term.value().as_str().unwrap_or_default().to_owned()
}

fn chars(term: &Term) -> usize {
    text(term).chars().count()
}

// a word without the punctuation around it
fn bare(word: &str) -> &str {
    word.trim_matches(|c: char| !c.is_alphanumeric())
}

fn string(doc: &TantivyDocument, field: Field) -> Option<String> {
    let value = doc.get_first(field)?;
    value.as_str().map(str::to_owned)
}

fn number(doc: &TantivyDocument, field: Field) -> u64 {
    let value = doc.get_first(field);
    value.and_then(|value| value.as_u64()).unwrap_or_default()
}

fn newlines(text: &str) -> u64 {
    text.matches('\n').count() as u64
}

// the terms of the field of `term` within `distance` edits of it, a swap of neighbors being one
fn close_terms(searcher: &Searcher, term: Term, distance: u8) -> anyhow::Result<BTreeSet<String>> {
    let field = term.field();
    let query = FuzzyTermQuery::new(term, distance, true);
    let mut out = BTreeSet::new();
    for segment in searcher.segment_readers() {
        let index = segment.inverted_index(field)?;
        let mut stream = index.terms().search(query.automaton()?).into_stream()?;
        while stream.advance() {
            out.insert(String::from_utf8_lossy(stream.key()).into_owned());
        }
    }
    Ok(out)
}

// quoted phrases and the words around them, without the regex syntax that agents carry over from rg
//
// what is left of the syntax, such as a `+` or a `:`, is no part of any token
fn words(query: &str) -> Vec<Word> {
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

// the part of `body` with the best matches on one line, and the offset of the first match in it
//
// the start of the text stands in when only the metadata matches, and the heading is left out as it is shown apart
fn snippet(
    body: &str,
    id: Option<&str>,
    snippets: &SnippetGenerator,
    max: usize,
) -> (usize, String) {
    let mut skip = body.len() - body.trim_start().len();
    let line = body[skip..].lines().next().unwrap_or_default();
    if line.starts_with('#')
        && id.is_some_and(|id| id.starts_with(&slug(line.trim_start_matches('#').trim())))
    {
        let rest = &body[skip + line.len()..];
        skip += line.len() + rest.len() - rest.trim_start().len();
    }
    let text = body[skip..].trim_end();
    if text.is_empty() {
        return (body.len() - body.trim_start().len(), String::new());
    }
    let best = snippets.snippet(text);
    let (range, at) = match best.highlighted().first() {
        Some(first) => {
            let range = best.fragment_range();
            let at = range.start + first.start;
            (range, at)
        }
        None => (0..text.floor_char_boundary(max), 0),
    };
    let space = |c: char| c.is_whitespace();
    let before = &text[..range.start];
    let word = before.len() - before.rfind(space).map_or(0, |at| at + 1);
    let start = range.start - if word > WORD_BYTES { 0 } else { word };
    let after = &text[range.end..];
    let word = after.find(space).unwrap_or(after.len());
    let end = range.end + if word > WORD_BYTES { 0 } else { word };
    let words: Vec<&str> = text[start..end].split_whitespace().collect();
    let dots = |cut| if cut { "..." } else { "" };
    let line = format!(
        "{}{}{}",
        dots(start > 0),
        words.join(" "),
        dots(end < text.len())
    );
    (skip + at, line)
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
