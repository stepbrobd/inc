//! The configuration of a wiki in its `cahier.toml`, and where the wiki is

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, bail, ensure};
use regex::Regex;
use serde::Deserialize;

/// Name of the configuration file at the root of the wiki
pub const FILE: &str = "cahier.toml";

/// Data of a wiki checkout, read from its `cahier.toml`
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub schema: Schema,
    pub commits: Commits,
    pub prose: Prose,
    pub sync: SyncCfg,
    pub search: SearchCfg,
    /// The text it was read from
    #[serde(skip)]
    pub text: String,
}

/// Entry schema and layout
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    pub kinds: Vec<String>,
    pub statuses: Vec<String>,
    /// Frontmatter fields in their canonical order
    pub fields: Vec<String>,
    pub skip_dirs: Vec<String>,
    /// Inclusive ranges of code points that entries must not contain
    pub bad_code_points: Vec<(u32, u32)>,
    /// Kinds that live in their own subdirectory, by kind
    pub kind_subdirs: BTreeMap<String, String>,
    pub patterns: Patterns,
}

impl Schema {
    /// Whether `author` of an entry names an llm, as `vendor/model-id`
    pub fn is_llm_author(&self, author: &str) -> bool {
        self.patterns.model_author.is_match(author)
    }
}

/// Patterns of names in paths and frontmatter
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Patterns {
    #[serde(deserialize_with = "regex")]
    pub file: Regex,
    #[serde(deserialize_with = "regex")]
    pub project_dir: Regex,
    #[serde(deserialize_with = "regex")]
    pub tag: Regex,
    #[serde(deserialize_with = "regex")]
    pub model_author: Regex,
    #[serde(deserialize_with = "regex")]
    pub model: Regex,
}

/// Commit identity, trailer and scope rules
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Commits {
    /// Author and committer of every new commit, as `Name <email>`
    pub identity: String,
    /// Earlier identities, valid for commits made before the given unix time
    pub retired: BTreeMap<String, i64>,
    pub harnesses: Vec<String>,
    /// Other spellings of a harness in an existing trailer
    pub harness_aliases: BTreeMap<String, String>,
    /// Names a caller may pass for a harness, matched without case
    pub input_aliases: BTreeMap<String, String>,
    /// Key of the trailer that names the harness and the model
    pub trailer: String,
    pub max_scopes: usize,
    /// Directories whose children are scopes of their own
    pub sibling_roots: Vec<String>,
}

/// Prose rules for added lines and spelling fixes
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prose {
    #[serde(deserialize_with = "regex")]
    pub banned: Regex,
    /// Rewrites applied in order outside code
    pub spelling: Vec<Spelling>,
    #[serde(deserialize_with = "regex")]
    pub typographic: Regex,
    #[serde(deserialize_with = "regex")]
    pub spelled_durations: Regex,
    #[serde(deserialize_with = "regex")]
    pub abbreviated_durations: Regex,
    pub rules: Vec<Rule>,
}

/// A spelling rewrite, `replace` names groups as `${1}`
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spelling {
    #[serde(deserialize_with = "regex")]
    pub pattern: Regex,
    pub replace: String,
}

/// A warning for a match of `pattern` in a line with its code spans blanked
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[serde(deserialize_with = "regex")]
    pub pattern: Regex,
    pub label: String,
    /// Drops the warning when it matches anywhere in the same line with code spans blanked
    #[serde(default, deserialize_with = "optional_regex")]
    pub unless: Option<Regex>,
}

/// Remote and branch of the sync, and whether `commit` and `context` sync on their own
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncCfg {
    pub remote: String,
    pub branch: String,
    pub automatic: bool,
}

/// Field boosts and limits of `find`
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchCfg {
    pub boost: Boost,
    /// What each matched word adds to the score of a section besides its best field
    pub word_score: f32,
    pub entries_per_page: NonZeroUsize,
    pub max_bytes: usize,
    pub snippet_chars: usize,
    pub section_bytes: usize,
    pub top_sections: NonZeroUsize,
}

/// Weights of the searched fields
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boost {
    pub title: f32,
    pub tags: f32,
    pub headings: f32,
    pub ident: f32,
    pub body: f32,
}

