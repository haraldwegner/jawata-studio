//! THE GRANT'S STATE REACHES THE MODEL'S CONTEXT — through the real binary.
//!
//! # Harald's diagnosis, 2026-08-31, which this implements
//!
//! *"If I say 'autocontinue' then the hook puts the parameter to yes, but you
//! still have it in your context. And this is independent of the hook -> If I
//! restart the communication with a question you move on with the plan."*
//!
//! The grant existed twice: the hook's file, cleared the instant he types, and
//! the agent's remembered instruction, which nothing ever cleared. Measured the
//! night before: the file read `NotGranted` from 20:23 while the agent kept
//! executing the sprint plan for hours on its stale copy. The fix pushes the
//! file's state into the model's context on every prompt event, so re-asserted
//! replaces remembered.
//!
//! # The one dependency that must NOT exist
//!
//! The mode line must arrive even when the recall has nothing to say — the
//! store being down is a fact about the store, not about the grant. Every case
//! below runs with the resident deliberately unreachable, so a line that only
//! rode on recall output would fail all four.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

use std::io::{Read, Write};
use std::process::{Command, Stdio};

const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

/// The variable the engine names its autocontinue state file in (the hook reads the same spelling).
const ENGINE_FILE_VARIABLE: &str = "JAWATA_AUTONOMY_FILE";

fn userprompt_says(payload: &str, home: &std::path::Path) -> String {
    userprompt_says_at(payload, home, "http://127.0.0.1:1/mcp")
}

/// The binary run with the engine's state file named as the engine names it (`JAWATA_AUTONOMY_FILE`).
fn userprompt_says_with_engine_file(payload: &str, home: &std::path::Path, path: &std::path::Path) -> String {
    userprompt_says_spawn(payload, home, "http://127.0.0.1:1/mcp", Some(path), None)
}

fn userprompt_says_at(payload: &str, home: &std::path::Path, url: &str) -> String {
    userprompt_says_spawn(payload, home, url, None, None)
}

/// The variable the engine puts into the environment of every process it starts for a hire, with the hire's plan id
/// (jawata-mcp `HireProcesses.VARIABLE`).
const HIRE_PLAN_VARIABLE: &str = "JAWATA_HIRE_PLAN";

/// The binary run as a hire's program runs it: the engine's mark of a hire in its environment, and, where one is given,
/// an engine state file named as well.
fn userprompt_says_in_a_hire(payload: &str, home: &std::path::Path, engine_file: Option<&std::path::Path>) -> String {
    userprompt_says_spawn(payload, home, "http://127.0.0.1:1/mcp", engine_file, Some("plan-w6-hire"))
}

