//! The arguments of every command, whose doc comments are the help

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::entry::filter::Filter;

/// What holds for every command and what an agent branches on
const NOTES: &str = "\
A relative PATH in the wiki is taken from the working directory when that is inside it, else from its root.
read, graph and find --in then look in the root as well. commit and fmt refuse a name that is another file in the
working directory.

Exit codes:
  0  Success
  1  A failed check, a finding, a blocked sync or a command that could not run
  2  Wrong arguments or configuration
  3  Contention with another process or a moving branch, try again";

/// Check, search and sync a markdown wiki
#[derive(Debug, Parser)]
#[command(after_help = NOTES)]
pub struct Cli {
    // the display order lists the global flags after each subcommand's own
    /// Root of the wiki checkout, else $CAHIER_ROOT, else $HOME/Projects/cahier
    #[arg(long, global = true, value_name = "PATH", display_order = 100)]
    pub root: Option<PathBuf>,

    /// Print JSON
    #[arg(long, global = true, display_order = 101)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Check every entry against the schema and the layout rules
    Check(CheckArgs),
    /// Format markdown files, then run check
    Fmt(FmtArgs),
    /// Write the index table
    Index(IndexArgs),
    /// Commit named paths as one checked, signed commit
    Commit(CommitArgs),
    /// Check the messages, trailers and signatures of commits
    Log(LogArgs),
    /// Search the sections of entries
    Find(FindArgs),
    /// Print the context for a session in a project
    Context(ContextArgs),
    /// Print entries, sections or line ranges
    Read(ReadArgs),
    /// List entries by project, kind, tag, status or date
    List(ListArgs),
    /// List tags with entry counts, stale and superseded entries included
    Tags(TagsArgs),
    /// Search, read and walk along links, for a person at a terminal and without --json
    Browse,
    /// Print the links of an entry, a project or the whole wiki
    Graph(GraphArgs),
    /// Fetch, replay and push the branch
    Sync(SyncArgs),
    /// Print the sync state
    Status,
    /// Print the completions of a shell, which needs no wiki
    Completions(CompletionsArgs),
}

#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Rewrite British spellings to American ones outside code
    #[arg(long)]
    pub fix_spelling: bool,
}

#[derive(Debug, Args)]
#[command(
    after_help = "An entry whose structure the formatter would change is left as written with a warning."
)]
pub struct FmtArgs {
    /// Entries or directories to format, every entry when none is named
    #[arg(value_name = "PATH")]
    pub paths: Vec<String>,
}

#[derive(Debug, Args)]
pub struct IndexArgs {
    /// File to write, relative to the working directory, - for stdout, index.md at the root by default
    #[arg(short, long, value_name = "PATH")]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Args)]
#[command(
    after_help = "The commit of an agent needs --harness and --model, that of a person --manual."
)]
pub struct CommitArgs {
    /// Subject, a path scope and lowercase outside backticks, as 'projects/alpha: note the `Retry` limit'
    #[arg(short, long, value_name = "SUBJECT")]
    pub message: String,

    /// Harness that made the change, for the trailer
    #[arg(
        long,
        env = "CAHIER_HARNESS",
        hide_env_values = true,
        value_name = "NAME"
    )]
    pub harness: Option<String>,

    /// Model that made the change, for the trailer
    #[arg(long, env = "CAHIER_MODEL", hide_env_values = true, value_name = "ID")]
    pub model: Option<String>,

    /// Commit without a trailer, for a person's own change
    #[arg(long)]
    pub manual: bool,

    /// Run every check and stop before the commit
    #[arg(short = 'n', long)]
    pub dry_run: bool,

    /// Turn warnings into errors
    #[arg(long)]
    pub strict: bool,

    /// Files to commit, on top of HEAD, a removed one by its path
    #[arg(value_name = "PATH", required = true)]
    pub paths: Vec<String>,
}

#[derive(Debug, Args)]
pub struct LogArgs {
    // no doc comment, since rustdoc reads the placeholders as HTML
    #[arg(
        value_name = "RANGE",
        conflicts_with = "all",
        help = "Commits to check, <remote>/<branch>..HEAD by default"
    )]
    pub range: Option<String>,

    /// Check every commit of the branch
    #[arg(long)]
    pub all: bool,

    /// Also run check on the tree of each commit
    #[arg(long)]
    pub deep: bool,
}

#[derive(Debug, Args)]
#[command(
    after_help = "Without --status, stale and superseded entries are left out, except one that --in names."
)]
pub struct FindArgs {
    /// Search terms, a phrase in quotes that the shell keeps, as '"two words"'
    #[arg(value_name = "QUERY", required = true)]
    pub query: Vec<String>,

    #[command(flatten)]
    pub filter: Filter,

    /// Only this entry or the entries below this directory
    #[arg(long = "in", value_name = "PATH")]
    pub within: Option<String>,

    /// Entries to skip, or sections with --in ENTRY, to continue a cut result
    #[arg(long, default_value_t = 0)]
    pub offset: usize,

    // carried over from rg, the search never minds case
    #[arg(short, hide = true)]
    pub ignore_case: bool,
}

