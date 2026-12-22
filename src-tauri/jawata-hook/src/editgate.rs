//! The `.java` hand-edit gate — the half of the guard that lived only in bash.
//!
//! # Why this file exists
//!
//! Sprint 28 replaced ten hook scripts with one binary, and the guard was
//! reverted to its script generation almost immediately: the 3.7.3 dogfood
//! caught a front-door `Edit` of a `.java` file going through **unblocked**,
//! because the binary read a shell command out of the payload and never looked
//! at *which tool* had fired. `BINARY_RETIRED_ROLES` has held the guard back
//! ever since, which is why Cursor's four hooks are still shell scripts.
//!
//! That mattered more than it looked. On Windows a `.sh` cannot run at all:
//! the hook is launched as an interactive login shell, its first act is to read
//! its payload from standard input with `cat`, no payload is piped in, and it
//! waits forever in a visible window. Under Cursor's `failClosed: true` a hook
//! that never returns **blocks the user's command** — a guard strictly worse
//! than no guard. Observed live on 2026-08-12.
//!
//! So this module is not a refactor. It is the missing half, and it is what
//! lets the guard role go binary-live, the Cursor scripts be deleted, and
//! Windows need no shell.
//!
//! # The rules
//!
//! Ported from the script generation, and changed once: until 28h-bugfixes z122
//! (his word 2026-12-07) EVERY `.java` hand-edit was denied until a reason was
//! declared. That blanket refusal is gone for an edit that carries its old and
//! new text, because [`crate::editshape`] can judge those.
//!
//! 1. An `Edit`/`MultiEdit` of a `.java` file that **performs a refactoring a
//!    tool performs** (a rename, an import, a visibility or parameter-list
//!    change, an extraction, ...) is **denied by that tool's name**, inside an
//!    authoring window too ([`judge_shaped`]). A declared failure of the tool
//!    covers one such edit.
//! 2. An `Edit`/`MultiEdit` that performs none of them is **authoring** and
//!    passes with no declaration.
//! 3. A `Write` over an **existing** `.java` file is **compared with the file
//!    on disk** (28h z122, the second half): every run of lines that differs is
//!    a text pair, judged by rules 1 and 2 like an `Edit`'s ([`pairs_against`]).
//!    Only a file that cannot be read as text is still denied until a `Bash` or
//!    jawata shell command declares `jawata-author:`, which opens a short,
//!    session-scoped window; there is then no old half to judge, so new logic
//!    cannot be told from a refactoring done by hand. The window is TTL-bounded
//!    so it cannot become a standing bypass.
//! 4. A declared `jawata-fallback:` proceeds — the declaration is the audit
//!    trail, not a bypass.
//! 5. A `Write` to a path that does **not exist** passes: a brand-new file has
//!    nothing to refactor.
//!
//! Rule 5 is the one that keeps this honest. Without it the gate would block
//! the creation of every new Java file in the project, which is authoring by
//! definition.

#[cfg(test)]
use crate::testdir::TestDir;

use crate::state::StateDir;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::editing_rules;

/// How long an authoring window stays open. Matches the script generation.
///
/// Bounded on purpose: a window that never expired would be a permanent
/// bypass one `jawata-author:` away, which is the opposite of an audit trail.
pub const WINDOW_TTL_SECS: u64 = 1800;

/// What the gate decided, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditVerdict {
    /// Not our business — not an editing tool, or not a `.java` path.
    NotApplicable,
    /// Allowed, with the reason for the audit trail.
    Allowed(&'static str),
    /// Denied, with the text the model and the human are shown.
    Denied(String),
}

/// Where a session's authoring window lives: `editgate/<session>` under the hooks' state folder (28i R1.1 F5: the hook holds no
/// path of its own, the deploy names the folder in `hook_config.json`).
pub fn window_path(state: &StateDir, session_id: &str) -> PathBuf {
    state.path()
        .join("editgate")
        .join(window_key(session_id, crate::hire::plan().as_deref()))
}

/// The name a window is kept under (28h-bugfixes H21, finding z225): the session, and for a process jawata started for a hire
/// (`JAWATA_HIRE_PLAN`, the hire's plan id) the hire too. A later hire of a seat continues the earlier one's brain session, so a
/// window keyed by the session alone let the second developer edit `.java` on the first one's declaration; outside a hire the key
/// is the session as before.
pub fn window_key(session_id: &str, hire_plan: Option<&str>) -> String {
    match hire_plan.filter(|plan| !plan.trim().is_empty()) {
        Some(plan) => format!("{session_id}-{}", plan.trim()),
        None => session_id.to_string(),
    }
}

