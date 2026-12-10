//! 28h-bugfixes T1: a seat's text may call only the tools its `tools:` list names.
//!
//! Since engine 4.6.36 a hired session sees and may call only the tools its role LISTS. A tool the
//! role text calls but the list omits is neither seen nor callable, so this test reads every shipped
//! seat and checks the two halves against each other.
//!
//! Entries of a list that start with `@` and the program's own tool names (Read, Glob, Grep, Edit,
//! Write, MultiEdit, NotebookEdit, Bash, WebSearch, WebFetch) are not published tools, and this check
//! does not read them.

use crate::seat_file::parse_seat_definition;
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

        for tool in &called {
            if !exempt.contains(tool) && !seat.tools.iter().any(|t| t == tool) {
                failures.push(format!(
                    "seat '{}' text calls {tool} but its tools: list does not name it",
                    seat.name
                ));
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

#[test]
fn the_migrated_lists_hold_their_categories() {
    const PROGRAM_OWN: &[&str] = &[
        "Read", "Glob", "Grep", "Edit", "Write", "MultiEdit", "NotebookEdit", "Bash", "WebSearch",
        "WebFetch",
    ];
    let mut lists: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (file, body) in crate::conductor::EMBEDDED_SEATS.iter() {
        let seat = parse_seat_definition(body).unwrap_or_else(|e| panic!("{file}: {e}"));
        lists.insert(seat.name.clone(), seat.tools.clone());
    }
    let list_of = |seat: &str| -> Vec<String> { lists.get(seat).cloned().unwrap_or_default() };
    let mut failures: Vec<String> = Vec::new();

    for seat in ["developer", "senior-developer"] {
        let l = list_of(seat);
        if !l.iter().any(|t| t == "@editors") {
            failures.push(format!("{seat} list lacks @editors"));
        }
        if l.iter().any(|t| t == "@readers") {
            failures.push(format!("{seat} list holds @readers"));
        }
    }

    let ux = list_of("ux");
    if !ux.iter().any(|t| t == "@readers") {
        failures.push("ux list lacks @readers".to_string());
    }
    if ux.iter().any(|t| t == "@editors") {
        failures.push("ux list holds @editors".to_string());
    }

    if !list_of("review").iter().any(|t| t == "experience") {
        failures.push("review list lacks experience".to_string());
    }
    if !list_of("report").iter().any(|t| t == "field") {
        failures.push("report list lacks field".to_string());
    }

    for (seat, l) in &lists {
        if ["developer", "senior-developer", "ux"].contains(&seat.as_str()) {
            continue;
        }
        for t in l {
            if t.starts_with('@') || PROGRAM_OWN.contains(&t.as_str()) {
                failures.push(format!("seat '{seat}' list holds '{t}', which is not a published tool"));
            }
        }
    }

    if list_of("cataloguer") != ["inspect", "search_symbols", "analyze", "experience", "get_call_hierarchy"] {
        failures.push("cataloguer list is not [inspect, search_symbols, analyze, experience, get_call_hierarchy]".to_string());
    }
    if list_of("rottenmeier") != ["experience"] {
        failures.push("rottenmeier list is not [experience]".to_string());
    }

    assert!(
        failures.is_empty(),
        "migrated seat lists are not as the categories say:\n  {}",
        failures.join("\n  ")
    );
}
