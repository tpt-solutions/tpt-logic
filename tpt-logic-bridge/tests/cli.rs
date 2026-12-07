//! Runs the `tpt-logic` binary and checks its exit codes and output.

use std::path::PathBuf;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tpt-logic"))
        .args(args)
        .output()
        .expect("failed to run tpt-logic")
}

fn code(out: &Output) -> i32 {
    out.status.code().expect("terminated by a signal")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn wedge() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("contracts")
        .join("healthcare_nz_data_sovereignty.contract")
}

#[test]
fn proven_exits_zero() {
    let out = run(&[
        "check",
        wedge().to_str().unwrap(),
        "--require",
        "diagnosis_confidence >= 0.96",
        "--require",
        "data_origin == 1",
    ]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
    assert!(stdout(&out).contains("PROVEN: 2 ensures hold: C1, C2"));
}

#[test]
fn violated_exits_one_with_a_witness() {
    let out = run(&[
        "check",
        wedge().to_str().unwrap(),
        "--require",
        "diagnosis_confidence == 0.92",
        "--json",
    ]);
    assert_eq!(code(&out), 1, "{}", stdout(&out));
    let text = stdout(&out);
    assert!(text.contains("\"result\":\"violated\""), "{text}");
    assert!(text.contains("\"label\":\"C1\""), "{text}");
    assert!(text.contains("\"diagnosis_confidence\":\"0.92\""), "{text}");
}

#[test]
fn contradictory_requires_are_refused_with_exit_two() {
    let out = run(&[
        "check",
        "--nl",
        "x == 5",
        "--require",
        "x > 1",
        "--require",
        "x < 0",
        "--json",
    ]);
    assert_eq!(code(&out), 2, "{}", stdout(&out));
    assert!(stdout(&out).contains("\"result\":\"refused\""));
    assert!(stdout(&out).contains("requires are unsatisfiable"));
}

#[test]
fn natural_language_clauses_are_checked_directly() {
    let out = run(&[
        "check",
        "--nl",
        "diagnosis_confidence >= 0.95",
        "--require",
        "diagnosis_confidence == 0.96",
    ]);
    assert_eq!(code(&out), 0, "{}", stdout(&out));
}

#[test]
fn parse_errors_and_bad_usage_exit_two() {
    assert_eq!(code(&run(&["check", "--nl", "%%%"])), 2);
    assert_eq!(code(&run(&["check"])), 2);
    assert_eq!(code(&run(&["frobnicate"])), 2);
    assert_eq!(
        code(&run(&["check", wedge().to_str().unwrap(), "--bogus"])),
        2
    );
    assert_eq!(code(&run(&[])), 2);
}

#[test]
fn to_json_writes_a_contract_that_checks_the_same_way() {
    let out = run(&["to-json", "diagnosis_confidence >= 0.95; data_origin == 1"]);
    assert_eq!(code(&out), 0);
    let doc = stdout(&out);
    assert!(doc.contains("\"ensures\""), "{doc}");

    let path = std::env::temp_dir().join(format!("tpt-logic-cli-{}.contract", std::process::id()));
    std::fs::write(&path, &doc).unwrap();
    let checked = run(&[
        "check",
        path.to_str().unwrap(),
        "--require",
        "diagnosis_confidence == 0.97",
        "--require",
        "data_origin == 1",
    ]);
    let _ = std::fs::remove_file(&path);
    assert_eq!(code(&checked), 0, "{}", stdout(&checked));
}