/// Open an authoring window for this session.
///
/// Best effort by design: a window that cannot be recorded must not fail the
/// user's command. The cost of not writing it is one more declaration later,
/// which is an inconvenience; the cost of failing here is a blocked command.
pub fn open_window(state: &StateDir, session_id: &str, reason: &str) {
    let path = window_path(state, session_id);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = std::fs::write(&path, format!("{now}\t{reason}\n"));
}

/// Whether a window is open AND still fresh.
///
/// A missing file, an unreadable one, or a malformed timestamp all mean NO
/// WINDOW — the gate then applies. Failing closed is right *here* and wrong in
/// the guard as a whole: this decides whether to relax a rule, so an unreadable
/// state must not relax it.
pub fn window_is_open(state: &StateDir, session_id: &str) -> bool {
    let path = window_path(state, session_id);
    let Ok(body) = std::fs::read_to_string(&path) else {
        return false;
    };
    let Some(stamp) = body.split('\t').next() else {
        return false;
    };
    let Ok(opened) = stamp.trim().parse::<u64>() else {
        return false;
    };
    let now = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs(),
        Err(_) => return false,
    };
    now.saturating_sub(opened) < WINDOW_TTL_SECS
}

/// What stands on disk where an editing call writes, as far as the caller of [`judge_edit`] found out.
///
/// It was a bare "the path exists" until 28h z122's second half. A `Write` over an existing file was then refused
/// until a reason was declared, because a whole text has no old half to judge. The file on disk IS the old half:
/// compared with the text written, each run of lines that differs is a text pair like an `Edit`'s
/// ([`pairs_against`]), and those are judged before this gate is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnDisk {
    /// No file: the call creates one.
    Nothing,
    /// A file that was read and compared with the text a `Write` carries; every differing run of lines went through
    /// the shape check and none was refused.
    Compared,
    /// A file that was not compared: it could not be read as text, or the call carries no text.
    Unread,
}

/// The text pairs a whole-file `Write` amounts to: every run of lines that differs between the file on disk and the
/// text written, as (the lines on disk, the lines written), in file order.
///
/// A run that only ADDS lines has an empty first half, which the shape check reads as authoring, the way it reads an
/// `Edit` that inserts. Equal texts give no pair. The comparison is by whole lines, with the longest run of lines both
/// texts share kept in place, so a change at the top and one at the bottom are two pairs and not one pair holding the
/// untouched middle. Past [`COMPARE_CELLS`] cells the table is not built and the differing middle is ONE pair: coarser,
/// never silent.
pub fn pairs_against(on_disk: &str, written: &str) -> Vec<(String, String)> {
    let old: Vec<&str> = on_disk.lines().collect();
    let new: Vec<&str> = written.lines().collect();
    let mut start = 0;
    while start < old.len() && start < new.len() && old[start] == new[start] {
        start += 1;
    }
    let (mut old_end, mut new_end) = (old.len(), new.len());
    while old_end > start && new_end > start && old[old_end - 1] == new[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }
    let (old, new) = (&old[start..old_end], &new[start..new_end]);
    if old.is_empty() && new.is_empty() {
        return Vec::new();
    }
    if old.len().saturating_mul(new.len()) > COMPARE_CELLS {
        return vec![(old.join("\n"), new.join("\n"))];
    }
    // shared[i][j]: how many lines the rest of both texts, from line i and from line j, can keep in common.
    let mut shared = vec![vec![0u32; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            shared[i][j] = if old[i] == new[j] { shared[i + 1][j + 1] + 1 } else { shared[i + 1][j].max(shared[i][j + 1]) };
        }
    }
    let mut pairs = Vec::new();
    let (mut gone, mut come): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            if !gone.is_empty() || !come.is_empty() {
                pairs.push((gone.join("\n"), come.join("\n")));
                gone.clear();
                come.clear();
            }
            i += 1;
            j += 1;
        } else if j < new.len() && (i == old.len() || shared[i][j + 1] >= shared[i + 1][j]) {
            come.push(new[j]);
            j += 1;
        } else {
            gone.push(old[i]);
            i += 1;
        }
    }
    if !gone.is_empty() || !come.is_empty() {
        pairs.push((gone.join("\n"), come.join("\n")));
    }
    pairs
}

