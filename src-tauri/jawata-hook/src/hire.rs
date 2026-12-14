//! Whether this hook process runs for a hire.
//!
//! The engine puts the plan id of a hire into the environment of every process it starts for that hire, its
//! agent program and its shell commands (jawata-mcp `HireProcesses.VARIABLE`). The program's hooks are its
//! children and inherit it. So this variable is how a hook tells a hire's session from the person's own: a
//! session id does not say it, and a later hire of a seat continues the earlier one's session.

/// The variable the engine marks a hire's processes with; its value is the hire's plan id.
pub const PLAN_VARIABLE: &str = "JAWATA_HIRE_PLAN";

/// The plan id of the hire this process was started for; `None` in the person's own session.
pub fn plan() -> Option<String> {
    // In this crate's own unit tests the answer is always the person's session. They run the pipeline inside the test
    // process, and a hired tester's process carries the mark, which would turn every case of the person's session into a
    // hire's (nine went red that way). What a hire is given is tested through the real binary, whose environment each test
    // sets (`tests/a_hire_is_given_less.rs`, `tests/the_mode_line_reaches_the_context.rs`), and through the functions below.
    if cfg!(test) {
        return None;
    }
    plan_in(std::env::var(PLAN_VARIABLE).ok().as_deref())
}

/// [`plan`] over a given value of the variable, so the rule is tested without changing this process's
/// environment: an unset, empty or blank value is no hire.
pub fn plan_in(value: Option<&str>) -> Option<String> {
    value.map(str::trim).filter(|plan| !plan.is_empty()).map(str::to_string)
}

// WHAT THE HOOKS PUT INTO A HIRE'S CONTEXT (28h-bugfixes 2e W7, D13 item 3 (c) to (e)). A hire works one brief. The 2e.2a
// measurement found the hooks' own texts among what it pays for on every turn: 787 tokens per prompt injection, 2,329 per
// session start, 1,183 per tool call. The limits are D13's, in tokens; the hook sees text, so a token is counted as
// CHARS_PER_TOKEN characters, which makes each limit exact in characters and approximate in tokens.

/// How many characters are counted as one token.
pub const CHARS_PER_TOKEN: usize = 4;

/// The most the store's rows may add to a hire's prompt or tool call, heading included: 300 tokens.
pub const NOMINEE_CHARS: usize = 300 * CHARS_PER_TOKEN;

/// The most the primer of a hire's session may be, heading included: 1,000 tokens.
pub const PRIMER_CHARS: usize = 1_000 * CHARS_PER_TOKEN;

/// Which rows of a recall's answer a hire is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rows {
    /// On a prompt: the rows anchored to what the prompt names.
    Anchored,
    /// On a tool call: the anchored rows that record a failure.
    RecordedFailures,
}

/// A row the store holds AT the cue: the engine writes such a row as `[type] summary ...`, and a row it found by resemblance
/// as `In a similar situation: ...` with its basis in brackets (jawata-mcp `ExperienceRetrieval`).
fn anchored(item: &str) -> bool {
    item.starts_with('[') && !item.contains("[meaning-near")
}

/// A row that records a failure: a failure mode, or an experience whose outcome says to avoid what it describes.
fn records_a_failure(item: &str) -> bool {
    item.starts_with("[failure_mode]") || item.lines().next().unwrap_or("").contains(" · failed_avoid")
}

/// The rows of a recall's answer a hire is given, with the answer's closing search line; `None` when it holds none of them, so
/// a pile of rows found by resemblance gives a hire nothing. The sentence the engine puts before such a pile goes with the pile.
pub fn rows(text: &str, which: Rows) -> Option<String> {
    let (_, items, closing) = crate::shownmemo::parts(text);
    let kept: Vec<String> = items
        .into_iter()
        .filter(|item| anchored(item) && (which == Rows::Anchored || records_a_failure(item)))
        .collect();
    if kept.is_empty() {
        return None;
    }
    Some(kept.iter().map(String::as_str).chain(closing).collect::<Vec<_>>().join("\n"))
}

