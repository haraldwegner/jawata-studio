//! EVERY ROLE IN ANTIGRAVITY'S DIALECT, through the REAL binary under its deployed role names (28h z68, z61).
//!
//! `agy`'s `PreToolUse` hook sends `{"toolCall":{"name","args"},"conversationId","cwd","workspacePaths",…}`. Measured against agy 1.5.17
//! (2026-11-26): `{"decision":"deny","reason":…}` refuses the call; NOTHING on stdout leaves it to agy's own permission rules; `{}` or an
//! empty decision REFUSES it; `"allow"` approves it past those rules; a non-zero exit refuses it. So the one thing this adapter may print is
//! a refusal. Every case below spawns the built executable.
//!
//! The other events, measured the same day: `SessionStart`, `PreInvocation` (before every model call) and `PostInvocation` take
//! `{"injectSteps":[{"systemMessage":{"systemMessage":…}}]}` and the model reads it; `PreToolUse` and `PostToolUse` can add NOTHING to a call
//! they let through, so their text is held for the next `PreInvocation`; `Stop` takes `{"decision":"continue","reason":…}`.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

#[path = "support/scratch_root.rs"]
mod scratch_root;
use scratch_root::scratch_root;

#[path = "support/editing_rules.rs"]
mod editing_rules;

/// A home of the person's, NOT under the platform temp folder (which the containment rule allows as scratch).
struct Machine {
    home: PathBuf,
    /// The engine the deployed config names; nothing listens there unless a test starts one.
    url: String,
    /// The plan id of a hire, where the hook is run as a hire's program runs it (the engine's `JAWATA_HIRE_PLAN`); none is the
    /// person's own conversation.
    hire_plan: Option<String>,
}

impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

