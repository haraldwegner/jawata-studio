//! THE WORD REACHES THE RULE, THROUGH THE REAL BINARY.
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
//! through `home_dir()`, the stop role reads through `home_dir()`, and a test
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
    let studio = d.join(".claude").join("jawata-studio");
    std::fs::create_dir_all(&studio).unwrap();
    // BESIDE THE EXECUTABLE — `config_path_for` is `exe.parent().join(...)`,
    // not a HOME lookup. The state the gate writes still goes under HOME.
    std::fs::write(
        d.join("hook_config.json"),
        serde_json::json!({
            "client": "claude-code",
            "field_dir": studio.join("field").to_string_lossy(),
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
    let child = Command::new(&exe)
        .env("HOME", home)
        .env("JAWATA_HOOK_CLIENT", "claude-code")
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

/// THE test. Without the word, a finished prose turn is allowed to end — which
/// is correct, and is also what happened on every single stop for three weeks.
/// With the word, the same turn is refused.
///
/// The pair is asserted together because either half alone passes for the wrong
/// reason: a gate that blocks everything satisfies the second, and today's
/// gate — which cannot see autonomy at all — satisfies the first.
#[test]
fn his_word_turns_rule_b_on_and_its_absence_leaves_it_off() {
    let home = scratch_home("pair");
    // "carry on", not "Status?" — the original fixture opened the window with
    // a question, which the 2026-08-27 ruling (studio#33) exempts from the
    // push: a question-window's answer is never bounced into new work. This
    // test's subject is the autonomy WIRE, so its window must be a working
    // word, or it would be testing the exemption instead.
    let t = transcript(
        &home,
        "carry on",
        "Suite green, 2057 passing. That's the checkpoint done.",
    );

    let without = run("stop", &home, &stop_payload("sess-a", &t));
    assert!(
        !without.contains("RULE B"),
        "with no grant the turn must be free to end; got: {without}"
    );

    run("userprompt", &home, &prompt_payload("sess-a", "/autocontinue"));

    let with = run("stop", &home, &stop_payload("sess-a", &t));
    assert!(
        with.contains("RULE B"),
        "his word did not reach the rule — this is the wire that has never \
         existed, and the whole point of the test. got: {with}"
    );
    assert!(
        with.contains("\"block\""),
        "Rule B must BLOCK, not merely mention itself: {with}"
    );
}

/// EVERY VERDICT LEAVES A RECORD — and it took an outside auditor to say so.
///
/// This gate decides at every turn boundary and, until 2026-08-30, wrote nothing
/// about that decision: not the rule, not the autonomy state, not the counter.
/// Six failures in this one mechanism were therefore each reconstructed from the
/// session transcript by hand. The 22:54 sleep needed a fresh auditor and a
/// byte-offset dig to reach a single `if`, and the counter's value at that instant
/// could only be DEDUCED from source, because nothing had recorded it.
///
/// The audit's verdict on adding this was "non-optional: without it a sixth fix
/// cannot be verified any better than the last five".
///
/// Driven through the REAL BINARY on purpose. A unit test would assert that
/// `emit_signal` was called; this asserts that a line arrives in the file a human
/// reads afterwards — which is the whole claim, and the half this project has
/// shipped broken before.
#[test]
fn every_stop_verdict_is_recorded() {
    let home = scratch_home("verdict");
    let log = home.join(".claude").join("jawata-studio").join("outcomes.log");

    // A stop with NO grant: Rule B cannot fire, so this is the ALLOW path — the
    // one that previously left no trace at all, and the one a silent gate and a
    // working gate are indistinguishable on.
    let t = transcript(&home, "have a look", "Here is what I found.");
    run("stop", &home, &stop_payload("sess-v", &t));

    let after_allow = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after_allow.contains("stop-verdict"),
        "an ALLOW must be recorded too — a gate that logs only its blocks cannot \
         answer 'why did it not fire', which is every question asked this week: {after_allow}"
    );
    assert!(
        after_allow.contains("autonomy=") && after_allow.contains("empty="),
        "the record carries the FACTS the rule decided on, not just its name — \
         the counter is exactly what had to be deduced from source last time: {after_allow}"
    );

    // And a BLOCK names the rule it came from.
    run("userprompt", &home, &prompt_payload("sess-v", "/autocontinue"));
    let idle = transcript(&home, "carry on", "Next I will look at the extractor.");
    run("stop", &home, &stop_payload("sess-v", &idle));

    let after_block = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        after_block.contains("block RULE B"),
        "a push must name its rule in the record, or the log cannot tell which of \
         them fired: {after_block}"
    );
}

/// studio#33 STILL HOLDS, AND NOW FOR A REASON THE GATE CAN OBSERVE.
///
/// The promise is unchanged and is his, from 2026-08-27: *"there is a loop that
/// bounces you back to work all the time — even if I just ask a question"*. A
/// turn answering him must not be pushed into new work.
///
/// WHAT CHANGED IS WHY. The old mechanism read his text at the END of the turn
/// and stood Rule B down if it looked like a question. That correlate failed in
/// both directions within three days: it matched DISCUSS inside "We had a
/// discussion" and slept a night, and it went stale for the whole window, so a
/// question at 22:43 silenced the push at 22:54 when he had long gone.
///
/// D46 (2026-10-18) CHANGES WHAT ENDS IT. The hook cannot see the chat window, so a typed
/// question is indistinguishable from an extension's injected text or another machine's
/// message, and "his message ends the grant" ended runs he never interrupted. Now only the
/// typed `/autocontinue-off` ends the grant: his question leaves it standing, and Rule B finds
/// the grant and pushes. The question window of studio#33 is gone with the rule that needed it.
#[test]
fn only_the_off_command_ends_the_grant_and_his_question_does_not() {
    let home = scratch_home("survives");
    run("userprompt", &home, &prompt_payload("sess-b", "/autocontinue"));

    // His question, through the channel it really arrives on: the grant stands.
    run("userprompt", &home, &prompt_payload("sess-b", "why did you stop"));
    let answering = transcript(&home, "why did you stop", "Because I finished that piece.");
    let out = run("stop", &home, &stop_payload("sess-b", &answering));
    assert!(
        out.contains("RULE B"),
        "a question is not the off command, so the grant stands and the run goes on: {out}"
    );

    // The off command ends it, and the same stop is then not pushed.
    run("userprompt", &home, &prompt_payload("sess-b", "/autocontinue-off"));
    let working = transcript(&home, "carry on", "Stage done.");
    let off = run("stop", &home, &stop_payload("sess-b", &working));
    assert!(
        !off.contains("RULE B"),
        "after /autocontinue-off the turn is allowed to end: {off}"
    );

    // Prose does not re-arm; the command does — the control that proves the assertions above
    // are the grant being OFF rather than the push being broken outright.
    run("userprompt", &home, &prompt_payload("sess-b", "carry on and autocontinue"));
    let still_off = run("stop", &home, &stop_payload("sess-b", &working));
    assert!(
        !still_off.contains("RULE B"),
        "the word in prose no longer arms it: {still_off}"
    );
    run("userprompt", &home, &prompt_payload("sess-b", "/autocontinue"));
    let resumed = run("stop", &home, &stop_payload("sess-b", &working));
    assert!(
        resumed.contains("RULE B"),
        "the command must re-arm the push, or this change has disabled the feature: {resumed}"
    );
}

/// The wedge, and the shape of the bound. z20: the SAME stop on a state that has not moved is let through the second
/// time, so a session that produces nothing is released at its second stop and not held until the empty-turn counter
/// runs out. (That a state which HAS moved is pushed again is shown by the ask test below.)
#[test]
fn an_unmoved_state_is_released_at_the_second_stop() {
    let home = scratch_home("wedge");
    let t = transcript(&home, "carry on", "I have nothing further here.");
    run("userprompt", &home, &prompt_payload("sess-c", "/autocontinue"));

    let first = run("stop", &home, &stop_payload("sess-c", &t));
    assert!(first.contains("RULE B"), "first push: {first}");
    let second = run("stop", &home, &stop_payload("sess-c", &t));
    assert!(
        !second.contains("RULE B"),
        "the same stop on a state that has not moved must be let through, not served twice: {second}"
    );
}

/// HIS ANSWER IS NEEDED — the grant ends by itself, with nothing typed.
///
/// A typed revoke is off exactly when he is least able to throw it: while he is
/// asleep, which is the entire scenario this exists for. So the grant ends on
/// the same fact that makes the agent unable to proceed.
#[test]
fn a_message_that_needs_his_answer_reaches_the_judge_and_the_verdict_ends_it() {
    let home = scratch_home("needs-him");
    let working = transcript(&home, "carry on", "Suite green, moving on.");
    run("userprompt", &home, &prompt_payload("sess-e", "/autocontinue"));
    assert!(
        run("stop", &home, &stop_payload("sess-e", &working)).contains("RULE B"),
        "precondition: the grant is live"
    );

    // The agent now asks him something only he can settle. v4.0.0: SAYING SO
    // IS NOT ENOUGH ANY MORE. Until today the ask stood the push down by
    // itself; two stops on 2026-09-03 were exactly this shape, correctly
    // worded, and neither carried a decision — a release the plan schedules
    // five stages later, and a refused review the agent had already fixed.
    let asking = transcript_after_calls(
        &home,
        "carry on",
        "Both are ready. Do you want v3.13.0 released tonight, or held for M5?",
        1,
    );
    let at_the_ask = run("stop", &home, &stop_payload("sess-e", &asking));
    assert!(
        at_the_ask.contains("RULE B") && at_the_ask.contains("autocontinue"),
        "an ask must now reach the judge rather than end the turn on its own wording: \
         {at_the_ask}"
    );

    // ...and the judge's RESERVED verdict is what ends it. THROUGH THE REAL
    // BINARY, which is this file's whole reason to exist: the verdict is read
    // out of the harness's own tool-result record, so the join between the
    // subagent's answer and the rule is exercised rather than assumed.
    // A DIFFERENT FILE. `transcript()` always writes `transcript.jsonl`, so
    // building this one there would overwrite the working fixture the last
    // assertion re-reads — and that assertion would then be judging this
    // transcript while claiming to judge that one.
    let judged = home.join("judged.jsonl");
    std::fs::write(
        &judged,
        format!(
            "{}\n{}\n{}\n{}\n",
            serde_json::json!({"type":"user","message":{"role":"user","content":"carry on"}}),
            serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
                {"type":"tool_use","name":"Agent","input":{"subagent_type":"autocontinue"}}]}}),
            serde_json::json!({"type":"user","message":{"role":"user","content":[
                {"type":"tool_result","tool_use_id":"t1",
                 "content":"The plan reserves the release.\nVERDICT: RESERVED"}]}}),
            serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
                {"type":"text","text":"Do you want v3.13.0 released tonight, or held?"}]}}),
        ),
    )
    .unwrap();
    let settled = run("stop", &home, &stop_payload("sess-e", &judged));
    assert!(
        !settled.contains("RULE B"),
        "a RESERVED verdict must end the turn: {settled}"
    );

    // THE GRANT SURVIVED THE ASK, and that is already proven above rather than
    // here: the ask's own stop came back with RULE B, which only fires under a
    // live grant. A further stop cannot add to it — by this point the
    // empty-turn ceiling has been spent by the two blocks, so the gate
    // correctly lets go, and asserting a block there would be asserting that
    // the wedge valve does not work.
}