/// The lines of `text`, in their order, that fit into `max_chars`: whole lines, and nothing after the first that does not fit.
/// A first line longer than the limit is cut to it, since a limit that one long row could pass would not be one.
pub fn capped(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut used = 0usize;
    for line in text.lines() {
        let needed = line.chars().count() + usize::from(!out.is_empty());
        if used + needed > max_chars {
            if out.is_empty() {
                out = if max_chars > 3 {
                    line.chars().take(max_chars - 3).collect::<String>() + "..."
                } else {
                    line.chars().take(max_chars).collect()
                };
            }
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
        used += needed;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_named_plan_is_a_hire_and_a_blank_or_missing_one_is_not() {
        assert_eq!(Some("plan-1".to_string()), plan_in(Some("plan-1")));
        assert_eq!(Some("plan-1".to_string()), plan_in(Some("  plan-1\n")), "the id is trimmed");
        assert_eq!(None, plan_in(Some("")), "an empty value is the person's own session");
        assert_eq!(None, plan_in(Some("   ")), "a blank value is the person's own session");
        assert_eq!(None, plan_in(None), "no variable is the person's own session");
    }

    #[test]
    fn the_variable_is_spelled_as_the_engine_spells_it() {
        assert_eq!("JAWATA_HIRE_PLAN", PLAN_VARIABLE);
    }

    const WORKED: &str = "[lesson] classify reads the pool index first (accepted) · when a bundle is classified · worked";
    const FAILED: &str = "[lesson] renaming classify by hand lost two callers (accepted) · when classify is renamed · failed_avoid";
    const MODE: &str = "[failure_mode] classify throws on an empty pool (accepted)";
    const NEAR: &str = "In a similar situation: Do not retry the import  · failed_avoid  [meaning-near; shares distinctive wording]";
    const MARKED_NEAR: &str = "[job] what greet is for  · [meaning-near]";
    const SEARCHED: &str = "SEARCHED: experience 3 rows.";

    #[test]
    fn the_anchored_rows_are_kept_and_the_rows_found_by_resemblance_are_not() {
        let answer = [WORKED, NEAR, FAILED, MARKED_NEAR, SEARCHED].join("\n");
        assert_eq!(Some([WORKED, FAILED, SEARCHED].join("\n")), rows(&answer, Rows::Anchored));
    }

    #[test]
    fn a_pile_with_nothing_anchored_gives_nothing() {
        let pile = ["NOTHING IS ANCHORED TO THIS CUE — the store holds no entry for it.", NEAR, MARKED_NEAR, SEARCHED].join("\n");
        assert_eq!(None, rows(&pile, Rows::Anchored));
        assert_eq!(None, rows(&pile, Rows::RecordedFailures));
        assert_eq!(None, rows("No known knowledge for this cue.", Rows::Anchored), "an answer with no row at all");
    }

    #[test]
    fn on_a_tool_call_only_the_anchored_rows_that_record_a_failure_are_kept() {
        let answer = [WORKED, FAILED, MODE, NEAR, SEARCHED].join("\n");
        assert_eq!(Some([FAILED, MODE, SEARCHED].join("\n")), rows(&answer, Rows::RecordedFailures));
        assert_eq!(None, rows(&[WORKED, NEAR].join("\n"), Rows::RecordedFailures), "a resemblance row that failed is still not anchored");
    }

    #[test]
    fn a_text_is_cut_to_whole_lines_within_the_limit() {
        let text = ["aaaa", "bbbb", "cccc"].join("\n");
        assert_eq!("aaaa\nbbbb", capped(&text, 9), "two lines and the break between them are nine characters");
        assert_eq!("aaaa", capped(&text, 8), "the second line would pass the limit, and nothing after it is tried");
        assert_eq!(text, capped(&text, 14), "everything fits");
        assert_eq!("aaaaaaa...", capped("aaaaaaaaaaaaaaaaaaaa\nb", 10), "a first line longer than the limit is cut to it");
        assert_eq!("aa", capped("aaaaaaaa", 2));
        assert!(capped(&"é".repeat(50), 10).chars().count() <= 10, "counted in characters, not bytes");
    }

    #[test]
    fn the_limits_are_the_signed_token_counts_at_four_characters_a_token() {
        assert_eq!(1_200, NOMINEE_CHARS);
        assert_eq!(4_000, PRIMER_CHARS);
    }
}
