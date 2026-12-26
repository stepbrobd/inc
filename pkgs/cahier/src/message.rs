//! Commit messages: parsing, and the rules for the subject, the scopes, the body and the trailers
//!
//! Whitespace is Unicode White_Space without U+0085 and with U+FEFF, and `.` in a pattern stops at a carriage return
//! and at U+2028 and U+2029 as well as at a newline.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::config::{Commits, Config};
use crate::entry::{is_space, trim, trim_end};
use crate::problem::{Level, Problem};

/// The scope that covers every path
pub const TREEWIDE: &str = "treewide";

// the subject of a lock update, the one commit with a body of its own
const LOCK_UPDATE: &str = "flake: bump inputs";

const PUNCTUATION: [char; 6] = ['.', ',', ';', ':', '!', '?'];

// a character other than a line terminator, what `.` matches in the rules
const DOT: &str = r"[^\n\r\x{2028}\x{2029}]";

static TRAILER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!("^([A-Za-z][A-Za-z0-9-]*): ({DOT}*)$")).expect("valid pattern")
});

// a scope with nothing after its colon has an empty summary, since the space after the colon is trailing whitespace
static SUBJECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("^([^ :]+):(?: ({DOT}*))?$")).expect("valid pattern"));

// the harness runs to the last parenthesized part, which is the model
static ASSISTED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"^({DOT}+?) \(([^()]+)\)$")).expect("valid pattern"));

static SCOPE_CHARS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9._/{},-]+$").expect("valid pattern"));

static PLAIN_PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9._/-]+$").expect("valid pattern"));

// prefix, members and suffix of a part with one brace group
static BRACE_PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([a-z0-9._/-]*)\{([^{}]*)\}([a-z0-9._/-]*)$").expect("valid pattern")
});

// one directory name right below a sibling root
static SIBLING_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9._-]*$").expect("valid pattern"));

static CODE_SPAN: LazyLock<Regex> = LazyLock::new(|| Regex::new("`[^`]*`").expect("valid pattern"));

/// A commit message split into its parts
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    /// The first line
    pub subject: String,
    /// The paragraphs between the subject and the trailers, each with its lines joined by `\n`
    pub body: Vec<String>,
    /// The last paragraph as keys and values, when each of its lines is a trailer
    pub trailers: Vec<(String, String)>,
}

/// The result of [`lint_message`]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lint {
    pub problems: Vec<Problem>,
    /// The subject with every fixable problem fixed
    pub subject: String,
    /// The paths the scopes name with brace groups expanded, `None` when the subject has no well formed scope
    pub scopes: Option<Vec<String>>,
}

