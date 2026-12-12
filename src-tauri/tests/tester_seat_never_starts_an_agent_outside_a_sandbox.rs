//! Pins that rule 7 of seats/tester.md forbids the tester seat to start an agent program (agy, Codex, Copilot or
//! any other program that opens an agent session) outside a sandbox that hides the home folder and the temporary
//! folder, and that such a run is written down as `Phase 4` and not started (ledger row C27-114).
//!
//! The seat text is read through CARGO_MANIFEST_DIR; whitespace runs are collapsed before the substring checks,
//! and each substring has its own assert so the failure message names the one that is missing.
//!
//! Std only.

use std::fs;

fn tester_text() -> String {
    let path = format!("{}/../seats/tester.md", env!("CARGO_MANIFEST_DIR"));
    let raw = fs::read_to_string(&path).unwrap_or_else(|e| panic!("seats/tester.md must be readable: {}", e));
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_tester_seat_never_starts_an_agent_program_outside_a_sandbox_that_hides_home_and_temp() {
    let text = tester_text();
    assert!(
        text.contains("Never start the Antigravity program (agy), Codex or Copilot, or any other program that opens an agent session"),
        "seats/tester.md does not forbid starting an agent program: the substring `Never start the Antigravity program (agy), Codex or Copilot, or any other program that opens an agent session` is missing"
    );
    assert!(
        text.contains("outside a sandbox that hides the home folder and the temporary folder"),
        "seats/tester.md does not require a sandbox: the substring `outside a sandbox that hides the home folder and the temporary folder` is missing"
    );
    assert!(
        text.contains("(row C27-114)"),
        "seats/tester.md does not cite its ledger row: the substring `(row C27-114)` is missing"
    );
    assert!(
        text.contains("is written down as `Phase 4` with the reason and is not started"),
        "seats/tester.md does not say the run is written down as Phase 4: the substring `is written down as `Phase 4` with the reason and is not started` is missing"
    );
}
