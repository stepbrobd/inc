//! One module per subcommand, and how they print

use std::io::{self, ErrorKind, Write};
use std::process::{self, Child};

use anyhow::Context;
use nix::sys::signal::{SigSet, SigmaskHow, Signal};
use serde::Serialize;

use crate::cli::PageArgs;
use crate::render::past_the_end;
use crate::shell::command;

pub mod browse;
pub mod check;
pub mod commit;
pub mod completions;
pub mod context;
pub mod find;
pub mod fmt;
pub mod graph;
pub mod index;
pub mod list;
pub mod log;
pub mod read;
pub mod status;
pub mod sync;
pub mod tags;

/// Starts `program` with SIGTERM unblocked, which it would inherit from a caller that blocks it
pub(crate) fn spawn(program: &mut process::Command) -> io::Result<Child> {
    let before = SigSet::from_iter([Signal::SIGTERM]).thread_swap_mask(SigmaskHow::SIG_UNBLOCK)?;
    let child = program.spawn();
    before.thread_set_mask()?;
    child
}

/// Writes `text` to stdout, where a reader that stops early, as `head` does, is no failure
pub(crate) fn emit(text: &str) -> anyhow::Result<()> {
    match io::stdout().lock().write_all(text.as_bytes()) {
        Err(err) if err.kind() == ErrorKind::BrokenPipe => Ok(()),
        other => other.context("Cannot write to stdout"),
    }
}

/// Writes `value` as one line of JSON, like [`emit`]
pub(crate) fn emit_json(value: &impl Serialize) -> anyhow::Result<()> {
    emit(&(serde_json::to_string(value)? + "\n"))
}

/// Bytes of the rows one call prints
const PAGE_BYTES: usize = 16 * 1024;

/// The end of a JSON listing that leaves rows out
#[derive(Serialize)]
struct End {
    shown: usize,
    total: usize,
    /// The command for the next rows
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<String>,
}

/// Prints `rows` from the offset of `page` on, as many as fit into 16 KB, or all of them when asked to
///
/// Unless every row is printed, a last line tells how many there are, with the command for the next ones,
/// which is the one with `args` and an offset.
pub(crate) fn print_page(
    rows: &[String],
    what: &str,
    page: &PageArgs,
    json: bool,
    args: &[&str],
) -> anyhow::Result<()> {
    let total = rows.len();
    let (mut out, mut shown) = (String::new(), 0);
    for row in rows.iter().skip(page.offset) {
        if shown > 0 && !page.all && out.len() + row.len() >= PAGE_BYTES {
            break;
        }
        out.push_str(row);
        out.push('\n');
        shown += 1;
    }
    let at = page.offset + shown;
    let next = (at < total).then(|| {
        let at = at.to_string();
        let json = json.then_some("--json");
        let args = args.iter().copied().chain(json).chain(["--offset", &at]);
        command(&args.collect::<Vec<_>>())
    });
    if shown == total {
        return emit(&out);
    }
    if json {
        emit(&out)?;
        return emit_json(&End { shown, total, next });
    }
    if shown == 0 {
        out.push_str(&past_the_end(page.offset, total, what));
    } else {
        let more = next.map_or(String::new(), |next| format!(" More: {next}"));
        out.push_str(&format!("{shown} of {total} {what}.{more}\n"));
    }
    emit(&out)
}
