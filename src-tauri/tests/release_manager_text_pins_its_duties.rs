//! Pins each duty of the release manager (sprint 28i R1.1, Stage 1, step S2, D3 and D3a).
//!
//! Each duty is one physical line of seats/release-manager.md that starts with its tag. The line must hold every needle
//! of that duty after whitespace runs are collapsed to single spaces, and exactly one such line must exist.
//!
//! Std only. The seat text is read through CARGO_MANIFEST_DIR.

use std::fs;

fn seat_raw() -> String {
    fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../seats/release-manager.md"))
        .expect("seats/release-manager.md must be readable from src-tauri")
}

fn collapsed(line: &str) -> String {
    line.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Asserts that exactly one line of the seat text starts with `tag`, and that this line contains every needle.
fn duty(tag: &str, needles: &[&str]) {
    let raw = seat_raw();
    let lines: Vec<&str> = raw.lines().filter(|l| l.starts_with(tag)).collect();
    assert_eq!(
        lines.len(),
        1,
        "the release-manager text must hold exactly one line starting with `{}`, found {}",
        tag,
        lines.len()
    );
    let line = collapsed(lines[0]);
    let missing: Vec<&str> = needles.iter().copied().filter(|n| !line.contains(n)).collect();
    assert!(
        missing.is_empty(),
        "the `{}` line lacks {:?}: {}",
        tag,
        missing,
        line
    );
}

#[test]
fn the_notes_duty_is_pinned() {
    duty("NOTES.", &["release notes", "files", "release commit"]);
}

#[test]
fn the_bump_duty_is_pinned() {
    duty("BUMP.", &["git(action=bump)", "release commit"]);
}

#[test]
fn the_release_check_duty_is_pinned() {
    duty("RELEASE CHECK.", &["publish(action=gate)", "build/release-gate.sh", "once"]);
}

#[test]
fn the_attribution_duty_is_pinned() {
    duty(
        "ATTRIBUTION.",
        &[
            "AGENT_ATTRIBUTION",
            "unpushed commits",
            "release notes",
            "README",
            "docs",
            "credit line",
            "never rewrite",
        ],
    );
}

#[test]
fn the_push_duty_is_pinned() {
    duty("PUSH.", &["publish(action=release)", "pushes the branch", "never a force-push"]);
}

#[test]
fn the_tag_duty_is_pinned() {
    duty("TAG.", &["TAG_EXISTS", "tags the release commit", "local tag"]);
}

#[test]
fn the_publish_duty_is_pinned() {
    duty("PUBLISH.", &["marked latest", "notes as its body"]);
}

#[test]
fn the_ci_duty_is_pinned() {
    duty("CI.", &["git(action=ci_runs)", "git(action=ci_log)"]);
}

#[test]
fn the_latest_check_duty_is_pinned() {
    duty("LATEST CHECK.", &["git(action=latest_release)", "new tag"]);
}

#[test]
fn the_order_duty_is_pinned() {
    duty(
        "ORDER.",
        &[
            "ENGINE_DOWNLOAD",
            "linux-x64",
            "order the release order gives",
            "the engine release that build/engine.pin names",
        ],
    );
}

#[test]
fn the_order_duty_does_not_name_the_engines_latest_release() {
    let raw = seat_raw();
    let lines: Vec<&str> = raw.lines().filter(|l| l.starts_with("ORDER.")).collect();
    assert_eq!(
        lines.len(),
        1,
        "the release-manager text must hold exactly one line starting with `ORDER.`, found {}",
        lines.len()
    );
    let line = collapsed(lines[0]);
    assert!(
        !line.contains("the engine's latest release"),
        "the `ORDER.` line names the engine's latest release, which is not the pinned engine: {}",
        line
    );
}

#[test]
fn the_ends_duty_is_pinned() {
    duty(
        "ENDS YOU REPORT.",
        &["TAG_EXISTS", "ENGINE_DOWNLOAD", "AGENT_ATTRIBUTION", "report to main", "never work around"],
    );
}

#[test]
fn the_patch_streak_duty_is_pinned() {
    duty(
        "PATCH STREAK.",
        &[
            "build/patch-streak-gate.sh",
            "exactly one fix",
            "last fix broke something",
            "fix-series",
            "broke-next",
            "enhancement",
            "log line",
            "release commit",
            "ordinary release",
            "nothing pushed",
            "goes back to main",
        ],
    );
}

#[test]
fn the_attribution_wording_names_the_committer() {
    let text = collapsed(&seat_raw());
    let short = concat!("author or ", "co-author");
    let long = concat!("author, committer", " or co-author");
    let short_count = text.matches(short).count();
    assert!(
        short_count == 0,
        "release-manager text still says the short form, {} occurrence(s) found",
        short_count
    );
    let long_count = text.matches(long).count();
    assert!(
        long_count == 2,
        "seats/release-manager.md holds {} occurrences of the long form, expected 2",
        long_count
    );
}
