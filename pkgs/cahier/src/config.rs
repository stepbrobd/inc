use std::collections::BTreeMap;
use std::env;
use std::ffi::OsStr;
use std::fs;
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
}

/// Entry schema and layout
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    pub kinds: Vec<String>,
    pub statuses: Vec<String>,
    /// Frontmatter fields in their canonical order
    pub fields: Vec<String>,
    pub reserved_tags: Vec<String>,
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
    /// Drops the warning when it matches anywhere in the same line with code spans blanked, not only on the matched word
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
    pub entries_per_page: usize,
    pub sections_per_entry: usize,
    pub max_bytes: usize,
    pub snippet_chars: usize,
    pub section_bytes: usize,
    pub top_sections: usize,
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
    pub fn from_toml(text: &str) -> anyhow::Result<Config> {
        let config: Config = toml::from_str(text).map_err(describe)?;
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

/// The root from `--root`, else `$CAHIER_ROOT`, else `$HOME/Projects/cahier`, where `env` is a variable that is set and not empty
pub fn resolve_root(flag: Option<&Path>, env: Option<&OsStr>, home: &Path) -> PathBuf {
    match (flag, env) {
        (Some(flag), _) => flag.to_path_buf(),
        (None, Some(env)) => PathBuf::from(env),
        (None, None) => home.join("Projects/cahier"),
    }
}

/// The root of this process, from `--root` and the environment
pub fn root(flag: Option<&Path>) -> anyhow::Result<PathBuf> {
    // an empty variable counts as unset, as for the XDG variables
    let variable = env::var_os("CAHIER_ROOT").filter(|root| !root.is_empty());
    let home = env::var_os("HOME").filter(|home| !home.is_empty());
    if flag.is_none() && variable.is_none() && home.is_none() {
        bail!("HOME is not set, pass --root or set CAHIER_ROOT");
    }
    let home = Path::new(home.as_deref().unwrap_or_default());
    Ok(resolve_root(flag, variable.as_deref(), home))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki")
    }

    fn fixture_text() -> String {
        std::fs::read_to_string(fixture_root().join(FILE)).unwrap()
    }

    // the fixture with `from` replaced once by `to`
    fn fixture_with(from: &str, to: &str) -> String {
        let text = fixture_text();
        assert!(text.contains(from), "the fixture lacks {from:?}");
        text.replacen(from, to, 1)
    }

    fn error_of(text: &str) -> String {
        format!("{:#}", Config::from_toml(text).unwrap_err())
    }

    #[test]
    fn loads_fixture_config() {
        let cfg = Config::load(&fixture_root()).unwrap();
        assert_eq!(cfg.search.entries_per_page, 8);
        assert_eq!(cfg.search.boost.title, 2.0);
        assert_eq!(cfg.schema.kinds.len(), 12);
        assert_eq!(cfg.schema.statuses.len(), 6);
        assert_eq!(cfg.schema.fields.len(), 8);
        assert_eq!(cfg.schema.kind_subdirs["plan"], "plans");
        assert!(cfg.schema.patterns.file.is_match("fact_one.md"));
        assert!(!cfg.sync.automatic);
        assert!(cfg.prose.rules[0].unless.is_some());
        assert!(cfg.prose.rules[1].unless.is_none());
    }

    #[test]
    fn rejects_unknown_key() {
        let err = error_of(&fixture_with("[schema]\n", "[schema]\nextra = 1\n"));
        assert!(err.contains("unknown field"), "{err}");
        assert!(err.contains("extra"), "{err}");
    }

    #[test]
    fn missing_config_names_path() {
        let root = fixture_root().join("missing");
        let err = format!("{:#}", Config::load(&root).unwrap_err());
        assert!(
            err.contains(&root.join(FILE).display().to_string()),
            "{err}"
        );
    }

    #[test]
    fn invalid_regex_names_key() {
        let err = error_of(&fixture_with("tag = '^[a-z0-9][a-z0-9-]*$'", "tag = \"[\""));
        assert!(err.contains("schema.patterns.tag"), "{err}");
        assert!(err.contains("unclosed character class"), "{err}");
    }

    #[test]
    fn resolve_root_order() {
        let home = Path::new("/home/test");
        let flag = Path::new("/srv/flag");
        let env = OsStr::new("/srv/env");
        assert_eq!(resolve_root(Some(flag), Some(env), home), flag);
        assert_eq!(resolve_root(None, Some(env), home), Path::new(env));
        assert_eq!(
            resolve_root(None, None, home),
            Path::new("/home/test/Projects/cahier")
        );
    }

    #[test]
    fn invalid_regex_in_array_of_tables_names_key() {
        let cases = [
            (
                fixture_with("pattern = '(?i-u)\\bwhilst\\b'", "pattern = '('"),
                "prose.spelling.pattern",
                "unclosed group",
            ),
            (
                fixture_with("unless = 'widget toolkit'", "unless = '['"),
                "prose.rules.unless",
                "unclosed character class",
            ),
        ];
        for (text, key, detail) in cases {
            let err = error_of(&text);
            assert!(err.starts_with(&format!("{key}: ")), "{key}: {err}");
            assert!(err.contains(detail), "{key}: {err}");
        }
    }

    #[test]
    fn spelling_replacements_expand_groups() {
        let cfg = Config::load(&fixture_root()).unwrap();
        let fix = |text: &str| {
            cfg.prose.spelling.iter().fold(text.to_owned(), |text, s| {
                s.pattern
                    .replace_all(&text, s.replace.as_str())
                    .into_owned()
            })
        };
        assert_eq!(fix("realise the colours"), "realize the colors");
        assert_eq!(fix("Realised greyish"), "Realized grayish");
        // word boundaries are ASCII, so a neighboring non-ASCII letter does not join the word
        assert_eq!(fix("éwhilst"), "éwhile");
    }

    #[test]
    fn rejects_inconsistent_values() {
        let cases = [
            (
                fixture_with("replace = '${1}iz${2}'", "replace = '$1iz$2'"),
                "prose.spelling[0].replace",
            ),
            (
                fixture_with("[0x2010, 0x2027]", "[0x2027, 0x2010]"),
                "schema.bad_code_points[1]",
            ),
            (
                fixture_with("todo = \"todo\"", "todos = \"todo\""),
                "schema.kind_subdirs.todos",
            ),
            (
                fixture_with("ee = \"Example Editor\"", "ee = \"Missing Editor\""),
                "commits.harness_aliases.ee",
            ),
            (
                fixture_with("other = \"Other Editor\"", "other = \"Missing Editor\""),
                "commits.input_aliases.other",
            ),
        ];
        for (text, key) in cases {
            let err = error_of(&text);
            assert!(err.contains(key), "{key}: {err}");
        }
    }
}
