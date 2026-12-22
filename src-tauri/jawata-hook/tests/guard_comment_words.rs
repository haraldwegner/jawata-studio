//! Comment words are not code: the edit gate and the duplicate gate must read a Javadoc edit as prose (28h-bugfixes z200).
//!
//! An Edit whose old and new text differ only in a documentation comment was refused as a RENAME, because the word
//! `which` in prose was read as an identifier. These tests pin the wanted behaviour through the REAL guard binary
//! (tests a-d) and through the crate's pure duplicate-gate API (tests e-f).

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

use jawata_hook::dupgate::{draft_text, judge, replaced_text, Mode, Verdict};
use jawata_hook::editshape::classify;
use serde_json::json;
use std::cell::{Cell, RefCell};
#[path = "support/editing_rules.rs"]
mod editing_rules;

use std::io::{Read, Write};
use std::process::{Command, Stdio};

const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

/// Main.java: a Javadoc with prose that contains `which`, a second prose line with a `{`, and one real method.
const CLASS: &str = "class Main {\n    /**\n     * Counts the entries which, when skipped, are logged.\n     * Counts the entries which (see the log) {\n     * Keeps the total.\n     */\n    int countEntries(int x) { return x; }\n}\n";

const REASON: &str = "jawata-author: documenting a method";

/// Feed one payload to the real binary under its guard role name and return what it printed.
fn guard_says(payload: &str, home: &std::path::Path, env: &[(&str, &str)]) -> String {
    let dir = home.join("bin");
    std::fs::create_dir_all(&dir).expect("scratch bin");
    let exe = dir.join(if cfg!(windows) { "jawata-hook-guard.exe" } else { "jawata-hook-guard" });
    // Copied ONCE per path: an executable overwritten after it ran is killed by macOS on the next exec (see edit_gate_runs_the_real_binary.rs).
    if !exe.exists() {
        std::fs::copy(HOOK, &exe).expect("copy the built binary to its role name");
    }
    // The state folder is the config's `state_dir`, inside the scratch home (a program with no `state_dir` keeps no state).
    let config = serde_json::json!({
        "url": "http://127.0.0.1:1/mcp",
        "token": "t",
        "client": "cursor",
        "state_dir": home.join("state").display().to_string(),
    });
    std::fs::write(dir.join("hook_config.json"), config.to_string()).expect("write the hook config");
    editing_rules::write_java_rules(&dir);

    let mut attempt = 0;
    let mut command = Command::new(&exe);
    command
        .env("HOME", home)
        .env("USERPROFILE", home)
        .env_remove("JAWATA_HIRE_PLAN")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (name, value) in env {
        command.env(name, value);
    }
    // Retried on ETXTBSY (errno 26): these tests spawn the same copied binary concurrently.
    let mut child = loop {
        match command.spawn() {
            Ok(c) => break c,
            Err(e) if e.raw_os_error() == Some(26) && attempt < 40 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => panic!("the guard binary must be executable: {e}"),
        }
    };
    child
        .stdin
        .take()
        .expect("piped")
        .write_all(payload.as_bytes())
        .expect("write the payload");
    let status = child.wait().expect("the guard must terminate");
    assert_eq!(Some(0), status.code(), "a guard must never fail the client");
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    out
}

fn decision_of(out: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(out).unwrap_or_else(|e| panic!("JSON from {out:?}: {e}"));
    v["hookSpecificOutput"]["permissionDecision"]
        .as_str()
        .or_else(|| v["permission"].as_str())
        .unwrap_or("")
        .to_string()
}

fn bash(session: &str, command: &str) -> String {
    json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": command}}).to_string()
}

/// An Edit of Main.java replacing `old` with `new`.
fn edit(session: &str, target: &std::path::Path, old: &str, new: &str) -> String {
    json!({
        "session_id": session, "tool_name": "Edit",
        "tool_input": {"file_path": target.to_string_lossy(), "old_string": old, "new_string": new},
    })
    .to_string()
}

fn scratch(name: &str) -> TestDir {
    TestDir::new(&format!("jawata-commentwords-{name}"))
}

fn main_java(home: &std::path::Path) -> std::path::PathBuf {
    let target = home.join("Main.java");
    std::fs::write(&target, CLASS).unwrap();
    target
}