impl Config {
    /// Reads `cahier.toml` at `root`
    pub fn load(root: &Path) -> anyhow::Result<Config> {
        let path = root.join(FILE);
        let text =
            fs::read_to_string(&path).with_context(|| format!("Cannot read {}", path.display()))?;
        Config::from_toml(&text).with_context(|| format!("Invalid {}", path.display()))
    }

    /// Parses and checks the text of a `cahier.toml`
    fn from_toml(text: &str) -> anyhow::Result<Config> {
        let mut config: Config = toml::from_str(text).map_err(describe)?;
        config.text = text.to_owned();
        config.validate()?;
        Ok(config)
    }

    // relations between values that the types do not hold
    fn validate(&self) -> anyhow::Result<()> {
        for (i, &(start, end)) in self.schema.bad_code_points.iter().enumerate() {
            ensure!(
                start <= end,
                "schema.bad_code_points[{i}]: {start:#x} is above {end:#x}"
            );
        }
        for kind in self.schema.kind_subdirs.keys() {
            ensure!(
                self.schema.kinds.contains(kind),
                "schema.kind_subdirs.{kind}: {kind} is not in schema.kinds"
            );
        }
        let aliases = [
            ("harness_aliases", &self.commits.harness_aliases),
            ("input_aliases", &self.commits.input_aliases),
        ];
        for (table, aliases) in aliases {
            for (alias, harness) in aliases {
                ensure!(
                    self.commits.harnesses.contains(harness),
                    "commits.{table}.{alias}: {harness} is not in commits.harnesses"
                );
            }
        }
        for (i, spelling) in self.prose.spelling.iter().enumerate() {
            if let Some(name) = missing_group(&spelling.pattern, &spelling.replace) {
                bail!(
                    "prose.spelling[{i}].replace: the pattern has no group {name:?}, write ${{1}} for group 1 before letters"
                );
            }
        }
        Ok(())
    }
}

/// The root of this process, from `--root`, else `$CAHIER_ROOT`, else `$HOME/Projects/cahier`
pub fn root(flag: Option<&Path>) -> anyhow::Result<PathBuf> {
    // an empty variable counts as unset, as for the XDG variables
    let variable = |name| env::var_os(name).filter(|value| !value.is_empty());
    if let Some(root) = flag.map(Path::to_path_buf) {
        return Ok(root);
    }
    if let Some(root) = variable("CAHIER_ROOT") {
        return Ok(root.into());
    }
    let home = variable("HOME").context("HOME is not set, pass --root or set CAHIER_ROOT")?;
    Ok(Path::new(&home).join("Projects/cahier"))
}

// toml renders the key path of an error only when the error carries no input to quote
fn describe(err: toml::de::Error) -> anyhow::Error {
    let quoted = err.to_string();
    let mut bare = err;
    bare.set_input(None);
    let bare = bare.to_string();
    let key = bare
        .lines()
        .last()
        .and_then(|line| line.strip_prefix("in `")?.strip_suffix('`'));
    let quoted = quoted.trim_end();
    match key {
        Some(key) => anyhow!("{key}: {quoted}"),
        None => anyhow!("{quoted}"),
    }
}

// the first group that `replace` names and `pattern` lacks, read the way the regex crate expands it
fn missing_group<'a>(pattern: &Regex, replace: &'a str) -> Option<&'a str> {
    let mut rest = replace;
    while let Some(at) = rest.find('$') {
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('$') {
            rest = after;
            continue;
        }
        let name = if let Some(braced) = rest.strip_prefix('{') {
            // an unclosed brace leaves the $ literal
            let Some(end) = braced.find('}') else {
                continue;
            };
            rest = &braced[end + 1..];
            &braced[..end]
        } else {
            let end = rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(rest.len());
            // a $ before anything but a name is literal
            if end == 0 {
                continue;
            }
            let name = &rest[..end];
            rest = &rest[end..];
            name
        };
        let known = match name.parse::<usize>() {
            Ok(group) => group < pattern.captures_len(),
            Err(_) => pattern.capture_names().flatten().any(|n| n == name),
        };
        if !known {
            return Some(name);
        }
    }
    None
}

fn regex<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Regex, D::Error> {
    let pattern = String::deserialize(d)?;
    Regex::new(&pattern).map_err(serde::de::Error::custom)
}

fn optional_regex<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Regex>, D::Error> {
    regex(d).map(Some)
}
