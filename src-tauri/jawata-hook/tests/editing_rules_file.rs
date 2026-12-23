//! The editing rules come from `editing-rules.json` beside the binary, through the REAL binary under its guard role name.
//!
//! The studio writes the rendered rules next to `hook_config.json`; the hook no longer holds its own editor list or its
//! own `.java` test. A missing file refuses an own-editor write with a sentence naming the file; a file that does not
//! bind the file's language lets the write through; a file that binds Java refuses a tool-shaped edit by the tool's name.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

#[path = "support/editing_rules.rs"]
mod editing_rules;

use std::io::{Read, Write};
use std::process::{Command, Stdio};

/// The binary under its guard role name. `argv[0]` selects the role, so the name is load-bearing.
const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

/// The rules of a language the Java rules do not bind.
const KOTLIN_RULES: &str = r#"{"version":1,"editors":["Edit","MultiEdit","NotebookEdit","Write"],"languages":[{"language":"kotlin","extensions":[".kt"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#;

/// Feed one payload to the real binary as the guard, and return what it printed. Writes `hook_config.json` beside the
/// binary, as `guard_says` does in `edit_gate_runs_the_real_binary.rs`.
fn guard_says(payload: &str, home: &std::path::Path) -> String {
    let dir = home.join("bin");
    std::fs::create_dir_all(&dir).expect("scratch bin");
    let exe = dir.join(if cfg!(windows) { "jawata-hook-guard.exe" } else { "jawata-hook-guard" });
    // Copy ONCE per path: macOS validates a binary's signature per inode, so an overwrite after an exec kills the next exec.
    if !exe.exists() {
        std::fs::copy(HOOK, &exe).expect("copy the built binary to its role name");
    }
    let state = home.join("state");
    let config = serde_json::json!({
        "url": "http://127.0.0.1:1/mcp",
        "token": "t",
        "client": "cursor",
        "state_dir": state.display().to_string(),
    });
    std::fs::write(dir.join("hook_config.json"), config.to_string()).expect("write the hook config");

    // Retry the exec on ETXTBSY (errno 26): these tests run concurrently and each copies the same source.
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
    assert_eq!(Some(0), status.code(), "a guard must never fail the client; a non-zero exit is a block");
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    out
}

/// Writes the editing rules (or none, for `None`) into the folder beside the binary, then asks the guard.
fn guard_with_rules(rules: Option<&str>, payload: &str, home: &std::path::Path) -> String {
    let dir = home.join("bin");
    std::fs::create_dir_all(&dir).expect("scratch bin");
    if let Some(text) = rules {
        editing_rules::write_rules(&dir, text);
    }
    guard_says(payload, home)
}

fn scratch(name: &str) -> TestDir {
    TestDir::new(&format!("jawata-editing-rules-{name}"))
}

fn decision_of(out: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(out).unwrap_or_else(|e| panic!("JSON from {out:?}: {e}"));
    v["hookSpecificOutput"]["permissionDecision"]
        .as_str()
        .or_else(|| v["permission"].as_str())
        .unwrap_or("")
        .to_string()
}

fn edit(session: &str, target: &std::path::Path, old: &str, new: &str) -> String {
    serde_json::json!({
        "session_id": session, "tool_name": "Edit",
        "tool_input": {"file_path": target.to_string_lossy(), "old_string": old, "new_string": new}
    })
    .to_string()
}

fn write_of(session: &str, target: &std::path::Path, content: &str) -> String {
    serde_json::json!({
        "session_id": session, "tool_name": "Write",
        "tool_input": {"file_path": target.to_string_lossy(), "content": content}
    })
    .to_string()
}

const VIS_OLD: &str = "    private long exitTs() {";
const VIS_NEW: &str = "    public long exitTs() {";

/// The rules name only another language: a `.java` file is not bound, so the rename-shaped edit that is refused by name
/// today must not be refused.
#[test]
fn a_java_file_is_free_when_the_rendered_rules_do_not_name_java() {
    let home = scratch("kotlin-only");
    let target = home.join("Slot.java");
    std::fs::write(&target, "class Slot {\n    private long exitTs() {\n        return 1;\n    }\n}\n").unwrap();

    let out = guard_with_rules(Some(KOTLIN_RULES), &edit("s-kotlin", &target, VIS_OLD, VIS_NEW), &home);
    assert_ne!("deny", decision_of(&out), "a .java file the rules do not bind must not be refused: {out}");

    let _ = std::fs::remove_dir_all(&home);
}

/// No `editing-rules.json` beside the binary: an own-editor write is refused, and the sentence names the file.
#[test]
fn a_missing_editing_rules_file_refuses_an_own_editor_write_with_a_sentence_naming_it() {
    let home = scratch("missing");
    let target = home.join("scratch").join("notes.md");

    let out = guard_with_rules(None, &write_of("s-missing", &target, "some notes\n"), &home);
    assert_eq!("deny", decision_of(&out), "an own-editor write without the rules file must be refused: {out}");
    assert!(out.contains("editing-rules.json"), "the refusal names the rules file: {out}");

    let _ = std::fs::remove_dir_all(&home);
}

