mod support;

use std::os::unix::fs::symlink;

use cahier::config::Config;
use cahier::git::Git;
use cahier::snapshot::Snapshot;
use support::TestRepo;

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
    let cfg = Config::load(repo.path()).unwrap();

    let work = Snapshot::from_worktree(repo.path(), &cfg).unwrap();
    for tree in ["HEAD^{tree}", sha.as_str()] {
        let snapshot = Snapshot::from_tree(&Git::new(repo.path()), tree, &cfg).unwrap();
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
