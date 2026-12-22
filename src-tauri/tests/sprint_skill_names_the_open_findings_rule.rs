//! Pins decision 10 of 28i (D24 of 28i R1.1): the `/sprint` skill states that open findings at a stage's
//! release are a rule of the sprint process, not of the view, and that a released stage keeps its open
//! findings. The sentence must sit inside the section `### The release recommendation per stage (binding)`.
//!
//! The skill is read through CARGO_MANIFEST_DIR. The section runs from the heading line that begins
//! `### The release recommendation per stage` up to the next line that begins `## ` (a level-two heading), or
//! to the end of the file. Whitespace runs are collapsed before the substring checks.
//!
//! Std only.

use std::fs;

const SENTENCE: &str =
    "OPEN FINDINGS AT A STAGE'S RELEASE ARE A RULE OF THE SPRINT PROCESS, NOT OF THE VIEW";
const CONTENT: &str = "a released stage keeps its open findings";
const SECTION_HEADING: &str = "### The release recommendation per stage";

fn skill_text() -> String {
    let path = format!("{}/../commands/sprint.md", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("skills/sprint.md must be readable: {}", e))
}

fn collapse(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The release recommendation section: from its heading line up to the next `## ` heading, whitespace collapsed.
fn release_section(raw: &str) -> String {
    let mut section: Vec<&str> = Vec::new();
    let mut inside = false;
    for line in raw.lines() {
        if !inside {
            if line.starts_with(SECTION_HEADING) {
                inside = true;
                section.push(line);
            }
            continue;
        }
        if line.starts_with("## ") {
            break;
        }
        section.push(line);
    }
    collapse(&section.join(" "))
}

#[test]
fn sprint_skill_states_the_open_findings_rule() {
    let raw = skill_text();
    let text = collapse(&raw);
    assert!(
        text.contains(SENTENCE),
        "skills/sprint.md does not state the open-findings rule: the sentence `{}` is missing",
        SENTENCE
    );
    assert!(
        text.contains(CONTENT),
        "skills/sprint.md does not state the rule's content: the substring `{}` is missing",
        CONTENT
    );
    let section = release_section(&raw);
    assert!(
        !section.is_empty(),
        "skills/sprint.md has no section `{}`",
        SECTION_HEADING
    );
    assert!(
        section.contains(SENTENCE),
        "the sentence `{}` is not inside the section `{}` of skills/sprint.md",
        SENTENCE,
        SECTION_HEADING
    );
}