/// Splits `text` into subject, body and trailers
///
/// Whitespace at the end of `text` goes first. The subject is the first line, and the lines after it form paragraphs
/// separated by lines of whitespace. The last paragraph is the trailers when every line of it reads `Key: value`.
pub fn parse_message(text: &str) -> Message {
    let lines: Vec<&str> = trim_end(text).split('\n').collect();
    let mut paragraphs: Vec<Vec<&str>> = Vec::new();
    let mut current = Vec::new();
    for &line in &lines[1..] {
        if trim(line).is_empty() {
            if !current.is_empty() {
                paragraphs.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        paragraphs.push(current);
    }
    let trailers = paragraphs.last().and_then(|last| {
        last.iter()
            .map(|line| {
                let caps = TRAILER.captures(line)?;
                Some((caps[1].to_owned(), caps[2].to_owned()))
            })
            .collect::<Option<Vec<_>>>()
    });
    if trailers.is_some() {
        paragraphs.pop();
    }
    Message {
        subject: lines[0].to_owned(),
        body: paragraphs.iter().map(|p| p.join("\n")).collect(),
        trailers: trailers.unwrap_or_default(),
    }
}

// the parts of `scope` at the commas outside braces
fn split_top(scope: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i64;
    let mut start = 0;
    for (at, c) in scope.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&scope[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&scope[start..]);
    parts
}

// the paths a part names, one per member of its brace group
fn expand_part(part: &str) -> Vec<String> {
    match BRACE_PART.captures(part) {
        Some(caps) => caps[2]
            .split(',')
            .map(|member| format!("{}{member}{}", &caps[1], &caps[3]))
            .collect(),
        None => vec![part.to_owned()],
    }
}

// the sibling root and the directory names a part names right below it, alone or in one brace group without a
// suffix, `None` for any other part and for a brace group with a member that is not a directory name
fn siblings<'a, 'r>(part: &'a str, roots: &'r [String]) -> Option<(&'r str, Vec<&'a str>)> {
    let brace = BRACE_PART.captures(part);
    for root in roots {
        let prefix = format!("{root}/");
        match &brace {
            Some(caps) if caps[1] == prefix && caps[3].is_empty() => {
                let names: Vec<&str> = members(caps).split(',').collect();
                return names
                    .iter()
                    .all(|name| SIBLING_NAME.is_match(name))
                    .then_some((root.as_str(), names));
            }
            Some(_) => {}
            None => {
                if let Some(name) = part.strip_prefix(&prefix)
                    && SIBLING_NAME.is_match(name)
                {
                    return Some((root.as_str(), vec![name]));
                }
            }
        }
    }
    None
}

// the members of a match of `BRACE_PART`, borrowed from the part
fn members<'h>(caps: &regex::Captures<'h>) -> &'h str {
    caps.get(2)
        .expect("the members group takes part in every match")
        .as_str()
}

// sorted, each once
fn sorted_unique(mut items: Vec<&str>) -> Vec<&str> {
    items.sort_unstable();
    items.dedup();
    items
}

/// `scope` with the parts below each sibling root of `cfg` put together in a single brace group, sorted, at the place
/// of the first of them, and the members of every other brace group sorted, each member once
pub fn canonical_scope(scope: &str, cfg: &Commits) -> String {
    // a part as written, or the index of a sibling root's group
    enum Part {
        Plain(String),
        Group(usize),
    }
    let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut out = Vec::new();
    for part in split_top(scope) {
        if let Some((root, names)) = siblings(part, &cfg.sibling_roots) {
            match groups.iter().position(|(r, _)| *r == root) {
                Some(at) => groups[at].1.extend(names),
                None => {
                    out.push(Part::Group(groups.len()));
                    groups.push((root, names));
                }
            }
        } else if let Some(caps) = BRACE_PART.captures(part) {
            let sorted = sorted_unique(members(&caps).split(',').collect());
            out.push(Part::Plain(format!(
                "{}{{{}}}{}",
                &caps[1],
                sorted.join(","),
                &caps[3]
            )));
        } else {
            out.push(Part::Plain(part.to_owned()));
        }
    }
    let rendered: Vec<String> = out
        .into_iter()
        .map(|part| match part {
            Part::Plain(text) => text,
            Part::Group(at) => {
                let (root, names) = &groups[at];
                match sorted_unique(names.clone()).as_slice() {
                    [name] => format!("{root}/{name}"),
                    names => format!("{root}/{{{}}}", names.join(",")),
                }
            }
        })
        .collect();
    rendered.join(",")
}

/// Whether the path `scope` names covers the changed `file`
///
/// [`TREEWIDE`] covers every file. A scope covers the file it names and everything below it, and a file named by its
/// path without the extension and without a leading dot of its name, so that `readme` covers `readme.md`, `flake`
/// covers `flake.nix` and `flake.lock`, and `envrc` covers `.envrc`.
pub fn covers(scope: &str, file: &str) -> bool {
    if scope == TREEWIDE || file == scope {
        return true;
    }
    if file
        .strip_prefix(scope)
        .is_some_and(|rest| rest.starts_with('/'))
    {
        return true;
    }
    let dir = file.rfind('/').map_or(0, |at| at + 1);
    let base = &file[dir..];
    let base = base.strip_prefix('.').unwrap_or(base);
    let stem = match base.rfind('.') {
        Some(dot) if dot > 0 => &base[..dot],
        _ => base,
    };
    format!("{}{stem}", &file[..dir]) == scope
}

