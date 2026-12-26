//! Text output within a byte budget

use crate::search::query::{Expanded, FindQuery, Found, Hit, SectionHit};
use crate::shell::command;

/// Entries and sections up to this size print whole
pub(crate) const WHOLE_BYTES: usize = 12288;

// terms shown for each word that was not found
const EXPANSIONS: usize = 5;

// a query of many unknown words, or a long one, does not push out the results
const LISTED_BYTES: usize = 600;

/// `bytes` below 1 KB, else KB rounded up, so that what prints whole never shows more than 12 KB
pub(crate) fn size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}

/// The line of a page that starts after the last of `total` results
pub(crate) fn past_the_end(offset: usize, total: usize, what: &str) -> String {
    format!("--offset {offset} is past the end, there are {total} {what}.\n")
}

/// The page `found` as text of at most `max_bytes`, which ends with what was left out and how to get it
///
/// What does not fit moves to the next page, and the first section of the page is shown at any size. `found` is cut to
/// what is shown, so that the JSON output is the same page.
pub fn find_text(found: &mut Found, q: &FindQuery, max_bytes: usize) -> String {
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
    found.next_offset = Some(q.offset + sections);
    let budget = max_bytes.saturating_sub(footer(found, sections).len());
    let mut shown = 0;
    'page: for hit in &found.hits {
        for (at, section) in hit.sections.iter().enumerate() {
            let mut block = String::new();
            if at == 0 {
                block = head(hit, section);
            }
            block.push_str(&body(section));
            if shown > 0 && out.len() + block.len() > budget {
                break 'page;
            }
            out.push_str(&block);
            shown += 1;
        }
    }
    let next = q.offset + shown;
    found.next_offset = (next < total(found).0).then_some(next);
    out.push_str(&footer(found, shown));
    // a page has one entry with many sections or many entries with one
    match &mut found.hits[..] {
        [hit] => hit.sections.truncate(shown),
        _ => found.hits.truncate(shown),
    }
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
fn footer(found: &Found, shown: usize) -> String {
    let (total, what) = total(found);
    let mut out = format!("{shown} of {total} {what}");
    if found.matching_sections > found.ranked_sections {
        out.push_str(&format!(
            ", from the best {} of {} sections",
            found.ranked_sections, found.matching_sections
        ));
    }
    out.push('.');
    if let Some(next) = found.next_offset {
        out.push_str(&format!(" More: --offset {next}"));
    }
    out.push('\n');
    if found.next_offset.is_some()
        && let Some(hit) = found.hits.first()
    {
        let read = command(&["read", &hit.path, "--full"]);
        out.push_str(&format!("Whole entry: {read}\n"));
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
