//! Commit messages: parsing, rendering, and the rules for the subject, the scopes, the body and the trailers
//!
//! Whitespace is Unicode White_Space without U+0085 and with U+FEFF, and `.` in a pattern stops at a carriage return
//! and at U+2028 and U+2029 as well as at a newline.

use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use crate::config::{Commits, Config};
use crate::entry::{is_space, sort_paths, trim, trim_end};
use crate::problem::{Level, Problem};

/// The scope that covers every path
pub const TREEWIDE: &str = "treewide";

/// Key of the trailers that name the authors of a ported commit
pub const COAUTHOR: &str = "Co-authored-by";

// the subject of a lock update, the one commit with a body of its own
const LOCK_UPDATE: &str = "flake: bump inputs";

// the start of the provenance line of a ported commit, followed by its source
const PROVENANCE: &str = "based on ";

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
    /// The message with every fixable problem fixed, or the text as given when there was none
    pub fixed: String,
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

/// The text of `m`, its blocks separated by blank lines and ending in a newline
pub fn render_message(m: &Message) -> String {
    let mut blocks = vec![m.subject.clone()];
    blocks.extend(m.body.iter().cloned());
    if !m.trailers.is_empty() {
        let trailers: Vec<String> = m
            .trailers
            .iter()
            .map(|(k, v)| format!("{k}: {v}"))
            .collect();
        blocks.push(trailers.join("\n"));
    }
    blocks.join("\n\n") + "\n"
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

// sorted in UTF-16 order, each once
fn sorted_unique(mut items: Vec<&str>) -> Vec<&str> {
    sort_paths(&mut items);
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

// `text` without the carriage returns right before each newline, borrowed when it has none
fn without_crlf(text: &str) -> Cow<'_, str> {
    if !text.contains("\r\n") {
        return Cow::Borrowed(text);
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len() - 1;
    let lines: Vec<&str> = lines
        .iter()
        .enumerate()
        .map(|(at, line)| {
            if at < last {
                line.trim_end_matches('\r')
            } else {
                line
            }
        })
        .collect();
    Cow::Owned(lines.join("\n"))
}

// `text` without whitespace at the end of each line, borrowed when it has none
fn without_trailing_space(text: &str) -> Cow<'_, str> {
    if !text.split('\n').any(|line| line.ends_with(is_space)) {
        return Cow::Borrowed(text);
    }
    let lines: Vec<&str> = text.split('\n').map(trim_end).collect();
    Cow::Owned(lines.join("\n"))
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

// a body of one line `based on <source>`, where the source starts with a character that is not whitespace
fn is_provenance(body: &[String]) -> bool {
    match body {
        [line] => line
            .strip_prefix(PROVENANCE)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|c| !is_space(c)),
        _ => false,
    }
}

/// Checks the subject, the scopes, the body and the trailers of the message `text`
///
/// `text` is the message as git stores it, every line of it part of the message. A caller that reads a message file
/// for a commit-msg hook first removes the comment lines and everything from the scissors line on.
///
/// Line endings of `\r\n` are one fixable problem, and whitespace at the end of a line another, as git removes it
/// from a message. The rules after them check the text with both fixed. Blank lines after the last line are no
/// problem, since the message is read without them.
///
/// The subject reads `scope: summary`, with a lowercase ASCII summary outside code spans that ends in no
/// punctuation, and a blank line after it unless the message starts with a blank line. The scope is lowercase paths
/// joined by commas, at most `commits.max_scopes` of them, each with at most one brace group, and in the canonical
/// form of [`canonical_scope`]. Only the lock update and a ported commit carry a body. The trailers are
/// `commits.trailer` with a known harness and a model that matches `schema.patterns.model` once its provider prefix
/// is gone, each once, and [`COAUTHOR`] on a ported commit. A line `Key:` with no value is no trailer, so its
/// paragraph is body.
///
/// Problems with a mechanical fix are `fixable`, and [`Lint::fixed`] has all of them fixed and keeps the others, so
/// it may still fail. Linting it again finds nothing more to fix.
pub fn lint_message(text: &str, cfg: &Config) -> Lint {
    let commits = &cfg.commits;
    let mut out = Report {
        problems: Vec::new(),
    };
    let mut changed = false;
    let lf = without_crlf(text);
    if matches!(lf, Cow::Owned(_)) {
        out.fixable("carriage returns in line endings, which must be LF");
        changed = true;
    }
    let clean = without_trailing_space(&lf);
    if matches!(clean, Cow::Owned(_)) {
        out.fixable("trailing whitespace on a line");
        changed = true;
    }
    let mut m = parse_message(&clean);

    let mut scopes = None;
    match SUBJECT.captures(&m.subject) {
        None => out.error("subject must be scope: summary"),
        Some(caps) => {
            let mut scope = caps[1].to_owned();
            let mut summary = caps.get(2).map_or("", |m| m.as_str()).to_owned();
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
                    changed = true;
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
            // the marks at the end go with the whitespace between them, and a summary of marks alone keeps them
            let mut kept = summary.len();
            if summary.ends_with(PUNCTUATION) {
                kept = summary
                    .trim_end_matches(|c| PUNCTUATION.contains(&c) || is_space(c))
                    .len();
                if kept == 0 {
                    out.error("subject ends with punctuation");
                } else {
                    out.fixable("subject ends with punctuation");
                    summary.truncate(kept);
                    changed = true;
                }
            }
            let content = &summary[..kept];
            let prose = CODE_SPAN.replace_all(content, "");
            if trim(content).is_empty() {
                out.error("empty summary");
            }
            if prose.chars().any(|c| c.is_ascii_uppercase()) {
                out.error("subject must be lowercase outside backticks");
            }
            if prose.contains(';') {
                out.error("semicolon in subject");
            }
            if content.chars().any(|c| !(' '..='~').contains(&c)) {
                out.error("non-ascii character in subject");
            }
            if prose.contains(['(', ')']) {
                out.warning("parentheses in subject");
            }
            if let Some(word) = cfg.prose.banned.find(&prose) {
                out.warning(format!("banned word in subject: {}", word.as_str()));
            }
            // without a summary the subject ends at the colon, which leaves no trailing whitespace to report again
            m.subject = if summary.is_empty() {
                format!("{scope}:")
            } else {
                format!("{scope}: {summary}")
            };
        }
    }

    // git reads every line up to the first blank one as the subject, and a blank first line separates nothing
    let mut lines = clean.split('\n').map(|line| !trim(line).is_empty());
    if lines.next() == Some(true) && lines.next() == Some(true) {
        out.fixable("no blank line after the subject");
        changed = true;
    }

    let lock_update = m.subject == LOCK_UPDATE;
    let coauthored = m.trailers.iter().any(|(key, _)| key == COAUTHOR);
    let provenance = is_provenance(&m.body);
    if !m.body.is_empty() && !lock_update && !(provenance && coauthored) {
        out.error("no body, the subject carries the change");
    }

    let assisted = &commits.trailer;
    let mut seen = HashSet::new();
    let mut trailers = Vec::new();
    for (mut key, mut value) in std::mem::take(&mut m.trailers) {
        if key.to_lowercase() == assisted.to_lowercase() {
            if key != *assisted {
                out.fixable(format!("trailer key {key} should read {assisted}"));
                key = assisted.clone();
                changed = true;
            }
            if let Some(want) = assisted_fix(&value, cfg, &mut out) {
                out.fixable(format!("{assisted}: {value} should read {want}"));
                value = want;
                changed = true;
            }
            if !seen.insert(value.clone()) {
                out.fixable(format!("duplicate {assisted}: {value}"));
                changed = true;
                continue;
            }
        } else if key == COAUTHOR {
            if !provenance {
                out.error(format!(
                    "{COAUTHOR} is only for ported commits with a based on line, never for llm involvement"
                ));
            }
        } else {
            out.error(format!("unknown trailer {key}"));
        }
        trailers.push((key, value));
    }
    m.trailers = trailers;
    Lint {
        problems: out.problems,
        fixed: if changed {
            render_message(&m)
        } else {
            text.to_owned()
        },
        scopes,
    }
}

// the canonical form of the harness and model trailer `value` when it is valid and reads otherwise, with an error in
// `out` when it is not valid
fn assisted_fix(value: &str, cfg: &Config, out: &mut Report) -> Option<String> {
    let commits = &cfg.commits;
    let Some(caps) = ASSISTED.captures(value) else {
        out.error(format!(
            "{} must read harness (model): {value}",
            commits.trailer
        ));
        return None;
    };
    let (named, given) = (&caps[1], &caps[2]);
    let harness = commits
        .harness_aliases
        .get(named)
        .map_or(named, String::as_str);
    let model = strip_provider(given);
    if !commits.harnesses.iter().any(|h| h == harness) {
        out.error(format!(
            "unknown harness {named}, add it to commits.harnesses if it is new"
        ));
    } else if !cfg.schema.patterns.model.is_match(model) {
        out.error(format!(
            "model must be a bare lowercase identifier: {given}"
        ));
    } else if harness != named || model != given {
        return Some(format!("{harness} ({model})"));
    }
    None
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

    use proptest::prelude::*;

    use super::*;
    use crate::problem::Level;

    fn config() -> Config {
        Config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki")).unwrap()
    }

    // loaded once, since the proptest lints thousands of messages
    static CONFIG: LazyLock<Config> = LazyLock::new(config);

    fn lint(text: &str) -> Lint {
        lint_message(text, &CONFIG)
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
        assert_eq!(out.fixed, text);
        assert_eq!(out.scopes, strings(&["projects/alpha"]));
        // without a fix the text comes back as given, without a newline at the end too
        let bare = "global: x";
        assert_eq!(lint(bare).fixed, bare);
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
        // the lock update may carry one, and a ported commit its provenance line with co-authors
        assert_eq!(messages("flake: bump inputs\n\nmore detail\n"), NONE);
        let ported = "projects/alpha: add a parser\n\nbased on example/alpha#1 at 1234567\n\nCo-authored-by: Test Author <test@example.com>\n";
        assert_eq!(messages(ported), NONE);
        assert_eq!(
            messages("projects/alpha: add a parser\n\nbased on example/alpha#1\n"),
            ["no body, the subject carries the change"]
        );
        assert_eq!(
            messages(
                "projects/alpha: add a parser\n\nCo-authored-by: Test Author <test@example.com>\n"
            ),
            [
                "Co-authored-by is only for ported commits with a based on line, never for llm involvement"
            ]
        );
        // a co-author without a value is no trailer, so its paragraph is body and the commit is not a ported one
        let none = "no body, the subject carries the change";
        assert_eq!(
            messages("global: x\n\nbased on abc\n\nCo-authored-by:\n"),
            [none]
        );
        assert_eq!(
            messages(
                "global: x\n\nbased on abc\n\nCo-authored-by: \nCo-authored-by: Test Author <test@example.com>\n"
            ),
            [TRAILING, none]
        );
        // in the lock update such a line is body, which it may carry
        assert_eq!(messages("flake: bump inputs\n\nInputs:\n"), NONE);
    }

    #[test]
    fn sibling_scopes_are_grouped() {
        let out = lint("projects/alpha,projects/beta: x\n");
        assert_eq!(out.fixed, "projects/{alpha,beta}: x\n");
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

        // in a trailer the alias and the prefix are fixed together
        let out = lint("projects/alpha: x\n\nAssisted-by: ee (vendor/model-1)\n");
        assert_eq!(
            out.fixed,
            "projects/alpha: x\n\nAssisted-by: Example Editor (model-1)\n"
        );
        assert_eq!(
            problems(&out),
            [(
                Level::Error,
                "Assisted-by: ee (vendor/model-1) should read Example Editor (model-1)",
                true
            )]
        );
    }

    #[test]
    fn terminal_punctuation_is_fixable() {
        let out = lint("projects/alpha: record a test.!\n");
        assert_eq!(out.fixed, "projects/alpha: record a test\n");
        assert_eq!(
            problems(&out),
            [(Level::Error, "subject ends with punctuation", true)]
        );
        // whitespace between the marks goes with them, so the fix leaves no mark and no trailing space behind
        let trailer = "\n\nAssisted-by: Example Editor (model-1)\n";
        for (text, want) in [
            ("global: x .\n".to_owned(), "global: x\n".to_owned()),
            ("global: x . .\n".to_owned(), "global: x\n".to_owned()),
            (
                format!("global: x . .{trailer}"),
                format!("global: x{trailer}"),
            ),
        ] {
            let out = lint(&text);
            assert_eq!(
                problems(&out),
                [(Level::Error, "subject ends with punctuation", true)],
                "{text:?}"
            );
            assert_eq!(out.fixed, want, "{text:?}");
            assert_eq!(problems(&lint(&want)), [], "{want:?}");
        }
        // a summary of punctuation alone has nothing to keep, so no fix applies
        for text in ["global: ...\n", "global: . .\n"] {
            let out = lint(text);
            assert_eq!(
                problems(&out),
                [
                    (Level::Error, "subject ends with punctuation", false),
                    (Level::Error, "empty summary", false)
                ],
                "{text:?}"
            );
            assert_eq!(out.fixed, text);
        }
        // a space after the marks is trailing whitespace, which goes first
        let spaced = lint(&format!("global: x. {trailer}"));
        assert_eq!(
            problems(&spaced),
            [
                (Level::Error, TRAILING, true),
                (Level::Error, "subject ends with punctuation", true)
            ]
        );
        assert_eq!(spaced.fixed, format!("global: x{trailer}"));
    }

    #[test]
    fn crlf_is_fixable() {
        let crlf = "carriage returns in line endings, which must be LF";
        let out = lint("global: x\r\n\r\nAssisted-by: Example Editor (model-1)\r\n");
        assert_eq!(problems(&out), [(Level::Error, crlf, true)]);
        assert_eq!(
            out.fixed,
            "global: x\n\nAssisted-by: Example Editor (model-1)\n"
        );
        // the rest is checked as with LF, and several carriage returns before one newline are one line ending
        let out = lint("Global: x\r\r\n\r\nassisted-by: ee (model-1)\r\n");
        assert_eq!(
            problems(&out),
            [
                (Level::Error, crlf, true),
                (
                    Level::Error,
                    "scope Global must be lowercase paths joined by commas",
                    false
                ),
                (
                    Level::Error,
                    "trailer key assisted-by should read Assisted-by",
                    true
                ),
                (
                    Level::Error,
                    "Assisted-by: ee (model-1) should read Example Editor (model-1)",
                    true
                ),
            ]
        );
        assert_eq!(
            out.fixed,
            "Global: x\n\nAssisted-by: Example Editor (model-1)\n"
        );
        // a carriage return inside a line is no line ending
        let out = lint("global: a\rb\r\n");
        assert_eq!(
            problems(&out),
            [
                (Level::Error, crlf, true),
                (Level::Error, "subject must be scope: summary", false)
            ]
        );
        assert_eq!(out.fixed, "global: a\rb\n");
    }

    #[test]
    fn subject_needs_a_blank_line() {
        let out = lint("global: a\nAssisted-by: Example Editor (model-1)\n");
        assert_eq!(
            problems(&out),
            [(Level::Error, "no blank line after the subject", true)]
        );
        assert_eq!(
            out.fixed,
            "global: a\n\nAssisted-by: Example Editor (model-1)\n"
        );
        // a line of whitespace is blank once its whitespace is gone
        assert_eq!(
            messages("global: a\n\u{3000}\nAssisted-by: Example Editor (model-1)\n"),
            [TRAILING]
        );
        assert_eq!(
            messages("global: a\nmore\n"),
            [
                "no blank line after the subject",
                "no body, the subject carries the change"
            ]
        );
        // without a subject on the first line there is nothing to separate, and the line below reads as a trailer
        let text = "\nglobal: a\n";
        assert_eq!(
            problems(&lint(text)),
            [
                (Level::Error, "subject must be scope: summary", false),
                (Level::Error, "unknown trailer global", false)
            ]
        );
        assert_eq!(lint(text).fixed, text);
    }

    const TRAILING: &str = "trailing whitespace on a line";

    #[test]
    fn trailing_whitespace_is_fixable() {
        let out = lint("global: x \n\nAssisted-by: Example Editor (model-1)\t\n\n");
        assert_eq!(problems(&out), [(Level::Error, TRAILING, true)]);
        assert_eq!(
            out.fixed,
            "global: x\n\nAssisted-by: Example Editor (model-1)\n"
        );
        // the rules see the message without it, so a mark before a space ends the summary
        assert_eq!(
            messages("global: x. \n\nAssisted-by: Example Editor (model-1)\n"),
            [TRAILING, "subject ends with punctuation"]
        );
        // whitespace other than ASCII counts, U+0085 does not
        assert_eq!(messages("global: x\u{3000}\n"), [TRAILING]);
        assert_eq!(
            messages("global: x\u{85}\n"),
            ["non-ascii character in subject"]
        );
        // a newline at the end, none, or blank lines after the last line are no problem, since the rules read the
        // message without them, and a carriage return line ending is its own problem
        for text in ["global: x\n", "global: x", "global: x\n\n\n"] {
            assert_eq!(problems(&lint(text)), [], "{text:?}");
            assert_eq!(lint(text).fixed, text);
        }
        // a line of whitespace after the last line is whitespace at a line end
        assert_eq!(messages("global: x\n\n \n"), [TRAILING]);
        assert_eq!(
            messages("global: x \r\n"),
            [
                "carriage returns in line endings, which must be LF",
                TRAILING
            ]
        );
    }

    #[test]
    fn trailer_without_a_value_is_body() {
        // once the space after its colon is gone it is no trailer, at the end of the block or before others
        let none = "no body, the subject carries the change";
        for text in [
            "global: x\n\nKey:\n",
            "global: x\n\nKey:\nAssisted-by: Example Editor (model-1)\n",
            "global: x\n\nAssisted-by: Example Editor (model-1)\nKey:\n",
            "global: x\n\nAssisted-by:\n",
        ] {
            assert_eq!(messages(text), [none], "{text:?}");
            assert_eq!(lint(text).fixed, text);
        }
        let out = lint("global: x\n\nKey: \nAssisted-by: Example Editor (model-1)\n");
        assert_eq!(
            problems(&out),
            [(Level::Error, TRAILING, true), (Level::Error, none, false)]
        );
        assert_eq!(
            out.fixed,
            "global: x\n\nKey:\nAssisted-by: Example Editor (model-1)\n"
        );
    }

    #[test]
    fn scope_without_summary() {
        // the space after the colon is trailing whitespace, and what is left still has an empty summary
        let out = lint("global: \n\nAssisted-by: Example Editor (model-1)\n");
        assert_eq!(
            problems(&out),
            [
                (Level::Error, TRAILING, true),
                (Level::Error, "empty summary", false)
            ]
        );
        assert_eq!(
            out.fixed,
            "global:\n\nAssisted-by: Example Editor (model-1)\n"
        );
        assert_eq!(messages("global:\n"), ["empty summary"]);
        // a scope fix keeps the subject without a trailing space
        let out = lint("projects/beta,projects/alpha:\n");
        assert_eq!(out.fixed, "projects/{alpha,beta}:\n");
        assert_eq!(messages(&out.fixed), ["empty summary"]);
        // text right after the colon is no summary
        assert_eq!(messages("global:x\n"), ["subject must be scope: summary"]);
    }

    // `text` linted, then its fixed text linted again, which must find nothing left to fix and keep the text
    fn settles(text: &str) -> (Lint, Lint) {
        let first = lint(text);
        let second = lint(&first.fixed);
        assert!(
            second.problems.iter().all(|p| !p.fixable),
            "{text:?} left {:?}",
            second.problems
        );
        assert_eq!(second.fixed, first.fixed, "{text:?}");
        (first, second)
    }

    #[test]
    fn fixes_settle_in_one_pass() {
        // each message with whether the first lint finds something to fix
        let cases = [
            ("projects/beta,projects/alpha: x\n", true),
            ("projects/{beta,alpha,beta}: x\n", true),
            ("global: x . !\n", true),
            ("global: x\r\n", true),
            ("global: x\nAssisted-by: Example Editor (model-1)\n", true),
            ("global: x\n\nASSISTED-BY: ee (vendor/model-1)\n", true),
            (
                "global: x\n\nAssisted-by: ee (model-1)\nAssisted-by: Example Editor (model-1)\n",
                true,
            ),
            (
                "projects/beta,ideas/gamma,projects/alpha: x .\r\nassisted-by: ee (vendor/model-1)\r\nAssisted-by: Example Editor (model-1)\r\n",
                true,
            ),
            (
                "src/{b,a}: x !\n\n\nAssisted-by: Example Editor (vendor/model-1) \n",
                true,
            ),
            ("global: x\r\r\n\r\nAssisted-by: ee (model-1)\r\n", true),
            ("flake: bump inputs.\r\nmore\r\n", true),
            (
                "projects/{beta,alpha}: ...\nAssisted-by: ee (model-1)\n",
                true,
            ),
            ("Projects/beta,projects/alpha: X .\nmore\r\n", true),
            // a duplicate with a trailing space used to come last once the others were gone, and lose the space
            (
                "global: x\n\nAssisted-by: Example Editor (model-1)\nAssisted-by: Example Editor (model-1) \nAssisted-by: Example Editor (model-1)\n",
                true,
            ),
            // a trailer without a value used to turn the trailers into body only once it came last, and now makes
            // them body in both passes
            (
                "global: x\n\nAssisted-by: Example Editor (model-1)\nKey: \nAssisted-by: Example Editor (model-1)\n",
                true,
            ),
            ("global: x \n\nKey:\t\n", true),
            (
                "global: x\n\nbased on abc\n\nCo-authored-by: \nCo-authored-by: Test Author <test@example.com>\n",
                true,
            ),
            ("flake: bump inputs\n\nInputs: \n", true),
            ("global: \n\nAssisted-by: Example Editor (model-1)\n", true),
            ("projects/beta,projects/alpha:\n", true),
            // a message that starts with a blank line has no subject to separate
            ("\nglobal: a\n", false),
            ("\n\nglobal: a\nmore\n", false),
        ];
        for (text, fixes) in cases {
            let (first, second) = settles(text);
            assert_eq!(
                first.problems.iter().any(|p| p.fixable),
                fixes,
                "{text:?} {:?}",
                first.problems
            );
            if !fixes {
                assert_eq!(first.fixed, text);
            }
            // the second lint reports what the first could not fix
            let unfixed: Vec<&Problem> = first.problems.iter().filter(|p| !p.fixable).collect();
            assert_eq!(
                unfixed,
                second.problems.iter().collect::<Vec<_>>(),
                "{text:?}"
            );
        }
        // found by the proptest, marks alone used to leave a mark behind
        let (first, _) = settles("projects/beta: . !");
        assert_eq!(first.fixed, "projects/beta: . !");
    }

    // messages of a scope, a summary and further lines, built from the pieces the fixes act on
    fn message() -> impl Strategy<Value = String> {
        let select = |items: &[&'static str]| prop::sample::select(items.to_vec());
        let scope = prop::collection::vec(
            select(&[
                "projects/beta",
                "projects/alpha",
                "ideas/gamma",
                "global",
                "src/{b,a}",
                "flake",
                "A",
                "",
            ]),
            1..4,
        );
        let summary = prop::collection::vec(
            select(&[
                "x",
                "bump inputs",
                "A",
                " ",
                "\u{3000}",
                ".",
                " .",
                ". !",
                ";",
                "`a.`",
                "\r",
                "\u{2028}",
            ]),
            0..6,
        );
        let line = (
            select(&["\n", "\n\n", "\r\n", "\r\n\r\n", "\r\r\n", "\n \n"]),
            select(&[
                "Assisted-by: ee (vendor/model-1)",
                "assisted-by: Example Editor (model-1)",
                "Assisted-by: Example Editor (model-1)",
                "Assisted-by: Example Editor (model-1) ",
                "Assisted-by: Example Editor (model-1)\u{3000}",
                "assisted-by: ee (model-1)\t",
                "Assisted-by:",
                "Co-authored-by: Test Author <test@example.com>",
                "based on x",
                "Key: v",
                "Key: ",
                "Key:",
                "more",
                "more ",
                " ",
                "",
            ]),
        );
        let end = select(&["", "\n", " \n", "\r\n", "\r", "\n\n"]);
        (
            select(&["", "", "\n", " \n"]),
            scope,
            select(&[": ", ":", " : "]),
            summary,
            prop::collection::vec(line, 0..7),
            end,
        )
            .prop_map(|(start, scope, colon, summary, lines, end)| {
                let mut text = format!("{start}{}{colon}{}", scope.join(","), summary.concat());
                for (gap, line) in lines {
                    text.push_str(gap);
                    text.push_str(line);
                }
                text + end
            })
    }

    proptest! {
        #[test]
        fn generated_fixes_settle_in_one_pass(text in message()) {
            settles(&text);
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
        let out = lint(
            "global: x\n\nassisted-by: Example Editor (model-1)\nAssisted-by: Example Editor (model-1)\n",
        );
        assert_eq!(
            problems(&out),
            [
                (
                    Level::Error,
                    "trailer key assisted-by should read Assisted-by",
                    true
                ),
                (
                    Level::Error,
                    "duplicate Assisted-by: Example Editor (model-1)",
                    true
                ),
            ]
        );
        assert_eq!(
            out.fixed,
            "global: x\n\nAssisted-by: Example Editor (model-1)\n"
        );
        let cases: [(&str, &str); 5] = [
            (
                "Signed-off-by: Test Author <test@example.com>",
                "unknown trailer Signed-off-by",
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
                "Assisted-by: Example Editor (vendor/Model-1)",
                "model must be a bare lowercase identifier: vendor/Model-1",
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
    fn parse_and_render() {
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
        assert_eq!(
            render_message(&m),
            "global: x\n\nfirst\nlines\n\nsecond\n\nKey: \nOther-Key: a: b\n"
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
        assert_eq!(render_message(&parse_message("")), "\n");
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
        // the source of a provenance line is one character that is not whitespace
        let ported = |line: &str| {
            messages(&format!(
                "global: x\n\n{line}\n\nCo-authored-by: Test Author <test@example.com>\n"
            ))
        };
        assert_eq!(ported("based on \u{85}"), NONE);
        assert_eq!(
            ported("based on \u{3000}x"),
            [
                "no body, the subject carries the change",
                "Co-authored-by is only for ported commits with a based on line, never for llm involvement"
            ]
        );
    }
}
