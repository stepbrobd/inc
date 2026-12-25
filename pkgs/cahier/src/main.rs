use std::process::ExitCode;

use cahier::cli::{Cli, Command};
use cahier::exit::Exit;
use clap::Parser;

fn main() -> ExitCode {
    // clap exits with 2 on a usage error and with 0 after printing help
    let cli = Cli::parse();
    let exit = match cli.command {
        Command::Check(_)
        | Command::Fmt(_)
        | Command::Index(_)
        | Command::Commit(_)
        | Command::Log(_)
        | Command::Hook(_)
        | Command::Find(_)
        | Command::Context(_)
        | Command::Read(_)
        | Command::List(_)
        | Command::Tags(_)
        | Command::Sync(_)
        | Command::Status
        | Command::Eval(_) => not_implemented(),
    };
    exit.into()
}

fn not_implemented() -> Exit {
    eprintln!("Not implemented yet");
    Exit::Failed
}