/// Whether the rules bind this call: an editing tool of the rules on a path the rules gate. An unusable rules file binds
/// nothing here (the edit gate answers that case itself).
pub fn rules_bind(tool_name: &str, edit_path: &str) -> bool {
    editing_rules::current().is_ok_and(|rules| rules.is_editing_tool(tool_name) && rules.edit_gated(edit_path))
}

/// Whether the tool is an editor of this session's own, not a jawata or other MCP tool.
fn is_own_editor_call(tool_name: &str) -> bool {
    !tool_name.starts_with("mcp__") && !tool_name.starts_with("MCP:")
}

/// Whether the payload carries text to write: a `content`, `old_string`, `new_string`, `new_str` or `edits` field,
/// under `tool_input` or at the top level.
fn own_editor_payload_has_text(payload: &str) -> bool {
    const FIELDS: &[&str] = &["content", "old_string", "new_string", "new_str", "edits"];
    let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
        return false;
    };
    let carries = |v: &serde_json::Value| FIELDS.iter().any(|f| v.get(f).is_some_and(|x| !x.is_null()));
    carries(&value) || value.get("tool_input").is_some_and(carries)
}

/// The most cells the comparison table of [`pairs_against`] may have: differing lines on disk times differing lines
/// written. Four million is two thousand changed lines against two thousand, far past a hand-written file.
pub const COMPARE_CELLS: usize = 4_000_000;

/// Rule on one editing-tool call.
///
/// `on_disk` is injected rather than probed here so the decision is
/// testable without touching the filesystem — the new-file allowance is the
/// branch most likely to regress silently, and a test that cannot exercise it
/// is how the previous generation shipped half a guard.
pub fn judge_edit(
    tool_name: &str,
    edit_path: &str,
    payload: &str,
    window_open: bool,
    on_disk: OnDisk,
) -> EditVerdict {
    match editing_rules::current() {
        Ok(rules) => {
            if !(rules.is_editing_tool(tool_name) && rules.edit_gated(edit_path)) {
                return EditVerdict::NotApplicable;
            }
        }
        Err(sentence) => {
            if is_own_editor_call(tool_name) && own_editor_payload_has_text(payload) {
                return EditVerdict::Denied(sentence);
            }
            return EditVerdict::NotApplicable;
        }
    }
    // The declared escape, same as the shell half.
    if payload.contains(crate::guard::FALLBACK_DECLARATION) {
        return EditVerdict::Allowed("declared jawata-fallback");
    }
    // Authoring new code is not a refactor.
    if window_open {
        return EditVerdict::Allowed("inside a declared authoring window");
    }
    // 28h-bugfixes z122 (his word 2026-12-07): new logic written by hand needs no declaration. An `Edit` or `MultiEdit`
    // is asked here only after each of its text pairs was judged for the shape of a refactoring a tool performs, and
    // refused by that tool's name when it had one ([`judge_shaped`], asked first by the pipeline). What is left is
    // authoring, and refusing it until a reason was stamped cost a declaration on exactly the edits that were right.
    if !tool_name.eq_ignore_ascii_case("Write") {
        return EditVerdict::Allowed("new logic by hand, no refactoring a tool performs");
    }
    match on_disk {
        // A brand-new file has nothing to refactor.
        OnDisk::Nothing => EditVerdict::Allowed("new file — nothing to refactor"),
        // 28h z122, the second half: the file on disk was the old text, every run of lines that differs was judged like
        // an Edit's pair before this was asked, and none performs a refactoring a tool performs. What is left is authoring.
        OnDisk::Compared => EditVerdict::Allowed("new logic by hand: compared with the file on disk, no refactoring a tool performs"),
        // Nothing to compare with, so new logic in it cannot be told from a rename or a move done by hand. It keeps the
        // declaration.
        OnDisk::Unread => EditVerdict::Denied(format!(
            "USE Edit, OR A JAWATA REFACTOR TOOL — a Write over {edit_path} replaces a whole existing .java file, and \
             that file could not be read as text to compare the two, so the write cannot be checked for a refactoring \
             done by hand. Renaming, moving, extracting or changing a signature by hand misses references; \
             rename_symbol / move / extract / change_method_signature do not. \
             New logic goes in with Edit, which needs no declaration. To replace the whole file all the same, declare a \
             window: run a Bash command, or a call of the jawata shell tool, containing 'jawata-author: <reason>', then \
             write (session-scoped, logged). Or declare 'jawata-fallback: <why>' on this call; the declaration is the \
             audit trail."
        )),
    }
}