/// HIS ESC STOPS THE WORK. Always, and over the top of any grant.
///
/// The grant covers his ABSENCE. An interrupt is the loudest possible evidence
/// that he is present — a gate that answered it by refusing the stop would be
/// arguing with the one control he has that is not a sentence, while he sits
/// there pressing the key.
#[test]
fn his_interrupt_beats_the_grant() {
    let home = scratch_home("esc");
    run("userprompt", &home, &prompt_payload("sess-f", "/autocontinue"));
    let ordinary = transcript(&home, "carry on", "Stage done.");
    assert!(
        run("stop", &home, &stop_payload("sess-f", &ordinary)).contains("RULE B"),
        "precondition: the grant is live and pushing"
    );

    let stopped = transcript(
        &home,
        "[Request interrupted by user]",
        "Stage done.",
    );
    let out = run("stop", &home, &stop_payload("sess-f", &stopped));
    assert!(
        !out.contains("RULE B"),
        "his Esc was overridden by the grant — this is the one thing the gate \
         must never do: {out}"
    );

    let mid_tool = transcript(
        &home,
        "[Request interrupted by user for tool use]",
        "Running the suite.",
    );
    let out2 = run("stop", &home, &stop_payload("sess-f", &mid_tool));
    assert!(
        !out2.contains("RULE B"),
        "stopping a tool mid-flight is the same key and the same answer: {out2}"
    );
}

