//! WHAT THE HOOKS PUT INTO A HIRE'S CONTEXT IS RULED BY SIZE AND BY KIND — through the real binary.
//!
//! 28h-bugfixes Stage 2e, W7 (D13 item 3 (c) to (e)). The 2e.2a measurement found the hooks' own texts among what a
//! hire pays for on every turn: 787 tokens per prompt injection, 2,329 per session start, 1,183 per tool call. A hire
//! works one brief; what the store merely finds near its words is not that brief's business. So in a process the
//! engine started for a hire (`JAWATA_HIRE_PLAN`, see `src/hire.rs`):
//!
//! - (c) on a prompt, only the rows ANCHORED to what the prompt names reach it, never the rows found by resemblance,
//!   and at most 300 tokens;
//! - (d) the primer a session starts with is at most 1,000 tokens;
//! - (e) on a tool call, only an anchored row that records a FAILURE reaches it, at most 300 tokens.
//!
//! A token is counted as four characters, so the limits are 1,200 and 4,000 characters of the text put into the
//! context, heading included. Every case has its control: the person's own session, same answer from the store, gets
//! what it got before.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::{Command, Stdio};

const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

/// 300 tokens at four characters a token.
const NOMINEE_CHARS: usize = 1_200;
/// 1,000 tokens at four characters a token.
const PRIMER_CHARS: usize = 4_000;

const ANCHORED_ONE: &str = "[lesson] Use the importer's own classifier for a bundle from the machine pool (accepted) \
    · when a bundle comes from the machine pool · worked";
const ANCHORED_TWO: &str = "[domain_fact] The pool index is read once per engine start (accepted)";
const NEAR_ONE: &str = "In a similar situation: Do not retry the import after a refusal  · failed_avoid  \
    [meaning-near; shares distinctive wording]";
const NEAR_TWO: &str = "In a similar situation: Quote the tool's error before reaching for the shell  [meaning-near]";
const SEARCHED: &str = "SEARCHED: experience 497 rows, rules 7 rows.";

/// A stand-in engine that answers every question with this text, for as long as the test runs.
fn engine_answering(data: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind an ephemeral port");
    let addr = listener.local_addr().unwrap();
    let inner = serde_json::json!({ "success": true, "data": data }).to_string();
    let envelope = serde_json::json!({ "result": { "content": [ { "type": "text", "text": inner } ] } }).to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
        envelope.len(),
        envelope
    );
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut buf = [0u8; 8192];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    format!("http://{addr}/mcp")
}

/// The binary under one deployed role name, as the person's own session runs it or as a hire's program does
/// (`hire`: the engine's mark in the environment). The mark of the test process itself never reaches the child.
fn run_as(role: &str, home: &std::path::Path, url: &str, payload: &str, hire: bool) -> String {
    run_as_with(role, home, url, payload, hire, None)
}

/// [`run_as`], and with the folder the failure reminder is read from where one is given (the config's `field_dir`).
fn run_as_with(role: &str, home: &std::path::Path, url: &str, payload: &str, hire: bool, field: Option<&std::path::Path>) -> String {
    run_for_client("claude-code", role, home, url, payload, hire, field)
}

/// The one spawn of this file, for the program the deployed config names (`client`).
fn run_for_client(client: &str, role: &str, home: &std::path::Path, url: &str, payload: &str, hire: bool, field: Option<&std::path::Path>) -> String {
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).expect("scratch bin");
    let exe = bin.join(format!("jawata-hook-{role}{}", if cfg!(windows) { ".exe" } else { "" }));
    // copied once per path: an executable that has run is never overwritten (macOS kills the next exec, Windows refuses the copy)
    if !exe.exists() {
        std::fs::copy(HOOK, &exe).expect("copy the built binary to its role name");
    }
    let mut config = serde_json::json!({ "url": url, "token": "t", "client": client, "state_dir": home.join("state").to_string_lossy() });
    if let Some(field) = field {
        config["field_dir"] = serde_json::json!(field.to_string_lossy());
    }
    std::fs::write(bin.join("hook_config.json"), config.to_string()).expect("write the hook config");
    let mut attempt = 0;
    let mut child = loop {
        let mut command = Command::new(&exe);
        command
            .env("HOME", home)
            .env("USERPROFILE", home)
            .env_remove("JAWATA_HIRE_PLAN")
            .env_remove("JAWATA_AUTONOMY_FILE")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if hire {
            command.env("JAWATA_HIRE_PLAN", "plan-w7-hire");
        }
        match command.spawn() {
            Ok(c) => break c,
            // ETXTBSY: the file was just written; the sibling tests retry the same way
            Err(e) if e.raw_os_error() == Some(26) && attempt < 40 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => panic!("could not exec {exe:?}: {e}"),
        }
    };
    child.stdin.take().unwrap().write_all(payload.as_bytes()).expect("feed stdin");
    let out = child.wait_with_output().expect("the hook must terminate");
    assert_eq!(Some(0), out.status.code(), "a hook must never fail the client");
    String::from_utf8_lossy(&out.stdout).to_string()
}

