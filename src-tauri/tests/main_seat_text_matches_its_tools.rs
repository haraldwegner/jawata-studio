//! Pins seats/main.md to the tools main holds (sprint 28i R1.1, D6 and D1's three ends).
//!
//! The git tool's action list is carried here, not read from src-tauri/engine-surface.json:
//! that file holds only each tool's name and its changesCode flag (line 31 for git), not the
//! action list. The 14 actions below are the ones jawata-mcp's GitTool answers.
//!
//! Std only. The seat text is read through CARGO_MANIFEST_DIR; whitespace runs are collapsed
//! to single spaces before any substring check, so a marker that wraps a line still matches.

use std::fs;

const GIT_ACTIONS: [&str; 14] = [
    "commit",
    "discard",
    "bump",
    "fetch",
    "merge",
    "ci_runs",
    "ci_log",
    "latest_release",
    "issue_create",
    "issue_comment",
    "issue_close",
    "pr_create",
    "pr_comment",
    "pr_close",
];

/// Text that main may name only when its tools hold `publish`.
const NEEDS_PUBLISH: [&str; 6] = [
    "ci_rerun",
    "delete_ref",
    "force=true",
    "/force-push",
    "/delete <",
    "publish(",
];

/// Source: the engine's golden build/28k-golden-tools.json at jawata-mcp commit d15083b3, the
/// `project` entry. The agent actions the engine publishes for `project`.
const PROJECT_AGENT_ACTIONS: [&str; 9] = [
    "list",
    "add",
    "remove",
    "sprint_add",
    "stage_add",
    "status",
    "sprint_found",
    "stage_place",
    "showstopper",
];

/// Source: the same golden entry. His commands: the engine refuses them for agents.
const HIS_COMMANDS: [&str; 13] = [
    "mark",
    "unmark",
    "release_yes",
    "release_no",
    "approve_plan",
    "sign_off",
    "close_plan",
    "remove_stage",
    "run",
    "import_sprint",
    "close_sprint",
    "sign_import",
    "add_audit_from_file",
];

fn seat_raw(name: &str) -> String {
    fs::read_to_string(format!("{}/../seats/{}", env!("CARGO_MANIFEST_DIR"), name))
        .unwrap_or_else(|_| panic!("seats/{} must be readable from src-tauri", name))
}

/// The names in the frontmatter line `tools: [ ... ]` of the named seat.
fn tools_line_of(raw: &str, seat: &str) -> Vec<String> {
    let line = raw
        .lines()
        .find(|l| l.starts_with("tools: ["))
        .unwrap_or_else(|| panic!("seats/{} must carry a `tools: [` frontmatter line", seat));
    line.trim_end()
        .trim_start_matches("tools: [")
        .trim_end_matches(']')
        .split(',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Every X of each `project action=X` in the text: from after the marker to the next space or backtick.
fn project_actions_named(text: &str) -> Vec<String> {
    let needle = "project action=";
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        let end = after
            .find(|c: char| c == ' ' || c == '`')
            .unwrap_or(after.len());
        out.push(after[..end].to_string());
        rest = &after[end..];
    }
    out
}

fn main_seat_raw() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../seats/main.md"))
        .expect("seats/main.md must be readable from src-tauri")
}

fn collapsed(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The names in the frontmatter line `tools: [ ... ]`.
fn tool_list(raw: &str) -> Vec<String> {
    let line = raw
        .lines()
        .find(|l| l.starts_with("tools: ["))
        .expect("seats/main.md must carry a `tools: [` frontmatter line");
    let inner = line
        .trim_end()
        .trim_start_matches("tools: [")
        .trim_end_matches(']');
    inner
        .split(',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Every X of each `git(action="X"` in the text.
fn git_actions_named(text: &str) -> Vec<String> {
    let needle = "git(action=\"";
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find(needle) {
        let after = &rest[pos + needle.len()..];
        let end = after.find('"').unwrap_or(after.len());
        out.push(after[..end].to_string());
        rest = &after[end..];
    }
    out
}

fn missing<'a>(text: &str, markers: &[&'a str]) -> Vec<&'a str> {
    markers
        .iter()
        .copied()
        .filter(|m| !text.contains(m))
        .collect()
}

