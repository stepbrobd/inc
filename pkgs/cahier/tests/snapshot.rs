mod support;

use std::os::unix::fs::symlink;

use cahier::config::Config;
use cahier::git::{Git, Run};
use cahier::snapshot::Snapshot;
use support::{EMAIL, NAME, Remote, TestRepo};

fn config(repo: &TestRepo) -> Config {
    Config::load(repo.path()).unwrap()
}

// the id git prints for an object written from `input`
fn write_object(git: &Git, args: &[&str], input: &[u8]) -> String {
    let run = Run {
        input: Some(input.to_vec()),
        ..Run::default()
    };
    let out = git.out(args, run).unwrap();
    assert_eq!(out.code, 0, "{}", out.stderr);
    String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
}

#[test]
fn tree_snapshot_matches_worktree_after_commit() {
    let repo = TestRepo::new();
    repo.write("readme.md", "# Fixture\n");
    repo.write(
        "projects/alpha/readme.md",
        "---\ntitle: alpha\n---\n\nBody\n",
    );
    repo.write("projects/alpha/plans/one.md", "no final newline");
    repo.write("projects/beta/empty.md", "");
    // newlines inside the content, which the batch output must not split on
    repo.write("projects/beta/lines.md", "a\n\nb\r\n\n\n");
    repo.write("ideas/gamma/readme.md", "caf\u{e9} \u{2192}\n");
    repo.write("tools/x.md", "# Tool notes\n");
    repo.write("index.md", "| generated |\n");
    repo.write("notes.txt", "not markdown\n");
    symlink("readme.md", repo.path().join("link.md")).unwrap();
    let sha = repo.commit_all("treewide: add the fixture");
    let cfg = config(&repo);

    let work = Snapshot::from_worktree(repo.path(), &cfg).unwrap();
    for tree in ["HEAD^{tree}", sha.as_str()] {
        let snapshot = Snapshot::from_tree(&repo.runner(), tree, &cfg).unwrap();
        assert_eq!(
            snapshot.paths().collect::<Vec<_>>(),
            [
                "ideas/gamma/readme.md",
                "projects/alpha/plans/one.md",
                "projects/alpha/readme.md",
                "projects/beta/empty.md",
                "projects/beta/lines.md",
                "readme.md",
            ],
            "{tree}"
        );
        assert!(snapshot == work, "{tree}");
    }
    assert_eq!(work.bytes("projects/beta/empty.md"), Some(&b""[..]));
    assert_eq!(
        work.bytes("projects/beta/lines.md"),
        Some(&b"a\n\nb\r\n\n\n"[..])
    );
}

#[test]
fn worktree_snapshot_includes_untracked_files() {
    let repo = TestRepo::new();
    repo.write("readme.md", "# Fixture\n");
    repo.commit_all("readme: add the fixture");
    repo.write("projects/alpha/new.md", "untracked\n");
    let cfg = config(&repo);

    let work = Snapshot::from_worktree(repo.path(), &cfg).unwrap();
    let head = Snapshot::from_tree(&repo.runner(), "HEAD", &cfg).unwrap();
    assert_eq!(
        work.paths().collect::<Vec<_>>(),
        ["projects/alpha/new.md", "readme.md"]
    );
    assert_eq!(head.paths().collect::<Vec<_>>(), ["readme.md"]);
}

#[test]
fn snapshot_of_a_commit_from_a_near_one() {
    let repo = TestRepo::new();
    for path in ["same.md", "changed.md", "removed.md", "notes.txt"] {
        repo.write(path, "old\n");
    }
    let old = repo.commit_all("treewide: add the fixture");
    repo.write("changed.md", "new\n");
    repo.write("added.md", "new\n");
    repo.write("notes.txt", "new\n");
    std::fs::remove_file(repo.path().join("removed.md")).unwrap();
    let new = repo.commit_all("treewide: change the fixture");
    let (git, cfg) = (repo.runner(), config(&repo));
    let of = |commit: &str| Snapshot::from_tree(&git, commit, &cfg).unwrap();
    let files = ["added.md", "changed.md", "notes.txt", "removed.md"].map(str::to_owned);
    assert!(of(&new).at(&git, &old, &files, &cfg).unwrap() == of(&old));
}

#[test]
fn tree_snapshot_rejects_non_utf8_path() {
    let repo = TestRepo::new();
    let git = repo.runner();
    let blob = write_object(&git, &["hash-object", "-w", "--stdin"], b"text\n");
    let mut listing = format!("100644 blob {blob}\t").into_bytes();
    listing.extend_from_slice(b"caf\xe9.md\n");
    let bad = write_object(&git, &["mktree"], &listing);
    let cfg = config(&repo);

    // below a skipped directory the path is never read, as in the worktree walk
    let skipped = write_object(
        &git,
        &["mktree"],
        format!("040000 tree {bad}\ttools\n").as_bytes(),
    );
    let snapshot = Snapshot::from_tree(&git, &skipped, &cfg).unwrap();
    assert_eq!(snapshot.paths().count(), 0);

    let err = format!("{:#}", Snapshot::from_tree(&git, &bad, &cfg).unwrap_err());
    assert!(err.contains("caf\u{fffd}.md"), "{err}");
}

#[test]
fn tree_snapshot_missing_object_is_an_error() {
    let repo = TestRepo::new();
    let git = repo.runner();
    let listing = b"100644 blob 0123456789abcdef0123456789abcdef01234567\tgone.md\n";
    let tree = write_object(&git, &["mktree", "--missing"], listing);

    let err = format!(
        "{:#}",
        Snapshot::from_tree(&git, &tree, &config(&repo)).unwrap_err()
    );
    assert!(err.contains("missing"), "{err}");
    assert!(err.contains("gone.md"), "{err}");
}

#[test]
fn tree_snapshot_of_unknown_tree_is_an_error() {
    let repo = TestRepo::new();
    let err = format!(
        "{:#}",
        Snapshot::from_tree(&repo.runner(), "HEAD", &config(&repo)).unwrap_err()
    );
    assert!(err.contains("git ls-tree"), "{err}");
}

#[test]
fn test_repo_commits_are_signed_by_the_fixture_identity() {
    let repo = TestRepo::new();
    let sha = repo.commit_all("cahier: add the configuration");
    let commit = repo.git(&["cat-file", "commit", &sha]);
    assert!(
        commit.contains("\ngpgsig -----BEGIN SSH SIGNATURE-----"),
        "{commit}"
    );
    assert!(
        commit.contains(&format!("author {NAME} <{EMAIL}>")),
        "{commit}"
    );
}

#[test]
fn clones_start_at_the_remote_tip() {
    let (remote, clones) = Remote::with_clones(2);
    let tip = clones[0].git(&["ls-remote", remote.path().to_str().unwrap(), "master"]);
    let tip = tip.split('\t').next().unwrap();
    for clone in &clones {
        assert_eq!(clone.git(&["rev-parse", "HEAD"]).trim_end(), tip);
        assert!(clone.path().join("cahier.toml").is_file());
    }
    assert_ne!(clones[0].path(), clones[1].path());
}

#[test]
fn cahier_resolves_the_repository_as_its_root() {
    let repo = TestRepo::new();
    // a broken file shows which configuration the binary read, whatever CAHIER_ROOT the test inherited
    repo.write("cahier.toml", "[schema]\n");
    let out = repo.cahier(&["check"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2), "{stderr}");
    let file = repo.path().join("cahier.toml");
    assert!(
        stderr.starts_with(&format!("Invalid {}", file.display())),
        "{stderr}"
    );
}
