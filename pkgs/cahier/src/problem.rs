//! What a check finds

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
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub path: Option<String>,
    pub msg: String,
    pub level: Level,
    /// Whether a fix mode of the reporting command can repair it
    #[serde(skip)]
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
