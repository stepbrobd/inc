//! `sync` and `status` in clones of a bare repository in a temporary directory

mod support;

use std::fs;
use std::os::unix::fs::symlink;
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::Output;
use std::time::Duration;

use cahier::config::Config;
use cahier::lock::RepoLock;
use cahier::sync::{self, Outcome, SyncOptions};
use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::Value;
use support::out::{expect, head, nothing_left, status, text};
use support::{Remote, TestRepo, today};

const X: &str = "global/x.md";
const Y: &str = "global/y.md";
const NEW: &str = "global/new.md";
const RULES: &str =
    "title = \"test\"\n[[rules]]\nid = \"test-secret\"\nregex = '''CAHIERTEST_[A-Z0-9]{16}'''\n";
const SECRET: &str = "CAHIERTEST_ABCDEFGH12345678";

// an entry in the canonical format with `text` as its body
fn entry(text: &str) -> String {
    let day = today();
    format!(
        "---\ntitle: A test entry\nkind: fact\nproject: null\ntags: [test]\nauthors:\n  - Test Author\ncreated: {day}\nupdated: {day}\nstatus: active\n---\n\n{text}\n"
    )
}

// a remote whose tip holds the rules, `X` and `Y`, and two clones at that tip
fn setup() -> (Remote, TestRepo, TestRepo) {
    let (remote, clones) = Remote::with_clones(2);
    let [a, b] = <[TestRepo; 2]>::try_from(clones).ok().unwrap();
    a.write(".gitleaks.toml", RULES);
    a.write(".gitignore", "*.local\n");
    a.write(X, &entry("The first text."));
    a.write(Y, &entry("Another text."));
    a.commit_all("treewide: add the fixture");
    a.git(&["push", "-q", "origin", "master"]);
    b.git(&["pull", "-q", "--ff-only"]);
    (remote, a, b)
}

// commits `text` as the body of `path` with plain git
fn put(repo: &TestRepo, path: &str, text: &str) -> String {
    repo.write(path, &entry(text));
    repo.commit_all("global: change a test")
}

// the same, pushed
fn publish(repo: &TestRepo, path: &str, text: &str) -> String {
    let sha = put(repo, path, text);
    repo.git(&["push", "-q", "origin", "master"]);
    sha
}

fn tip(remote: &Remote, repo: &TestRepo) -> String {
    let out = repo.git(&["ls-remote", remote.path().to_str().unwrap(), "master"]);
    out.split('\t').next().unwrap().to_owned()
}

#[track_caller]
fn synced(repo: &TestRepo) {
    expect(&repo.cahier(&["sync"]), 0, "");
    nothing_left(repo);
}

// a sync that has to stop for `reason`, with its report, which `status` repeats
#[track_caller]
fn blocked(repo: &TestRepo, path: Option<&str>, reason: &str) -> Value {
    let env: Vec<(&str, &str)> = path.map(|path| ("PATH", path)).into_iter().collect();
    let out = repo.cahier_env(&env, &["sync", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["outcome"], "blocked", "{report}");
    assert_eq!(report["reason"], reason, "{report}");
    let state = state(repo);
    match reason {
        // of this worktree as it is now, whatever the run found
        "head_not_on_branch" => assert_eq!(state["blocked"]["reason"], reason, "{state}"),
        "conflict" if !report["tips"].is_null() => {
            assert_eq!(state["conflict"]["detail"], report["detail"], "{state}");
            assert_eq!(state["blocked"], Value::Null, "{state}");
        }
        _ => {
            assert_eq!(state["blocked"]["reason"], reason, "{state}");
            assert_eq!(state["blocked"]["detail"], report["detail"]);
        }
    }
    nothing_left(repo);
    report
}

fn state(repo: &TestRepo) -> Value {
    let out = repo.cahier(&["status", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    serde_json::from_slice(&out.stdout).unwrap()
}

fn detail(report: &Value) -> &str {
    report["detail"].as_str().unwrap()
}

// `body` run right before the first git call that matches `pattern`
fn before(pattern: &str, body: &str) -> String {
    format!("case \"$*\" in {pattern}) [ -e .git/ran ] || {{ : > .git/ran\n{body}\n}};; esac")
}

#[test]
fn in_step_does_nothing() {
    let (_remote, _a, b) = setup();
    let before = head(&b);
    expect(&b.cahier(&["sync"]), 0, "In step with origin/master");
    assert_eq!(head(&b), before);
    assert_eq!(text(&b.cahier(&["sync", "--quiet"])), "");
}

#[test]
fn behind_fast_forwards_worktree() {
    let (_remote, a, b) = setup();
    a.git(&["rm", "-q", Y]);
    let new = publish(&a, NEW, "New.");
    expect(&b.cahier(&["sync"]), 0, "Moved master");
    assert_eq!(head(&b), new);
    assert_eq!(b.read(NEW), entry("New."));
    assert!(!b.path().join(Y).exists());
    assert_eq!(status(&b), "");
    nothing_left(&b);
}

#[test]
fn a_move_keeps_other_work() {
    let (_remote, a, b) = setup();
    a.write("global/z.md", &entry("Third."));
    publish(&a, X, "Changed.");
    synced(&b);
    let new = publish(&a, X, "Changed again.");
    b.write(Y, &entry("Staged."));
    b.git(&["add", Y]);
    b.write(Y, &entry("Edited after."));
    fs::remove_file(b.path().join("global/z.md")).unwrap();
    b.write("scratch.txt", "mine\n");
    b.write("notes.local", "mine\n");
    synced(&b);
    assert_eq!(head(&b), new);
    assert_eq!(b.read(X), entry("Changed again."));
    assert_eq!(b.git(&["show", &format!(":{Y}")]), entry("Staged."));
    assert_eq!(b.read(Y), entry("Edited after."));
    assert_eq!(b.read("notes.local"), "mine\n");
    assert_eq!(
        status(&b),
        format!("MM {Y}\n D global/z.md\n?? scratch.txt\n")
    );
}

#[test]
fn ahead_pushes() {
    let (remote, _a, b) = setup();
    put(&b, NEW, "New.");
    let new = put(&b, X, "Changed.");
    expect(&b.cahier(&["sync"]), 0, "Pushed 2 commits");
    assert_eq!(tip(&remote, &b), new);
    let state = state(&b);
    assert_eq!(state["last_push"]["ok"], true, "{state}");
    assert_eq!(state["joined_origin"], new);
    assert_eq!((&state["ahead"], &state["behind"]), (&0.into(), &0.into()));
}

#[test]
fn ahead_with_failing_check_blocked() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    let new = put(&b, NEW, "See [the other](missing.md).");
    let report = blocked(&b, None, "check_failed");
    assert!(detail(&report).contains("broken link"), "{report}");
    assert_eq!(report["paths"], Value::from(vec![NEW]));
    assert_eq!(tip(&remote, &b), before);
    assert_eq!(head(&b), new);
    // a commit on top that repairs the tip is enough
    let fixed = put(&b, NEW, "No link.");
    synced(&b);
    assert_eq!(tip(&remote, &b), fixed);
    assert_eq!(state(&b)["blocked"], Value::Null);
}

// a plain git commit reaches nobody before its message, identity and signature are right
#[test]
fn a_malformed_commit_is_not_pushed() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    let good = put(&b, X, "Changed.");
    b.write(NEW, &entry("New."));
    b.git(&["add", "-A"]);
    b.git(&["commit", "-q", "--no-gpg-sign", "-m", "Unfinished Work."]);
    let bad = head(&b);
    put(&b, Y, "Changed.");
    let report = blocked(&b, None, "bad_commit");
    for part in [&bad[..8], "Unfinished Work.", "owner", "3 in all"] {
        assert!(detail(&report).contains(part), "no {part} in {report}");
    }
    assert!(!detail(&report).contains(&good[..8]), "{report}");
    assert_eq!(tip(&remote, &b), before);
    // the repair it names
    let command = format!("git reset --soft {before}");
    assert!(detail(&report).contains(&command), "{report}");
    b.git(&["reset", "-q", "--soft", &before]);
    let whole = b.commit_all("global: change a test");
    expect(&b.cahier(&["sync"]), 0, "Pushed 1 commit");
    assert_eq!(tip(&remote, &b), whole);
}

// after a replay the paths can differ from those the scopes were checked against
#[test]
fn a_replay_that_narrows_a_commit_is_pushed() {
    let (remote, a, b) = setup();
    let (alpha, beta) = ("projects/alpha/one.md", "projects/beta/one.md");
    let of = |project: &str, text: &str| {
        entry(text).replace("project: null", &format!("project: {project}"))
    };
    a.write(alpha, &of("alpha", "One."));
    a.write(beta, &of("beta", "One."));
    a.commit_all("projects/{alpha,beta}: add two");
    a.git(&["push", "-q", "origin", "master"]);
    synced(&b);
    a.write(beta, &of("beta", "Two."));
    a.commit_all("projects/beta: change one");
    a.git(&["push", "-q", "origin", "master"]);
    b.write(alpha, &of("alpha", "Two."));
    b.write(beta, &of("beta", "Two."));
    b.commit_all("projects/{alpha,beta}: change both");
    expect(&b.cahier(&["sync"]), 0, "ushed 1 commit");
    assert_eq!(tip(&remote, &b), head(&b));
    // log still tells
    let out = b.cahier(&["log", "HEAD~1..HEAD"]);
    expect(
        &out,
        1,
        "scope projects/beta names nothing the commit changes",
    );
}

// a warning stays one
#[test]
fn a_commit_with_a_warning_is_pushed() {
    let (_remote, _a, b) = setup();
    let text = entry("New.").replace("  - Test Author\n", "  - Test Author\n  - vendor/model-1\n");
    b.write(NEW, &text);
    b.commit_all("global: add a test");
    expect(&b.cahier(&["log"]), 0, "warning");
    expect(&b.cahier(&["sync"]), 0, "Pushed 1 commit");
}

#[test]
fn a_comment_in_the_text_allows_no_secret() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    put(&b, NEW, &format!("A line with {SECRET} gitleaks:allow"));
    blocked(&b, None, "secrets");
    assert_eq!(tip(&remote, &b), before);
}

// the rules are the one place that allows a finding, and they are committed
#[test]
fn an_ignore_file_allows_no_secret() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    let sha = put(&b, NEW, &format!("The value is {SECRET} here."));
    b.write(".gitleaksignore", &format!("{sha}:{NEW}:test-secret:13\n"));
    blocked(&b, None, "secrets");
    // the main worktree is not the only one that can hold such a file
    b.git(&["checkout", "-q", "--detach"]);
    let linked = b.path().with_file_name("linked");
    b.git(&["worktree", "add", "-q", linked.to_str().unwrap(), "master"]);
    fs::copy(
        b.path().join(".gitleaksignore"),
        linked.join(".gitleaksignore"),
    )
    .unwrap();
    let out = b.cahier(&["sync", "--root", linked.to_str().unwrap()]);
    expect(&out, 1, "hold secrets");
    assert_eq!(tip(&remote, &b), before);
}

#[test]
fn ahead_with_secret_blocked() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    let sha = put(&b, NEW, &format!("The value is {SECRET} here."));
    // still in the range once the tip is clean
    put(&b, NEW, "Gone.");
    // colors of the user's would hide the text from the scan
    b.git(&["config", "color.ui", "always"]);
    let report = blocked(&b, None, "secrets");
    assert!(state(&b)["blocked"]["at"].is_string());
    for part in ["test-secret", &format!("{NEW}:13"), &sha[..8]] {
        assert!(detail(&report).contains(part), "no {part} in {report}");
    }
    assert_eq!(report["paths"], Value::from(vec![NEW]));
    never_shown(&b);
    // on lines that the check quotes in its errors
    let faulty = entry("Text.").replace("kind: fact", &format!("kind {SECRET}"));
    for text in [faulty, entry(&format!("See [it]({SECRET}.md)."))] {
        b.write(NEW, &text);
        b.commit_all("global: change a test");
        blocked(&b, None, "secrets");
        never_shown(&b);
    }
    assert_eq!(tip(&remote, &b), before);
    // an older commit holds it too, so a fix on top is not enough
    reset_as_told(&b, &blocked(&b, None, "secrets"), &before);
    let clean = put(&b, NEW, "Gone.");
    synced(&b);
    assert_eq!(tip(&remote, &b), clean);
}

