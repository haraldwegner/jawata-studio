//! The seat texts name showstopper, stage placement and the decision order.
//!
//! The ruling (main, 2026-12-21, audit C-B2-2 round 1 F2), word for word: "F2: plan row S1 gains
//! `project action=showstopper` (raised by whoever holds the run, at the auditor's cap, with the architect's
//! watch), `stage_place`, the DECISION order and the reading of every handed-on order as his; seat-text tests in
//! jawata-studio, red first."
//!
//! The test reads the texts that ship compiled in (`EMBEDDED_SEATS`), so a seat file changed after the build is
//! not what it reads.

use crate::conductor::EMBEDDED_SEATS;

#[test]
fn the_seat_texts_name_showstopper_stage_place_and_the_decision_order() {
    let fragments = [
        "project action=showstopper",
        "the auditor's cap",
        "architect's watch",
        "project action=stage_place",
        "DECISION order",
        "is his command, never an agent's",
        "[jawata] order <number>, given by him",
        "is not his order",
    ];
    for seat in ["main.md", "pm.md"] {
        let text = EMBEDDED_SEATS
            .iter()
            .find(|(name, _)| *name == seat)
            .map(|(_, text)| *text)
            .unwrap_or_else(|| panic!("{seat} is a row of EMBEDDED_SEATS"));
        for fragment in fragments {
            assert!(
                text.contains(fragment),
                "{seat} names the fragment `{fragment}`"
            );
        }
        assert_eq!(
            text.matches("project action=showstopper").count(),
            1,
            "{seat} holds the showstopper call exactly once"
        );
    }
}

#[test]
fn the_seat_texts_name_the_auditors_cap_as_four_rounds() {
    let fragments = [
        "the auditor's cap (four rounds: the fourth round, where the auditor says its instrument is spent)",
        "four rounds",
    ];
    for seat in ["main.md", "pm.md"] {
        let text = EMBEDDED_SEATS
            .iter()
            .find(|(name, _)| *name == seat)
            .map(|(_, text)| *text)
            .unwrap_or_else(|| panic!("{seat} is a row of EMBEDDED_SEATS"));
        for fragment in fragments {
            assert!(
                text.contains(fragment),
                "{seat} names the fragment `{fragment}`"
            );
        }
    }
}