// the problems of one message, without a path
struct Report {
    problems: Vec<Problem>,
}

impl Report {
    fn push(&mut self, level: Level, msg: String, fixable: bool) {
        self.problems.push(Problem {
            level,
            path: None,
            msg,
            fixable,
        });
    }

    fn error(&mut self, msg: impl Into<String>) {
        self.push(Level::Error, msg.into(), false);
    }

    fn fixable(&mut self, msg: impl Into<String>) {
        self.push(Level::Error, msg.into(), true);
    }

    fn warning(&mut self, msg: impl Into<String>) {
        self.push(Level::Warning, msg.into(), false);
    }
}

// the part of a model after its provider prefix, the last `/` and what comes before it
fn strip_provider(model: &str) -> &str {
    &model[model.rfind('/').map_or(0, |at| at + 1)..]
}

/// Checks the subject, the scopes, the body and the trailers of the message `text`
///
/// `text` is the message as git stores it, every line of it part of the message, one that starts with `#` included.
/// Blank lines after the last line are no problem, since the message is read without them.
///
/// The subject reads `scope: summary`, with a lowercase ASCII summary outside code spans that ends in no
/// punctuation, and a blank line after it. The scope is lowercase paths joined by commas, at most
/// `commits.max_scopes` of them, each with at most one brace group, and in the canonical form of [`canonical_scope`].
/// Only the lock update carries a body. The trailers are `commits.trailer` with a known harness and a model that
/// matches `schema.patterns.model`, each once. A line `Key:` with no value is no trailer, so its paragraph is body.
///
/// The order of the scope and the punctuation at the end are `fixable`, and [`Lint::subject`] has both fixed.
pub fn lint_message(text: &str, cfg: &Config) -> Lint {
    let commits = &cfg.commits;
    let mut out = Report {
        problems: Vec::new(),
    };
    if text.split('\n').any(|line| line.ends_with(is_space)) {
        out.error("trailing whitespace on a line");
    }
    let m = parse_message(text);
    let mut subject = m.subject.clone();
    let mut scopes = None;
    match SUBJECT.captures(&m.subject) {
        None => out.error("subject must be scope: summary"),
        Some(caps) => {
            let mut scope = caps[1].to_owned();
            if !SCOPE_CHARS.is_match(&scope) {
                out.error(format!(
                    "scope {scope} must be lowercase paths joined by commas"
                ));
            } else if split_top(&scope).iter().any(|part| {
                part.is_empty() || (!PLAIN_PART.is_match(part) && !BRACE_PART.is_match(part))
            }) {
                out.error(format!("scope {scope} has a malformed part"));
            } else {
                let canonical = canonical_scope(&scope, commits);
                if canonical != scope {
                    out.fixable(format!("scope {scope} should read {canonical}"));
                    scope = canonical;
                }
                let parts = split_top(&scope);
                if parts.len() > commits.max_scopes {
                    out.error(format!(
                        "more than {} scopes, split the commit or use {TREEWIDE}",
                        commits.max_scopes
                    ));
                }
                scopes = Some(parts.into_iter().flat_map(expand_part).collect());
            }
            // the marks at the end go with the whitespace between them
            let given = caps.get(2).map_or("", |m| m.as_str());
            let summary = given.trim_end_matches(|c| PUNCTUATION.contains(&c) || is_space(c));
            if summary.is_empty() {
                out.error("empty summary");
            } else if given.ends_with(PUNCTUATION) {
                out.fixable("subject ends with punctuation");
            }
            let prose = CODE_SPAN.replace_all(summary, "");
            if prose.chars().any(|c| c.is_ascii_uppercase()) {
                out.error("subject must be lowercase outside backticks");
            }
            if prose.contains(';') {
                out.error("semicolon in subject");
            }
            if summary.chars().any(|c| !(' '..='~').contains(&c)) {
                out.error("non-ascii character in subject");
            }
            if prose.contains(['(', ')']) {
                out.warning("parentheses in subject");
            }
            if let Some(word) = cfg.prose.banned.find(&prose) {
                out.warning(format!("banned word in subject: {}", word.as_str()));
            }
            subject = format!("{scope}: {summary}");
        }
    }
    if text.split('\n').nth(1).is_some_and(|line| !line.is_empty()) {
        out.error("no blank line after the subject");
    }
    if !m.body.is_empty() && subject != LOCK_UPDATE {
        out.error("no body, the subject carries the change");
    }
    let assisted = &commits.trailer;
    let mut seen = HashSet::new();
    for (key, value) in &m.trailers {
        if key != assisted {
            out.error(format!("unknown trailer {key}"));
            continue;
        }
        check_assisted(value, cfg, &mut out);
        if !seen.insert(value) {
            out.error(format!("duplicate {assisted}: {value}"));
        }
    }
    Lint {
        problems: out.problems,
        subject,
        scopes,
    }
}