// the secret is in nothing that a sync or `status` prints or stores
#[track_caller]
fn never_shown(repo: &TestRepo) {
    for args in [
        &["sync"][..],
        &["sync", "--json"],
        &["status"],
        &["status", "--json"],
    ] {
        let shown = text(&repo.cahier(args));
        assert!(!shown.contains("CAHIERTEST"), "{args:?}: {shown}");
    }
    let stored = repo.read(".git/cahier/status.json");
    assert!(!stored.contains("CAHIERTEST"), "{stored}");
}

#[test]
fn a_secret_in_a_binary_file_is_found() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    b.write("data.bin", &format!("a\0b\n{SECRET}\n"));
    b.commit_all("treewide: add data");
    let report = blocked(&b, None, "secrets");
    assert!(detail(&report).contains("data.bin:2"), "{report}");
    assert_eq!(tip(&remote, &b), before);
}

#[test]
fn shown_signatures_do_not_block() {
    let (remote, _a, b) = setup();
    b.git(&["config", "log.showSignature", "true"]);
    let new = put(&b, NEW, "New.");
    synced(&b);
    assert_eq!(tip(&remote, &b), new);
}

#[test]
fn a_secret_in_a_merge_is_found() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    b.git(&["checkout", "-q", "-b", "side"]);
    put(&b, NEW, "New.");
    b.git(&["checkout", "-q", "master"]);
    put(&b, X, "Changed.");
    b.git(&["merge", "-q", "--no-commit", "side"]);
    put(&b, "global/merged.md", SECRET);
    blocked(&b, None, "secrets");
    assert_eq!(tip(&remote, &b), before);
}

#[test]
fn no_scan_no_push() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    put(&b, NEW, "New.");

    // nothing but git on PATH
    let only = b.path().join(".git/only");
    fs::create_dir(&only).unwrap();
    let real = std::env::split_paths(&std::env::var("PATH").unwrap())
        .map(|dir| dir.join("git"))
        .find(|git| git.is_file())
        .unwrap();
    symlink(real, only.join("git")).unwrap();
    let report = blocked(&b, only.to_str(), "secrets");
    assert!(detail(&report).contains("not on PATH"), "{report}");

    // gitleaks itself exits with 0 when the git it runs fails
    let path = b.shim("case \"$*\" in *log*-p*) echo 'fatal: no' >&2; exit 128;; esac");
    let report = blocked(&b, Some(&path), "secrets");
    assert!(detail(&report).contains("did not finish"), "{report}");
    assert!(detail(&report).contains("--text"), "{report}");

    b.write(".gitleaks.toml", "x[\n");
    let report = blocked(&b, None, "secrets");
    assert!(detail(&report).contains("did not finish"), "{report}");

    fs::remove_file(b.path().join(".gitleaks.toml")).unwrap();
    let report = blocked(&b, None, "secrets");
    assert!(detail(&report).contains(".gitleaks.toml"), "{report}");
    assert_eq!(tip(&remote, &b), before);
}

#[test]
fn uncommitted_edit_blocks_move() {
    let (_remote, a, b) = setup();
    a.write(Y, &entry("Changed too."));
    let new = publish(&a, X, "Changed.");
    let before = head(&b);
    b.write(X, &entry("Mine."));
    let report = blocked(&b, None, "dirty");
    assert_eq!(report["paths"], Value::from(vec![X]));
    assert_eq!(head(&b), before);
    assert_eq!(b.read(X), entry("Mine."));
    assert_eq!(b.read(Y), entry("Another text."));

    // staged and taken back in the worktree is work as well
    b.git(&["add", X]);
    b.write(X, &entry("The first text."));
    blocked(&b, None, "dirty");
    assert_eq!(b.git(&["show", &format!(":{X}")]), entry("Mine."));

    // and so is a deletion, which read-tree alone would undo
    b.git(&["reset", "-q", "--hard"]);
    fs::remove_file(b.path().join(X)).unwrap();
    let report = blocked(&b, None, "dirty");
    assert_eq!(report["paths"], Value::from(vec![X]));
    assert!(!b.path().join(X).exists());

    // a run that was blocked is no rewrite
    b.git(&["checkout", "-q", "--", X]);
    synced(&b);
    assert_eq!(head(&b), new);
    assert_eq!(state(&b)["blocked"], Value::Null);
}

#[test]
fn hidden_edit_blocks_move() {
    for mark in ["--assume-unchanged", "--skip-worktree"] {
        let (_remote, a, b) = setup();
        publish(&a, X, "Changed.");
        let before = head(&b);
        b.git(&["update-index", mark, X]);
        b.write(X, &entry("Mine."));
        let report = blocked(&b, None, "dirty");
        assert!(detail(&report).contains(X), "{report}");
        assert_eq!(head(&b), before);
        assert_eq!(b.read(X), entry("Mine."));
    }
}

#[test]
fn untracked_file_blocks_move() {
    let (_remote, a, b) = setup();
    a.write("a.local", "theirs\n");
    a.write("dir.local/file", "theirs\n");
    a.write("plain", "theirs\n");
    a.write("deep/er/file", "theirs\n");
    a.git(&["add", "-f", "a.local", "dir.local/file"]);
    let new = publish(&a, NEW, "New.");
    let before = head(&b);
    // ignored or not, equal or above or below a path of the new commit
    for (path, at) in [
        ("a.local", "a.local"),
        ("dir.local", "dir.local"),
        ("plain/mine", "plain/mine"),
        ("deep", "deep"),
        (NEW, NEW),
    ] {
        b.write(path, "mine\n");
        let report = blocked(&b, None, "dirty");
        assert_eq!(report["paths"], Value::from(vec![at]), "{report}");
        assert_eq!(b.read(path), "mine\n");
        assert_eq!(head(&b), before);
        b.git(&["clean", "-q", "-f", "-d", "-x"]);
    }
    synced(&b);
    assert_eq!(head(&b), new);
    assert_eq!(status(&b), "");
}

#[test]
fn a_staged_file_below_a_new_file_blocks_move() {
    let (_remote, a, b) = setup();
    a.write("dir/old", "old\n");
    publish(&a, NEW, "New.");
    synced(&b);
    a.git(&["rm", "-q", "dir/old"]);
    a.write("dir", "a file now\n");
    publish(&a, NEW, "Newer.");
    let before = head(&b);
    for add in [&["add"][..], &["add", "-N"]] {
        b.write("dir/mine", "mine\n");
        b.git(&[add, &["dir/mine"]].concat());
        let report = blocked(&b, None, "dirty");
        assert!(detail(&report).contains("dir/mine"), "{report}");
        assert_eq!(b.read("dir/mine"), "mine\n");
        assert_eq!(head(&b), before);
        b.git(&["rm", "-q", "-f", "dir/mine"]);
    }
}

#[test]
fn touched_file_does_not_block() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Changed.");
    let file = fs::File::options()
        .write(true)
        .open(b.path().join(X))
        .unwrap();
    file.set_modified(std::time::SystemTime::now() - Duration::from_secs(600))
        .unwrap();
    synced(&b);
    assert_eq!(b.read(X), entry("Changed."));
}

#[test]
fn merge_in_progress_blocks_move() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Changed.");
    let before = head(&b);
    b.git(&["checkout", "-q", "-b", "side"]);
    put(&b, NEW, "New.");
    b.git(&["checkout", "-q", "master"]);
    b.git(&["merge", "-q", "--no-commit", "--no-ff", "side"]);
    let report = blocked(&b, None, "dirty");
    assert!(detail(&report).contains("merge"), "{report}");
    assert!(
        detail(&report).contains("If you did not start it"),
        "{report}"
    );
    assert_eq!(head(&b), before);
}

// runs the `git reset --soft` that a report names, to the commit it has to name
#[track_caller]
fn reset_as_told(repo: &TestRepo, report: &Value, to: &str) {
    let command = format!("git reset --soft {to}");
    assert!(detail(report).contains(&command), "{report}");
    repo.git(&["reset", "-q", "--soft", to]);
}

#[test]
fn local_rewrite_stops() {
    let (remote, _a, b) = setup();
    let pushed = put(&b, NEW, "New.");
    synced(&b);
    b.write(NEW, &entry("Newer."));
    b.git(&["commit", "-q", "-a", "--amend", "-m", "global: reword"]);
    let amended = head(&b);
    let report = blocked(&b, None, "rewritten");
    for sha in [&pushed, &amended] {
        assert!(detail(&report).contains(&sha[..8]), "{report}");
    }
    assert!(!detail(&report).contains("force"), "{report}");
    assert_eq!(head(&b), amended);
    assert_eq!(tip(&remote, &b), pushed);
    // what the amend changed becomes a commit on top of the pushed one
    assert!(detail(&report).contains("only your own change"));
    reset_as_told(&b, &report, &pushed);
    let on_top = b.commit_all("global: change a test");
    synced(&b);
    assert_eq!(tip(&remote, &b), on_top);
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), pushed);
    assert_eq!(b.read(NEW), entry("Newer."));
}

#[test]
fn local_rewrite_keeps_what_another_machine_pushed() {
    let (remote, a, b) = setup();
    let pushed = put(&b, NEW, "New.");
    synced(&b);
    synced(&a);
    let theirs = publish(&a, X, "Changed.");
    b.git(&["commit", "-q", "--amend", "-m", "global: reword"]);
    let report = blocked(&b, None, "rewritten");
    assert!(!detail(&report).contains("force"), "{report}");
    // a new message leaves nothing to commit
    reset_as_told(&b, &report, &pushed);
    assert_eq!(status(&b), "");
    synced(&b);
    assert_eq!(head(&b), theirs);
    assert_eq!(tip(&remote, &b), theirs);
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), pushed);
    assert_eq!(b.read(NEW), entry("New."));
    assert_eq!(b.read(X), entry("Changed."));
}

// commits that were only dropped come back whole, and nothing of another machine is undone
#[test]
fn a_hard_reset_is_told_to_go_forward() {
    let (remote, a, b) = setup();
    let theirs = publish(&a, NEW, "New.");
    synced(&b);
    b.git(&["reset", "-q", "--hard", "HEAD~1"]);
    let report = blocked(&b, None, "rewritten");
    let command = format!("git merge --ff-only {theirs}");
    assert!(detail(&report).contains(&command), "{report}");
    assert!(!detail(&report).contains("reset"), "{report}");
    b.git(&["merge", "-q", "--ff-only", &theirs]);
    expect(&b.cahier(&["sync"]), 0, "In step");
    assert_eq!((head(&b), tip(&remote, &b)), (theirs.clone(), theirs));
}

#[test]
fn force_pushed_origin_stops() {
    let (remote, a, b) = setup();
    publish(&a, NEW, "New.");
    synced(&b);
    let before = head(&b);
    a.git(&["commit", "-q", "--amend", "-m", "global: reword"]);
    a.git(&["push", "-q", "--force", "origin", "master"]);
    let report = blocked(&b, None, "rewritten");
    for sha in [&before, &head(&a)] {
        assert!(detail(&report).contains(&sha[..8]), "{report}");
    }
    assert!(
        detail(&report).contains("Run cahier sync --adopt"),
        "{report}"
    );
    assert_eq!(head(&b), before);
    // it stays that way, and a rewind is a rewrite too
    blocked(&b, None, "rewritten");
    a.git(&["push", "-q", "--force", "origin", "HEAD~1:master"]);
    blocked(&b, None, "rewritten");
    assert_eq!(tip(&remote, &b), a.git(&["rev-parse", "HEAD~1"]).trim_end());
}

