//! D22 (Sprint 28h): the tools nobody drives. A tool the engine publishes and nothing reaches is built
//! and invisible: "wired" means a driver reaches it. This module is the check, and it is TEST-ONLY: it
//! produces nothing the product runs. It keeps true a fact about the seat files, and says which tool
//! turns it false.
//!
//! ## Where the eleven come from
//!
//! D22's eleven were MEASURED, not chosen: the 28f brainstorm, section "The tools nobody drives", counted
//! the tools published by the built v4.1.0 engine that nothing of ours named, matching STRICTLY (a quoted
//! string in code, or a backticked name in `seats/` and `skills/`; plain-word matches were discarded
//! because `move`, `format`, `field`, `data` and `project` are English and Rust words). It found:
//! `analyze`, `dependency`, `find_duplicate_code`, `find_field_writes`, `find_modernization`,
//! `find_pattern_usages`, `find_string_literals`, `go_to_definition`, `hierarchy`, `refresh_workspace`,
//! `validate_syntax`. [`THE_ELEVEN`] is that list. `find_tests`, `get_at_position` and `health_check` are
//! not in it: the first two were added as drivers by this slice because a seat's job needs them, and
//! `health_check` is named by a quoted string in the studio's resident probe (the hook's observer judge,
//! which named it too, was deleted in 28h D57 (d)). They are additions, not the contract.
//!
//! ## What "driven" means here: the same strict reading, for every tool
//!
//! The project's own strict reader is [`verbs_named`] (a backticked name written as a call or alone).
//! A tool is driven when
//!
//! - a seat file writes it in backticks AND that seat carries it in its own `tools:` list (the seat is
//!   told to reach for it and is allowed to), or its `tools:` list is empty, which makes it a stance the
//!   host agent executes with the host's own tools (a text seat such as `report`); or
//! - a seat that DECIDES which tool an instruction names (the chief engineer, the pm) writes it in
//!   backticks, and the worker, which RUNS the instruction, carries it (the instruction chain); or
//! - a quoted string in the studio's own code names it as a step the product runs ([`ROWS`]).
//!
//! The eleven are held to one more condition: their driver sentence carries the marker `(D22)` and an
//! exact phrase, so a seat that merely says "never use `find_tests`" is not a driver.
//!
//! ## What is true about `load_project`
//!
//! No seat names or carries it. The engine's own messages DO tell an agent to call it
//! (`ErrorInfo.projectNotLoaded`, "No project loaded. Call load_project first.", `ErrorInfo.java:178`),
//! and the engine loads a project at boot only when the project path setting is set
//! (`JawataApplication.autoLoadProjectFromEnv`, `JawataApplication.java:180-183`; otherwise it logs that it
//! is "waiting for load_project call"). Calling it re-installs the workspace, and on a studio-managed
//! resident it dropped four of five loaded projects, so no seat is told to. It is therefore ACCEPTED as
//! undriven by a seat, with the reason below, and the test pins that the accepted set is exactly that.

use std::collections::BTreeSet;

use crate::conductor::EMBEDDED_SEATS;
use crate::engine_floor::{surface_verbs, verbs_named};

/// D22's eleven, as measured at v4.1.0 (see the module doc).
pub const THE_ELEVEN: [&str; 11] = [
    "analyze",
    "dependency",
    "find_duplicate_code",
    "find_field_writes",
    "find_modernization",
    "find_pattern_usages",
    "find_string_literals",
    "go_to_definition",
    "hierarchy",
    "refresh_workspace",
    "validate_syntax",
];

/// A tool a product step drives, named by a quoted string in the studio's own code.
pub struct Row {
    pub tool: &'static str,
    /// The file the string is in, relative to `src-tauri`.
    pub file: &'static str,
    /// The text that must be in that file.
    pub evidence: &'static str,
}

/// Tools driven by a product step rather than a seat.
pub const ROWS: &[Row] = &[
    Row {
        tool: "health_check",
        file: "src/runtime_manager.rs",
        evidence: r#""params": { "name": "health_check", "arguments": {} }"#,
    },
    // 28h Stage 27 (z30): the rules the studio deploys to every client tell a client with no jawata chat to collect a hire's report with
    // `hire_wait`; that deployed instruction is what reaches the tool, since only the chat receives a report as a turn.
    Row {
        tool: "hire_wait",
        file: "src/manager_service.rs",
        evidence: r#"## Hires — collect the report with `hire_wait`"#,
    },
    // 28h D57 (c), C26: the Seats page's model lists, brain check and test run, and the discovery after a deploy, are the engine's
    Row {
        tool: "brains",
        file: "src/manager_service.rs",
        evidence: r#"call_tool_json(&server.url, &server.token, "brains", arguments.clone(), timeout_secs)"#,
    },
];

/// Tools no seat drives, by decision, and why. The test pins this set so it cannot grow quietly.
pub const ACCEPTED_UNDRIVEN: &[(&str, &str)] = &[(
    "load_project",
    "calling it re-installs the workspace (on a studio-managed resident it dropped four of five loaded \
     projects), so no seat is told to; the engine loads a project at boot when its project path setting \
     is set (JawataApplication.java:180-183), and the engine's own error text does tell an agent to call \
     it (ErrorInfo.java:178)",
)];

/// The tools a seat file's front matter lists, and whether it has a `tools:` line at all.
fn tools_line(seat_text: &str) -> Option<BTreeSet<String>> {
    seat_text.lines().find_map(|l| l.strip_prefix("tools:")).map(|rest| {
        rest.trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .collect()
    })
}