/// HIS ESC STOPS THE TURN AND LEAVES THE GRANT ON (his ruling, 2026-11-30:
/// "It is off at the esc button. This does not make sense anymore.", and yes to
/// "Escape only stops the turn?"). It replaces studio#33, where Esc ended the
/// grant as well. `/autocontinue-off` is how he switches it off.
#[test]
fn his_esc_stops_the_turn_and_leaves_the_grant_on() {
    let home = scratch_home("esc-keeps-grant");
    run("userprompt", &home, &prompt_payload("sess-g", "/autocontinue"));
    // Turns that did work, so the idle valve (two empty turns in a row) decides nothing here.
    let first = transcript_after_calls(&home, "carry on", "Stage done.", 1);
    assert!(
        run("stop", &home, &stop_payload("sess-g", &first)).contains("RULE B"),
        "precondition: the grant is live and pushing"
    );

    let stopped = transcript(&home, "[Request interrupted by user]", "Stage done.");
    assert!(
        !run("stop", &home, &stop_payload("sess-g", &stopped)).contains("RULE B"),
        "the interrupted turn itself must be released"
    );

    let working = transcript_after_calls(&home, "carry on", "Stage done again.", 2);
    let after = run("stop", &home, &stop_payload("sess-g", &working));
    assert!(
        after.contains("RULE B"),
        "his Esc switched autocontinue off; only /autocontinue-off does that: {after}"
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
    let out = run("stop", &home, &stop_payload("sess-h", &p));
    assert!(out.contains("RULE B"), "the stop after the answer is pushed, so the grant is on: {out}");
}

// ---------------------------------------------------------------------------------------
// z99 (sprint 28h): AUTOCONTINUE ON THE CLAUDE PLUGIN, the four cases, through the real binary.
//   (a) /autocontinue with an open step starts the work in the same turn, no further message.
//   (b) a typed question leaves it on, and the run passes the next numbered checkpoint's stop.
//   (c) /autocontinue-off ends it, his Esc stops only the turn — and the skill and the mode line say so.
//   (d) /autocontinue with no open step says so and switches off.
// ---------------------------------------------------------------------------------------

const SKILL: &str = include_str!("../../../skills/autocontinue.md");
const JUDGE_AGENT: &str = include_str!("../../../agents/autocontinue.md");

/// A transcript in which the turn spawned the autocontinue judge (the tool_use carries an id) and the harness answered it
/// (the tool_result names that id); the judge's answer is `answer`, and the turn then ended in `prose`.
/// The turn made TWO plain tool calls (answered) BEFORE it consulted the judge, as a real turn at a checkpoint has, and two is
/// chosen on purpose. The judge's own spawn is not counted as work, so without a plain call the stop is an empty turn and spends the
/// empty-turn ceiling; and Rule B's z20 valve lets the SAME stop through on a state that has not moved, where "the same" is the
/// count of tool calls in the window, so a stop of three calls (these two and the judge) is not the same as one of two.
/// Either valve would let a later stop pass for a reason other than the grant ending.
fn judged_transcript(dir: &std::path::Path, name: &str, user: &str, answer: &str, prose: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    let id = format!("judge_{name}");
    let work = |i: u8| {
        [
            serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
                {"type":"tool_use","id":format!("work_{i}"),"name":"Read","input":{"file_path":"/tmp/x"}}]}}),
            serde_json::json!({"type":"user","message":{"role":"user","content":[
                {"type":"tool_result","tool_use_id":format!("work_{i}"),"content":"ok"}]}}),
        ]
    };
    let [a1, r1] = work(1);
    let [a2, r2] = work(2);
    let lines = [
        serde_json::json!({"type":"user","message":{"role":"user","content":user}}),
        a1,
        r1,
        a2,
        r2,
        serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
            {"type":"tool_use","id":id,"name":"Agent","input":{"subagent_type":"autocontinue"}}]}}),
        serde_json::json!({"type":"user","message":{"role":"user","content":[
            {"type":"tool_result","tool_use_id":id,"content":answer}]}}),
        serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
            {"type":"text","text":prose}]}}),
    ];
    let body: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    std::fs::write(&p, body.join("\n") + "\n").unwrap();
    p
}