#[test]
fn a_rewrite_on_both_sides_is_left_to_the_owner() {
    let (remote, a, b) = setup();
    put(&b, NEW, "New.");
    synced(&b);
    synced(&a);
    rewrite(&a, "global: reword");
    b.git(&["commit", "-q", "--amend", "-m", "global: another word"]);
    let before = (head(&b), tip(&remote, &b));
    let report = blocked(&b, None, "rewritten");
    assert!(detail(&report).contains("owner"), "{report}");
    for command in ["git ", "cahier ", "force"] {
        assert!(!detail(&report).contains(command), "{report}");
    }
    expect(&b.cahier(&["sync", "--adopt"]), 1, "owner");
    assert_eq!((head(&b), tip(&remote, &b)), before);
}

// amends the last commit and puts it in place of the pushed one, as only the owner does
fn rewrite(repo: &TestRepo, message: &str) -> String {
    repo.git(&["commit", "-q", "--amend", "-m", message]);
    repo.git(&["push", "-q", "--force", "origin", "master"]);
    head(repo)
}

fn subjects(repo: &TestRepo, range: &str) -> Vec<String> {
    let log = repo.git(&["log", "--reverse", "--format=%s", range]);
    log.lines().map(str::to_owned).collect()
}

#[test]
fn adopt_on_rewriting_machine() {
    let (remote, a, _b) = setup();
    put(&a, NEW, "New.");
    synced(&a);
    let new = rewrite(&a, "global: reword");
    let report = blocked(&a, None, "rewritten");
    assert!(detail(&report).contains("cahier sync --adopt"), "{report}");
    expect(&a.cahier(&["sync", "--adopt"]), 0, "In step");
    assert_eq!(state(&a)["joined_origin"], new);
    assert_eq!(head(&a), new);
    synced(&a);

    // a commit that landed on top before anybody looked is pushed
    rewrite(&a, "global: reword again");
    let on_top = put(&a, X, "Changed.");
    let report = blocked(&a, None, "rewritten");
    assert!(detail(&report).contains("cahier sync --adopt"), "{report}");
    expect(&a.cahier(&["sync", "--adopt"]), 0, "Pushed 1 commit");
    assert_eq!(tip(&remote, &a), on_top);
}

#[test]
fn adopt_on_other_machine_with_unpushed() {
    let (remote, a, b) = setup();
    let base = head(&a);
    put(&a, Y, "Changed.");
    put(&a, NEW, "New.");
    synced(&a);
    synced(&b);
    b.write("global/mine.md", &entry("Mine."));
    b.commit_all("global: add mine");
    // both pushed commits get another message
    a.git(&["reset", "-q", "--soft", &base]);
    a.commit_all("global: both in one");
    let theirs = rewrite(&a, "global: both reworded");
    blocked(&b, None, "rewritten");
    let old = head(&b);
    let out = expect(&b.cahier(&["sync", "--adopt"]), 0, "Pushed 1 commit");
    assert!(out.contains(&format!("old tip was {}", &old[..8])), "{out}");
    nothing_left(&b);
    assert_eq!(
        subjects(&b, &format!("{base}..HEAD")),
        ["global: both reworded", "global: add mine"]
    );
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), theirs);
    assert_eq!(tip(&remote, &b), head(&b));
    assert_eq!(state(&b)["joined_origin"], head(&b));
    assert_eq!(status(&b), "");
    synced(&b);
}

#[test]
fn adopt_without_unpushed_commits_moves() {
    let (remote, a, b) = setup();
    publish(&a, NEW, "New.");
    synced(&b);
    let new = rewrite(&a, "global: reword");
    expect(&b.cahier(&["sync", "--adopt"]), 0, "Moved master");
    assert_eq!(head(&b), new);
    // commits that were taken off the remote are not pushed again
    a.git(&["reset", "-q", "--hard", "HEAD~1"]);
    a.git(&["push", "-q", "--force", "origin", "master"]);
    blocked(&b, None, "rewritten");
    expect(&b.cahier(&["sync", "--adopt"]), 0, "Moved master");
    assert_eq!(head(&b), head(&a));
    let reflog = b.git(&["reflog", "-1"]);
    assert!(reflog.contains("replay"), "{reflog}");
    assert_eq!(tip(&remote, &b), head(&a));
    assert!(!b.path().join(NEW).exists());
    // with nothing rewritten it is a plain sync
    expect(&b.cahier(&["sync", "--adopt"]), 0, "In step");
}

#[test]
fn adopt_refuses_unpublished_rewrite() {
    let (remote, _a, b) = setup();
    let pushed = put(&b, NEW, "New.");
    synced(&b);
    b.git(&["commit", "-q", "--amend", "-m", "global: reword"]);
    let before = everything(&b);
    let out = b.cahier(&["sync", "--adopt", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["reason"], "rewritten");
    assert_eq!(everything(&b), before);
    assert_eq!(tip(&remote, &b), pushed);
}

#[test]
fn adopt_resolves_a_conflict_like_any_replay() {
    let (remote, a, b) = setup();
    publish(&a, NEW, "New.");
    synced(&b);
    a.write(X, &entry("Theirs."));
    a.git(&["add", "-A"]);
    let theirs = rewrite(&a, "global: reword");
    put(&b, X, "Ours.");
    let out = b.cahier(&["sync", "--adopt", "--json"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["reason"], "conflict", "{report}");
    let file = b.path().with_file_name("merged");
    fs::write(&file, entry("Both.")).unwrap();
    let out = paste(&b, &fill(&report, file.to_str().unwrap()));
    expect(&out, 0, "Pushed 1 commit");
    assert_eq!(b.read(X), entry("Both."));
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), theirs);
    assert_eq!(tip(&remote, &b), head(&b));
}

#[test]
fn head_not_on_branch_refuses() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Changed.");
    let before = head(&b);
    b.git(&["checkout", "-q", "--detach"]);
    blocked(&b, None, "head_not_on_branch");
    b.git(&["checkout", "-q", "-b", "topic"]);
    let report = blocked(&b, None, "head_not_on_branch");
    assert!(detail(&report).contains("topic"), "{report}");
    assert!(
        detail(&report).contains("If you did not check it out"),
        "{report}"
    );
    expect(&b.cahier(&["status"]), 0, "refs/heads/topic");
    assert_eq!(head(&b), before);
}

#[test]
fn a_branch_made_or_renamed_during_the_move_is_reported() {
    // neither waits for the index, unlike a checkout with -q
    for (command, master) in [("checkout -b", true), ("branch -m", false)] {
        let (_remote, a, b) = setup();
        let new = publish(&a, X, "Changed.");
        let old = head(&b);
        let rival = format!("git {command} topic > /dev/null 2>&1");
        let path = b.shim(&before("*update-ref*", &rival));
        let report = blocked(&b, Some(&path), "head_not_on_branch");
        assert!(detail(&report).contains("topic"), "{report}");
        // the branch that moved is the one checked out, and it agrees with the worktree
        if master {
            assert_eq!(b.git(&["rev-parse", "master"]).trim_end(), old);
        }
        assert_eq!(head(&b), new);
        assert_eq!(status(&b), "");
        assert_ne!(state(&b)["joined_origin"], new);
    }
}

#[test]
fn a_refused_move_is_undone() {
    let (_remote, a, b) = setup();
    a.git(&["rm", "-q", Y]);
    a.write(X, &entry("Changed."));
    let new = publish(&a, NEW, "New.");
    let old = head(&b);
    b.write("scratch.txt", "mine\n");
    b.git(&["add", "scratch.txt"]);
    let hook = b.script(
        "hooks/reference-transaction",
        "[ \"$1\" != prepared ] || ! grep -q refs/heads/",
    );
    let out = b.cahier(&["sync"]);
    expect(&out, 1, "git update-ref");
    nothing_left(&b);
    expect(&b.cahier(&["status"]), 0, "failed: git update-ref");
    assert_eq!(head(&b), old);
    assert_eq!(b.read(X), entry("The first text."));
    assert_eq!(b.read(Y), entry("Another text."));
    assert!(!b.path().join(NEW).exists());
    assert_eq!(status(&b), "A  scratch.txt\n");
    fs::remove_file(hook).unwrap();
    synced(&b);
    assert_eq!(head(&b), new);
}

#[test]
fn a_signal_waits_for_the_end_of_the_move() {
    let (_remote, a, b) = setup();
    let new = publish(&a, X, "Changed.");
    b.fifo("step");
    let path = b.shim("case \"$*\" in 'read-tree -m -u'*) read _ < .git/step;; esac");
    let mut child = b.start_env(&[("PATH", &path)], &["sync"]);
    let step = b.reached("step");
    kill(
        Pid::from_raw(child.id().try_into().unwrap()),
        Signal::SIGTERM,
    )
    .unwrap();
    drop(step);
    let ended = child.wait().unwrap();
    assert_eq!(ended.signal(), Some(Signal::SIGTERM as i32));
    nothing_left(&b);
    assert_eq!(head(&b), new);
    assert_eq!(b.read(X), entry("Changed."));
    assert_eq!(status(&b), "");
    synced(&b);
}

#[test]
fn a_held_index_is_contention() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Changed.");
    let before = head(&b);
    let lock = b.path().join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    expect(&b.cahier(&["sync"]), 3, "index.lock");
    assert_eq!(head(&b), before);
    let failure = &state(&b)["last_failure"];
    assert!(
        failure["error"].as_str().unwrap().contains("index.lock"),
        "{failure}"
    );
    assert!(failure["at"].is_string(), "{failure}");
    fs::remove_file(lock).unwrap();
    synced(&b);
    assert_eq!(state(&b)["last_failure"], Value::Null);
}

#[test]
fn a_failed_fetch_is_recorded() {
    let (remote, a, b) = setup();
    b.git(&["remote", "set-url", "origin", "/nonexistent/remote.git"]);
    let before = head(&b);
    expect(&b.cahier(&["sync", "--quiet"]), 1, "git fetch");
    let recorded = state(&b);
    assert_eq!(recorded["last_fetch"]["ok"], false, "{recorded}");
    expect(&b.cahier(&["status"]), 0, "failed");
    assert_eq!(head(&b), before);
    publish(&a, X, "Changed.");
    b.write(X, &entry("Mine."));
    b.git(&[
        "remote",
        "set-url",
        "origin",
        remote.path().to_str().unwrap(),
    ]);
    // a run that gets past the failure ends it, a stop for another reason included
    blocked(&b, None, "dirty");
    let recorded = state(&b);
    assert_eq!(recorded["last_fetch"]["ok"], true, "{recorded}");
    assert_eq!(recorded["last_failure"], Value::Null, "{recorded}");
}

#[test]
fn a_slow_fetch_ends_at_its_limit() {
    let (_remote, _a, b) = setup();
    b.git(&[
        "config",
        "remote.origin.uploadpack",
        "sleep 20; git-upload-pack",
    ]);
    let cfg = Config::load(b.path()).unwrap();
    let opts = SyncOptions {
        network_timeout: Duration::from_millis(300),
        ..SyncOptions::default()
    };
    let err = sync::run(&b.runner(), b.path(), &cfg, &opts).unwrap_err();
    assert!(format!("{err:#}").contains("timed out"), "{err:#}");
    assert_eq!(state(&b)["last_fetch"]["ok"], false);
}

#[test]
fn a_failed_push_is_recorded() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    let new = put(&b, NEW, "New.");
    let hook = b.script("hooks/pre-push", "echo 'not today' >&2; exit 1");
    expect(&b.cahier(&["sync"]), 1, "not today");
    let recorded = state(&b);
    assert_eq!(recorded["last_push"]["ok"], false, "{recorded}");
    assert_eq!(recorded["ahead"], 1);
    assert_eq!(tip(&remote, &b), before);
    fs::remove_file(hook).unwrap();
    synced(&b);
    assert_eq!(tip(&remote, &b), new);
}

