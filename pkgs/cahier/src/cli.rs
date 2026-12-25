use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// Check, search and sync a markdown wiki
#[derive(Debug, Parser)]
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
    /// Run as a git hook
    Hook(HookArgs),
    /// Search the sections of entries
    Find(FindArgs),
    /// Print the context for a session in a project
    Context(ContextArgs),
    /// Print entries, sections or line ranges
    Read(ReadArgs),
    /// List entries by project, kind, tag, status or date
    List(ListArgs),
    /// List tags with entry counts
    Tags(TagsArgs),
    /// Fetch, replay and push the branch
    Sync(SyncArgs),
    /// Print the sync state
    Status,
    /// Measure search against a file of queries and expected entries
    #[command(hide = true)]
    Eval(EvalArgs),
}

#[derive(Debug, Args)]
pub struct CheckArgs {
    /// Rewrite British spellings to American ones outside code
    #[arg(long)]
    pub fix_spelling: bool,
}

#[derive(Debug, Args)]
pub struct FmtArgs {
    /// Entries to format, every entry when none is named
    #[arg(value_name = "PATH")]
    pub paths: Vec<PathBuf>,
}

#[derive(Debug, Args)]
pub struct IndexArgs {
    /// File to write, - for stdout, index.md at the root by default
    #[arg(short, long, value_name = "PATH")]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct CommitArgs {
    /// Subject line, as scope: summary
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

    /// Files or directories to commit, on top of HEAD
    #[arg(value_name = "PATH")]
    pub paths: Vec<String>,
}

#[derive(Debug, Args)]
pub struct LogArgs {
    /// Commits to check, <remote>/<branch>..HEAD by default
    #[arg(value_name = "RANGE", conflicts_with = "all")]
    pub range: Option<String>,

    /// Check every commit of the branch
    #[arg(long)]
    pub all: bool,

    /// Also run check on the tree of each commit
    #[arg(long)]
    pub deep: bool,
}

#[derive(Debug, Args)]
pub struct HookArgs {
    #[command(subcommand)]
    pub hook: Hook,
}

#[derive(Debug, Subcommand)]
pub enum Hook {
    /// Check the message file of a commit-msg hook
    CommitMsg(CommitMsgArgs),
}

#[derive(Debug, Args)]
pub struct CommitMsgArgs {
    /// Message file that git passes to the hook
    pub file: PathBuf,

    /// Rewrite the file with the fixes that can be made
    #[arg(long)]
    pub fix: bool,
}

#[derive(Debug, Args)]
pub struct FindArgs {
    /// Search terms, quoted text as a phrase
    #[arg(value_name = "QUERY", required = true)]
    pub query: Vec<String>,

    /// Only entries of this project
    #[arg(short, long)]
    pub project: Option<String>,

    /// Only entries of this kind
    #[arg(long)]
    pub kind: Option<String>,

    /// Only entries with this tag, repeatable
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,

    /// Only entries with this status, or any to include stale and superseded entries
    #[arg(long)]
    pub status: Option<String>,

    /// Entries to skip, to continue a cut result
    #[arg(long, default_value_t = 0)]
    pub offset: usize,
}

#[derive(Debug, Args)]
pub struct ContextArgs {
    /// Project, by default the one of the working directory's git checkout
    pub project: Option<String>,
}

#[derive(Debug, Args)]
pub struct ReadArgs {
    /// Entries to read, as PATH or PATH#section-id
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
pub struct ListArgs {
    /// Only entries of this project
    #[arg(short, long)]
    pub project: Option<String>,

    /// Only entries of this kind
    #[arg(long)]
    pub kind: Option<String>,

    /// Only entries with this tag, repeatable
    #[arg(long = "tag", value_name = "TAG")]
    pub tags: Vec<String>,

    /// Only entries with this status
    #[arg(long)]
    pub status: Option<String>,

    /// Only entries updated on or after this date, as YYYY-MM-DD
    #[arg(long, value_name = "DATE")]
    pub since: Option<String>,
}

#[derive(Debug, Args)]
pub struct TagsArgs {
    /// Only tags that start with this prefix
    pub prefix: Option<String>,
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
    #[arg(long = "take", value_name = "PATH=FILE", value_parser = parse_take)]
    pub takes: Vec<(String, Option<PathBuf>)>,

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

#[derive(Debug, Args)]
pub struct EvalArgs {
    /// Tab-separated rows of query, expected path, baseline bytes and baseline empty flag
    pub file: PathBuf,
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use clap::CommandFactory;
    use clap::error::ErrorKind;

    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("cahier").chain(args.iter().copied()))
    }

    #[test]
    fn definition_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn global_flags_after_subcommand() {
        let cli = parse(&["check", "--root", "/srv/wiki", "--json"]).unwrap();
        assert_eq!(cli.root, Some(PathBuf::from("/srv/wiki")));
        assert!(cli.json);
        assert!(matches!(cli.command, Command::Check(_)));
    }

