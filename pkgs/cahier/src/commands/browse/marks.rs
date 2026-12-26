//! The words of a search in the text of an entry

use std::collections::HashSet;
use std::ops::Range;

use tantivy::Term;
use tantivy::tokenizer::TextAnalyzer;

use crate::search::SearchIndex;
use crate::search::query::Found;

/// The words to mark in an entry
pub(super) struct Marks {
    analyzer: TextAnalyzer,
    terms: HashSet<String>,
}

impl Marks {
    pub(super) fn new(index: &SearchIndex) -> anyhow::Result<Marks> {
        Ok(Marks {
            analyzer: index.index.tokenizer_for_field(index.fields.body)?,
            terms: HashSet::new(),
        })
    }

    /// Forgets every word
    pub(super) fn clear(&mut self) {
        self.terms.clear();
    }

    /// Takes the terms of `text` in place of the last ones, without those that most of the wiki holds unless there
    /// are no others
    pub(super) fn look_for(
        &mut self,
        index: &SearchIndex,
        text: &str,
        found: &Found,
    ) -> anyhow::Result<()> {
        let common = (index.searcher.num_docs() / 4).max(50);
        let mut rare = HashSet::new();
        self.clear();
        for (_, term) in self.tokens(text) {
            let indexed = Term::from_field_text(index.fields.body, &term);
            if index.searcher.doc_freq(&indexed)? < common {
                rare.insert(term.clone());
            }
            self.terms.insert(term);
        }
        if !rare.is_empty() {
            self.terms = rare;
        }
        let searched = found.expanded.iter().flat_map(|word| &word.searched);
        self.terms.extend(searched.cloned());
        Ok(())
    }

    /// Where `text` has one of the words, in bytes
    pub(super) fn find(&mut self, text: &str) -> Vec<Range<usize>> {
        if self.terms.is_empty() {
            return Vec::new();
        }
        let mut tokens = self.tokens(text);
        tokens.retain(|(_, term)| self.terms.contains(term));
        tokens.into_iter().map(|(range, _)| range).collect()
    }

    fn tokens(&mut self, text: &str) -> Vec<(Range<usize>, String)> {
        let mut out = Vec::new();
        self.analyzer.token_stream(text).process(&mut |token| {
            out.push((token.offset_from..token.offset_to, token.text.clone()));
        });
        out
    }
}