#[test]
fn main_text_names_no_action_its_tools_do_not_hold() {
    let raw = main_seat_raw();
    let text = collapsed(&raw);
    let tools = tool_list(&raw);

    assert!(
        tools.iter().any(|t| t == "git") && tools.len() >= 10,
        "the tools line must name git and at least 10 tools, got {:?}",
        tools
    );
    assert!(
        text.contains("git(action=\"bump\""),
        "main's text must name git(action=\"bump\", so the scan sees real text"
    );

    let mut findings: Vec<String> = git_actions_named(&text)
        .into_iter()
        .filter(|a| !GIT_ACTIONS.contains(&a.as_str()))
        .map(|a| format!("git(action=\"{}\" (not a git action)", a))
        .collect();
    if !tools.iter().any(|t| t == "publish") {
        findings.extend(
            present_in(&text, &NEEDS_PUBLISH)
                .into_iter()
                .map(|m| format!("{} (main's tools hold no publish)", m)),
        );
    }
    assert!(
        findings.is_empty(),
        "main's text names what its tools do not hold: {}",
        findings.join("; ")
    );
}

/// The markers that the text does contain.
fn present_in(text: &str, markers: &[&str]) -> Vec<String> {
    markers
        .iter()
        .filter(|m| text.contains(**m))
        .map(|m| m.to_string())
        .collect()
}

#[test]
fn main_text_carries_all_three_ends_of_a_release() {
    let raw = main_seat_raw();
    let text = collapsed(&raw);

    let end1 = missing(
        &text,
        &[
            "AN ATTRIBUTION FINDING",
            "you scrub the unpushed commits or files with your shell",
            "in Team you hire the pm for the scrub",
        ],
    );
    assert!(
        end1.is_empty(),
        "end 1 (attribution finding) is missing: {:?}",
        end1
    );

    let end2 = missing(
        &text,
        &[
            "A RED RELEASE CHECK",
            "in Team you hire the pm for the fix",
            "in Single you make the fix yourself",
        ],
    );
    assert!(
        end2.is_empty(),
        "end 2 (red release check) is missing: {:?}",
        end2
    );

    let end3 = missing(
        &text,
        &[
            "A STOPPED RELEASE MANAGER",
            "names the stopped one's plan id in `fixes`",
            "you finish the release with your own shell",
        ],
    );
    assert!(
        end3.is_empty(),
        "end 3 (stopped release manager) is missing: {:?}",
        end3
    );

    let word = missing(
        &text,
        &[
            "HIS RELEASE WORD GOES TO THE RELEASE MANAGER, IN SINGLE AND IN TEAM",
            "not jawata's",
        ],
    );
    assert!(
        word.is_empty(),
        "the release word rule (D6 c) is missing: {:?}",
        word
    );
}

#[test]
fn main_text_says_what_single_means() {
    let raw = main_seat_raw();
    let text = collapsed(&raw);

    let single = missing(
        &text,
        &["in Single, main works alone and hires only reviewers and, on his release word, the release manager"],
    );
    assert!(
        single.is_empty(),
        "the seat text is missing the Single sentence: {:?}",
        single
    );
    assert!(
        !text.contains("`hire` is yours for the REVIEWERS only"),
        "the old Single sentence must be replaced, not kept beside the new one"
    );
}

#[test]
fn main_and_pm_hold_the_project_tool_their_text_names() {
    for seat in ["main.md", "pm.md"] {
        let raw = seat_raw(seat);
        let tools = tools_line_of(&raw, seat);
        assert!(
            tools.iter().any(|t| t == "project"),
            "seats/{} names the project tool in its text but its tools line lacks it: {:?}",
            seat,
            tools
        );
    }
}

#[test]
fn main_and_pm_name_the_sprint_import_as_the_engine_publishes_it() {
    for seat in ["main.md", "pm.md"] {
        let text = collapsed(&seat_raw(seat));
        let absent = missing(
            &text,
            &[
                "project action=sprint_found",
                "`name`",
                "`documents`",
                "`stages`",
                "`audits`",
                "`signOffs`",
                "`unread`",
                "never a verdict",
            ],
        );
        assert!(
            absent.is_empty(),
            "seats/{} is missing the sprint import as the engine publishes it: {:?}",
            seat,
            absent
        );
    }
}

