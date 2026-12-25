//! The `eval` example over the search fixture

mod support;

use std::path::{Path, PathBuf};
use std::process::Output;

use serde_json::Value;
use support::TestRepo;

const ROWS: &str = "retryLimit\tprojects/alpha/client_options.md\t100\t0\n\
                    lantern\tprojects/alpha/pkgs/tool/colors.md\t300\t0\n\
                    lantern\tprojects/alpha/timeouts.md\t0\t1\n";

// cargo builds the examples of a test run next to the binary, and names no variable for them
fn example() -> PathBuf {
    let path = Path::new(env!("CARGO_BIN_EXE_cahier")).with_file_name("examples/eval");
    assert!(
        path.exists(),
        "{} is missing, build it with --examples",
        path.display()
    );
    path
}

fn eval(rows: &str, args: &[&str]) -> Output {
    let repo = TestRepo::new();
    support::copy_fixture("search", &repo);
    repo.write("pairs.tsv", rows);
    repo.command(example())
        .args(["pairs.tsv", "--root", "."])
        .args(args)
        .output()
        .unwrap()
}

fn stdout(out: Output) -> String {
    let err = String::from_utf8(out.stderr).unwrap();
    assert_eq!((out.status.code(), err.as_str()), (Some(0), ""));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn eval_reports_recall_and_baseline() {
    let out = stdout(eval(ROWS, &[]));
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "rows 3");
    assert!(lines.contains(&"recall@1 0.33"), "{out}");
    assert!(lines.contains(&"recall@8 0.67"), "{out}");
    assert!(lines.contains(&"empty 0.00, baseline 0.33"), "{out}");
    let median = lines.iter().find(|line| line.starts_with("bytes median "));
    assert!(median.unwrap().ends_with(", baseline 100"), "{out}");
}

#[test]
fn eval_json_has_the_same_numbers() {
    let out: Value = serde_json::from_str(&stdout(eval(ROWS, &["--json"]))).unwrap();
    assert_eq!(out["rows"], 3);
    let recall = out["find"]["recall"].as_array().unwrap();
    assert!((recall[2].as_f64().unwrap() - 2.0 / 3.0).abs() < 1e-9);
    assert_eq!(out["baseline"]["recall"], Value::Null);
    assert_eq!(out["baseline"]["bytes_median"], 100);
    assert_eq!(out["baseline"]["bytes_p90"], 300);
}

#[test]
fn eval_optional_columns() {
    // the rank in the baseline, `--in`, and the lines that a hit has to fall in
    let rows = "attempts\tprojects/alpha/retry_limits.md\t\t\t2\tprojects/alpha/retry_limits.md\t15-19\n\
                attempts\tprojects/alpha/retry_limits.md\t\t\t0\tprojects/alpha/retry_limits.md\t90-99\n";
    let out = stdout(eval(rows, &[]));
    for line in [
        "recall@1 0.50, baseline 0.00",
        "recall@3 0.50, baseline 0.50",
        "recall@8 0.50, baseline 0.50",
    ] {
        assert!(out.lines().any(|found| found == line), "{out}");
    }
    // no row says how large the results of the baseline were
    assert!(!out.contains("bytes median 0"), "{out}");
    let bytes = out.lines().find(|line| line.starts_with("bytes median"));
    assert!(!bytes.unwrap().contains("baseline"), "{out}");
}

#[test]
fn eval_rejects_a_broken_row() {
    let out = eval("retryLimit\tprojects/alpha/client_options.md\n", &[]);
    assert_ne!(out.status.code(), Some(0));
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(err.contains("line 1"), "{err}");
    // a row may be private
    assert!(!err.contains("retryLimit"), "{err}");
}