#[derive(Debug, Args)]
pub struct ContextArgs {
    /// Project, by default the one of the working directory's git checkout
    pub project: Option<String>,
}

#[derive(Debug, Args)]
#[command(after_help = "An entry above 12 KB prints as its outline unless --full is given.")]
pub struct ReadArgs {
    /// Entries to read, as PATH or PATH#section-id, where a section ends at the next heading, even a subheading
    #[arg(value_name = "TARGET", required = true)]
    pub targets: Vec<String>,

    /// Print whole entries at any size
    #[arg(long, conflicts_with = "lines")]
    pub full: bool,

    /// Print the lines from A to B
    #[arg(long, value_name = "A-B", value_parser = parse_lines)]
    pub lines: Option<LineRange>,
}

/// Inclusive range of lines, counted from 1
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineRange {
    pub start: usize,
    pub end: usize,
}

fn parse_lines(value: &str) -> Result<LineRange, String> {
    let invalid = || format!("Expected A-B with 1 <= A <= B, got {value}");
    let (start, end) = value.split_once('-').ok_or_else(invalid)?;
    let start: usize = start.parse().map_err(|_| invalid())?;
    let end: usize = end.parse().map_err(|_| invalid())?;
    if start == 0 || end < start {
        return Err(invalid());
    }
    Ok(LineRange { start, end })
}

#[derive(Debug, Args)]
#[command(after_help = "Without --status, stale and superseded entries are left out.")]
pub struct ListArgs {
    #[command(flatten)]
    pub filter: Filter,

    /// Only entries updated on or after this date, as YYYY-MM-DD
    #[arg(long, value_name = "DATE")]
    pub since: Option<String>,

    #[command(flatten)]
    pub page: PageArgs,
}

/// Which part of a listing to print
#[derive(Debug, Default, Args)]
pub struct PageArgs {
    /// Rows to skip, to continue a cut result
    #[arg(long, default_value_t = 0)]
    pub offset: usize,

    /// Print every row, for a pipe
    #[arg(long, conflicts_with = "offset")]
    pub all: bool,
}

#[derive(Debug, Args)]
pub struct TagsArgs {
    /// Only tags that start with this prefix
    pub prefix: Option<String>,

    #[command(flatten)]
    pub page: PageArgs,
}

#[derive(Debug, Args)]
pub struct GraphArgs {
    /// Entry whose links to show, the whole wiki in short when none is named
    #[arg(value_name = "PATH", conflicts_with = "project")]
    pub path: Option<String>,

    /// Links to follow from PATH, up to 5
    #[arg(long, value_name = "N", default_value_t = 1, requires = "path")]
    #[arg(value_parser = clap::value_parser!(u8).range(1..=5))]
    pub depth: u8,

    /// Only entries of this project or idea and what they are linked with
    #[arg(short, long, value_name = "NAME")]
    pub project: Option<String>,

    #[command(flatten)]
    pub page: PageArgs,
}

#[derive(Debug, Args)]
pub struct CompletionsArgs {
    /// Shell to complete commands in
    pub shell: Shell,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Shell {
    Bash,
    Fish,
    Nushell,
    Zsh,
}

#[derive(Debug, Args)]
pub struct SyncArgs {
    /// Also push the branch to every other remote
    #[arg(long)]
    pub mirror: bool,

    /// Print only blocks and failures
    #[arg(long)]
    pub quiet: bool,

    /// Take FILE as the result for the conflicting PATH, an empty FILE for a deletion, repeatable
    #[arg(long = "take", value_name = "PATH=FILE", value_parser = parse_take, requires = "onto")]
    pub takes: Vec<(String, Option<PathBuf>)>,

    /// The commit of the remote that the files given with --take were merged with, as the conflict prints it
    #[arg(long, value_name = "COMMIT", requires = "takes")]
    pub onto: Option<String>,

    /// Replay local commits onto history that was rewritten on the remote
    #[arg(long)]
    pub adopt: bool,
}

// splits at the first =, since a repository path holds none and FILE may, and None is a deletion
fn parse_take(value: &str) -> Result<(String, Option<PathBuf>), String> {
    let (path, file) = value
        .split_once('=')
        .ok_or_else(|| format!("Expected PATH=FILE, or PATH= for a deletion, got {value}"))?;
    if path.is_empty() {
        return Err(format!("Expected a path before =, got {value}"));
    }
    let file = (!file.is_empty()).then(|| PathBuf::from(file));
    Ok((path.to_owned(), file))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_split_at_first_equals() {
        assert_eq!(
            parse_take("projects/alpha/fact_one.md=/tmp/a=b"),
            Ok((
                "projects/alpha/fact_one.md".to_owned(),
                Some(PathBuf::from("/tmp/a=b"))
            ))
        );
        assert_eq!(
            parse_take("global/notes.md="),
            Ok(("global/notes.md".to_owned(), None))
        );
        assert!(parse_take("global/notes.md").is_err());
        assert!(parse_take("=/tmp/a").is_err());
    }
}
