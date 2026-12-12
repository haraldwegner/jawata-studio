//! Pins the seats the release flow hires to name no agent folder, no release.md and no user's
//! home path (sprint 28i R1.1 Stage 1, S5, D3a measure).
//!
//! The seat text is read through CARGO_MANIFEST_DIR; whitespace runs are collapsed to single
//! spaces before any substring check, so a marker that wraps a line still matches.
//!
//! Std only. The four seats that carried the guard path are ignored until S4 replaces that
//! sentence with the token {{jawata-hook-guard}}.

use std::fs;

const RELEASE_FLOW_SEATS: [&str; 7] = [
    "main",
    "pm",
    "test-manager",
    "tester",
    "developer",
    "senior-developer",
    "release-manager",
];

const GUARD_PATH_SEATS: [&str; 4] = ["test-manager", "tester", "developer", "senior-developer"];

const FORBIDDEN: [&str; 5] = [".claude", "release.md", "/home/", "/Users/", "C:\\Users"];

fn seat_text(name: &str) -> String {
    let path = format!("{}/../seats/{}.md", env!("CARGO_MANIFEST_DIR"), name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("seats/{}.md must be readable: {}", name, e))
}

fn collapsed(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The forbidden strings the text contains, in the order of FORBIDDEN.
fn forbidden_in(text: &str) -> Vec<&'static str> {
    let flat = collapsed(text);
    FORBIDDEN
        .iter()
        .copied()
        .filter(|needle| flat.contains(needle))
        .collect()
}

fn assert_clean(seats: &[&str]) {
    let mut found: Vec<String> = Vec::new();
    for seat in seats {
        for hit in forbidden_in(&seat_text(seat)) {
            found.push(format!("seat `{}` contains `{}`", seat, hit));
        }
    }
    assert!(
        found.is_empty(),
        "forbidden strings found in release-flow seats:\n  {}",
        found.join("\n  ")
    );
}

#[test]
fn the_release_flow_names_seven_seats_and_each_file_exists() {
    assert_eq!(RELEASE_FLOW_SEATS.len(), 7, "the release flow hires exactly seven seats");
    let mut sorted = RELEASE_FLOW_SEATS.to_vec();
    sorted.sort();
    assert_eq!(
        sorted,
        vec![
            "developer",
            "main",
            "pm",
            "release-manager",
            "senior-developer",
            "test-manager",
            "tester",
        ]
    );
    for seat in RELEASE_FLOW_SEATS {
        assert!(!seat_text(seat).is_empty(), "seats/{}.md is empty", seat);
    }
}

#[test]
fn main_pm_and_release_manager_name_no_agent_folder_and_no_home_path() {
    assert_clean(&["main", "pm", "release-manager"]);
}

#[test]
#[ignore = "red until the four guard sentences carry {{jawata-hook-guard}}: needs manager_service.rs lines 20289 and 20318 (S4 open)"]
fn the_four_seats_that_carried_the_guard_path_name_no_agent_folder() {
    assert_clean(&GUARD_PATH_SEATS);
}

#[test]
fn the_helper_finds_each_forbidden_string_in_a_text_that_holds_it() {
    for needle in FORBIDDEN {
        let text = format!("before {} after", needle);
        assert_eq!(
            forbidden_in(&text),
            vec![needle],
            "the helper must find `{}` alone",
            needle
        );
    }
    let token_only = "run the hook guard {{jawata-hook-guard}} bracket with cargo";
    assert!(
        forbidden_in(token_only).is_empty(),
        "the token text must find nothing"
    );
}
