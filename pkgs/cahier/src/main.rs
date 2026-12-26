use std::path::PathBuf;
use std::process::ExitCode;

use cahier::cli::{Cli, Command};
use cahier::commands;
use cahier::config::{self, Config};
use cahier::exit::{Exit, Usage};
use cahier::shell::carry_root;
use clap::Parser;

fn main() -> ExitCode {
    // clap exits with 2 on a usage error and with 0 after printing help
    let cli = Cli::parse();
    if let Command::Completions(args) = &cli.command {
        return finish(commands::completions::run(args));
    }
    let (root, config) = match load_config(&cli) {
        Ok(loaded) => loaded,
        Err(err) => {
            eprintln!("{err:#}");
            return Exit::Usage.into();
        }
    };
    let result = match &cli.command {
        Command::Check(args) => commands::check::run(&root, &config, cli.json, args),
        Command::Fmt(args) => commands::fmt::run(&root, &config, cli.json, args),
        Command::Index(args) => commands::index::run(&root, &config, cli.json, args),
        Command::Commit(args) => commands::commit::run(&root, &config, cli.json, args),
        Command::Log(args) => commands::log::run(&root, &config, cli.json, args),
        Command::Find(args) => commands::find::run(&root, &config, cli.json, args),
        Command::Context(args) => commands::context::run(&root, &config, cli.json, args),
        Command::List(args) => commands::list::run(&root, &config, cli.json, args),
        Command::Tags(args) => commands::tags::run(&root, &config, cli.json, args),
        Command::Read(args) => commands::read::run(&root, &config, cli.json, args),
        Command::Browse => commands::browse::run(&root, &config, cli.json),
        Command::Graph(args) => commands::graph::run(&root, &config, cli.json, args),
        Command::Sync(args) => commands::sync::run(&root, &config, cli.json, args),
        Command::Status => commands::status::run(&root, &config, cli.json),
        Command::Completions(args) => commands::completions::run(args),
    };
    finish(result)
}

fn finish(result: anyhow::Result<Exit>) -> ExitCode {
    // an error is a check that could not run, which fails like a failed one
    match result {
        Ok(exit) => exit.into(),
        Err(err) => {
            eprintln!("{err:#}");
            let usage = err.is::<Usage>();
            if usage { Exit::Usage } else { Exit::Failed }.into()
        }
    }
}

fn load_config(cli: &Cli) -> anyhow::Result<(PathBuf, Config)> {
    if let Some(root) = &cli.root {
        carry_root(root)?;
    }
    let root = config::root(cli.root.as_deref())?;
    let config = Config::load(&root)?;
    Ok((root, config))
}
