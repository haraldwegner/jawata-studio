//! New method logic written by hand, through the REAL guard binary (28h-bugfixes z122, his word 2026-12-07).
//!
//! A chief engineer's BUILD instruction orders new logic that no refactoring tool performs; the developer writes it with
//! its own editor. The `.java` edit gate refused every such edit until `jawata-author:` was declared. His ruling: the
//! gate keeps refusing BY NAME an edit that performs a tool's refactoring, and the blanket refusal of new logic is dropped,
//! so an `Edit` of new logic needs no declaration. A `Write` over an existing file replaces the whole text; since the second
//! half of the row it is compared with the file on disk and judged like an Edit, so the same new logic passes that way too.
//! What still needs a declaration is a `Write` over a file the hook could not read as text: with nothing to compare, nothing
//! can tell new logic in it from a rename or a move done by hand. These tests pin all four.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

#[path = "support/editing_rules.rs"]
mod editing_rules;

use std::io::{Read, Write};
use std::process::{Command, Stdio};

const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

/// The Main.java fixture: an existing class, so the edit is a hand edit and not a new file.
const CLASS_BEFORE: &str = "class Main {\n    int total() { return 0; }\n}\n";

/// The new method logic a BUILD instruction asks for: a loop over a list, an if, a computed return.
const NEW_METHOD: &str = "\n    int countPositive(java.util.List<Integer> values) {\n        int count = 0;\n        for (int value : values) {\n            if (value > 0) {\n                count++;\n            }\n        }\n        return count;\n    }\n";

/// Feed one payload to the real binary under its guard role name, with optional environment variables, and return what it printed.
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
    assert!(!home.join(".claude").exists(), "the guard must keep its state in the config's state_dir, not under HOME/.claude");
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
    serde_json::json!({"session_id": session, "tool_name": "Bash", "tool_input": {"command": command}}).to_string()
}

fn tool(session: &str, name: &str, command: &str) -> String {
    serde_json::json!({"session_id": session, "tool_name": name, "tool_input": {"command": command}}).to_string()
}

/// The BUILD edit: an Edit of Main.java whose new_string adds the new method, after the existing one.
fn build_edit(session: &str, target: &std::path::Path) -> String {
    serde_json::json!({
        "session_id": session, "tool_name": "Edit",
        "tool_input": {
            "file_path": target.to_string_lossy(),
            "old_string": "    int total() { return 0; }\n}\n",
            "new_string": format!("    int total() {{ return 0; }}{NEW_METHOD}}}\n"),
        }
    })
    .to_string()
}

/// The same new logic as a Write of the whole file over the existing one.
fn whole_file_write(session: &str, target: &std::path::Path) -> String {
    serde_json::json!({
        "session_id": session, "tool_name": "Write",
        "tool_input": {
            "file_path": target.to_string_lossy(),
            "content": format!("class Main {{\n    int total() {{ return 0; }}{NEW_METHOD}}}\n"),
        }
    })
    .to_string()
}

/// An Edit that performs what a tool performs: the visibility of an existing method changed by hand.
fn visibility_edit(session: &str, target: &std::path::Path) -> String {
    serde_json::json!({
        "session_id": session, "tool_name": "Edit",
        "tool_input": {
            "file_path": target.to_string_lossy(),
            "old_string": "    int total() { return 0; }",
            "new_string": "    public int total() { return 0; }",
        }
    })
    .to_string()
}

fn scratch(name: &str) -> TestDir {
    TestDir::new(&format!("jawata-buildedit-{name}"))
}

fn main_java(home: &std::path::Path) -> std::path::PathBuf {
    let target = home.join("Main.java");
    std::fs::write(&target, CLASS_BEFORE).unwrap();
    target
}

/// Main.java as an editor with a one-byte encoding left it (`gr\xFC\xDFe` is "grüße" in ISO-8859-1 and no valid UTF-8):
/// the hook cannot read it as text, so it has nothing to compare a whole-file write with. Since the second half of z122
/// that is the one whole-file write that still waits for a declaration, which is what the declaration tests below need:
/// over a readable file the write passes without one, and a test of the declaration would pass whatever the declaration did.
fn main_java_not_readable_as_text(home: &std::path::Path) -> std::path::PathBuf {
    let target = home.join("Main.java");
    std::fs::write(&target, b"class Main {\n    // gr\xFC\xDFe\n    int total() { return 0; }\n}\n").unwrap();
    target
}

const REASON: &str = "jawata-author: new method logic ordered by the chief engineer BUILD instruction";