/// The tools a seat file's front matter carries.
fn tools_of(seat_text: &str) -> BTreeSet<String> {
    tools_line(seat_text).unwrap_or_default()
}

/// Whether the seat can reach `tool`: it lists it, or it lists NOTHING (`tools: []`), which is a stance
/// the host agent executes with the host's own tools (the front-door shape of a text seat such as
/// `report`), so what the stance writes in backticks is what the host agent is told to call.
fn reaches(seat_text: &str, tool: &str) -> bool {
    tools_line(seat_text).is_some_and(|set| set.is_empty() || set.contains(tool))
}

/// The seats whose job is to DECIDE which tool an instruction names; the worker runs what they write.
const INSTRUCTION_GIVERS: &[&str] = &["chief-engineer.md", "pm.md"];
const INSTRUCTION_RUNNER: &str = "developer.md";

/// Who drives `tool` under the strict reading, over `seats` (name, text). `Some((namer, carrier))`.
pub fn strict_driver(seats: &[(&str, &str)], tool: &str, universe: &BTreeSet<String>) -> Option<(String, String)> {
    for (name, text) in seats {
        if !verbs_named(text, universe).contains(tool) {
            continue;
        }
        if reaches(text, tool) {
            return Some((name.to_string(), name.to_string()));
        }
        if INSTRUCTION_GIVERS.contains(name) {
            let runner = seats.iter().find(|(n, _)| *n == INSTRUCTION_RUNNER);
            if runner.is_some_and(|(_, t)| tools_of(t).contains(tool)) {
                return Some((name.to_string(), INSTRUCTION_RUNNER.to_string()));
            }
        }
    }
    None
}

fn embedded() -> Vec<(&'static str, &'static str)> {
    EMBEDDED_SEATS.iter().map(|(n, t)| (*n, *t)).collect()
}

/// The text of a file a [`Row`] cites.
fn text_of(file: &str) -> &'static str {
    match file {
        "src/runtime_manager.rs" => include_str!("runtime_manager.rs"),
        "src/manager_service.rs" => include_str!("manager_service.rs"),
        _ => "",
    }
}