/// (a) With a documenting declaration open, a word swap inside a Javadoc line is allowed.
#[test]
fn a_javadoc_line_word_swap_is_allowed() {
    let home = scratch("a");
    let target = main_java(&home);
    let s = "s-a";
    let declared = guard_says(&bash(s, &format!("echo '{REASON}'")), &home, &[]);
    assert_ne!("deny", decision_of(&declared), "declaring must not be denied: {declared}");
    let old = "     * Counts the entries which, when skipped, are logged.";
    let new = "     * Counts the entries that, when skipped, are logged.";
    let out = guard_says(&edit(s, &target, old, new), &home, &[]);
    assert_ne!("deny", decision_of(&out), "a Javadoc word swap must not be refused as a rename: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (b) The same, with prose in the old text that looks like a signature, and a second line of prose changed.
#[test]
fn a_javadoc_prose_line_that_looks_like_a_signature_is_allowed() {
    let home = scratch("b");
    let target = main_java(&home);
    let s = "s-b";
    let declared = guard_says(&bash(s, &format!("echo '{REASON}'")), &home, &[]);
    assert_ne!("deny", decision_of(&declared), "declaring must not be denied: {declared}");
    let old = "     * Counts the entries which (see the log) {\n     * Keeps the total.";
    let new = "     * Counts the entries that (see the log) {\n     * Keeps the sum.";
    let out = guard_says(&edit(s, &target, old, new), &home, &[]);
    assert_ne!("deny", decision_of(&out), "prose inside a Javadoc must not be refused as a rename: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (c) A mid-line fragment with no comment delimiter of its own, which lies inside a `/** ... */` in the file, is allowed.
#[test]
fn a_mid_line_fragment_inside_a_javadoc_is_allowed() {
    let home = scratch("c");
    let target = main_java(&home);
    let s = "s-c";
    let declared = guard_says(&bash(s, &format!("echo '{REASON}'")), &home, &[]);
    assert_ne!("deny", decision_of(&declared), "declaring must not be denied: {declared}");
    let old = "entries which, when skipped,";
    let new = "entries that, when skipped,";
    let out = guard_says(&edit(s, &target, old, new), &home, &[]);
    assert_ne!("deny", decision_of(&out), "a fragment inside a Javadoc must not be refused as a rename: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (d) CONTROL: a real method rename is still denied, and the refusal names `rename_symbol`.
#[test]
fn a_real_method_rename_is_still_denied_and_names_rename_symbol() {
    let home = scratch("d");
    let target = main_java(&home);
    let s = "s-d";
    let declared = guard_says(&bash(s, &format!("echo '{REASON}'")), &home, &[]);
    assert_ne!("deny", decision_of(&declared), "declaring must not be denied: {declared}");
    let out = guard_says(&edit(s, &target, "int countEntries(int x) {", "int countAll(int x) {"), &home, &[]);
    assert_eq!("deny", decision_of(&out), "a real method rename must stay denied: {out}");
    assert!(out.contains("rename_symbol"), "the refusal must name rename_symbol: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (e) An Edit whose old and new differ only inside comment text does not ask the engine, and answers NoDraftMethods.
#[test]
fn a_comment_only_edit_does_not_ask_the_engine() {
    let payload = json!({
        "tool_name": "Edit",
        "tool_input": {
            "file_path": "/p/Main.java",
            "old_string": "     * Counts the entries which, when skipped, are logged.",
            "new_string": "     * Counts the entries that, when skipped, are logged.",
        }
    })
    .to_string();
    let asked = Cell::new(0u32);
    editing_rules::ensure_java_rules_beside_this_test_exe();
    let verdict = judge(Mode::Block, "Edit", "/p/Main.java", &payload, |_, _| {
        asked.set(asked.get() + 1);
        Ok(json!({"nominees": []}))
    });
    assert_eq!(0, asked.get(), "a comment-only edit must not reach the engine");
    assert_eq!(Verdict::NoDraftMethods, verdict);
}

/// (f) An Edit that adds a real method and a comment line with prose: the draft handed to the engine has the method and not the
/// comment words, and the replacing text has no comment text either.
#[test]
fn the_text_sent_to_the_engine_has_no_comment_words() {
    let payload = json!({
        "tool_name": "Edit",
        "tool_input": {
            "file_path": "/p/Main.java",
            "old_string": "    int total() { return 0; }\n",
            "new_string": "    /** Counts the values which (see x) are positive. */\n    int countPositive(java.util.List<Integer> values) { return values.size(); }\n    int total() { return 0; }\n",
        }
    })
    .to_string();
    let drafts = RefCell::new(Vec::<String>::new());
    editing_rules::ensure_java_rules_beside_this_test_exe();
    let _ = judge(Mode::Block, "Edit", "/p/Main.java", &payload, |_, draft| {
        drafts.borrow_mut().push(draft.to_string());
        Ok(json!({"nominees": []}))
    });
    let draft = drafts.borrow().first().cloned().expect("the engine must be asked for a method-adding edit");
    assert!(draft.contains("countPositive"), "the draft must carry the added method: {draft}");
    assert!(!draft.contains("which (see x)"), "the draft must not carry comment words: {draft}");
    assert!(draft_text(&payload).is_some_and(|d| !d.contains("which (see x)")));

    let with_old_comment = json!({
        "tool_name": "Edit",
        "tool_input": {
            "file_path": "/p/Main.java",
            "old_string": "    /** Counts the values which (see x) are positive. */\n    int total() { return 0; }\n",
            "new_string": "    int total() { return 0; }\n",
        }
    })
    .to_string();
    let replacing = replaced_text(&with_old_comment).expect("an Edit has a replaced text");
    assert!(!replacing.contains("which (see x)"), "the replacing text must carry no comment words: {replacing}");
}

/// (g) THE CLASSIFIER ITSELF: a pair that differs only in comment text is no shape, with the pipeline's comment skip
/// out of the way (the pure `classify` call, not the binary). A Javadoc word swap and a trailing `//` comment word swap.
#[test]
fn classify_ignores_a_word_swap_that_is_only_in_comment_text() {
    let old_doc = "     * Counts the entries which, when skipped, are logged.";
    let new_doc = "     * Counts the entries that, when skipped, are logged.";
    assert!(classify(old_doc, new_doc).is_none(), "a Javadoc word swap is prose, not a rename");
    let old_line = "    int total = 0; // which entries count";
    let new_line = "    int total = 0; // that entries count";
    assert!(classify(old_line, new_line).is_none(), "a trailing comment word swap is prose, not a rename");
}

/// (h) CONTROL for (g): a real rename of a method declaration is still a rename, with the rename shape.
#[test]
fn classify_still_names_a_real_method_rename_as_a_rename() {
    let shape = classify("int countEntries(int x) {", "int countAll(int x) {").expect("a declaration rename is a shape");
    assert_eq!("rename_symbol", shape.tool, "the rename must name rename_symbol: {shape:?}");
}