#[test]
fn status_before_any_sync() {
    let (_remote, _a, b) = setup();
    put(&b, NEW, "New.");
    let out = expect(&b.cahier(&["status"]), 0, "1 ahead, 0 behind");
    assert!(out.contains("Last fetch: never"), "{out}");
    assert!(!b.path().join(".git/cahier").exists());
}

fn agent(path: &str) -> [&str; 6] {
    [
        "commit",
        "--manual",
        "-m",
        "global: record a test",
        "--",
        path,
    ]
}

// a commit does not wait for the network, and the sync that was fetching meanwhile pushes it
#[test]
fn concurrent_commit_and_sync_both_finish() {
    let (remote, _a, b) = setup();
    b.fifo("step");
    let path = b.shim(&before("fetch*", "read _ < .git/step"));
    let sync = b.start_env(&[("PATH", &path)], &["sync"]);
    let step = b.reached("step");
    b.write(NEW, &entry("New."));
    expect(&b.cahier(&agent(NEW)), 0, "committed");
    drop(step);
    expect(&sync.wait_with_output().unwrap(), 0, "Pushed 1 commit");
    assert_eq!(tip(&remote, &b), head(&b));
    assert_eq!(status(&b), "");
}

// a commit that was signing while sync moved the branch lands on top of the move
#[test]
fn a_commit_overtaken_by_a_move_builds_on_it() {
    let (remote, a, b) = setup();
    let moved = publish(&a, X, "Changed.");
    b.fifo("step");
    let path = b.shim(&before("commit-tree*", "read _ < .git/step"));
    b.write(NEW, &entry("New."));
    let commit = b.start_env(&[("PATH", &path)], &agent(NEW));
    let step = b.reached("step");
    synced(&b);
    drop(step);
    expect(&commit.wait_with_output().unwrap(), 0, "committed");
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), moved);
    assert_eq!(status(&b), "");
    synced(&b);
    assert_eq!(tip(&remote, &b), head(&b));
}

// a commit that lands between the comparison and the move is not left behind by it
#[test]
fn a_move_never_drops_a_commit() {
    let (remote, a, b) = setup();
    let theirs = publish(&a, X, "Changed.");
    let rival =
        "git update-ref HEAD \"$(git commit-tree -S 'HEAD^{tree}' -p HEAD -m 'global: rival')\"";
    let path = b.shim(&before("*update-ref*", rival));
    expect(&b.cahier_env(&[("PATH", &path)], &["sync"]), 0, "Pushed 1");
    nothing_left(&b);
    // it was empty from the start, which is no reason to drop it
    assert_eq!(b.git(&["log", "-1", "--format=%s"]), "global: rival\n");
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), theirs);
    assert_eq!(b.read(X), entry("Changed."));
    assert_eq!(status(&b), "");
    assert_eq!(tip(&remote, &b), head(&b));
}

#[test]
fn in_a_linked_worktree() {
    let (_remote, a, b) = setup();
    let new = publish(&a, X, "Changed.");
    b.git(&["checkout", "-q", "--detach"]);
    let linked: PathBuf = b.path().with_file_name("linked");
    b.git(&["worktree", "add", "-q", linked.to_str().unwrap(), "master"]);
    let out = b.cahier(&["sync", "--root", linked.to_str().unwrap()]);
    expect(&out, 0, "Moved master");
    assert_eq!(b.git(&["rev-parse", "master"]).trim_end(), new);
    assert_eq!(
        fs::read_to_string(linked.join(X)).unwrap(),
        entry("Changed.")
    );
    assert_eq!(b.read(X), entry("The first text."));
}

// everything a stopped replay has to leave alone
fn everything(repo: &TestRepo) -> [String; 4] {
    [
        repo.git(&["for-each-ref", "refs/heads"]),
        repo.git(&["ls-files", "-s"]),
        status(repo),
        repo.git(&["reflog"]),
    ]
}

// `entry` with other values of the two fields sync merges, `status` among the lines around them
fn fields(authors: &[&str], updated: &str, status: &str, text: &str) -> String {
    let authors: String = authors.iter().map(|a| format!("  - {a}\n")).collect();
    format!(
        "---\ntitle: A test entry\nkind: fact\nproject: null\ntags: [test]\nauthors:\n{authors}created: 2026-01-01\nupdated: {updated}\nstatus: {status}\n---\n\n{text}\n"
    )
}

// runs `script`, the command a conflict printed, in another directory as a shell would
fn paste(repo: &TestRepo, report: &Value) -> Output {
    let detail = detail(report);
    let command = &detail[detail.rfind("cahier sync --root").unwrap()..];
    let path = repo.script("paste", &format!("cd /\nexec {command}"));
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_cahier"));
    let path_var = format!(
        "{}:{}",
        bin.parent().unwrap().display(),
        std::env::var("PATH").unwrap()
    );
    repo.exec(&path, &[("PATH", &path_var)])
}

// the report of `command` with its first missing file filled in
fn fill(report: &Value, file: &str) -> Value {
    let filled = detail(report).replacen("=FILE", &format!("={file}"), 1);
    Value::from_iter([("detail", filled)])
}

fn conflicts(repo: &TestRepo) -> PathBuf {
    repo.path().join(".git/cahier/conflict")
}

#[test]
fn a_replay_keeps_the_message_and_the_author() {
    let (remote, a, b) = setup();
    let theirs = publish(&a, X, "Changed.");
    b.write(NEW, &entry("New."));
    b.git(&["add", "-A"]);
    // git would strip the comment and the blank lines, and a replay has to keep every byte
    let message = "global: add a test\n\n\n# kept\n\nAssisted-by: Example Editor (model-1)\n\n\n";
    b.git(&[
        "commit",
        "-q",
        "--cleanup=verbatim",
        "--author=Somebody Else <else@example.com>",
        "--date=2026-01-02T03:04:05+0545",
        "-m",
        message,
    ]);
    let second = put(&b, Y, "Changed.");
    let old = b.git(&["cat-file", "commit", "HEAD~1"]);
    // the environment of the caller names another author
    let env = [
        ("GIT_AUTHOR_NAME", "Wrong"),
        ("GIT_AUTHOR_DATE", "@1 +0000"),
    ];
    // the replay changes neither the message nor the author, and the push refuses both
    expect(&b.cahier_env(&env, &["sync"]), 1, "Blocked: 1 of the");
    nothing_left(&b);

    let new = b.git(&["cat-file", "commit", "HEAD~1"]);
    let field = |raw: &str, key: &str| {
        let (head, _) = raw.split_once("\n\n").unwrap();
        let line = head.lines().find(|line| line.starts_with(key));
        line.map(str::to_owned)
    };
    assert_eq!(field(&new, "author "), field(&old, "author "));
    assert_eq!(new.split_once("\n\n").unwrap().1, message);
    assert_eq!(field(&new, "parent "), Some(format!("parent {theirs}")));
    assert_ne!(field(&new, "gpgsig "), None);
    assert_ne!(head(&b), second);
    assert_eq!(b.read(X), entry("Changed."));
    assert_eq!(b.read(NEW), entry("New."));
    assert_eq!(status(&b), "");
    assert_eq!(tip(&remote, &b), theirs);
}

#[test]
fn frontmatter_only_conflict_resolves() {
    let (remote, a, b) = setup();
    a.write(X, &fields(&["Test Author"], "2026-01-01", "active", "One."));
    a.commit_all("global: set the fields");
    a.git(&["push", "-q", "origin", "master"]);
    b.git(&["pull", "-q", "--ff-only"]);
    let ours = ["Test Author", "vendor/model-1", "vendor/model-3"];
    a.write(X, &fields(&ours[..2], "2026-01-05", "active", "One."));
    a.commit_all("global: change the fields");
    a.git(&["push", "-q", "origin", "master"]);
    b.write(
        X,
        &fields(
            &["Test Author", ours[2]],
            "2026-01-03",
            "superseded",
            "One.\n\nMore.",
        ),
    );
    b.commit_all("global: change them too");
    synced(&b);
    // the line beside the two fields is changed by one side alone
    assert_eq!(
        b.read(X),
        fields(&ours, "2026-01-05", "superseded", "One.\n\nMore.")
    );
    assert_eq!(tip(&remote, &b), head(&b));
}

#[test]
fn body_conflict_blocks_then_take_resolves() {
    let (remote, a, b) = setup();
    let theirs = publish(&a, X, "Theirs.");
    let ours = put(&b, X, "Ours.");
    b.write("scratch.txt", "mine\n");
    let before = everything(&b);
    let report = blocked(&b, None, "conflict");
    assert_eq!(report["paths"], Value::from(vec![X]));
    assert_eq!(everything(&b), before);
    let dir = conflicts(&b).join(&ours[..8]);
    for (version, text) in [
        ("base", "The first text."),
        ("origin", "Theirs."),
        ("local", "Ours."),
    ] {
        let path = dir.join(format!("{X}.{version}"));
        assert_eq!(fs::read_to_string(path).unwrap(), entry(text));
    }

    // the command as printed names no file yet, and one of the versions is no place for the result
    expect(&paste(&b, &report), 2, "FILE");
    let inside = dir.join(format!("{X}.local"));
    let out = paste(&b, &fill(&report, inside.to_str().unwrap()));
    expect(&out, 2, "overwritten");
    assert_eq!(everything(&b), before);

    let file = b.path().with_file_name("it's merged.md");
    fs::write(&file, entry("Both.")).unwrap();
    let quoted = format!("'{}'", file.to_str().unwrap().replace('\'', "'\\''"));
    expect(&paste(&b, &fill(&report, &quoted)), 0, "Pushed 1 commit");
    assert_eq!(b.read(X), entry("Both."));
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), theirs);
    assert_eq!(tip(&remote, &b), head(&b));
    assert_eq!(state(&b)["conflict"], Value::Null);
    assert_eq!(status(&b), "?? scratch.txt\n");
    assert!(!conflicts(&b).exists());

    // nothing is left to take it for
    let again = paste(&b, &fill(&report, &quoted));
    expect(&again, 1, "nothing to replay");
    // and without the tip it was made for a take means nothing
    let arg = format!("{X}={}", file.display());
    expect(&b.cahier(&["sync", "--take", &arg]), 2, "--onto");
}