impl Machine {
    fn new(name: &str) -> Self {
        // NOT under the platform temp folder nor /tmp (the containment rule allows both as scratch): `scratch_root()` is outside both
        let home = scratch_root().join(format!("jawata-agy-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for dir in ["project", "private", "bin", ".gemini/config/skills/refactor"] {
            std::fs::create_dir_all(home.join(dir)).expect("scratch home");
        }
        let machine = Self { home, url: "http://127.0.0.1:1/mcp".into(), hire_plan: None };
        for role in ["guard", "primer", "userprompt", "recall", "observer", "stop"] {
            std::fs::copy(HOOK, machine.binary(role)).expect("copy the built binary to its role name");
        }
        // The studio writes editing-rules.json beside hook_config.json when it deploys the hooks (6fee061); the hook reads it from the folder of its own executable.
        editing_rules::write_java_rules(&machine.home.join("bin"));
        machine.configure();
        machine
    }

    fn with_engine(name: &str) -> Self {
        let mut machine = Self::new(name);
        machine.url = engine();
        machine.configure();
        machine
    }

    fn binary(&self, role: &str) -> PathBuf {
        self.home.join("bin").join(format!("jawata-hook-{role}{}", if cfg!(windows) { ".exe" } else { "" }))
    }

    /// The state folder is the config's `state_dir`: `bin/state` inside the scratch home. A program whose
    /// config has no `state_dir` keeps no state at all.
    fn configure(&self) {
        let config = json!({ "url": self.url, "token": "t", "client": "antigravity", "state_dir": self.home.join("bin/state").display().to_string() });
        std::fs::write(self.home.join("bin/hook_config.json"), config.to_string()).expect("write the hook config");
    }

    /// One call, as agy puts it to the hook. The hook is started in the folder of `hooks.json`, never in the agent's own.
    fn says(&self, tool: &str, args: serde_json::Value) -> String {
        let project = self.home.join("project");
        let payload = serde_json::json!({
            "hookEventName": "PreToolUse",
            "conversationId": "c-1",
            "cwd": project,
            "workspacePaths": [project],
            "transcriptPath": self.home.join(".gemini/antigravity-cli/brain/c-1/transcript_full.jsonl"),
            "stepIdx": 2,
            "toolCall": { "id": "call_1", "name": tool, "args": args },
        });
        self.raw(&payload.to_string())
    }

    fn raw(&self, payload: &str) -> String {
        self.runs("guard", payload)
    }

    fn runs(&self, role: &str, payload: &str) -> String {
        let exe = self.binary(role);
        let mut attempt = 0;
        let mut child = loop {
            let mut command = Command::new(&exe);
            command.current_dir(self.home.join("bin")).env("HOME", &self.home).env("USERPROFILE", &self.home);
            for variable in ["CLAUDE_PROJECT_DIR", "JAWATA_ACCESS_FOLDERS", "JAWATA_ACCESS_FOLDERS_FILE", "JAWATA_EDITOR_FOLDERS_DIR", "JAWATA_ACCESS_FROM_ENGINE", "JAWATA_AUTONOMY_FILE", "JAWATA_MACHINE_SESSION", "JAWATA_HIRE_PLAN"] {
                command.env_remove(variable);
            }
            if let Some(plan) = &self.hire_plan {
                command.env("JAWATA_HIRE_PLAN", plan);
            }
            match command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
                Ok(c) => break c,
                Err(e) if e.raw_os_error() == Some(26) && attempt < 40 => {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(e) => panic!("the hook binary must be executable: {e}"),
            }
        };
        child.stdin.take().expect("piped").write_all(payload.as_bytes()).expect("write");
        let status = child.wait().expect("the hook must terminate");
        assert_eq!(Some(0), status.code(), "agy refuses the call of a hook that exits non-zero");
        assert!(!self.home.join(".claude").exists(), "the hook must keep its state in the config's state_dir, not under HOME/.claude");
        let mut out = String::new();
        if let Some(mut o) = child.stdout.take() {
            let _ = o.read_to_string(&mut out);
        }
        out
    }

    /// agy's own transcript of one conversation, in the records measured.
    fn transcript(&self, conversation: &str, records: &[Value]) {
        let path = self.transcript_path(conversation);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let lines: Vec<String> = records
            .iter()
            .enumerate()
            .map(|(step, record)| {
                let mut record = record.clone();
                record["step_index"] = json!(step);
                record["created_at"] = json!("2026-11-26T03:14:42Z");
                record["status"] = record.get("status").cloned().unwrap_or(json!("DONE"));
                record.to_string()
            })
            .collect();
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
    }

    fn transcript_path(&self, conversation: &str) -> PathBuf {
        self.home.join(".gemini/antigravity-cli/brain").join(conversation).join(".system_generated/logs/transcript_full.jsonl")
    }

    /// One event of `conversation`, with the fields every agy payload carries and `more` on top.
    fn event(&self, role: &str, event: &str, conversation: &str, typed: &str, more: Value) -> String {
        let project = self.home.join("project");
        let mut payload = json!({
            "hookEventName": event,
            "conversationId": conversation,
            "cwd": project,
            "workspacePaths": [project],
            "lastUserInput": typed,
            "transcriptPath": self.transcript_path(conversation),
        });
        for (key, value) in more.as_object().expect("an object") {
            payload[key] = value.clone();
        }
        self.runs(role, &payload.to_string())
    }

    fn before_the_model(&self, conversation: &str, typed: &str) -> String {
        self.event("userprompt", "PreInvocation", conversation, typed, json!({ "invocationNum": 0 }))
    }

    fn stops(&self, conversation: &str, fully_idle: bool) -> String {
        self.event("stop", "Stop", conversation, "go", json!({ "executionNum": 0, "fullyIdle": fully_idle, "terminationReason": "NO_TOOL_CALL" }))
    }

    fn path(&self, inside: &str) -> String {
        self.home.join(inside).to_string_lossy().into_owned()
    }
}

fn typed(text: &str) -> Value {
    json!({ "source": "USER_EXPLICIT", "type": "USER_INPUT", "content": format!("<USER_REQUEST>\n{text}\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\nx\n</ADDITIONAL_METADATA>") })
}

fn says(text: &str) -> Value {
    json!({ "source": "MODEL", "type": "PLANNER_RESPONSE", "content": text })
}

fn calls(name: &str, args: Value) -> Value {
    json!({ "source": "MODEL", "type": "PLANNER_RESPONSE", "tool_calls": [{ "name": name, "args": args }] })
}

fn system(inner: &str) -> Value {
    json!({ "source": "SYSTEM", "type": "SYSTEM_MESSAGE", "content": format!("The following is a <SYSTEM_MESSAGE> not actually sent by the user.\n\n<SYSTEM_MESSAGE>\n{inner}\n</SYSTEM_MESSAGE>") })
}

/// What the model is given to read, from agy's injection shape and nothing else.
fn injected(out: &str) -> String {
    let v: Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("not agy's injection ({e}): {out:?}"));
    assert_eq!(1, v.as_object().expect("an object").len(), "agy reads this strictly: {out}");
    v["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().unwrap_or_else(|| panic!("no system message: {out}")).to_string()
}

/// An engine that answers every question with one line, saying whether it was asked about a symbol.
fn engine() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind an ephemeral port");
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut data = Vec::new();
            let mut buffer = [0u8; 8192];
            while let Ok(n) = stream.read(&mut buffer) {
                data.extend_from_slice(&buffer[..n]);
                let text = String::from_utf8_lossy(&data);
                let whole = text.find("\r\n\r\n").is_some_and(|head| {
                    let length = text[..head].to_lowercase().split("content-length:").nth(1).and_then(|s| s.split_whitespace().next()?.parse::<usize>().ok()).unwrap_or(0);
                    data.len() >= head + 4 + length
                });
                if whole || n == 0 {
                    break;
                }
            }
            let asked = String::from_utf8_lossy(&data).to_string();
            let line = if asked.contains("\"symbol\"") { "[lesson] CANNED about the member" } else { "[domain_fact] CANNED primer line" };
            let inner = json!({ "success": true, "data": line }).to_string();
            let envelope = json!({ "result": { "content": [{ "type": "text", "text": inner }] } }).to_string();
            let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{envelope}", envelope.len());
            let _ = stream.write_all(response.as_bytes());
        }
    });
    format!("http://{address}/mcp")
}

