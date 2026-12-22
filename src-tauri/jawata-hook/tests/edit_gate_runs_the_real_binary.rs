//! The `.java` edit gate, exercised through the REAL binary under its deployed
//! role name — not through `judge_edit` in isolation.
//!
//! # Why this file exists at all
//!
//! This project has shipped half a guard twice. In 3.7.2 the observer's binary
//! carried one of its two jobs; in 3.7.3 the guard's binary carried the shell
//! half and silently dropped this one, and a front-door `Edit` of a `.java`
//! file went through unblocked on a live machine. Both cutovers were decided by
//! *file existence* rather than by behaviour, and both were caught only in
//! dogfood — by a human, after shipping.
//!
//! Unit tests on the decision function cannot catch that class: they pass
//! whether or not the pipeline ever calls them. So this test spawns the built
//! executable, feeds it a real payload on stdin, and reads the JSON it prints.
//! If the wiring is removed, the decision function stays green and this goes
//! red — which is the whole point.
//!
//! It is also the gate on `BINARY_LIVE_ROLES`: the guard may only flip to its
//! binary generation when BOTH halves are proven here.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

#[path = "support/editing_rules.rs"]
mod editing_rules;

use std::io::{Read, Write};
use std::process::{Command, Stdio};

/// The binary under its guard role name. `argv[0]` selects the role, so the
/// name is load-bearing — running it as anything else exercises a different
/// role and proves nothing about this one.
const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