#[test]
fn second_conflict_on_same_path_takes_two() {
    let (remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    let commits = [put(&b, X, "Ours."), put(&b, X, "Ours again.")];
    let before = everything(&b);
    let file = |name: &str, text: &str| {
        let path = b.path().with_file_name(name);
        fs::write(&path, entry(text)).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let (one, two) = (file("one", "First."), file("two", "Second."));

    let first = blocked(&b, None, "conflict");
    expect(&paste(&b, &fill(&first, &one)), 1, "=FILE");
    let second = state(&b)["conflict"].clone();
    assert_eq!(second["reason"], "conflict");
    for (report, commit) in [(&first, &commits[0]), (&second, &commits[1])] {
        assert!(detail(report).contains(&commit[..8]), "{report}");
    }
    let command = format!(" --take {X}={one} --take {X}=FILE");
    assert!(detail(&second).ends_with(&command), "{second}");
    // a run of the timer in between leaves the second one as it is
    blocked(&b, None, "conflict");
    assert_eq!(state(&b)["conflict"], second);
    let origin = conflicts(&b).join(format!("{}/{X}.origin", &commits[1][..8]));
    assert_eq!(fs::read_to_string(origin).unwrap(), entry("First."));
    assert_eq!(everything(&b), before);

    expect(&paste(&b, &fill(&second, &two)), 0, "Pushed 2 commits");
    assert_eq!(b.git(&["show", &format!("HEAD~1:{X}")]), entry("First."));
    assert_eq!(b.read(X), entry("Second."));
    assert_eq!(tip(&remote, &b), head(&b));
}

#[test]
fn delete_conflict_takes_delete() {
    let (remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    b.git(&["rm", "-q", X]);
    let ours = b.commit_all("global: drop a test");
    let report = blocked(&b, None, "conflict");
    let dir = conflicts(&b).join(&ours[..8]);
    assert!(dir.join(format!("{X}.origin")).exists());
    assert!(!dir.join(format!("{X}.local")).exists());
    expect(&paste(&b, &fill(&report, "")), 0, "Pushed 1 commit");
    assert!(!b.path().join(X).exists());
    assert_eq!(tip(&remote, &b), head(&b));
}

// what somebody chose against one tip of the remote never hides what the remote got since
#[test]
fn a_take_counts_for_the_tip_it_was_made_for() {
    let (remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    let ours = put(&b, X, "Ours.");
    let report = blocked(&b, None, "conflict");
    let file = b.path().with_file_name("merged");
    fs::write(&file, entry("Both.")).unwrap();
    let theirs = publish(&a, X, "Theirs, corrected.");
    // the timer sees the new tip and a commit on top, and keeps what it said without a new replay
    let stored = state(&b)["conflict"].clone();
    put(&b, Y, "Ours.");
    let path = b.shim("case \"$*\" in *merge-tree*) exit 1;; esac");
    let later = blocked(&b, Some(&path), "conflict");
    assert_eq!(state(&b)["conflict"], stored);
    assert_eq!(detail(&later), detail(&report));
    let shown = conflicts(&b).join(format!("{}/{X}.origin", &ours[..8]));
    assert_eq!(fs::read_to_string(shown).unwrap(), entry("Theirs."));

    let out = paste(&b, &fill(&later, file.to_str().unwrap()));
    expect(&out, 1, "=FILE");
    assert_eq!(tip(&remote, &b), theirs);
    assert_eq!(b.read(X), entry("Both."));
    let first = b.git(&["rev-parse", "HEAD~1"]);
    let origin = conflicts(&b).join(format!("{}/{X}.origin", &first[..8]));
    assert_eq!(
        fs::read_to_string(origin).unwrap(),
        entry("Theirs, corrected.")
    );
}

#[test]
fn a_take_nothing_asks_for_stops() {
    let (_remote, a, b) = setup();
    publish(&a, Y, "Theirs.");
    put(&b, X, "Ours.");
    let before = everything(&b);
    let (arg, onto) = (format!("{X}="), head(&a));
    let args = ["sync", "--onto", &onto, "--take", &arg];
    expect(&b.cahier(&args), 1, "No commit conflicts");
    assert_eq!(everything(&b), before);

    // nor does the command of a conflict repeat it
    publish(&a, Y, "Theirs too.");
    put(&b, Y, "Ours.");
    let onto = head(&a);
    let args = ["sync", "--onto", &onto, "--take", &arg];
    let out = expect(&b.cahier(&args), 1, "=FILE");
    assert!(!out.contains(&arg), "{out}");
}

// the block ends with what made it, whoever took that away
#[test]
fn a_conflict_settled_by_hand_is_over() {
    let (remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    put(&b, X, "Ours.");
    blocked(&b, None, "conflict");
    // another kind of stop comes first
    b.git(&["checkout", "-q", "--detach"]);
    blocked(&b, None, "head_not_on_branch");
    b.git(&["checkout", "-q", "master"]);
    blocked(&b, None, "conflict");
    // a commit in place of the one that conflicts
    b.git(&["reset", "-q", "--hard", "HEAD~1"]);
    put(&b, X, "Ours, reworded.");
    let report = blocked(&b, None, "conflict");
    assert!(detail(&report).contains(&head(&b)[..8]), "{report}");
    b.git(&["rebase", "-q", "-X", "theirs", "origin/master"]);
    synced(&b);
    assert_eq!(b.read(X), entry("Ours, reworded."));
    assert_eq!(tip(&remote, &b), head(&b));
}

#[test]
fn a_rename_carries_the_edit_along() {
    let (remote, a, b) = setup();
    a.git(&["mv", X, "global/moved.md"]);
    a.commit_all("global: move a test");
    a.git(&["push", "-q", "origin", "master"]);
    b.write(X, &(entry("The first text.") + "\nMore.\n"));
    b.commit_all("global: extend a test");
    // what the user configured for their own merges does not count, nor does an attribute
    for (name, value) in [
        ("merge.renames", "false"),
        ("diff.renames", "false"),
        ("merge.conflictStyle", "zdiff3"),
        ("merge.default", "mine"),
        ("merge.mine.driver", "echo wrong > %A"),
    ] {
        b.git(&["config", name, value]);
    }
    synced(&b);
    assert_eq!(
        b.read("global/moved.md"),
        entry("The first text.") + "\nMore.\n"
    );
    assert!(!b.path().join(X).exists());
    assert_eq!(tip(&remote, &b), head(&b));
}

#[test]
fn a_merge_driver_does_not_decide() {
    let (_remote, a, b) = setup();
    a.write(".gitattributes", "*.md merge=union\n");
    publish(&a, Y, "Another.");
    synced(&b);
    publish(&a, X, "Theirs.");
    put(&b, X, "Ours.");
    blocked(&b, None, "conflict");
}

#[test]
fn a_binary_conflict_takes_a_file() {
    let (_remote, a, b) = setup();
    for (repo, bytes) in [(&a, "a\0a"), (&b, "b\0b")] {
        repo.write("data.bin", bytes);
        repo.commit_all("treewide: add data");
    }
    a.git(&["push", "-q", "origin", "master"]);
    let report = blocked(&b, None, "conflict");
    let file = b.path().with_file_name("merged");
    fs::write(&file, b"c\0\xff").unwrap();
    let out = paste(&b, &fill(&report, file.to_str().unwrap()));
    expect(&out, 0, "Pushed 1 commit");
    assert_eq!(fs::read(b.path().join("data.bin")).unwrap(), b"c\0\xff");
}

#[test]
fn a_file_against_a_directory_stops() {
    let (_remote, a, b) = setup();
    a.write("thing/file", "theirs\n");
    a.commit_all("treewide: add a directory");
    a.git(&["push", "-q", "origin", "master"]);
    b.write("thing", "ours\n");
    b.commit_all("treewide: add a file");
    let before = everything(&b);
    let report = blocked(&b, None, "conflict");
    assert_eq!(report["paths"], Value::from(vec!["thing"]));
    for part in [
        "a directory",
        "Rename",
        "git rebase --no-autostash origin/master",
    ] {
        assert!(detail(&report).contains(part), "no {part} in {report}");
    }
    assert!(!detail(&report).contains("--take"), "{report}");
    assert_eq!(everything(&b), before);
    // a fix on the remote's side is seen
    a.git(&["mv", "thing", "things"]);
    a.commit_all("treewide: rename a directory");
    a.git(&["push", "-q", "origin", "master"]);
    synced(&b);
    assert_eq!(b.read("thing"), "ours\n");
    assert_eq!(b.read("things/file"), "theirs\n");
}

// a take gives the content of a file, which a link would turn into one
#[test]
fn a_link_conflict_takes_nothing() {
    let (_remote, a, b) = setup();
    symlink(X, a.path().join("link")).unwrap();
    publish(&a, NEW, "New.");
    synced(&b);
    for (repo, to) in [(&a, Y), (&b, NEW)] {
        fs::remove_file(repo.path().join("link")).unwrap();
        symlink(to, repo.path().join("link")).unwrap();
        repo.commit_all("treewide: point the link elsewhere");
    }
    a.git(&["push", "-q", "origin", "master"]);
    let before = everything(&b);
    let report = blocked(&b, None, "conflict");
    assert_eq!(report["paths"], Value::from(vec!["link"]));
    assert!(!detail(&report).contains("--take"), "{report}");
    let (arg, onto) = (format!("link={}", b.path().join(X).display()), head(&a));
    let args = ["sync", "--onto", &onto, "--take", &arg];
    expect(&b.cahier(&args), 1, "a link");
    assert_eq!(everything(&b), before);
}

#[test]
fn a_commit_the_remote_has_already_is_dropped() {
    let (_remote, a, b) = setup();
    let theirs = publish(&a, X, "Same.");
    put(&b, X, "Same.");
    expect(&b.cahier(&["sync"]), 0, ", 1 already applied");
    assert_eq!(head(&b), theirs);
    assert!(b.git(&["reflog", "-1"]).contains("1 already applied"));

    // counted beside those that go out, and over a push that starts over
    publish(&a, Y, "Same.");
    put(&b, Y, "Same.");
    put(&b, NEW, "New.");
    let rival = format!(
        "[ -e .git/ran ] || {{ : > .git/ran; cd '{}' && git commit -q --allow-empty -m 'global: rival' && git push -q origin master; }}",
        a.path().display()
    );
    b.script("hooks/pre-push", &rival);
    let out = b.cahier(&["sync", "--json"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["outcome"], "pushed", "{report}");
    assert_eq!(
        (&report["commits"], &report["applied"]),
        (&1.into(), &1.into())
    );
}

#[test]
fn a_merge_commit_blocks_replay() {
    let (_remote, a, b) = setup();
    b.git(&["checkout", "-q", "-b", "side"]);
    put(&b, NEW, "New.");
    b.git(&["checkout", "-q", "master"]);
    // conflicts too, which nobody should resolve in vain
    put(&b, X, "Ours.");
    b.git(&["merge", "-q", "--no-edit", "side"]);
    publish(&a, X, "Theirs.");
    let before = everything(&b);
    let report = blocked(&b, None, "merge_commit");
    assert!(detail(&report).contains(&head(&b)[..8]), "{report}");
    assert!(
        detail(&report).contains("git rebase --no-autostash "),
        "{report}"
    );
    assert_eq!(everything(&b), before);
}

#[test]
fn replayed_tip_failing_check_not_pushed() {
    let (remote, a, b) = setup();
    a.git(&["rm", "-q", X]);
    let theirs = a.commit_all("global: drop a test");
    a.git(&["push", "-q", "origin", "master"]);
    put(&b, NEW, "See [the other](x.md).");
    let report = blocked(&b, None, "check_failed");
    assert!(detail(&report).contains("broken link"), "{report}");
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), theirs);
    assert_eq!(tip(&remote, &b), theirs);
    let fixed = put(&b, NEW, "No link.");
    synced(&b);
    assert_eq!(tip(&remote, &b), fixed);
}

#[test]
fn uncommitted_edit_blocks_replay() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    put(&b, Y, "Ours.");
    b.write(X, &entry("Mine."));
    let before = everything(&b);
    let report = blocked(&b, None, "dirty");
    assert_eq!(report["paths"], Value::from(vec![X]));
    assert_eq!(everything(&b), before);
    assert_eq!(b.read(X), entry("Mine."));
}

#[test]
fn push_race_retries() {
    let (remote, a, b) = setup();
    publish(&a, X, "Changed.");
    put(&b, NEW, "New.");
    let rival = put(&a, Y, "Changed.");
    let push = format!(
        "[ -e .git/ran ] || {{ : > .git/ran; git -C '{}' push -q origin master; }}",
        a.path().display()
    );
    b.script("hooks/pre-push", &push);
    synced(&b);
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), rival);
    assert_eq!(tip(&remote, &b), head(&b));
    let state = state(&b);
    assert_eq!(state["last_push"]["ok"], true, "{state}");
}

#[test]
fn a_push_that_keeps_losing_is_contention() {
    let (remote, a, b) = setup();
    put(&b, NEW, "New.");
    let push = format!(
        "echo >> .git/pushes; cd '{}' && git commit -q --allow-empty -m 'global: rival' && git push -q origin master",
        a.path().display()
    );
    b.script("hooks/pre-push", &push);
    expect(&b.cahier(&["sync"]), 3, "3 times");
    assert_eq!(b.read(".git/pushes"), "\n\n\n");
    assert_eq!(tip(&remote, &b), head(&a));
    assert_eq!(
        b.git(&["log", "-1", "--format=%s"]),
        "global: change a test\n"
    );
}

// a refusal that no other push explains would only repeat itself
#[test]
fn a_push_the_remote_declines_is_an_error() {
    let (remote, _a, b) = setup();
    put(&b, NEW, "New.");
    let hook = remote.path().join("hooks/pre-receive");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::copy(
        b.script("decline", "echo declined-by-test >&2; exit 1"),
        &hook,
    )
    .unwrap();
    let out = expect(&b.cahier(&["sync"]), 1, "declined-by-test");
    assert!(out.contains("[remote rejected]"), "{out}");
    assert_eq!(state(&b)["last_push"]["ok"], false);
}

#[test]
fn signing_failure_blocks_replay() {
    let (remote, a, b) = setup();
    let theirs = publish(&a, X, "Changed.");
    put(&b, NEW, "New.");
    let before = everything(&b);
    let key = b.git(&["config", "user.signingkey"]);
    b.git(&["config", "user.signingkey", "/nonexistent/key"]);
    let report = blocked(&b, None, "sign_failed");
    assert!(detail(&report).contains("/nonexistent/key"), "{report}");
    assert_eq!(everything(&b), before);
    assert_eq!(tip(&remote, &b), theirs);
    b.git(&["config", "user.signingkey", key.trim_end()]);
    synced(&b);
    assert_eq!(tip(&remote, &b), head(&b));
}

// a replay holds no lock, and the commit made meanwhile is replayed too
#[test]
fn a_commit_during_the_replay_is_replayed_too() {
    let (remote, a, b) = setup();
    let theirs = publish(&a, X, "Changed.");
    put(&b, Y, "Ours.");
    b.fifo("step");
    let path = b.shim(&before("*commit-tree*", "read _ < .git/step"));
    let sync = b.start_env(&[("PATH", &path)], &["sync"]);
    let step = b.reached("step");
    b.write(NEW, &entry("New."));
    expect(&b.cahier(&agent(NEW)), 0, "committed");
    drop(step);
    expect(&sync.wait_with_output().unwrap(), 0, "Pushed 2 commits");
    assert_eq!(b.git(&["rev-parse", "HEAD~2"]).trim_end(), theirs);
    assert_eq!(b.read(NEW), entry("New."));
    assert_eq!(status(&b), "");
    assert_eq!(tip(&remote, &b), head(&b));
}

#[test]
fn a_signal_ends_a_replay_without_a_trace() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Changed.");
    put(&b, Y, "Ours.");
    let before = everything(&b);
    b.fifo("step");
    let path = b.shim("case \"$*\" in *commit-tree*) read _ < .git/step;; esac");
    let mut child = b.start_env(&[("PATH", &path)], &["sync"]);
    let step = b.reached("step");
    let pid = Pid::from_raw(child.id().try_into().unwrap());
    kill(pid, Signal::SIGINT).unwrap();
    let ended = child.wait().unwrap();
    drop(step);
    assert_eq!(ended.signal(), Some(Signal::SIGINT as i32));
    nothing_left(&b);
    assert_eq!(everything(&b), before);
    synced(&b);
}