/// The reason of a refusal, which must be agy's shape and nothing else.
fn refusal(out: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("not agy's refusal ({e}): {out:?}"));
    assert_eq!("deny", v["decision"], "{out}");
    assert!(v.get("hookSpecificOutput").is_none() && v.get("permission").is_none(), "another client's dialect: {out}");
    v["reason"].as_str().expect("a reason").to_string()
}

fn passes(out: &str, what: &str) {
    assert_eq!("", out, "{what}: a passed call prints NOTHING - agy reads `{{}}` as a refusal and `allow` as an approval");
}

#[test]
fn a_java_text_search_in_agys_shell_tool_is_refused_and_a_plain_command_passes() {
    let machine = Machine::new("shell");
    let reason = refusal(&machine.says("run_command", serde_json::json!({ "CommandLine": "grep -rn OrderService src/Main.java" })));
    assert!(reason.to_lowercase().contains("jawata"), "the refusal names the way out: {reason}");
    passes(&machine.says("run_command", serde_json::json!({ "CommandLine": "ls -la" })), "a plain command");
}

/// 28h-bugfixes z122 (his word 2026-12-07): an edit that performs a tool's refactoring is refused by the tool's name, and
/// new logic written by hand passes with no declaration. Since the second half of the row the same holds for a whole-file
/// overwrite, which is compared with the file on disk: the refactoring is refused by name, the new logic passes, and only
/// an overwrite of a file that could not be read as text is refused outright.
#[test]
fn a_refactoring_by_hand_is_refused_by_name_as_an_edit_and_as_an_overwrite_and_new_logic_a_new_or_other_file_pass() {
    let machine = Machine::new("edit");
    let java = machine.path("project/Main.java");
    std::fs::write(&java, "class Main {\n    int total() { return 0; }\n}\n").unwrap();
    let by_name = refusal(&machine.says(
        "edit_file",
        serde_json::json!({ "Path": java, "Target": "    int total() { return 0; }", "Replacement": "    public int total() { return 0; }" }),
    ));
    assert!(by_name.contains("change_method_signature"), "the refusal does not name the tool that does it: {by_name}");
    let overwritten_by_name = refusal(&machine.says(
        "write_file",
        serde_json::json!({ "Path": java, "Content": "class Main {\n    public int total() { return 0; }\n}\n", "Overwrite": true }),
    ));
    assert!(
        overwritten_by_name.contains("change_method_signature"),
        "the same visibility change done as an overwrite of the whole file is not refused by the tool's name: {overwritten_by_name}"
    );
    passes(
        &machine.says(
            "write_file",
            serde_json::json!({
                "Path": java,
                "Content": "class Main {\n    int total() { return 0; }\n\n    int twice(int n) {\n        return n + n;\n    }\n}\n",
                "Overwrite": true,
            }),
        ),
        "new logic written as an overwrite of the whole file",
    );
    let legacy = machine.path("project/Legacy.java");
    std::fs::write(&legacy, b"class Legacy {\n    // gr\xFC\xDFe\n}\n").unwrap();
    let not_compared = refusal(&machine.says("write_file", serde_json::json!({ "Path": legacy, "Content": "class Legacy {}\n", "Overwrite": true })));
    assert!(not_compared.contains("could not be read"), "an overwrite of a file that is no readable text does not say why it was refused: {not_compared}");
    passes(
        &machine.says(
            "edit_file",
            serde_json::json!({
                "Path": java,
                "Target": "    int total() { return 0; }",
                "Replacement": "    int total() { return 0; }\n\n    int twice(int n) {\n        return n + n;\n    }",
            }),
        ),
        "new logic written by hand",
    );
    passes(
        &machine.says("write_file", serde_json::json!({ "Path": machine.path("project/notes.md"), "Content": "x", "Overwrite": false })),
        "a text document",
    );
}