/// The text the hook put into the context; empty when it put nothing.
fn context_of(out: &str) -> String {
    if out.trim().is_empty() {
        return String::new();
    }
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap_or_else(|e| panic!("not a hook answer ({e}): {out:?}"));
    // Claude Code's shape, then Cursor's own
    v["hookSpecificOutput"]["additionalContext"].as_str().or_else(|| v["additional_context"].as_str()).unwrap_or("").to_string()
}

fn scratch(tag: &str) -> TestDir {
    TestDir::new(&format!("jawata-hire-less-{tag}"))
}

fn prompt(session: &str) -> String {
    serde_json::json!({ "session_id": session, "prompt": "why does ProjectImporter#addDependencyEntries resolve nothing here?" }).to_string()
}

fn tool_call(session: &str) -> String {
    serde_json::json!({
        "session_id": session,
        "tool_name": "mcp__jawata__find_references",
        "tool_input": { "symbol": "com.example.Importer#classify" },
    })
    .to_string()
}

/// (c) Anchored rows reach a hire's prompt; rows found by resemblance do not.
#[test]
fn on_a_prompt_a_hire_gets_the_anchored_rows_and_none_found_by_resemblance() {
    let home = scratch("prompt-rows");
    let url = engine_answering(&[ANCHORED_ONE, ANCHORED_TWO, NEAR_ONE, NEAR_TWO, SEARCHED].join("\n"));

    let own = context_of(&run_as("userprompt", &home, &url, &prompt("s-own"), false));
    assert!(own.contains("importer's own classifier") && own.contains("In a similar situation: Do not retry"),
        "the control: the person's own session gets the anchored rows and the near ones, as before. Got: {own}");

    let hired = context_of(&run_as("userprompt", &home, &url, &prompt("s-hire"), true));
    assert!(hired.contains("importer's own classifier") && hired.contains("pool index is read once"),
        "a hire lost a row anchored to what its prompt names. Got: {hired}");
    assert!(!hired.contains("In a similar situation") && !hired.contains("meaning-near"),
        "THE CLAIM: a row found by resemblance reached a hire's prompt. Got: {hired}");
}

/// (c) Nothing anchored: a hire gets nothing, where the person's session (its prompt names a symbol) keeps the pile.
#[test]
fn on_a_prompt_a_hire_gets_nothing_when_nothing_is_anchored() {
    let home = scratch("prompt-pile");
    let pile = ["NOTHING IS ANCHORED TO THIS CUE — the store holds no entry for it. What follows are NOMINEES ranked by resemblance, not answers.",
        NEAR_ONE, NEAR_TWO, SEARCHED].join("\n");
    let url = engine_answering(&pile);

    let own = context_of(&run_as("userprompt", &home, &url, &prompt("s-own"), false));
    assert!(own.contains("NOTHING IS ANCHORED") && own.contains("In a similar situation"),
        "the control: a prompt of the person's that names a symbol keeps the pile, as before. Got: {own}");

    let hired = context_of(&run_as("userprompt", &home, &url, &prompt("s-hire"), true));
    assert_eq!("", hired, "THE CLAIM: with nothing anchored a hire's prompt still got text from the store");
}