/// (a) He types /autocontinue and nothing else. The grant is on, the mode line says so, and a turn that ends in prose
/// is pushed back into the plan, which is what "take the plan's next action in the same turn" asks of the agent.
#[test]
fn z99_a_switching_on_starts_the_work_with_no_further_message() {
    let home = scratch_home("z99a");
    let on = run("userprompt", &home, &prompt_payload("sess-z99a", "/autocontinue"));
    assert!(on.contains("AUTOCONTINUE: ON"), "the prompt hook's output carries the mode line: {on}");

    // No further message from him: the stop of the turn that answered /autocontinue.
    let t = transcript_after_calls(&home, "/autocontinue", "The plan is running.", 1);
    let out = run("stop", &home, &stop_payload("sess-z99a", &t));
    assert!(out.contains("RULE B") && out.contains("\"block\""), "a prose-only stop after /autocontinue is pushed on: {out}");

    assert!(
        SKILL.contains("take the plan's next action in the same turn"),
        "the skill tells the agent to start in the same turn"
    );
}

/// (b) A typed question leaves the grant on and is answered; at a signed-off checkpoint the judge says proceed, and the
/// stop is blocked with that instruction, so the run passes the checkpoint without stopping; the grant is still on after.
#[test]
fn z99_b_a_question_leaves_it_on_and_the_checkpoint_stop_goes_on() {
    let home = scratch_home("z99b");
    run("userprompt", &home, &prompt_payload("sess-z99b", "/autocontinue"));
    run("userprompt", &home, &prompt_payload("sess-z99b", "why did you stop"));
    let answering = transcript(&home, "why did you stop", "Because I finished that piece.");
    let out = run("stop", &home, &stop_payload("sess-z99b", &answering));
    assert!(out.contains("RULE B"), "the grant stands after a question: {out}");

    let at_checkpoint = judged_transcript(
        &home,
        "checkpoint.jsonl",
        "carry on",
        "Stage 5 is signed off and the plan reserves nothing here.\nVERDICT: RESOLVABLE — proceed to Stage 6",
        "Stage 5 is signed off; this is the checkpoint summary.",
    );
    let passed = run("stop", &home, &stop_payload("sess-z99b", &at_checkpoint));
    assert!(
        passed.contains("\"block\"") && passed.contains("proceed to Stage 6"),
        "the judge's RESOLVABLE verdict at a signed-off checkpoint blocks the stop with its next action: {passed}"
    );

    let later = transcript_after_calls(&home, "carry on", "Stage 6 started.", 2);
    let still = run("stop", &home, &stop_payload("sess-z99b", &later));
    let log = std::fs::read_to_string(home.join(".claude").join("jawata-studio").join("outcomes.log")).unwrap_or_default();
    assert!(still.contains("RULE B"), "a RESOLVABLE verdict does not end the grant: {still}\n{log}");
}