#[test]
fn the_containment_rule_knows_agys_project_and_its_own_folder() {
    let machine = Machine::new("containment");
    passes(&machine.says("read_file", serde_json::json!({ "Path": machine.path("project/A.txt") })), "a file of the project agy was opened in");
    passes(
        &machine.says("read_file", serde_json::json!({ "Path": machine.path(".gemini/config/skills/refactor/SKILL.md") })),
        "agy's own skill, which is where the studio writes the seat commands",
    );
    let reason = refusal(&machine.says("read_file", serde_json::json!({ "Path": machine.path("private/key.txt") })));
    assert!(reason.contains("outside the declared workspace"), "CONTROL: {reason}");
}

/// 28h-bugfixes 2e W8 (D13 item 4): a Java file read with agy's own reader is refused, as Claude's own Read of one is
/// (`guard_own_reads.rs`), so a hire on agy cannot read a whole Java file around the engine's refusal; a file that is not Java passes.
#[test]
fn an_own_read_of_a_java_file_in_agy_is_refused_and_another_file_passes() {
    let machine = Machine::new("own-java-read");
    std::fs::create_dir_all(machine.home.join("project/src")).expect("the project's source folder");
    std::fs::write(machine.home.join("project/src/Main.java"), "class Main {}\n").expect("a Java file of the project");
    std::fs::write(machine.home.join("project/A.txt"), "notes\n").expect("a file that is not Java");

    let reason = refusal(&machine.says("read_file", serde_json::json!({ "Path": machine.path("project/src/Main.java") })));
    assert!(reason.contains("Java") && reason.contains("jawata-fallback"), "THE CLAIM: agy's own read of a Java file is refused by name. Got: {reason}");
    passes(&machine.says("read_file", serde_json::json!({ "Path": machine.path("project/A.txt") })), "CONTROL: a file of the project that is not Java");
}

#[test]
fn a_tool_server_call_an_unknown_tool_and_an_unreadable_payload_pass() {
    let machine = Machine::new("other");
    passes(
        &machine.says("call_mcp_tool", serde_json::json!({ "ServerName": "jawata", "ToolName": "search_symbols", "Arguments": { "query": "X" } })),
        "a tool server's call",
    );
    passes(&machine.says("ask_question", serde_json::json!({})), "a tool the guard has no rule for");
    passes(&machine.raw("{}"), "a payload with no call");
    passes(&machine.raw("not json"), "a payload that does not parse");
}

#[test]
fn the_primer_reaches_a_new_conversation_and_not_a_subagent() {
    let machine = Machine::with_engine("primer");
    machine.transcript("c-p", &[typed("hello")]);
    let text = injected(&machine.event("primer", "SessionStart", "c-p", "hello", json!({})));
    assert!(text.contains("CANNED primer line"), "{text}");
    machine.transcript("c-sub", &[system("[Message] timestamp=x sender=c-p content=do it")]);
    passes(&machine.event("primer", "SessionStart", "c-sub", "", json!({})), "a subagent, whose conversation agy starts with no typed words");
}

