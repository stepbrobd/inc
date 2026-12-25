//! `commit` in temporary repositories that hold the fixture wiki

mod support;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::thread;
use std::time::{Duration, SystemTime};

use cahier::lock::RepoLock;
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::Value;
use support::{TestRepo, today};

const TEST: &str = "projects/alpha/commit_test.md";
const OTHER: &str = "projects/alpha/commit_other.md";
const NOTES: &str = "global/notes.md";
const AGENT: [&str; 4] = ["--harness", "Example Editor", "--model", "model-1"];
const SUBJECT: &str = "projects/alpha: record a test";

// a repository whose HEAD holds the fixture wiki
fn wiki() -> TestRepo {
    let repo = TestRepo::fixture();
    repo.commit_all("treewide: add the fixture");
    repo
}

// an entry in the canonical format with `text` as its body
fn entry(path: &str, day: &str, text: &str) -> String {
    let project = match path.split('/').collect::<Vec<_>>()[..] {
        ["projects", project, ..] => project,
        _ => "null",
    };
    format!(
        "---\ntitle: A test entry\nkind: fact\nproject: {project}\ntags: [test]\nauthors:\n  - vendor/model-1\ncreated: {day}\nupdated: {day}\nstatus: active\n---\n\n{text}\n"
    )
}

fn add(repo: &TestRepo, path: &str) {
    repo.write(path, &entry(path, &today(), "The test writes this line."));
}

// an entry whose paragraph the formatter joins, and the text it gets
fn add_wrapped(repo: &TestRepo, path: &str) -> String {
    repo.write(path, &entry(path, &today(), "The test writes\nthis line."));
    entry(path, &today(), "The test writes this line.")
}

