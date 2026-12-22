//! THE WORD REACHES THE RULE, THROUGH THE REAL BINARY.
//!
//! 28hb-12: the autocontinue judge Rule B used to demand is RETIRED and nothing replaces it. A stop under a grant with nothing armed
//! and no hire running is therefore ALLOWED, so what these tests observe is the grant REACHING the gate: the gate's own record of the
//! stop (`autonomy=Granted`), not a block.
//!
//! # What was broken
//!
//! `stop::judge` has had Rule B since Sprint 26 — *"do not stop when autonomy
//! is granted and nothing is armed"* — and production supplied
//! `Autonomy::Unknown` at the single call site in `pipeline.rs`. The rule is
//! gated on `Granted`, so the comparison was false on every stop the product
//! has ever made. `stop.rs` records the consequence in its own comment: the
//! rule *"never fired in 267 recorded stops, and the cause was detection"*.
//!
//! Twenty-odd unit tests construct `Autonomy::Granted` and all of them pass.
//! That is exactly why nothing ever went red: the rule, its bound and its
//! message were all covered, and the one thing missing was an input. The
//! signal — Harald typing `autocontinue` — arrives at `Role::UserPrompt`, which
//! parses the prompt and knows the session. Both ends existed and were never
//! joined.
//!
//! # Why this test spawns the binary
//!
//! Because a unit test cannot see the join. `autonomy::note_prompt` writes
//! into the config's `state_dir`, the stop role reads from the same `state_dir`, and a test
//! of either half passes while the wire between them does not exist. That is
//! the shape this project has shipped repeatedly — a decision function green
//! while the pipeline never calls it. So: two invocations of the real
//! executable, in sequence, sharing one scratch `HOME`.

#[path = "../src/testdir.rs"]
mod testdir;
use testdir::TestDir;

use std::process::{Command, Stdio};
use std::io::Write;

const HOOK: &str = env!("CARGO_BIN_EXE_jawata-hook");

fn scratch_home(tag: &str) -> TestDir {
    let d = TestDir::new(&format!("jawata-autocontinue-{tag}"));
    // The hook refuses to act unconfigured — `--explain` reports
    // `SILENT [not-configured]`, which on stdout is indistinguishable from a
    // gate that looked and decided to stay quiet. So the scratch HOME gets the
    // same config file the deploy writes. The URL points nowhere on purpose:
    // nothing in this test needs the store, and a gate that cannot reach it
    // must still rule on autonomy.
    let state = d.join("state");
    std::fs::create_dir_all(&state).unwrap();
    // BESIDE THE EXECUTABLE — `config_path_for` is `exe.parent().join(...)`,
    // not a HOME lookup. The state the gate writes lives in the config's
    // `state_dir`; a config without one keeps no state at all.
    std::fs::write(
        d.join("hook_config.json"),
        serde_json::json!({
            "client": "claude-code",
            "field_dir": state.join("field").to_string_lossy(),
            "state_dir": state.to_string_lossy(),
            "token": "test-token",
            "url": "http://127.0.0.1:9/mcp",
        })
        .to_string(),
    )
    .unwrap();
    d
}

/// Like [`transcript`], but the turn made `calls` plain tool calls (each answered) before its prose. A real turn has made calls since the
/// last one, so the state Rule B fingerprints has moved; a transcript with none is the SAME stop again, which z20 lets through the second time.
fn transcript_after_calls(dir: &std::path::Path, user: &str, assistant: &str, calls: usize) -> std::path::PathBuf {
    let p = dir.join(format!("transcript-{calls}.jsonl"));
    let mut lines = vec![serde_json::json!({"type":"user","message":{"role":"user","content":user}}).to_string()];
    for i in 0..calls {
        let id = format!("toolu_{calls}_{i}");
        lines.push(serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
            {"type":"tool_use","id":id,"name":"Read","input":{"file_path":"/tmp/x"}}]}}).to_string());
        lines.push(serde_json::json!({"type":"user","message":{"role":"user","content":[
            {"type":"tool_result","tool_use_id":id,"content":"ok"}]}}).to_string());
    }
    lines.push(serde_json::json!({"type":"assistant","message":{"role":"assistant",
        "content":[{"type":"text","text":assistant}]}}).to_string());
    std::fs::write(&p, lines.join("\n") + "\n").unwrap();
    p
}

