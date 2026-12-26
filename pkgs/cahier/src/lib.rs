//! The command `cahier`, which checks, searches and syncs a wiki of markdown entries
//!
//! `cli` holds the arguments and `commands` one module for each subcommand. A command reads its arguments and prints,
//! and the module of the same name here, where there is one, does the work and knows nothing of the command.
//!
//! What reads entries starts from a `snapshot`, which holds the files of the worktree or of a commit, and `entry` reads
//! and checks one. The search alone reads the files that changed since its index was written.
//!
//! Three locks keep processes apart. A commit and each step of a sync that moves the branch hold the one of the
//! repository, a whole sync run holds one of its own, and an update of the search index holds one in the cache.

/// `eprintln` for the whole crate, where a reader of stderr that stopped early is no failure
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

pub mod atomic;
pub mod cli;
pub mod commands;
pub mod commit;
pub mod config;
pub mod entry;
pub mod exit;
pub mod fmt;
pub mod git;
pub mod graph;
pub mod head;
pub mod history;
pub mod index;
pub mod lock;
pub mod message;
pub mod problem;
mod process;
pub mod prose;
pub mod render;
pub mod search;
pub mod sections;
pub mod shell;
pub mod snapshot;
pub mod sync;