// a bare repository beside `remote`, added to `repo` as the remote `name`
fn mirror(remote: &Remote, repo: &TestRepo, name: &str) -> String {
    let path = remote.path().with_file_name(name);
    let path = path.to_str().unwrap();
    repo.git(&["init", "-q", "--bare", "-b", "master", path]);
    repo.git(&["remote", "add", name, path]);
    path.to_owned()
}

fn tip_at(repo: &TestRepo, path: &str) -> String {
    let out = repo.git(&["ls-remote", path, "master"]);
    out.split('\t').next().unwrap().to_owned()
}

// a git that writes the calls to a remote down in `.git/calls`
const LOG_CALLS: &str =
    "case \"$*\" in fetch*|*' push '*|ls-tree*) echo \"$*\" >> .git/calls;; esac";

// what [`LOG_CALLS`] wrote since the last look
fn calls(repo: &TestRepo) -> String {
    let path = repo.path().join(".git/calls");
    let calls = fs::read_to_string(&path).unwrap_or_default();
    fs::write(path, "").unwrap();
    calls
}

#[test]
fn mirror_records_each_remote() {
    let (remote, _a, b) = setup();
    let good = mirror(&remote, &b, "good");
    b.git(&["remote", "add", "bad", "/nonexistent/mirror.git"]);
    let new = put(&b, NEW, "New.");
    let out = expect(&b.cahier(&["sync", "--mirror"]), 0, "Pushed 1 commit");
    assert!(out.contains("Push to bad failed"), "{out}");
    assert!(!out.contains("good"), "{out}");
    assert_eq!(tip(&remote, &b), new);
    assert_eq!(tip_at(&b, &good), new);
    let recorded = state(&b);
    assert_eq!(recorded["mirrors"]["good"]["ok"], true, "{recorded}");
    assert_eq!(recorded["mirrors"]["bad"]["ok"], false, "{recorded}");
    assert_eq!(recorded["mirrors"].as_object().unwrap().len(), 2);
    let shown = expect(&b.cahier(&["status"]), 0, "Mirror failures: 1");
    assert!(shown.contains("Last push to good: "), "{shown}");
    let line = expect(&b.cahier(&["context"]), 0, "mirror failures: 1");
    assert!(line.starts_with("Sync: "), "{line}");

    // a mirror that has the tip is left alone, one that lags behind catches up with nothing new at origin
    let late = mirror(&remote, &b, "late");
    b.git(&["remote", "remove", "bad"]);
    let path = b.shim(LOG_CALLS);
    let sync = || b.cahier_env(&[("PATH", &path)], &["sync", "--mirror", "--quiet"]);
    let out = sync();
    assert_eq!((out.status.code(), text(&out).as_str()), (Some(0), ""));
    assert_eq!(tip_at(&b, &late), new);
    let calls = calls(&b);
    assert!(calls.contains("push") && !calls.contains("good"), "{calls}");
    let recorded = state(&b);
    assert_eq!(recorded["mirrors"].as_object().unwrap().len(), 2);
    assert_eq!(recorded["mirrors"]["late"]["ok"], true, "{recorded}");
}

#[test]
fn a_mirror_with_another_history_is_not_forced() {
    let (remote, _a, b) = setup();
    let path = mirror(&remote, &b, "other");
    let rival = b.git(&["commit-tree", "HEAD^{tree}", "-m", "global: rival"]);
    b.git(&[
        "push",
        "-q",
        &path,
        &format!("{}:refs/heads/master", rival.trim_end()),
    ]);
    let out = expect(
        &b.cahier(&["sync", "--mirror", "--quiet"]),
        0,
        "other failed",
    );
    assert!(!out.contains("force") && !out.contains("hint"), "{out}");
    assert_eq!(tip_at(&b, &path), rival.trim_end());
}

// a slow mirror does not hold up the other sessions
#[test]
fn a_sync_runs_while_mirrors_are_pushed() {
    let (remote, _a, b) = setup();
    mirror(&remote, &b, "slow");
    b.fifo("step");
    let path = b.shim(&before("*push*slow*", "read _ < .git/step"));
    let first = b.start_env(&[("PATH", &path)], &["sync", "--mirror"]);
    let step = b.reached("step");
    let new = put(&b, NEW, "New.");
    expect(&b.cahier(&["sync"]), 0, "Pushed 1 commit");
    drop(step);
    expect(&first.wait_with_output().unwrap(), 0, "In step");
    let recorded = state(&b);
    assert_eq!(recorded["joined_origin"], new, "{recorded}");
    assert_eq!(recorded["mirrors"]["slow"]["ok"], true, "{recorded}");
}

// what was done stands when the results of the mirrors cannot be stored
#[test]
fn a_sync_that_keeps_running_does_not_hide_the_outcome() {
    let (remote, _a, b) = setup();
    let path = mirror(&remote, &b, "slow");
    let new = put(&b, NEW, "New.");
    b.fifo("step");
    b.script(
        "hooks/pre-push",
        "case $1 in slow) read _ < .git/step || :;; esac",
    );
    let (git, root) = (b.runner(), b.path().to_owned());
    let run = std::thread::spawn(move || {
        let cfg = Config::load(&root).unwrap();
        let opts = SyncOptions {
            network_timeout: Duration::from_secs(30),
            mirror: true,
            ..SyncOptions::default()
        };
        sync::run(&git, &root, &cfg, &opts)
    });
    let step = b.reached("step");
    let lock = RepoLock::acquire_sync(&b.path().join(".git"), Duration::ZERO).unwrap();
    drop(step);
    let report = run.join().unwrap().unwrap();
    drop(lock);
    assert!(
        matches!(report.outcome, Outcome::Pushed { .. }) && report.mirrors["slow"].ok,
        "{report:?}"
    );
    assert_eq!(tip_at(&b, &path), new);
}

const CARD: &str = "projects/alpha/readme.md";

// `setup` with automatic sync on and a project card
fn automatic() -> (Remote, TestRepo, TestRepo) {
    let (remote, a, b) = setup();
    let cfg = a.read("cahier.toml");
    a.write(
        "cahier.toml",
        &cfg.replace("automatic = false", "automatic = true"),
    );
    let card = entry("The card of alpha.").replace("project: null", "project: alpha");
    a.write(CARD, &card.replace("kind: fact", "kind: status"));
    a.commit_all("treewide: sync by itself");
    a.git(&["push", "-q", "origin", "master"]);
    b.git(&["pull", "-q", "--ff-only"]);
    (remote, a, b)
}

fn commit_json(repo: &TestRepo, env: &[(&str, &str)], path: &str) -> Value {
    let args = [&["--json"], &agent(path)[..]].concat();
    let out = repo.cahier_env(env, &args);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    report
}

#[test]
fn commit_pushes_to_origin() {
    let (remote, a, b) = automatic();
    b.write(NEW, &entry("New."));
    let path = b.shim(LOG_CALLS);
    let report = commit_json(&b, &[("PATH", &path)], NEW);
    assert_eq!(report["push"], serde_json::json!({"ok": true}));
    assert_eq!(tip(&remote, &b), report["sha"].as_str().unwrap());
    // the tree was checked right before
    let calls = calls(&b);
    let (_, after) = calls.split_once("fetch").unwrap();
    assert!(!after.contains("ls-tree"), "{calls}");

    b.write(NEW, &entry("Newer."));
    let out = expect(&b.cahier(&agent(NEW)), 0, "committed");
    assert!(out.contains("Pushed to origin/master"), "{out}");

    // on top of what another machine pushed the commit is made again, and the tree is a new one
    synced(&a);
    let theirs = publish(&a, X, "Changed.");
    b.write(Y, &entry("Changed."));
    let report = commit_json(&b, &[], Y);
    assert_eq!(report["push"]["ok"], true, "{report}");
    let note = report["push"]["note"].as_str().unwrap();
    assert!(note.contains("another id"), "{report}");
    assert_ne!(report["sha"], head(&b));
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), theirs);
    assert_eq!(tip(&remote, &b), head(&b));
}

// a tree that only a replay made has not been checked by anybody
#[test]
fn commit_checks_a_replayed_tree() {
    let (remote, a, b) = automatic();
    a.git(&["rm", "-q", X]);
    let theirs = a.commit_all("global: drop a test");
    a.git(&["push", "-q", "origin", "master"]);
    b.write(NEW, &entry("See [the other](x.md)."));
    let report = commit_json(&b, &[], NEW);
    assert_eq!(report["push"]["ok"], false, "{report}");
    let error = report["push"]["blocked"].as_str().unwrap();
    assert!(error.contains("broken link"), "{report}");
    assert_eq!(tip(&remote, &b), theirs);
}

