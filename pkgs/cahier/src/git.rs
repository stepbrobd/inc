//! The only place that runs git

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread;
use std::time::Duration;

use anyhow::{Context, anyhow, bail, ensure};

use crate::process::{self, Limit, Out, drain};

/// Limit of the calls of a command that somebody waits for or a timer starts
pub const BATCH_LIMIT: Duration = Duration::from_secs(60);

// appended to the ssh command, which makes a prompt fail the call and an unreachable host fail it soon
const BATCH_SSH: &str = "-o BatchMode=yes -o ConnectTimeout=10";

const SSH_COMMAND: &str = "GIT_SSH_COMMAND";

// variables that would point git at another repository, index or prefix than the root's
const REMOVED: [&str; 4] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"];

/// Runs git in the root of a wiki checkout
#[derive(Debug, Clone)]
pub struct Git {
    program: &'static str,
    root: PathBuf,
    batch: bool,
    limit: Option<Duration>,
    env: Vec<(String, String)>,
}

/// Options of one call
#[derive(Debug, Clone, Default)]
pub struct Run {
    /// Variables set for this call, after every other variable
    pub env: Vec<(String, String)>,
    /// Bytes written to the standard input, which is empty when `None`
    pub input: Option<Vec<u8>>,
}

impl Git {
    pub fn new(root: &Path) -> Git {
        Git {
            program: "git",
            root: root.to_path_buf(),
            batch: false,
            limit: None,
            env: Vec::new(),
        }
    }

    /// The same runner for a program that runs git itself
    pub(crate) fn program(mut self, program: &'static str) -> Git {
        self.program = program;
        self
    }

    /// The same runner for unattended calls, which never prompt
    ///
    /// ssh runs as git would pick it, an inherited `GIT_SSH_COMMAND` that is not empty, else the configured
    /// `core.sshCommand`, else `ssh`, with `BatchMode` and a connect timeout added.
    pub fn batch(mut self) -> Git {
        self.batch = true;
        self
    }

    /// The same runner with a limit for every call
    pub fn limit(mut self, limit: Duration) -> Git {
        self.limit = Some(limit);
        self
    }

    /// The same runner with a variable set for every call, before the batch variables and those of each call's [`Run`]
    ///
    /// A `GIT_SSH_COMMAND` set here replaces the process's own and counts as inherited in batch mode.
    pub fn env(mut self, key: &str, value: &str) -> Git {
        self.env.push((key.to_owned(), value.to_owned()));
        self
    }

    /// The repository directory shared by all worktrees, from `git rev-parse --git-common-dir`
    pub fn common_dir(&self) -> anyhow::Result<PathBuf> {
        self.dir("--git-common-dir")
    }

    /// The repository directory of the root's own worktree, which holds its index, from `git rev-parse --git-dir`
    pub fn git_dir(&self) -> anyhow::Result<PathBuf> {
        self.dir("--git-dir")
    }

    fn dir(&self, which: &str) -> anyhow::Result<PathBuf> {
        let out = self.ok(&["rev-parse", which])?;
        let dir = out.strip_suffix('\n').unwrap_or(&out);
        // relative to the working directory of the call, which is the root
        Ok(self.root.join(dir))
    }

