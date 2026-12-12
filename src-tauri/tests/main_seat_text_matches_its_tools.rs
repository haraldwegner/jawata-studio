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