#[test]
fn his_typed_command_reaches_the_prompt_role_once_per_message() {
    let machine = Machine::new("prompt");
    machine.transcript("c-m", &[typed("/autocontinue")]);
    let text = injected(&machine.before_the_model("c-m", "/autocontinue"));
    assert!(text.contains("AUTOCONTINUE: ON"), "{text}");
    machine.transcript("c-m", &[typed("/autocontinue"), says("ARMED")]);
    passes(&machine.before_the_model("c-m", "/autocontinue"), "the same message, before a later model call");
    machine.transcript("c-m", &[typed("/autocontinue"), says("ARMED"), typed("/autocontinue-off")]);
    let off = injected(&machine.before_the_model("c-m", "/autocontinue-off"));
    assert!(off.contains("AUTOCONTINUE: OFF"), "{off}");
}

/// 28h-bugfixes 2e W6 (row 28hb-248): the mode line is the person's mode of the main chat, and in a process the engine started
/// for a hire agy's prompt role puts none into the context. The person's own conversation, same machine, same words, still gets it.
#[test]
fn a_hires_prompt_in_agy_carries_no_mode_line() {
    let mut machine = Machine::new("hire-prompt");
    let brief = "INSTRUCTION 1 BUILD: the parser's error message";
    machine.transcript("c-own", &[typed(brief)]);
    let own = injected(&machine.before_the_model("c-own", brief));
    assert!(own.contains("AUTOCONTINUE: OFF"), "the person's own conversation lost its mode line: {own}");

    machine.hire_plan = Some("plan-w6-agy".into());
    machine.transcript("c-hire", &[typed(brief)]);
    let hired = machine.before_the_model("c-hire", brief);
    assert!(!hired.contains("AUTOCONTINUE"), "THE CLAIM: a hire's prompt in agy carries no mode line. Got: {hired}");
}

/// 28h-bugfixes 2e W7 (D13 item 3 (e)), in agy's dialect: on a tool call a hire is given only an anchored row that records a
/// failure. The canned row records none, so nothing is held for a hire's next model call, where the person's own conversation
/// reads it.
#[test]
fn a_hires_tool_call_in_agy_holds_no_row_that_records_no_failure() {
    let mut machine = Machine::with_engine("hire-recall");
    let call = json!({ "toolCall": { "id": "1", "name": "call_mcp_tool", "args": { "ServerName": "jawata-ws", "ToolName": "find_references", "Arguments": { "symbol": "demo.A#b" } } } });
    let next = |machine: &Machine, conversation: &str| machine.event("userprompt", "PreInvocation", conversation, "", json!({ "invocationNum": 1 }));
    machine.transcript("c-own", &[typed("look")]);
    passes(&machine.event("recall", "PreToolUse", "c-own", "look", call.clone()), "the call itself goes on");
    let own = injected(&next(&machine, "c-own"));
    assert!(own.contains("CANNED about the member"), "the control: the person's own conversation reads the row. Got: {own}");

    machine.hire_plan = Some("plan-w7-agy".into());
    machine.transcript("c-hire", &[typed("look")]);
    passes(&machine.event("recall", "PreToolUse", "c-hire", "look", call), "the call itself goes on");
    let hired = next(&machine, "c-hire");
    assert!(!hired.contains("CANNED"), "THE CLAIM: a row that records no failure was held for a hire's next model call in agy. Got: {hired}");
}

#[test]
fn what_the_observer_would_say_after_a_call_is_read_before_the_next_model_call() {
    let machine = Machine::new("observer");
    machine.transcript("c-o", &[typed("look"), says("ok")]);
    machine.before_the_model("c-o", "look");
    let call = json!({ "toolCall": { "id": "1", "name": "run_command", "args": { "CommandLine": "grep x Main.java # jawata-fallback: a comment search" } } });
    passes(&machine.event("observer", "PostToolUse", "c-o", "look", call), "agy takes no text after a call");
    let text = injected(&machine.before_the_model("c-o", "look"));
    assert!(text.contains("jawata-fallback recorded"), "{text}");
    passes(&machine.before_the_model("c-o", "look"), "held text is given once");
}

#[test]
fn a_recall_before_a_jawata_call_is_read_before_the_next_model_call() {
    let machine = Machine::with_engine("recall");
    machine.transcript("c-r", &[typed("look")]);
    let call = |server: &str| json!({ "toolCall": { "id": "1", "name": "call_mcp_tool", "args": { "ServerName": server, "ToolName": "find_references", "Arguments": { "symbol": "demo.A#b" } } } });
    let next = || machine.event("userprompt", "PreInvocation", "c-r", "", json!({ "invocationNum": 1 }));
    passes(&machine.event("recall", "PreToolUse", "c-r", "look", call("someone-else")), "a foreign server's call");
    passes(&next(), "CONTROL: nothing was held for it");
    passes(&machine.event("recall", "PreToolUse", "c-r", "look", call("jawata-ws")), "the call itself goes on");
    let text = injected(&next());
    assert!(text.contains("CANNED about the member"), "{text}");
}