    /// Runs git with `args` in its own process group, an error only when git cannot be run or its output cannot be read
    ///
    /// A terminal's Ctrl-C therefore reaches the calling process and not git, which runs on until it ends by itself.
    /// A call over its limit has its whole group killed and returns code -1, no output and the stderr
    /// `timed out after <n> s`. A call killed by a signal returns code -1 with a stderr that names the signal.
    pub fn out(&self, args: &[&str], run: Run) -> anyhow::Result<Out> {
        let limit = self.limit.and_then(Limit::new);
        let mut env = self.env.clone();
        if self.batch {
            let process = std::env::var_os(SSH_COMMAND);
            let ssh = match inherited_ssh(&self.env, process)? {
                Some(ssh) => ssh,
                None => {
                    // read under the call's own variables, as git would read it for the call
                    let mut lookup = self.env.clone();
                    lookup.extend(run.env.iter().cloned());
                    let args = ["config", "--get", "core.sshCommand"];
                    let found = self.exec(&args, &lookup, None, limit)?;
                    let configured = match found.code {
                        0 => String::from_utf8(found.stdout)
                            .context("core.sshCommand is not UTF-8")?,
                        // unset
                        1 => String::new(),
                        // a broken configuration fails the call itself the same way
                        _ => return Ok(found),
                    };
                    let configured = configured.strip_suffix('\n').unwrap_or(&configured);
                    // an empty value counts as unset, as for the variable
                    if configured.is_empty() {
                        "ssh".to_owned()
                    } else {
                        configured.to_owned()
                    }
                }
            };
            env.push(("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()));
            env.push((SSH_COMMAND.to_owned(), format!("{ssh} {BATCH_SSH}")));
        }
        env.extend(run.env);
        self.exec(args, &env, run.input, limit)
    }

    /// Runs git like [`Git::out`] and returns its standard output, an error with its stderr or its code on a nonzero
    /// exit
    pub fn ok_bytes(&self, args: &[&str], run: Run) -> anyhow::Result<Vec<u8>> {
        let out = self.out(args, run)?;
        if out.code != 0 {
            bail!(failure(&self.name(args), &out));
        }
        Ok(out.stdout)
    }

    /// Runs git with `args` and returns its standard output untrimmed, an error like that of [`Git::ok_bytes`]
    pub fn ok(&self, args: &[&str]) -> anyhow::Result<String> {
        String::from_utf8(self.ok_bytes(args, Run::default())?)
            .with_context(|| format!("{} printed output that is not UTF-8", self.name(args)))
    }

    fn exec(
        &self,
        args: &[&str],
        env: &[(String, String)],
        input: Option<Vec<u8>>,
        limit: Option<Limit>,
    ) -> anyhow::Result<Out> {
        let command = self.build(args, env, input.is_some());
        process::run(command, &self.name(args), input, limit)
    }

    // the call as a user would type it, for messages
    fn name(&self, args: &[&str]) -> String {
        format!("{} {}", self.program, args.join(" "))
    }

    // the process of one call, with `env` set after the removals and in a group of its own
    fn build(&self, args: &[&str], env: &[(String, String)], input: bool) -> Command {
        let mut cmd = Command::new(self.program);
        cmd.current_dir(&self.root).args(args);
        for key in REMOVED {
            cmd.env_remove(key);
        }
        cmd.env("LC_ALL", "C")
            .envs(env.iter().map(|(key, value)| (key, value)))
            .stdin(if input { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        cmd
    }
}

// the ssh command git would take from `GIT_SSH_COMMAND`, the runner's own value over the process's, `None` when unset
// or empty
fn inherited_ssh(
    own: &[(String, String)],
    process: Option<OsString>,
) -> anyhow::Result<Option<String>> {
    let value = match own.iter().rev().find(|(key, _)| key == SSH_COMMAND) {
        Some((_, value)) => value.clone(),
        None => match process {
            Some(value) => value
                .into_string()
                .map_err(|_| anyhow!("{SSH_COMMAND} is not UTF-8"))?,
            None => return Ok(None),
        },
    };
    Ok(Some(value).filter(|value| !value.is_empty()))
}

/// One `git cat-file --batch` that reads objects on request for as long as it lives
///
/// A read has no time limit, unlike a call of [`Git::out`]. Dropping it closes both pipes, which ends git, and reaps
/// git.
pub struct Objects {
    child: Child,
    input: Option<ChildStdin>,
    output: Option<BufReader<ChildStdout>>,
    errors: Option<thread::JoinHandle<io::Result<Vec<u8>>>>,
}

/// The call behind [`Objects`], for messages
const BATCH: &str = "git cat-file --batch";

impl Git {
    /// Starts a reader of objects, see [`Objects`]
    pub fn objects(&self) -> anyhow::Result<Objects> {
        let mut child = self
            .build(&["cat-file", "--batch"], &self.env, true)
            .spawn()
            .with_context(|| format!("Cannot start {BATCH}"))?;
        let input = child.stdin.take().expect("stdin is piped");
        let output = BufReader::new(child.stdout.take().expect("stdout is piped"));
        let stderr = child.stderr.take().expect("stderr is piped");
        // git writes little there, but a full pipe would stop it
        let errors = thread::spawn(move || drain(stderr));
        Ok(Objects {
            child,
            input: Some(input),
            output: Some(output),
            errors: Some(errors),
        })
    }
}

impl Objects {
    /// The type and the bytes of the object `name`, `None` when the repository has no such object
    pub fn read(&mut self, name: &str) -> anyhow::Result<Option<(String, Vec<u8>)>> {
        // a name ends at the first newline, and git would read the rest as the next request
        if name.contains('\n') {
            bail!("{BATCH} cannot read the name {name:?}");
        }
        let (Some(input), Some(output)) = (self.input.as_mut(), self.output.as_mut()) else {
            bail!("{BATCH} has ended");
        };
        let mut header = Vec::new();
        let answered = writeln!(input, "{name}")
            .and_then(|()| input.flush())
            .and_then(|()| output.read_until(b'\n', &mut header));
        if !matches!(answered, Ok(read) if read > 0) {
            return Err(self.ended());
        }
        let header = String::from_utf8_lossy(&header);
        let header = header.trim_end_matches('\n');
        let size = match header.split(' ').collect::<Vec<_>>()[..] {
            [_, "missing"] => return Ok(None),
            [_, kind, size] => size
                .parse::<usize>()
                .ok()
                .map(|size| (kind.to_owned(), size)),
            _ => None,
        };
        let Some((kind, size)) = size else {
            bail!("Unexpected header {header:?} from {BATCH} for {name}");
        };
        // the object and the newline after it
        let mut bytes = vec![0; size + 1];
        if output.read_exact(&mut bytes).is_err() {
            return Err(self.ended());
        }
        ensure!(
            bytes.pop() == Some(b'\n'),
            "{BATCH} printed no newline after {name}"
        );
        Ok(Some((kind, bytes)))
    }

    // the error once git stopped answering, with its stderr, after which every read fails
    fn ended(&mut self) -> anyhow::Error {
        self.input = None;
        self.output = None;
        let status = self.child.wait();
        let stderr = match self.errors.take().map(thread::JoinHandle::join) {
            Some(Ok(Ok(bytes))) => String::from_utf8_lossy(&bytes).trim_end().to_owned(),
            _ => String::new(),
        };
        match (status, stderr.is_empty()) {
            (Err(err), _) => anyhow!(err).context(format!("Cannot wait for {BATCH}")),
            (Ok(_), false) => anyhow!("{BATCH}: {stderr}"),
            (Ok(status), true) => anyhow!("{BATCH} ended with {status}"),
        }
    }
}

impl Drop for Objects {
    fn drop(&mut self) {
        // git ends once its input closes, and a write to the closed output ends it as well
        self.input = None;
        self.output = None;
        // nothing is left to report from a reader that is going away
        let _ = self.child.wait();
        if let Some(errors) = self.errors.take() {
            let _ = errors.join();
        }
    }
}

/// The object `name` stands for, `None` when there is none
pub fn rev(git: &Git, name: &str) -> anyhow::Result<Option<String>> {
    answer(git, &["rev-parse", "-q", "--verify", name])
}

/// Whether `tip` is the commit `sha` or a later one
pub fn contains(git: &Git, tip: &str, sha: &str) -> anyhow::Result<bool> {
    let args = ["merge-base", "--is-ancestor", sha, tip];
    Ok(answer(git, &args)?.is_some())
}

/// The line a call prints, `None` when it exits with 1, by which these calls say no
pub(crate) fn answer(git: &Git, args: &[&str]) -> anyhow::Result<Option<String>> {
    let out = git.out(args, Run::default())?;
    match out.code {
        0 => Ok(Some(line(String::from_utf8(out.stdout)?))),
        1 => Ok(None),
        _ => bail!(failure(&format!("git {}", args[0]), &out)),
    }
}

/// `out`, a failed call of `command`, as one message
pub fn failure(command: &str, out: &Out) -> String {
    match out.stderr.trim_end() {
        "" => format!("{command}: exited with code {}", out.code),
        stderr => format!("{command}: {stderr}"),
    }
}

/// One line of output without its newline
pub fn line(mut out: String) -> String {
    out.truncate(out.trim_end_matches('\n').len());
    out
}

/// The records of output that ends each one with a NUL
pub fn records(out: &[u8]) -> anyhow::Result<Vec<&str>> {
    out.split(|&b| b == 0)
        .filter(|record| !record.is_empty())
        .map(|record| {
            std::str::from_utf8(record)
                .with_context(|| format!("{} is not UTF-8", String::from_utf8_lossy(record)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs;
    use std::thread;

    use tempfile::TempDir;

    use super::*;

    const ENV: &str = "alias.envp=!env";

    // a runner in an empty directory that reads none of the user's git configuration
    fn isolated() -> (TempDir, Git) {
        let dir = TempDir::new().unwrap();
        let home = dir.path().join("home");
        let work = dir.path().join("work");
        fs::create_dir(&home).unwrap();
        fs::create_dir(&work).unwrap();
        let home = home.to_str().unwrap();
        let git = Git::new(&work)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", home)
            .env("XDG_CONFIG_HOME", home)
            // empty counts as unset, and it hides a value the test process may hold
            .env("GIT_SSH_COMMAND", "");
        (dir, git)
    }

    // the value of one variable in the output of env, which keeps a failure from printing the whole environment
    fn var(out: &Out, key: &str) -> Option<String> {
        let text = String::from_utf8(out.stdout.clone()).unwrap();
        let prefix = format!("{key}=");
        text.lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .map(str::to_owned)
    }

    #[test]
    fn timeout_kills_the_whole_group() {
        let (dir, git) = isolated();
        let alias = |marker: &str| {
            let marker = dir.path().join(marker);
            format!("alias.late=!sleep 0.5; touch '{}'", marker.display())
        };
        // the shell below git outlives a kill of git alone and touches the marker
        let hurried = git.clone().limit(Duration::from_millis(100));
        let out = hurried
            .out(&["-c", &alias("killed"), "late"], Run::default())
            .unwrap();
        assert_eq!(out.code, -1);
        let control = git
            .out(&["-c", &alias("control"), "late"], Run::default())
            .unwrap();
        assert_eq!(control.code, 0, "{}", control.stderr);
        assert!(dir.path().join("control").exists());
        thread::sleep(Duration::from_millis(500));
        assert!(!dir.path().join("killed").exists());
    }

    #[test]
    fn every_call_removes_repository_variables() {
        let cmd = Git::new(Path::new("/x")).build(&["status"], &[], false);
        for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            assert!(
                cmd.get_envs().any(|set| set == (OsStr::new(key), None)),
                "{key}"
            );
        }
    }

    #[test]
    fn full_pipes_do_not_deadlock() {
        let (_dir, git) = isolated();
        // 4 MiB through stdin, copied to both stdout and stderr, far beyond any pipe buffer
        let input = b"0123456789abcdef\n".repeat(1 << 18);
        let run = Run {
            input: Some(input.clone()),
            ..Run::default()
        };
        let out = git
            .limit(Duration::from_secs(30))
            .out(&["-c", "alias.both=!tee /dev/stderr", "both"], run)
            .unwrap();
        assert_eq!(out.code, 0);
        assert_eq!(out.stdout.len(), input.len());
        assert!(out.stdout == input);
        assert!(out.stderr.as_bytes() == input);
    }

    #[test]
    fn a_call_reads_no_repository_of_the_caller_and_asks_nothing() {
        let (_dir, git) = isolated();
        git.ok(&["init", "-q"]).unwrap();
        let ssh = "ssh -F /dev/null";
        git.ok(&["config", "core.sshCommand", ssh]).unwrap();
        let own = Run {
            env: vec![("GIT_INDEX_FILE".to_owned(), "/x/index".to_owned())],
            ..Run::default()
        };
        let out = git.batch().out(&["-c", ENV, "envp"], own).unwrap();
        for (key, want) in [
            ("GIT_TERMINAL_PROMPT", "0"),
            (
                "GIT_SSH_COMMAND",
                "ssh -F /dev/null -o BatchMode=yes -o ConnectTimeout=10",
            ),
            ("GIT_INDEX_FILE", "/x/index"),
            ("LC_ALL", "C"),
        ] {
            assert_eq!(var(&out, key).as_deref(), Some(want), "{key}");
        }
    }
}
