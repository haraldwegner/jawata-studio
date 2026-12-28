//! The try-first rule for the agent's OWN `Grep`, `Glob` and `Read` tools, exercised through the
//! REAL binary under its guard role name (z129 (a)).
//!
//! A shell search over `.java` is refused unless the command carries `jawata-fallback:`; the same
//! search made by the agent's own Grep/Glob/Read tool used to pass unjudged, because the guard read
//! only shell commands and the edit paths. These tests pin the rule on the three own tools.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

#[path = "support/editing_rules.rs"]
mod editing_rules;

use std::io::{Read, Write};
use std::process::{Command, Stdio};

const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

/// Feed one payload to the real binary as the guard, and return what it printed.
fn guard_says(payload: &str, home: &std::path::Path) -> String {
    let dir = home.join("bin");
    std::fs::create_dir_all(&dir).expect("scratch bin");
    let exe = dir.join(if cfg!(windows) { "jawata-hook-guard.exe" } else { "jawata-hook-guard" });
    // Copy ONCE per path: overwriting an executable that has already run gets the next exec killed
    // on macOS (see edit_gate_runs_the_real_binary.rs).
    if !exe.exists() {
        std::fs::copy(HOOK, &exe).expect("copy the built binary to its role name");
    }
    // The state folder is the config's `state_dir`, inside the scratch home (a program with no `state_dir` keeps no state).
    let state = home.join("state");
    let config = serde_json::json!({
        "url": "http://127.0.0.1:1/mcp",
        "token": "t",
        "client": "cursor",
        "state_dir": state.display().to_string(),
    });
    std::fs::write(dir.join("hook_config.json"), config.to_string()).expect("write the hook config");
    editing_rules::write_java_rules(&dir);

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
    assert!(!home.join(".claude").exists(), "the guard must keep its state in the config's state_dir, not under HOME/.claude");
    assert_eq!(Some(0), status.code(), "a guard must never fail the client");
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    out
}

