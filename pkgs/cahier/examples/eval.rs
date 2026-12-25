//! Measures `find` against searches whose wanted entry is known
//!
//! FILE has a row per search, tab-separated: the query, the path of the expected entry, the bytes the search returned
//! before and whether that was empty (0 or 1). Three more columns are optional: the rank of the entry in the earlier
//! result (0 when it was not there), the path for `--in`, and the lines (`A-B`) that a hit has to fall in. An empty
//! field is an unknown value, which its average leaves out.
//!
//! The rows may be private, so nothing here prints one.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use cahier::config::{self, Config};
use cahier::render;
use cahier::search::SearchIndex;
use cahier::search::query::{FindQuery, Found};
use clap::Parser;
use serde::Serialize;

const RANKS: [usize; 3] = [1, 3, 8];

#[derive(Parser)]
struct Args {
    file: PathBuf,
    #[arg(long)]
    root: Option<PathBuf>,
    #[arg(long)]
    json: bool,
}

struct Row {
    query: FindQuery,
    expected: String,
    lines: Option<(u64, u64)>,
    baseline: Outcome,
}

/// What a search returned, as far as it is known
#[derive(Default)]
struct Outcome {
    /// Counted from 1, 0 when the entry was not there
    rank: Option<usize>,
    bytes: Option<usize>,
    empty: Option<bool>,
}

/// Averages over the rows that have the value
#[derive(Serialize)]
struct Summary {
    /// The share of the rows with the entry within the first 1, 3 and 8
    recall: Option<[f64; 3]>,
    bytes_median: Option<usize>,
    bytes_p90: Option<usize>,
    empty: Option<f64>,
}

#[derive(Serialize)]
struct Report {
    rows: usize,
    find: Summary,
    baseline: Summary,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let root = config::root(args.root.as_deref())?;
    let cfg = Config::load(&root)?;
    let text = fs::read_to_string(&args.file)
        .with_context(|| format!("Cannot read {}", args.file.display()))?;
    let rows = rows(&text)?;
    let opened = SearchIndex::open(&root, &cfg)?;
    for warning in &opened.warnings {
        eprintln!("{warning}");
    }
    let mut found = Vec::new();
    for row in &rows {
        found.push(run(&opened.index, &cfg, row)?);
    }
    let report = Report {
        rows: rows.len(),
        find: summary(found.iter()),
        baseline: summary(rows.iter().map(|row| &row.baseline)),
    };
    if args.json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        print(&report);
    }
    Ok(())
}

fn rows(text: &str) -> anyhow::Result<Vec<Row>> {
    let rows = text.lines().enumerate();
    rows.map(|(i, line)| row(line).with_context(|| format!("Invalid row in line {}", i + 1)))
        .collect()
}

fn row(line: &str) -> anyhow::Result<Row> {
    let fields: Vec<&str> = line.split('\t').collect();
    if !(4..=7).contains(&fields.len()) {
        bail!("Expected 4 to 7 fields, found {}", fields.len());
    }
    let field = |i: usize| fields.get(i).copied().filter(|field| !field.is_empty());
    let number = |i| field(i).map(str::parse::<usize>).transpose();
    let lines = match field(6) {
        None => None,
        Some(range) => {
            let (from, to) = range.split_once('-').context("Expected lines as A-B")?;
            Some((from.parse()?, to.parse()?))
        }
    };
    Ok(Row {
        query: FindQuery {
            text: fields[0].to_owned(),
            within: field(5).map(str::to_owned),
            ..FindQuery::default()
        },
        expected: field(1).context("No expected path")?.to_owned(),
        lines,
        baseline: Outcome {
            bytes: number(2)?,
            empty: number(3)?.map(|empty| empty != 0),
            rank: number(4)?,
        },
    })
}

fn run(index: &SearchIndex, cfg: &Config, row: &Row) -> anyhow::Result<Outcome> {
    let found = index.find(&row.query, &cfg.search)?;
    let text = render::find_text(&found, &row.query, cfg.search.max_bytes);
    Ok(Outcome {
        rank: Some(rank(&found, &text, Path::new(&row.expected), row.lines)),
        bytes: Some(text.len()),
        empty: Some(found.total_entries == 0),
    })
}

// the place of the expected entry, or with `lines` that of the first section with a match there, in what was printed
//
// the byte budget can keep a hit off the page
fn rank(found: &Found, text: &str, expected: &Path, lines: Option<(u64, u64)>) -> usize {
    let mut place = 0;
    for hit in &found.hits {
        if lines.is_none() {
            place += 1;
            let shown = text
                .lines()
                .any(|line| line.starts_with(&format!("{}:", hit.path)));
            if shown && Path::new(&hit.path) == expected {
                return place;
            }
            continue;
        }
        for section in &hit.sections {
            place += 1;
            let shown = text.contains(&format!("  more: {}\n", section.more));
            let inside = lines.is_some_and(|(from, to)| (from..=to).contains(&section.line));
            if shown && inside && Path::new(&hit.path) == expected {
                return place;
            }
        }
    }
    0
}

fn summary<'a>(outcomes: impl Iterator<Item = &'a Outcome> + Clone) -> Summary {
    let ranks: Vec<usize> = outcomes.clone().filter_map(|o| o.rank).collect();
    let mut bytes: Vec<usize> = outcomes.clone().filter_map(|o| o.bytes).collect();
    bytes.sort_unstable();
    let empty: Vec<bool> = outcomes.filter_map(|o| o.empty).collect();
    Summary {
        recall: (!ranks.is_empty())
            .then(|| RANKS.map(|first| share(&ranks, |rank| (1..=first).contains(rank)))),
        bytes_median: quantile(&bytes, 0.5),
        bytes_p90: quantile(&bytes, 0.9),
        empty: (!empty.is_empty()).then(|| share(&empty, |empty| *empty)),
    }
}

fn share<T>(values: &[T], is: impl Fn(&T) -> bool) -> f64 {
    values.iter().filter(|value| is(value)).count() as f64 / values.len() as f64
}

// the smallest value that at least the share `q` of them does not exceed
fn quantile(sorted: &[usize], q: f64) -> Option<usize> {
    let place = (q * sorted.len() as f64).ceil() as usize;
    sorted.get(place.saturating_sub(1)).copied()
}

fn print(report: &Report) {
    println!("rows {}", report.rows);
    let (find, baseline) = (&report.find, &report.baseline);
    let share = |value: f64| format!("{value:.2}");
    for (i, first) in RANKS.iter().enumerate() {
        let recall = |summary: &Summary| summary.recall.map(|recall| share(recall[i]));
        line(&format!("recall@{first}"), recall(find), recall(baseline));
    }
    let bytes = |value: Option<usize>| value.map(|value| value.to_string());
    line(
        "bytes median",
        bytes(find.bytes_median),
        bytes(baseline.bytes_median),
    );
    line(
        "bytes p90",
        bytes(find.bytes_p90),
        bytes(baseline.bytes_p90),
    );
    line("empty", find.empty.map(share), baseline.empty.map(share));
}

fn line(name: &str, find: Option<String>, baseline: Option<String>) {
    // only an empty file has no value for find
    let find = find.unwrap_or_else(|| "unknown".to_owned());
    match baseline {
        Some(baseline) => println!("{name} {find}, baseline {baseline}"),
        None => println!("{name} {find}"),
    }
}
