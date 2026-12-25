use std::fmt;

use serde::Serialize;

/// How much a problem counts
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Fails the check
    Error,
    /// Reported without failing the check
    Warning,
}

/// A finding about one path, or about the whole snapshot when `path` is `None`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub level: Level,
    pub path: Option<String>,
    pub msg: String,
    /// Whether a fix mode of the reporting command can repair it
    pub fixable: bool,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.path {
            Some(path) => write!(f, "{path}: {}", self.msg),
            None => f.write_str(&self.msg),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(path: Option<&str>) -> Problem {
        Problem {
            level: Level::Error,
            path: path.map(str::to_owned),
            msg: "broken link to x.md".to_owned(),
            fixable: false,
        }
    }

    #[test]
    fn displays_path_then_message() {
        assert_eq!(
            problem(Some("projects/alpha/readme.md")).to_string(),
            "projects/alpha/readme.md: broken link to x.md"
        );
    }

    #[test]
    fn displays_message_alone_without_path() {
        assert_eq!(problem(None).to_string(), "broken link to x.md");
    }
}
