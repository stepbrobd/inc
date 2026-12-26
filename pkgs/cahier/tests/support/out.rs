//! What a run printed and what it left in its repository

use std::fs;
use std::process::Output;

use super::TestRepo;

pub fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Both streams, for a test that looks for a fragment in either
pub fn text(out: &Output) -> String {
    stdout(out) + &String::from_utf8_lossy(&out.stderr)
}

/// Both streams of a run that has to end with `code` and print `fragment`
#[track_caller]
pub fn expect(out: &Output, code: i32, fragment: &str) -> String {
    let text = text(out);
    assert_eq!(out.status.code(), Some(code), "{text}");
    assert!(text.contains(fragment), "no {fragment:?} in {text}");
    text
}

pub fn head(repo: &TestRepo) -> String {
    repo.git(&["rev-parse", "HEAD"]).trim_end().to_owned()
}

pub fn status(repo: &TestRepo) -> String {
    repo.git(&["-c", "core.quotePath=false", "status", "--porcelain"])
}

/// Neither the lock of the index nor a scratch directory outlives a run that was not killed
#[track_caller]
pub fn nothing_left(repo: &TestRepo) {
    let left: Vec<String> = fs::read_dir(repo.path().join(".git"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name == "index.lock" || name.starts_with("cahier-commit"))
        .collect();
    assert_eq!(left, [""; 0]);
}
