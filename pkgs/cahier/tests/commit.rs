//! `commit` in temporary repositories that hold the fixture wiki

mod support;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::Output;
use std::thread;
use std::time::Duration;

use cahier::lock::RepoLock;
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::Value;
use support::{TestRepo, expect, head, nothing_left, status, today};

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

// runs `commit` with `shim` in front of git, see `TestRepo::shim`
fn commit_with(repo: &TestRepo, shim: &str, rest: &[&str]) -> Output {
    let path = repo.shim(shim);
    let out = repo.cahier_env(&[("PATH", &path)], &args(SUBJECT, rest));
    nothing_left(repo);
    out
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
fn dry_run_new_untracked_entry() {
    let repo = wiki();
    add_wrapped(&repo, TEST);
    let (before, written, staged) = (head(&repo), repo.read(TEST), index(&repo));
    let out = expect(
        &commit(&repo, SUBJECT, &["--dry-run", TEST]),
        0,
        "would commit",
    );
    assert!(out.contains(&format!("would reformat: {TEST}")), "{out}");
    assert_eq!(head(&repo), before);
    assert_eq!(repo.read(TEST), written);
    assert_eq!(index(&repo), staged);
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
    let raw = repo.git(&["cat-file", "commit", "HEAD"]);
    assert!(raw.contains("\ngpgsig "), "{raw}");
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
    let link = entry(TEST, &today(), "See\n[the other entry](commit_other.md).");
    repo.write(TEST, &link);
    add(&repo, OTHER);
    let broken = "broken link commit_other.md on line 13";
    let out = expect(&commit(&repo, SUBJECT, &[TEST]), 1, broken);
    assert!(!out.contains("reformat"), "{out}");
    assert_eq!(repo.read(TEST), link);
    expect(&commit(&repo, SUBJECT, &[TEST, OTHER]), 0, "committed");
}

#[test]
fn strict_turns_warnings_into_errors() {
    let repo = wiki();
    let before = head(&repo);
    repo.write(TEST, &entry(TEST, &today(), "One part; another."));
    let strict = "strict: projects/alpha/commit_test.md";
    expect(&commit(&repo, SUBJECT, &["--strict", TEST]), 1, strict);
    assert_eq!(head(&repo), before);
}

// a directory would take in what other sessions have below it
#[test]
fn only_files_are_named() {
    let repo = wiki();
    let before = head(&repo);
    add(&repo, TEST);
    let there = "is a directory, name the files";
    expect(&commit(&repo, SUBJECT, &["projects/alpha"]), 2, there);
    // a file in the place of one
    fs::remove_dir_all(repo.path().join("projects/beta")).unwrap();
    let there = "HEAD or the index has projects/beta/readme.md";
    repo.write("projects/beta", "a file now\n");
    expect(&commit(&repo, SUBJECT, &["projects/beta"]), 2, there);
    // staged by another session alone
    repo.git(&["add", TEST]);
    fs::remove_file(repo.path().join(TEST)).unwrap();
    let inside = format!("{TEST}/inside");
    repo.write(&inside, "text\n");
    let there = format!("HEAD or the index has {TEST}");
    expect(&commit(&repo, SUBJECT, &[&inside]), 2, &there);
    assert_eq!(head(&repo), before);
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
        .map(|path| repo.start_env(&[], &args(SUBJECT, &[path])))
        .collect();
    for child in children {
        expect(&child.wait_with_output().unwrap(), 0, "committed");
    }
    let range = format!("{base}..HEAD");
    assert_eq!(repo.git(&["rev-list", "--count", &range]).trim_end(), "6");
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
    let signer = "read _ < .git/signing\nexec ssh-keygen \"$@\"";
    let signer = repo.script("slow-signer", signer);
    let slow = format!("gpg.ssh.program={}", signer.display());
    let repo = &repo;
    thread::scope(|scope| {
        let subject = "projects/alpha: rival";
        let theirs = ["-c", &slow, "commit", "-q", "-m", subject, "--", TEST];
        let rival = scope.spawn(move || repo.git(&theirs));
        let signing = repo.reached("signing");
        assert!(lock_file(repo).exists());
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
            assert_eq!(status(repo), format!("?? {OTHER}\n"));
            out = commit(repo, SUBJECT, &[TEST, OTHER]);
        }
        expect(&out, 0, "committed");
    });
    assert_eq!(status(repo), "");
    assert_eq!(committed_files(repo), [OTHER]);
    assert_eq!(repo.git(&["show", &format!("HEAD:{TEST}")]), theirs);
    nothing_left(repo);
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
fn a_signal_waits_for_the_end_of_the_move() {
    let repo = wiki();
    let joined = add_wrapped(&repo, TEST);
    repo.fifo("step");
    let path = repo.shim("[ \"$1\" = update-ref ] && read _ < .git/step");
    let mut child = repo.start_env(&[("PATH", &path)], &args(SUBJECT, &[TEST]));
    let step = repo.reached("step");
    let pid = Pid::from_raw(child.id().try_into().unwrap());
    kill(pid, Signal::SIGTERM).unwrap();
    drop(step);
    let ended = child.wait().unwrap();
    assert_eq!(ended.signal(), Some(Signal::SIGTERM as i32));
    assert_eq!(repo.git(&["log", "-1", "--format=%s"]).trim_end(), SUBJECT);
    assert_eq!(repo.read(TEST), joined);
    assert_eq!(status(&repo), "");
    assert!(!lock_file(&repo).exists());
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
fn a_merge_is_noticed() {
    let noticed = "a merge is in progress. If you did not start it";
    let repo = diverged();
    let before = head(&repo);
    add(&repo, OTHER);
    // started while the commit is signed
    before_signing(&repo, &once("git merge -q side > .git/merge.log 2>&1"));
    expect(&commit(&repo, SUBJECT, &[OTHER]), 1, noticed);
    let staged = index(&repo);
    // and there from the start
    expect(&commit(&repo, SUBJECT, &[OTHER]), 1, noticed);
    assert_eq!((head(&repo), index(&repo)), (before, staged));
    assert!(repo.read(TEST).contains("Side work."));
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
    let popped = repo.command("git").args(["stash", "pop"]).output();
    assert_eq!(popped.unwrap().status.code(), Some(1));
    add(&repo, OTHER);
    let message = format!("{TEST} is unmerged in the index. If");
    expect(&commit(&repo, SUBJECT, &[OTHER]), 1, &message);
}

#[test]
fn a_branch_switched_before_the_move_keeps_everything_together() {
    let repo = wiki();
    add(&repo, OTHER);
    let before = head(&repo);
    // a switch that needs no index is not locked out, and the commit lands where HEAD, the index and the worktree are
    let switch = "git symbolic-ref HEAD refs/heads/new\ngit update-ref refs/heads/new master";
    let out = commit_with(&repo, &before_the_move(switch), &[OTHER]);
    expect(&out, 0, "the commit is on refs/heads/new");
    assert_eq!(repo.git(&["rev-parse", "master"]).trim_end(), before);
    assert_eq!(committed_files(&repo), [OTHER]);
    assert_eq!(status(&repo), "");
}

#[test]
fn odd_names_modes_and_links() {
    let repo = wiki();
    repo.write("files/deep/gone.txt", "gone\n");
    repo.commit_all("files: add one");
    fs::remove_dir_all(repo.path().join("files")).unwrap();
    let star = "files/caf\u{e9} [x]*.txt";
    let names = ["files/-odd.txt", "files/a b.txt", star];
    for name in names {
        repo.write(name, "text\n");
    }
    let script = repo.path().join("files/a b.txt");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    symlink("nowhere", repo.path().join("files/dangling.md")).unwrap();
    // matches the brackets and the star when a name is read as a pattern
    repo.write("files/caf\u{e9} x1.txt", "left out\n");
    let named = [
        names[0],
        names[1],
        names[2],
        "files/dangling.md",
        "files/deep/gone.txt",
    ];
    expect(&commit(&repo, "files: replace one", &named), 0, "committed");
    let tree = repo.git(&["ls-tree", "-r", "-z", "HEAD", "files"]);
    let entry = |line: &str| format!("{} {}", &line[..6], line.split('\t').nth(1).unwrap());
    let found: Vec<String> = tree.split_terminator('\0').map(entry).collect();
    let want = [
        "100644 files/-odd.txt".to_owned(),
        "100755 files/a b.txt".to_owned(),
        format!("100644 {star}"),
        "120000 files/dangling.md".to_owned(),
    ];
    assert_eq!(found, want);
    assert_eq!(status(&repo), "?? \"files/caf\u{e9} x1.txt\"\n");
}

#[test]
fn a_relative_path_is_taken_from_one_place() {
    let repo = wiki();
    add(&repo, TEST);
    // inside the root from the working directory, and never from the root as well
    let inside = repo.path().join("projects/alpha");
    let out = repo.cahier_in(&inside, &args(SUBJECT, &[TEST]));
    expect(&out, 2, &format!("projects/alpha/{TEST} does not exist"));
    // an empty word is a variable without a value, not the working directory
    let out = repo.cahier_in(&inside, &args(SUBJECT, &[""]));
    expect(&out, 2, "empty path");
    // outside the root from the root, unless the name is another file there, as in a second checkout
    let outside = repo.path().parent().unwrap();
    let second = outside.join("second");
    fs::create_dir_all(second.join(TEST).parent().unwrap()).unwrap();
    fs::write(second.join(TEST), "a file of another checkout\n").unwrap();
    let another = format!("{TEST} is another file here");
    let out = repo.cahier_in(&second, &args(SUBJECT, &[TEST]));
    expect(&out, 2, &another);
    expect(&repo.cahier_in(&second, &["fmt", TEST]), 2, &another);
    let out = repo.cahier_in(outside, &args(SUBJECT, &[TEST]));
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
    let wrong = args(SUBJECT, &["--root", repo.path().to_str().unwrap(), TEST]);
    let out = repo.cahier_in(&nested, &wrong);
    expect(&out, 2, "is in another checkout, pass --root ");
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
fn a_file_staged_below_a_named_one_meanwhile_stays() {
    let repo = wiki();
    let before = head(&repo);
    repo.write("note", "mine\n");
    let theirs = "b=$(echo theirs | git hash-object -w --stdin)\ngit update-index --add --cacheinfo 100644,$b,note/part";
    before_signing(&repo, &once(theirs));
    let out = repo.cahier(&args("treewide: add a note", &["note"]));
    expect(&out, 1, "HEAD or the index has note/part");
    assert_eq!(repo.git(&["ls-files", "note"]), "note/part\n");
    assert_eq!(head(&repo), before);
}
