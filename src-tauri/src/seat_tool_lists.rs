//! 28h-bugfixes T1: a seat's text may call only the tools its `tools:` list names.
//!
//! Since engine 4.6.36 a hired session sees and may call only the tools its role LISTS. A tool the
//! role text calls but the list omits is neither seen nor callable, so this test reads every shipped
//! seat and checks the two halves against each other.

use crate::seat_file::{parse_seat_definition, SeatKind};
use std::collections::{BTreeMap, BTreeSet};

/// The published tool names, from the engine's own published-tool-names.txt.
const PUBLISHED_TOOLS: &[&str] = &[
    "analyze", "apply_cleanup", "apply_null_annotations", "brains", "change_method_signature",
    "compile_workspace", "data", "debug", "delete_anonymous_implementation", "dependency",
    "experience", "extract", "field", "files", "find_duplicate_code", "find_field_writes",
    "find_modernization", "find_pattern_usages", "find_quality_issue", "find_references",
    "find_string_literals", "find_tests", "format", "generate", "get_at_position",
    "get_call_hierarchy", "get_diagnostics", "git", "go_to_definition", "health_check",
    "hierarchy", "hire", "hire_wait", "inline", "inspect", "load_project", "lookup", "move",
    "organize_imports", "plan_board", "plan_steps", "profile", "project", "quick_fix",
    "refactor_to_pattern", "refactoring", "refresh_workspace", "rename_symbol", "run_tests",
    "search_symbols", "shell", "shell_wait", "team", "validate_syntax",
];

/// Calls the text makes that its own `tools:` list need not name: (seat, tool, reason).
const EXEMPT_CALLS: &[(&str, &str, &str)] = &[
    ("architect", "refactoring", "the text names the plan kind a developer will run; the seat deliberately does not declare it"),
    ("chief-engineer", "refactoring", "in the menu the worker can run, not a call of this seat"),
    ("pm", "run_tests", "the text names the test manager's run and a gate step the pm declares, not a call of the pm"),
    ("test-manager", "run_tests", "the text names the gate step a hirer declares; rule 3 says the test manager does not run it"),
];

/// Text seats (kind text) whose texts call a tool while the parser forbids any tool on a text seat
/// (seat_file.rs, the text-seat-names-tools refusal). The question of how to resolve this is open.
const TEXT_SEATS_WHOSE_LIST_THE_PARSER_REFUSES: &[(&str, &str)] = &[
    ("report", "field"),
    ("review", "experience"),
];

/// The text of a seat: the part of the file after the closing `---` of its front matter.
fn text_of(file_text: &str) -> &str {
    let rest = file_text.strip_prefix("---").expect("a seat file opens with ---");
    let close = rest.find("\n---").expect("a seat file closes its front matter with ---");
    &rest[close + "\n---".len()..]
}

/// The published tools the text calls in call form: the name immediately followed by `(` and not
/// immediately preceded by a letter, digit or underscore.
fn tools_called(text: &str) -> BTreeSet<&'static str> {
    let mut called = BTreeSet::new();
    for tool in PUBLISHED_TOOLS {
        let needle = format!("{tool}(");
        let mut from = 0;
        while let Some(pos) = text[from..].find(&needle) {
            let at = from + pos;
            let preceded_by_name_char = text[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            if !preceded_by_name_char {
                called.insert(*tool);
                break;
            }
            from = at + needle.len();
        }
    }
    called
}

#[test]
fn every_seat_lists_the_tools_its_text_calls() {
    let mut failures: Vec<String> = Vec::new();
    let mut calls_by_seat: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();

    for (file, body) in crate::conductor::EMBEDDED_SEATS.iter() {
        let seat = parse_seat_definition(body).unwrap_or_else(|e| panic!("{file}: {e}"));
        let called = tools_called(text_of(body));
        let exempt: BTreeSet<&str> = EXEMPT_CALLS
            .iter()
            .filter(|(s, _, _)| *s == seat.name)
            .map(|(_, tool, _)| *tool)
            .collect();

        match seat.kind {
            SeatKind::Code => {
                for tool in &called {
                    if !exempt.contains(tool) && !seat.tools.iter().any(|t| t == tool) {
                        failures.push(format!(
                            "seat '{}' text calls {tool} but its tools: list does not name it",
                            seat.name
                        ));
                    }
                }
            }
            SeatKind::Text => {
                let expected: BTreeSet<&str> = TEXT_SEATS_WHOSE_LIST_THE_PARSER_REFUSES
                    .iter()
                    .filter(|(s, _)| *s == seat.name)
                    .map(|(_, tool)| *tool)
                    .collect();
                if called != expected {
                    failures.push(format!(
                        "text seat '{}' calls {:?} but TEXT_SEATS_WHOSE_LIST_THE_PARSER_REFUSES lists {:?}",
                        seat.name, called, expected
                    ));
                }
            }
        }
        calls_by_seat.insert(seat.name.clone(), called);
    }

    // A stale exemption row (a seat or tool the text does not call) fails.
    for (seat, tool, _reason) in EXEMPT_CALLS {
        let calls_it = calls_by_seat.get(*seat).is_some_and(|called| called.contains(tool));
        if !calls_it {
            failures.push(format!(
                "stale exemption: seat '{seat}' text does not call {tool} in call form"
            ));
        }
    }

    assert!(
        failures.is_empty(),
        "seat tool lists disagree with seat texts:\n  {}",
        failures.join("\n  ")
    );
}
