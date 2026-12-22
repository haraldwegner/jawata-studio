//! A FILE A RUNNING HIRE HOLDS, WRITTEN BY MAIN'S OWN EDITOR, THROUGH THE REAL GUARD BINARY (28h-bugfixes 28hb-85, K28).
//!
//! With autocontinue off main changes code itself, and a hire started before the switch, or a reviewer hired beside it, may
//! still be running. The engine names a file to main's agent program (`JAWATA_HELD_FILES`) that lists what running hires
//! hold; the guard reads it and refuses the program's own editor a held file, naming the holder. The unit tests pin the
//! reading; this one pins that the refusal reaches a real edit call, and that a session told of nothing held is not judged.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

#[path = "support/editing_rules.rs"]
mod editing_rules;

use std::io::{Read, Write};
use std::process::{Command, Stdio};

const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

/// Feed one payload to the real binary under its guard role name, with optional environment variables, and return what it printed.
fn guard_says(payload: &str, home: &std::path::Path, env: &[(&str, &str)]) -> String {
    let dir = home.join("bin");
    std::fs::create_dir_all(&dir).expect("scratch bin");
    let exe = dir.join(if cfg!(windows) { "jawata-hook-guard.exe" } else { "jawata-hook-guard" });
    // Copied ONCE per path: an executable overwritten after it ran is killed by macOS on the next exec.
    if !exe.exists() {
        std::fs::copy(HOOK, &exe).expect("copy the built binary to its role name");
    }
    // The state folder is the config's `state_dir`, inside the scratch home (a program with no `state_dir` keeps no state).
    let config = serde_json::json!({
        "url": "http://127.0.0.1:1/mcp",
        "token": "t",
        "client": "claude-code",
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
        .env_remove("JAWATA_HELD_FILES")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (name, value) in env {
        command.env(name, value);
    }
    // Retried on ETXTBSY (errno 26): the tests of this file spawn the same copied binary concurrently.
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
    child.stdin.take().expect("piped").write_all(payload.as_bytes()).expect("write the payload");
    let status = child.wait().expect("the guard must terminate");
    assert_eq!(Some(0), status.code(), "a guard must never fail the client");
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    out
}

fn decision_of(out: &str) -> String {
    if out.trim().is_empty() {
        return String::new();
    }
    let v: serde_json::Value = serde_json::from_str(out).unwrap_or_else(|e| panic!("JSON from {out:?}: {e}"));
    v["hookSpecificOutput"]["permissionDecision"].as_str().or_else(|| v["permission"].as_str()).unwrap_or("").to_string()
}

/// A Write of a document: no Java gate judges it, so what refuses it here is the held-file rule alone.
fn write_of(session: &str, target: &std::path::Path) -> String {
    serde_json::json!({
        "session_id": session, "tool_name": "Write",
        "tool_input": { "file_path": target.to_string_lossy(), "content": "notes\n" }
    })
    .to_string()
}

#[test]
fn a_write_into_what_a_running_hire_holds_is_denied_naming_the_holder_and_a_file_beside_it_is_not() {
    let home = TestDir::new("jawata-heldfile-a");
    let held_folder = home.join("work").join("held");
    let free_folder = home.join("work").join("free");
    std::fs::create_dir_all(&held_folder).unwrap();
    std::fs::create_dir_all(&free_folder).unwrap();
    // the engine writes the path in its compared form: links resolved, forward slashes
    let held_form = std::fs::canonicalize(&held_folder).unwrap().to_string_lossy().replace('\\', "/");
    let held_form = held_form.strip_prefix("//?/").map(str::to_string).unwrap_or(held_form);
    let listing = home.join("held.list");
    std::fs::write(&listing, format!("{held_form}\tAda · developer (hire plan-k28)")).unwrap();
    let told = [("JAWATA_HELD_FILES", listing.to_str().unwrap())];

    let held = guard_says(&write_of("s-held", &held_folder.join("notes.md")), &home, &told);
    let free = guard_says(&write_of("s-held", &free_folder.join("notes.md")), &home, &told);
    let untold = guard_says(&write_of("s-held", &held_folder.join("notes.md")), &home, &[]);

    assert_eq!("deny", decision_of(&held), "a write into what a running hire holds went through: {held}");
    assert!(held.contains("Ada · developer (hire plan-k28)"), "the refusal does not name the holder: {held}");
    assert_ne!("deny", decision_of(&free), "a file no hire holds was refused: {free}");
    assert_ne!("deny", decision_of(&untold), "a session the engine told of nothing held was judged: {untold}");
    let _ = std::fs::remove_dir_all(&home);
}