/// The Java rules: a developer's new file in a language the rules do not bind passes.
#[test]
fn a_developers_write_of_a_cpp_file_passes_with_no_cpp_bound() {
    let home = scratch("cpp");
    let target = home.join("scratch").join("new.cpp");

    let out = guard_with_rules(Some(editing_rules::JAVA_RULES), &write_of("s-cpp", &target, "int main() { return 0; }\n"), &home);
    assert_ne!("deny", decision_of(&out), "a .cpp file the rules do not bind must pass: {out}");

    let _ = std::fs::remove_dir_all(&home);
}

/// The Java rules present: the same rename-shaped edit of a `.java` file is refused, naming the tool.
#[test]
fn a_present_java_rules_file_still_refuses_the_rename_shaped_edit_by_the_tools_name() {
    let home = scratch("java");
    let target = home.join("Slot.java");
    std::fs::write(&target, "class Slot {\n    private long exitTs() {\n        return 1;\n    }\n}\n").unwrap();

    let out = guard_with_rules(Some(editing_rules::JAVA_RULES), &edit("s-java", &target, VIS_OLD, VIS_NEW), &home);
    assert_eq!("deny", decision_of(&out), "a visibility change by hand on a .java file must be refused: {out}");
    assert!(out.contains("change_method_signature"), "the refusal names the tool: {out}");

    let _ = std::fs::remove_dir_all(&home);
}

/// A developer's write of a `.cpp` file passes when C++ and Java are both bound by the rendered rules.
#[test]
fn a_developers_write_of_a_cpp_file_passes_with_cpp_bound_with_java() {
    let home = scratch("cpp-with-java");
    let target = home.join("scratch").join("new.cpp");

    let out = guard_with_rules(Some(editing_rules::CPP_AND_JAVA_RULES), &write_of("s-cpp-java", &target, "int main() { return 0; }\n"), &home);
    assert_ne!("deny", decision_of(&out), "a .cpp file with C++ and Java bound must pass: {out}");

    let _ = std::fs::remove_dir_all(&home);
}

/// A developer's write of a `.cpp` file passes when C++ alone is bound by the rendered rules.
#[test]
fn a_developers_write_of_a_cpp_file_passes_with_cpp_bound_alone() {
    let home = scratch("cpp-alone");
    let target = home.join("scratch").join("new.cpp");

    let out = guard_with_rules(Some(editing_rules::CPP_ONLY_RULES), &write_of("s-cpp-alone", &target, "int main() { return 0; }\n"), &home);
    assert_ne!("deny", decision_of(&out), "a .cpp file with C++ alone bound must pass: {out}");

    let _ = std::fs::remove_dir_all(&home);
}

/// With C++ and Java bound, a tool-shaped edit of a `.java` file is refused by the tool's name, and a `.cpp` write in
/// the same scratch home still passes.
#[test]
fn with_cpp_bound_with_java_an_edit_of_a_java_file_is_refused_by_the_tools_name_and_a_cpp_write_passes_in_the_same_run() {
    let home = scratch("cpp-java-same-run");
    let slot = home.join("Slot.java");
    std::fs::write(&slot, "class Slot {\n    private long exitTs() {\n        return 1;\n    }\n}\n").unwrap();

    let java_out = guard_with_rules(Some(editing_rules::CPP_AND_JAVA_RULES), &edit("s-same-java", &slot, VIS_OLD, VIS_NEW), &home);
    assert_eq!("deny", decision_of(&java_out), "a visibility change by hand on a .java file must be refused: {java_out}");
    assert!(java_out.contains("change_method_signature"), "the refusal names the tool: {java_out}");

    let cpp = home.join("scratch").join("new.cpp");
    let cpp_out = guard_with_rules(Some(editing_rules::CPP_AND_JAVA_RULES), &write_of("s-same-cpp", &cpp, "int main() { return 0; }\n"), &home);
    assert_ne!("deny", decision_of(&cpp_out), "a .cpp write in the same run must pass: {cpp_out}");

    let _ = std::fs::remove_dir_all(&home);
}

/// The language entry of the rendered rules named `language`, if there is one.
fn language_entry<'a>(rules: &'a serde_json::Value, language: &str) -> Option<&'a serde_json::Value> {
    rules["languages"].as_array()?.iter().find(|e| e["language"].as_str() == Some(language))
}

