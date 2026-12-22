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
    "get_call_hierarchy", "get_diagnostics", "git", "publish", "go_to_definition", "health_check",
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

/// The text of a shipped seat file, read from the seats folder on disk.
fn shipped_seat_file(file: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../seats").join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// 28i 1.9 (d) B1: the shipped release-manager file parses, under its name, with exactly its six tools.
#[test]
fn the_shipped_release_manager_file_parses_with_its_six_tools() {
    let seat = parse_seat_definition(&shipped_seat_file("release-manager.md"))
        .expect("the shipped release-manager file parses");
    assert_eq!(seat.name, "release-manager");
    assert_eq!(seat.tools, ["publish", "git", "shell", "shell_wait", "files", "experience"]);
}

/// S-20 (N2): the shipped release-manager text tells the seat how a release stage's repositories are published.
#[test]
fn the_release_manager_text_names_the_stages_repositories() {
    let text = shipped_seat_file("release-manager.md");
    assert!(text.contains("repositories"), "the release-manager text does not name `repositories`");
    assert!(
        text.contains("REPOSITORIES OF A RELEASE STAGE"),
        "the release-manager text has no sentence starting `REPOSITORIES OF A RELEASE STAGE`"
    );
    let paragraph = text
        .split("\n\n")
        .find(|p| p.contains("REPOSITORIES OF A RELEASE STAGE"))
        .unwrap_or("");
    assert!(
        paragraph.contains("gate") && paragraph.contains("release"),
        "the paragraph of the release stage's repositories does not name the gate and the release:\n{paragraph}"
    );
}

/// 28i 1.9 (d) B1: `publish` is in the tool list of release-manager and of no other shipped seat.
#[test]
fn publish_is_in_the_tool_list_of_the_release_manager_only() {
    let seats = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../seats");
    let mut holders: Vec<String> = Vec::new();
    for entry in std::fs::read_dir(&seats).expect("the seats folder is readable") {
        let path = entry.expect("a seats folder entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let body = std::fs::read_to_string(&path).expect("a seat file is readable");
        let seat = parse_seat_definition(&body).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if seat.tools.iter().any(|t| t == "publish") {
            holders.push(seat.name);
        }
    }
    assert_eq!(holders, ["release-manager"], "the seats whose tools list names publish");
}

/// Collapses every run of whitespace to one space, so a sentence wrapped over two lines still reads as one.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 28i R1.1 S7: the one ATTRIBUTION line of the release-manager text says that the order stays open, nothing is pushed, main has it scrubbed and the release goes on under the same order.
#[test]
fn the_release_manager_text_says_an_attribution_finding_leaves_the_order_open() {
    let text = shipped_seat_file("release-manager.md");
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("ATTRIBUTION.")).collect();
    assert_eq!(
        lines.len(),
        1,
        "the release-manager text has {} lines starting `ATTRIBUTION.`, expected one",
        lines.len()
    );
    let line = collapse(lines[0]);
    assert!(line.contains("the order stays open"), "the ATTRIBUTION line does not say `the order stays open`:\n{line}");
    assert!(line.contains("nothing is pushed"), "the ATTRIBUTION line does not say `nothing is pushed`:\n{line}");
    assert!(line.contains("main has it scrubbed"), "the ATTRIBUTION line does not say `main has it scrubbed`:\n{line}");
    assert!(
        line.contains("the release goes on under the same order"),
        "the ATTRIBUTION line does not say `the release goes on under the same order`:\n{line}"
    );
    assert!(!line.contains("the order ends"), "the ATTRIBUTION line still says `the order ends`:\n{line}");
}

/// 28i R1.1 S7: the never-an-agent rule leaves the order open after the refusal: nothing is pushed, main has it scrubbed, and the release goes on under the same order.
#[test]
fn the_release_manager_text_leaves_the_order_open_in_its_never_an_agent_rule() {
    let text = collapse(&shipped_seat_file("release-manager.md"));
    assert!(
        text.contains("The order stays open after that refusal; nothing is pushed, main has it scrubbed, and the release goes on under the same order."),
        "the never-an-agent rule does not say `The order stays open after that refusal; nothing is pushed, main has it scrubbed, and the release goes on under the same order.`"
    );
    assert!(
        !text.contains("The order ends with that refusal and nothing is pushed."),
        "the never-an-agent rule still says `The order ends with that refusal and nothing is pushed.`"
    );
}

/// 28i R1.1 S7: main's text leaves the order open at an attribution finding (THE ORDER STAYS OPEN, hire the release manager again under the same order), and keeps the red-check order open.
#[test]
fn the_main_text_says_an_attribution_finding_leaves_the_order_open() {
    let text = collapse(&shipped_seat_file("main.md"));
    let start = text.find("(1) AN ATTRIBUTION FINDING").expect("main.md has no `(1) AN ATTRIBUTION FINDING`");
    let red = text.find("(2) A RED RELEASE CHECK").expect("main.md has no `(2) A RED RELEASE CHECK`");
    assert!(start < red, "`(1) AN ATTRIBUTION FINDING` does not come before `(2) A RED RELEASE CHECK`");
    let item1 = &text[start..red];
    assert!(
        item1.contains("THE ORDER STAYS OPEN"),
        "the attribution item does not say `THE ORDER STAYS OPEN`:\n{item1}"
    );
    assert!(
        item1.contains("you hire the release manager again under the same order"),
        "the attribution item does not say `you hire the release manager again under the same order`:\n{item1}"
    );
    assert!(
        !item1.contains("nothing is pushed and the order ends"),
        "the attribution item still says `nothing is pushed and the order ends`:\n{item1}"
    );
    assert!(
        !item1.contains("since the order has ended"),
        "the attribution item still says `since the order has ended`:\n{item1}"
    );
    assert!(
        !item1.contains("a new order that his release word opens"),
        "the attribution item still says `a new order that his release word opens`:\n{item1}"
    );
    let after = &text[red..];
    let end = after.find("HIS ONE RELEASE COMMAND").expect("main.md has no `HIS ONE RELEASE COMMAND` after item (2)");
    let item2 = &after[..end];
    assert!(
        item2.contains("THE ORDER STAYS OPEN"),
        "the red-check item (2) no longer says `THE ORDER STAYS OPEN`:\n{item2}"
    );
}