// reports a harness and model trailer `value` that names either in another form than `commit` writes
fn check_assisted(value: &str, cfg: &Config, out: &mut Report) {
    let trailer = &cfg.commits.trailer;
    let Some(caps) = ASSISTED.captures(value) else {
        return out.error(format!("{trailer} must read harness (model): {value}"));
    };
    let (harness, model) = (&caps[1], &caps[2]);
    if !cfg.commits.harnesses.iter().any(|known| known == harness) {
        out.error(format!(
            "unknown harness {harness}, add it to commits.harnesses if it is new"
        ));
    } else if !cfg.schema.patterns.model.is_match(model) {
        out.error(format!(
            "model must be a bare lowercase identifier: {model}"
        ));
    }
}

/// The configured harness that `input` names, `None` when it names none
///
/// Without whitespace at its ends, `input` matches a harness of `cfg` without case and with each run of whitespace
/// read as one space, then a key of `harness_aliases` as written, then a key of `input_aliases` once lowercased, with
/// its spaces as hyphens and then with its spaces removed.
pub fn harness_name(input: &str, cfg: &Commits) -> Option<String> {
    let input = trim(input);
    let key = collapse_space(&input.to_lowercase());
    cfg.harnesses
        .iter()
        .find(|harness| harness.to_lowercase() == key)
        .or_else(|| cfg.harness_aliases.get(input))
        .or_else(|| cfg.input_aliases.get(&key.replace(' ', "-")))
        .or_else(|| cfg.input_aliases.get(&key.replace(' ', "")))
        .cloned()
}

