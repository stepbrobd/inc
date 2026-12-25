//! Text output within a byte budget

use crate::cli::cahier;
use crate::commands::list::past_the_end;
use crate::commands::read::size;
use crate::search::query::{Expanded, FindQuery, Found, Hit, SectionHit};

// terms shown for each word that was not found
const EXPANSIONS: usize = 5;

// a query of many unknown words, or a long one, does not push out the results
const LISTED_BYTES: usize = 600;

/// The page `found` as text of at most `max_bytes`, which ends with what was left out and how to get it
///
/// Entries that do not fit move to the next page. Second sections fill the room that is left, and the first section of
/// the page is shown at any size.
pub fn find_text(found: &Found, q: &FindQuery, max_bytes: usize) -> String {
    let expanded: Vec<String> = found.expanded.iter().map(expansion).collect();
    let mut out = listed("Not found exactly", &expanded, "");
    out.push_str(&listed(
        "Only in stale or superseded entries",
        &found.only_hidden,
        " (--status any)",
    ));
    out.push_str(&listed("Only outside the filters", &found.only_outside, ""));
    out.push_str(&listed("Closest tags", &found.suggestions, ""));
    if found.total_entries == 0 {
        out.push_str("No matches.\n");
        out.push_str(&hidden(found));
        return out;
    }
    if found.hits.is_empty() {
        let (total, what) = total(found);
        out.push_str(&past_the_end(q.offset, total, what));
        return out;
    }
    let sections: usize = found.hits.iter().map(|hit| hit.sections.len()).sum();
    // room for the longest footer, that of a cut page
    //
    // it is made with all sections shown, which may leave no next page to name
    let next = format!(" More: --offset {}", q.offset + sections);
    let footer_bytes = footer(found, q, found.hits.len(), sections, true).len() + next.len();
    let budget = max_bytes.saturating_sub(footer_bytes);
    // the best section of every entry goes before the second one of any
    let mut blocks = vec![String::new(); found.hits.len()];
    let (mut used, mut shown) = (out.len(), 0);
    let rounds = found.hits.iter().map(|hit| hit.sections.len()).max();
    'page: for round in 0..rounds.unwrap_or_default() {
        for (hit, block) in found.hits.iter().zip(&mut blocks) {
            let Some(section) = hit.sections.get(round) else {
                continue;
            };
            let mut more = if round == 0 {
                head(hit, section)
            } else {
                String::new()
            };
            more.push_str(&body(section));
            if shown > 0 && used + more.len() > budget {
                break 'page;
            }
            used += more.len();
            shown += 1;
            block.push_str(&more);
        }
    }
    out.push_str(&blocks.concat());
    let entries = shown.min(found.hits.len());
    let cut = shown < sections || found.next_offset.is_some();
    out.push_str(&footer(found, q, entries, shown, cut));
    out
}

fn head(hit: &Hit, first: &SectionHit) -> String {
    let what: Vec<&str> = [&hit.kind, &hit.status, &hit.updated]
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect();
    let mut facts = vec![size(hit.entry_bytes as usize)];
    if !what.is_empty() {
        facts.insert(0, what.join(" "));
    }
    let mut out = format!("{}:{}", hit.path, first.line);
    if let Some(title) = &hit.title {
        out.push_str(&format!("  {title}"));
    }
    out.push_str(&format!("  [{}]\n", facts.join(", ")));
    out
}

fn body(section: &SectionHit) -> String {
    [&section.heading_path, &section.snippet]
        .into_iter()
        .filter(|line| !line.is_empty())
        .map(|line| format!("  {line}\n"))
        .chain([format!("  more: {}\n", section.more)])
        .collect()
}

// each command ends its line, so that it can be copied without the advice
fn footer(found: &Found, q: &FindQuery, entries: usize, sections: usize, cut: bool) -> String {
    let (total, what) = total(found);
    let shown = match found.entry_sections {
        Some(_) => sections,
        None => entries,
    };
    let mut out = format!("{shown} of {total} {what}");
    if found.matching_sections > found.ranked_sections {
        out.push_str(&format!(
            ", from the best {} of {} sections",
            found.ranked_sections, found.matching_sections
        ));
    }
    out.push('.');
    let next = q.offset + shown;
    if cut && next < total {
        out.push_str(&format!(" More: --offset {next}"));
    }
    out.push('\n');
    if cut && let Some(hit) = found.hits.first() {
        out.push_str(&format!(
            "Whole entry: {} read {} --full\n",
            cahier(),
            hit.path
        ));
    }
    out.push_str(&hidden(found));
    out
}

// the results on all pages and what they are, for one entry its sections
fn total(found: &Found) -> (usize, &'static str) {
    match found.entry_sections {
        Some(total) => (total, "sections"),
        None => (found.total_entries, "entries"),
    }
}

fn hidden(found: &Found) -> String {
    match found.hidden_entries {
        0 => String::new(),
        n => format!("{n} stale or superseded entries also match: --status any\n"),
    }
}

// what a word that was not found stands for
fn expansion(Expanded { word, searched }: &Expanded) -> String {
    let more = searched.len().saturating_sub(EXPANSIONS);
    let shown = searched[..searched.len() - more].join(", ");
    match (searched.len(), more) {
        (0, _) => format!("{word} (nothing close)"),
        (_, 0) => format!("{word} (searched {shown})"),
        _ => format!("{word} (searched {shown} and {more} more)"),
    }
}

// one line of `words` that ends with `note` even when the words are cut, none without any
fn listed(what: &str, words: &[String], note: &str) -> String {
    if words.is_empty() {
        return String::new();
    }
    let mut line = format!("{what}: {}", words.join(", "));
    if line.len() > LISTED_BYTES {
        line.truncate(line.floor_char_boundary(LISTED_BYTES));
        line.push_str("...");
    }
    line + note + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(entries: usize, sections: usize, bytes: usize) -> Found {
        let section = SectionHit {
            id: Some("a".to_owned()),
            heading_path: String::new(),
            line: 1,
            snippet: "x".repeat(bytes),
            more: "cahier read a.md#a".to_owned(),
        };
        let hit = Hit {
            path: "a.md".to_owned(),
            title: None,
            kind: None,
            status: None,
            updated: None,
            entry_bytes: 1,
            sections: vec![section; sections],
        };
        Found {
            hits: vec![hit; entries],
            total_entries: 100 + entries,
            entry_sections: (entries == 1).then_some(100 + sections),
            ranked_sections: 200,
            matching_sections: 1234,
            hidden_entries: 12,
            only_hidden: vec!["y".repeat(1000)],
            only_outside: Vec::new(),
            expanded: Vec::new(),
            suggestions: Vec::new(),
            next_offset: None,
        }
    }

    #[test]
    fn a_cut_line_keeps_its_note() {
        let out = find_text(&found(1, 1, 300), &FindQuery::default(), 4096);
        let line = out.lines().next().unwrap();
        assert!(line.ends_with("yyy... (--status any)"), "{line}");
    }

    // the last page of sections and of entries, with texts that end at every distance from the limit
    #[test]
    fn a_cut_page_has_room_for_its_footer() {
        let q = FindQuery {
            offset: 100,
            ..FindQuery::default()
        };
        for (entries, sections) in [(1, 9), (8, 1)] {
            for bytes in 300..700 {
                let out = find_text(&found(entries, sections, bytes), &q, 4096);
                assert!(out.len() <= 4096, "{} at {bytes}", out.len());
            }
        }
    }
}
