//! Two suite scripts on one command line, joined with a semicolon, are refused by the guard (28hb-159, hook half).
//!
//! A semicolon lets the second suite run after the first one failed; `&&` stops the chain at the first failure.
//! A suite script is one whose own header carries `# jawata-gate: suite`. The guard reads the header of a
//! script, never its body, so these tests write a script whose first line is that header.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

use jawata_hook::guard::{judge, Verdict};

/// A folder holding one script named `name` whose header line is `header`.
fn folder_with(name: &str, header: &str) -> TestDir {
    let dir = TestDir::new("jawata-suite-semicolon");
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
fn two_suite_runs_joined_with_a_semicolon_are_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("cd {d} && ./suite.sh 4 ; ./suite.sh 4", d = dir.display());
    let reason = denied(&cmd).expect("two suite runs joined with a semicolon must be refused");
    assert!(reason.contains("&&") && reason.contains("semicolon"), "reason was: {reason}");
}

#[test]
fn two_suite_runs_joined_with_and_and_are_not_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("cd {d} && ./suite.sh 4 && ./suite.sh 4", d = dir.display());
    assert!(denied(&cmd).is_none(), "joined with && the chain stops at the first failure: {cmd}");
}

#[test]
fn one_suite_run_followed_by_another_command_after_a_semicolon_is_not_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("cd {d} && ./suite.sh 4 ; echo done", d = dir.display());
    assert!(denied(&cmd).is_none(), "only one suite run on the line: {cmd}");
}

#[test]
fn two_suite_runs_in_a_shell_c_string_joined_with_a_semicolon_are_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("bash -c \"cd {d} && ./suite.sh 4 ; ./suite.sh 4\"", d = dir.display());
    assert!(denied(&cmd).is_some(), "a semicolon inside a bash -c string must be refused: {cmd}");
}

#[test]
fn two_runs_of_a_script_that_is_not_a_suite_script_are_not_refused() {
    let dir = folder_with("tool.sh", "# an ordinary script");
    let cmd = format!("cd {d} && ./tool.sh 4 ; ./tool.sh 4", d = dir.display());
    assert!(denied(&cmd).is_none(), "an ordinary script is not a suite script: {cmd}");
}

#[test]
fn two_suite_runs_named_inside_quotes_are_prose_and_not_refused() {
    let dir = folder_with("suite.sh", "# jawata-gate: suite");
    let cmd = format!("echo 'cd {d} && ./suite.sh 4 ; ./suite.sh 4'", d = dir.display());
    assert!(denied(&cmd).is_none(), "quoted text is not a command: {cmd}");
}