/// (a) THE CLAIM: an Edit of new method logic with no declaration is let through.
#[test]
fn new_method_logic_by_hand_needs_no_declaration() {
    let home = scratch("a");
    let target = main_java(&home);
    let out = guard_says(&build_edit("s-a", &target), &home, &[]);
    assert_ne!("deny", decision_of(&out), "new method logic written by hand was refused with no declaration: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (b) The other half of the ruling: an Edit that performs a tool's refactoring is refused by the tool's name, with no
/// declaration and inside a declared authoring window alike.
#[test]
fn an_edit_that_performs_a_tools_refactoring_is_refused_by_name_inside_a_window_too() {
    let home = scratch("b");
    let target = main_java(&home);
    let s = "s-b";
    let plain = guard_says(&visibility_edit(s, &target), &home, &[]);
    assert_eq!("deny", decision_of(&plain), "a visibility change by hand passed with no declaration: {plain}");
    assert!(plain.contains("change_method_signature"), "the refusal does not name the tool that does it: {plain}");

    let declared = guard_says(&bash(s, &format!("echo '{REASON}'")), &home, &[]);
    assert_ne!("deny", decision_of(&declared), "declaring must not be denied: {declared}");
    let windowed = guard_says(&visibility_edit(s, &target), &home, &[]);
    assert_eq!("deny", decision_of(&windowed), "an authoring window covered an edit a tool performs: {windowed}");
    assert!(windowed.contains("change_method_signature"), "the refusal inside the window does not name the tool: {windowed}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (c) THE SECOND HALF OF THE RULING (his order 2026-12-07 on the row left open): the same new logic written as a Write
/// of the whole file passes with no declaration as well. The file on disk is the old text; what differs is the added
/// method, and an added method is nobody's refactoring.
#[test]
fn the_same_new_logic_as_a_whole_file_write_needs_no_declaration() {
    let home = scratch("c");
    let target = main_java(&home);
    let out = guard_says(&whole_file_write("s-c", &target), &home, &[]);
    assert_ne!("deny", decision_of(&out), "THE CLAIM: new method logic written as a whole-file Write was refused with no declaration: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (c2) A Write over a file that could not be compared, with no declaration, is denied; the refusal names the declaration,
/// the shell tools it can be made with (the word `shell`, for a hire without Bash), and that an Edit needs none.
#[test]
fn a_whole_file_write_over_a_file_that_cannot_be_compared_is_denied_and_names_the_declaration() {
    let home = scratch("c2");
    let target = main_java_not_readable_as_text(&home);
    let out = guard_says(&whole_file_write("s-c2", &target), &home, &[]);
    assert_eq!("deny", decision_of(&out), "a Write over a .java file that could not be compared passed with no declaration: {out}");
    assert!(out.contains("jawata-author:"), "the refusal names the declaration: {out}");
    assert!(out.contains("shell"), "the refusal names the jawata shell tool, for a hire without Bash: {out}");
    assert!(out.contains("Edit"), "the refusal says that an Edit of new logic needs no declaration: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (d1) After ONE Bash declaration in the same session, the same Write is allowed.
#[test]
fn one_bash_declaration_lets_the_whole_file_write_through() {
    let home = scratch("d1");
    let target = main_java_not_readable_as_text(&home);
    let s = "s-d1";
    let declared = guard_says(&bash(s, &format!("echo '{REASON}'")), &home, &[]);
    assert_ne!("deny", decision_of(&declared), "declaring must not be denied: {declared}");
    let written = guard_says(&whole_file_write(s, &target), &home, &[]);
    assert_ne!("deny", decision_of(&written), "the declared write must pass: {written}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (d2) The same, with the declaration made as jawata's shell tool under `mcp__jawata__shell`.
#[test]
fn one_declaration_through_the_mcp_jawata_shell_lets_the_whole_file_write_through() {
    let home = scratch("d2");
    let target = main_java_not_readable_as_text(&home);
    let s = "s-d2";
    let declared = guard_says(&tool(s, "mcp__jawata__shell", &format!("echo '{REASON}'")), &home, &[]);
    assert_ne!("deny", decision_of(&declared), "declaring must not be denied: {declared}");
    let written = guard_says(&whole_file_write(s, &target), &home, &[]);
    assert_ne!("deny", decision_of(&written), "the declared write must pass: {written}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (d3) The same, with the declaration made as `MCP:shell`.
#[test]
fn one_declaration_through_the_mcp_colon_shell_lets_the_whole_file_write_through() {
    let home = scratch("d3");
    let target = main_java_not_readable_as_text(&home);
    let s = "s-d3";
    let declared = guard_says(&tool(s, "MCP:shell", &format!("echo '{REASON}'")), &home, &[]);
    assert_ne!("deny", decision_of(&declared), "declaring must not be denied: {declared}");
    let written = guard_says(&whole_file_write(s, &target), &home, &[]);
    assert_ne!("deny", decision_of(&written), "the declared write must pass: {written}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (e) For a hire (JAWATA_HIRE_PLAN set on both hook processes), one declaration opens the window; a declaration
/// made WITHOUT the variable does not open the window for a write made WITH it.
#[test]
fn a_hires_declaration_opens_only_that_hires_window() {
    let home = scratch("e");
    let target = main_java_not_readable_as_text(&home);
    let s = "s-e";
    let hire = [("JAWATA_HIRE_PLAN", "plan-test")];

    let declared = guard_says(&bash(s, &format!("echo '{REASON}'")), &home, &hire);
    assert_ne!("deny", decision_of(&declared), "declaring for a hire must not be denied: {declared}");
    let written = guard_says(&whole_file_write(s, &target), &home, &hire);
    assert_ne!("deny", decision_of(&written), "the hire's declared write must pass: {written}");

    // the hire key stays separate: a declaration without the variable does not cover the hire's write
    let other_home = scratch("e-other");
    let other_target = main_java_not_readable_as_text(&other_home);
    let plain = guard_says(&bash(s, &format!("echo '{REASON}'")), &other_home, &[]);
    assert_ne!("deny", decision_of(&plain), "{plain}");
    let not_covered = guard_says(&whole_file_write(s, &other_target), &other_home, &hire);
    assert_eq!("deny", decision_of(&not_covered), "a declaration without the hire key must not cover the hire's write: {not_covered}");

    let _ = std::fs::remove_dir_all(&home);
    let _ = std::fs::remove_dir_all(&other_home);
}
