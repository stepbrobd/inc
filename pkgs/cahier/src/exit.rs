//! How a command ends

use std::error::Error;
use std::fmt;
use std::process::ExitCode;

/// Exit codes shared by every command
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Exit {
    /// Success
    Ok = 0,
    /// A failed check, a finding or a blocked sync
    Failed = 1,
    /// A usage or configuration error
    Usage = 2,
    /// The lock stayed busy, the branch kept moving or the push kept being rejected
    Contention = 3,
}

impl From<Exit> for ExitCode {
    fn from(exit: Exit) -> Self {
        ExitCode::from(exit as u8)
    }
}

/// What is wrong with the arguments of a command, an error that exits with [`Exit::Usage`]
#[derive(Debug)]
pub struct Usage(pub String);

impl fmt::Display for Usage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Error for Usage {}