/// (c) /autocontinue-off ends it; his Esc stops only the turn (2026-11-30). his_esc_stops_the_turn_and_leaves_the_grant_on
/// pins the behaviour; this pins that the two places that TELL the agent and the person say the same: the skill and the mode line.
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

    // The control that the wording is not the whole story: after his Esc the run goes on.
    let working = transcript_after_calls(&home, "carry on", "Stage done.", 1);
    assert!(
        run("stop", &home, &stop_payload("sess-z99c", &working)).contains("RULE B"),
        "precondition: the grant is live and pushing"
    );
    let stopped = transcript(&home, "[Request interrupted by user]", "Stage done.");
    assert!(
        !run("stop", &home, &stop_payload("sess-z99c", &stopped)).contains("RULE B"),
        "the interrupted turn is released"
    );
    let after = transcript_after_calls(&home, "carry on", "Stage done again.", 2);
    let next = run("stop", &home, &stop_payload("sess-z99c", &after));
    assert!(next.contains("RULE B"), "the grant stands after his Esc, so the next ordinary stop is pushed: {next}");

    run("userprompt", &home, &prompt_payload("sess-z99c", "/autocontinue-off"));
    let off = transcript_after_calls(&home, "carry on", "Answered.", 3);
    let ended = run("stop", &home, &stop_payload("sess-z99c", &off));
    assert!(!ended.contains("RULE B"), "/autocontinue-off ends it: {ended}");
}