/// Each constant binds C++ with the free rule and `.cpp`; only the combined text also binds Java.
#[test]
fn the_rendered_rules_bind_cpp_with_the_free_rule_and_the_cpp_extension() {
    let both: serde_json::Value = serde_json::from_str(editing_rules::CPP_AND_JAVA_RULES).expect("CPP_AND_JAVA_RULES is JSON");
    let only: serde_json::Value = serde_json::from_str(editing_rules::CPP_ONLY_RULES).expect("CPP_ONLY_RULES is JSON");
    for (name, rules) in [("CPP_AND_JAVA_RULES", &both), ("CPP_ONLY_RULES", &only)] {
        let cpp = language_entry(rules, "cpp").unwrap_or_else(|| panic!("{name}: no cpp entry"));
        assert_eq!(Some("FREE"), cpp["ownEditor"].as_str(), "{name}: the cpp entry's ownEditor is not FREE");
        let has_cpp = cpp["extensions"].as_array().map(|e| e.iter().any(|x| x.as_str() == Some(".cpp"))).unwrap_or(false);
        assert!(has_cpp, "{name}: the cpp entry's extensions lack .cpp");
    }
    let java = language_entry(&both, "java").unwrap_or_else(|| panic!("CPP_AND_JAVA_RULES: no java entry"));
    assert_eq!(Some("AUTHORING_ONLY"), java["ownEditor"].as_str(), "CPP_AND_JAVA_RULES: the java entry's ownEditor is not AUTHORING_ONLY");
    let has_java = java["extensions"].as_array().map(|e| e.iter().any(|x| x.as_str() == Some(".java"))).unwrap_or(false);
    assert!(has_java, "CPP_AND_JAVA_RULES: the java entry's extensions lack .java");
    assert!(language_entry(&only, "java").is_none(), "CPP_ONLY_RULES names java, but it must not");
}

/// Scans one source text for the forbidden lines of the hook's own editor list and its `.java` test. Returns the line
/// number, the line and the pattern of every hit. Comments (lines whose trimmed text starts with `//`) are not scanned,
/// and nothing from the first `#[cfg(test)]` that opens a `mod` to the end of the file is scanned.
fn scan_hook_source(text: &str) -> Vec<(usize, String, &'static str)> {
    // The language-name test (a Grep's `type` argument) and the folder-name test (a `java` path component) of guard.rs are
    // not extension tests; they stay until the rules carry a language name (finding of M2b).
    const FORBIDDEN: [&str; 8] = [
        "EDITING_TOOLS",
        "fn is_java_source",
        "fn is_editing_tool",
        "ends_with(\".java\")",
        "Some(\"java\")",
        "contains(\".java\")",
        "match_indices(\".java\")",
        "matches!(tool, \"Edit\" | \"Write\" | \"NotebookEdit\" | \"Bash\")",
    ];
    let lines: Vec<&str> = text.lines().collect();
    let cut = (0..lines.len())
        .find(|&i| {
            lines[i].trim() == "#[cfg(test)]"
                && lines.get(i + 1).map(|next| next.trim_start().starts_with("mod ")).unwrap_or(false)
        })
        .unwrap_or(lines.len());
    let mut hits = Vec::new();
    for (index, line) in lines[..cut].iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        for pattern in FORBIDDEN {
            if trimmed.contains(pattern) {
                hits.push((index + 1, trimmed.to_string(), pattern));
            }
        }
    }
    hits
}

/// The hook's modules hold no editor list and no `.java` test of their own; the rules come from the file.
#[test]
fn no_hook_module_holds_its_own_editor_list_or_dot_java_test() {
    // Positive control: the scanner must find a forbidden text, or a pass below proves nothing.
    let control = scan_hook_source("fn check() { let t = EDITING_TOOLS; }\n");
    assert!(!control.is_empty(), "the scanner must find a forbidden text in its control string");

    let mut found = Vec::new();
    for name in ["editgate.rs", "dupgate.rs", "pipeline.rs", "guard.rs", "javawatch.rs"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join(name);
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        for (line_no, line, pattern) in scan_hook_source(&text) {
            found.push(format!("{}:{}: `{}` contains {}", path.display(), line_no, line, pattern));
        }
    }
    assert!(found.is_empty(), "the hook holds its own editor list or .java test; the rules are the file's:\n{}", found.join("\n"));
}

/// The scanner finds each of the three texts moved out of the hook's modules, and not the same texts in a comment.
#[test]
fn the_fence_scanner_finds_each_moved_site_pattern() {
    let controls = [
        "fn a() { let g = x.contains(\".java\"); }\n",
        "fn b() { let g = x.match_indices(\".java\"); }\n",
        "fn c() { let t = matches!(tool, \"Edit\" | \"Write\" | \"NotebookEdit\" | \"Bash\"); }\n",
    ];
    for text in controls {
        assert!(!scan_hook_source(text).is_empty(), "the scanner must find a forbidden text in {text}");
    }
    let comments = [
        "// let g = x.contains(\".java\");\n",
        "// let g = x.match_indices(\".java\");\n",
        "// let t = matches!(tool, \"Edit\" | \"Write\" | \"NotebookEdit\" | \"Bash\");\n",
    ];
    for text in comments {
        assert!(scan_hook_source(text).is_empty(), "a comment is not scanned: {text}");
    }
}