    #[test]
    fn eval_is_hidden_and_parses() {
        assert!(
            Cli::command()
                .find_subcommand("eval")
                .unwrap()
                .is_hide_set()
        );
        let cli = parse(&["eval", "pairs.tsv"]).unwrap();
        assert!(matches!(cli.command, Command::Eval(a) if a.file == Path::new("pairs.tsv")));
    }

    #[test]
    fn hook_commit_msg() {
        let cli = parse(&["hook", "commit-msg", "msg.txt", "--fix"]).unwrap();
        let Command::Hook(HookArgs {
            hook: Hook::CommitMsg(args),
        }) = cli.command
        else {
            panic!("expected hook commit-msg");
        };
        assert_eq!(args.file, PathBuf::from("msg.txt"));
        assert!(args.fix);
    }

    #[test]
    fn commit_flags_and_paths_after_separator() {
        let cli = parse(&[
            "commit",
            "-m",
            "projects/alpha: record a test",
            "--harness",
            "Example Editor",
            "--model",
            "model-1",
            "-n",
            "--strict",
            "--",
            "-odd.md",
        ])
        .unwrap();
        let Command::Commit(args) = cli.command else {
            panic!("expected commit");
        };
        assert_eq!(args.message, "projects/alpha: record a test");
        assert_eq!(args.harness.as_deref(), Some("Example Editor"));
        assert_eq!(args.model.as_deref(), Some("model-1"));
        assert!(args.dry_run && args.strict && !args.manual);
        assert_eq!(args.paths, ["-odd.md"]);
    }

    #[test]
    fn log_range_conflicts_with_all() {
        let err = parse(&["log", "a..b", "--all"]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::ArgumentConflict);
    }

    #[test]
    fn read_full_conflicts_with_lines() {
        let err = parse(&["read", "a.md", "--full", "--lines", "1-2"]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::ArgumentConflict);
    }

    #[test]
    fn find_and_read_need_an_argument() {
        for args in [&["find"][..], &["read"][..]] {
            let err = parse(args).unwrap_err();
            assert_eq!(err.kind(), ErrorKind::MissingRequiredArgument);
        }
    }

    #[test]
    fn find_filters() {
        let cli = parse(&[
            "find", "retry", "limit", "-p", "alpha", "--kind", "fact", "--tag", "a", "--tag", "b",
            "--status", "any", "--offset", "8",
        ])
        .unwrap();
        let Command::Find(args) = cli.command else {
            panic!("expected find");
        };
        assert_eq!(args.query, ["retry", "limit"]);
        assert_eq!(args.project.as_deref(), Some("alpha"));
        assert_eq!(args.kind.as_deref(), Some("fact"));
        assert_eq!(args.tags, ["a", "b"]);
        assert_eq!(args.status.as_deref(), Some("any"));
        assert_eq!(args.offset, 8);
    }

    #[test]
    fn lines_ranges() {
        assert_eq!(parse_lines("3-7"), Ok(LineRange { start: 3, end: 7 }));
        assert_eq!(parse_lines("4-4"), Ok(LineRange { start: 4, end: 4 }));
        for bad in ["0-2", "7-3", "5", "a-b", "-3", "3-"] {
            assert!(parse_lines(bad).is_err(), "{bad} was accepted");
        }
    }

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

    #[test]
    fn sync_takes_repeat() {
        let cli = parse(&[
            "sync",
            "--take",
            "global/notes.md=/tmp/one",
            "--take",
            "global/notes.md=",
            "--mirror",
            "--quiet",
        ])
        .unwrap();
        let Command::Sync(args) = cli.command else {
            panic!("expected sync");
        };
        assert_eq!(
            args.takes,
            [
                (
                    "global/notes.md".to_owned(),
                    Some(PathBuf::from("/tmp/one"))
                ),
                ("global/notes.md".to_owned(), None),
            ]
        );
        assert!(args.mirror && args.quiet && !args.adopt);
    }

    #[test]
    fn find_leading_hyphen_needs_separator() {
        let err = parse(&["find", "-y"]).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::UnknownArgument);
        let rendered = err.render().to_string();
        assert!(rendered.contains("-- -y"), "{rendered}");
    }

    #[test]
    fn find_after_separator_takes_hyphen_query() {
        let cli = parse(&["find", "--", "-y"]).unwrap();
        let Command::Find(args) = cli.command else {
            panic!("expected find");
        };
        assert_eq!(args.query, ["-y"]);
    }

    #[test]
    fn find_flags_after_query_stay_flags() {
        let cli = parse(&["find", "a -y", "--kind", "fact"]).unwrap();
        let Command::Find(args) = cli.command else {
            panic!("expected find");
        };
        assert_eq!(args.query, ["a -y"]);
        assert_eq!(args.kind.as_deref(), Some("fact"));
    }

    #[test]
    fn commit_help_hides_env_values() {
        let cmd = Cli::command();
        let commit = cmd.find_subcommand("commit").unwrap();
        for id in ["harness", "model"] {
            let arg = commit.get_arguments().find(|a| a.get_id() == id).unwrap();
            assert!(arg.get_env().is_some(), "{id} reads no variable");
            assert!(
                arg.is_hide_env_values_set(),
                "{id} shows its variable's value"
            );
        }
    }
}