/// The grant, as his typed command gives it.
fn granted(machine: &Machine, conversation: &str) {
    machine.transcript(conversation, &[typed("/autocontinue")]);
    assert!(injected(&machine.before_the_model(conversation, "/autocontinue")).contains("AUTOCONTINUE: ON"));
}

#[test]
fn the_stop_gate_waits_for_background_work_and_leaves_a_subagent_alone() {
    let machine = Machine::new("stop-wait");
    granted(&machine, "c-w");
    machine.transcript("c-w", &[typed("/autocontinue"), says("Started it.")]);
    passes(&machine.stops("c-w", false), "agy says something of this conversation is still running");
    passes(
        &machine.event("stop", "Stop", "c-w", "", json!({ "executionNum": 0, "fullyIdle": true })),
        "a subagent's stop is not a turn of his session",
    );
}

/// The restated copy of the conversation lives in the config's state_dir, `bin/state` (28hb-12: this test found the copy through
/// the stop block's TRANSCRIPT line until the judge was retired; it now reads the folder).
#[test]
fn the_conversation_copy_is_the_persons_alone_and_old_copies_go_when_a_turn_ends() {
    let machine = Machine::new("copy");
    machine.transcript("c-k", &[typed("hello"), says("done")]);
    let folder = machine.home.join("bin/state/transcripts");
    std::fs::create_dir_all(&folder).unwrap();
    let old = folder.join("c-old.jsonl");
    let recent = folder.join("c-recent.jsonl");
    std::fs::write(&old, "a conversation of last month\n").unwrap();
    std::fs::write(&recent, "a conversation of today\n").unwrap();
    let eight_days = std::time::Duration::from_secs(8 * 24 * 60 * 60);
    std::fs::File::options().write(true).open(&old).unwrap().set_modified(std::time::SystemTime::now() - eight_days).unwrap();

    machine.stops("c-k", true);

    let copy = folder.join("c-k.jsonl");
    let text = std::fs::read_to_string(&copy).unwrap_or_else(|e| panic!("the turn's copy is not at {}: {e}", copy.display()));
    assert!(text.contains("hello") && text.contains("done"), "the copy holds the conversation: {text}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&copy).unwrap().permissions().mode() & 0o777;
        assert_eq!(0o600, mode, "the person's conversation, tool answers included, is readable by this user only");
    }
    assert!(!old.exists(), "a copy untouched for a week goes when a turn ends");
    assert!(recent.exists(), "CONTROL: a copy of today stays");
}

#[test]
fn the_guard_reads_agys_transcript_and_refuses_the_turn_around() {
    let machine = Machine::new("turn-around");
    let answer = "Here is the answer to your question. ".repeat(30);
    machine.transcript("c-t", &[typed("what is the state?"), says(&answer), calls("run_command", json!({ "CommandLine": "touch x" }))]);
    let call = json!({ "toolCall": { "id": "1", "name": "run_command", "args": { "CommandLine": "touch x" } } });
    let reason = refusal(&machine.event("guard", "PreToolUse", "c-t", "what is the state?", call.clone()));
    assert!(reason.contains("NOT ANSWER THEN WORK"), "{reason}");
    machine.transcript("c-u", &[typed("do it"), says("On it."), calls("run_command", json!({ "CommandLine": "touch x" }))]);
    passes(&machine.event("guard", "PreToolUse", "c-u", "do it", call), "CONTROL: no answer came first");
}

#[test]
fn the_shared_contract_names_every_event_the_adapter_answers() {
    let doc: Value = serde_json::from_str(include_str!("../../hook-events.json")).unwrap();
    for (role, event) in [("primer", "SessionStart"), ("userprompt", "PreInvocation"), ("recall", "PreToolUse"), ("guard", "PreToolUse"), ("observer", "PostToolUse"), ("stop", "Stop")] {
        assert_eq!(Some(event), doc["antigravity"][role].as_str(), "{role}");
    }
    assert!(Path::new(HOOK).exists());
}