/// (c) At most 300 tokens on a prompt, in whole rows.
#[test]
fn on_a_prompt_a_hire_gets_at_most_300_tokens() {
    let home = scratch("prompt-size");
    let rows: Vec<String> = (1..=12)
        .map(|n| format!("[lesson] anchored row {n} {} (accepted) · when the importer meets case {n} · worked", "x".repeat(260)))
        .collect();
    let url = engine_answering(&(rows.join("\n") + "\n" + SEARCHED));

    let own = context_of(&run_as("userprompt", &home, &url, &prompt("s-own"), false));
    assert!(own.chars().count() > 3_000, "the control: the person's own session gets all twelve rows. Got {} characters", own.chars().count());

    let hired = context_of(&run_as("userprompt", &home, &url, &prompt("s-hire"), true));
    assert!(hired.contains("anchored row 1 "), "a hire got no row at all. Got: {hired}");
    assert!(hired.chars().count() <= NOMINEE_CHARS,
        "THE CLAIM: a hire's prompt got {} characters from the store, more than {NOMINEE_CHARS} (300 tokens)", hired.chars().count());
    assert!(hired.lines().filter(|line| line.starts_with("[lesson]")).all(|line| line.ends_with("· worked")),
        "a row was cut in the middle. Got: {hired}");
}

/// (d) The primer a hire's session starts with is at most 1,000 tokens, in whole rows.
#[test]
fn a_hires_primer_is_at_most_1000_tokens() {
    let home = scratch("primer");
    let rows: Vec<String> = (1..=30)
        .map(|n| format!("[domain_fact] fact {n} about the product {} (accepted)", "y".repeat(190)))
        .collect();
    let url = engine_answering(&rows.join("\n"));
    let start = |session: &str| serde_json::json!({ "session_id": session, "source": "startup" }).to_string();

    let own = context_of(&run_as("primer", &home, &url, &start("s-own"), false));
    assert!(own.contains("fact 30 "), "the control: the person's own session gets the whole primer. Got {} characters", own.chars().count());

    let hired = context_of(&run_as("primer", &home, &url, &start("s-hire"), true));
    assert!(hired.contains("fact 1 "), "a hire got no primer at all. Got: {hired}");
    assert!(hired.chars().count() <= PRIMER_CHARS,
        "THE CLAIM: a hire's primer is {} characters, more than {PRIMER_CHARS} (1,000 tokens)", hired.chars().count());
    assert!(hired.lines().filter(|line| line.starts_with("[domain_fact]")).all(|line| line.ends_with("(accepted)")),
        "a row of the primer was cut in the middle. Got: {hired}");
}

/// (d) in Cursor's dialect: where Cursor's session-start hook runs in a hire's process, the primer it is given is the same 1,000
/// tokens at most. (Cursor's prompt hook cannot put text into the context at all, so rule (c) has nothing to cut there.)
#[test]
fn a_hires_primer_in_cursor_is_at_most_1000_tokens() {
    let home = scratch("primer-cursor");
    let rows: Vec<String> = (1..=30)
        .map(|n| format!("[domain_fact] fact {n} about the product {} (accepted)", "y".repeat(190)))
        .collect();
    let url = engine_answering(&rows.join("\n"));
    let start = |conversation: &str| serde_json::json!({ "conversation_id": conversation, "hook_event_name": "sessionStart" }).to_string();

    let own = context_of(&run_for_client("cursor", "primer", &home, &url, &start("c-own"), false, None));
    assert!(own.contains("fact 30 "), "the control: the person's own Cursor session gets the whole primer. Got {} characters", own.chars().count());

    let hired = context_of(&run_for_client("cursor", "primer", &home, &url, &start("c-hire"), true, None));
    assert!(hired.contains("fact 1 "), "a hire got no primer at all. Got: {hired}");
    assert!(hired.chars().count() <= PRIMER_CHARS,
        "THE CLAIM: a hire's primer in Cursor is {} characters, more than {PRIMER_CHARS} (1,000 tokens)", hired.chars().count());
}