/// Published tools nothing reaches under the strict reading, less the product steps and the accepted set.
pub fn undriven() -> BTreeSet<String> {
    let universe = surface_verbs();
    let seats = embedded();
    universe
        .iter()
        .filter(|t| {
            strict_driver(&seats, t, &universe).is_none()
                && !ROWS.iter().any(|r| r.tool == t.as_str())
                && !ACCEPTED_UNDRIVEN.iter().any(|(a, _)| *a == t.as_str())
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_published_tool_is_left_without_a_driver() {
        let left = undriven();
        assert!(left.is_empty(), "published engine tools that nothing reaches (D22): {left:?}");
    }

    #[test]
    fn every_product_row_says_something_the_code_says() {
        for row in ROWS {
            assert!(
                text_of(row.file).contains(row.evidence),
                "the row for {} cites {} but it does not carry: {}",
                row.tool,
                row.file,
                row.evidence
            );
        }
    }

    /// The eleven, each with the seat that writes it and the phrase that makes it a step. A seat that
    /// says "never use `find_tests`" carries none of these phrases, so a negative sentence is no driver.
    const PHRASES: &[(&str, &str, &str)] = &[
        ("analyze", "chief-engineer.md", "change is `analyze(kind=change_impact)`"),
        ("dependency", "chief-engineer.md", "hierarchy, `dependency` for a build file's"),
        ("find_duplicate_code", "architect.md", "(D22): `find_duplicate_code` over the scope a change"),
        ("find_field_writes", "chief-engineer.md", "argument; `find_field_writes` finds every place"),
        ("find_modernization", "architect.md", "read; `find_modernization` names the code that could adopt"),
        ("find_pattern_usages", "chief-engineer.md", "of; `find_pattern_usages` finds where a type"),
        ("find_string_literals", "chief-engineer.md", "spelling: `find_string_literals` finds the code that emits"),
        ("go_to_definition", "debugger.md", "there, and `go_to_definition` follows a call"),
        ("hierarchy", "chief-engineer.md", "state, `hierarchy` for moving a member up or down"),
        ("refresh_workspace", "pm.md", "exists, call `refresh_workspace` once and repeat"),
        ("validate_syntax", "chief-engineer.md", "next instruction, `validate_syntax` on that file answers"),
    ];

    #[test]
    fn the_spec_eleven_are_each_driven_by_a_real_seat_step() {
        let universe = surface_verbs();
        let seats = embedded();
        assert_eq!(PHRASES.len(), THE_ELEVEN.len());
        for tool in THE_ELEVEN {
            let (_, seat, phrase) = PHRASES.iter().find(|(t, _, _)| *t == tool).unwrap_or_else(|| panic!("no phrase for {tool}"));
            let text = seats.iter().find(|(n, _)| n == seat).map(|(_, t)| *t).unwrap_or_default();
            let flat = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(flat(text).contains(&flat(phrase)), "{tool}: {seat} must carry the step `{phrase}`");
            assert!(text.contains("(D22)"), "{tool}: {seat} carries no (D22) marker");
            let (namer, carrier) = strict_driver(&seats, tool, &universe).unwrap_or_else(|| panic!("{tool} has no strict driver"));
            assert_eq!(&namer, seat, "{tool}: the seat that writes it");
            // dependency and hierarchy change code: the chief engineer decides, the worker runs.
            let expected_carrier = if matches!(tool, "dependency" | "hierarchy") { "developer.md" } else { *seat };
            assert_eq!(carrier, expected_carrier, "{tool}: the seat that carries it");
        }
    }

    /// 28h z107 and z110: a seat is told to do a thing and must hold the tool that does it. The two writers of code are told to record
    /// what each new member is for, and the pm is ordered to check the plan's pending steps before it touches the engine.
    #[test]
    fn a_seat_holds_the_tool_of_what_it_is_told_to_do() {
        let seats = embedded();
        for (seat, tool) in [("developer.md", "experience"), ("senior-developer.md", "experience"), ("pm.md", "plan_steps")] {
            let text = seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
            assert!(reaches(text, tool), "{seat} must hold {tool}");
        }
    }

    /// 28h z139: both seats that write a plan are told that a change request is written only after the person signed it off.
    #[test]
    fn the_seats_that_write_a_plan_do_not_write_a_change_request_unsigned() {
        let seats = embedded();
        for seat in ["pm.md", "main.md"] {
            let text = seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
            assert!(text.contains("A CHANGE REQUEST IS NOT YOURS TO WRITE (28h z139)"), "{seat} does not carry the rule");
        }
    }

    /// 28h z31: a worker that runs things holds jawata's shell, because its own is switched off; no lead holds it.
    #[test]
    fn the_workers_that_run_things_hold_jawatas_shell_and_no_lead_does() {
        let seats = embedded();
        let text = |name: &str| seats.iter().find(|(n, _)| *n == name).map(|(_, t)| *t).unwrap_or_default();
        for worker in ["developer.md", "senior-developer.md", "test-writer.md", "tester.md", "debugger.md", "profiler.md", "architect.md", "ux.md"] {
            assert!(tools_of(text(worker)).contains("shell"), "{worker} does not hold the shell tool");
            assert!(text(worker).contains("YOUR SHELL IS JAWATA'S"), "{worker} is not told its own shell is off");
        }
        for lead in ["main.md", "pm.md", "chief-engineer.md", "test-manager.md"] {
            assert!(!tools_of(text(lead)).contains("shell"), "{lead} is a lead and holds a shell");
        }
    }

    /// 28h Stage 28 (i): the pm enters its sprint plan into the engine as plan steps before its first hire, and the rule is one line.
    #[test]
    fn the_pm_enters_its_sprint_plan_with_plan_steps_before_its_first_hire() {
        let seats = embedded();
        let pm = seats.iter().find(|(n, _)| *n == "pm.md").map(|(_, t)| *t).unwrap_or_default();
        let heading = "ENTER YOUR PLAN BEFORE YOUR FIRST HIRE (28h Stage 28 (i)).";
        let last = "your report starts with the plan's standing.";
        assert!(pm.contains(heading), "pm.md does not carry the heading");
        assert!(pm.contains("plan_steps(action=\"enter\""), "pm.md does not name plan_steps(action=\"enter\"");
        assert!(pm.contains("a step that waits for the person has person=true and no check"), "pm.md does not say how a waiting step is entered");
        assert!(pm.contains(last), "pm.md does not carry the closing sentence");
        assert!(pm.lines().any(|l| l.contains(heading) && l.contains(last)), "the heading and the closing sentence are not on one line");
    }

    /// 28h-bugfixes H30 (his word 2026-12-05, "jawata is the agent"), which replaced 28h Stage 28 (j): a role that runs commands starts a long one
    /// in the background and ends its turn, and jawata gives it the end as its next turn; the old "run in the foreground" rule is gone from every
    /// role. The set of roles that run commands is computed from each file's own tools, so a new one is held to the rule without a name here.
    #[test]
    fn every_role_that_runs_commands_starts_a_long_one_in_the_background_and_ends_its_turn() {
        let superseded = "RUN IN THE FOREGROUND (28h Stage 28 (j))";
        let current = "END YOUR TURN (28h-bugfixes H30";
        let roles: Vec<(&str, &str)> = embedded().into_iter().filter(|(n, _)| n.ends_with(".md")).collect();
        let still_foreground: Vec<&str> = roles.iter().filter(|(_, text)| text.contains(superseded)).map(|(n, _)| *n).collect();
        assert!(still_foreground.is_empty(), "these roles still carry the superseded foreground rule: {}", still_foreground.join(", "));
        let running: Vec<&(&str, &str)> = roles.iter().filter(|(_, text)| tools_of(text).contains("shell")).collect();
        assert!(!running.is_empty(), "no role runs commands, so the test would pass by finding none");
        let lacking: Vec<&str> = running.iter().filter(|(_, text)| !text.contains(current)).map(|(n, _)| *n).collect();
        assert!(lacking.is_empty(), "these roles run commands and lack the background line: {}", lacking.join(", "));
    }

    /// 28h Stage 28, ruled 2026-11-28: after a red run the failed tests run alone, and the full suite only once all of them passed.
    #[test]
    fn the_roles_that_order_test_runs_fix_and_run_failed_tests_alone_before_the_full_suite() {
        let seats = embedded();
        for name in ["pm.md", "test-manager.md"] {
            let text = seats.iter().find(|(n, _)| *n == name).map(|(_, t)| *t).unwrap_or_default();
            let line = text.lines().find(|l| l.starts_with("WHEN A RUN FAILS, FIX AND RUN EACH FAILED TEST ALONE UNTIL IT PASSES"));
            assert!(line.is_some_and(|l| l.contains("only after every failed test has passed alone")), "{name} lacks the rule for a failed run");
        }
    }

    /// 28h z86: every seat answers first and says how it knows; main replies before its first research call, and the pm hires a
    /// measurement out without reading code first.
    #[test]
    fn every_seat_answers_first_and_says_how_it_knows() {
        let seats = embedded();
        for (name, text) in seats.iter().filter(|(n, _)| n.ends_with(".md")) {
            assert!(text.contains("ANSWER FIRST, AND SAY HOW YOU KNOW (28h z86)"), "{name} does not carry the rule");
        }
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        assert!(text_of("main.md").contains("Your first reply comes before your first research call."), "main");
        assert!(text_of("pm.md").contains("is hired out to the test manager at once, without reading code first."), "pm");
    }

    /// 28h-bugfixes 2e W5 (D13 item 3 (a)): a hire is no longer given the person's global instruction file, which held jawata's rule for
    /// reading Java (jawata's tools first, a text search only with a declared reason). Every role that holds one of jawata's readers of Java
    /// carries that rule in its own text. The set is computed from each file's own tools, so a new such role is held to it without a name
    /// here; main is not hired and keeps the global file.
    #[test]
    fn every_role_that_reads_java_with_jawatas_tools_carries_the_reading_rule() {
        let rule = "READ JAVA WITH THE JAWATA TOOLS YOU HOLD (28h-bugfixes 2e W5).";
        let declaration = "`jawata-fallback: <why jawata cannot answer this one>`";
        let readers = ["inspect", "search_symbols", "find_references", "analyze", "get_call_hierarchy"];
        let roles: Vec<(&str, &str)> = embedded().into_iter().filter(|(n, _)| n.ends_with(".md") && *n != "main.md").collect();
        let reading: Vec<&(&str, &str)> = roles.iter().filter(|(_, text)| readers.iter().any(|tool| tools_of(text).contains(*tool))).collect();
        assert!(reading.len() >= 10, "only {} roles were found to read Java with jawata's tools, so the test would pass by finding few", reading.len());
        let lacking: Vec<&str> = reading.iter().filter(|(_, text)| !(text.contains(rule) && text.contains(declaration))).map(|(n, _)| *n).collect();
        assert!(lacking.is_empty(), "these roles read Java with jawata's tools and lack the reading rule: {}", lacking.join(", "));
        let elsewhere: Vec<&str> = roles.iter().filter(|role| !reading.contains(role) && role.1.contains(rule)).map(|(n, _)| *n).collect();
        assert!(elsewhere.is_empty(), "these roles hold none of jawata's readers of Java and carry the rule all the same: {}", elsewhere.join(", "));
    }

    /// 28h-bugfixes 2e W8 (D13 item 4): a worker reads only what its instruction needs. The chief engineer's instruction names the code by
    /// its full name and line range and quotes the plan lines its worker needs, never "read X"; the two developer seats read a member or
    /// a line range, and a whole type only where the instruction says so.
    #[test]
    fn the_chief_engineer_names_the_code_and_the_developers_read_only_that() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        let chief = text_of("chief-engineer.md");
        let rule = chief.lines().find(|l| l.starts_with("NAME THE CODE AND QUOTE THE PLAN, NEVER \"READ X\" (28h-bugfixes 2e W8)."));
        assert!(rule.is_some(), "the chief engineer does not carry the rule to name the code and quote the plan");
        for part in ["by its full name", "line range", "quotes the lines of the plan", "`inspect(kind=source", "THE FAILURE SHAPE TO REFUSE"] {
            assert!(rule.is_some_and(|l| l.contains(part)), "the chief engineer's rule lacks: {part}");
        }
        for seat in ["developer.md", "senior-developer.md"] {
            let line = text_of(seat).lines().find(|l| l.starts_with("READ ONLY WHAT YOUR INSTRUCTION NAMES (28h-bugfixes 2e W8)."));
            assert!(
                line.is_some_and(|l| l.contains("#<member>") && l.contains("`whole=true`") && l.contains("offset, limit")),
                "{seat} lacks the rule to read a member or a line range, and a whole type only where the instruction says so"
            );
        }
    }

    /// 28h-bugfixes 2e W20, candidate 214 (row 28hb-214): the cataloguer records the jobs of a unit's members in one call. One call per
    /// member was measured on the 273 job records of one session: about 276,000 characters moved to store 51,000 characters of
    /// descriptions. The engine takes the jobs as a list and answers once; the seat text names that call, what a refused entry
    /// means, and the shape to refuse.
    #[test]
    fn the_cataloguer_records_the_jobs_of_a_unit_in_one_call() {
        let seats = embedded();
        let text = seats.iter().find(|(n, _)| *n == "cataloguer.md").map(|(_, t)| *t).unwrap_or_default();
        assert!(
            text.contains("`experience(kind=record, type=job, jobs=[{symbol: \"pkg.Type#member\", summary: <what it is for>}, ...])`"),
            "the cataloguer is not given the call that records the jobs of several members at once"
        );
        assert!(text.contains("IN ONE CALL FOR THE MEMBERS OF A UNIT"), "the cataloguer's step does not say one call for a unit's members");
        assert!(text.contains("send only those again"), "the cataloguer is not told what to do with an entry the engine refused");
        assert!(text.contains("THE SHAPE TO REFUSE: one call per member"), "the cataloguer's step does not name the shape to refuse");
    }

    /// 28h-bugfixes 2e W8: `inspect(kind=source)` of a whole workspace type answers with its members first. So every seat text that
    /// tells its role to read source with it says which answer it wants: the cataloguer, which describes every member of a unit, asks
    /// for the whole type; the spec auditor, which checks one symbol, asks for that member. A text that names the call with a type
    /// alone would hand its role a member list where it expects the text.
    #[test]
    fn a_seat_that_reads_source_says_whether_it_wants_one_member_or_the_whole_type() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        assert!(
            text_of("cataloguer.md").contains("`inspect(kind=source, typeName=..., whole=true)`"),
            "the cataloguer reads a unit's text without asking for the whole type, and is answered with a member list"
        );
        assert!(
            text_of("spec-auditor.md").contains("`inspect(kind=source, typeName=\"pkg.Type#member\")`"),
            "the spec auditor reads a symbol's body without naming the member, and is answered with a member list"
        );
        let reading: Vec<&(&str, &str)> = seats.iter().filter(|(n, t)| n.ends_with(".md") && t.contains("inspect(kind=source")).collect();
        assert!(reading.len() >= 5, "only {} seats were found to name the call, so the test would pass by finding few", reading.len());
        let bare: Vec<&str> = reading
            .iter()
            .filter(|(_, t)| !(t.contains("whole=true") || t.contains("#member") || t.contains("#<member>")))
            .map(|(n, _)| *n)
            .collect();
        assert!(bare.is_empty(), "these seats name inspect(kind=source) and say neither a member nor whole=true: {}", bare.join(", "));
    }

    /// 28h-bugfixes 2e W9 (D13 item 5): a lead's own reading shrinks. The pm and the chief engineer read a plan, a spec or an evidence
    /// document by its section and not whole, and the pm's brief to the chief engineer quotes the plan and spec lines it rests on, so the
    /// chief engineer does not read the document to find them. A whole-document read is not refused; the seat texts carry the rule.
    #[test]
    fn the_leads_read_a_document_by_its_section_and_the_pms_brief_quotes_its_lines() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        for seat in ["pm.md", "chief-engineer.md"] {
            let line = text_of(seat).lines().find(|l| l.starts_with("READ A DOCUMENT BY ITS SECTION (28h-bugfixes 2e W9)."));
            assert!(
                line.is_some_and(|l| l.contains("not whole")
                    && l.contains("`files(action=\"search\", folder, pattern)`")
                    && l.contains("`files(action=\"read\", path, offset, limit)`")),
                "{seat} lacks the rule to read a document by its section, with the two calls that do it"
            );
        }
        let brief = text_of("pm.md").lines().find(|l| l.starts_with("YOUR BRIEF QUOTES THE LINES IT RESTS ON (28h-bugfixes 2e W9)."));
        assert!(
            brief.is_some_and(|l| l.contains("word for word") && l.contains("the file and the section") && l.contains("THE FAILURE SHAPE TO REFUSE")),
            "the pm lacks the rule that its brief to the chief engineer quotes the plan and spec lines it rests on"
        );
    }

    /// 28h-bugfixes 2e W10 (D13 item 6): a correction continues the worker who did the work. The two seats that judge a worker's result
    /// and order its correction, the pm and the chief engineer, give the correction to the same worker through the team tool, and hire a
    /// new agent with `fixes` only for a successor at the context limit, a useless return, or where the worker cannot be continued.
    #[test]
    fn the_leads_give_a_correction_to_the_worker_who_did_the_work() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        for seat in ["pm.md", "chief-engineer.md"] {
            let line = text_of(seat).lines().find(|l| l.starts_with("A CORRECTION GOES TO THE WORKER WHO DID THE WORK (28h-bugfixes 2e W10)."));
            assert!(
                line.is_some_and(|l| l.contains("`team(action=\"instruct\", hireId=<its hireId>, text=<the correction>)`")
                    && l.contains("goes on in its own session")
                    && l.contains("`fixes`")
                    && l.contains("context limit")),
                "{seat} lacks the rule that a correction goes to the worker who did the work, with the call that gives it and when a new agent is hired instead"
            );
        }
    }

    /// 28h-bugfixes 2e W12 (D13 item 6): the engine gives a running worker its lead's instruction as its next turn, at once while it waits
    /// for a command of its own. A lead that waits for the report of a worker it sees going wrong, or stops it and hires again, pays for the
    /// wrong work and for a new agent's reading; so each lead that hires workers is told to say it at once, and with which call.
    #[test]
    fn the_leads_correct_a_running_worker_without_waiting_for_its_end() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        for seat in ["pm.md", "chief-engineer.md"] {
            let line = text_of(seat).lines().find(|l| l.starts_with("A RUNNING WORKER IS CORRECTED AT ONCE (28h-bugfixes 2e W12)."));
            assert!(
                line.is_some_and(|l| l.contains("`team(action=\"instruct\", hireId=<its hireId>, text=<what it is to do>)`")
                    && l.contains("at once while it waits for a command of its own")
                    && l.contains("do not wait for its report")
                    && l.contains("do not stop it and hire again")),
                "{seat} lacks the rule that a running worker is corrected at once, with the call that does it and the two things not to do instead"
            );
        }
    }

    /// 28h-bugfixes 2e W14 (D13 item 6): the engine refuses a hire whose brief names, in an instruction, a file, a full name or a build or
    /// test command that is not there. A lead that meets the refusal can get past it by moving the name into free text, which the check
    /// does not read; the worker then fails on the very thing the engine named. Each seat that hires is told what the refusal is, what to
    /// do, and that shape to refuse.
    #[test]
    fn the_seats_that_hire_correct_a_brief_the_engine_refused() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        for seat in ["pm.md", "chief-engineer.md", "test-manager.md"] {
            let line = text_of(seat).lines().find(|l| l.starts_with("A BRIEF IS CHECKED BEFORE THE HIRE STARTS (28h-bugfixes 2e W14)."));
            assert!(
                line.is_some_and(|l| l.contains("`BRIEF_NAMES_WHAT_IS_NOT_THERE`")
                    && l.contains("`jawata-commands.md`")
                    && l.contains("correct that instruction")
                    && l.contains("THE FAILURE SHAPE TO REFUSE")
                    && l.contains("moving the name into free text")),
                "{seat} lacks the rule for a hire the engine refused for its brief: the code, what is checked, what to do, and the shape to refuse"
            );
        }
    }

    /// 28h-bugfixes 2e W17 (D13 item 6): every decision the person signed has an owner in the plan before building starts. The engine's
    /// project tool lists the decisions of a spec that no line of the plan names. The two seats that start a stage, the pm and main (for
    /// a stage it builds itself), are told to ask before the first step, what to do with a decision in the list (also where a step
    /// carries it under another name, as this sprint's own plan did with D6a), that a refusal of the call is not a pass, and the shape
    /// to refuse.
    #[test]
    fn the_seats_that_start_a_stage_ask_which_decisions_no_step_names() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        for seat in ["pm.md", "main.md"] {
            let line = text_of(seat).lines().find(|l| l.starts_with("EVERY SIGNED DECISION HAS AN OWNER IN THE PLAN (28h-bugfixes 2e W17)."));
            assert!(
                line.is_some_and(|l| l.contains("`project(action=\"unowned_decisions\", sprint=\"<the sprint's name>\")`")
                    && l.contains("`unowned`")
                    && l.contains("efore the first step")
                    && l.contains("do not start the stage")
                    && l.contains("write the decision's id at that step and ask again")
                    && l.contains("A refusal is not a pass")
                    && l.contains("THE FAILURE SHAPE TO REFUSE")),
                "{seat} lacks the rule to ask, before the first step of a stage, which decisions of the spec no line of the plan names: the call, what to do with one, that a refusal is not a pass, and the shape to refuse"
            );
            // the seat holds the tool the rule names
            let tools = text_of(seat).lines().find(|l| l.starts_with("tools: [")).unwrap_or_default();
            assert!(tools.contains(" project]") || tools.contains(" project,"), "{seat} is told to call the project tool and does not hold it: {tools}");
        }
    }

    /// His one release command covers every fix and every check until the release is published (2026-12-15). From 28i R1.1 (2026-12-12)
    /// main's and the release manager's texts said that a red release check ends the order and "the release is ordered again", and the
    /// engine ended the order at a red check; on the release of 4.6.41 he was asked for his command again after each of three red checks.
    /// His words: "AND THIS MEANS THAT YOU FIX UNTIL IT RELEASE", "This is a fucking regression". Both texts now say that the order stays
    /// open, that the fix is made and the check started again under the same order, and name the shape to refuse; neither says any more
    /// that the release is ordered again.
    #[test]
    fn a_red_release_check_does_not_send_main_back_to_him_for_the_command() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        let main = text_of("main.md");
        let manager = text_of("release-manager.md");
        let red = main.split("(2) A RED RELEASE CHECK:").nth(1).and_then(|rest| rest.split("(3) A STOPPED RELEASE MANAGER").next()).unwrap_or_default();
        assert!(
            red.contains("THE ORDER STAYS OPEN")
                && red.contains("the failing test is run alone until it is green")
                && red.contains("you hire the release manager again under the same order")
                && red.contains("until the release is published")
                && red.contains("no reason to end your turn")
                && red.contains("THE SHAPE TO REFUSE: a report of a red check that ends with a request for his release command"),
            "main.md does not tell main to fix a red release check and go on under the same order, without going back to him: {red}"
        );
        for (seat, text) in [("main.md", main), ("release-manager.md", manager)] {
            assert!(!text.contains("the release is ordered again"), "{seat} still says that the release is ordered again after a failure");
            assert!(!text.contains("the order ends with nothing pushed"), "{seat} still says that a failure ends his release order");
        }
        let rule = manager.split("4. A RED GATE ENDS YOUR RUN, NOT THE RELEASE ORDER.").nth(1).and_then(|rest| rest.split("5. ON GREEN").next()).unwrap_or_default();
        assert!(
            rule.contains("THE ORDER STAYS OPEN")
                && rule.contains("hires you again under the same order")
                && rule.contains("THE SHAPE TO")
                && rule.contains("He is not asked a second time"),
            "release-manager.md does not say that a red gate ends its run and leaves the order open: {rule}"
        );
        assert!(!manager.contains("A RED GATE ENDS THE WORK"), "release-manager.md still says a red gate ends the work");
    }

    /// His ruling of 2026-12-15 on what comes back to him from a release (ledger row 28hb-274, spec text `sprint-28i-release-cut.md` RC2 and
    /// RC3): what breaks in the release process is fixed and the release goes on; main finds the root cause and judges; only a showstopper,
    /// a fix that would change the released version against the specified requirements, is put to him. The yardstick is the requirement and
    /// not what a test demands. The release manager reports what failed and judges nothing.
    #[test]
    fn only_a_showstopper_comes_back_to_him_from_a_release() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        let main = text_of("main.md");
        let red = main.split("(2) A RED RELEASE CHECK:").nth(1).and_then(|rest| rest.split("(3) A STOPPED RELEASE MANAGER").next()).unwrap_or_default();
        assert!(
            red.contains("YOU FIND THE ROOT CAUSE OF WHAT IS RED AND YOU JUDGE IT YOURSELF")
                && red.contains("some fix which would change the released version vs the specced requirements")
                && red.contains("judge by yourself if this is changing the functionality of the product that the specs are not met")
                && red.contains("none of them is put to him")
                && red.contains("A SHOWSTOPPER")
                && red.contains("naming the requirement it touches")
                && red.contains("never what a test demands")
                && red.contains("or anything red in a release that is put to him and is no showstopper"),
            "main.md does not say that fixes never come back to him from a release and only a showstopper does: {red}"
        );
        let manager = text_of("release-manager.md");
        let rule = manager.split("4. A RED GATE ENDS YOUR RUN, NOT THE RELEASE ORDER.").nth(1).and_then(|rest| rest.split("5. ON GREEN").next()).unwrap_or_default();
        assert!(
            rule.contains("You report what failed and you judge nothing") && rule.contains("main finds the root cause"),
            "release-manager.md does not leave the judgement of what is red to main: {rule}"
        );
    }

    /// 28h-bugfixes 2e W13 (D13 item 6): each repository's build and test commands come from one table, `jawata-commands.md` at its root.
    /// The two seats that write an instruction with a command in it, the chief engineer and the test manager, are told to read the table
    /// and to put the row's command into the instruction word for word; a command written from memory is the shape to refuse.
    #[test]
    fn the_seats_that_instruct_take_a_command_from_the_repositorys_table() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        for seat in ["chief-engineer.md", "test-manager.md"] {
            let line = text_of(seat).lines().find(|l| l.starts_with("A COMMAND COMES FROM THE REPOSITORY'S TABLE (28h-bugfixes 2e W13)."));
            assert!(
                line.is_some_and(|l| l.contains("`jawata-commands.md`")
                    && l.contains("`files(action=\"read\", path=\"<repository root>/jawata-commands.md\")`")
                    && l.contains("word for word")
                    && l.contains("a command written from memory")),
                "{seat} lacks the rule that a build or test command comes from the repository's table, with the file, the call that reads it and the shape to refuse"
            );
        }
        // the studio's own table is there, and its rows are read as a table: a header, a rule line, and rows of five cells
        let table = include_str!("../../jawata-commands.md");
        let rows: Vec<&str> = table.lines().filter(|l| l.starts_with('|')).collect();
        assert!(rows.len() > 2 && rows[0].starts_with("| name | where | command | who | what it is for |"), "the studio's table has no header row: {rows:?}");
        for row in &rows[2..] {
            // five cells between six bars: split gives an empty piece before the first bar and after the last
            assert_eq!(7, row.split('|').count(), "a row of the studio's table does not have five cells: {row}");
            let command = row.split('|').nth(3).unwrap_or_default().trim();
            assert!(command.starts_with('`') && command.ends_with('`') && command.len() > 2, "a row's command is not given in backticks: {row}");
        }
    }

    /// 28h z83: main starts no work the person has not ordered; a defect or a requirement is answered and followed by a question.
    #[test]
    fn main_starts_no_work_without_a_command() {
        let main = embedded().into_iter().find(|(n, _)| *n == "main.md").map(|(_, t)| t).unwrap_or_default();
        assert!(main.contains("NO WORK STARTS WITHOUT A COMMAND (28h z83)"), "main does not carry the rule");
    }

    /// 28h z50: every lead seat is told that its job is not done while a hire of its own still works or its brief has work left.
    #[test]
    fn a_lead_seat_is_not_done_while_a_hire_works() {
        let seats = embedded();
        for seat in ["pm.md", "chief-engineer.md", "test-manager.md"] {
            let text = seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
            assert!(text.contains("YOU ARE NOT DONE WHILE A HIRE OF YOURS WORKS (28h z50)"), "{seat} does not carry the rule");
        }
    }

    /// 28h D58 (c): every role that can hire is told what to do with a hire that reached its context limit: judge what it left and hire a
    /// successor for the rest.
    #[test]
    fn a_seat_that_hires_is_told_what_to_do_at_a_hires_context_limit() {
        let seats = embedded();
        for seat in ["main.md", "pm.md", "chief-engineer.md", "test-manager.md"] {
            let text = seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
            for said in [
                "A HIRE AT ITS CONTEXT LIMIT IS REPLACED, NOT PARKED (28h D58 (c))",
                "hire a successor of the same seat",
                "say so to whoever you report to at once",
            ] {
                assert!(text.contains(said), "{seat} does not say: {said}");
            }
        }
    }

    /// 28h Stage 28 (h): every role that hires keeps what passes and throws away only the broken files of a hire with the git tool's discard;
    /// the two roles that may not commit are told so, and hold the tool.
    #[test]
    fn a_seat_that_hires_throws_away_only_the_broken_files_of_a_hire() {
        let seats = embedded();
        let text_of = |seat: &str| seats.iter().find(|(n, _)| *n == seat).map(|(_, t)| *t).unwrap_or_default();
        for seat in ["main.md", "pm.md", "chief-engineer.md", "test-manager.md"] {
            let text = text_of(seat);
            for said in [
                "A HIRE'S RESULT IS KEPT FILE BY FILE (28h Stage 28 (h))",
                "git(action=\"discard\"",
                "never throw away everything because a part is wrong",
            ] {
                assert!(text.contains(said), "{seat} does not say: {said}");
            }
        }
        for seat in ["chief-engineer.md", "pm.md"] {
            assert!(text_of(seat).contains("you revert with `git(action=\"discard\""), "{seat} reverts without naming the tool");
        }
        for seat in ["chief-engineer.md", "test-manager.md"] {
            assert!(reaches(text_of(seat), "git"), "{seat} must hold git");
            assert!(text_of(seat).contains("Commit and release are refused to you by the engine"), "{seat} is not told");
        }
    }

    /// Additions this slice made beyond the spec's eleven, said plainly and held to the same reading.
    #[test]
    fn the_additions_are_driven_too_and_are_not_the_contract() {
        let universe = surface_verbs();
        let seats = embedded();
        // find_tests: the auditor is the first seat that both writes and carries it since his word of 2026-12-07 gave it the code tools
        // (it finds the test that goes red without a fix); the test writer drives it too.
        for (tool, seat) in [("find_tests", "spec-auditor.md"), ("get_at_position", "debugger.md")] {
            assert!(!THE_ELEVEN.contains(&tool), "{tool} is an addition, not one of the eleven");
            assert_eq!(strict_driver(&seats, tool, &universe).map(|(n, _)| n).as_deref(), Some(seat), "{tool}");
        }
    }

    /// The half-conditions, on fixtures: a seat that writes a tool but does not carry it, or carries it
    /// but does not write it, drives nothing; a negative sentence still "writes" it, which is why the
    /// eleven also need their exact phrase (`the_spec_eleven_are_each_driven_by_a_real_seat_step`).
    #[test]
    fn a_seat_must_both_write_the_tool_and_carry_it() {
        let universe = surface_verbs();
        let writes_only = "---\ntools: [analyze]\n---\nUse `find_tests` first.";
        let carries_only = "---\ntools: [find_tests]\n---\nNothing about tests here.";
        let both = "---\ntools: [find_tests]\n---\nUse `find_tests` first.";
        assert_eq!(strict_driver(&[("a.md", writes_only)], "find_tests", &universe), None, "writes but does not carry");
        assert_eq!(strict_driver(&[("a.md", carries_only)], "find_tests", &universe), None, "carries but does not write");
        assert_eq!(
            strict_driver(&[("a.md", both)], "find_tests", &universe),
            Some(("a.md".to_string(), "a.md".to_string()))
        );
    }

    /// A text seat (`tools: []`) is a stance the host agent executes with its own tools, so the tools it
