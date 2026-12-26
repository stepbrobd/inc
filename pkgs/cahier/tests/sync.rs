//! `sync` and `status` in clones of a bare repository in a temporary directory

mod support;

use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::Output;

use nix::sys::signal::{Signal, kill};
use nix::unistd::Pid;
use serde_json::Value;
use support::{Remote, TestRepo, expect, head, nothing_left, status, stdout, text, today};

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

// wherever the text is, and whatever the repository says about it
#[test]
fn a_secret_is_found_wherever_it_is() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    let stopped = |what: &str| {
        blocked(&b, None, "secrets");
        assert_eq!(tip(&remote, &b), before, "{what}");
        b.git(&["reset", "-q", "--hard", &before]);
        b.git(&["clean", "-q", "-f", "-d"]);
    };
    put(&b, NEW, &format!("A line with {SECRET} gitleaks:allow"));
    stopped("a comment that allows it");
    let sha = put(&b, NEW, &format!("The value is {SECRET} here."));
    b.write(".gitleaksignore", &format!("{sha}:{NEW}:test-secret:13\n"));
    stopped("an ignore file");
    b.write("data.bin", &format!("a\0b\n{SECRET}\n"));
    b.commit_all("treewide: add data");
    stopped("a binary file");
    b.git(&["checkout", "-q", "-b", "side"]);
    put(&b, NEW, "New.");
    b.git(&["checkout", "-q", "master"]);
    put(&b, X, "Changed.");
    b.git(&["merge", "-q", "--no-commit", "side"]);
    put(&b, "global/merged.md", SECRET);
    stopped("a merge");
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
    b.commit_all("treewide: break the rules");
    let report = blocked(&b, None, "secrets");
    assert!(detail(&report).contains("did not finish"), "{report}");

    b.git(&["rm", "-q", ".gitleaks.toml"]);
    b.commit_all("treewide: drop the rules");
    let report = blocked(&b, None, "secrets");
    assert!(detail(&report).contains(".gitleaks.toml"), "{report}");
    assert_eq!(tip(&remote, &b), before);
}

// the rules that count are those of the commit to push, whatever the worktree has
#[test]
fn a_push_waits_for_uncommitted_rules() {
    let (remote, _a, b) = setup();
    let before = tip(&remote, &b);
    put(&b, NEW, &format!("The value is {SECRET} here."));
    b.write(".gitleaks.toml", &RULES.replace("CAHIERTEST", "OTHER"));
    let report = blocked(&b, None, "dirty");
    assert_eq!(report["paths"], Value::from(vec![".gitleaks.toml"]));
    b.git(&["checkout", "-q", "--", ".gitleaks.toml"]);
    blocked(&b, None, "secrets");
    b.git(&["reset", "-q", "--hard", &before]);

    b.write("cahier.toml", &(b.read("cahier.toml") + "\n# an edit\n"));
    b.write(NEW, &entry("New."));
    expect(&b.cahier(&agent(NEW)), 0, "committed");
    let report = blocked(&b, None, "dirty");
    assert!(detail(&report).contains("cahier.toml"), "{report}");
    assert_eq!(tip(&remote, &b), before);
    b.commit_all("cahier: change the rules");
    synced(&b);
    assert_eq!(tip(&remote, &b), head(&b));
}

#[test]
fn a_push_is_checked_by_the_rules_it_was_replayed_on() {
    let (remote, a, b) = setup();
    let rules = a.read("cahier.toml");
    let without = rules.replacen("  \"fact\",\n", "", 1);
    assert_ne!(rules, without);
    a.write("cahier.toml", &without);
    a.git(&["rm", "-q", X, Y]);
    let theirs = a.commit_all("treewide: drop a kind");
    a.git(&["push", "-q", "origin", "master"]);
    put(&b, NEW, "New.");
    blocked(&b, None, "check_failed");
    assert_eq!(tip(&remote, &b), theirs);
}

#[test]
fn a_root_below_the_top_is_not_synced() {
    let (remote, _a, b) = automatic();
    let before = tip(&remote, &b);
    b.write("global/cahier.toml", &b.read("cahier.toml"));
    b.write("global/.gitleaks.toml", RULES);
    b.commit_all("global: change a test");
    let root = b.path().join("global");
    let root = ["--root", root.to_str().unwrap()];
    let wrong = "is not the top of its git worktree";
    expect(&b.cahier(&["sync", root[0], root[1]]), 1, wrong);
    expect(&b.cahier(&["context", root[0], root[1]]), 0, wrong);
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
    b.write("dir/mine", "mine\n");
    b.git(&["add", "dir/mine"]);
    blocked(&b, None, "dirty");
    assert_eq!(b.read("dir/mine"), "mine\n");
    assert_eq!(head(&b), before);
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
    expect(&b.cahier(&["sync", "--adopt"]), 1, "");
    assert_eq!((head(&b), tip(&remote, &b)), (amended, pushed.clone()));
    // what the amend changed becomes a commit on top of the pushed one
    reset_as_told(&b, &report, &pushed);
    let on_top = b.commit_all("global: change a test");
    synced(&b);
    assert_eq!(tip(&remote, &b), on_top);
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), pushed);
    assert_eq!(b.read(NEW), entry("Newer."));
}

