//! One module per subcommand, and how they print

use std::io::{self, ErrorKind, Write};
use std::process::{Child, Command};

use anyhow::Context;
use nix::sys::signal::{SigSet, SigmaskHow, Signal};
use serde::Serialize;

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

/// Starts `command` with SIGTERM unblocked, which it would inherit from a caller that blocks it
pub(crate) fn spawn(command: &mut Command) -> io::Result<Child> {
    let before = SigSet::from_iter([Signal::SIGTERM]).thread_swap_mask(SigmaskHow::SIG_UNBLOCK)?;
    let child = command.spawn();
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
