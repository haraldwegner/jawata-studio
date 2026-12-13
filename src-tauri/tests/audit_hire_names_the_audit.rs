//! Pins the audit-hire wording of seats/main.md, seats/pm.md and seats/spec-auditor.md
//! (sprint 28i R1.1, T101): the hire carries `audit` as an object {sprint, gate,
//! checkpoint}, and the spec-auditor audits against the baseline lines the engine writes.
//!
//! Std only. Each seat file is read through CARGO_MANIFEST_DIR; whitespace runs are
//! collapsed to single spaces before any substring check, so a phrase that wraps a line
//! still matches.

use std::fs;

/// Phrases that main.md and pm.md must both carry (Q1 to Q7).
const HIRER_PHRASES: [&str; 7] = [
    "you hire the spec-auditor with `audit` set to the sprint and the gate",
    "gate RAW_SPEC audits the spec against its raw",
    "gate SPEC_PLAN audits the plan against the signed spec",
    "gate CHECKPOINT, with the checkpoint's name, audits the built work against the signed spec",
    "starts the spec-auditor's brief with the baseline lines: `Baseline: <path> at <sha12>, signed <time>. Audit: <path> at <sha12>.`",
    "audits against those lines, never against what your brief says the baseline is",
    "you act on the sentence it gives",
];

/// Phrases that spec-auditor.md must carry (S1 to S5).
const AUDITOR_PHRASES: [&str; 5] = [
    "THE BASELINE IS THE ENGINE'S LINE, NOT THE BRIEF'S",
    "When your brief starts with `Baseline: <path> at <sha12>, signed <time>. Audit: <path> at <sha12>.`, the engine wrote that line from the project record",
    "you audit the document or the repositories named after `Audit:` against the document named after `Baseline:`, each at the version the line gives",
    "the line stands, and you say in your verdict that the brief differed",
    "A brief that starts with no such line is a plain review",
];

/// Wrong forms of the audit argument that must stay out of main.md and pm.md.
const WRONG_FORMS: [&str; 4] = [
    "audit=<sprint>/",
    "<sprint>/spec",
    "<sprint>/plan",
    "<sprint>/checkpoint/",
];

fn seat_collapsed(name: &str) -> String {
    let raw = fs::read_to_string(format!("{}/../seats/{}", env!("CARGO_MANIFEST_DIR"), name))
        .unwrap_or_else(|_| panic!("seats/{} must be readable from src-tauri", name));
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn main_and_pm_hire_the_spec_auditor_with_the_audit_the_engine_publishes() {
    for seat in ["main.md", "pm.md"] {
        let text = seat_collapsed(seat);
        let absent: Vec<&str> = HIRER_PHRASES
            .iter()
            .copied()
            .filter(|p| !text.contains(p))
            .collect();
        assert!(
            absent.is_empty(),
            "seats/{} lacks these audit-hire phrases: {:?}",
            seat,
            absent
        );
        let present: Vec<&str> = WRONG_FORMS
            .iter()
            .copied()
            .filter(|w| text.contains(w))
            .collect();
        assert!(
            present.is_empty(),
            "seats/{} names a wrong audit form (the object form is the only form): {:?}",
            seat,
            present
        );
    }
}

#[test]
fn the_spec_auditor_audits_against_the_engines_baseline_lines() {
    let text = seat_collapsed("spec-auditor.md");
    let absent: Vec<&str> = AUDITOR_PHRASES
        .iter()
        .copied()
        .filter(|p| !text.contains(p))
        .collect();
    assert!(
        absent.is_empty(),
        "seats/spec-auditor.md lacks these baseline-line phrases: {:?}",
        absent
    );
}