fn scratch(name: &str) -> TestDir {
    TestDir::new(&format!("jawata-own-reads-{name}"))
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

fn own(session: &str, tool: &str, input: serde_json::Value) -> String {
    serde_json::json!({"session_id": session, "tool_name": tool, "tool_input": input}).to_string()
}

/// (1) A Grep with `glob: "*.java"` and no declaration is denied, and the reason names the declaration.
#[test]
fn a_grep_over_java_files_by_glob_is_denied_without_a_declaration() {
    let home = scratch("grep-glob");
    let out = guard_says(&own("s-glob", "Grep", serde_json::json!({"pattern": "Unable", "glob": "*.java"})), &home);
    assert_eq!("deny", decision_of(&out), "a Grep over .java by glob is denied; got {out}");
    assert!(out.contains("jawata-fallback:"), "the deny names the declaration: {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (2) A Glob for `**/*.java` is denied.
#[test]
fn a_glob_for_java_files_is_denied() {
    let home = scratch("glob");
    let out = guard_says(&own("s-globtool", "Glob", serde_json::json!({"pattern": "**/*.java"})), &home);
    assert_eq!("deny", decision_of(&out), "a Glob for .java is denied; got {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (3) A Read of a `.java` file is denied.
#[test]
fn a_read_of_a_java_file_is_denied() {
    let home = scratch("read");
    let target = home.join("Main.java");
    std::fs::write(&target, "class Main {}").unwrap();
    let out = guard_says(
        &own("s-read", "Read", serde_json::json!({"file_path": target.to_string_lossy()})),
        &home,
    );
    assert_eq!("deny", decision_of(&out), "a Read of Main.java is denied; got {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (4) A Grep with `type: "java"` is denied.
#[test]
fn a_grep_with_java_type_is_denied() {
    let home = scratch("grep-type");
    let out = guard_says(&own("s-type", "Grep", serde_json::json!({"pattern": "Unable", "type": "java"})), &home);
    assert_eq!("deny", decision_of(&out), "a Grep with type java is denied; got {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (5) A Grep whose path is a folder holding a `.java` file directly is denied; with `glob: "*.rs"`
/// the same call is not a Java search and is allowed.
#[test]
fn a_grep_over_a_folder_of_java_is_denied_and_a_rust_glob_there_is_allowed() {
    let home = scratch("grep-folder");
    std::fs::write(home.join("Main.java"), "class Main {}").unwrap();
    let folder = home.to_string_lossy().to_string();

    let denied = guard_says(&own("s-folder", "Grep", serde_json::json!({"pattern": "Unable", "path": folder})), &home);
    assert_eq!("deny", decision_of(&denied), "a Grep over a Java folder is denied; got {denied}");

    let allowed = guard_says(
        &own("s-folder", "Grep", serde_json::json!({"pattern": "Unable", "path": folder, "glob": "*.rs"})),
        &home,
    );
    assert_ne!("deny", decision_of(&allowed), "a Grep over a folder with a non-Java glob passes; got {allowed}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (6) A Grep over a markdown file and a Read of a markdown file are allowed.
#[test]
fn a_grep_and_a_read_of_a_markdown_file_are_allowed() {
    let home = scratch("notes");
    let notes = home.join("notes.md");
    std::fs::write(&notes, "# notes\n").unwrap();
    let path = notes.to_string_lossy().to_string();

    let grep = guard_says(&own("s-notes", "Grep", serde_json::json!({"pattern": "notes", "path": path})), &home);
    assert_ne!("deny", decision_of(&grep), "a Grep over notes.md passes; got {grep}");

    let read = guard_says(&own("s-notes", "Read", serde_json::json!({"file_path": path})), &home);
    assert_ne!("deny", decision_of(&read), "a Read of notes.md passes; got {read}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (7) A declaration in the pattern itself (a final regex alternative) lets a Grep over a Java file through.
#[test]
fn a_java_grep_with_a_declaration_in_its_pattern_is_allowed() {
    let home = scratch("decl-pattern");
    let target = home.join("Main.java");
    std::fs::write(&target, "class Main {}").unwrap();
    let pattern = "Unable to connect|jawata-fallback: the log line is not a symbol";
    let out = guard_says(
        &own("s-decl", "Grep", serde_json::json!({"pattern": pattern, "path": target.to_string_lossy()})),
        &home,
    );
    assert_ne!("deny", decision_of(&out), "a declared Grep passes; got {out}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (8) One-use declaration made in a shell command: a Read of a Java file is denied, the shell
/// declaration opens the record, the next Read is allowed once, and the one after is denied again.
#[test]
fn a_shell_declaration_covers_exactly_one_own_read() {
    let home = scratch("one-use");
    let target = home.join("Main.java");
    std::fs::write(&target, "class Main {}").unwrap();
    let read = own("s-once", "Read", serde_json::json!({"file_path": target.to_string_lossy()}));

    let first = guard_says(&read, &home);
    assert_eq!("deny", decision_of(&first), "the first Read is denied; got {first}");

    let declared = guard_says(&bash("s-once", "echo jawata-fallback: fixture has no bindings"), &home);
    assert_ne!("deny", decision_of(&declared), "the declaring shell call is not denied: {declared}");

    let once = guard_says(&read, &home);
    assert_ne!("deny", decision_of(&once), "the declared Read is allowed once; got {once}");

    let again = guard_says(&read, &home);
    assert_eq!("deny", decision_of(&again), "and a second identical Read is denied again; got {again}");
    let _ = std::fs::remove_dir_all(&home);
}

/// (9) An open `jawata-author:` window lets an own Read of a Java file through.
#[test]
fn an_open_authoring_window_lets_an_own_java_read_through() {
    let home = scratch("window");
    let target = home.join("Main.java");
    std::fs::write(&target, "class Main {}").unwrap();
    let s = "s-window-read";

    let opened = guard_says(&bash(s, "echo jawata-author: new test fixture"), &home);
    assert_ne!("deny", decision_of(&opened), "{opened}");

    let out = guard_says(&own(s, "Read", serde_json::json!({"file_path": target.to_string_lossy()})), &home);
    assert_ne!("deny", decision_of(&out), "a Read inside an authoring window passes; got {out}");
    let _ = std::fs::remove_dir_all(&home);
}
