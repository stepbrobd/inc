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
pub mod snapshot;
pub mod sync;