/// writes in backticks are driven by it; a file with no `tools:` line at all is no seat and drives nothing.
#[test]
fn a_stance_with_an_empty_tools_list_drives_what_it_writes_and_a_file_without_the_line_drives_nothing() {
    let universe = surface_verbs();
    let stance = "---\ntools: []\n---\nCall `find_tests` first.";
    let no_line = "---\nname: x\n---\nCall `find_tests` first.";
    assert_eq!(strict_driver(&[("report.md", stance)], "find_tests", &universe), Some(("report.md".to_string(), "report.md".to_string())));
    assert_eq!(strict_driver(&[("x.md", no_line)], "find_tests", &universe), None);
}

/// An instruction giver that names a change tool the worker does not carry drives nothing; one the
    /// worker carries is driven through the chain.
    #[test]
    fn the_instruction_chain_needs_the_worker_to_carry_the_tool() {
        let universe = surface_verbs();
        let giver = "---\ntools: [analyze]\n---\nName `hierarchy` when a member moves.";
        let worker_without = "---\ntools: [extract]\n---\n";
        let worker_with = "---\ntools: [hierarchy]\n---\n";
        assert_eq!(strict_driver(&[("chief-engineer.md", giver), ("developer.md", worker_without)], "hierarchy", &universe), None);
        assert_eq!(
            strict_driver(&[("chief-engineer.md", giver), ("developer.md", worker_with)], "hierarchy", &universe),
            Some(("chief-engineer.md".to_string(), "developer.md".to_string()))
        );
        // a seat that is not an instruction giver does not drive through the worker
        assert_eq!(strict_driver(&[("debugger.md", giver), ("developer.md", worker_with)], "hierarchy", &universe), None);
    }

    /// `load_project` is accepted undriven, with its reason; the accepted set is exactly that, and no
    /// seat names or carries it.
    #[test]
    fn load_project_is_accepted_undriven_and_no_seat_names_or_carries_it() {
        let accepted: Vec<&str> = ACCEPTED_UNDRIVEN.iter().map(|(t, _)| *t).collect();
        assert_eq!(accepted, vec!["load_project"], "the accepted set must not grow quietly");
        assert!(ACCEPTED_UNDRIVEN[0].1.contains("ErrorInfo.java:178"), "the reason says the engine's own message tells agents to call it");
        let universe = surface_verbs();
        for (name, text) in embedded() {
            assert!(!verbs_named(text, &universe).contains("load_project"), "{name} names load_project");
            assert!(!tools_of(text).contains("load_project"), "{name} carries load_project");
        }
    }
}