#[test]
fn force_pushed_origin_stops() {
    let (_remote, a, b) = setup();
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
    // it stays that way
    blocked(&b, None, "rewritten");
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
    // the old tip has the new one below it, and is no move that landed
    let lock = b.path().join(".git/refs/heads/master.lock");
    fs::write(&lock, "").unwrap();
    expect(&b.cahier(&["sync", "--adopt"]), 1, "git update-ref");
    assert_eq!((head(&b), status(&b)), (new, String::new()));
    fs::remove_file(lock).unwrap();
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
fn an_index_that_cannot_be_replaced_undoes_the_move() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Changed.");
    // the directory of the index is closed after the files are written and open again for the undo
    let path = b.shim(
        "case \"$*\" in 'read-tree -m -u'*) chmod 755 .git
[ -e .git/ran ] || { : > .git/ran; \"$REAL\" \"$@\"; chmod 555 .git; exit 0; };; esac",
    );
    let out = b.cahier_env(&[("PATH", &path)], &["sync"]);
    fs::set_permissions(b.path().join(".git"), fs::Permissions::from_mode(0o755)).unwrap();
    expect(&out, 1, "Cannot replace");
    assert_eq!(b.read(X), entry("The first text."));
    assert_eq!(status(&b), "");
    nothing_left(&b);
}

#[test]
fn a_move_that_stops_half_way_says_so() {
    let (_remote, a, b) = setup();
    a.write("shut/file", "theirs\n");
    let new = publish(&a, X, "Changed.");
    let (old, shut) = (head(&b), b.path().join("shut"));
    fs::create_dir(&shut).unwrap();
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o555)).unwrap();
    let report = blocked(&b, None, "dirty");
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(report["paths"], Value::from(vec![X]));
    for sha in [&old[..8], &new[..8]] {
        assert!(detail(&report).contains(sha), "{report}");
    }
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
    let dir = bin.parent().unwrap().display();
    let path_var = format!("{dir}:{}", std::env::var("PATH").unwrap());
    repo.command(path).env("PATH", path_var).output().unwrap()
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