#[test]
fn commit_with_unreachable_remote_warns() {
    let (_remote, _a, b) = automatic();
    b.git(&["remote", "set-url", "origin", "/nonexistent/remote.git"]);
    let before = head(&b);
    b.write(NEW, &entry("New."));
    let out = b.cahier(&agent(NEW));
    let shown = expect(&out, 0, "Push failed: git fetch");
    assert!(shown.contains("do not commit it again"), "{shown}");
    let printed = String::from_utf8_lossy(&out.stdout);
    assert!(printed.contains(&format!("committed {}", &head(&b)[..8])));
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), before);
    b.write(NEW, &entry("Newer."));
    let report = commit_json(&b, &[], NEW);
    assert_eq!(report["push"]["ok"], false, "{report}");
    assert!(report["push"]["error"].is_string(), "{report}");
    assert!(report["push"].get("blocked").is_none(), "{report}");
    let note = report["push"]["note"].as_str().unwrap();
    assert!(note.contains("do not commit it again"), "{report}");
}

#[test]
fn commit_with_a_blocked_sync_says_what_to_do() {
    let (remote, _a, b) = automatic();
    let before = tip(&remote, &b);
    b.write(NEW, &entry(&format!("The value is {SECRET} here.")));
    let out = expect(&b.cahier(&agent(NEW)), 0, "committed");
    assert!(
        out.contains("Push blocked: The commits to push hold secrets"),
        "{out}"
    );
    for part in [
        "unless all unpushed commits, 1 in all, are your own",
        "Leave this to the owner",
        "It is pushed once this is solved",
    ] {
        assert!(out.contains(part), "no {part:?} in {out}");
    }
    assert!(!out.contains("A later sync"), "{out}");
    let warnings = out.lines().filter(|line| line.starts_with("warning: "));
    assert_eq!(warnings.count(), 2, "{out}");
    assert!(!out.contains("CAHIERTEST"), "{out}");
    assert_eq!(tip(&remote, &b), before);
    // later commits land all the same
    b.write(Y, &entry("Changed."));
    let report = commit_json(&b, &[], Y);
    assert_eq!(report["push"]["ok"], false, "{report}");
    let blocked = report["push"]["blocked"].as_str().unwrap();
    assert!(blocked.contains("2 in all"), "{report}");
    assert!(report["push"].get("error").is_none(), "{report}");
    let note = report["push"]["note"].as_str().unwrap();
    assert!(note.contains("do not commit it again"), "{report}");
}

#[test]
fn commit_is_printed_before_the_push() {
    let (_remote, _a, b) = automatic();
    b.fifo("step");
    let path = b.shim(&before("fetch*", "read _ < .git/step"));
    b.write(NEW, &entry("New."));
    let child = b.start_env(&[("PATH", &path)], &agent(NEW));
    let step = b.reached("step");
    kill(
        Pid::from_raw(child.id().try_into().unwrap()),
        Signal::SIGINT,
    )
    .unwrap();
    let out = child.wait_with_output().unwrap();
    drop(step);
    assert_eq!(out.status.signal(), Some(Signal::SIGINT as i32));
    let shown = text(&out);
    assert!(
        shown.contains(&format!("committed {}", &head(&b)[..8])),
        "{shown}"
    );
    nothing_left(&b);
}

#[test]
fn a_commit_on_another_branch_is_not_pushed() {
    let (remote, _a, b) = automatic();
    let before = tip(&remote, &b);
    // made during the move, which does not keep it out
    let path = b.shim(&before_move("git checkout -b topic > /dev/null 2>&1"));
    b.write(NEW, &entry("New."));
    let report = commit_json(&b, &[("PATH", &path)], NEW);
    assert_eq!(report["push"]["ok"], false, "{report}");
    let note = report["push"]["note"].as_str().unwrap();
    assert!(note.contains("not on master"), "{report}");
    assert!(report["push"].get("error").is_none(), "{report}");
    // renamed, so that the synced branch is gone
    b.git(&["branch", "-D", "master"]);
    b.write(NEW, &entry("Newer."));
    let path = b.shim(LOG_CALLS);
    let out = b.cahier_env(&[("PATH", &path)], &agent(NEW));
    expect(&out, 0, "not on master");
    let calls = calls(&b);
    assert!(
        !calls.contains("fetch") && !calls.contains("push"),
        "{calls}"
    );
    assert_eq!(tip(&remote, &b), before);
    assert_eq!(state(&b)["blocked"]["reason"], "head_not_on_branch");
}

fn before_move(body: &str) -> String {
    before("*update-ref*", body)
}

#[test]
fn automatic_off_skips_push() {
    let (remote, a, b) = setup();
    let before = tip(&remote, &b);
    let path = b.shim(LOG_CALLS);
    b.write(NEW, &entry("New."));
    let out = b.cahier_env(&[("PATH", &path)], &agent(NEW));
    expect(&out, 0, "Not pushed, automatic sync is off");
    assert_eq!(tip(&remote, &b), before);
    // what is known locally shows all the same
    publish(&a, X, "Changed.");
    b.git(&["fetch", "-q"]);
    let line = sync_line(&b.cahier_env(&[("PATH", &path)], &["context"]));
    assert!(line.contains("automatic sync is off"), "{line}");
    assert!(line.contains("1 ahead, 1 behind"), "{line}");
    let calls = calls(&b);
    assert!(
        !calls.contains("fetch") && !calls.contains("push"),
        "{calls}"
    );
    assert_eq!(state(&b)["last_fetch"], Value::Null);
}

// makes the last fetch of a sync old enough for `context` to fetch again
fn age(repo: &TestRepo) {
    let path = ".git/cahier/status.json";
    let mut status: Value = serde_json::from_str(&repo.read(path)).unwrap();
    status["last_fetch"]["at"] = "2026-01-02T03:04:05+00:00".into();
    repo.write(path, &status.to_string());
}

#[track_caller]
fn sync_line(out: &Output) -> String {
    let shown = expect(out, 0, "Global:\n");
    let line = shown.lines().next().unwrap().to_owned();
    assert!(line.starts_with("Sync: "), "{shown}");
    line
}

#[test]
fn context_syncs_when_fetch_is_stale() {
    let (_remote, a, b) = automatic();
    // no fetch at all counts as an old one
    let old = publish(&a, X, "One.");
    sync_line(&b.cahier(&["context"]));
    assert_eq!(head(&b), old);
    let new = publish(&a, X, "Changed.");
    // a recent fetch is enough
    let line = sync_line(&b.cahier(&["context"]));
    assert!(line.contains("ok, fetched 2"), "{line}");
    assert_eq!(head(&b), old);
    age(&b);
    let line = sync_line(&b.cahier(&["context"]));
    assert!(line.contains("0 ahead, 0 behind"), "{line}");
    assert_eq!(head(&b), new);
    assert_eq!(b.read(X), entry("Changed."));
    // a fetch by hand is none of a sync's, for `context` as for `status`
    publish(&a, X, "Changed again.");
    age(&b);
    b.git(&["fetch", "-q"]);
    expect(&b.cahier(&["status"]), 0, "Last fetch: 2026-01-02T");
    let line = sync_line(&b.cahier(&["context"]));
    assert!(line.contains("0 ahead, 0 behind"), "{line}");
}

// scanning, signing and pushing take longer than an agent should wait for its first output
#[test]
fn context_leaves_the_push_to_others() {
    let (remote, a, b) = automatic();
    let before = tip(&remote, &b);
    put(&b, NEW, &format!("The value is {SECRET} here."));
    blocked(&b, None, "secrets");
    age(&b);
    let path = b.shim(LOG_CALLS);
    let line = sync_line(&b.cahier_env(&[("PATH", &path)], &["context"]));
    assert!(line.contains("1 ahead, 0 behind"), "{line}");
    // it decided nothing about the block, which stays
    assert!(line.contains("blocked: The commits to push hold"), "{line}");
    let calls = calls(&b);
    assert!(
        calls.contains("fetch") && !calls.contains("push"),
        "{calls}"
    );
    assert_eq!(tip(&remote, &b), before);

    // nor does it replay
    let ours = head(&b);
    publish(&a, X, "Changed.");
    age(&b);
    let line = sync_line(&b.cahier(&["context"]));
    assert!(line.contains("1 ahead, 1 behind"), "{line}");
    assert_eq!(head(&b), ours);
}

#[test]
fn context_prints_when_sync_fails() {
    let (remote, _a, b) = automatic();
    b.git(&["remote", "set-url", "origin", "/nonexistent/remote.git"]);
    let path = b.shim(LOG_CALLS);
    let context = || b.cahier_env(&[("PATH", &path)], &["context", "alpha"]);
    for fetches in [1, 0] {
        let out = context();
        let line = sync_line(&out);
        assert!(line.contains("failed: git fetch"), "{line}");
        assert!(line.contains(", fetched 2"), "{line}");
        assert!(text(&out).contains("The card of alpha."), "{}", text(&out));
        // the next session does not wait for the same failure again
        assert_eq!(calls(&b).matches("fetch").count(), fetches);
    }
    // once the remote is back the failure is gone, with a commit to push as well
    b.git(&[
        "remote",
        "set-url",
        "origin",
        remote.path().to_str().unwrap(),
    ]);
    put(&b, NEW, "New.");
    age(&b);
    let line = sync_line(&context());
    assert!(line.contains("ok, ") && line.contains("1 ahead"), "{line}");
}

#[test]
fn context_does_not_wait_for_another_sync() {
    let (_remote, _a, b) = automatic();
    b.fifo("step");
    let path = b.shim(&before("fetch*", "read _ < .git/step"));
    let sync = b.start_env(&[("PATH", &path)], &["sync"]);
    let step = b.reached("step");
    let start = std::time::Instant::now();
    let line = sync_line(&b.cahier(&["context"]));
    assert!(line.contains("another sync is running, fetched"), "{line}");
    assert!(start.elapsed() < Duration::from_secs(20));
    drop(step);
    expect(&sync.wait_with_output().unwrap(), 0, "In step");
}

#[test]
fn context_reports_a_blocked_move() {
    let (_remote, a, b) = automatic();
    publish(&a, X, "Changed.");
    b.write(X, &entry("Mine."));
    let line = sync_line(&b.cahier(&["context"]));
    assert!(line.contains(&format!(" in {X}.")), "{line}");
    assert!(line.contains("0 ahead, 1 behind"), "{line}");
    assert_eq!(b.read(X), entry("Mine."));
}

// a git that fails on what only a replay calls
const NO_REPLAY: &str = "case \"$*\" in *merge-tree*) echo 'no replay' >&2; exit 128;; esac";

#[test]
fn a_conflict_from_before_a_rewrite_does_not_stop_adopt() {
    let (remote, a, b) = setup();
    publish(&a, NEW, "New.");
    synced(&b);
    let base = a.git(&["rev-parse", "HEAD~1"]);
    publish(&a, X, "Theirs.");
    put(&b, X, "Ours.");
    blocked(&b, None, "conflict");
    // the rewritten history no longer changes the file
    a.git(&["reset", "-q", "--hard", base.trim_end()]);
    put(&a, NEW, "New.");
    let theirs = rewrite(&a, "global: reword");
    blocked(&b, None, "rewritten");
    expect(&b.cahier(&["sync", "--adopt"]), 0, "Pushed 1 commit");
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), theirs);
    assert_eq!(b.read(X), entry("Ours."));
    assert_eq!(tip(&remote, &b), head(&b));
    assert_eq!(state(&b)["blocked"], Value::Null);
    assert_eq!(state(&b)["conflict"], Value::Null);
}

