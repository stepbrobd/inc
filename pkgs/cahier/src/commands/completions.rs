//! `cahier completions`

use clap::CommandFactory;
use clap_complete::{Generator, generate, shells};
use clap_complete_nushell::Nushell;

use super::emit;
use crate::cli::{Cli, CompletionsArgs, Shell};
use crate::exit::Exit;

/// Prints the completion script of a shell, which needs neither a wiki nor its configuration
pub fn run(args: &CompletionsArgs) -> anyhow::Result<Exit> {
    emit(&match args.shell {
        Shell::Bash => script(shells::Bash),
        Shell::Fish => script(shells::Fish),
        Shell::Nushell => script(Nushell),
        Shell::Zsh => script(shells::Zsh),
    })?;
    Ok(Exit::Ok)
}

// in memory first, since the generator panics when stdout is closed
fn script(shell: impl Generator) -> String {
    let mut out = Vec::new();
    generate(shell, &mut Cli::command(), "cahier", &mut out);
    String::from_utf8_lossy(&out).into_owned()
}