// the block ends with what made it, whoever took that away
#[test]
fn a_conflict_settled_by_hand_is_over() {
    let (remote, a, b) = setup();
    publish(&a, X, "Theirs.");
    put(&b, X, "Ours.");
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
    assert!(!detail(&report).contains("--take"), "{report}");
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
fn mirrors_are_pushed_and_never_forced() {
    let (remote, _a, b) = setup();
    let (good, other) = (mirror(&remote, &b, "good"), mirror(&remote, &b, "other"));
    let rival = b.git(&["commit-tree", "HEAD^{tree}", "-m", "global: rival"]);
    let to = format!("{}:refs/heads/master", rival.trim_end());
    b.git(&["push", "-q", &other, &to]);
    let new = put(&b, NEW, "New.");
    let out = expect(&b.cahier(&["sync", "--mirror"]), 0, "Pushed 1 commit");
    assert!(out.contains("Push to other failed"), "{out}");
    assert_eq!((tip(&remote, &b), tip_at(&b, &good)), (new.clone(), new));
    assert_eq!(tip_at(&b, &other), rival.trim_end());
    let recorded = state(&b)["mirrors"].clone();
    assert_eq!(recorded["good"]["ok"], true, "{recorded}");
    assert_eq!(recorded["other"]["ok"], false, "{recorded}");
    // what the last push left there is no answer, since somebody may have taken it back
    b.git(&["-C", &good, "update-ref", "refs/heads/master", "HEAD^"]);
    b.cahier(&["sync", "--mirror"]);
    assert_eq!(tip_at(&b, &good), head(&b));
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
    let report = commit_json(&b, &[], NEW);
    assert_eq!(report["push"], serde_json::json!({"ok": true}));
    assert_eq!(tip(&remote, &b), report["sha"].as_str().unwrap());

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
    let printed = stdout(&out);
    assert!(printed.contains(&format!("committed {}", &head(&b)[..8])));
    assert_eq!(b.git(&["rev-parse", "HEAD~1"]).trim_end(), before);
}

#[test]
fn a_commit_on_another_branch_is_not_pushed() {
    let (remote, _a, b) = automatic();
    let pushed = tip(&remote, &b);
    // made during the move, which does not keep it out
    let path = b.shim(&before(
        "*update-ref*",
        "git checkout -b topic > /dev/null 2>&1",
    ));
    b.write(NEW, &entry("New."));
    let report = commit_json(&b, &[("PATH", &path)], NEW);
    assert_eq!(report["push"]["ok"], false, "{report}");
    let note = report["push"]["note"].as_str().unwrap();
    assert!(note.contains("not on master"), "{report}");
    assert!(report["push"].get("error").is_none(), "{report}");
    assert_eq!(tip(&remote, &b), pushed);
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

// what git pull brought was shared as well, and a rewrite of it is one
#[test]
fn a_rewrite_of_commits_pulled_by_hand_is_noticed() {
    // the first sync of a clone notices it as well
    for first in [false, true] {
        let (remote, a, b) = setup();
        if !first {
            synced(&b);
        }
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
}

#[test]
fn a_rewrite_on_both_sides_is_left_to_the_owner() {
    let (remote, a, b) = setup();
    publish(&a, NEW, "New.");
    synced(&b);
    let theirs = rewrite(&a, "global: reword");
    b.git(&[
        "commit",
        "-q",
        "--amend",
        "-m",
        "global: reword it otherwise",
    ]);
    let ours = head(&b);
    let report = blocked(&b, None, "rewritten");
    assert!(detail(&report).contains("The owner"), "{report}");
    expect(&b.cahier(&["sync", "--adopt"]), 1, "The owner");
    assert_eq!((head(&b), tip(&remote, &b)), (ours, theirs));
}

#[test]
fn a_take_nothing_asks_for_stops() {
    let (remote, a, b) = setup();
    let theirs = publish(&a, X, "Theirs.");
    let ours = put(&b, Y, "Ours.");
    let take = format!("{Y}=");
    let args = ["sync", "--onto", &theirs, "--take", &take];
    expect(&b.cahier(&args), 1, "No commit conflicts on");
    assert_eq!((head(&b), tip(&remote, &b)), (ours, theirs));
}

// git branch -m does not wait for the index, so sync names the branch that moved in place of its own
#[test]
fn a_branch_renamed_during_the_move_is_named() {
    let (_remote, a, b) = setup();
    publish(&a, X, "Changed.");
    let path = b.shim(
        "case \"$*\" in 'read-tree -m -u'*) \"$REAL\" \"$@\"; \"$REAL\" branch -m master other; exit 0;; esac",
    );
    let out = b.cahier_env(&[("PATH", &path)], &["sync"]);
    expect(&out, 1, "in place of refs/heads/master");
}

// ours holds what somebody took back, and a plain push would bring it to the remote again
#[test]
fn a_remote_rewound_after_the_fetch_stays_rewound() {
    let (remote, a, b) = setup();
    publish(&a, NEW, "To be taken back.");
    synced(&b);
    put(&b, X, "Changed.");
    let old = a.git(&["rev-parse", "HEAD~1"]).trim_end().to_owned();
    let rewind = format!("push -q --force origin {old}:master");
    let path = b.shim(&before(
        "*push*",
        &format!("\"$REAL\" -C '{}' {rewind}", a.path().display()),
    ));
    blocked(&b, Some(&path), "rewritten");
    assert_eq!(tip(&remote, &b), old);
}

#[test]
fn rules_edited_only_during_a_commit_do_not_count() {
    let (remote, _a, b) = automatic();
    let before_push = tip(&remote, &b);
    let rules = b.read("cahier.toml");
    b.write(
        "cahier.toml",
        &rules.replacen("  \"fact\",\n", "  \"fact\",\n  \"other\",\n", 1),
    );
    b.write(NEW, &entry("New.").replacen("kind: fact", "kind: other", 1));
    let path = b.shim(&before(
        "*commit-tree*",
        "\"$REAL\" checkout -q -- cahier.toml",
    ));
    let out = b.cahier_env(&[("PATH", &path)], &agent(NEW));
    expect(&out, 0, "Push blocked");
    assert_eq!(tip(&remote, &b), before_push);
}

// origin may hold a commit of plain git that nobody checked, and a mirror is another forge
#[test]
fn a_mirror_gets_nothing_unchecked() {
    let (remote, a, b) = setup();
    let good = mirror(&remote, &b, "good");
    synced(&b);
    b.cahier(&["sync", "--mirror"]);
    let before = tip_at(&b, &good);
    publish(&a, NEW, &format!("The value is {SECRET} here."));
    let out = text(&b.cahier(&["sync", "--mirror"]));
    assert!(out.contains("Push to good failed"), "{out}");
    assert!(
        out.contains("test-secret") && !out.contains(SECRET),
        "{out}"
    );
    assert_eq!(tip_at(&b, &good), before);
}

#[test]
fn an_undo_keeps_what_was_saved_meanwhile() {
    let (_remote, a, b) = setup();
    b.write(".git/info/exclude", "global/*\n");
    a.git(&["rm", "-q", Y]);
    publish(&a, X, "Changed.");
    b.script(
        "hooks/reference-transaction",
        &format!("[ \"$1\" = prepared ] && grep -q refs/heads/ || exit 0\necho mine > {Y}\nexit 1"),
    );
    let out = b.cahier(&["sync"]);
    expect(&out, 1, Y);
    assert_eq!(b.read(Y), "mine\n");
}

// both change how gitleaks reads the log of git
#[test]
fn display_settings_do_not_reach_the_scan() {
    let (_remote, _a, b) = setup();
    b.git(&["config", "diff.noprefix", "true"]);
    b.git(&["config", "format.pretty", "oneline"]);
    let sha = put(&b, NEW, &format!("The value is {SECRET} here."));
    let report = blocked(&b, None, "secrets");
    assert_eq!(report["paths"], Value::from(vec![NEW]));
    assert!(detail(&report).contains(&sha[..8]), "{report}");
}
