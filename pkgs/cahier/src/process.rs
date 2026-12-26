//! Runs a program with its pipes drained and a limit on its time

use std::io::{self, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, ChildStdin, Command, ExitStatus};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, anyhow};
use nix::errno::Errno;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;

// longest pause between two checks for the exit of a call that has a limit
const POLL: Duration = Duration::from_millis(20);

/// Result of a call that ran, whatever its exit code
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Out {
    /// Exit code, -1 for a call over its limit or killed by a signal
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// Runs `command`, whose streams are pipes and which leads a process group, and writes `input` while it reads the rest
///
/// `name` stands for the command in errors. Past its limit the whole group is killed, see [`Limit::out`].
pub fn run(
    mut command: Command,
    name: &str,
    input: Option<Vec<u8>>,
    limit: Option<Limit>,
) -> anyhow::Result<Out> {
    let mut child = command
        .spawn()
        .with_context(|| format!("Cannot start {name}"))?;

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

    let (stdout, stderr) = match collect(&rx, pending, limit, name) {
        Ok(both) => both,
        Err(stop) => {
            stop_group(&mut child, name)?;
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
            .map_err(|_| anyhow!("A thread around {name} panicked"))?;
    }
    let status = match limit {
        None => child
            .wait()
            .with_context(|| format!("Cannot wait for {name}"))?,
        Some(limit) => match wait_until(&mut child, limit, name)? {
            Some(status) => status,
            None => {
                stop_group(&mut child, name)?;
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

/// When a call has to end, and how long it was given
#[derive(Debug, Clone, Copy)]
pub struct Limit {
    at: Instant,
    length: Duration,
}

impl Limit {
    /// The limit `length` from now, `None` for one past what an instant can hold
    pub fn new(length: Duration) -> Option<Limit> {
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

// why a call ends before the process is reaped
enum Stop {
    Timeout(Limit),
    Failed(anyhow::Error),
}

// standard output and standard error once both pipes are closed and the input is written
fn collect(
    rx: &Receiver<Piece>,
    mut pending: usize,
    limit: Option<Limit>,
    name: &str,
) -> Result<(Vec<u8>, Vec<u8>), Stop> {
    let lost = || Stop::Failed(anyhow!("A pipe of {name} closed without a result"));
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
            Stop::Failed(anyhow!(err).context(format!("Cannot {what} {name}")))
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

// the exit status, `None` when the limit passes first, polled because the process has to stay unreaped until then
fn wait_until(child: &mut Child, limit: Limit, name: &str) -> anyhow::Result<Option<ExitStatus>> {
    let mut pause = Duration::from_millis(1);
    loop {
        if let Some(status) = child
            .try_wait()
            .with_context(|| format!("Cannot wait for {name}"))?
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

// kills every process of the call's group and reaps the child on every path where it can be killed
fn stop_group(child: &mut Child, name: &str) -> anyhow::Result<()> {
    if let Err(err) = signal_group(child) {
        // the child may still run, so the error returns once it is reaped, unless the kill or the wait fails
        child
            .kill()
            .with_context(|| format!("Cannot kill {name} after {err:#}"))?;
        child
            .wait()
            .with_context(|| format!("Cannot wait for {name} after {err:#}"))?;
        return Err(err).with_context(|| format!("Cannot stop {name}"));
    }
    reap(child, name)
}

// sends SIGKILL to the group the child leads
fn signal_group(child: &mut Child) -> anyhow::Result<()> {
    // the child is not reaped yet, which keeps its id naming the group and no other process
    let pid = i32::try_from(child.id()).context("Process id out of range")?;
    match killpg(Pid::from_raw(pid), Signal::SIGKILL) {
        // every member has exited already
        Ok(()) | Err(Errno::ESRCH) => Ok(()),
        // darwin answers EPERM for a group whose only member left is the child, exited and unreaped
        Err(Errno::EPERM) if child.try_wait()?.is_some() => Ok(()),
        Err(err) => Err(err.into()),
    }
}

fn reap(child: &mut Child, name: &str) -> anyhow::Result<()> {
    child
        .wait()
        .with_context(|| format!("Cannot wait for {name}"))?;
    Ok(())
}

fn feed(mut stdin: ChildStdin, input: &[u8]) -> io::Result<()> {
    match stdin.write_all(input) {
        // the child may exit before it reads everything, and its exit code says why
        Err(err) if err.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        done => done,
    }
}

/// Everything `pipe` gives until it closes
pub fn drain(mut pipe: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    pipe.read_to_end(&mut bytes)?;
    Ok(bytes)
}
