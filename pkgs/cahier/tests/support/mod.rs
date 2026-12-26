//! Temporary repositories, remotes and signing keys for the integration tests
//!
//! Every process started here gets only `PATH`, `TMPDIR`, `GIT_CONFIG_GLOBAL=/dev/null`,
//! `GIT_CONFIG_NOSYSTEM=1` and its repository's own `HOME`, `XDG_CONFIG_HOME` and `XDG_CACHE_HOME`.
//! The user's git configuration, ssh agent and `CAHIER_*` variables therefore never reach a test. The
//! checkout sits at `$HOME/Projects/cahier`, the root that `cahier` resolves when given no other.

// each test binary uses a different part of this module
#![allow(dead_code)]

pub mod out;

use std::env;
use std::ffi::OsStr;
use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{LazyLock, mpsc};
use std::thread;
use std::time::Duration;

use cahier::git::Git;
use chrono::Timelike;
use tempfile::TempDir;

pub const NAME: &str = "Test Author";
pub const EMAIL: &str = "test@example.com";

// a time zone where the test starts around noon, so that no test runs across midnight, and its date
static TZ: LazyLock<(String, String)> = LazyLock::new(|| {
    let now = chrono::Utc::now();
    let ahead = 12 - i64::from(now.hour());
    let there = now + chrono::TimeDelta::hours(ahead);
    // the sign is reversed in this syntax
    (
        format!("TST{:+}", -ahead),
        there.format("%Y-%m-%d").to_string(),
    )
});

/// The local date in every process started here
pub fn today() -> String {
    TZ.1.clone()
}

/// A wiki checkout with its own home, cache, configuration directory and signing key
pub struct TestRepo {
    // removed on drop, with everything below it
    dir: TempDir,
    root: PathBuf,
}

/// A bare repository the clones of [`Remote::with_clones`] push to and fetch from
pub struct Remote {
    dir: TempDir,
    path: PathBuf,
}

impl TestRepo {
    /// A new repository on `master` holding the fixture `cahier.toml`, uncommitted
    pub fn new() -> TestRepo {
        let repo = TestRepo::bare();
        repo.run(
            repo.command("git")
                .args(["init", "-q", "-b", "master"])
                .arg(&repo.root),
        );
        repo.configure();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki/cahier.toml");
        fs::copy(fixture, repo.root.join("cahier.toml")).unwrap();
        repo
    }

    /// A new repository like [`TestRepo::new`] holding the markdown files of the fixture wiki, uncommitted
    pub fn fixture() -> TestRepo {
        let repo = TestRepo::new();
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wiki");
        copy_markdown(&base, &base, repo.path());
        repo
    }

    /// A clone of `remote`, with its own home and key
    pub fn clone_of(remote: &Remote) -> TestRepo {
        let repo = TestRepo::bare();
        repo.run(
            repo.command("git")
                .args(["clone", "-q"])
                .arg(&remote.path)
                .arg(&repo.root),
        );
        repo.configure();
        repo
    }

    // the directories and the key, without the checkout
    fn bare() -> TestRepo {
        let dir = TempDir::new().unwrap();
        let root = dir.path().join("home/Projects/cahier");
        for sub in ["home", "cache", "config", "key"] {
            fs::create_dir(dir.path().join(sub)).unwrap();
        }
        let repo = TestRepo { dir, root };
        let key = repo.key();
        repo.run(
            repo.command("ssh-keygen")
                .args(["-q", "-t", "ed25519", "-N", "", "-C", EMAIL, "-f"])
                .arg(key),
        );
        repo
    }

    fn configure(&self) {
        let key = self.key();
        let key = key.to_str().unwrap();
        for (name, value) in [
            ("user.name", NAME),
            ("user.email", EMAIL),
            ("gpg.format", "ssh"),
            ("user.signingkey", key),
            ("commit.gpgsign", "true"),
        ] {
            self.git(&["config", name, value]);
        }
    }

    fn key(&self) -> PathBuf {
        self.dir.path().join("key/id_ed25519")
    }

    /// The root of the checkout
    pub fn path(&self) -> &Path {
        &self.root
    }

