//! Pins that rule 17 of seats/pm.md tells the pm it also commits the files it names itself, and that a
//! message naming an AI agent as author, committer or co-author is refused (ledger row 28hb-218).
//!
//! The seat text is read through CARGO_MANIFEST_DIR. Rule 17 is the paragraph that begins with the line
//! `17. ` and runs up to the next line that begins with a number and a dot, or to the end of the file;
//! whitespace runs are collapsed before the substring checks.
//!
//! Std only.

use std::fs;

fn pm_text() -> String {
    let path = format!("{}/../seats/pm.md", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("seats/pm.md must be readable: {}", e))
}

/// True when the line starts with a number and a dot, such as `18.`.
fn starts_numbered(line: &str) -> bool {
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    digits > 0 && line[digits..].starts_with('.')
}

/// Rule 17's paragraph: from the line that begins `17. ` up to the next numbered line, whitespace collapsed.
fn rule_17(raw: &str) -> String {
    let mut paragraph: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in raw.lines() {
        let trimmed = line.trim_start();
        if !inside {
            if trimmed.starts_with("17. ") {
                inside = true;
                paragraph.push(line);
            }
            continue;
        }
        if starts_numbered(trimmed) {
            break;
        }
        paragraph.push(line);
    }
    paragraph.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn rule_17_tells_the_pm_to_commit_named_files_and_that_an_agent_attribution_is_refused() {
    let text = pm_text();
    let paragraph = rule_17(&text);
    assert!(
        !paragraph.is_empty(),
        "seats/pm.md has no rule 17 (no line begins `17. `)"
    );
    assert!(
        paragraph.contains("files=["),
        "rule 17 of seats/pm.md does not say the pm commits the files it names: the substring `files=[` is missing"
    );
    assert!(
        paragraph.contains("names an AI agent as author, committer or co-author is refused"),
        "rule 17 of seats/pm.md does not say an attribution is refused: the substring `names an AI agent as author, committer or co-author is refused` is missing"
    );
}