#[test]
fn main_and_pm_name_the_cut_of_a_startup_document_as_the_engine_publishes_it() {
    for seat in ["main.md", "pm.md"] {
        let text = collapsed(&seat_raw(seat));
        let absent = missing(
            &text,
            &["project action=sprint_add name=<the sprint> startupDocument=<the document's path>"],
        );
        assert!(
            absent.is_empty(),
            "seats/{} is missing the start-up document cut as the engine publishes it: {:?}",
            seat,
            absent
        );
    }
}

#[test]
fn main_and_pm_never_tell_an_agent_to_call_his_commands() {
    for seat in ["main.md", "pm.md"] {
        let text = collapsed(&seat_raw(seat));
        let absent = missing(
            &text,
            &["`import_sprint`, `close_sprint` and `add_audit_from_file` are his commands: you never call them"],
        );
        assert!(
            absent.is_empty(),
            "seats/{} lacks the sentence that his commands are never called by an agent: {:?}",
            seat,
            absent
        );
        let named = project_actions_named(&text);
        assert!(
            named.len() >= 2,
            "seats/{} must name at least two `project action=X`, so the scan sees real text; found {:?}",
            seat,
            named
        );
        let findings: Vec<String> = named
            .into_iter()
            .filter(|a| (!PROJECT_AGENT_ACTIONS.contains(&a.as_str()) && !(seat == "main.md" && a.as_str() == "sign_off_typed")) || HIS_COMMANDS.contains(&a.as_str()))
            .map(|a| format!("project action={}", a))
            .collect();
        assert!(
            findings.is_empty(),
            "seats/{} names a project action an agent does not hold or one of his commands: {}",
            seat,
            findings.join("; ")
        );
    }
}

#[test]
fn main_and_pm_name_the_audit_argument_the_engine_publishes() {
    let pinned = [
        "`audit {sprint, gate, checkpoint}`",
        "`gate` is RAW_SPEC, SPEC_PLAN or CHECKPOINT,",
        "`checkpoint` is the checkpoint's name for the gate CHECKPOINT only",
        "the engine takes the baseline and the signed version from the record, whatever your brief says",
        "your brief names the audit and copies no version",
        "A hire without `audit` writes nothing into the record",
    ];
    let wrong_forms = ["audit={", "audit=<sprint>", "audit: {sprint", "audit:{sprint"];
    for seat in ["main.md", "pm.md"] {
        let text = collapsed(&seat_raw(seat));
        let absent = missing(&text, &pinned);
        assert!(
            absent.is_empty(),
            "seats/{} lacks the pinned audit phrases of the engine's hire argument: {:?}",
            seat,
            absent
        );
        let found: Vec<&str> = wrong_forms.iter().copied().filter(|w| text.contains(w)).collect();
        assert!(
            found.is_empty(),
            "seats/{} names a wrong form of the audit argument: {:?}",
            seat,
            found
        );
    }
}

#[test]
fn main_release_brief_says_when_the_last_fix_broke_something_at_the_next_level() {
    let raw = main_seat_raw();
    let text = collapsed(&raw);

    let absent = missing(
        &text,
        &[
            "WHEN THE LAST RELEASE'S FIX BROKE SOMETHING AT THE NEXT LEVEL",
            "your brief to the release manager says so in the words `the last fix broke something at the next level`",
            "the release manager then runs the patch-streak gate",
            "for an ordinary release your brief says nothing of it",
        ],
    );
    assert!(
        absent.is_empty(),
        "seats/main.md lacks main's streak sentence; absent: {:?}",
        absent
    );
}

#[test]
fn the_attribution_wording_names_the_committer() {
    let text = collapsed(&main_seat_raw());
    let short = concat!("author or ", "co-author");
    let long = concat!("author, committer", " or co-author");
    let short_count = text.matches(short).count();
    assert!(
        short_count == 0,
        "main.md still says the short form, {} occurrence(s) found",
        short_count
    );
    let long_count = text.matches(long).count();
    assert!(
        long_count == 3,
        "seats/main.md holds {} occurrences of the long form, expected 3",
        long_count
    );
}