/// The one spawn every helper shares. The child never inherits the engine's file from the test process
/// (a run inside a jawata chat would otherwise be decided by that chat's own switch); only the engine-file
/// helper names one. The same holds for the mark of a hire: a run of this suite inside a hire would
/// otherwise be judged as that hire's, so only the hire helper sets it.
fn userprompt_says_spawn(
    payload: &str,
    home: &std::path::Path,
    url: &str,
    engine_file: Option<&std::path::Path>,
    hire_plan: Option<&str>,
) -> String {
    let dir = home.join("bin");
    std::fs::create_dir_all(&dir).expect("scratch bin");
    let exe = dir.join(if cfg!(windows) {
        "jawata-hook-userprompt.exe"
    } else {
        "jawata-hook-userprompt"
    });
    // COPY ONCE, and this is the release-red fix, not a nicety: this file's
    // arm-then-clear test calls the helper TWICE with one scratch home, and
    // re-copying over an already-executed binary killed the second exec on
    // macOS with a signal (code signature is cached per inode, so rewriting
    // the inode invalidates the running image's identity) and broke the copy
    // on Windows (sharing violation). Both Linux runners sailed through,
    // which is why the local suite was green while three CI platforms went
    // red at exit 101 — v3.17.5's first attempt, 2026-08-31.
    if !exe.exists() {
        // macOS validates a binary's code signature PER INODE, so overwriting an
        // executable that has already been run gets the NEXT exec SIGKILLed — the
        // process dies with no exit code at all, which reads as "the guard crashed"
        // rather than as a harness fault. It took down the v4.1.7 release job on
        // macos-14 and nowhere else. Copy ONCE per path: the file is written before
        // any exec and never overwritten after one.
        if !exe.exists() {
            std::fs::copy(HOOK, &exe).expect("copy the built binary to its role name");
        }
    }
    // Claude Code dialect — the client this line ships to first — and a DEAD
    // resident address, which is the point: the grant's state must not depend
    // on the store answering.
    // The state folder is the config's `state_dir`, `state` inside the scratch home; a program whose
    // config has no `state_dir` keeps no state at all, so the grant would never be written.
    let state = serde_json::to_string(&home.join("state").display().to_string()).expect("the state path as JSON");
    std::fs::write(
        dir.join("hook_config.json"),
        format!(r#"{{"url":"{url}","token":"t","client":"claude-code","state_dir":{state}}}"#),
    )
    .expect("write the hook config");

    // ETXTBSY retry — fourth copy of this dance; recorded as extractable in
    // `edit_gate_runs_the_real_binary`.
    let mut attempt = 0;
    let mut child = loop {
        let mut command = Command::new(&exe);
        command
            .env("HOME", home)
            .env("USERPROFILE", home)
            .env_remove(ENGINE_FILE_VARIABLE)
            .env_remove(HIRE_PLAN_VARIABLE)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(f) = engine_file {
            command.env(ENGINE_FILE_VARIABLE, f);
        }
        if let Some(plan) = hire_plan {
            command.env(HIRE_PLAN_VARIABLE, plan);
        }
        match command.spawn()
        {
            Ok(c) => break c,
            Err(e) if e.raw_os_error() == Some(26) && attempt < 40 => {
                attempt += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => panic!("the userprompt binary must be executable: {e}"),
        }
    };
    child.stdin.take().expect("piped").write_all(payload.as_bytes()).expect("write");
    let status = child.wait().expect("must terminate");
    assert_eq!(Some(0), status.code(), "a hook must never fail the client");
    assert!(!home.join(".claude").exists(), "the hook must keep its state in the config's state_dir, not under HOME/.claude");
    let mut out = String::new();
    if let Some(mut o) = child.stdout.take() {
        let _ = o.read_to_string(&mut out);
    }
    out
}

fn scratch(name: &str) -> TestDir {
    TestDir::new(&format!("jawata-modeline-{name}"))
}

fn payload(session: &str, prompt: &str) -> String {
    serde_json::json!({ "session_id": session, "prompt": prompt }).to_string()
}

#[test]
fn his_word_injects_plan_mode_even_with_the_store_down() {
    let home = scratch("on");

    let out = userprompt_says(&payload("s-on", "/autocontinue"), &home);

    assert!(
        out.contains("AUTOCONTINUE: ON"),
        "his word armed the grant, so the SAME event must say so into context — with \
         the resident unreachable, so this proves the line does not ride on the \
         recall. Got: {out}"
    );
    assert!(
        out.contains("checkpoint"),
        "ON must carry the rule that makes it plan-execution mode: stops only at the \
         plan's own checkpoints. Got: {out}"
    );
}

#[test]
fn the_off_command_injects_conversation_mode() {
    let home = scratch("off");
    // Arm first, then end it with the off command — the transition the two stale-copy
    // incidents were made of.
    let _ = userprompt_says(&payload("s-off", "/autocontinue"), &home);

    let out = userprompt_says(&payload("s-off", "/autocontinue-off"), &home);

    assert!(
        out.contains("AUTOCONTINUE: OFF"),
        "the off command cleared the file; the context must be told in the same event, or \
         the remembered copy keeps running the plan — the 20:23 divergence. Got: {out}"
    );
    assert!(
        out.contains("turn an answer into the start"),
        "OFF must carry the conversation rule — answer what was asked, don't turn \
         around and work. Got: {out}"
    );
}

/// D46: a question of his, and any other typed command, leave the grant standing, so the line
/// the context receives is still ON — in both shapes a command can arrive in. The line must
/// not claim "his typing clears the grant", which is no longer true of anything.
#[test]
fn his_question_and_other_commands_keep_plan_mode() {
    for (tag, prompt) in [
        ("q-raw", "why did you stop?"),
        ("cmd-raw", "/sprint plan.md"),
        ("cmd-wrapped", "<command-name>/sprint</command-name>\n<command-args>plan.md</command-args>"),
    ] {
        let home = scratch(tag);
        let _ = userprompt_says(&payload(tag, "/autocontinue"), &home);

        let out = userprompt_says(&payload(tag, prompt), &home);

        assert!(
            out.contains("AUTOCONTINUE: ON"),
            "only /autocontinue-off ends the grant, so the line must stay ON. {prompt:?} -> {out}"
        );
        assert!(
            out.contains("/autocontinue-off"),
            "ON must say what ends it. {prompt:?} -> {out}"
        );
    }
}

/// A wake-up is told the STANDING state, not a fabricated transition.
///
/// Harness notifications arrive at this same hook. v3.17.3 made them unable to
/// CLEAR the grant; this asserts they now also RE-ASSERT it — which is exactly
/// what a session resuming from a background job needs to know, and what it
/// previously had to remember across the gap.
#[test]
fn a_harness_notification_reasserts_the_standing_grant() {
    let home = scratch("harness");
    let _ = userprompt_says(&payload("s-h", "/autocontinue"), &home);

    let out = userprompt_says(
        &payload("s-h", "<system-reminder>\n<task-notification>job done</task-notification>\n</system-reminder>"),
        &home,
    );

    assert!(
        out.contains("AUTOCONTINUE: ON"),
        "the machine is not him: a notification must neither clear the grant nor be \
         told OFF — the standing state is ON and the wake-up needs to know it. Got: {out}"
    );
}

/// No session, no line: a mode asserted about a session we cannot identify
/// would be an invented fact placed directly into the model's context.
#[test]
fn no_session_means_no_mode_line() {
    let home = scratch("nosession");

    let out = userprompt_says(
        &serde_json::json!({ "prompt": "/autocontinue" }).to_string(),
        &home,
    );

    assert!(
        !out.contains("AUTOCONTINUE"),
        "without a session id there is no state to assert, and asserting one anyway \
         is fabrication. Got: {out}"
    );
}

/// A HANGING STORE CANNOT EAT THE MODE LINE — the Windows failure, reproduced
/// on every platform.
///
/// v3.17.5's second CI attempt: both Windows runners, one test, output EMPTY,
/// ~5.6 s wall. A dead localhost port there does not refuse instantly the way
/// Linux does, so several sequential cue attempts at 1.5 s each walked past
/// the 4 s watchdog and the process was killed with the mode line unsaid.
/// Linux never reproduces that — a dead port refuses in microseconds — so the
/// hang is manufactured honestly: a listener that ACCEPTS into its backlog and
/// never answers stalls the request on any OS.
///
/// The bound under test: with a mode line waiting, the recall spends its
/// budget plus at most ONE hanging attempt, then the line ships alone.
#[test]
fn a_hanging_store_cannot_eat_the_mode_line() {
    let home = scratch("hang");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let url = format!("http://127.0.0.1:{}/mcp", listener.local_addr().unwrap().port());

    let _ = userprompt_says_at(&payload("s-hang", "/autocontinue"), &home, &url);
    let started = std::time::Instant::now();
    let out = userprompt_says_at(
        &payload(
            "s-hang",
            "<system-reminder>\nthe background importer classifier regression job finished\n</system-reminder>",
        ),
        &home,
        &url,
    );
    let elapsed = started.elapsed();

    assert!(
        out.contains("AUTOCONTINUE: ON"),
        "the state line must ship even when every store attempt HANGS — on Windows it \
         died with the watchdog instead, twice. Got: {out}"
    );
    assert!(
        elapsed < std::time::Duration::from_millis(3_500),
        "budget + one hanging attempt must land inside the 4 s watchdog with margin; took {elapsed:?}"
    );
    drop(listener);
}

/// The engine's two-line state file: the first line is the grant, the second is the line the context shows.
#[test]
fn a_two_line_engine_file_on_shows_the_engines_line() {
    let home = scratch("engine-on");
    let file = home.join("autonomy.state");
    std::fs::write(&file, "on\nRun: stage 2 of 3, Team, paused: waits for Run or go on").unwrap();

    let out = userprompt_says_with_engine_file(&payload("s-eon", "why did you stop?"), &home, &file);

    assert!(out.contains("AUTOCONTINUE: ON"), "the first line grants. Got: {out}");
    assert!(
        out.contains("Run: stage 2 of 3, Team, paused: waits for Run or go on"),
        "the engine's second line is what the context shows. Got: {out}"
    );
    assert!(
        !out.contains("read from the engine's state file"),
        "the engine's line replaces the built-in sentences. Got: {out}"
    );
}

#[test]
fn a_two_line_engine_file_off_shows_the_engines_line() {
    let home = scratch("engine-off");
    // Arm the hook's own grant first, in the same home and session, with no engine file named,
    // so the hook's own state is ON when the engine file is read.
    let _ = userprompt_says(&payload("s-eoff", "/autocontinue"), &home);

    let file = home.join("autonomy.state");
    std::fs::write(
        &file,
        "off\nSingle: a question of his is answered, nothing starts until Run or go on",
    )
    .unwrap();

    let out = userprompt_says_with_engine_file(&payload("s-eoff", "why did you stop?"), &home, &file);

    assert!(out.contains("AUTOCONTINUE: OFF"), "the engine's first line refuses over the armed grant. Got: {out}");
    assert!(
        !out.contains("AUTOCONTINUE: ON"),
        "the hook's own armed grant must not win over the engine's first line. Got: {out}"
    );
    assert!(
        out.contains("Single: a question of his is answered, nothing starts until Run or go on"),
        "the engine's second line is what the context shows. Got: {out}"
    );
}

/// A one-line file keeps the built-in wording: no second line, so the engine's text is not used.
#[test]
fn a_one_line_engine_file_on_keeps_the_built_in_wording() {
    let home = scratch("engine-one");
    let file = home.join("autonomy.state");
    std::fs::write(&file, "on").unwrap();

    let out = userprompt_says_with_engine_file(&payload("s-eone", "why did you stop?"), &home, &file);

    assert!(out.contains("AUTOCONTINUE: ON"), "a one-line on grants. Got: {out}");
    assert!(
        out.contains("read from the engine's state file"),
        "with no engine line the built-in sentence says where the state was read. Got: {out}"
    );
}

/// 28h-bugfixes 2e W6 (D13 item 3 (b), row 28hb-248): the mode line is the person's mode of the main chat. A hire's
/// program runs this same hook on the hire's brief, and the line told hired workers "Do what THIS message asks and
/// stop there": developers ended after their first step. In a process the engine started for a hire the line is not
/// put into the context; the person's own session, same home, same prompt, still gets it.
#[test]
fn a_hires_prompt_carries_no_mode_line() {
    let home = scratch("hire");
    let brief = "INSTRUCTION 1\nBUILD: the parser's error message\nTESTS: an empty input is refused";

    let in_a_hire = userprompt_says_in_a_hire(&payload("s-hire", brief), &home, None);
    assert!(
        !in_a_hire.contains("AUTOCONTINUE"),
        "THE CLAIM: a hire's prompt carries no mode line. Got: {in_a_hire}"
    );

    // the control: the same prompt in the person's own session still carries the standing state
    let his_own = userprompt_says(&payload("s-hire-own", brief), &home);
    assert!(his_own.contains("AUTOCONTINUE: OFF"), "the person's own session lost its mode line. Got: {his_own}");
}

/// The same with an engine state file named, as it would be were the engine's variable ever inherited by a hire's
/// process: neither the engine's own line nor the built-in one reaches the hire.
#[test]
fn a_hires_prompt_carries_no_mode_line_with_an_engine_file_named() {
    let home = scratch("hire-engine");
    let file = home.join("autonomy.state");
    std::fs::write(&file, "on\nRun: stage 2 of 3, Team").unwrap();

    let out = userprompt_says_in_a_hire(&payload("s-hire-e", "INSTRUCTION 1\nTOOL: rename_symbol"), &home, Some(&file));

    assert!(!out.contains("AUTOCONTINUE"), "a hire's prompt carries a mode line read from the engine's file. Got: {out}");
    assert!(!out.contains("Run: stage 2 of 3"), "the engine's line for the person reached a hire. Got: {out}");
}
