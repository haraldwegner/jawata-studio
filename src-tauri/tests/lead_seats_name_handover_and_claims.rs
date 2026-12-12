//! Pins four sentences of the lead seats (28h-bugfixes C2d F9, decision 15): seats/pm.md and
//! seats/chief-engineer.md say who makes the `team` tool's handover call and when, and that a hire
//! that changes files names them in claims.
//!
//! The seat text is read through CARGO_MANIFEST_DIR; whitespace runs are collapsed before the
//! substring checks. Std only.

use std::fs;

fn seat_text(file: &str) -> String {
    let path = format!("{}/../seats/{}", env!("CARGO_MANIFEST_DIR"), file);
    let raw = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("seats/{} must be readable: {}", file, e));
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn assert_contains(file: &str, needle: &str) {
    let text = seat_text(file);
    assert!(
        text.contains(needle),
        "seats/{} does not contain the substring `{}`",
        file,
        needle
    );
}

const HANDOVER_PM: &str = "team(action=\"handover\", hireId=<the hireId of the lead being replaced>, successorHireId=<the hireId of the running successor of the same seat; it is not hireId>)";
const HANDOVER_CE: &str = "team(action=\"handover\", hireId=<your hireId>, successorHireId=<the hireId of your successor, a running chief engineer; it is not hireId>)";
const CLAIMS: &str = "A hire that changes files names them in claims; a hire with no claims is judged by its gates only.";

#[test]
fn pm_seat_names_the_handover_call() {
    assert_contains("pm.md", HANDOVER_PM);
}

#[test]
fn pm_seat_says_a_hire_that_changes_files_names_them_in_claims() {
    assert_contains("pm.md", CLAIMS);
}

#[test]
fn chief_engineer_seat_names_the_handover_call() {
    assert_contains("chief-engineer.md", HANDOVER_CE);
}

#[test]
fn chief_engineer_seat_says_a_hire_that_changes_files_names_them_in_claims() {
    assert_contains("chief-engineer.md", CLAIMS);
}
