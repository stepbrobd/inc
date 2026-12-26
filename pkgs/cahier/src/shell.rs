//! The commands that the output names, to be copied into a shell

use std::path::{self, Path};
use std::sync::OnceLock;

/// The root the caller gave with `--root`
static ROOT: OnceLock<String> = OnceLock::new();

/// Makes every command printed from now on read `root`, from whatever directory it is run in
pub fn carry_root(root: &Path) -> anyhow::Result<()> {
    let root = path::absolute(root)?;
    // the first call counts, and `main` makes the only one
    let _ = ROOT.set(quote(&root.to_string_lossy()));
    Ok(())
}

/// The call of `cahier` with `args`
pub(crate) fn command(args: &[&str]) -> String {
    let args = args.iter().map(|arg| format!(" {}", quote(arg)));
    cahier() + &args.collect::<String>()
}

/// The start of a command to print
pub(crate) fn cahier() -> String {
    match ROOT.get() {
        Some(root) => format!("cahier --root {root}"),
        None => "cahier".to_owned(),
    }
}

/// `arg` as one word of a shell
pub(crate) fn quote(arg: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-=:@%+,#".contains(c);
    // a word that starts with # is a comment
    if !arg.is_empty() && !arg.starts_with('#') && arg.chars().all(plain) {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_quotes_what_a_shell_would_split() {
        let command = command(&["read", "global/a.md#part", "it's one.md", "#x", ""]);
        assert_eq!(
            command,
            r"cahier read global/a.md#part 'it'\''s one.md' '#x' ''"
        );
    }
}
