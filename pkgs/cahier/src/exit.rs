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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_the_contract() {
        assert_eq!(ExitCode::from(Exit::Ok), ExitCode::from(0));
        assert_eq!(ExitCode::from(Exit::Failed), ExitCode::from(1));
        assert_eq!(ExitCode::from(Exit::Usage), ExitCode::from(2));
        assert_eq!(ExitCode::from(Exit::Contention), ExitCode::from(3));
    }
}