// ---- D1 / D2: the shape of the edit, and the exception that covers one ------------------------

/// The tools whose refusal can be answered by a declared failure.
///
/// A declaration reads `jawata-author: <tool>: <what it did>`. The colon is the signal: without it
/// a reason such as "extract the parser into a new class" is authoring, and a reason that merely
/// STARTS with a tool's name must not be mistaken for a defect report.
pub const DECLARABLE_TOOLS: &[&str] = &[
    "organize_imports",
    "change_method_signature",
    "rename_symbol",
    "data",
    "apply_cleanup",
    "extract",
    "move",
    "inline",
    "hierarchy",
    "refactor_to_pattern",
    "generate",
];

/// What a `jawata-author:` reason says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Declaration {
    /// Authoring: opens the window, covers no tool-shaped edit.
    Authoring,
    /// Names a tool and a failure: covers exactly ONE tool-shaped edit of that tool.
    Exception { tool: &'static str, failure: String },
    /// Names a tool and no failure. Refused — there is nothing for the record to say.
    Incomplete { tool: &'static str },
}

/// Words a failure must have before it counts as named. A tool name and "broken" is not a report.
pub const MIN_FAILURE_WORDS: usize = 3;

pub fn parse_declaration(reason: &str) -> Declaration {
    let reason = reason.trim();
    let Some((head, tail)) = reason.split_once(':') else {
        return Declaration::Authoring;
    };
    let head = head.trim().to_ascii_lowercase();
    let Some(tool) = DECLARABLE_TOOLS
        .iter()
        .copied()
        .find(|t| head == *t || head.strip_prefix(*t).is_some_and(|rest| rest.starts_with('_') || rest.starts_with('.')))
    else {
        return Declaration::Authoring;
    };
    let failure = tail.trim();
    if failure.split_whitespace().count() >= MIN_FAILURE_WORDS {
        Declaration::Exception { tool, failure: failure.to_string() }
    } else {
        Declaration::Incomplete { tool }
    }
}

/// Record a one-use exception. Best effort, like the window: an exception that cannot be recorded
/// simply does not open, which is the safe direction. The limits (one use, bounded time) live in
/// [`crate::oneshot`], shared with every other record of this kind.
pub fn open_exception(state: &StateDir, session_id: &str, tool: &str, failure: &str) {
    crate::oneshot::open(state, session_id, "once", &[tool, failure]);
}

/// Consume the exception if it is fresh and names this tool. TAKING it is the point: the same
/// declaration cannot cover a second edit.
pub fn take_exception(state: &StateDir, session_id: &str, tool: &str) -> Option<String> {
    crate::oneshot::take(state, session_id, "once", |f| f.first().is_some_and(|t| t == tool))
        .and_then(|f| f.get(1).cloned())
}

/// The text of the refusal: it names the tool and the call, and says how to be covered once.
pub fn shaped_refusal(shape: &crate::editshape::Shape, edit_path: &str) -> String {
    format!(
        "USE {tool} — this edit of {edit_path} is {what}, and {tool} does it: {call}. \
         The window you opened covers authoring; it does not cover an edit a tool performs. \
         If {tool} FAILS on this case, name the failure once: run a Bash command containing \
         'jawata-author: {tool}: <what it did, at least {MIN_FAILURE_WORDS} words>', then make THIS edit — \
         the declaration covers that one edit and no other.",
        tool = shape.tool,
        what = shape.name,
        call = shape.call,
    )
}

/// Judge an edit whose shape a tool performs. `enabled` is the TEST-ONLY toggle for D1's control
/// (the check turned off lets everything through); the shipped switch is S2b's.
pub fn judge_shaped(
    shape: &crate::editshape::Shape,
    edit_path: &str,
    state: Option<&StateDir>,
    session_id: Option<&str>,
    enabled: bool,
) -> EditVerdict {
    if !enabled {
        return EditVerdict::Allowed("shape check switched off");
    }
    if let (Some(state), Some(session)) = (state, session_id) {
        if take_exception(state, session, shape.tool).is_some() {
            return EditVerdict::Allowed("a declared tool failure, used once");
        }
    }
    EditVerdict::Denied(shaped_refusal(shape, edit_path))
}

/// Debug builds only: the shipped binary has no off switch from the environment.
pub fn shape_check_enabled() -> bool {
    !(cfg!(debug_assertions) && std::env::var("JAWATA_TEST_EDITSHAPE_OFF").is_ok())
}

/// The whole text a `Write` call carries, or `None` for any other call (S14, D24: a new file can be
/// boilerplate a generator writes, which [`edit_pairs`] cannot see because a `Write` has no old text).
pub fn written_content(payload: &str) -> Option<String> {
    let value = serde_json::from_str::<serde_json::Value>(payload).ok()?;
    let input = value.get("tool_input").unwrap_or(&value);
    input.get("content").and_then(serde_json::Value::as_str).map(str::to_string)
}

/// Every (old, new) text pair the edit call carries: `Edit` has one, `MultiEdit` several, and a
/// `Write` has none — a whole file is never a refactoring of itself.
pub fn edit_pairs(payload: &str) -> Vec<(String, String)> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
        return Vec::new();
    };
    let input = value.get("tool_input").unwrap_or(&value);
    let pair = |v: &serde_json::Value| {
        let old = v.get("old_string").and_then(serde_json::Value::as_str)?;
        let new = v.get("new_string").and_then(serde_json::Value::as_str)?;
        Some((old.to_string(), new.to_string()))
    };
    if let Some(edits) = input.get("edits").and_then(serde_json::Value::as_array) {
        return edits.iter().filter_map(pair).collect();
    }
    pair(input).into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_a_language_the_rules_do_not_bind_is_not_our_business() {
        const KOTLIN_ONLY: &str = r#"{"version":1,"editors":["Edit","MultiEdit","NotebookEdit","Write"],"languages":[{"language":"kotlin","extensions":[".kt"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#;
        crate::editing_rules::with_rules(KOTLIN_ONLY, || {
            assert_eq!(EditVerdict::NotApplicable, judge_edit("Edit", "A.java", "{}", false, OnDisk::Unread));
            assert_ne!(EditVerdict::NotApplicable, judge_edit("Write", "A.kt", "{}", false, OnDisk::Unread));
        });
    }

    #[test]
    fn an_unusable_rules_file_refuses_an_own_editor_write_naming_the_file() {
        let write = r#"{"tool_name":"Write","tool_input":{"file_path":"/p/notes.md","content":"hello"}}"#;
        let read = r#"{"tool_name":"Read","tool_input":{"file_path":"/p/notes.md"}}"#;
        crate::editing_rules::with_rules("garbage", || {
            match judge_edit("Write", "/p/notes.md", write, false, OnDisk::Nothing) {
                EditVerdict::Denied(reason) => assert!(reason.contains("editing-rules.json"), "{reason}"),
                other => panic!("an unusable rules file must refuse an own editor write, got {other:?}"),
            }
            assert_eq!(EditVerdict::NotApplicable, judge_edit("mcp__jawata__files", "/p/notes.md", write, false, OnDisk::Nothing));
            assert_eq!(EditVerdict::NotApplicable, judge_edit("Read", "/p/notes.md", read, false, OnDisk::Nothing));
        });
    }

    #[test]
    fn a_build_file_named_by_whole_name_is_not_our_business() {
        crate::editing_rules::with_rules(crate::editing_rules::JAVA_RENDERED, || {
            assert_eq!(EditVerdict::NotApplicable, judge_edit("Edit", "/p/pom.xml", "{}", false, OnDisk::Unread));
            assert_eq!(EditVerdict::NotApplicable, judge_edit("Write", "/p/pom.xml", "{}", false, OnDisk::Unread));
            assert_ne!(EditVerdict::NotApplicable, judge_edit("Edit", "/p/A.java", "{}", false, OnDisk::Unread));
        });
    }

    #[test]
    fn the_editor_names_come_from_the_rules() {
        const POKE: &str = r#"{"version":1,"editors":["Poke"],"languages":[{"language":"java","extensions":[".java"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#;
        crate::editing_rules::with_rules(POKE, || {
            assert_ne!(EditVerdict::NotApplicable, judge_edit("Poke", "A.java", "{}", false, OnDisk::Unread));
            assert_eq!(EditVerdict::NotApplicable, judge_edit("Edit", "A.java", "{}", false, OnDisk::Unread));
        });
    }

    #[test]
    fn a_whole_file_write_over_a_file_that_could_not_be_compared_is_denied_and_told_where_to_go() {
        match judge_edit("Write", "/p/src/Main.java", "{}", false, OnDisk::Unread) {
            EditVerdict::Denied(reason) => {
                assert!(reason.contains("rename_symbol"), "names the tools: {reason}");
                assert!(reason.contains("jawata-author:"), "names the authoring escape");
                assert!(reason.contains("jawata-fallback:"), "names the fallback escape");
                assert!(reason.contains("Edit, which needs no declaration"), "says where new logic goes: {reason}");
                assert!(reason.contains("could not be read"), "says why this write was not compared: {reason}");
            }
            other => panic!("a Write over an existing .java file that was not compared must be denied, got {other:?}"),
        }
    }

    /// 28h z122, the second half: a whole-file write that was compared with the file on disk, and in which no run of
    /// changed lines performs a tool's refactoring, is authoring and needs no declaration.
    #[test]
    fn a_whole_file_write_that_was_compared_with_the_file_on_disk_needs_no_declaration() {
        assert!(
            matches!(judge_edit("Write", "A.java", "{}", false, OnDisk::Compared), EditVerdict::Allowed(_)),
            "THE CLAIM: a compared whole-file write of new logic is refused until a reason is declared"
        );
    }

    #[test]
    fn the_same_text_gives_no_pair_and_one_changed_line_gives_one() {
        let file = "class A {\n    int a;\n    int b;\n}\n";
        assert_eq!(Vec::<(String, String)>::new(), pairs_against(file, file), "equal texts were given a pair");
        assert_eq!(
            vec![("    int b;".to_string(), "    long b;".to_string())],
            pairs_against(file, "class A {\n    int a;\n    long b;\n}\n"),
            "one changed line is one pair of that line alone"
        );
    }

    #[test]
    fn two_changes_far_apart_are_two_pairs_and_the_lines_between_them_are_in_neither() {
        let on_disk = "class A {\n    private int a() { return 1; }\n\n    int keep() { return 0; }\n\n    void old() {}\n}\n";
        let written = "class A {\n    public int a() { return 1; }\n\n    int keep() { return 0; }\n\n    void fresh() { keep(); }\n}\n";
        assert_eq!(
            vec![
                ("    private int a() { return 1; }".to_string(), "    public int a() { return 1; }".to_string()),
                ("    void old() {}".to_string(), "    void fresh() { keep(); }".to_string()),
            ],
            pairs_against(on_disk, written),
            "THE CLAIM: a change at the top and one at the bottom are judged as one pair holding the untouched middle"
        );
    }

    #[test]
    fn added_lines_are_a_pair_with_nothing_on_the_disk_side_which_the_shape_check_reads_as_authoring() {
        let on_disk = "class A {\n    int a() { return 1; }\n}\n";
        let written = "class A {\n    int a() { return 1; }\n\n    int b() { return a() + 1; }\n}\n";
        let pairs = pairs_against(on_disk, written);
        assert_eq!(1, pairs.len(), "{pairs:?}");
        assert_eq!("", pairs[0].0, "added lines have nothing on the disk side: {pairs:?}");
        assert!(pairs[0].1.contains("int b()"), "{pairs:?}");
        assert_eq!(None, crate::editshape::classify(&pairs[0].0, &pairs[0].1), "an added method was read as a tool's refactoring");
    }

    #[test]
    fn past_the_table_limit_the_differing_middle_is_one_pair_and_nothing_is_dropped() {
        let lines = |prefix: &str, count: usize| (0..count).map(|n| format!("    int {prefix}{n};")).collect::<Vec<_>>().join("\n");
        let side = 2_001; // 2_001 * 2_001 lines is past COMPARE_CELLS
        let on_disk = format!("class A {{\n{}\n}}\n", lines("old", side));
        let written = format!("class A {{\n{}\n}}\n", lines("new", side));
        let pairs = pairs_against(&on_disk, &written);
        assert_eq!(1, pairs.len(), "past the limit the comparison answered {} pairs", pairs.len());
        assert_eq!(side, pairs[0].0.lines().count(), "lines of the file on disk were dropped");
        assert_eq!(side, pairs[0].1.lines().count(), "lines of the written text were dropped");
    }

    /// 28h-bugfixes z122 (his word 2026-12-07): the blanket refusal of a hand edit is dropped. An edit that carries its
    /// old and new text was judged for a tool's refactoring before this is asked, so what reaches it is new logic.
    #[test]
    fn new_logic_by_edit_needs_no_declaration() {
        for tool in ["Edit", "MultiEdit", "edit"] {
            assert!(
                matches!(judge_edit(tool, "A.java", "{}", false, OnDisk::Unread), EditVerdict::Allowed(_)),
                "THE CLAIM: {tool} of new logic is refused until a reason is declared"
            );
        }
    }

    #[test]
    fn every_editing_tool_is_covered() {
        for tool in ["Edit", "Write", "MultiEdit", "edit", "WRITE"] {
            assert_ne!(
                EditVerdict::NotApplicable,
                judge_edit(tool, "A.java", "{}", false, OnDisk::Unread),
                "{tool} must reach the gate"
            );
        }
        for tool in ["Write", "WRITE"] {
            // A file that stands there and was not compared, so neither the new-file allowance nor the comparison can mask a gap.
            assert!(
                matches!(judge_edit(tool, "A.java", "{}", false, OnDisk::Unread), EditVerdict::Denied(_)),
                "{tool} over an existing file that was not compared must be denied"
            );
        }
    }

    #[test]
    fn non_java_and_non_editing_calls_are_not_our_business() {
        assert_eq!(EditVerdict::NotApplicable, judge_edit("Edit", "notes.md", "{}", false, OnDisk::Unread));
        assert_eq!(EditVerdict::NotApplicable, judge_edit("Read", "A.java", "{}", false, OnDisk::Unread));
        // A path that merely mentions java is not a Java source file.
        assert_eq!(EditVerdict::NotApplicable, judge_edit("Edit", "/java/notes.txt", "{}", false, OnDisk::Unread));
    }

    #[test]
    fn a_brand_new_file_passes_because_there_is_nothing_to_refactor() {
        assert!(matches!(
            judge_edit("Write", "New.java", "{}", false, OnDisk::Nothing),
            EditVerdict::Allowed(_)
        ));
        // ...but WRITING over a file that exists replaces it whole, which is not a new file.
        assert!(matches!(
            judge_edit("Write", "New.java", "{}", false, OnDisk::Unread),
            EditVerdict::Denied(_)
        ));
    }

    #[test]
    fn a_window_is_kept_per_hire_when_one_continues_the_session_of_another() {
        // 28h-bugfixes H21, finding z225: a second developer hire continued the first one's brain session and edited .java on its window
        let first = window_key("s-dev", Some("plan-first"));
        let second = window_key("s-dev", Some("plan-second"));
        assert_ne!(first, second, "THE CLAIM: two hires sharing one brain session share one authoring window");
        assert_eq!(window_key("s-main", None), "s-main", "CONTROL: outside a hire the window is the session's, as before");
        assert_eq!(window_key("s-main", Some("  ")), "s-main", "a blank plan is no hire");
    }

    #[test]
    fn a_declared_window_covers_the_whole_file_write_and_an_expired_one_does_not() {
        assert!(matches!(
            judge_edit("Write", "A.java", "{}", true, OnDisk::Unread),
            EditVerdict::Allowed(_)
        ));
        assert!(matches!(
            judge_edit("Write", "A.java", "{}", false, OnDisk::Unread),
            EditVerdict::Denied(_)
        ));
    }

    #[test]
    fn a_declared_fallback_proceeds() {
        assert!(matches!(
            judge_edit("Write", "A.java", r#"{"x":"jawata-fallback: porting a fixture"}"#, false, OnDisk::Unread),
            EditVerdict::Allowed(_)
        ));
    }

    fn visibility_shape() -> crate::editshape::Shape {
        crate::editshape::classify("private int f() {", "public int f() {").expect("a visibility change")
    }

    #[test]
    fn a_declaration_must_carry_the_colon_and_the_failure_to_be_an_exception() {
        assert_eq!(Declaration::Authoring, parse_declaration("adding a new listener class"));
        // Starts with a tool's name but is prose: the colon is the signal.
        assert_eq!(Declaration::Authoring, parse_declaration("extract the parser into a new class"));
        assert_eq!(Declaration::Authoring, parse_declaration("unknown_tool: some words about it"));
        assert!(matches!(
            parse_declaration("extract_method: INTERNAL_ERROR source not specified on one file"),
            Declaration::Exception { tool: "extract", .. }
        ));
        assert_eq!(
            Declaration::Incomplete { tool: "rename_symbol" },
            parse_declaration("rename_symbol: broken"),
            "two words of failure is not a report"
        );
    }

    #[test]
    fn one_exception_covers_one_edit_of_its_own_tool_and_no_other() {
        let dir = TestDir::new("jawata-exception");
        let state = StateDir::new(dir.to_path_buf());
        let shape = visibility_shape();

        // No exception: refused, by name.
        match judge_shaped(&shape, "A.java", Some(&state), Some("s"), true) {
            EditVerdict::Denied(r) => assert!(r.contains(shape.tool) && r.contains(shape.call), "{r}"),
            other => panic!("{other:?}"),
        }
        // An exception for a DIFFERENT tool does not cover it, and is not spent by trying.
        open_exception(&state, "s", "rename_symbol", "refused to rename across two bundles");
        assert!(matches!(judge_shaped(&shape, "A.java", Some(&state), Some("s"), true), EditVerdict::Denied(_)));
        assert!(take_exception(&state, "s", "rename_symbol").is_some(), "still there for its own tool");
        // The right tool: covered once, then refused.
        open_exception(&state, "s", shape.tool, "the visibility change was refused with no reason");
        assert!(matches!(judge_shaped(&shape, "A.java", Some(&state), Some("s"), true), EditVerdict::Allowed(_)));
        assert!(matches!(judge_shaped(&shape, "A.java", Some(&state), Some("s"), true), EditVerdict::Denied(_)));
        // Another session never inherits it.
        open_exception(&state, "s", shape.tool, "the visibility change was refused with no reason");
        assert!(matches!(judge_shaped(&shape, "A.java", Some(&state), Some("other"), true), EditVerdict::Denied(_)));
        // The control: the check switched off lets the same edit through.
        assert!(matches!(judge_shaped(&shape, "A.java", Some(&state), Some("other"), false), EditVerdict::Allowed(_)));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_edit_call_carries_its_pairs_in_every_shape_and_a_write_carries_none() {
        let edit = r#"{"tool_input":{"file_path":"A.java","old_string":"a","new_string":"b"}}"#;
        assert_eq!(vec![("a".to_string(), "b".to_string())], edit_pairs(edit));
        let multi = r#"{"tool_input":{"edits":[{"old_string":"a","new_string":"b"},{"old_string":"c","new_string":"d"}]}}"#;
        assert_eq!(2, edit_pairs(multi).len());
        assert!(edit_pairs(r#"{"tool_input":{"file_path":"A.java","content":"x"}}"#).is_empty());
        assert_eq!(Some("x".to_string()), written_content(r#"{"tool_input":{"file_path":"A.java","content":"x"}}"#));
        assert_eq!(None, written_content(edit), "an Edit carries pairs and no whole file");
    }

    #[test]
    fn a_window_expires_and_a_missing_or_torn_one_never_opens() {
        let dir = TestDir::new("jawata-editgate");
        let state = StateDir::new(dir.to_path_buf());

        assert!(!window_is_open(&state, "no-such-session"), "a missing window is closed");

        open_window(&state, "s1", "adding a new class");
        assert!(window_is_open(&state, "s1"), "a fresh window is open");

        // Expired: stamp it well past the TTL.
        let stale = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs()
            - WINDOW_TTL_SECS
            - 60;
        std::fs::write(window_path(&state, "s2"), format!("{stale}\told\n")).unwrap();
        assert!(!window_is_open(&state, "s2"), "an expired window is closed");

        // Torn: unparseable stamp must NOT relax the gate.
        std::fs::write(window_path(&state, "s3"), "not-a-timestamp\tx\n").unwrap();
        assert!(!window_is_open(&state, "s3"), "a torn window is closed");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_authoring_window_is_kept_under_the_state_folder() {
        let dir = TestDir::new("jawata-editgate-state");
        let state = StateDir::new(dir.to_path_buf());

        open_window(&state, "s-state", "adding a new class");

        let key = window_key("s-state", crate::hire::plan().as_deref());
        assert!(dir.join("editgate").join(key).is_file(), "the window file is editgate/<session> under the state folder");
        assert!(window_is_open(&state, "s-state"), "and it counts as open");
        assert!(!dir.join(".claude").exists(), "nothing named .claude is made under the state folder");
    }
}

#[cfg(test)]
mod surface_tests {
    use super::*;

    /// A declaration covers one edit by a tool that FAILED on it, so each declarable tool is an engine tool
    /// that changes code. One the engine retired is a name no declaration can ever cite truthfully.
    #[test]
    fn every_declarable_tool_is_an_engine_tool_that_changes_code() {
        for tool in DECLARABLE_TOOLS {
            assert!(
                crate::surface::changes_code(tool),
                "'{tool}' is declarable but is not an engine tool that changes code"
            );
        }
    }
}
