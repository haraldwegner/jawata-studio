//! A suite run after another suite run on one command line is allowed only when `&&` stands directly before it (28hb-159, follow-up).
//!
//! `&&` stops the chain at the first failure. Every other separator (`;`, a newline, `||`, `|`, a single `&`)
//! lets the second suite run after the first one failed, so each of them is refused.
//! A suite script is one whose own header carries `# jawata-gate: suite`. The guard reads the header of a
//! script, never its body, so these tests write a script whose first line is that header.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

use jawata_hook::guard::{judge, Verdict};

/// A folder holding one script named `name` whose header line is `header`.
fn folder_with(name: &str, header: &str) -> TestDir {
    let dir = TestDir::new("jawata-suite-and-and");
    std::fs::write(dir.join(name), format!("#!/bin/sh\n{header}\necho ran\n")).expect("the script");
    dir
}

/// The refusal reason, or None when the guard lets the command line through.
fn denied(command: &str) -> Option<String> {
    match judge(command) {
        Verdict::Deny { reason } => Some(reason),
        _ => None,
    }
}

#[test]
fn two_suite_runs_on_two_lines_without_and_and_are_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("cd {d} && ./suite.sh 4\n./suite.sh 4", d = dir.display());
    let reason = denied(&cmd).expect("two suite runs on two lines must be refused");
    assert!(reason.contains("&&"), "reason was: {reason}");
}

#[test]
fn two_suite_runs_joined_with_or_or_are_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("cd {d} && ./suite.sh 4 || ./suite.sh 4", d = dir.display());
    let reason = denied(&cmd).expect("two suite runs joined with || must be refused");
    assert!(reason.contains("&&"), "reason was: {reason}");
}

#[test]
fn a_suite_run_in_a_shell_c_string_after_a_semicolon_is_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("cd {d} && ./suite.sh 4 ; bash -c \"./suite.sh 4\"", d = dir.display());
    assert!(denied(&cmd).is_some(), "a suite run after a semicolon, inside bash -c, must be refused: {cmd}");
}

#[test]
fn two_suite_runs_joined_with_and_and_across_a_newline_are_not_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("cd {d} && ./suite.sh 4 &&\n./suite.sh 4", d = dir.display());
    assert!(denied(&cmd).is_none(), "joined with && across a newline the chain stops at the first failure: {cmd}");
}

#[test]
fn a_suite_run_in_a_shell_c_string_after_and_and_is_not_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("cd {d} && ./suite.sh 4 && bash -c \"./suite.sh 4\"", d = dir.display());
    assert!(denied(&cmd).is_none(), "joined with && inside bash -c the chain stops at the first failure: {cmd}");
}
