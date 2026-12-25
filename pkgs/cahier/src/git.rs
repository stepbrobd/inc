use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow, bail, ensure};
use nix::errno::Errno;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;

/// Limit of the calls of a command that somebody waits for or a timer starts
pub const BATCH_LIMIT: Duration = Duration::from_secs(60);

// appended to the ssh command, which makes a prompt fail the call and an unreachable host fail it soon
const BATCH_SSH: &str = "-o BatchMode=yes -o ConnectTimeout=10";

const SSH_COMMAND: &str = "GIT_SSH_COMMAND";

// variables that would point git at another repository, index or prefix than the root's
const REMOVED: [&str; 4] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"];

// longest pause between two checks for the exit of a call that has a limit
const POLL: Duration = Duration::from_millis(20);

/// Runs git in the root of a wiki checkout, the only place in the crate that does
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
    /// Limit of the whole call, which overrides the runner's
    pub timeout: Option<Duration>,
}

/// Result of a call that ran, whatever its exit code
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Out {
    /// Exit code, -1 for a call over its limit or killed by a signal
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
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

    /// The same runner for a program that runs git itself, whose errors still name git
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

    /// The same runner with a limit for every call, which a limit in a call's [`Run`] overrides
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
        let limit = run.timeout.or(self.limit).and_then(Limit::new);
        let mut env = self.env.clone();
        if self.batch {
            let process = std::env::var_os(SSH_COMMAND);
            let ssh = match inherited_ssh(&self.env, process)? {
                Some(ssh) => ssh,
                None => {
                    // read under the call's own variables, as git would read it for the call
                    let mut lookup = self.env.clone();
                    lookup.extend(run.env.iter().cloned());
                    let found = self.exec(
                        &["config", "--get", "core.sshCommand"],
                        &lookup,
                        None,
                        limit,
                    )?;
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

    /// Runs git like [`Git::out`] and returns its standard output, an error with its stderr or its code on a nonzero exit
    pub fn ok_bytes(&self, args: &[&str], run: Run) -> anyhow::Result<Vec<u8>> {
        let out = self.out(args, run)?;
        if out.code != 0 {
            let stderr = out.stderr.trim_end();
            if stderr.is_empty() {
                bail!("{} exited with code {}", command(args), out.code);
            }
            bail!("{}: {stderr}", command(args));
        }
        Ok(out.stdout)
    }

    /// Runs git with `args` and returns its standard output untrimmed, an error with its stderr on a nonzero exit, or with its exit code when stderr is empty
    pub fn ok(&self, args: &[&str]) -> anyhow::Result<String> {
        String::from_utf8(self.ok_bytes(args, Run::default())?)
            .with_context(|| format!("{} printed output that is not UTF-8", command(args)))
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

    // one process with its pipes drained while its input is written
    fn exec(
        &self,
        args: &[&str],
        env: &[(String, String)],
        input: Option<Vec<u8>>,
        limit: Option<Limit>,
    ) -> anyhow::Result<Out> {
        let mut child = self
            .build(args, env, input.is_some())
            .spawn()
            .with_context(|| format!("Cannot start {}", command(args)))?;

        let (tx, rx) = mpsc::channel();
        let mut pending = 2;
        let mut threads = Vec::new();
        if let Some(input) = input {
            let stdin = child.stdin.take().expect("stdin is piped");
            let tx = tx.clone();
            pending += 1;
            // a send fails only once the call has given up on the result
            threads.push(thread::spawn(move || {
                let _ = tx.send(Piece::Stdin(feed(stdin, &input)));
            }));
        }
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        let tx_out = tx.clone();
        threads.push(thread::spawn(move || {
            let _ = tx_out.send(Piece::Stdout(drain(stdout)));
        }));
        threads.push(thread::spawn(move || {
            let _ = tx.send(Piece::Stderr(drain(stderr)));
        }));

        let (stdout, stderr) = match collect(&rx, pending, limit, args) {
            Ok(both) => both,
            Err(stop) => {
                stop_group(&mut child, args)?;
                return match stop {
                    Stop::Timeout(limit) => Ok(limit.out()),
                    Stop::Failed(err) => Err(err),
                };
            }
        };
        // each has reported and is ending, and a caller that holds signals back needs them gone, see `lock::Deferred`
        for thread in threads {
            thread
                .join()
                .map_err(|_| anyhow!("A thread around {} panicked", command(args)))?;
        }
        let status = match limit {
            None => child
                .wait()
                .with_context(|| format!("Cannot wait for {}", command(args)))?,
            Some(limit) => match wait_until(&mut child, limit, args)? {
                Some(status) => status,
                None => {
                    stop_group(&mut child, args)?;
                    return Ok(limit.out());
                }
            },
        };
        let mut stderr = String::from_utf8_lossy(&stderr).into_owned();
        let code = match status.code() {
            Some(code) => code,
            None => {
                if !stderr.is_empty() && !stderr.ends_with('\n') {
                    stderr.push('\n');
                }
                // no command here, as in the timeout message, since an error built from it names the command
                match status.signal() {
                    Some(signal) => stderr.push_str(&format!("killed by signal {signal}")),
                    None => stderr.push_str("ended without an exit code"),
                }
                -1
            }
        };
        Ok(Out {
            code,
            stdout,
            stderr,
        })
    }
}

// the ssh command git would take from `GIT_SSH_COMMAND`, the runner's own value over the process's, `None` when unset or empty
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

// when a call has to end, and how long it was given
#[derive(Debug, Clone, Copy)]
struct Limit {
    at: Instant,
    length: Duration,
}

impl Limit {
    // a limit past what an instant can hold is no limit
    fn new(length: Duration) -> Option<Limit> {
        Instant::now()
            .checked_add(length)
            .map(|at| Limit { at, length })
    }

    fn left(&self) -> Duration {
        self.at.saturating_duration_since(Instant::now())
    }

    fn out(&self) -> Out {
        Out {
            code: -1,
            stdout: Vec::new(),
            stderr: format!("timed out after {} s", self.length.as_secs_f64()),
        }
    }
}

// what one of the threads around a call reports
enum Piece {
    Stdin(io::Result<()>),
    Stdout(io::Result<Vec<u8>>),
    Stderr(io::Result<Vec<u8>>),
}

// why a call ends before git is reaped
enum Stop {
    Timeout(Limit),
    Failed(anyhow::Error),
}

// standard output and standard error once both pipes are closed and the input is written
fn collect(
    rx: &Receiver<Piece>,
    mut pending: usize,
    limit: Option<Limit>,
    args: &[&str],
) -> Result<(Vec<u8>, Vec<u8>), Stop> {
    let lost = || {
        Stop::Failed(anyhow!(
            "A pipe of {} closed without a result",
            command(args)
        ))
    };
    let (mut stdout, mut stderr) = (None, None);
    while pending > 0 {
        let piece = match limit {
            None => rx.recv().map_err(|_| lost())?,
            Some(limit) => match rx.recv_timeout(limit.left()) {
                Ok(piece) => piece,
                Err(RecvTimeoutError::Timeout) => return Err(Stop::Timeout(limit)),
                Err(RecvTimeoutError::Disconnected) => return Err(lost()),
            },
        };
        pending -= 1;
        let failed = |err: io::Error, what: &str| {
            Stop::Failed(anyhow!(err).context(format!("Cannot {what} {}", command(args))))
        };
        match piece {
            Piece::Stdin(done) => done.map_err(|err| failed(err, "write to"))?,
            Piece::Stdout(bytes) => stdout = Some(bytes.map_err(|err| failed(err, "read from"))?),
            Piece::Stderr(bytes) => stderr = Some(bytes.map_err(|err| failed(err, "read from"))?),
        }
    }
    Ok((
        stdout.expect("stdout reported"),
        stderr.expect("stderr reported"),
    ))
}

// the exit status once git exits, `None` when the limit passes first, polled because git has to stay unreaped until then
fn wait_until(
    child: &mut Child,
    limit: Limit,
    args: &[&str],
) -> anyhow::Result<Option<ExitStatus>> {
    let mut pause = Duration::from_millis(1);
    loop {
        if let Some(status) = child
            .try_wait()
            .with_context(|| format!("Cannot wait for {}", command(args)))?
        {
            return Ok(Some(status));
        }
        let left = limit.left();
        if left.is_zero() {
            return Ok(None);
        }
        thread::sleep(pause.min(left));
        pause = (pause * 2).min(POLL);
    }
}

// kills every process of the call's group and reaps git on every path where git can be killed
fn stop_group(child: &mut Child, args: &[&str]) -> anyhow::Result<()> {
    if let Err(err) = signal_group(child) {
        // git may still run, so the error returns once git is killed and reaped, or with git unreaped when the kill or the wait fails
        child
            .kill()
            .with_context(|| format!("Cannot kill {} after {err:#}", command(args)))?;
        child
            .wait()
            .with_context(|| format!("Cannot wait for {} after {err:#}", command(args)))?;
        return Err(err).with_context(|| format!("Cannot stop {}", command(args)));
    }
    reap(child, args)
}

// sends SIGKILL to the group git leads
fn signal_group(child: &mut Child) -> anyhow::Result<()> {
    // git is not reaped yet, which keeps its id naming the group and no other process
    let pid = i32::try_from(child.id()).context("Process id out of range")?;
    match killpg(Pid::from_raw(pid), Signal::SIGKILL) {
        // every member has exited already
        Ok(()) | Err(Errno::ESRCH) => Ok(()),
        // darwin answers EPERM for a group whose only member left is git, exited and unreaped
        Err(Errno::EPERM) if child.try_wait()?.is_some() => Ok(()),
        Err(err) => Err(err.into()),
    }
}

fn reap(child: &mut Child, args: &[&str]) -> anyhow::Result<()> {
    child
        .wait()
        .with_context(|| format!("Cannot wait for {}", command(args)))?;
    Ok(())
}

fn feed(mut stdin: ChildStdin, input: &[u8]) -> io::Result<()> {
    match stdin.write_all(input) {
        // git may exit before it reads everything, and its exit code says why
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        done => done,
    }
}

fn drain(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes)?;
    Ok(bytes)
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

const BATCH: [&str; 2] = ["cat-file", "--batch"];

impl Git {
    /// Starts a reader of objects, see [`Objects`]
    pub fn objects(&self) -> anyhow::Result<Objects> {
        let mut child = self
            .build(&BATCH, &self.env, true)
            .spawn()
            .with_context(|| format!("Cannot start {}", command(&BATCH)))?;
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
            bail!("{} cannot read the name {name:?}", command(&BATCH));
        }
        let (Some(input), Some(output)) = (self.input.as_mut(), self.output.as_mut()) else {
            bail!("{} has ended", command(&BATCH));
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
            bail!(
                "Unexpected header {header:?} from {} for {name}",
                command(&BATCH)
            );
        };
        // the object and the newline after it
        let mut bytes = vec![0; size + 1];
        if output.read_exact(&mut bytes).is_err() {
            return Err(self.ended());
        }
        ensure!(
            bytes.pop() == Some(b'\n'),
            "{} printed no newline after {name}",
            command(&BATCH)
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
            (Err(err), _) => anyhow!(err).context(format!("Cannot wait for {}", command(&BATCH))),
            (Ok(_), false) => anyhow!("{}: {stderr}", command(&BATCH)),
            (Ok(status), true) => anyhow!("{} ended with {status}", command(&BATCH)),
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

// the call as a user would type it, for messages
fn command(args: &[&str]) -> String {
    let mut line = String::from("git");
    for arg in args {
        line.push(' ');
        line.push_str(arg);
    }
    line
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::ffi::OsStrExt;
    use std::thread;
    use std::time::Instant;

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

    // a call that records every git command it runs, the core.sshCommand lookup included
    fn traced(dir: &TempDir) -> Run {
        let trace = dir.path().join("trace");
        Run {
            env: vec![("GIT_TRACE".to_owned(), trace.to_str().unwrap().to_owned())],
            ..Run::default()
        }
    }

    fn looked_up(dir: &TempDir) -> bool {
        fs::read_to_string(dir.path().join("trace"))
            .unwrap()
            .contains("config --get core.sshCommand")
    }

    // the value of one variable in the output of env, which keeps a failure from printing the whole environment
    fn var(out: &Out, key: &str) -> Option<String> {
        let text = String::from_utf8(out.stdout.clone()).unwrap();
        let prefix = format!("{key}=");
        text.lines()
            .find_map(|line| line.strip_prefix(&prefix))
            .map(str::to_owned)
    }

    fn within(limit: Duration) -> Run {
        Run {
            timeout: Some(limit),
            ..Run::default()
        }
    }

    #[test]
    fn timeout_kills_a_hanging_command() {
        let (_dir, git) = isolated();
        let start = Instant::now();
        // sleep runs below git with the pipes open, and the call still has to end at its limit
        let out = git
            .out(
                &["-c", "alias.wait=!sleep 5", "wait"],
                within(Duration::from_millis(200)),
            )
            .unwrap();
        let elapsed = start.elapsed();
        assert_eq!(out.code, -1);
        assert_eq!(out.stderr, "timed out after 0.2 s");
        assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
    }

    #[test]
    fn a_limit_of_the_runner_yields_to_that_of_a_call() {
        let (_dir, git) = isolated();
        let git = git.limit(Duration::from_millis(200));
        let args = ["-c", "alias.wait=!sleep 1", "wait"];
        assert_eq!(git.out(&args, Run::default()).unwrap().code, -1);
        assert_eq!(git.out(&args, within(BATCH_LIMIT)).unwrap().code, 0);
    }

    #[test]
    fn timeout_kills_the_whole_group() {
        let (dir, git) = isolated();
        let alias = |marker: &str| {
            let marker = dir.path().join(marker);
            format!("alias.late=!sleep 0.5; touch '{}'", marker.display())
        };
        // the shell below git outlives a kill of git alone and touches the marker
        let out = git
            .out(
                &["-c", &alias("killed"), "late"],
                within(Duration::from_millis(100)),
            )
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

    // turns the test below into the helper it starts, which leaves the call's group and keeps its pipes
    const ESCAPE: &str = "CAHIER_TEST_ESCAPE";
    const ESCAPE_TEST: &str = "git::tests::timeout_ends_while_an_escaped_process_holds_the_pipes";
    // the file the helper writes once it has started the copy
    const ESCAPE_STARTED: &str = "CAHIER_TEST_ESCAPE_STARTED";

    #[test]
    fn timeout_ends_while_an_escaped_process_holds_the_pipes() {
        let exe = std::env::current_exe().unwrap();
        let again = || {
            let mut cmd = Command::new(&exe);
            cmd.args([ESCAPE_TEST, "--exact", "--nocapture"]);
            cmd
        };
        match std::env::var(ESCAPE).as_deref() {
            // the copy in a group of its own, holding git's pipes after git has exited
            Ok("hold") => return thread::sleep(Duration::from_secs(5)),
            // run by git's alias, it starts the copy and returns at once, and git exits with it
            Ok("leave") => {
                // the copy has to outlive this process, which exits next and leaves it to init to reap
                #[allow(clippy::zombie_processes)]
                let _copy = again()
                    .env(ESCAPE, "hold")
                    .process_group(0)
                    .spawn()
                    .unwrap();
                fs::write(std::env::var(ESCAPE_STARTED).unwrap(), "").unwrap();
                return;
            }
            _ => {}
        }
        let (dir, git) = isolated();
        let alias = format!(
            "alias.escape=!'{}' {ESCAPE_TEST} --exact --nocapture",
            exe.display()
        );
        let started = dir.path().join("started");
        let run = Run {
            env: vec![
                (ESCAPE.to_owned(), "leave".to_owned()),
                (
                    ESCAPE_STARTED.to_owned(),
                    started.to_str().unwrap().to_owned(),
                ),
            ],
            ..within(Duration::from_millis(1500))
        };
        let start = Instant::now();
        // git is an unreaped zombie and the only member of its group when the limit passes
        let out = git.out(&["-c", &alias, "escape"], run).unwrap();
        let elapsed = start.elapsed();
        assert_eq!(out.code, -1, "{}", out.stderr);
        assert_eq!(out.stderr, "timed out after 1.5 s");
        // written only once the helper has started the copy, before the kill, and the helper exits right after
        assert!(started.exists());
        // the copy holds the pipes for 5 s
        assert!(elapsed < Duration::from_secs(4), "{elapsed:?}");
    }

    #[test]
    fn every_call_removes_repository_variables() {
        let git = Git::new(Path::new("/x"));
        let set = |cmd: &Command, key: &str| {
            cmd.get_envs()
                .find(|(name, _)| *name == OsStr::new(key))
                .map(|(_, value)| value.map(|value| value.to_str().unwrap().to_owned()))
        };
        let cmd = git.build(&["status"], &[], false);
        for key in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"] {
            assert_eq!(set(&cmd, key), Some(None), "{key}");
        }
        assert_eq!(set(&cmd, "LC_ALL"), Some(Some("C".to_owned())));
        let env = [("GIT_INDEX_FILE".to_owned(), "/x/index".to_owned())];
        let cmd = git.build(&["status"], &env, false);
        assert_eq!(
            set(&cmd, "GIT_INDEX_FILE"),
            Some(Some("/x/index".to_owned()))
        );
    }

    #[test]
    fn failure_without_stderr_names_the_code() {
        let (_dir, git) = isolated();
        let args = ["-c", "alias.fail=!exit 3", "fail"];
        let expected = "git -c alias.fail=!exit 3 fail exited with code 3";
        let err = git.ok_bytes(&args, Run::default()).unwrap_err();
        assert_eq!(format!("{err:#}"), expected);
        assert_eq!(format!("{:#}", git.ok(&args).unwrap_err()), expected);
    }

    #[test]
    fn ok_bytes_returns_output_undecoded() {
        let (_dir, git) = isolated();
        let args = ["-c", "alias.raw=!printf 'a\\377'", "raw"];
        assert_eq!(git.ok_bytes(&args, Run::default()).unwrap(), b"a\xff");
        let err = format!("{:#}", git.ok(&args).unwrap_err());
        assert!(err.contains("not UTF-8"), "{err}");
    }

    #[test]
    fn batch_disables_prompts() {
        let (_dir, git) = isolated();
        let out = git
            .batch()
            .out(&["-c", ENV, "envp"], Run::default())
            .unwrap();
        assert_eq!(out.code, 0, "{}", out.stderr);
        assert_eq!(var(&out, "GIT_TERMINAL_PROMPT").as_deref(), Some("0"));
        assert_eq!(
            var(&out, "GIT_SSH_COMMAND").as_deref(),
            Some("ssh -o BatchMode=yes -o ConnectTimeout=10")
        );
    }

    #[test]
    fn batch_keeps_configured_ssh_command() {
        let (dir, git) = isolated();
        git.ok(&["init", "-q"]).unwrap();
        git.ok(&["config", "core.sshCommand", "ssh -F /dev/null"])
            .unwrap();
        let out = git.batch().out(&["-c", ENV, "envp"], traced(&dir)).unwrap();
        assert_eq!(
            var(&out, "GIT_SSH_COMMAND").as_deref(),
            Some("ssh -F /dev/null -o BatchMode=yes -o ConnectTimeout=10")
        );
        assert!(looked_up(&dir));
    }

    #[test]
    fn batch_treats_empty_configured_ssh_command_as_unset() {
        let (_dir, git) = isolated();
        git.ok(&["init", "-q"]).unwrap();
        git.ok(&["config", "core.sshCommand", ""]).unwrap();
        let out = git
            .batch()
            .out(&["-c", ENV, "envp"], Run::default())
            .unwrap();
        assert_eq!(
            var(&out, "GIT_SSH_COMMAND").as_deref(),
            Some("ssh -o BatchMode=yes -o ConnectTimeout=10")
        );
    }

    #[test]
    fn batch_prefers_inherited_ssh_command() {
        let (dir, git) = isolated();
        git.ok(&["init", "-q"]).unwrap();
        git.ok(&["config", "core.sshCommand", "ssh -F /dev/null"])
            .unwrap();
        // the later value replaces the empty one of the isolation
        let git = git.env("GIT_SSH_COMMAND", "ssh -i /x/key");
        let out = git.batch().out(&["-c", ENV, "envp"], traced(&dir)).unwrap();
        assert_eq!(
            var(&out, "GIT_SSH_COMMAND").as_deref(),
            Some("ssh -i /x/key -o BatchMode=yes -o ConnectTimeout=10")
        );
        assert!(!looked_up(&dir));
    }

    #[test]
    fn inherited_ssh_command_order() {
        let own = |value: &str| vec![(SSH_COMMAND.to_owned(), value.to_owned())];
        let process = || Some(OsString::from("ssh -p 2222"));
        let found = |own: &[(String, String)], process| inherited_ssh(own, process).unwrap();
        assert_eq!(found(&[], process()).as_deref(), Some("ssh -p 2222"));
        assert_eq!(
            found(&own("ssh -i /x/key"), process()).as_deref(),
            Some("ssh -i /x/key")
        );
        // an empty own value replaces the process's and counts as unset
        assert_eq!(found(&own(""), process()), None);
        assert_eq!(found(&[], Some(OsString::new())), None);
        assert_eq!(found(&[], None), None);
        let bad = OsStr::from_bytes(b"ssh \xff").to_os_string();
        assert!(inherited_ssh(&[], Some(bad)).is_err());
    }

    #[test]
    fn call_timeout_overrides_batch_limit() {
        let (_dir, git) = isolated();
        let start = Instant::now();
        let out = git
            .batch()
            .out(
                &["-c", "alias.wait=!sleep 5", "wait"],
                within(Duration::from_millis(250)),
            )
            .unwrap();
        assert_eq!(out.code, -1);
        assert_eq!(out.stderr, "timed out after 0.25 s");
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn full_pipes_do_not_deadlock() {
        let (_dir, git) = isolated();
        // 4 MiB through stdin, copied to both stdout and stderr, far beyond any pipe buffer
        let input = b"0123456789abcdef\n".repeat(1 << 18);
        let run = Run {
            input: Some(input.clone()),
            ..within(Duration::from_secs(30))
        };
        let out = git
            .out(&["-c", "alias.both=!tee /dev/stderr", "both"], run)
            .unwrap();
        assert_eq!(out.code, 0);
        assert_eq!(out.stdout.len(), input.len());
        assert!(out.stdout == input);
        assert!(out.stderr.as_bytes() == input);
    }

    #[test]
    fn killed_by_signal_has_no_code() {
        let (_dir, git) = isolated();
        let out = git
            .out(&["-c", "alias.die=!kill -9 $PPID", "die"], Run::default())
            .unwrap();
        assert_eq!(out.code, -1);
        assert!(
            out.stderr.ends_with("killed by signal 9"),
            "{:?}",
            out.stderr
        );
    }

    #[test]
    fn ok_names_a_command_killed_by_signal_once() {
        let (_dir, git) = isolated();
        let err = git
            .ok(&["-c", "alias.die=!kill -9 $PPID", "die"])
            .unwrap_err();
        assert_eq!(
            format!("{err:#}"),
            "git -c alias.die=!kill -9 $PPID die: killed by signal 9"
        );
    }

    #[test]
    fn start_failure_names_the_command() {
        let dir = TempDir::new().unwrap();
        let git = Git::new(&dir.path().join("missing"));
        let err = format!(
            "{:#}",
            git.out(&["status", "--short"], Run::default()).unwrap_err()
        );
        assert!(err.contains("git status --short"), "{err}");
    }

    #[test]
    fn ok_fails_with_stderr() {
        let (_dir, git) = isolated();
        git.ok(&["init", "-q"]).unwrap();
        let err = format!(
            "{:#}",
            git.ok(&["rev-parse", "--verify", "missing"]).unwrap_err()
        );
        assert!(err.contains("git rev-parse --verify missing"), "{err}");
        assert!(err.contains("Needed a single revision"), "{err}");
    }

    #[test]
    fn call_env_overrides_removed_variables() {
        let (_dir, git) = isolated();
        let run = Run {
            env: vec![("GIT_INDEX_FILE".to_owned(), "/x/index".to_owned())],
            ..Run::default()
        };
        let out = git.out(&["-c", ENV, "envp"], run).unwrap();
        assert_eq!(var(&out, "GIT_INDEX_FILE").as_deref(), Some("/x/index"));
        assert_eq!(var(&out, "LC_ALL").as_deref(), Some("C"));
    }

    // stores `bytes` as a blob and returns its id
    fn blob(git: &Git, bytes: &[u8]) -> String {
        let run = Run {
            input: Some(bytes.to_vec()),
            ..Run::default()
        };
        let out = git
            .ok_bytes(&["hash-object", "-w", "--stdin"], run)
            .unwrap();
        String::from_utf8(out).unwrap().trim_end().to_owned()
    }

    #[test]
    fn objects_are_read_on_request() {
        let (_dir, git) = isolated();
        git.ok(&["init", "-q"]).unwrap();
        let small = blob(&git, b"one\n");
        // far beyond a pipe buffer, and without a final newline
        let large_bytes = b"0123456789abcdef".repeat(1 << 16);
        let large = blob(&git, &large_bytes);
        let mut objects = git.objects().unwrap();
        for _ in 0..2 {
            assert_eq!(
                objects.read(&small).unwrap(),
                Some(("blob".to_owned(), b"one\n".to_vec()))
            );
            assert_eq!(
                objects.read(&large).unwrap(),
                Some(("blob".to_owned(), large_bytes.clone()))
            );
        }
        assert_eq!(objects.read(&"0".repeat(40)).unwrap(), None);
        let err = format!("{:#}", objects.read("a\nb").unwrap_err());
        assert!(err.contains(r#""a\nb""#), "{err}");
        // the same reader still answers after a refused name
        assert!(objects.read(&small).unwrap().is_some());
    }

    #[test]
    fn objects_name_the_failure_of_git() {
        // no repository, so git exits at once
        let (_dir, git) = isolated();
        let mut objects = git.objects().unwrap();
        let err = format!("{:#}", objects.read(&"0".repeat(40)).unwrap_err());
        assert!(err.contains("git cat-file --batch"), "{err}");
        assert!(err.contains("not a git repository"), "{err}");
    }

    #[test]
    fn common_dir_of_a_repository() {
        let (dir, git) = isolated();
        git.ok(&["init", "-q"]).unwrap();
        assert_eq!(
            git.common_dir().unwrap().canonicalize().unwrap(),
            dir.path().join("work/.git").canonicalize().unwrap()
        );
    }
}