#[test]
fn a_conflict_of_an_adopt_keeps_its_command() {
    let (remote, a, b) = setup();
    publish(&a, NEW, "New.");
    synced(&b);
    a.write(X, &entry("Theirs."));
    a.git(&["add", "-A"]);
    let first = rewrite(&a, "global: reword");
    put(&b, X, "Ours.");
    expect(&b.cahier(&["sync", "--adopt"]), 1, " --adopt --take ");
    let stored = state(&b)["conflict"].clone();
    // neither the timer nor a second adopt replaces it, with a later commit at the remote as well
    let last = publish(&a, Y, "Theirs.");
    let path = b.shim(NO_REPLAY);
    blocked(&b, Some(&path), "conflict");
    let env = [("PATH", path.as_str())];
    expect(
        &b.cahier_env(&env, &["sync", "--adopt"]),
        1,
        " --adopt --take ",
    );
    assert_eq!(state(&b)["conflict"], stored);
    let file = b.path().with_file_name("merged");
    fs::write(&file, entry("Both.")).unwrap();
    let out = paste(&b, &fill(&stored, file.to_str().unwrap()));
    expect(&out, 0, "Pushed 1 commit");
    assert_eq!(b.read(X), entry("Both."));
    let parents = [last, first];
    for (n, parent) in parents.iter().enumerate() {
        let at = b.git(&["rev-parse", &format!("HEAD~{}", n + 1)]);
        assert_eq!(at.trim_end(), parent);
    }
    assert_eq!(tip(&remote, &b), head(&b));
    synced(&b);
}

// somebody brought the local commits to the remote in another way
#[test]
fn a_conflict_the_remote_settled_is_over() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    put(&b, X, "Ours.");
    blocked(&b, None, "conflict");
    a.git(&["fetch", "-q", b.path().to_str().unwrap(), "master"]);
    a.git(&["merge", "-q", "-X", "theirs", "--no-edit", "FETCH_HEAD"]);
    a.git(&["push", "-q", "origin", "master"]);
    expect(&b.cahier(&["sync"]), 0, "Moved master");
    assert_eq!(head(&b), head(&a));
}

#[test]
fn context_and_commit_with_a_stored_conflict() {
    let (remote, a, b) = automatic();
    let theirs = publish(&a, X, "Theirs.");
    let ours = put(&b, X, "Ours.");
    blocked(&b, None, "conflict");
    let stored = state(&b)["conflict"].clone();
    let path = b.shim(NO_REPLAY);
    let env = [("PATH", path.as_str())];
    age(&b);
    let line = sync_line(&b.cahier_env(&env, &["context"]));
    let named = format!("blocked: {} ", &ours[..8]);
    assert!(line.contains(&named) && line.contains(X), "{line}");
    assert!(line.contains("1 ahead, 1 behind"), "{line}");

    b.write(NEW, &entry("New."));
    let out = expect(&b.cahier_env(&env, &agent(NEW)), 0, "committed");
    assert!(
        out.contains(&format!("Push blocked: {}", &ours[..8])),
        "{out}"
    );
    assert!(out.contains(&format!("--take {X}=FILE")), "{out}");
    assert_eq!(state(&b)["conflict"], stored);
    assert_eq!(tip(&remote, &b), theirs);

    // settled by hand, it is gone from the line although context pushes nothing
    b.git(&["rebase", "-q", "-X", "theirs", "origin/master"]);
    age(&b);
    let line = sync_line(&b.cahier_env(&env, &["context"]));
    assert!(line.starts_with("Sync: ok, "), "{line}");
    assert!(line.contains("2 ahead, 0 behind"), "{line}");
}

#[test]
fn applied_commits_are_counted_beside_mirrors() {
    let (remote, a, b) = setup();
    let good = mirror(&remote, &b, "good");
    b.git(&["remote", "add", "bad", "/nonexistent/mirror.git"]);
    publish(&a, X, "Same.");
    put(&b, X, "Same.");
    let out = expect(&b.cahier(&["sync", "--mirror"]), 0, ", 1 already applied");
    assert!(out.contains("Push to bad failed"), "{out}");
    assert_eq!(tip_at(&b, &good), head(&a));
    publish(&a, Y, "Same.");
    put(&b, Y, "Same.");
    put(&b, NEW, "New.");
    let out = b.cahier(&["sync", "--mirror", "--json"]);
    assert_eq!(out.status.code(), Some(0), "{}", text(&out));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["outcome"], "pushed", "{report}");
    assert_eq!(report["applied"], 1, "{report}");
    assert_eq!(report["mirrors"]["good"]["ok"], true, "{report}");
    assert!(report["mirrors"]["bad"]["error"].is_string(), "{report}");
    assert_eq!(tip_at(&b, &good), head(&b));
}

#[test]
fn a_stored_conflict_outlives_other_blocks() {
    let (remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    put(&b, X, "Ours.");
    let report = blocked(&b, None, "conflict");
    let file = b.path().with_file_name("merged");
    fs::write(&file, entry("Both.")).unwrap();
    let command = fill(&report, file.to_str().unwrap());

    // the take stops for an edit, and says how to go on
    b.write(X, &entry("Being written."));
    expect(&paste(&b, &command), 1, "Then run the same command again");
    let both = state(&b);
    assert_eq!(both["blocked"]["reason"], "dirty", "{both}");
    assert_eq!(both["conflict"]["detail"], report["detail"], "{both}");
    let shown = expect(&b.cahier(&["status"]), 0, "Blocked at");
    assert!(shown.contains(detail(&report)), "{shown}");
    b.git(&["checkout", "-q", "--", X]);
    b.git(&["checkout", "-q", "--detach"]);
    blocked(&b, None, "head_not_on_branch");
    b.git(&["checkout", "-q", "master"]);

    // so the command still names the tip the file was merged with, and never hides a later text
    let theirs = publish(&a, X, "Theirs, corrected.");
    let later = blocked(&b, None, "conflict");
    assert_eq!(detail(&later), detail(&report));
    expect(&paste(&b, &command), 1, "=FILE");
    assert_eq!(tip(&remote, &b), theirs);

    // a file of the command that is gone since
    fs::remove_file(&file).unwrap();
    let out = expect(&paste(&b, &command), 2, "Write it again");
    assert!(out.contains("cahier/conflict"), "{out}");
}

#[test]
fn a_stored_conflict_outlives_a_change_of_a_later_commit() {
    let (remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    put(&b, X, "Ours.");
    put(&b, NEW, "New.");
    let report = blocked(&b, None, "conflict");
    let theirs = publish(&a, X, "Theirs, corrected.");
    b.git(&[
        "commit",
        "-q",
        "--amend",
        "-m",
        "projects: change the subject",
    ]);
    let later = blocked(&b, None, "conflict");
    assert_eq!(detail(&later), detail(&report));
    let file = b.path().with_file_name("merged");
    fs::write(&file, entry("Both.")).unwrap();
    let command = fill(&later, file.to_str().unwrap());
    expect(&paste(&b, &command), 1, "=FILE");
    assert_eq!(tip(&remote, &b), theirs);
}

#[test]
fn a_take_that_cannot_be_signed_says_how_to_go_on() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    put(&b, X, "Ours.");
    let report = blocked(&b, None, "conflict");
    let file = b.path().with_file_name("merged");
    fs::write(&file, entry("Both.")).unwrap();
    let key = b.git(&["config", "user.signingkey"]);
    b.git(&["config", "user.signingkey", "/nonexistent/key"]);
    let command = fill(&report, file.to_str().unwrap());
    expect(&paste(&b, &command), 1, "Then run the same command again");
    b.git(&["config", "user.signingkey", key.trim_end()]);
    expect(&paste(&b, &command), 0, "Pushed 1 commit");
}

#[test]
fn commit_does_not_wait_for_a_running_sync() {
    let (remote, _a, b) = automatic();
    b.fifo("step");
    let path = b.shim(&before("fetch*", "read _ < .git/step"));
    let sync = b.start_env(&[("PATH", &path)], &["sync"]);
    let step = b.reached("step");
    let start = std::time::Instant::now();
    b.write(NEW, &entry("New."));
    let out = b.cahier(&agent(NEW));
    let shown = expect(&out, 0, "Not pushed yet, another sync is running");
    assert!(shown.contains("Do not commit it again"), "{shown}");
    assert!(!shown.contains("warning"), "{shown}");
    b.write(NEW, &entry("Newer."));
    let push = commit_json(&b, &[], NEW)["push"].clone();
    assert_eq!(push["ok"], false, "{push}");
    assert!(push.get("error").is_none() && push.get("blocked").is_none());
    assert!(start.elapsed() < Duration::from_secs(25));
    drop(step);
    expect(&sync.wait_with_output().unwrap(), 0, "Pushed 2 commits");
    assert_eq!(tip(&remote, &b), head(&b));
}

#[test]
fn commit_leaves_the_file_of_another_session_alone() {
    let (_remote, a, b) = automatic();
    publish(&a, X, "Changed.");
    b.write(X, &entry("Another session writes this."));
    b.write(NEW, &entry("New."));
    let out = expect(&b.cahier(&agent(NEW)), 0, "Push blocked: ");
    assert!(
        out.contains("Leave a file of another session alone"),
        "{out}"
    );
    assert_eq!(b.read(X), entry("Another session writes this."));
}

// the commit was made again although the push failed, or is gone since the remote has its change
#[test]
fn commit_tells_that_its_id_changed() {
    let (remote, a, b) = automatic();
    publish(&a, X, "Changed.");
    let hook = remote.path().join("hooks/pre-receive");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::copy(
        b.script("decline", "echo declined-by-test >&2; exit 1"),
        &hook,
    )
    .unwrap();
    b.write(NEW, &entry("New."));
    let report = commit_json(&b, &[], NEW);
    let error = report["push"]["error"].as_str().unwrap();
    assert!(error.contains("declined-by-test"), "{report}");
    let note = report["push"]["note"].as_str().unwrap();
    assert!(note.contains("another id"), "{report}");
    assert_ne!(report["sha"], head(&b));

    fs::remove_file(hook).unwrap();
    synced(&b);
    synced(&a);
    publish(&a, Y, "Same.");
    b.write(Y, &entry("Same."));
    let report = commit_json(&b, &[], Y);
    assert_eq!(report["push"]["ok"], true, "{report}");
    let note = report["push"]["note"].as_str().unwrap();
    assert!(note.contains("left out"), "{report}");
}

// the state belongs to every worktree, and HEAD to one
#[test]
fn a_worktree_on_another_branch_blocks_nobody_else() {
    let (_remote, _a, b) = automatic();
    synced(&b);
    let linked = b.path().with_file_name("linked");
    let linked = linked.to_str().unwrap();
    b.git(&["worktree", "add", "-q", "-b", "topic", linked]);
    expect(&b.cahier(&["sync", "--root", linked]), 1, "topic");
    let line = sync_line(&b.cahier(&["context", "--root", linked]));
    assert!(line.contains("blocked: HEAD is refs/heads/topic"), "{line}");
    assert_eq!(state(&b)["blocked"], Value::Null);
    let line = sync_line(&b.cahier(&["context"]));
    assert!(line.starts_with("Sync: ok, "), "{line}");
}

// what git pull brought was shared as well, and a rewrite of it is one
#[test]
fn a_rewrite_of_commits_pulled_by_hand_is_noticed() {
    let (remote, a, b) = setup();
    synced(&b);
    publish(&a, NEW, "To be taken back.");
    b.git(&["pull", "-q", "--ff-only"]);
    a.git(&["reset", "-q", "--hard", "HEAD~1"]);
    a.git(&["push", "-q", "--force", "origin", "master"]);
    blocked(&b, None, "rewritten");
    assert_eq!(tip(&remote, &b), head(&a));
    let old = head(&b);
    let out = expect(&b.cahier(&["sync", "--adopt"]), 0, "Moved master");
    assert!(out.contains(&format!("old tip was {}", &old[..8])), "{out}");
    assert_eq!(head(&b), head(&a));
}