/// A transcript whose last assistant turn is PROSE with no tool calls — the
/// exact shape of "answered his question and stopped", which is the behaviour
/// Rule B exists to push past.
fn transcript(dir: &std::path::Path, user: &str, assistant: &str) -> std::path::PathBuf {
    let p = dir.join("transcript.jsonl");
    let body = format!(
        "{}\n{}\n",
        serde_json::json!({"type":"user","message":{"role":"user","content":user}}),
        serde_json::json!({"type":"assistant","message":{"role":"assistant",
            "content":[{"type":"text","text":assistant}]}})
    );
    std::fs::write(&p, body).unwrap();
    p
}

/// The binary picks its role from **argv[0]**, not from an argument — the deploy
/// writes one link per role (`jawata-hook-stop`, `jawata-hook-userprompt`). A
/// test that passes the role as an arg reaches no role at all and gets empty
/// output, which reads exactly like a gate that decided to stay silent.
fn linked(home: &std::path::Path, role: &str) -> std::path::PathBuf {
    let link = home.join(format!("jawata-hook-{role}"));
    if !link.exists() {
        // A COPY, not a symlink. The role comes from argv[0], but the CONFIG is
        // looked up beside `current_exe()` — and on Linux that resolves
        // /proc/self/exe through the symlink to the real target/debug binary,
        // so a linked role would read the build directory's config (there is
        // none) and go silent as `not-configured`. On stdout that is
        // indistinguishable from a gate that looked and chose to say nothing,
        // which is how this test spent three rounds failing for the wrong
        // reason.
        // macOS validates a binary's code signature PER INODE, so overwriting an
        // executable that has already been run gets the NEXT exec SIGKILLed — the
        // process dies with no exit code at all, which reads as "the guard crashed"
        // rather than as a harness fault. It took down the v4.1.7 release job on
        // macos-14 and nowhere else. Copy ONCE per path: the file is written before
        // any exec and never overwritten after one.
        if !link.exists() {
            std::fs::copy(HOOK, &link).unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&link, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
    link
}

fn run(role: &str, home: &std::path::Path, payload: &str) -> String {
    let exe = linked(home, role);
    // The mark of a hire never reaches the child (28h-bugfixes 2e W6): these cases are the person's own session, and a run of
    // this suite by a hired tester would otherwise be judged as that hire's, whose prompt carries no mode line.
    let child = Command::new(&exe)
        .env("HOME", home)
        .env("JAWATA_HOOK_CLIENT", "claude-code")
        .env_remove("JAWATA_HIRE_PLAN")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    // ETXTBSY: Linux refuses to exec a file that was just written while any
    // descriptor on it may still be open. Copy-then-exec hits it under parallel
    // test threads, and it is a property of the platform rather than of this
    // gate — so it is retried rather than "fixed", and named so a future reader
    // does not go looking for a bug in the hook.
    let mut child = child;
    for _ in 0..20 {
        match child {
            Err(ref e) if e.raw_os_error() == Some(26) => {
                std::thread::sleep(std::time::Duration::from_millis(25));
                child = Command::new(&exe)
                    .env("HOME", home)
                    .env("JAWATA_HOOK_CLIENT", "claude-code")
                    .env_remove("JAWATA_HIRE_PLAN")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn();
            }
            _ => break,
        }
    }
    let mut child = child.expect("the hook binary runs");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(payload.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stop_payload(session: &str, transcript: &std::path::Path) -> String {
    serde_json::json!({
        "session_id": session,
        "transcript_path": transcript.to_string_lossy(),
        "stop_hook_active": false,
    })
    .to_string()
}

fn prompt_payload(session: &str, prompt: &str) -> String {
    serde_json::json!({"session_id": session, "prompt": prompt}).to_string()
}

/// What the gate recorded at the last stop. Under a grant with nothing armed and no hire running a stop is allowed (28hb-12), so the
/// record is what shows the grant reached the gate.
fn last_stop(home: &std::path::Path) -> String {
    let log = home.join("state").join("outcomes.log");
    // The state lives in the config's `state_dir`, never in `$HOME/.claude`.
    assert!(!home.join(".claude").exists(), "the hook made a .claude folder under HOME");
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter(|l| l.contains("stop-verdict"))
        .last()
        .unwrap_or_default()
        .to_string()
}

fn pushed(out: &str) -> bool {
    out.contains("RULE B") || out.contains("\"block\"")
}

/// THE test. Without the word the gate reads no grant; with the word the same turn reaches the gate under it. Both are allowed
/// (28hb-12), so the pair is told apart by what the gate recorded.
///
/// The pair is asserted together because either half alone passes for the wrong reason: a gate that cannot see autonomy at all
/// satisfies the first, and a gate that blocks everything fails the second.
#[test]
fn his_word_reaches_the_gate_and_a_plain_stop_under_it_is_allowed() {
    let home = scratch_home("pair");
    let t = transcript(
        &home,
        "carry on",
        "Suite green, 2057 passing. That's the checkpoint done.",
    );

    let without = run("stop", &home, &stop_payload("sess-a", &t));
    assert!(!pushed(&without), "with no grant the turn must be free to end; got: {without}");
    assert!(!last_stop(&home).contains("autonomy=Granted"), "no word, no grant: {}", last_stop(&home));

    run("userprompt", &home, &prompt_payload("sess-a", "/autocontinue"));

    let with = run("stop", &home, &stop_payload("sess-a", &t));
    assert!(!pushed(&with), "the judge is retired and nothing replaces it, so a plain stop under the grant is allowed: {with}");
    assert!(
        last_stop(&home).contains("allow") && last_stop(&home).contains("autonomy=Granted"),
        "his word did not reach the gate — this is the wire the test exists for: {}",
        last_stop(&home)
    );
}

/// EVERY VERDICT LEAVES A RECORD — and it took an outside auditor to say so.
///
/// This gate decides at every turn boundary and, until 2026-08-30, wrote nothing about that decision: not the rule, not the
/// autonomy state, not the counter. Driven through the REAL BINARY on purpose: this asserts that a line arrives in the file a
/// human reads afterwards, which is the whole claim.
#[test]
fn every_stop_verdict_is_recorded() {
    let home = scratch_home("verdict");
    let t = transcript(&home, "have a look", "Here is what I found.");
    run("stop", &home, &stop_payload("sess-v", &t));

    let after_allow = last_stop(&home);
    assert!(
        after_allow.contains("stop-verdict") && after_allow.contains("allow"),
        "an ALLOW must be recorded too — a gate that logs only its blocks cannot answer 'why did it not fire': {after_allow}"
    );
    assert!(
        after_allow.contains("autonomy=") && after_allow.contains("empty="),
        "the record carries the FACTS the gate decided on, not just its verdict: {after_allow}"
    );

    run("userprompt", &home, &prompt_payload("sess-v", "/autocontinue"));
    let idle = transcript(&home, "carry on", "Next I will look at the extractor.");
    run("stop", &home, &stop_payload("sess-v", &idle));
    let under_grant = last_stop(&home);
    assert!(
        under_grant.contains("allow") && under_grant.contains("autonomy=Granted"),
        "the record names the grant the gate read: {under_grant}"
    );
}

/// studio#33 STILL HOLDS: only the typed `/autocontinue-off` ends the grant, and his question leaves it standing (D46, 2026-10-18).
/// Observed through the gate's record, since a granted stop is allowed (28hb-12).
#[test]
fn only_the_off_command_ends_the_grant_and_his_question_does_not() {
    let home = scratch_home("survives");
    run("userprompt", &home, &prompt_payload("sess-b", "/autocontinue"));

    // His question, through the channel it really arrives on: the grant stands.
    run("userprompt", &home, &prompt_payload("sess-b", "why did you stop"));
    let answering = transcript(&home, "why did you stop", "Because I finished that piece.");
    run("stop", &home, &stop_payload("sess-b", &answering));
    assert!(
        last_stop(&home).contains("autonomy=Granted"),
        "a question is not the off command, so the grant stands: {}",
        last_stop(&home)
    );

    // The off command ends it.
    run("userprompt", &home, &prompt_payload("sess-b", "/autocontinue-off"));
    let working = transcript(&home, "carry on", "Stage done.");
    run("stop", &home, &stop_payload("sess-b", &working));
    assert!(!last_stop(&home).contains("autonomy=Granted"), "after /autocontinue-off the grant is gone: {}", last_stop(&home));

    // Prose does not re-arm; the command does.
    run("userprompt", &home, &prompt_payload("sess-b", "carry on and autocontinue"));
    run("stop", &home, &stop_payload("sess-b", &working));
    assert!(!last_stop(&home).contains("autonomy=Granted"), "the word in prose no longer arms it: {}", last_stop(&home));
    run("userprompt", &home, &prompt_payload("sess-b", "/autocontinue"));
    run("stop", &home, &stop_payload("sess-b", &working));
    assert!(last_stop(&home).contains("autonomy=Granted"), "the command must re-arm it: {}", last_stop(&home));
}

/// HIS ESC STOPS THE TURN AND LEAVES THE GRANT ON (his ruling, 2026-11-30: "It is off at the esc button. This does not make sense
/// anymore."). `/autocontinue-off` is how he switches it off. Observed through the gate's record (28hb-12).
#[test]
fn his_esc_stops_the_turn_and_leaves_the_grant_on() {
    let home = scratch_home("esc-keeps-grant");
    run("userprompt", &home, &prompt_payload("sess-g", "/autocontinue"));
    let first = transcript_after_calls(&home, "carry on", "Stage done.", 1);
    run("stop", &home, &stop_payload("sess-g", &first));
    assert!(last_stop(&home).contains("autonomy=Granted"), "precondition: the grant is live: {}", last_stop(&home));

    let stopped = transcript(&home, "[Request interrupted by user]", "Stage done.");
    let out = run("stop", &home, &stop_payload("sess-g", &stopped));
    assert!(!pushed(&out), "the interrupted turn itself must be released: {out}");

    let working = transcript_after_calls(&home, "carry on", "Stage done again.", 2);
    run("stop", &home, &stop_payload("sess-g", &working));
    assert!(
        last_stop(&home).contains("autonomy=Granted"),
        "his Esc switched autocontinue off; only /autocontinue-off does that: {}",
        last_stop(&home)
    );
}

/// The ordinary use of the key: he presses Esc and then types. The run is still on afterwards.
#[test]
fn his_esc_followed_by_a_typed_message_leaves_the_grant_on() {
    let home = scratch_home("esc-then-type");
    run("userprompt", &home, &prompt_payload("sess-h", "/autocontinue"));
    let p = home.join("esc-then-type.jsonl");
    let lines = [
        serde_json::json!({"type":"user","message":{"role":"user","content":"carry on"}}),
        serde_json::json!({"type":"user","message":{"role":"user","content":"[Request interrupted by user]"}}),
        serde_json::json!({"type":"user","message":{"role":"user","content":"look at this first"}}),
        serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Looked."}]}}),
    ];
    let body: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    std::fs::write(&p, body.join("\n") + "\n").unwrap();
    run("stop", &home, &stop_payload("sess-h", &p));
    assert!(last_stop(&home).contains("autonomy=Granted"), "the stop after the answer reads the grant, so it is on: {}", last_stop(&home));
}

// ---------------------------------------------------------------------------------------
// z99 (sprint 28h): AUTOCONTINUE ON THE CLAUDE PLUGIN, through the real binary. 28hb-12 retired the judge the stop used to
// demand, so what is pinned here is the mode line, the skill and the grant reaching the gate.
// ---------------------------------------------------------------------------------------

const SKILL: &str = include_str!("../../../commands/autocontinue.md");

/// (a) He types /autocontinue and nothing else. The grant is on, the mode line says so, and the stop of the turn that answered
/// it reaches the gate under the grant.
#[test]
fn z99_a_switching_on_starts_the_work_with_no_further_message() {
    let home = scratch_home("z99a");
    let on = run("userprompt", &home, &prompt_payload("sess-z99a", "/autocontinue"));
    assert!(on.contains("AUTOCONTINUE: ON"), "the prompt hook's output carries the mode line: {on}");
    assert!(!on.contains("the judge"), "the mode line no longer names the retired judge: {on}");

    let t = transcript_after_calls(&home, "/autocontinue", "The plan is running.", 1);
    run("stop", &home, &stop_payload("sess-z99a", &t));
    assert!(last_stop(&home).contains("autonomy=Granted"), "the stop after /autocontinue reads the grant: {}", last_stop(&home));

    assert!(
        SKILL.contains("take the plan's next action in the same turn"),
        "the skill tells the agent to start in the same turn"
    );
}

/// (b) A typed question leaves the grant on and is answered; the grant is still on at the next stop.
#[test]
fn z99_b_a_question_leaves_it_on_and_the_checkpoint_stop_goes_on() {
    let home = scratch_home("z99b");
    run("userprompt", &home, &prompt_payload("sess-z99b", "/autocontinue"));
    run("userprompt", &home, &prompt_payload("sess-z99b", "why did you stop"));
    let answering = transcript(&home, "why did you stop", "Because I finished that piece.");
    run("stop", &home, &stop_payload("sess-z99b", &answering));
    assert!(last_stop(&home).contains("autonomy=Granted"), "the grant stands after a question: {}", last_stop(&home));

    let later = transcript_after_calls(&home, "carry on", "Stage 6 started.", 2);
    run("stop", &home, &stop_payload("sess-z99b", &later));
    assert!(last_stop(&home).contains("autonomy=Granted"), "and it stands at the next stop: {}", last_stop(&home));
}

/// (c) /autocontinue-off ends it; his Esc stops only the turn (2026-11-30). The skill and the mode line say the same.
#[test]
fn z99_c_off_ends_it_esc_only_stops_the_turn_and_the_skill_and_mode_line_say_so() {
    assert!(SKILL.contains("Esc stops only the current turn"), "the skill says what his Esc does");
    assert!(!SKILL.contains("ends the grant as well"), "the skill must not say his Esc ends autocontinue");

    let home = scratch_home("z99c");
    run("userprompt", &home, &prompt_payload("sess-z99c", "/autocontinue"));
    let line = run("userprompt", &home, &prompt_payload("sess-z99c", "why did you stop"));
    assert!(line.contains("AUTOCONTINUE: ON"), "the grant is on, so the mode line is the ON line: {line}");
    assert!(line.contains("his Esc stops only the turn"), "the ON mode line says what his Esc does: {line}");
    assert!(!line.contains("or his Esc ends this mode"), "the ON mode line must not say his Esc ends it: {line}");

    let stopped = transcript(&home, "[Request interrupted by user]", "Stage done.");
    run("stop", &home, &stop_payload("sess-z99c", &stopped));
    let after = transcript_after_calls(&home, "carry on", "Stage done again.", 2);
    run("stop", &home, &stop_payload("sess-z99c", &after));
    assert!(last_stop(&home).contains("autonomy=Granted"), "the grant stands after his Esc: {}", last_stop(&home));

    run("userprompt", &home, &prompt_payload("sess-z99c", "/autocontinue-off"));
    let off = transcript_after_calls(&home, "carry on", "Answered.", 3);
    run("stop", &home, &stop_payload("sess-z99c", &off));
    assert!(!last_stop(&home).contains("autonomy=Granted"), "/autocontinue-off ends it: {}", last_stop(&home));
}

/// (d) /autocontinue with no open step: the skill says what to do. (The judge that used to reserve the stop is retired.)
#[test]
fn z99_d_the_skill_says_what_to_do_when_no_step_is_open() {
    assert!(SKILL.contains("no open step"), "the skill says what to do when no step is open");
}