    /// Writes `text` to `path` below the root, creating its directories
    pub fn write(&self, path: &str, text: &str) {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Runs git in the root and returns its standard output, panicking on a nonzero exit
    pub fn git(&self, args: &[&str]) -> String {
        let out = self.run(self.command("git").args(args));
        String::from_utf8(out.stdout).unwrap()
    }

    /// Stages everything, commits it signed and returns the new commit id
    pub fn commit_all(&self, msg: &str) -> String {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", msg]);
        self.git(&["rev-parse", "HEAD"]).trim_end().to_owned()
    }

    /// Runs the built binary in the root, whatever its exit code
    pub fn cahier(&self, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_cahier"))
            .args(args)
            .output()
            .unwrap()
    }

    /// Runs the built binary in `dir`, whatever its exit code
    pub fn cahier_in(&self, dir: &Path, args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_cahier"))
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap()
    }

    /// Runs the built binary in the root with the variables of `env` added, whatever its exit code
    pub fn cahier_env(&self, env: &[(&str, &str)], args: &[&str]) -> Output {
        self.command(env!("CARGO_BIN_EXE_cahier"))
            .envs(env.iter().copied())
            .args(args)
            .output()
            .unwrap()
    }

    /// Starts the built binary in the root with its output captured
    pub fn start(&self, args: &[&str]) -> Child {
        self.start_env(&[], args)
    }

    /// Starts the built binary like [`TestRepo::start`] with the variables of `env` added
    pub fn start_env(&self, env: &[(&str, &str)], args: &[&str]) -> Child {
        self.command(env!("CARGO_BIN_EXE_cahier"))
            .envs(env.iter().copied())
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    }

    /// A `PATH` whose `git` runs the shell commands `body` and then, unless they exit, git itself as `"$REAL" "$@"`
    ///
    /// The commands see the test's own `PATH`, so a `git` among them is git itself.
    pub fn shim(&self, body: &str) -> String {
        let path = env::var("PATH").unwrap();
        let real = env::split_paths(&path)
            .map(|dir| dir.join("git"))
            .find(|git| git.is_file())
            .unwrap();
        let script = self.script(
            "shim/git",
            &format!(
                "REAL='{}'\nexport PATH='{path}'\n{body}\nexec \"$REAL\" \"$@\"",
                real.display()
            ),
        );
        format!("{}:{path}", script.parent().unwrap().display())
    }

    /// Makes a named pipe at `path` below the git directory, for [`TestRepo::reached`]
    pub fn fifo(&self, path: &str) {
        self.run(
            self.command("mkfifo")
                .arg(self.root.join(".git").join(path)),
        );
    }

    /// Waits until a script reads the named pipe at `path` below the git directory, which holds it until the drop of
    /// the result
    pub fn reached(&self, path: &str) -> File {
        let path = self.root.join(".git").join(path);
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            // blocks until the other end is open
            let _ = tx.send(File::options().write(true).open(path));
        });
        rx.recv_timeout(Duration::from_secs(30))
            .expect("no script reached the pipe")
            .unwrap()
    }

    /// Writes an executable shell script holding `body` to `path` below the git directory and returns its path
    pub fn script(&self, path: &str, body: &str) -> PathBuf {
        let path = self.root.join(".git").join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// Runs the program at `path` like [`TestRepo::cahier_env`]
    pub fn exec(&self, path: &Path, env: &[(&str, &str)]) -> Output {
        self.command(path)
            .envs(env.iter().copied())
            .output()
            .unwrap()
    }

    /// Reads `path` below the root
    pub fn read(&self, path: &str) -> String {
        fs::read_to_string(self.root.join(path)).unwrap()
    }

    /// The crate's own runner in the root, with git's configuration isolated like the processes started here
    ///
    /// It inherits the rest of the test's environment, which may hold `GIT_AUTHOR_*` and the like, and
    /// commits therefore go through [`TestRepo::git`]. An empty `GIT_SSH_COMMAND` hides the test's own,
    /// which batch mode would otherwise take as its ssh command.
    pub fn runner(&self) -> Git {
        let path = |sub: &str| self.dir.path().join(sub).to_str().unwrap().to_owned();
        Git::new(&self.root)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", &path("home"))
            .env("XDG_CONFIG_HOME", &path("config"))
            .env("XDG_CACHE_HOME", &path("cache"))
            .env("GIT_SSH_COMMAND", "")
    }

    /// A process in the root with the isolated environment
    pub fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_clear();
        for kept in ["PATH", "TMPDIR"] {
            if let Some(value) = env::var_os(kept) {
                cmd.env(kept, value);
            }
        }
        let base = self.dir.path();
        cmd.env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", base.join("home"))
            .env("XDG_CONFIG_HOME", base.join("config"))
            .env("XDG_CACHE_HOME", base.join("cache"))
            .env("TZ", &TZ.0);
        if self.root.is_dir() {
            cmd.current_dir(&self.root);
        }
        cmd
    }

    fn run(&self, cmd: &mut Command) -> Output {
        let out = cmd.output().unwrap();
        assert!(
            out.status.success(),
            "{cmd:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }
}

/// Copies the markdown files of the wiki `name` below `tests/fixtures` into `repo`
pub fn copy_fixture(name: &str, repo: &TestRepo) {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    copy_markdown(&base, &base, repo.path());
}

// copies the markdown files below `dir` to the same paths below `to`, taken relative to `base`
fn copy_markdown(base: &Path, dir: &Path, to: &Path) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            copy_markdown(base, &path, to);
        } else if path.extension().is_some_and(|ext| ext == "md") {
            let target = to.join(path.strip_prefix(base).unwrap());
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::copy(&path, target).unwrap();
        }
    }
}

impl Remote {
    /// A bare remote holding one commit of the fixture `cahier.toml` on `master`, and `n` clones of it
    pub fn with_clones(n: usize) -> (Remote, Vec<TestRepo>) {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("remote.git");
        let seed = TestRepo::new();
        let bare = path.to_str().unwrap();
        seed.git(&["init", "-q", "--bare", "-b", "master", bare]);
        seed.commit_all("cahier: add the configuration");
        seed.git(&["push", "-q", bare, "master"]);
        let remote = Remote { dir, path };
        let clones = (0..n).map(|_| TestRepo::clone_of(&remote)).collect();
        (remote, clones)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}