/// Feed one payload to the real binary as the guard, and return what it printed.
fn guard_says(payload: &str, home: &std::path::Path) -> String {
    let dir = home.join("bin");
    std::fs::create_dir_all(&dir).expect("scratch bin");
    let exe = dir.join(if cfg!(windows) { "jawata-hook-guard.exe" } else { "jawata-hook-guard" });
    // macOS validates a binary's code signature PER INODE, so overwriting an
    // executable that has already been run gets the NEXT exec SIGKILLed — the
    // process dies with no exit code at all, which reads as "the guard crashed"
    // rather than as a harness fault. It took down the v4.1.7 release job on
    // macos-14 and nowhere else. Copy ONCE per path: the file is written before
    // any exec and never overwritten after one.
    if !exe.exists() {
        std::fs::copy(HOOK, &exe).expect("copy the built binary to its role name");
    }
    // The config sits beside the binary. Without it the hook is deliberately
    // SILENT (absent config is a fail-safe case, not a crash), so the test
    // writes one.
    //
    // The url and token must be NON-EMPTY even though the guard never calls
    // them: an empty either one is rejected as unreadable and the hook goes
    // silent. The address below is deliberately dead — the guard is a LOCAL
    // decision and must answer with the resident unreachable, which is exactly
    // what this exercises.
    // The state folder is the config's `state_dir`, inside the scratch home. A program whose config has no
    // `state_dir` keeps no state at all, so the authoring window and the bounce counter live in this folder.
    let state = home.join("state");
    let config = serde_json::json!({
        "url": "http://127.0.0.1:1/mcp",
        "token": "t",
        "client": "cursor",
        "state_dir": state.display().to_string(),
    });
    std::fs::write(dir.join("hook_config.json"), config.to_string()).expect("write the hook config");
    editing_rules::write_java_rules(&dir);

    // RETRY THE EXEC, not just the copy. Linux refuses to exec a binary that is
    // still open for writing (ETXTBSY, errno 26), and these tests run
    // concurrently — each copying the same source to its own role name. The
    // race is timing-dependent: it passed locally and on x64 and failed only on
    // ubuntu-22.04-arm, which is precisely how a race hides until it does not.
    //
    // This is the SECOND copy of this dance; `fail_safe_boundary.rs` has the
    // first, with the same errno and the same reasoning. Two copies of one
    // workaround is a duplication worth extracting into a shared test helper —
    // recorded rather than done here, because it spans two integration binaries.
    let mut attempt = 0;
    let mut child = loop {
        let spawned = Command::new(&exe)
            .env("HOME", home)
            .env("USERPROFILE", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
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
    assert!(
        !home.join(".claude").exists(),
        "the guard must keep its state in the config's state_dir, not under HOME/.claude"
    );
    assert_eq!(
        Some(0),
        status.code(),
        "a guard must never fail the client — Cursor runs it failClosed, so a non-zero \
         exit is itself a block on the user's command"
    );
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    out
}

fn scratch(name: &str) -> TestDir {
    TestDir::new(&format!("jawata-editgate-e2e-{name}"))
}

/// A `.java` file as an editor with a one-byte encoding left it: `gr\xFC\xDFe` is "grüße" in ISO-8859-1 and no valid
/// UTF-8, so the hook cannot read the file as text and has nothing to compare a whole-file write with.
const NOT_READABLE_AS_TEXT: &[u8] = b"class Main {\n    // gr\xFC\xDFe\n}\n";

/// 28h-bugfixes z122 (his word 2026-12-07): an `Edit` of new logic needs no declaration any more (pinned in
/// `guard_build_instruction_edit.rs`), and since the second half of that row a `Write` over an existing file is compared
/// with the file on disk. What the gate still holds until a declaration is made is a `Write` over a file it could not
/// compare with.
#[test]
fn a_whole_file_write_over_a_java_file_that_cannot_be_compared_is_denied_by_the_real_binary() {
    let home = scratch("deny");
    // The file must EXIST — otherwise the new-file allowance would let it
    // through and this test would pass for the wrong reason.
    let target = home.join("Main.java");
    std::fs::write(&target, NOT_READABLE_AS_TEXT).unwrap();

    let payload = serde_json::json!({
        "session_id": "s-deny",
        "tool_name": "Write",
        "tool_input": { "file_path": target.to_string_lossy(), "content": "class Main { int a; }" }
    })
    .to_string();

    let out = guard_says(&payload, &home);
    let v: serde_json::Value = serde_json::from_str(&out)
        .unwrap_or_else(|e| panic!("the guard must emit JSON, got {out:?}: {e}"));

    let decision = v["hookSpecificOutput"]["permissionDecision"]
        .as_str()
        .or_else(|| v["permission"].as_str())
        .unwrap_or("");
    assert_eq!("deny", decision, "a Write over an existing .java file that could not be compared must be denied; got {out}");

    let reason = out.to_lowercase();
    assert!(reason.contains("jawata-author"), "the deny must name the authoring escape: {out}");
    assert!(reason.contains("could not be read"), "the deny must say why this write was not compared: {out}");

    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_declared_authoring_window_lets_the_next_whole_file_write_through() {
    let home = scratch("window");
    let target = home.join("Main.java");
    // A file the hook cannot compare a write with: the one whole-file write that still waits for a declaration, so the
    // window has something to open. Over a readable file the write passes with no window at all.
    std::fs::write(&target, NOT_READABLE_AS_TEXT).unwrap();

    // 1. Declare the window with a Bash command, exactly as a user would.
    let declare = serde_json::json!({
        "session_id": "s-window",
        "tool_name": "Bash",
        "tool_input": { "command": "echo jawata-author: adding a new class" }
    })
    .to_string();
    let opened = guard_says(&declare, &home);
    assert!(
        !opened.to_lowercase().contains("\"deny\""),
        "declaring an authoring window must not itself be denied: {opened}"
    );

    // 2. The SAME session's Write over the existing .java file now passes.
    let edit = serde_json::json!({
        "session_id": "s-window",
        "tool_name": "Write",
        "tool_input": { "file_path": target.to_string_lossy(), "content": "class Main { int a; }" }
    })
    .to_string();
    let out = guard_says(&edit, &home);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON");
    let decision = v["hookSpecificOutput"]["permissionDecision"]
        .as_str()
        .or_else(|| v["permission"].as_str())
        .unwrap_or("");
    assert_ne!("deny", decision, "a write inside a declared window must pass; got {out}");

    // 3. A DIFFERENT session is not covered — the window is session-scoped, or
    //    it is a standing bypass one declaration away.
    let other = serde_json::json!({
        "session_id": "s-other",
        "tool_name": "Write",
        "tool_input": { "file_path": target.to_string_lossy(), "content": "class Main { int a; }" }
    })
    .to_string();
    let out2 = guard_says(&other, &home);
    let v2: serde_json::Value = serde_json::from_str(&out2).expect("JSON");
    let d2 = v2["hookSpecificOutput"]["permissionDecision"]
        .as_str()
        .or_else(|| v2["permission"].as_str())
        .unwrap_or("");
    assert_eq!("deny", d2, "another session must NOT inherit the window; got {out2}");

    let _ = std::fs::remove_dir_all(&home);
}

/// 28h z122, the second half (his order 2026-12-07 on the open row "a whole-file overwrite of an existing Java file still
/// needs the reason stamp"): a `Write` over an existing `.java` file is compared with the file on disk, and every run of lines
/// that differs is judged the way an `Edit`'s text pair is. New logic passes with no declaration; a refactoring done by hand
/// is refused by the tool's name, through a whole-file write as through an edit.
#[test]
fn a_whole_file_write_is_compared_with_the_file_on_disk_and_judged_like_an_edit() {
    let home = scratch("compared");
    let target = home.join("Slot.java");
    let on_disk = "class Slot {\n    private long exitTs() {\n        return 1;\n    }\n}\n";
    std::fs::write(&target, on_disk).unwrap();

    // 1. NEW LOGIC: the same file with a method added. No window, no declaration.
    let with_a_method = "class Slot {\n    private long exitTs() {\n        return 1;\n    }\n\n    long doubled() {\n        return exitTs() * 2;\n    }\n}\n";
    let added = guard_says(&write_of("s-compared", &target, with_a_method), &home);
    assert_ne!("deny", decision_of(&added), "THE CLAIM: a whole-file write that only adds new logic is refused until a reason is declared: {added}");

    // 2. A REFACTORING BY HAND: the same file with one method's visibility changed. Refused, naming the tool.
    let visibility_changed = "class Slot {\n    public long exitTs() {\n        return 1;\n    }\n}\n";
    let refused = guard_says(&write_of("s-compared", &target, visibility_changed), &home);
    assert_eq!("deny", decision_of(&refused), "a visibility change done through a whole-file write went through: {refused}");
    assert!(refused.contains("change_method_signature"), "the refusal does not name the tool that does it: {refused}");

    // 3. THE SAME TEXT AGAIN changes nothing and is nobody's refactoring.
    let unchanged = guard_says(&write_of("s-compared", &target, on_disk), &home);
    assert_ne!("deny", decision_of(&unchanged), "writing the text the file already holds was refused: {unchanged}");

    let _ = std::fs::remove_dir_all(&home);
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

fn edit(session: &str, target: &std::path::Path, old: &str, new: &str) -> String {
    serde_json::json!({
        "session_id": session, "tool_name": "Edit",
        "tool_input": {"file_path": target.to_string_lossy(), "old_string": old, "new_string": new}
    })
    .to_string()
}

/// D1 and D2 through the REAL binary: a tool-shaped edit is refused BY NAME even inside an open
/// authoring window; a declaration that names the tool and its failure covers exactly ONE such
/// edit; a declaration that names a tool and no failure is itself refused; authoring still passes.
#[test]
fn a_tool_shaped_edit_is_refused_by_name_and_one_declared_failure_covers_one_edit() {
    let home = scratch("shaped");
    let target = home.join("Slot.java");
    std::fs::write(&target, "class Slot {}").unwrap();
    let (s, vis_old, vis_new) = ("s-shaped", "    private long exitTs() {", "    public long exitTs() {");

    // The window is open, as it is for all authoring.
    let opened = guard_says(&bash(s, "echo jawata-author: adding a listener class"), &home);
    assert_ne!("deny", decision_of(&opened), "{opened}");

    // 1. A visibility change by hand is refused, naming the tool, inside the window.
    let refused = guard_says(&edit(s, &target, vis_old, vis_new), &home);
    assert_eq!("deny", decision_of(&refused), "{refused}");
    assert!(refused.contains("change_method_signature"), "refusal names the tool: {refused}");

    // 2. Authoring in the same window passes (the control: the window itself still works).
    let authoring = guard_says(&edit(s, &target, "    void a() {}\n", "    void a() {}\n\n    void b() { work(); }\n"), &home);
    assert_ne!("deny", decision_of(&authoring), "authoring passes inside the window: {authoring}");

    // 3. A declaration naming the tool and no failure is refused outright.
    let empty = guard_says(&bash(s, "echo jawata-author: change_method_signature: broken"), &home);
    assert_eq!("deny", decision_of(&empty), "a tool with no named failure: {empty}");

    // 4. Named failure: it covers THE NEXT such edit...
    let named = guard_says(
        &bash(s, "echo jawata-author: change_method_signature: refused the visibility change on a private nested member"),
        &home,
    );
    assert_ne!("deny", decision_of(&named), "{named}");
    let covered = guard_says(&edit(s, &target, vis_old, vis_new), &home);
    assert_ne!("deny", decision_of(&covered), "the declared edit passes once: {covered}");

    // 5. ...and a SECOND hand edit under the same declaration is refused.
    let second = guard_says(&edit(s, &target, vis_old, vis_new), &home);
    assert_eq!("deny", decision_of(&second), "a second edit under one declaration: {second}");

    let _ = std::fs::remove_dir_all(&home);
}

/// 28h-bugfixes 2b_r T2: a visibility change on a TYPE is not change_method_signature's job (it changes a method's
/// or a constructor's visibility only), so a hand edit of it passes and names no tool.
#[test]
fn a_hand_edit_of_a_types_visibility_is_not_refused_and_names_no_tool() {
    let home = scratch("type-visibility");
    let target = home.join("Slot.java");
    std::fs::write(&target, "class Slot {\n    protected record ToTheRecord(int a) {}\n}").unwrap();
    let out = guard_says(
        &edit("s-type-vis", &target, "    protected record ToTheRecord(int a) {}", "    public record ToTheRecord(int a) {}"),
        &home,
    );
    assert_ne!("deny", decision_of(&out), "a type's visibility by hand must pass: {out}");
    assert!(!out.contains("change_method_signature"), "no tool is named for a type: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_brand_new_java_file_is_not_a_hand_edit() {
    let home = scratch("newfile");
    let target = home.join("Fresh.java"); // deliberately NOT created

    let payload = serde_json::json!({
        "session_id": "s-new",
        "tool_name": "Write",
        "tool_input": { "file_path": target.to_string_lossy() }
    })
    .to_string();

    let out = guard_says(&payload, &home);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON");
    let decision = v["hookSpecificOutput"]["permissionDecision"]
        .as_str()
        .or_else(|| v["permission"].as_str())
        .unwrap_or("");
    assert_ne!(
        "deny", decision,
        "writing a file that does not exist yet has nothing to refactor; got {out}"
    );

    let _ = std::fs::remove_dir_all(&home);
}

fn write_of(session: &str, target: &std::path::Path, content: &str) -> String {
    serde_json::json!({
        "session_id": session, "tool_name": "Write",
        "tool_input": {"file_path": target.to_string_lossy(), "content": content}
    })
    .to_string()
}

/// D24 (28h S14) through the REAL binary: a test skeleton written as a NEW file by hand is refused by
/// name, inside an open authoring window too; a test somebody wrote passes (the control); and one
/// declared failure of `generate` covers exactly one such write.
#[test]
fn a_hand_typed_test_skeleton_as_a_new_file_is_refused_by_name_and_a_written_test_passes() {
    let home = scratch("skeleton");
    let skeleton = "class OrderTest {\n    @org.junit.jupiter.api.Test\n    void place() {\n        // TODO: implement\n        fail(\"not yet implemented\");\n    }\n}\n";
    let written = "class OrderTest {\n    @org.junit.jupiter.api.Test\n    void place() {\n        assertEquals(1, new Order().place());\n    }\n}\n";
    let s = "s-skeleton";
    let (first, second) = (home.join("OrderTest.java"), home.join("OrderIT.java")); // neither is created

    let opened = guard_says(&bash(s, "echo jawata-author: adding tests for the order class"), &home);
    assert_ne!("deny", decision_of(&opened), "{opened}");

    let refused = guard_says(&write_of(s, &first, skeleton), &home);
    assert_eq!("deny", decision_of(&refused), "a skeleton typed by hand, inside the window: {refused}");
    assert!(refused.contains("generate"), "the refusal names the tool: {refused}");

    let authoring = guard_says(&write_of(s, &first, written), &home);
    assert_ne!("deny", decision_of(&authoring), "THE CONTROL: a test with an assertion passes: {authoring}");

    let named = guard_says(&bash(s, "echo jawata-author: generate: refused the skeleton for a type with no public methods"), &home);
    assert_ne!("deny", decision_of(&named), "{named}");
    let covered = guard_says(&write_of(s, &first, skeleton), &home);
    assert_ne!("deny", decision_of(&covered), "the declared failure covers one write: {covered}");
    let again = guard_says(&write_of(s, &second, skeleton), &home);
    assert_eq!("deny", decision_of(&again), "and only one: {again}");

    let _ = std::fs::remove_dir_all(&home);
}

/// D22: through the REAL binary, a grep over Java for the words of a message is refused with the lookup
/// tool that answers it named, and one difference (a single word) names no specific lookup.
#[test]
fn a_java_grep_for_a_message_is_refused_naming_find_string_literals() {
    let home = scratch("lookup-steer");
    let reason_of = |cmd: &str, session: &str| {
        let out = guard_says(&bash(session, cmd), &home);
        assert_eq!("deny", decision_of(&out), "a java grep is denied; got {out}");
        let v: serde_json::Value = serde_json::from_str(&out).expect("JSON");
        v["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .or_else(|| v["user_message"].as_str())
            .or_else(|| v["agent_message"].as_str())
            .unwrap_or("")
            .to_string()
    };
    let steered = reason_of("grep -rn \"Unable to connect to broker\" src/main/java/Thing.java", "s-lookup-1");
    assert!(steered.contains("find_string_literals"), "a message pattern names its lookup: {steered}");
    let plain = reason_of("grep -rn 'foo' src/main/java/Thing.java", "s-lookup-2");
    assert!(!plain.contains("find_string_literals"), "one word names no specific lookup: {plain}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_shell_half_still_works_after_the_edit_half_was_added() {
    // The regression this file's history demands: adding one half must not
    // quietly cost the other. Both halves, one binary, one test run.
    let home = scratch("shell");
    let payload = serde_json::json!({
        "session_id": "s-shell",
        "tool_name": "Bash",
        "tool_input": { "command": "grep -rn foo src/main/java/Thing.java" }
    })
    .to_string();

    let out = guard_says(&payload, &home);
    let v: serde_json::Value = serde_json::from_str(&out).expect("JSON");
    let decision = v["hookSpecificOutput"]["permissionDecision"]
        .as_str()
        .or_else(|| v["permission"].as_str())
        .unwrap_or("");
    assert_eq!("deny", decision, "a java grep must still be denied; got {out}");

    let _ = std::fs::remove_dir_all(&home);
}