/// The client hands a background judge's report back as a message from the agent (2026-11-30). A RESERVED one handed
/// back that way switches autocontinue off, as it does when the report comes as the call's result.
#[test]
fn a_reserved_verdict_handed_back_as_a_message_switches_off() {
    let home = scratch_home("handback");
    run("userprompt", &home, &prompt_payload("sess-hb", "/autocontinue"));
    let report = "The plan reserves the next step.\n\nVERDICT: RESERVED";
    let lines = [
        serde_json::json!({"type":"user","turnOrigin":"human","message":{"role":"user","content":"carry on"}}),
        serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[
            {"type":"tool_use","id":"toolu_J","name":"Agent","input":{"subagent_type":"autocontinue"}}]}}),
        serde_json::json!({"type":"user","message":{"role":"user","content":[
            {"type":"tool_result","tool_use_id":"toolu_J","content":[
                {"type":"text","text":"Async agent launched successfully. (internal)\nagentId: j1 (internal ID)"}]}]}}),
        serde_json::json!({"type":"queue-operation","operation":"enqueue",
            "content":"<agent-message from=\"j1\">\n  The plan reserves the next step.\n  \n  VERDICT: RESERVED\n</agent-message>"}),
        serde_json::json!({"type":"user","isMeta":true,"turnOrigin":"peer",
            "message":{"role":"user","content":"Another Claude session sent a message:\n<agent-message from=\"j1\">\n  VERDICT: RESERVED\n</agent-message>"},
            "origin":{"kind":"peer","from":"j1","senderTaskId":"j1","handback":true,"handbackReportText":report,"name":"autocontinue"}}),
        serde_json::json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"The check agrees."}]}}),
    ];
    let body: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    let p = home.join("handback.jsonl");
    std::fs::write(&p, body.join("\n") + "\n").unwrap();

    let out = run("stop", &home, &stop_payload("sess-hb", &p));
    assert!(!out.contains("\"block\""), "a reserved stop is let through: {out}");
    let line = run("userprompt", &home, &prompt_payload("sess-hb", "why did you stop"));
    assert!(line.contains("AUTOCONTINUE: OFF"), "the judge reserved the stop, so autocontinue is off: {line}");
}

/// (d) /autocontinue with no open step: the agent says so and stops, the judge reserves the stop, and the grant is
/// switched off, so the mode line then reads OFF and no later stop is pushed. Both files that describe this say 'no open step'.
#[test]
fn z99_d_no_open_step_says_so_and_switches_off() {
    let home = scratch_home("z99d");
    run("userprompt", &home, &prompt_payload("sess-z99d", "/autocontinue"));
    let saying = transcript_after_calls(&home, "/autocontinue", "The plan has no open step left.", 1);
    assert!(
        run("stop", &home, &stop_payload("sess-z99d", &saying)).contains("RULE B"),
        "precondition: the stop that says there is no open step is first sent to the judge"
    );

    let judged = judged_transcript(
        &home,
        "no-step.jsonl",
        "/autocontinue",
        "No step is open in the plan.\nVERDICT: RESERVED",
        "The plan has no open step left.",
    );
    let settled = run("stop", &home, &stop_payload("sess-z99d", &judged));
    assert!(!settled.contains("RULE B"), "the RESERVED verdict lets the stop through: {settled}");

    let later = transcript_after_calls(&home, "carry on", "Anything else?", 2);
    let out = run("stop", &home, &stop_payload("sess-z99d", &later));
    assert!(!out.contains("RULE B"), "the grant was switched off by the RESERVED verdict, so a later stop is not pushed: {out}");

    let line = run("userprompt", &home, &prompt_payload("sess-z99d", "why did you stop"));
    assert!(line.contains("AUTOCONTINUE: OFF"), "the mode line now reads OFF: {line}");

    assert!(SKILL.contains("no open step"), "the skill says what to do when no step is open");
    assert!(JUDGE_AGENT.contains("no open step"), "the judge's instructions say that no open step is RESERVED");
}