/// (d) The weekly reminder that jawata is failing rides on the primer and is for the person, whom the main agent tells. It is not
/// put into a hire's session, and its weekly slot is not spent there: a hire that took it would leave the person untold.
#[test]
fn the_weekly_reminder_is_not_spent_on_a_hire() {
    let home = scratch("reminder");
    let field = home.join("field");
    std::fs::create_dir_all(&field).unwrap();
    // failures no report was posted for, so a reminder is owed
    let mut pile = String::from("{\"pileFormat\":1,\"contract\":1}\n");
    for _ in 0..4 {
        pile.push_str(
            "{\"t\":1,\"tool\":\"run_tests\",\"kind\":\"run\",\"ok\":false,\"code\":\"RUNNER_TIMEOUT\",\"lat\":5,\"client\":\"claude_code\",\"ver\":\"3_10_0\"}\n",
        );
    }
    std::fs::write(field.join("pile.jsonl"), pile).unwrap();
    let url = engine_answering("[domain_fact] the product is an engine and a studio (accepted)");
    let start = |session: &str| serde_json::json!({ "session_id": session, "source": "startup" }).to_string();

    let hired = context_of(&run_as_with("primer", &home, &url, &start("s-hire"), true, Some(&field)));
    assert!(hired.contains("an engine and a studio"), "a hire got no primer at all. Got: {hired}");
    assert!(!field.join("reminded.log").exists(), "THE CLAIM: a hire's session start spent the person's weekly reminder");

    let own = context_of(&run_as_with("primer", &home, &url, &start("s-own"), false, Some(&field)));
    assert!(field.join("reminded.log").exists(), "the control: the person's own session start is told, and that is recorded");
    assert!(own.chars().count() > hired.chars().count(), "the control: the reminder rides on the person's primer. Got: {own}");
}

/// (e) On a tool call a hire gets an anchored row only when it records a failure; at most 300 tokens.
#[test]
fn on_a_tool_call_a_hire_gets_only_the_recorded_failures() {
    let home = scratch("tool-rows");
    let worked = "[lesson] classify reads the pool index first (accepted) · when a bundle is classified · worked";
    let failed = "[lesson] renaming classify by hand lost two callers (accepted) · when classify is renamed · failed_avoid";
    let mode = "[failure_mode] classify throws on an empty pool (accepted) · when the pool folder is empty · unproven";
    let job = "[job] classify decides which importer a bundle goes to";
    let url = engine_answering(&[worked, failed, mode, job, NEAR_ONE, SEARCHED].join("\n"));

    let own = context_of(&run_as("recall", &home, &url, &tool_call("s-own"), false));
    assert!(own.contains("reads the pool index first") && own.contains("decides which importer") && own.contains("In a similar situation"),
        "the control: the person's own session gets every row, as before. Got: {own}");

    let hired = context_of(&run_as("recall", &home, &url, &tool_call("s-hire"), true));
    assert!(hired.contains("lost two callers") && hired.contains("throws on an empty pool"),
        "a hire lost a recorded failure of the member its call names. Got: {hired}");
    assert!(!hired.contains("reads the pool index first") && !hired.contains("decides which importer") && !hired.contains("In a similar situation"),
        "THE CLAIM: a row that records no failure reached a hire's tool call. Got: {hired}");
    assert!(hired.chars().count() <= NOMINEE_CHARS, "a hire's tool call got {} characters, more than {NOMINEE_CHARS}", hired.chars().count());
}

/// (e) No recorded failure: a hire's tool call gets nothing.
#[test]
fn on_a_tool_call_a_hire_gets_nothing_without_a_recorded_failure() {
    let home = scratch("tool-none");
    let worked = "[lesson] classify reads the pool index first (accepted) · when a bundle is classified · worked";
    let job = "[job] classify decides which importer a bundle goes to";
    let url = engine_answering(&[worked, job, NEAR_ONE, SEARCHED].join("\n"));

    let own = context_of(&run_as("recall", &home, &url, &tool_call("s-own"), false));
    assert!(own.contains("reads the pool index first"), "the control: the person's own session gets the rows, as before. Got: {own}");

    let hired = context_of(&run_as("recall", &home, &url, &tool_call("s-hire"), true));
    assert_eq!("", hired, "THE CLAIM: a hire's tool call got text from the store though no failure is recorded at the member");
}
