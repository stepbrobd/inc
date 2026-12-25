use std::process::ExitCode;

use cahier::cli::{Cli, Command};
use cahier::config::{self, Config};
use cahier::exit::Exit;
use clap::Parser;

fn main() -> ExitCode {
    // clap exits with 2 on a usage error and with 0 after printing help
    let cli = Cli::parse();
    let _config = match load_config(&cli) {
        Ok(config) => config,
        Err(err) => {
            eprintln!("{err:#}");
            return Exit::Usage.into();
        }
    };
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

fn load_config(cli: &Cli) -> anyhow::Result<Config> {
    let root = config::root(cli.root.as_deref())?;
    Config::load(&root)
}

fn not_implemented() -> Exit {
    eprintln!("Not implemented yet");
    Exit::Failed
}