// `s` with each run of whitespace as one space
fn collapse_space(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if is_space(c) {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

/// The model `input` names, without whitespace at its ends and without its provider prefix, `None` when that does not
/// match `schema.patterns.model`
pub fn model_id(input: &str, cfg: &Config) -> Option<String> {
    let model = strip_provider(trim(input));
    cfg.schema
        .patterns
        .model
        .is_match(model)
        .then(|| model.to_owned())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::problem::Level;

    fn config() -> Config {
        Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki")).unwrap()
    }

    fn lint(text: &str) -> Lint {
        lint_message(text, &config())
    }

    // the problems as level, message and whether a fix applies, all without a path
    fn problems(lint: &Lint) -> Vec<(Level, &str, bool)> {
        for problem in &lint.problems {
            assert_eq!(problem.path, None, "{problem}");
        }
        lint.problems
            .iter()
            .map(|p| (p.level, p.msg.as_str(), p.fixable))
            .collect()
    }

    fn messages(text: &str) -> Vec<String> {
        lint(text).problems.into_iter().map(|p| p.msg).collect()
    }

    fn strings(items: &[&str]) -> Option<Vec<String>> {
        Some(items.iter().map(|s| s.to_string()).collect())
    }

    const NONE: [&str; 0] = [];

    #[test]
    fn clean_message_passes() {
        let text = "projects/alpha: record a test\n\nAssisted-by: Example Editor (model-1)\n";
        let out = lint(text);
        assert_eq!(problems(&out), []);
        assert_eq!(out.subject, "projects/alpha: record a test");
        assert_eq!(out.scopes, strings(&["projects/alpha"]));
        // without a newline at the end, and with several
        for text in ["global: x", "global: x\n\n\n"] {
            assert_eq!(problems(&lint(text)), [], "{text:?}");
        }
    }

    #[test]
    fn capital_subject_is_an_error() {
        let out = lint("projects/alpha: record a Test\n");
        assert_eq!(out.problems.len(), 1);
        let problem = &out.problems[0];
        assert_eq!(problem.level, Level::Error);
        assert!(problem.msg.contains("lowercase"), "{problem}");
        assert!(!problem.fixable);
        // a capital inside backticks is code
        assert_eq!(messages("projects/alpha: record `Test`\n"), NONE);
    }

    #[test]
    fn body_is_refused() {
        assert_eq!(
            messages("projects/alpha: record a test\n\nA body.\n"),
            ["no body, the subject carries the change"]
        );
        // the lock update may carry one
        assert_eq!(messages("flake: bump inputs\n\nmore detail\n"), NONE);
    }

    #[test]
    fn sibling_scopes_are_grouped() {
        let out = lint("projects/alpha,projects/beta: x\n");
        assert_eq!(out.subject, "projects/{alpha,beta}: x");
        assert_eq!(
            problems(&out),
            [(
                Level::Error,
                "scope projects/alpha,projects/beta should read projects/{alpha,beta}",
                true
            )]
        );
        assert_eq!(out.scopes, strings(&["projects/alpha", "projects/beta"]));
        let cfg = config();
        let canonical = |scope| canonical_scope(scope, &cfg.commits);
        // ideas group apart, each group stays where its first member was, members sort and appear once
        assert_eq!(
            canonical("projects/beta,global,ideas/gamma,projects/{beta,alpha}"),
            "projects/{alpha,beta},global,ideas/gamma"
        );
        assert_eq!(canonical("src/{b,a,b}x"), "src/{a,b}x");
        // a path below a project is no sibling
        assert_eq!(
            canonical("projects/alpha/plans,projects/beta"),
            "projects/alpha/plans,projects/beta"
        );
        // nor is a brace group with a suffix or a member that is not a directory name
        assert_eq!(
            canonical("projects/{beta,alpha}x"),
            "projects/{alpha,beta}x"
        );
        assert_eq!(canonical("projects/{beta,-a}"), "projects/{-a,beta}");
    }

    #[test]
    fn more_than_three_scopes() {
        assert_eq!(
            messages("a,b,c,d: x\n"),
            ["more than 3 scopes, split the commit or use treewide"]
        );
        // a brace group is one scope
        let out = lint("a,b,c/{d,e}: x\n");
        assert_eq!(problems(&out), []);
        assert_eq!(out.scopes, strings(&["a", "b", "c/d", "c/e"]));
    }

    #[test]
    fn covers_stems_and_treewide() {
        assert!(covers("readme", "readme.md"));
        assert!(covers("flake", "flake.nix"));
        assert!(covers("flake", "flake.lock"));
        assert!(covers("envrc", ".envrc"));
        assert!(covers("projects/alpha", "projects/alpha/readme.md"));
        assert!(covers("projects/alpha/readme", "projects/alpha/readme.md"));
        assert!(covers("treewide", "projects/beta/plans/plan_one.md"));
        assert!(!covers("projects/alpha", "projects/alphabet/readme.md"));
        assert!(!covers("readme", "projects/alpha/readme.md"));
        assert!(!covers("flake.nix", "flake.lock"));
        assert!(!covers("projects/alpha/", "projects/alpha/readme.md"));
    }

    #[test]
    fn harness_alias_and_provider_prefix() {
        let cfg = config();
        let harness = |input| harness_name(input, &cfg.commits);
        assert_eq!(harness("ee").as_deref(), Some("Example Editor"));
        // a harness matches without case and with any run of whitespace as one space
        assert_eq!(
            harness(" example\u{3000}\tEDITOR\n").as_deref(),
            Some("Example Editor")
        );
        // an input alias matches lowercased, with spaces as hyphens or removed
        assert_eq!(harness("OTHER").as_deref(), Some("Other Editor"));
        assert_eq!(harness("Exa mple").as_deref(), Some("Example Editor"));
        // an alias of a trailer matches only as written
        assert_eq!(harness("EE"), None);
        assert_eq!(harness("missing"), None);

        let model = |input| model_id(input, &cfg);
        assert_eq!(model("vendor/model-1").as_deref(), Some("model-1"));
        assert_eq!(model(" vendor/model-1\n").as_deref(), Some("model-1"));
        assert_eq!(model("model-1").as_deref(), Some("model-1"));
        assert_eq!(model("vendor/Model-1"), None);
        assert_eq!(model("model-1/"), None);
    }

    #[test]
    fn terminal_punctuation_is_fixable() {
        // whitespace between the marks goes with them
        for text in ["global: x.!\n", "global: x .\n", "global: x . .\n"] {
            let out = lint(text);
            assert_eq!(
                problems(&out),
                [(Level::Error, "subject ends with punctuation", true)],
                "{text:?}"
            );
            assert_eq!(out.subject, "global: x", "{text:?}");
        }
        // marks alone leave nothing to keep
        for text in ["global: ...\n", "global: . .\n", "global:\n"] {
            assert_eq!(
                problems(&lint(text)),
                [(Level::Error, "empty summary", false)],
                "{text:?}"
            );
        }
        assert_eq!(messages("global:x\n"), ["subject must be scope: summary"]);
    }

    #[test]
    fn whitespace_rules() {
        assert_eq!(
            messages("global: a\nmore\n"),
            [
                "no blank line after the subject",
                "no body, the subject carries the change"
            ]
        );
        // whitespace other than ASCII counts, and a carriage return at the end of a line is whitespace
        for text in [
            "global: x\u{3000}\n",
            "global: x\n\nAssisted-by: Example Editor (model-1)\r\n",
        ] {
            assert!(
                messages(text).contains(&"trailing whitespace on a line".to_owned()),
                "{text:?}"
            );
        }
    }

    #[test]
    fn trailer_without_a_value_is_body() {
        for lines in ["Key:", "Key:\nAssisted-by: Example Editor (model-1)"] {
            assert_eq!(
                messages(&format!("global: x\n\n{lines}\n")),
                ["no body, the subject carries the change"],
                "{lines:?}"
            );
        }
    }

    #[test]
    fn subject_rules() {
        let cases: [(&str, &[&str]); 7] = [
            ("record a test\n", &["subject must be scope: summary"]),
            (
                "Global: x\n",
                &["scope Global must be lowercase paths joined by commas"],
            ),
            ("a,,b: x\n", &["scope a,,b has a malformed part"]),
            ("a{b}{c}: x\n", &["scope a{b}{c} has a malformed part"]),
            ("global: a; b\n", &["semicolon in subject"]),
            ("global: caf\u{e9}\n", &["non-ascii character in subject"]),
            ("global: `\u{e9};`\n", &["non-ascii character in subject"]),
        ];
        for (text, want) in cases {
            assert_eq!(messages(text), want, "{text:?}");
        }
        // warnings keep the word as written
        let out = lint("global: drop the (old) Synergy wording\n");
        assert_eq!(
            problems(&out),
            [
                (
                    Level::Error,
                    "subject must be lowercase outside backticks",
                    false
                ),
                (Level::Warning, "parentheses in subject", false),
                (Level::Warning, "banned word in subject: Synergy", false),
            ]
        );
        // a malformed scope still has its summary checked, and names no scopes
        let out = lint("A: B.\n");
        assert_eq!(out.scopes, None);
        assert_eq!(
            messages("A: B.\n"),
            [
                "scope A must be lowercase paths joined by commas",
                "subject ends with punctuation",
                "subject must be lowercase outside backticks"
            ]
        );
    }

    #[test]
    fn trailer_rules() {
        assert_eq!(
            messages(
                "global: x\n\nAssisted-by: Example Editor (model-1)\nAssisted-by: Example Editor (model-1)\n"
            ),
            ["duplicate Assisted-by: Example Editor (model-1)"]
        );
        let cases: [(&str, &str); 6] = [
            (
                "Signed-off-by: Test Author <test@example.com>",
                "unknown trailer Signed-off-by",
            ),
            (
                "assisted-by: Example Editor (model-1)",
                "unknown trailer assisted-by",
            ),
            (
                "Assisted-by: Example Editor",
                "Assisted-by must read harness (model): Example Editor",
            ),
            (
                "Assisted-by: Missing Editor (model-1)",
                "unknown harness Missing Editor, add it to commits.harnesses if it is new",
            ),
            (
                "Assisted-by: Example Editor (vendor/model-1)",
                "model must be a bare lowercase identifier: vendor/model-1",
            ),
            // the model keeps the spaces the trailer gives it
            (
                "Assisted-by: Example Editor (model-1 )",
                "model must be a bare lowercase identifier: model-1 ",
            ),
        ];
        for (trailer, want) in cases {
            let text = format!("global: x\n\n{trailer}\n");
            assert_eq!(messages(&text), [want], "{trailer}");
        }
        // the last parentheses hold the model and the harness is everything before them
        assert_eq!(
            messages("global: x\n\nAssisted-by: Example Editor (a) (model-1)\n"),
            ["unknown harness Example Editor (a), add it to commits.harnesses if it is new"]
        );
    }

    #[test]
    fn paragraphs_and_trailers() {
        let text = "global: x\n\nfirst\nlines\n\n\nsecond\n\nKey: \nOther-Key: a: b\n";
        let m = parse_message(text);
        assert_eq!(m.subject, "global: x");
        assert_eq!(m.body, ["first\nlines", "second"]);
        assert_eq!(
            m.trailers,
            [
                ("Key".to_owned(), String::new()),
                ("Other-Key".to_owned(), "a: b".to_owned())
            ]
        );
        // a trailer needs the space after its colon, which the end of the message loses
        for text in [
            "global: x\n\nKey: \n",
            "global: x\n\nKey:\n",
            "global: x\n\nKey:v\n",
        ] {
            let m = parse_message(text);
            assert_eq!(m.body, [trim_end(&text[11..])], "{text:?}");
            assert_eq!(m.trailers, [], "{text:?}");
        }
        // one line that is not a trailer makes the paragraph body
        let m = parse_message("global: x\n\nKey: value\nnot one\n");
        assert_eq!(m.body, ["Key: value\nnot one"]);
        assert_eq!(m.trailers, []);
    }

    #[test]
    fn whitespace_and_line_terminators() {
        // U+3000 and U+FEFF are whitespace and U+0085 is not
        let m = parse_message("global: x\n\nfirst\n\u{3000}\u{feff}\nsecond\n\u{85}\n\u{a0}\n");
        assert_eq!(m.body, ["first", "second\n\u{85}"]);
        // `.` stops at a carriage return and the line and paragraph separators
        assert_eq!(
            messages("global: x\ry\n\nAssisted-by: Example Editor (model-1)\n"),
            ["subject must be scope: summary"]
        );
        assert_eq!(
            messages("global: x\n\nAssisted-by: Example\u{2028}Editor (model-1)\n"),
            ["no body, the subject carries the change"]
        );
    }
}