fn args<'a>(subject: &'a str, rest: &[&'a str]) -> Vec<&'a str> {
    [&["commit", "-m", subject], &AGENT[..], rest].concat()
}

fn commit(repo: &TestRepo, subject: &str, rest: &[&str]) -> Output {
    let held = lock_file(repo).exists();
    let out = repo.cahier(&args(subject, rest));
    if !held {
        nothing_left(repo);
    }
    out
}

fn lock_file(repo: &TestRepo) -> PathBuf {
    repo.path().join(".git/index.lock")
}

// neither the lock of the index nor a scratch directory outlives a run that was not killed
#[track_caller]
fn nothing_left(repo: &TestRepo) {
    let left: Vec<String> = fs::read_dir(repo.path().join(".git"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name == "index.lock" || name.starts_with("cahier-commit"))
        .collect();
    assert_eq!(left, [""; 0]);
}

// runs `commit` with `shim` in front of git, see `TestRepo::shim`
fn commit_with(repo: &TestRepo, shim: &str, rest: &[&str]) -> Output {
    let path = repo.shim(shim);
    let out = repo.cahier_env(&[("PATH", &path)], &args(SUBJECT, rest));
    nothing_left(repo);
    out
}

// both streams, since a test looks for a fragment in either
fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[track_caller]
fn expect(out: &Output, code: i32, fragment: &str) -> String {
    let text = text(out);
    assert_eq!(out.status.code(), Some(code), "{text}");
    assert!(text.contains(fragment), "no {fragment:?} in {text}");
    text
}

fn head(repo: &TestRepo) -> String {
    repo.git(&["rev-parse", "HEAD"]).trim_end().to_owned()
}

fn committed_files(repo: &TestRepo) -> Vec<String> {
    let out = repo.git(&[
        "diff-tree",
        "-r",
        "-z",
        "--no-renames",
        "--no-commit-id",
        "--name-only",
        "HEAD",
    ]);
    out.split_terminator('\0').map(str::to_owned).collect()
}

fn status(repo: &TestRepo) -> String {
    repo.git(&["-c", "core.quotePath=false", "status", "--porcelain"])
}

fn index(repo: &TestRepo) -> String {
    repo.git(&["ls-files", "-s"])
}

// runs `body` in place of the first step of every signature, then signs
fn before_signing(repo: &TestRepo, body: &str) {
    let script = repo.script("test-signer", &format!("{body}\nexec ssh-keygen \"$@\""));
    repo.git(&["config", "gpg.ssh.program", script.to_str().unwrap()]);
}

const RIVAL: &str =
    "git update-ref HEAD \"$(git commit-tree 'HEAD^{tree}' -p HEAD -m 'global: rival')\"";

// `body` run once, on the first call of the script
fn once(body: &str) -> String {
    format!("if [ ! -e .git/ran ]; then : > .git/ran\n{body}\nfi")
}

#[test]
fn usage_without_harness() {
    let repo = wiki();
    add(&repo, TEST);
    expect(
        &repo.cahier(&["commit", "-m", SUBJECT, TEST]),
        2,
        "pass --harness",
    );
    // an empty variable is an absent one
    let empty = [("CAHIER_HARNESS", ""), ("CAHIER_MODEL", "model-1")];
    let out = repo.cahier_env(&empty, &["commit", "-m", SUBJECT, TEST]);
    expect(&out, 2, "pass --harness");
}

#[test]
fn usage_without_paths() {
    expect(&commit(&wiki(), SUBJECT, &[]), 2, "name at least one path");
}

#[test]
fn harness_and_model_from_the_environment() {
    let repo = wiki();
    add(&repo, TEST);
    let env = [("CAHIER_HARNESS", "ee"), ("CAHIER_MODEL", "vendor/model-1")];
    let out = repo.cahier_env(&env, &["commit", "-n", "-m", SUBJECT, TEST]);
    expect(&out, 0, "Assisted-by: Example Editor (model-1)");
    // --manual wins over both variables, and the entry that names a model is then refused
    let out = repo.cahier_env(&env, &["commit", "-n", "--manual", "-m", SUBJECT, TEST]);
    expect(&out, 1, "needs --harness");
    let own = repo.read(TEST).replace("vendor/model-1", "Test Author");
    repo.write(TEST, &own);
    let out = repo.cahier_env(&env, &["commit", "--manual", "-m", SUBJECT, TEST]);
    expect(&out, 0, "committed");
    assert_eq!(repo.git(&["log", "-1", "--format=%B"]).trim_end(), SUBJECT);
}

#[test]
fn dry_run_new_untracked_entry() {
    let repo = wiki();
    add_wrapped(&repo, TEST);
    let (before, written, staged) = (head(&repo), repo.read(TEST), index(&repo));
    let out = expect(
        &commit(&repo, SUBJECT, &["--dry-run", TEST]),
        0,
        "would commit",
    );
    assert!(out.contains(&format!("reformatted: {TEST}")), "{out}");
    assert_eq!(head(&repo), before);
    assert_eq!(repo.read(TEST), written);
    assert_eq!(index(&repo), staged);
}

#[test]
fn capital_in_subject() {
    let repo = wiki();
    add(&repo, TEST);
    expect(
        &commit(&repo, "projects/alpha: record a Test", &[TEST]),
        1,
        "lowercase",
    );
}

#[test]
fn scope_not_covering_file() {
    let repo = wiki();
    add(&repo, TEST);
    let out = commit(&repo, "projects/beta: record a test", &[TEST]);
    let out = expect(&out, 1, "no scope covers");
    assert!(
        out.contains("scope projects/beta names nothing the commit changes"),
        "{out}"
    );
}

#[test]
fn body_refused() {
    let repo = wiki();
    add(&repo, TEST);
    expect(
        &commit(&repo, "projects/alpha: record a test\n\nmore", &[TEST]),
        1,
        "no body",
    );
}

#[test]
fn unknown_harness() {
    let repo = wiki();
    add(&repo, TEST);
    let out = repo.cahier(&[
        "commit",
        "-m",
        SUBJECT,
        "--harness",
        "vim",
        "--model",
        "model-1",
        TEST,
    ]);
    expect(&out, 1, "unknown harness");
}

#[test]
fn harness_alias_normalized() {
    let repo = wiki();
    add(&repo, TEST);
    let out = repo.cahier(&[
        "commit",
        "-n",
        "-m",
        SUBJECT,
        "--harness",
        "ee",
        "--model",
        "vendor/model-1",
        TEST,
    ]);
    let out = expect(&out, 0, "Assisted-by: Example Editor (model-1)");
    assert!(
        out.contains("fixed: harness ee reads Example Editor"),
        "{out}"
    );
    assert!(
        out.contains("fixed: model vendor/model-1 reads model-1"),
        "{out}"
    );
}

#[test]
fn sibling_scopes_grouped() {
    let repo = wiki();
    let beta = "projects/beta/commit_test.md";
    add(&repo, TEST);
    add(&repo, beta);
    let subject = "projects/beta,projects/alpha: record a test.";
    let out = expect(
        &commit(&repo, subject, &[TEST, beta]),
        0,
        "projects/{alpha,beta}: record a test",
    );
    assert!(
        out.contains("fixed: subject ends with punctuation"),
        "{out}"
    );
    assert_eq!(
        repo.git(&["log", "-1", "--format=%B"]).trim_end(),
        "projects/{alpha,beta}: record a test\n\nAssisted-by: Example Editor (model-1)"
    );
}

#[test]
fn manual_adding_llm_author() {
    let repo = wiki();
    add(&repo, TEST);
    expect(
        &repo.cahier(&["commit", "--manual", "-m", SUBJECT, TEST]),
        1,
        "needs --harness",
    );
}

#[test]
fn link_to_file_left_out() {
    let repo = wiki();
    let link = entry(TEST, &today(), "See [the other entry](commit_other.md).");
    repo.write(TEST, &link);
    add(&repo, OTHER);
    expect(&commit(&repo, SUBJECT, &[TEST]), 1, "broken link");
    expect(&commit(&repo, SUBJECT, &[TEST, OTHER]), 0, "committed");
}

#[test]
fn directory_names_changed_files() {
    let repo = wiki();
    add(&repo, TEST);
    add(&repo, OTHER);
    // staged and equal to the index, so only a comparison with HEAD finds it
    repo.git(&["add", OTHER]);
    let out = commit(&repo, SUBJECT, &["projects/alpha"]);
    expect(&out, 0, &format!("files: {OTHER} {TEST}"));
    assert_eq!(committed_files(&repo), [OTHER, TEST]);
    assert_eq!(status(&repo), "");
    expect(
        &commit(&repo, SUBJECT, &["projects/alpha"]),
        1,
        "projects/alpha has no changed files",
    );
}

#[test]
fn a_directory_skips_ignored_files_and_other_repositories() {
    let repo = wiki();
    repo.write(".gitignore", "*.log\n");
    repo.git(&["add", ".gitignore"]);
    repo.git(&["commit", "-q", "-m", "gitignore: add logs"]);
    repo.write("projects/alpha/run.log", "ignored\n");
    let nested = repo.path().join("projects/alpha/nested");
    repo.git(&["init", "-q", nested.to_str().unwrap()]);
    repo.write("projects/alpha/nested/file.txt", "in another repository\n");
    add(&repo, TEST);
    let out = commit(&repo, SUBJECT, &["projects/alpha"]);
    expect(
        &out,
        0,
        "projects/alpha/nested/ is a repository of its own, left out",
    );
    assert_eq!(committed_files(&repo), [TEST]);
}

#[test]
fn commit_beside_staged_file() {
    let repo = wiki();
    let staged = "projects/beta/draft.md";
    add(&repo, TEST);
    add(&repo, staged);
    repo.git(&["add", staged]);
    // a second version on top of the staged one, an unstaged edit, a staged deletion and an untracked file
    repo.write(staged, "a later draft\n");
    repo.write(NOTES, "an edit\n");
    repo.git(&["rm", "-q", "projects/beta/readme.md"]);
    repo.write("scratch.txt", "untracked\n");
    let others: Vec<String> = index(&repo).lines().map(str::to_owned).collect();
    expect(&commit(&repo, SUBJECT, &[TEST]), 0, "committed");
    assert_eq!(committed_files(&repo), [TEST]);
    let now = index(&repo);
    let now: Vec<&str> = now.lines().filter(|line| !line.ends_with(TEST)).collect();
    assert_eq!(now, others);
    assert_eq!(
        status(&repo),
        format!(" M {NOTES}\nAM {staged}\nD  projects/beta/readme.md\n?? scratch.txt\n")
    );
    assert_eq!(repo.read(staged), "a later draft\n");
}

#[test]
fn prose_and_bookkeeping_warnings() {
    let repo = wiki();
    let path = "global/commit_test.md";
    let line = "The test adds a sentence; it runs for ten minutes.";
    let text = entry(path, "2026-01-01", line).replace("vendor/model-1", "Test Author");
    repo.write(path, &text);
    let out = expect(
        &commit(&repo, "global: add a sentence", &["-n", path]),
        0,
        "semicolon",
    );
    for part in [
        "spelled duration \"ten minutes\"",
        "updated is 2026-01-01",
        "authors does not list model-1",
    ] {
        assert!(out.contains(part), "no {part:?} in {out}");
    }
}

#[test]
fn moved_text_is_no_new_prose() {
    let repo = wiki();
    repo.write(
        TEST,
        &entry(TEST, &today(), "An old line; with a semicolon."),
    );
    repo.commit_all("projects/alpha: add an old line");
    let moved = entry(OTHER, &today(), "An old line; with a semicolon.");
    repo.write(OTHER, &moved);
    let out = expect(&commit(&repo, SUBJECT, &["-n", OTHER]), 0, "would commit");
    assert!(!out.contains("semicolon in"), "{out}");
    assert!(!out.contains("warning"), "{out}");
}

#[test]
fn strict_turns_warnings_into_errors() {
    let repo = wiki();
    repo.write(TEST, &entry(TEST, &today(), "One part; another."));
    let before = head(&repo);
    let out = expect(&commit(&repo, SUBJECT, &["--strict", TEST]), 1, "strict:");
    assert!(!out.contains("warning:"), "{out}");
    assert_eq!(head(&repo), before);
}

#[test]
fn refused_formatting_warns_even_under_strict() {
    let repo = wiki();
    let quote = "> - item\n>\n>   > quoted";
    repo.write(TEST, &entry(TEST, &today(), quote));
    repo.commit_all("projects/alpha: add a quote");
    let nested = entry(
        TEST,
        &today(),
        &format!("{quote}\n\nThe test writes this line."),
    );
    repo.write(TEST, &nested);
    let warning =
        format!("warning: {TEST}: left as written, formatting would change its structure");
    expect(&commit(&repo, SUBJECT, &["--strict", TEST]), 0, &warning);
    assert_eq!(repo.git(&["show", &format!("HEAD:{TEST}")]), nested);
    assert_eq!(repo.read(TEST), nested);
}

#[test]
fn prose_warnings_skip_fenced_code() {
    let repo = wiki();
    let body = "Prose.\n\n````text\n```\na; b\n```\nc; d\n````";
    repo.write(TEST, &entry(TEST, &today(), body));
    let out = expect(&commit(&repo, SUBJECT, &["-n", TEST]), 0, "would commit");
    assert!(!out.contains("semicolon"), "{out}");
}

#[test]
fn unchanged_path() {
    let repo = wiki();
    let out = expect(
        &commit(&repo, "global: nothing", &[NOTES]),
        1,
        "nothing to commit",
    );
    assert!(
        out.contains("global/notes.md is unchanged from HEAD"),
        "{out}"
    );
}

#[test]
fn bad_paths_are_usage_errors() {
    let repo = wiki();
    for (path, message) in [
        (
            "projects/missing.md",
            "projects/missing.md does not exist and HEAD does not have it",
        ),
        ("../outside.md", "../outside.md is outside the root"),
        (".git/config", "git lists no file .git/config"),
    ] {
        expect(&commit(&repo, SUBJECT, &[path]), 2, message);
    }
}

#[test]
fn index_md_named() {
    let repo = wiki();
    repo.write("index.md", "# Index\n");
    add(&repo, TEST);
    let message = "index.md is generated and not tracked";
    expect(&commit(&repo, SUBJECT, &["index.md", TEST]), 1, message);
    // a directory that holds it leaves it out
    expect(&commit(&repo, SUBJECT, &["."]), 0, message);
    assert_eq!(committed_files(&repo), [TEST]);
}

#[test]
fn index_md_removal_when_tracked() {
    let repo = wiki();
    repo.write("index.md", "# Index\n");
    repo.commit_all("index: add the table");
    expect(
        &commit(&repo, "index: untrack the table", &["index.md"]),
        1,
        "index.md is generated and not tracked",
    );
    fs::remove_file(repo.path().join("index.md")).unwrap();
    expect(
        &commit(&repo, "index: untrack the table", &["index.md"]),
        0,
        "committed",
    );
    assert_eq!(committed_files(&repo), ["index.md"]);
    assert_eq!(repo.git(&["ls-tree", "HEAD", "index.md"]), "");
    assert_eq!(status(&repo), "");
}

#[test]
fn racing_commits_both_land() {
    let repo = wiki();
    let base = head(&repo);
    add_wrapped(&repo, TEST);
    add_wrapped(&repo, OTHER);
    // both signers wait for each other once, so both candidates stand on the same HEAD
    before_signing(
        &repo,
        ": > .git/signer-$$\nn=0\nwhile [ \"$(ls .git | grep -c '^signer-')\" -lt 2 ] && [ $n -lt 200 ]; do sleep 0.05; n=$((n+1)); done",
    );
    let one = repo.start(&args("projects/alpha: record test a", &[TEST]));
    let two = repo.start(&args("projects/alpha: record test b", &[OTHER]));
    for child in [one, two] {
        expect(&child.wait_with_output().unwrap(), 0, "committed");
    }
    let range = format!("{base}..HEAD");
    assert_eq!(repo.git(&["rev-list", "--count", &range]).trim_end(), "2");
    // a third signature shows that one candidate was built again
    let signed = fs::read_dir(repo.path().join(".git"))
        .unwrap()
        .filter(|entry| {
            let name = entry.as_ref().unwrap().file_name();
            name.to_str().unwrap().starts_with("signer-")
        })
        .count();
    assert_eq!(signed, 3);
    assert_eq!(status(&repo), "");
}

// each round of six candidates on one HEAD lets a single one land, so some lose three times
#[test]
fn many_commits_at_once_all_land() {
    let repo = wiki();
    let base = head(&repo);
    let paths: Vec<String> = (0..6)
        .map(|i| format!("projects/alpha/commit_{i}.md"))
        .collect();
    for path in &paths {
        add(&repo, path);
    }
    // the signers of a round, 6, 5 and then 4 of them, wait for each other
    before_signing(
        &repo,
        "count() { ls .git | grep -c '^signer-'; }
: > .git/signer-$$\nn=0
for all in 6 11 15; do [ \"$(count)\" -gt $all ] || break; done
while [ \"$(count)\" -lt $all ] && [ $n -lt 200 ]; do sleep 0.05; n=$((n+1)); done",
    );
    let children: Vec<_> = paths
        .iter()
        .map(|path| repo.start(&args(SUBJECT, &[path])))
        .collect();
    for child in children {
        expect(&child.wait_with_output().unwrap(), 0, "committed");
    }
    let range = format!("{base}..HEAD");
    assert_eq!(repo.git(&["rev-list", "--count", &range]).trim_end(), "6");
    assert_eq!(status(&repo), "");
}

#[test]
fn moved_head_is_built_on() {
    let repo = wiki();
    add(&repo, TEST);
    before_signing(&repo, &once(RIVAL));
    expect(&commit(&repo, SUBJECT, &[TEST]), 0, "committed");
    assert_eq!(
        repo.git(&["log", "-2", "--format=%s"]),
        format!("{SUBJECT}\nglobal: rival\n")
    );
    assert_eq!(status(&repo), "");
}

#[test]
fn a_rebuild_reads_the_named_files_again() {
    let repo = wiki();
    let newer = entry(TEST, &today(), "Another session wrote this.");
    add(&repo, TEST);
    add(&repo, OTHER);
    fs::write(repo.path().join(".git/newer.md"), &newer).unwrap();
    // another session edits and commits the same file while this commit is signed
    before_signing(
        &repo,
        &once(&format!(
            "cp .git/newer.md {TEST}\ngit add {TEST}\ngit -c commit.gpgsign=false commit -q -m 'projects/alpha: rival' -- {TEST}"
        )),
    );
    expect(&commit(&repo, SUBJECT, &[TEST, OTHER]), 0, "committed");
    assert_eq!(repo.git(&["show", &format!("HEAD:{TEST}")]), newer);
    assert_eq!(committed_files(&repo), [OTHER]);
}

#[test]
fn a_branch_that_keeps_moving_is_contention() {
    let repo = wiki();
    add_wrapped(&repo, TEST);
    let (written, staged) = (repo.read(TEST), index(&repo));
    before_signing(&repo, &format!("echo x >> .git/runs\n{RIVAL}"));
    expect(&commit(&repo, SUBJECT, &[TEST]), 3, "moved 4 times");
    assert_eq!(repo.read(".git/runs").lines().count(), 4);
    assert_eq!(repo.read(TEST), written);
    assert_eq!(index(&repo), staged);
}

#[test]
fn commit_is_signed() {
    let repo = wiki();
    add(&repo, TEST);
    expect(&commit(&repo, SUBJECT, &[TEST]), 0, "committed");
    let commit = repo.git(&["cat-file", "commit", "HEAD"]);
    assert!(commit.contains("\ngpgsig "), "{commit}");
}

#[test]
fn a_failed_signature_commits_nothing() {
    let repo = wiki();
    add(&repo, TEST);
    repo.git(&["config", "user.signingkey", "/nonexistent/key"]);
    let before = head(&repo);
    expect(&commit(&repo, SUBJECT, &[TEST]), 1, "git commit-tree: ");
    assert_eq!(head(&repo), before);
    assert_eq!(status(&repo), format!("?? {TEST}\n"));
}

#[test]
fn a_killed_git_call_names_its_command() {
    let repo = wiki();
    add(&repo, TEST);
    // the signer's parent is git commit-tree
    before_signing(&repo, "kill -9 $PPID; exit 1");
    expect(
        &commit(&repo, SUBJECT, &[TEST]),
        1,
        "git commit-tree: killed by signal 9",
    );
}

#[test]
fn a_switched_branch_is_left_alone() {
    let repo = wiki();
    add(&repo, TEST);
    before_signing(&repo, "git checkout -q -b side");
    let before = head(&repo);
    expect(
        &commit(&repo, SUBJECT, &[TEST]),
        1,
        "another branch was checked out",
    );
    assert_eq!(repo.git(&["rev-parse", "master"]).trim_end(), before);
    assert_eq!(head(&repo), before);
    assert_eq!(status(&repo), format!("?? {TEST}\n"));
}

#[test]
fn another_identity_is_refused() {
    let repo = wiki();
    add(&repo, TEST);
    repo.git(&["config", "user.email", "other@example.com"]);
    let message = "git identity is Test Author <other@example.com>";
    expect(&commit(&repo, SUBJECT, &[TEST]), 1, message);
    repo.git(&["config", "user.email", "test@example.com"]);
    let env = [("GIT_AUTHOR_EMAIL", "other@example.com")];
    let out = repo.cahier_env(&env, &args(SUBJECT, &[TEST]));
    expect(&out, 1, message);
}

#[test]
fn reformatted_file_copied_back() {
    let repo = wiki();
    let joined = add_wrapped(&repo, TEST);
    let path = repo.path().join(TEST);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    expect(
        &commit(&repo, SUBJECT, &[TEST]),
        0,
        &format!("reformatted: {TEST}"),
    );
    assert_eq!(repo.read(TEST), joined);
    assert_eq!(repo.git(&["show", &format!("HEAD:{TEST}")]), joined);
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(status(&repo), "");
}

#[test]
fn copy_back_keeps_newer_content() {
    let repo = wiki();
    let joined = add_wrapped(&repo, TEST);
    before_signing(&repo, &format!("printf 'newer\\n' > {TEST}"));
    expect(
        &commit(&repo, SUBJECT, &[TEST]),
        0,
        &format!("warning: {TEST} changed while the commit was made"),
    );
    assert_eq!(repo.read(TEST), "newer\n");
    assert_eq!(repo.git(&["show", &format!("HEAD:{TEST}")]), joined);
    assert_eq!(status(&repo), format!(" M {TEST}\n"));
}

#[test]
fn waits_for_the_lock() {
    let repo = wiki();
    add(&repo, TEST);
    let before = head(&repo);
    repo.fifo("asked");
    // the last call before the lock is taken reports, and each later one is recorded
    let path = repo.shim(
        "[ -e .git/asked-once ] && echo \"$*\" >> .git/later\ncase \"$*\" in *--git-common-dir) : > .git/asked-once; read _ < .git/asked;; esac",
    );
    let lock = RepoLock::acquire(&repo.path().join(".git"), Duration::ZERO).unwrap();
    let mut child = repo.start_env(&[("PATH", &path)], &args(SUBJECT, &[TEST]));
    drop(repo.reached("asked"));
    // long enough for a child that ignores the lock to go on
    thread::sleep(Duration::from_millis(1000));
    assert!(child.try_wait().unwrap().is_none());
    assert!(!repo.path().join(".git/later").exists());
    assert_eq!(head(&repo), before);
    drop(lock);
    expect(&child.wait_with_output().unwrap(), 0, "committed");
    assert!(repo.path().join(".git/later").exists());
}

#[test]
fn a_held_index_is_contention() {
    let repo = wiki();
    add_wrapped(&repo, TEST);
    let (before, written, staged) = (head(&repo), repo.read(TEST), index(&repo));
    fs::write(lock_file(&repo), "").unwrap();
    let out = commit(&repo, SUBJECT, &["--json", TEST]);
    assert_eq!(out.status.code(), Some(3));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    let error = report["errors"][0].as_str().unwrap();
    // names the file and how to tell that nobody holds it
    assert!(error.contains(".git/index.lock"), "{error}");
    assert!(error.contains("no git process"), "{error}");
    assert_eq!(report.get("sha"), None);
    assert!(lock_file(&repo).exists());
    assert_eq!(head(&repo), before);
    assert_eq!(repo.read(TEST), written);
    assert_eq!(index(&repo), staged);
    fs::remove_file(lock_file(&repo)).unwrap();
    expect(&commit(&repo, SUBJECT, &[TEST]), 0, "committed");
}

#[test]
fn a_rival_that_signs_with_the_index_locked_is_not_reversed() {
    let repo = wiki();
    add(&repo, TEST);
    repo.commit_all("projects/alpha: add a test");
    let theirs = entry(TEST, &today(), "Version two, the work.");
    repo.write(TEST, &theirs);
    add(&repo, OTHER);
    repo.fifo("signing");
    let signer = repo.script(
        "slow-signer",
        "read _ < .git/signing\nexec ssh-keygen \"$@\"",
    );
    let mut slow = String::from("gpg.ssh.program=");
    slow.push_str(signer.to_str().unwrap());
    thread::scope(|scope| {
        let rival = scope.spawn(|| {
            repo.git(&[
                "-c",
                &slow,
                "commit",
                "-q",
                "-m",
                "projects/alpha: rival",
                "--",
                TEST,
            ])
        });
        let signing = repo.reached("signing");
        assert!(lock_file(&repo).exists());
        // the rival goes on once cahier is about to ask for the index
        repo.fifo("asking");
        let path = repo.shim(
            "case \"$*\" in *--git-common-dir) [ -e .git/asked ] || { : > .git/asked; read _ < .git/asking; };; esac",
        );
        let child = repo.start_env(&[("PATH", &path)], &args(SUBJECT, &[TEST, OTHER]));
        drop(repo.reached("asking"));
        drop(signing);
        rival.join().unwrap();
        // on a slow machine the rival outlasts the wait, and then nothing of cahier's has happened
        let mut out = child.wait_with_output().unwrap();
        if out.status.code() == Some(3) {
            assert_eq!(status(&repo), format!("?? {OTHER}\n"));
            out = commit(&repo, SUBJECT, &[TEST, OTHER]);
        }
        expect(&out, 0, "committed");
    });
    assert_eq!(status(&repo), "");
    assert_eq!(committed_files(&repo), [OTHER]);
    // a plain commit by anybody keeps the rival's text
    repo.write("scratch.txt", "x\n");
    repo.git(&["add", "scratch.txt"]);
    repo.git(&["commit", "-q", "-m", "scratch: add"]);
    assert_eq!(repo.git(&["show", &format!("HEAD:{TEST}")]), theirs);
    nothing_left(&repo);
}

// runs `body` once, right before the branch moves
fn before_the_move(body: &str) -> String {
    format!("if [ \"$1\" = update-ref ] && [ ! -e .git/ran ]; then : > .git/ran\n{body}\nfi")
}

#[test]
fn a_rival_commit_before_the_move_is_built_on() {
    let repo = wiki();
    add(&repo, TEST);
    repo.commit_all("projects/alpha: add a test");
    let newer = entry(TEST, &today(), "Version two.");
    repo.write(TEST, &newer);
    // git itself cannot commit now, since the index is locked, and a rival below that level still moves HEAD
    let out = commit_with(
        &repo,
        &before_the_move(&format!(
            "echo x > scratch.txt\ngit add scratch.txt 2> .git/refused\n{RIVAL}"
        )),
        &[TEST],
    );
    expect(&out, 0, "committed");
    assert!(repo.read(".git/refused").contains("index.lock"));
    assert_eq!(
        repo.git(&["log", "-2", "--format=%s"]),
        format!("{SUBJECT}\nglobal: rival\n")
    );
    assert_eq!(repo.git(&["show", &format!("HEAD:{TEST}")]), newer);
    assert_eq!(status(&repo), "?? scratch.txt\n");
}

#[test]
fn a_version_staged_meanwhile_is_read_again() {
    let repo = wiki();
    add(&repo, TEST);
    let newer = entry(TEST, &today(), "Another session wrote this.");
    fs::write(repo.path().join(".git/newer.md"), &newer).unwrap();
    before_signing(
        &repo,
        &once(&format!("cp .git/newer.md {TEST}\ngit add {TEST}")),
    );
    expect(&commit(&repo, SUBJECT, &[TEST]), 0, "committed");
    assert_eq!(repo.git(&["show", &format!("HEAD:{TEST}")]), newer);
    assert_eq!(status(&repo), "");
}

#[test]
fn a_path_deleted_before_a_rebuild_is_a_failure() {
    let repo = wiki();
    add(&repo, TEST);
    before_signing(&repo, &once(&format!("rm {TEST}\n{RIVAL}")));
    let message = format!("{TEST} does not exist and HEAD does not have it");
    expect(&commit(&repo, SUBJECT, &[TEST]), 1, &message);
}

#[test]
fn a_refused_branch_move_leaves_the_index() {
    let repo = wiki();
    add_wrapped(&repo, TEST);
    // a version of the named file that is staged stays staged
    repo.git(&["add", TEST]);
    repo.write(NOTES, &format!("{}\nMore.\n", repo.read(NOTES)));
    let (before, written) = (head(&repo), repo.read(TEST));
    let bytes = fs::read(repo.path().join(".git/index")).unwrap();
    repo.script("hooks/reference-transaction", "[ \"$1\" != prepared ]");
    let subject = "projects/alpha,global: record a test";
    expect(
        &commit(&repo, subject, &[TEST, NOTES]),
        1,
        "git update-ref: ",
    );
    assert_eq!(head(&repo), before);
    assert_eq!(fs::read(repo.path().join(".git/index")).unwrap(), bytes);
    assert_eq!(repo.read(TEST), written);
}

#[test]
fn killed_before_the_branch_moves() {
    let repo = wiki();
    let joined = add_wrapped(&repo, TEST);
    repo.commit_all("projects/alpha: add a test");
    repo.write(TEST, &repo.read(TEST).replace("writes", "wrote"));
    let before = head(&repo);
    repo.fifo("step");
    let path = repo.shim("if [ \"$1\" = update-ref ]; then read _ < .git/step; exit 1; fi");
    let mut child = repo.start_env(&[("PATH", &path)], &args(SUBJECT, &[TEST]));
    let stopped = repo.reached("step");
    child.kill().unwrap();
    child.wait().unwrap();
    drop(stopped);
    // the work is staged and not reversed, and a run after the lock is removed commits it
    assert_eq!(head(&repo), before);
    assert_eq!(status(&repo), format!("MM {TEST}\n"));
    fs::remove_file(lock_file(&repo)).unwrap();
    let out = repo.cahier(&args(SUBJECT, &[TEST]));
    expect(&out, 0, "committed");
    assert_eq!(repo.read(TEST), joined.replace("writes", "wrote"));
    assert_eq!(status(&repo), "");
}

#[test]
fn a_branch_move_that_hangs_after_it_landed_counts() {
    let repo = wiki();
    let joined = add_wrapped(&repo, TEST);
    // a rival on top of the commit before the call ends, so HEAD is not the commit but holds it
    let real = "unset GIT_DIR; git -c core.hooksPath=/dev/null";
    repo.script(
        "hooks/reference-transaction",
        &format!(
            "[ \"$1\" = committed ] || exit 0\n{real} update-ref HEAD \"$(git commit-tree 'HEAD^{{tree}}' -p HEAD -m 'global: rival')\"\nsleep 15"
        ),
    );
    expect(&commit(&repo, SUBJECT, &[TEST]), 0, "committed");
    assert_eq!(
        repo.git(&["log", "-2", "--format=%s"]),
        format!("global: rival\n{SUBJECT}\n")
    );
    assert_eq!(repo.read(TEST), joined);
    assert_eq!(status(&repo), "");
}

#[test]
fn a_signal_removes_the_scratch_directory() {
    let repo = wiki();
    add(&repo, TEST);
    let before = head(&repo);
    repo.fifo("step");
    let path = repo.shim("[ \"$1\" = read-tree ] && read _ < .git/step");
    let mut child = repo.start_env(&[("PATH", &path)], &args(SUBJECT, &[TEST]));
    let stopped = repo.reached("step");
    kill(
        Pid::from_raw(child.id().try_into().unwrap()),
        Signal::SIGTERM,
    )
    .unwrap();
    drop(stopped);
    let ended = child.wait().unwrap();
    assert_eq!(ended.signal(), Some(Signal::SIGTERM as i32));
    nothing_left(&repo);
    assert_eq!(head(&repo), before);
}

#[test]
fn hidden_files_are_left_alone() {
    let repo = wiki();
    for name in ["skip-edit", "skip-gone", "same-edit", "same-gone"] {
        repo.write(&format!("files/{name}.txt"), "one\n");
    }
    repo.commit_all("files: add four");
    let skip = ["files/skip-edit.txt", "files/skip-gone.txt"];
    let same = ["files/same-edit.txt", "files/same-gone.txt"];
    repo.git(&[&["update-index", "--skip-worktree"], &skip[..]].concat());
    repo.git(&[&["update-index", "--assume-unchanged"], &same[..]].concat());
    for name in [skip[0], same[0]] {
        repo.write(name, "a local edit\n");
    }
    for name in [skip[1], same[1]] {
        fs::remove_file(repo.path().join(name)).unwrap();
    }
    let marks = || repo.git(&["ls-files", "-v", "files"]);
    let marked = marks();
    // named by itself, each is refused
    for (names, mark) in [(skip, "skip-worktree"), (same, "assume-unchanged")] {
        for name in names {
            let message = format!("error: {name} is marked {mark} in the index");
            expect(&commit(&repo, "files: change", &[name]), 1, &message);
        }
    }
    repo.write("files/new.txt", "new\n");
    let out = commit(&repo, "files: add one", &["files"]);
    let out = expect(&out, 0, "committed");
    for (names, mark) in [(skip, "skip-worktree"), (same, "assume-unchanged")] {
        for name in names {
            let message = format!("warning: {name} is marked {mark} in the index, left out");
            assert!(out.contains(&message), "no {message:?} in {out}");
        }
    }
    assert_eq!(committed_files(&repo), ["files/new.txt"]);
    assert_eq!(marks(), format!("H files/new.txt\n{marked}"));
    // a file that takes the place of their directory would drop them
    fs::remove_dir_all(repo.path().join("files")).unwrap();
    repo.write("files", "a file now\n");
    let staged = index(&repo);
    let out = commit(&repo, "files: make it a file", &["files"]);
    expect(&out, 1, "is marked");
    assert_eq!(index(&repo), staged);
}

#[test]
fn a_failed_copy_back_is_reported_beside_the_commit() {
    let repo = wiki();
    let joined = add_wrapped(&repo, TEST);
    let dir = repo.path().join("projects/alpha");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
    let out = commit(&repo, SUBJECT, &["--json", TEST]);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(out.status.code(), Some(1));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["sha"], head(&repo));
    let error = report["errors"][0].as_str().unwrap();
    assert!(error.starts_with("after commit: "), "{error}");
    assert_eq!(repo.git(&["show", &format!("HEAD:{TEST}")]), joined);
    assert_eq!(status(&repo), format!(" M {TEST}\n"));
}

#[test]
fn a_signal_waits_for_the_end_of_the_move() {
    for signal in [Signal::SIGTERM, Signal::SIGINT] {
        let repo = wiki();
        let joined = add_wrapped(&repo, TEST);
        repo.fifo("step");
        let path = repo.shim("[ \"$1\" = update-ref ] && read _ < .git/step");
        let mut child = repo.start_env(&[("PATH", &path)], &args(SUBJECT, &[TEST]));
        let step = repo.reached("step");
        kill(Pid::from_raw(child.id().try_into().unwrap()), signal).unwrap();
        drop(step);
        let ended = child.wait().unwrap();
        assert_eq!(ended.signal(), Some(signal as i32));
        assert_eq!(repo.git(&["log", "-1", "--format=%s"]).trim_end(), SUBJECT);
        assert_eq!(repo.read(TEST), joined);
        assert_eq!(status(&repo), "");
        assert!(!lock_file(&repo).exists());
    }
}

// a branch `side` and `master` that both changed `TEST`
fn diverged() -> TestRepo {
    let repo = wiki();
    add(&repo, TEST);
    repo.commit_all("projects/alpha: base");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write(TEST, &entry(TEST, &today(), "Side work."));
    repo.commit_all("projects/alpha: side");
    repo.git(&["checkout", "-q", "master"]);
    repo.write(TEST, &entry(TEST, &today(), "Master work."));
    repo.commit_all("projects/alpha: master");
    repo
}

#[test]
fn a_merge_started_while_signing_is_noticed() {
    // with the conflicting file named, by a change of its mode that the merge finds undone, and with another one
    for named in [TEST, OTHER] {
        let repo = diverged();
        let before = head(&repo);
        if named == TEST {
            let path = repo.path().join(TEST);
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        } else {
            add(&repo, OTHER);
        }
        before_signing(
            &repo,
            &once(&format!(
                "chmod 644 {TEST}\ngit merge -q side > .git/merge.log 2>&1"
            )),
        );
        let out = commit(&repo, SUBJECT, &[named]);
        expect(&out, 1, "a merge is in progress. If you did not start it");
        assert_eq!(head(&repo), before);
        assert_eq!(repo.git(&["ls-files", "-u"]).lines().count(), 3, "{named}");
        assert!(repo.read(TEST).contains("Side work."));
    }
}

#[test]
fn an_unmerged_index_is_refused() {
    let repo = diverged();
    // conflicts without a merge in progress
    repo.write(TEST, &entry(TEST, &today(), "Stashed work."));
    repo.git(&["stash", "-q"]);
    repo.write(TEST, &entry(TEST, &today(), "Later work."));
    repo.git(&[
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-qam",
        "projects/alpha: later",
    ]);
    repo.runner()
        .out(&["stash", "pop"], Default::default())
        .unwrap();
    add(&repo, OTHER);
    let message = format!("{TEST} is unmerged in the index. If");
    expect(&commit(&repo, SUBJECT, &[OTHER]), 1, &message);
}

#[test]
fn a_branch_switched_before_the_move_keeps_everything_together() {
    let repo = wiki();
    repo.git(&["branch", "side"]);
    add(&repo, TEST);
    // an ordinary switch is locked out
    let switch = "git checkout -q side 2> .git/refused";
    let out = commit_with(&repo, &before_the_move(switch), &[TEST]);
    expect(&out, 0, "committed");
    assert!(repo.read(".git/refused").contains("index.lock"));
    assert_eq!(repo.git(&["branch", "--show-current"]), "master\n");
    assert_eq!(status(&repo), "");
    // a switch that needs no index is not, and the commit then lands where HEAD, the index and the worktree are
    add(&repo, OTHER);
    let before = head(&repo);
    fs::remove_file(repo.path().join(".git/ran")).unwrap();
    let out = commit_with(
        &repo,
        &before_the_move(
            "git symbolic-ref HEAD refs/heads/new\ngit update-ref refs/heads/new master",
        ),
        &[OTHER],
    );
    expect(&out, 0, "the commit is on refs/heads/new");
    assert_eq!(repo.git(&["rev-parse", "master"]).trim_end(), before);
    assert_eq!(committed_files(&repo), [OTHER]);
    assert_eq!(status(&repo), "");
}

#[test]
fn a_split_index_and_an_untracked_cache_are_kept() {
    let repo = wiki();
    repo.git(&["config", "core.untrackedCache", "true"]);
    repo.git(&["update-index", "--split-index", "--untracked-cache"]);
    let staged = "projects/beta/draft.md";
    add(&repo, staged);
    repo.git(&["add", staged]);
    repo.write("scratch.txt", "untracked\n");
    assert_eq!(status(&repo), format!("A  {staged}\n?? scratch.txt\n"));
    for path in [TEST, OTHER] {
        add_wrapped(&repo, path);
        expect(&commit(&repo, SUBJECT, &[path]), 0, "committed");
        assert_eq!(committed_files(&repo), [path]);
        assert_eq!(status(&repo), format!("A  {staged}\n?? scratch.txt\n"));
    }
    repo.write("later.txt", "untracked\n");
    assert_eq!(
        status(&repo),
        format!("A  {staged}\n?? later.txt\n?? scratch.txt\n")
    );
    repo.git(&["fsck", "--strict"]);
}

#[test]
fn an_edit_as_old_as_the_index_still_shows() {
    let repo = wiki();
    // without the change time, git finds a same-size edit in the tick of the index by comparing contents
    repo.git(&["config", "core.trustctime", "false"]);
    repo.write("files/a.txt", "one\n");
    let file = repo.path().join("files/a.txt");
    let tick = SystemTime::now() - Duration::from_secs(60);
    let set = |path: &Path| {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(tick).unwrap();
    };
    set(&file);
    repo.commit_all("files: add one");
    fs::write(&file, "two\n").unwrap();
    set(&file);
    set(&repo.path().join(".git/index"));
    let shown = " M files/a.txt\n";
    // an optional lock would write the index again
    let short = ["--no-optional-locks", "status", "--porcelain"];
    assert_eq!(repo.git(&short), shown);
    add(&repo, TEST);
    expect(&commit(&repo, SUBJECT, &[TEST]), 0, "committed");
    assert_eq!(repo.git(&short), shown);
}

#[test]
fn a_sparse_checkout_is_refused() {
    let repo = wiki();
    repo.git(&[
        "sparse-checkout",
        "set",
        "--no-cone",
        "/*",
        "!/projects/beta/",
    ]);
    add(&repo, TEST);
    expect(&commit(&repo, SUBJECT, &["projects"]), 1, "sparse checkout");
}

#[test]
fn a_rename_as_two_paths() {
    let repo = wiki();
    add(&repo, TEST);
    repo.commit_all("projects/alpha: add a test");
    fs::rename(repo.path().join(TEST), repo.path().join(OTHER)).unwrap();
    expect(&commit(&repo, SUBJECT, &[TEST, OTHER]), 0, "committed");
    assert_eq!(committed_files(&repo), [OTHER, TEST]);
    assert_eq!(status(&repo), "");
}

#[test]
fn a_rename_by_hand_adds_no_llm_author() {
    let repo = wiki();
    add(&repo, TEST);
    repo.commit_all("projects/alpha: add a test");
    fs::rename(repo.path().join(TEST), repo.path().join(OTHER)).unwrap();
    let by_hand = ["commit", "--manual", "-m", SUBJECT, TEST, OTHER];
    expect(&repo.cahier(&by_hand), 0, "committed");
}

#[test]
fn a_deleted_directory() {
    let repo = wiki();
    repo.write("files/deep/a.txt", "a\n");
    repo.write("files/deep/b.txt", "b\n");
    repo.commit_all("files: add two");
    fs::remove_dir_all(repo.path().join("files")).unwrap();
    // its parent is gone as well
    expect(
        &commit(&repo, "files: remove both", &["files/deep"]),
        0,
        "committed",
    );
    assert_eq!(
        committed_files(&repo),
        ["files/deep/a.txt", "files/deep/b.txt"]
    );
    assert_eq!(status(&repo), "");
}

#[test]
fn a_directory_replaced_by_a_file_and_back() {
    let repo = wiki();
    repo.write("files/a.txt", "a\n");
    repo.commit_all("files: add a directory");
    fs::remove_dir_all(repo.path().join("files")).unwrap();
    repo.write("files", "a file now\n");
    expect(
        &commit(&repo, "files: make it a file", &["files"]),
        0,
        "committed",
    );
    assert_eq!(committed_files(&repo), ["files", "files/a.txt"]);
    fs::remove_file(repo.path().join("files")).unwrap();
    repo.write("files/a.txt", "a\n");
    expect(
        &commit(&repo, "files: make it a directory", &["files"]),
        0,
        "committed",
    );
    assert_eq!(committed_files(&repo), ["files", "files/a.txt"]);
    assert_eq!(status(&repo), "");
}

#[test]
fn mode_changes_and_symlinks() {
    let repo = wiki();
    repo.write("files/run.sh", "true\n");
    repo.commit_all("files: add a script");
    let script = repo.path().join("files/run.sh");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    symlink("run.sh", repo.path().join("files/link")).unwrap();
    symlink("nowhere", repo.path().join("files/dangling.md")).unwrap();
    expect(
        &commit(&repo, "files: make it run", &["files"]),
        0,
        "committed",
    );
    let tree = repo.git(&["ls-tree", "-r", "HEAD", "files"]);
    let modes: Vec<(&str, &str)> = tree
        .lines()
        .map(|line| (&line[..6], line.split('\t').nth(1).unwrap()))
        .collect();
    assert_eq!(
        modes,
        [
            ("120000", "files/dangling.md"),
            ("120000", "files/link"),
            ("100755", "files/run.sh")
        ]
    );
    assert_eq!(repo.git(&["show", "HEAD:files/link"]), "run.sh");
    assert_eq!(status(&repo), "");
}

#[test]
fn spaces_and_non_ascii_names() {
    let repo = wiki();
    let names = [
        "files/a b.txt",
        "files/caf\u{e9} [x]*.txt",
        "files/-odd.txt",
    ];
    for name in names {
        repo.write(name, "text\n");
    }
    // matches the brackets and the star when a name is read as a pattern
    repo.write("files/caf\u{e9} x1.txt", "left out\n");
    expect(&commit(&repo, "files: add three", &names), 0, "committed");
    let mut sorted = names;
    sorted.sort();
    assert_eq!(committed_files(&repo), sorted);
    assert_eq!(status(&repo), "?? \"files/caf\u{e9} x1.txt\"\n");
}

#[test]
fn from_a_subdirectory() {
    let repo = wiki();
    add(&repo, TEST);
    let out = repo.cahier_in(
        &repo.path().join("projects/alpha"),
        &args(SUBJECT, &["commit_test.md"]),
    );
    expect(&out, 0, "committed");
    assert_eq!(committed_files(&repo), [TEST]);
}

#[test]
fn in_a_linked_worktree() {
    let repo = wiki();
    let main = head(&repo);
    let linked = repo.path().parent().unwrap().join("linked");
    let linked_path = linked.to_str().unwrap();
    repo.git(&["worktree", "add", "-q", "-b", "side", linked_path]);
    repo.write(NOTES, "an edit in the main worktree\n");
    repo.git(&["add", NOTES]);
    let staged = index(&repo);
    let file = linked.join(TEST);
    fs::write(&file, entry(TEST, &today(), "The test writes\nthis line.")).unwrap();
    let mut args = args(SUBJECT, &["--root", linked_path]);
    args.push(file.to_str().unwrap());
    // the lock of its own index counts, and that of the main worktree does not
    let own = repo.path().join(".git/worktrees/linked/index.lock");
    fs::write(&own, "").unwrap();
    expect(&repo.cahier(&args), 3, "worktrees/linked/index.lock");
    fs::rename(&own, lock_file(&repo)).unwrap();
    expect(&repo.cahier(&args), 0, "committed");
    assert!(!own.exists());
    fs::remove_file(lock_file(&repo)).unwrap();
    assert_eq!(head(&repo), main);
    assert_eq!(index(&repo), staged);
    let side = repo.git(&["show", &format!("side:{TEST}")]);
    assert_eq!(side, fs::read_to_string(&file).unwrap());
    assert_eq!(repo.git(&["-C", linked_path, "status", "--porcelain"]), "");
    // the lock is shared by both worktrees
    assert!(repo.path().join(".git/cahier.lock").is_file());
}

// a session in a worktree below the root names its files there
#[test]
fn a_path_in_a_worktree_below_the_root_names_it() {
    let repo = wiki();
    let before = head(&repo);
    let nested = repo.path().join(".claude/worktrees/x");
    let path = nested.to_str().unwrap();
    repo.git(&["worktree", "add", "-q", "-b", "side", path]);
    let file = nested.join(TEST);
    fs::write(&file, entry(TEST, &today(), "Another text.")).unwrap();
    for named in [TEST, "projects/alpha"] {
        let args = args(SUBJECT, &["--root", repo.path().to_str().unwrap(), named]);
        let out = repo.cahier_in(&nested, &args);
        expect(&out, 2, "is in another checkout, pass --root ");
    }
    assert_eq!(head(&repo), before);
    let args = args(SUBJECT, &["--root", path, TEST]);
    expect(&repo.cahier_in(&nested, &args), 0, "committed");
}

#[test]
fn a_detached_head_is_refused() {
    let repo = wiki();
    add(&repo, TEST);
    repo.git(&["checkout", "-q", "--detach"]);
    expect(
        &commit(&repo, SUBJECT, &[TEST]),
        1,
        "HEAD is detached. If you did not detach it",
    );
}

#[test]
fn an_unborn_branch_is_refused() {
    let repo = TestRepo::fixture();
    let out = commit(&repo, "treewide: add the wiki", &["."]);
    expect(&out, 1, "HEAD has no commit yet");
}

#[test]
fn a_merge_in_progress_is_refused() {
    let repo = wiki();
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write("files/a.txt", "a\n");
    repo.commit_all("files: add a");
    repo.git(&["checkout", "-q", "master"]);
    repo.git(&["merge", "-q", "--no-ff", "--no-commit", "side"]);
    add(&repo, TEST);
    let staged = index(&repo);
    let out = commit(&repo, SUBJECT, &[TEST]);
    expect(&out, 1, "a merge is in progress. If you did not start it");
    assert_eq!(index(&repo), staged);
}

#[test]
fn json_has_the_result() {
    let repo = wiki();
    add_wrapped(&repo, TEST);
    let out = commit(&repo, SUBJECT, &["--json", TEST]);
    assert_eq!(out.status.code(), Some(0));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        report,
        serde_json::json!({
            "ok": true,
            "dryRun": false,
            "sha": head(&repo),
            "message": format!("{SUBJECT}\n\nAssisted-by: Example Editor (model-1)\n"),
            "files": [TEST],
            "reformatted": [TEST],
            "fixed": [],
            "warnings": [],
            "errors": [],
            "push": {"ok": false, "note": "Not pushed, automatic sync is off"},
        })
    );
    let out = repo.cahier(&["commit", "--json", "-m", SUBJECT, TEST]);
    assert_eq!(out.status.code(), Some(2));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["ok"], false);
    assert_eq!(report["errors"].as_array().unwrap().len(), 1);
}
