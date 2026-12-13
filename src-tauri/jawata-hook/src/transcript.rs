//! Sprint 28g S21 — the discussion lane, from the hook's side.
//!
//! The engine keeps the discussion in a lane of its own (what he typed, what the agent said to
//! him, one line per tool call). This module is the three moments the hooks touch it:
//!
//! | Moment | Role that fires it | What happens |
//! |---|---|---|
//! | a turn ends | stop | every window since the last one stored is stored, because a turn can be split into several windows by a notification or a nudge |
//! | work goes on | observer, at most once every two minutes | the window so far is stored: small dated steps, so a long unattended stretch is never one unsaved block |
//! | a session restarts after a compaction | primer | every window still readable is stored, then the last things he said come back into the new context |
//! | a message attributes words to him | stop | each quoted sentence is looked up among his words; one not found is named back, once |
//!
//! Everything here reads the client's transcript through [`crate::stop::read_turn`], the one
//! parser of that file, and talks to the engine through the same [`Store`] every other role uses.
//! A capture never changes what a hook answers: every failure is recorded and swallowed, because
//! the discussion lane exists to remember and a hook that cannot remember must still do its job.

#[cfg(test)]
use crate::testdir::TestDir;

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::pipeline::{self, Store, TRANSCRIPT_TAIL_BYTES};
use crate::roles::Client;
use crate::state::StateDir;
use crate::stop::{self, WindowCapture};

/// The most often a running session is captured on the observer's clock.
const MIN_GAP_SECS: u64 = 120;

/// How many of his latest messages come back after a compaction.
const THREAD_MESSAGES: u32 = 12;

/// The most attributed quotes checked in one message.
const MAX_ATTRIBUTIONS: usize = 5;

/// A quote shorter than this is a phrase, not a sentence he could be misquoted in.
const MIN_QUOTE_WORDS: usize = 5;

/// A quote longer than this is a pasted passage, not a quotation.
const MAX_QUOTE_CHARS: usize = 400;

/// The most a check of attributions takes of the hook's time. The hook as a whole is killed
/// silently at four seconds and the decision it has already reached is printed last, so every
/// record job here is held to a share of that AND to [`crate::safety::optional_work_ends`], the
/// process-wide moment after which only the answer may still run.
const CHECK_BUDGET: std::time::Duration = std::time::Duration::from_millis(1200);

/// The most storing the windows of a turn takes, before the answer is printed.
const TURN_CAPTURE_BUDGET: std::time::Duration = std::time::Duration::from_millis(1200);

/// The most storing windows after a compaction takes, before the thread is asked for.
const COMPACTION_CAPTURE_BUDGET: std::time::Duration = std::time::Duration::from_millis(2000);

/// What reading and parsing a transcript costs, per byte, in the worst case measured (dense small
/// records at 64 MiB took about a second). A further step back is taken only when the time left
/// covers this estimate for it, so a read can never be the thing that runs past the deadline.
const READ_NANOS_PER_BYTE: u64 = 16;

/// Less than this left, and an ask is not made: it could not be answered in time.
const SMALLEST_ASK: std::time::Duration = std::time::Duration::from_millis(150);

/// The moment a job given `share` must have stopped: its own share from now, and never later than
/// the moment the whole hook's optional work ends.
fn ends_by(share: std::time::Duration) -> std::time::Instant {
    (std::time::Instant::now() + share).min(crate::safety::optional_work_ends())
}

/// What is left before `until`, or `None` when too little is left to make an ask.
fn left_before(until: std::time::Instant) -> Option<std::time::Duration> {
    let left = until.saturating_duration_since(std::time::Instant::now());
    (left >= SMALLEST_ASK).then_some(left)
}

/// The furthest back a read goes to find where a window opened. A window can be longer than the
/// tail a hook normally reads (a long run of tool calls is megabytes), and a window whose opening
/// is not in the text read has no key to be stored under.
const REACH_LIMIT_BYTES: u64 = 64 * 1024 * 1024;

/// Words that say what follows is HIS: a quotation near one is an attribution to him.
const ATTRIBUTION_CUES: &[&str] = &[
    "he said", "he told", "he wrote", "he ruled", "he asked", "he answered", "he replied",
    "he insisted", "he put it", "as he put it", "his words", "his word", "in his words",
    "you said", "you told", "your words", "harald said", "harald wrote", "harald's words",
];

/// The capture's own folder, under the process's state folder; None when the hook keeps no state.
fn state_dir() -> Option<PathBuf> {
    state_dir_in(crate::state::current().as_ref())
}

/// Where the outcomes log is, under the process's state folder; None when the hook keeps no state.
fn signal_dir() -> Option<PathBuf> {
    signal_dir_in(crate::state::current().as_ref())
}

/// The capture's own folder under the state folder named.
fn state_dir_in(state: Option<&StateDir>) -> Option<PathBuf> {
    state.map(|s| s.join("transcript"))
}

/// The folder the outcomes log sits in: the state folder itself.
fn signal_dir_in(state: Option<&StateDir>) -> Option<PathBuf> {
    state.map(|s| s.path().to_path_buf())
}

/// One line in the outcomes log, when there is a directory to write it in. Tests pass `None` or a
/// scratch directory: a unit test must never write into the developer's real log.
fn record(signals: Option<&Path>, signal: &str, detail: &str) {
    if let Some(dir) = signals {
        crate::observer::emit_signal(dir, signal, detail);
    }
}

fn client_name(client: Client) -> &'static str {
    match client {
        Client::ClaudeCode => "claude-code",
        Client::Cursor => "cursor",
        Client::Antigravity => "antigravity",
    }
}

/// The environment variable the engine sets for every brain it starts (a hired seat, the principal's own): a session there is machine-made.
pub const MACHINE_SESSION_VARIABLE: &str = "JAWATA_MACHINE_SESSION";

/// The client name a capture is written under: the client's own name, with "-machine" after it for a session the engine started, so the
/// engine's History leaves it out without reading what was said in it (his ruling 2026-11-18).
fn client_label(client: Client, machine: bool) -> String {
    if machine { format!("{}-machine", client_name(client)) } else { client_name(client).to_string() }
}

/// Whether this process was started by the engine as a brain: the variable is set to anything but nothing, "0" or "false".
fn machine_session() -> bool {
    match std::env::var(MACHINE_SESSION_VARIABLE) {
        Ok(v) => !(v.is_empty() || v == "0" || v.eq_ignore_ascii_case("false")),
        Err(_) => false,
    }
}

/// The session and the tail of its transcript, from a hook payload.
fn transcript_of(payload: &str) -> Option<(String, String)> {
    let v: Value = serde_json::from_str(payload).ok()?;
    let path = v.get("transcript_path").and_then(Value::as_str)?;
    let session = pipeline::session_id_in(payload)?;
    let text = pipeline::read_tail(path, TRANSCRIPT_TAIL_BYTES).ok()?;
    Some((session, text))
}

/// The turn read from the transcript, reading further back until `wants` is satisfied: the tail
/// first, then four times as much, up to [`REACH_LIMIT_BYTES`] or the whole file. Reading the tail
/// alone loses a window that opened before it, silently and for good.
fn turn_reaching(
    payload: &str,
    wants: &dyn Fn(&stop::Turn) -> bool,
    limit: u64,
    until: std::time::Instant,
) -> Option<(String, stop::Turn)> {
    let v: Value = serde_json::from_str(payload).ok()?;
    let path = v.get("transcript_path").and_then(Value::as_str)?;
    let session = pipeline::session_id_in(payload)?;
    let file_len = std::fs::metadata(path).ok()?.len();
    let mut size = TRANSCRIPT_TAIL_BYTES;
    loop {
        // A tail that cannot be read or holds no whole record (the last record is longer than the
        // tail) is not a reason to give up: read further back, as for a window that has not opened.
        let read = pipeline::read_tail(path, size).ok().and_then(|text| stop::read_turn(&text).ok());
        let finished = size >= file_len || size >= limit;
        let done = match &read {
            Some(turn) => wants(turn) || finished,
            None => finished,
        };
        if done {
            return read.map(|turn| (session, turn));
        }
        let next = size.saturating_mul(4).min(limit);
        let cost = std::time::Duration::from_nanos(next.saturating_mul(READ_NANOS_PER_BYTE));
        if std::time::Instant::now() + cost > until {
            // Not enough time left to read that far: hand back what was read, if anything.
            return read.map(|turn| (session, turn));
        }
        size = next;
    }
}

/// Store one window. `None` for a window whose opening is not in the tail read, which has no id to
/// complete it by; `Some(Err)` when the engine could not take it.
fn append_window(
    store: &dyn Store,
    session: &str,
    client: Client,
    kind: &str,
    window: &WindowCapture,
    within: std::time::Duration,
) -> Option<Result<String, String>> {
    let key = window.key.as_deref()?;
    if window.is_empty() {
        return None;
    }
    let mut request = json!({
        "kind": "transcript_append",
        "session": session,
        "key": key,
        "client": client_label(client, machine_session()),
        "capture": kind,
        "his": window.his,
        "agent": window.agent_text(),
        "tools": window.tool_lines(),
    });
    if let Some(ts) = window.opened_at.as_deref() {
        request["ts"] = json!(ts);
    }
    Some(match store.ask_value_within(request, within) {
        Ok(v) => Ok(v.get("appended").and_then(Value::as_str).unwrap_or("?").to_string()),
        Err(e) => Err(format!("{e:?}")),
    })
}

/// What the engine's `transcript_append` says when it holds the turn: it stored it, it already held
/// it, or it completed a part it held. These are the engine's `Appended` values `STORED`,
/// `DUPLICATE` and `COMPLETED`, lower-cased. `FAILED` (it could not write) and anything else, an
/// answer with no such field included, is NOT a turn taken: the hook counts a window or a list as
/// saved only on the engine's own word that it holds it. (`DISABLED` is the lane being off, which
/// the callers handle before they ask this.)
fn engine_holds_it(appended: &str) -> bool {
    matches!(appended, "stored" | "duplicate" | "completed")
}

/// How a capture is taken: what it is called, how far back to go with no stamp, how long it may take.
struct Capture {
    kind: &'static str,
    without_stamp: usize,
    /// The moment this capture must have stopped, whatever is left to store.
    until: std::time::Instant,
    /// The furthest back, in bytes, it will read to find where a window opened.
    reach: u64,
}

/// Store what the transcript holds that was not stored last time: every window since the last one
/// stored, and the window it ends in. Fired when a turn ends.
///
/// A turn is not always one window. A background job finishing, or the client's own nudge to an
/// answer that had no visible output, opens a new window in the middle of what he would call one
/// turn, and the first window then holds the tool calls and the second holds the answer. Storing
/// only the last window loses the first for good, so the stamp of the last window stored (a file
/// per session) says where to resume.
pub fn capture_current(client: Client, payload: &str, store: &dyn Store) {
    capture_current_with(crate::state::current().as_ref(), client, payload, store);
}

/// A turn's capture with the state folder named: production passes the process's, a test passes its own.
fn capture_current_with(state: Option<&StateDir>, client: Client, payload: &str, store: &dyn Store) {
    let Some(folder) = state_dir_in(state) else { return };
    capture_current_in(&folder, signal_dir_in(state).as_deref(), client, payload, store);
}

/// How many already-closed windows are stored when the stamp does not say where to resume.
const WINDOWS_WITHOUT_A_STAMP: usize = 8;

fn stamp_file(dir: &Path, session: &str) -> PathBuf {
    dir.join(format!("{}.last", pipeline::sanitize_session(session)))
}

/// The windows still to store, oldest first: from the one the stamp names (it may have grown since)
/// to the end; with no stamp, or one that has scrolled out of what was read, the last `fallback`.
fn unsaved<'a>(turn: &'a stop::Turn, last: Option<&str>, fallback: usize) -> Vec<&'a WindowCapture> {
    let all: Vec<&WindowCapture> = turn
        .closed
        .iter()
        .chain(std::iter::once(&turn.capture))
        .filter(|w| w.key.is_some())
        .collect();
    if let Some(key) = last {
        if let Some(i) = all.iter().rposition(|w| w.key.as_deref() == Some(key)) {
            return all[i..].to_vec();
        }
    }
    let from = all.len().saturating_sub(fallback);
    all[from..].to_vec()
}

fn capture_current_in(
    state: &Path,
    signals: Option<&Path>,
    client: Client,
    payload: &str,
    store: &dyn Store,
) {
    let how = Capture {
        kind: "turn",
        without_stamp: WINDOWS_WITHOUT_A_STAMP,
        until: ends_by(TURN_CAPTURE_BUDGET),
        reach: REACH_LIMIT_BYTES,
    };
    let saving = store_unsaved(state, signals, client, payload, store, &how);
    // A story list written since the last compaction (asked for after it) is recorded as soon as a turn ends.
    let Some(session) = pipeline::session_id_in(payload) else { return };
    let written = std::fs::read_to_string(stories_file(state, &session)).is_ok_and(|list| !list.trim().is_empty());
    if written && saving.failure.is_none() && !saving.lane_off {
        if let Some(why) = story_list_missing(state, signals, client, &session, store, how.until) {
            record(signals, "transcript-stories-kept", &why);
        }
    }
}

/// Say so when what was read does not reach where the work has to start: the window being stored
/// opened before anything the read could cover, or the window the stamp names has scrolled out of
/// it. Either leaves history unstored, and a silence there would read as nothing to store.
fn reach_signals(signals: Option<&Path>, turn: &stop::Turn, last: Option<&str>, kind: &str) {
    if turn.capture.key.is_none() {
        record(signals, "transcript-window-out-of-reach", &format!("{kind}|the window opened before the furthest point read"));
    }
    if let Some(k) = last {
        let held = turn.closed.iter().chain(std::iter::once(&turn.capture)).any(|w| w.key.as_deref() == Some(k));
        if !held {
            record(signals, "transcript-stamp-out-of-reach", &format!("{kind}|the last window stored is not in what was read (out of reach, or out of time)"));
        }
    }
}

/// What a capture came to: how many windows the engine took, and, when it could not take them
/// all, why. A capture that has nothing left to store is NOT a failure; one that could not read the
/// transcript, was refused by the engine, or ran out of time is, because windows are still unsaved.
/// A lane switched off on this deployment is neither: there is nowhere to save into.
struct Saving {
    stored: usize,
    failure: Option<String>,
    /// The engine said the lane is switched off on this deployment: nothing was saved, nothing
    /// can be, and nothing that depends on a save is asked for.
    lane_off: bool,
}

/// Store the windows not yet stored, oldest first, and say how many the engine took. Stops at
/// `how.until`, and no ask is given longer than what is left: the stamp stays at the last window stored, so the next capture resumes where this
/// one stopped and no window is ever skipped over.
fn store_unsaved(
    state: &Path,
    signals: Option<&Path>,
    client: Client,
    payload: &str,
    store: &dyn Store,
    how: &Capture,
) -> Saving {
    let Some(session) = pipeline::session_id_in(payload) else { return Saving { stored: 0, failure: None, lane_off: false } };
    let last = std::fs::read_to_string(stamp_file(state, &session)).ok().map(|k| k.trim().to_string());
    let reached = |t: &stop::Turn| {
        if t.capture.key.is_none() {
            return false;
        }
        match last.as_deref() {
            Some(k) => t.closed.iter().chain(std::iter::once(&t.capture)).any(|w| w.key.as_deref() == Some(k)),
            None => t.closed.len() >= how.without_stamp,
        }
    };
    let Some((_, turn)) = turn_reaching(payload, &reached, how.reach, how.until) else {
        record(signals, "transcript-unreadable", &format!("{}|nothing could be read from the transcript", how.kind));
        return Saving { stored: 0, failure: Some("the transcript could not be read".to_string()), lane_off: false };
    };
    reach_signals(signals, &turn, last.as_deref(), how.kind);
    let mut resume_at: Option<String> = None;
    let mut stored = 0usize;
    let mut failure: Option<String> = None;
    let mut lane_off = false;
    // The window the stamp names is not in what was read (it scrolled out of reach, or the read
    // stopped for want of time): the windows between it and the ones about to be stored are not
    // stored by this run. Say so. The windows that were read are still stored and the stamp still
    // moves to the newest, so the next capture does not meet the same gap.
    if let Some(k) = last.as_deref() {
        let held = turn.closed.iter().chain(std::iter::once(&turn.capture)).any(|w| w.key.as_deref() == Some(k));
        if !held {
            failure = Some("part of the transcript lay beyond what could be read in time".to_string());
        }
    }
    for window in unsaved(&turn, last.as_deref(), how.without_stamp) {
        let Some(within) = left_before(how.until) else {
            record(signals, "transcript-capture-slow", &format!("{}|stored={stored}", how.kind));
            failure = Some(format!("it ran out of time after {stored} window(s)"));
            break;
        };
        match append_window(store, &session, client, how.kind, window, within) {
            Some(Err(e)) => {
                // Not advanced past a window the engine could not take: the next capture retries it.
                record(signals, "transcript-capture-failed", &format!("{}|{e}", how.kind));
                failure = Some(format!("the engine did not take a window ({e})"));
                break;
            }
            Some(Ok(outcome)) => {
                if outcome == "disabled" {
                    record(signals, "transcript-capture-off", "the lane is switched off on this deployment");
                    lane_off = true;
                    break;
                }
                if !engine_holds_it(&outcome) {
                    // The engine answered, but not that it holds the window: not advanced past it.
                    record(signals, "transcript-capture-failed", &format!("{}|answered {outcome}", how.kind));
                    failure = Some(format!("the engine did not take a window (it answered {outcome})"));
                    break;
                }
                resume_at = window.key.clone();
                stored += 1;
            }
            None => {}
        }
    }
    if let Some(key) = resume_at {
        let _ = std::fs::create_dir_all(state);
        let _ = std::fs::write(stamp_file(state, &session), key);
    }
    Saving { stored, failure, lane_off }
}

/// Store the window so far, at most once every [`MIN_GAP_SECS`] per session. Fired by the observer
/// on each finished tool call; the clock is a file per session, so a thousand calls cost a thousand
/// file reads and one capture in two minutes.
pub fn capture_on_cadence(client: Client, payload: &str, store: &dyn Store) {
    let (Some(dir), Some(session)) = (state_dir(), pipeline::session_id_in(payload)) else { return };
    if !cadence_due_in(&dir, &session, now_secs(), MIN_GAP_SECS) {
        return;
    }
    capture_current(client, payload, store);
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Whether a capture is due for `session`, and if so, claim it: the stamp is written before the
/// capture runs, so an engine that is down is tried once per gap and not on every tool call.
fn cadence_due_in(dir: &Path, session: &str, now: u64, gap: u64) -> bool {
    let stamp = dir.join(format!("{}.stamp", pipeline::sanitize_session(session)));
    let last: u64 = std::fs::read_to_string(&stamp)
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .unwrap_or(0);
    if last != 0 && now.saturating_sub(last) < gap {
        return false;
    }
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&stamp, now.to_string());
    true
}

/// Fired when a session starts: after a COMPACTION (the start event whose source says so), store
/// the windows the transcript holds that were not stored, and hand back the thread he was following.
///
/// The transcript file keeps what a compaction removes from the model's context, so the catch-up
/// reads it from disk after the fact rather than needing a hook that fires before. It resumes from
/// the stamp the stop and observer captures keep, so it sends what is missing and not the whole
/// history again; with no stamp it sends every window still readable. It is held to a time budget
/// because the hook is killed silently at four seconds, and the hand-back is what the start is for.
///
/// `None` for any other kind of start, and the engine is not asked.
pub fn after_compaction(client: Client, payload: &str, store: &dyn Store) -> Option<String> {
    after_compaction_in(&state_dir()?, signal_dir().as_deref(), client, payload, store)
}

fn after_compaction_in(
    state: &Path,
    signals: Option<&Path>,
    client: Client,
    payload: &str,
    store: &dyn Store,
) -> Option<String> {
    let v: Value = serde_json::from_str(payload).ok()?;
    if v.get("source").and_then(Value::as_str) != Some("compact") {
        return None;
    }
    let session = pipeline::session_id_in(payload)?;
    let how = Capture {
        kind: "compaction",
        without_stamp: stop::MAX_CLOSED_WINDOWS,
        until: ends_by(COMPACTION_CAPTURE_BUDGET),
        reach: REACH_LIMIT_BYTES,
    };
    let stored = store_unsaved(state, signals, client, payload, store, &how).stored;
    record(signals, "transcript-compaction-catchup", &format!("windows={stored}"));
    // A list owed from the compaction is asked for here, once; it is recorded at the end of a turn.
    let owed = owed_file(state, &session);
    let ask = std::fs::remove_file(&owed).is_ok().then(|| {
        format!(
            "THE COMPACTION RAN WITH NO STORY LIST. Write one now to {} (the /memorize command describes it): one line per lesson \
             this session produced that is worth keeping (what happened and what to do about it), or the single line `nothing worth \
             storing`. It is recorded at the end of a turn.",
            stories_file(state, &session).display()
        )
    });
    let request = json!({
        "kind": "recall",
        "format": "text",
        "recent": THREAD_MESSAGES,
        "session": session,
    });
    // The hand-back is what this start is for, but not at the cost of the primer already computed:
    // it is asked for only while there is time, and never allowed past the process's clock.
    let thread = left_before(crate::safety::optional_work_ends()).and_then(|within| {
        match crate::lanes::ON_AFTER_COMPACTION.ask(request, |request| store.ask_within(request, within)) {
            Ok(crate::query::Answer::Text(thread)) if !thread.trim().is_empty() => Some(format!(
                "AFTER A COMPACTION — what he said most recently, from the transcript lane, newest \
                 first and verbatim. The summary above this line is the model's; these are his \
                 words:\n{thread}\nAsk `experience(kind=recall, lane=transcript, symptom=<his words>)` \
                 for anything older."
            )),
            _ => None,
        }
    });
    let parts: Vec<String> = [thread, ask].into_iter().flatten().collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

// --- before a compaction -------------------------------------------------------------------

/// How many times in a row a compaction is refused because its save failed. After that it goes
/// ahead: a compaction refused for good would leave a session that can neither shrink nor go on,
/// and a save that fails three times running is a broken engine, which the log names, not a reason
/// to stop the person working. The same reasoning as the stop gate's two-attempt bound.
pub const MAX_COMPACTION_REFUSALS: u32 = 2;

/// Whether this payload is the client's before-a-compaction event.
pub fn is_pre_compact(payload: &str) -> bool {
    let event = serde_json::from_str::<Value>(payload)
        .ok()
        .and_then(|v| v.get("hook_event_name").and_then(Value::as_str).map(str::to_string));
    event.is_some_and(|e| crate::roles::ALSO_HANDLED.iter().any(|(role, handled)| *role == crate::roles::Role::Stop && *handled == e))
}

fn refusals_file(dir: &Path, session: &str) -> PathBuf {
    dir.join(format!("{}.compaction-refusals", pipeline::sanitize_session(session)))
}

/// Claude Code's contract for this event, read from its hooks reference on 2026-11-02: the event
/// is `PreCompact` with the matcher values `manual` and `auto`; "exit code 2" blocks the
/// compaction, and the JSON form is the top-level `{"decision": "block", "reason": ...}` printed
/// with exit 0 (the page lists PreCompact under that decision pattern). This hook uses the JSON
/// form, the same shape the Stop gate prints.
///
/// Fired just before the client compacts a session (a manual `/compact`, or automatic): store the
/// windows the transcript holds that were not stored, so the compaction removes nothing the lane
/// does not hold. `Some(reason)` is a refusal: the save did not complete, the reason says what and
/// what to do, and the client does not compact.
///
/// The save resumes from the stamp the other captures keep, so a refused attempt has stored what it
/// could and the next one finishes. A save that completes (or has nothing left to store, or whose
/// lane is switched off on this deployment) clears the count of refusals; the third failure in a
/// row lets the compaction through and says so in the outcomes log.
pub fn before_compaction(client: Client, payload: &str, store: &dyn Store) -> Option<String> {
    before_compaction_in(&state_dir()?, signal_dir().as_deref(), client, payload, store, COMPACTION_CAPTURE_BUDGET)
}

fn before_compaction_in(
    state: &Path,
    signals: Option<&Path>,
    client: Client,
    payload: &str,
    store: &dyn Store,
    budget: std::time::Duration,
) -> Option<String> {
    let Some(session) = pipeline::session_id_in(payload) else {
        // Nothing to key a save or a count by: the compaction goes ahead, and the log says why.
        record(signals, "transcript-precompact-no-session", "the payload named no session");
        return None;
    };
    let until = ends_by(budget);
    let how = Capture {
        kind: "compaction",
        without_stamp: stop::MAX_CLOSED_WINDOWS,
        until,
        reach: REACH_LIMIT_BYTES,
    };
    let saving = store_unsaved(state, signals, client, payload, store, &how);
    let counted = refusals_file(state, &session);
    // The story list (D40, R20; D58 (e)): one line per lesson the session produced, written by the agent (a hook cannot think). A list
    // already written is recorded here; a missing one never holds the compaction, it is asked for after it. Only a failed save holds.
    let Some(why) = saving.failure.clone() else {
        let _ = std::fs::remove_file(&counted);
        if !saving.lane_off {
            if let Some(why) = story_list_missing(state, signals, client, &session, store, until) {
                record(signals, "transcript-precompact-no-stories", &why);
                owe_story_list(state, &session);
            }
        }
        record(signals, "transcript-precompact-saved", &format!("windows={}", saving.stored));
        return None;
    };
    let refused: u32 = std::fs::read_to_string(&counted).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
    if refused >= MAX_COMPACTION_REFUSALS {
        let _ = std::fs::remove_file(&counted);
        owe_story_list(state, &session);
        record(signals, "transcript-precompact-given-up", &format!("refused={refused}|{why}"));
        return None;
    }
    let _ = std::fs::create_dir_all(state);
    let _ = std::fs::write(&counted, (refused + 1).to_string());
    record(signals, "transcript-precompact-refused", &format!("refusal={}|{why}", refused + 1));
    Some(format!(
        "The compaction was held because this session's transcript was not fully saved to the \
         discussion lane ({why}). {} window(s) were saved by this attempt and the next attempt \
         resumes where it stopped: run the compaction again. After {MAX_COMPACTION_REFUSALS} refused \
         attempts in a row it goes ahead without waiting.",
        saving.stored
    ))
}

/// Set when a compaction went ahead with no story list recorded, so the start after it asks for one, once.
fn owed_file(dir: &Path, session: &str) -> PathBuf {
    dir.join(format!("{}.stories-owed", pipeline::sanitize_session(session)))
}

fn owe_story_list(dir: &Path, session: &str) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(owed_file(dir, session), "");
}

fn stories_file(dir: &Path, session: &str) -> PathBuf {
    dir.join(format!("{}.stories", pipeline::sanitize_session(session)))
}

/// `None` when the story list the agent wrote for this session has been recorded to the lane (the
/// file is then consumed, so the next compaction asks again) or the lane is switched off; otherwise
/// why it has not. Nothing waits for it: a list that is missing or refused is only asked for again.
///
/// The record is keyed by the list's own text, so a retry after an answer that never arrived (the
/// engine stored it, the hook did not hear) replaces the same record instead of adding a second.
/// The same follows for two compactions of one session whose lists read identically (`nothing worth
/// storing` twice): the lane keeps one record of that text, and both compactions are let through.
fn story_list_missing(
    state: &Path,
    signals: Option<&Path>,
    client: Client,
    session: &str,
    store: &dyn Store,
    until: std::time::Instant,
) -> Option<String> {
    let file = stories_file(state, session);
    let list = std::fs::read_to_string(&file).unwrap_or_default();
    if list.trim().is_empty() {
        return Some("no story list has been written for this session".to_string());
    }
    let Some(within) = left_before(until) else {
        return Some("it ran out of time before the story list could be recorded".to_string());
    };
    let request = json!({
        "kind": "transcript_append",
        "session": session,
        "key": format!("stories-{:016x}", fnv1a(list.trim())),
        "client": client_label(client, machine_session()),
        "capture": "compaction",
        "his": "",
        "agent": format!("STORY LIST of a compaction:\n{}", list.trim()),
        "tools": [],
    });
    match store.ask_value_within(request, within) {
        Ok(answer) if answer.get("appended").and_then(Value::as_str) == Some("disabled") => {
            // The lane is off on this deployment: nothing was recorded and nothing can be, so none
            // is demanded and the file is not consumed as though it had been.
            record(signals, "transcript-capture-off", "the lane is switched off on this deployment");
            None
        }
        Ok(answer) => match answer.get("appended").and_then(Value::as_str) {
            Some(word) if engine_holds_it(word) => {
                let _ = std::fs::remove_file(&file);
                record(signals, "transcript-precompact-stories", &format!("bytes={}", list.len()));
                None
            }
            // `failed`, a value this hook does not know, or no `appended` at all: the engine did not
            // say it holds the list, so it is kept for the next try.
            other => Some(format!(
                "the engine did not take the story list (it answered {})",
                other.map_or_else(|| answer.to_string(), str::to_string)
            )),
        },
        Err(e) => Some(format!("the engine did not take the story list ({e:?})")),
    }
}

/// A stable 64-bit hash of a text (FNV-1a), for a record key that is the same on every retry.
fn fnv1a(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

// --- before something is attributed to him -------------------------------------------------

/// The quotations in `text` that attribute words to him: a sentence in quotation marks on a line
/// that says who said it, or a block quote straight under such a line.
pub fn attributed_quotes(text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let cued_here = has_cue(line);
        let cued_above = i > 0 && has_cue(lines[i - 1]) && line.trim_start().starts_with('>');
        if !cued_here && !cued_above {
            continue;
        }
        let mut found: Vec<String> = quoted_spans(line);
        if cued_above {
            let body = line
                .trim_start()
                .trim_start_matches('>')
                .trim()
                .trim_matches(['"', '“', '”'])
                .to_string();
            found.push(body);
        }
        for q in found {
            let q = q.trim().to_string();
            if q.split_whitespace().count() >= MIN_QUOTE_WORDS
                && q.chars().count() <= MAX_QUOTE_CHARS
                && !out.contains(&q)
            {
                out.push(q);
            }
        }
    }
    out.truncate(MAX_ATTRIBUTIONS);
    out
}

fn has_cue(line: &str) -> bool {
    let lower = line.to_lowercase();
    ATTRIBUTION_CUES.iter().any(|c| lower.contains(c))
}

/// The text between quotation marks, straight or curly.
fn quoted_spans(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut open: Option<char> = None;
    let mut current = String::new();
    for ch in line.chars() {
        match (open, ch) {
            (None, '"') => open = Some('"'),
            (None, '“') => open = Some('“'),
            (Some('"'), '"') | (Some('“'), '”') => {
                out.push(std::mem::take(&mut current));
                open = None;
            }
            (Some(_), c) => current.push(c),
            (None, _) => {}
        }
    }
    out
}

fn named_file(dir: &Path, session: &str) -> PathBuf {
    dir.join(format!("{}.named", pipeline::sanitize_session(session)))
}

fn flatten(q: &str) -> String {
    q.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// The stop gate's check: words in the message that are said to be his, and that the transcript
/// lane does not hold among his words, are named back with a block. Once per sentence per session,
/// so a sentence he really did say in a way the lane cannot match costs one extra turn and no loop.
///
/// `None` when nothing needs naming, when the lane could not check (off, not installed, engine
/// down), or when this stop is already a retry.
pub fn name_back(client: Client, payload: &str, store: &dyn Store) -> Option<crate::safety::Outcome> {
    name_back_in(&state_dir()?, signal_dir().as_deref(), client, payload, store, ends_by(CHECK_BUDGET))
}

fn name_back_in(
    dir: &Path,
    signals: Option<&Path>,
    client: Client,
    payload: &str,
    store: &dyn Store,
    until: std::time::Instant,
) -> Option<crate::safety::Outcome> {
    let v: Value = serde_json::from_str(payload).ok()?;
    if v.get("stop_hook_active").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    left_before(until)?; // no time left: the transcript is not even read
    let session = pipeline::session_id_in(payload)?;
    let (_, text) = transcript_of(payload)?;
    let turn = stop::read_turn(&text).ok()?;
    let already: Vec<String> = std::fs::read_to_string(named_file(dir, &session))
        .map(|t| t.lines().map(str::to_string).collect())
        .unwrap_or_default();
    let mut unfounded: Vec<String> = Vec::new();
    for quote in attributed_quotes(&turn.final_text) {
        let Some(within) = left_before(until) else { break };
        if already.contains(&flatten(&quote)) {
            continue;
        }
        let Ok(answer) =
            store.ask_value_within(json!({"kind": "transcript_verify", "quote": quote}), within)
        else {
            continue;
        };
        let checked = answer.get("checked").and_then(Value::as_bool).unwrap_or(false);
        let found = answer.get("found").and_then(Value::as_bool).unwrap_or(false);
        if checked && !found {
            unfounded.push(quote);
        }
    }
    if unfounded.is_empty() {
        return None;
    }
    let _ = std::fs::create_dir_all(dir);
    let mut named = already;
    named.extend(unfounded.iter().map(|q| flatten(q)));
    let _ = std::fs::write(named_file(dir, &session), named.join("\n"));
    record(signals, "transcript-attribution-unfounded", &format!("quotes={}", unfounded.len()));
    let list = unfounded.iter().map(|q| format!("- \"{q}\"")).collect::<Vec<_>>().join("\n");
    let reason = format!(
        "You put these words in his mouth, and the transcript lane holds no such sentence among \
         what he said:\n{list}\nFind what he actually said (`experience(kind=recall, \
         lane=transcript, symptom=<his words>)`) and quote that, or give it as your own reading \
         and not as his words. This is named once; it will not hold the stop again."
    );
    match crate::emit::render(client, &crate::emit::Emission::StopDecision { reason }) {
        Some(rendered) => Some(crate::safety::Outcome::Emitted(rendered)),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::{Answer, QueryError};
    use std::cell::RefCell;

    /// His ruling 2026-11-18: History lists the person's conversations from every client and leaves out the machine-made ones. A session the
    /// engine started for a brain (a hired seat, the principal's own) is written under the client's name with "-machine" after it, so the
    /// engine's listing can tell it from the person's own session without reading what was said in it.
    #[test]
    fn a_session_the_engine_started_is_written_under_a_machine_client_name() {
        assert_eq!(client_label(Client::ClaudeCode, false), "claude-code");
        assert_eq!(client_label(Client::ClaudeCode, true), "claude-code-machine");
        assert_eq!(client_label(Client::Cursor, false), "cursor");
        assert_eq!(client_label(Client::Cursor, true), "cursor-machine");
    }

    /// A store that records what it is asked and answers from a script.
    struct Stub {
        seen: RefCell<Vec<Value>>,
        verify: Option<Value>,
        text: Option<String>,
    }

    impl Stub {
        fn quiet() -> Self {
            Stub { seen: RefCell::new(vec![]), verify: None, text: None }
        }
    }

    impl Store for Stub {
        fn ask(&self, arguments: Value) -> Result<Answer, QueryError> {
            self.seen.borrow_mut().push(arguments);
            match &self.text {
                Some(t) => Ok(Answer::Text(t.clone())),
                None => Ok(Answer::Nothing),
            }
        }
        fn ask_value(&self, arguments: Value) -> Result<Value, QueryError> {
            let verify = arguments.get("kind").and_then(Value::as_str) == Some("transcript_verify");
            self.seen.borrow_mut().push(arguments);
            match (&self.verify, verify) {
                (Some(v), true) => Ok(v.clone()),
                _ => Ok(json!({"appended": "stored"})),
            }
        }
    }

    /// A deadline far enough away that a test of something else never meets it.
    fn soon() -> std::time::Instant {
        std::time::Instant::now() + std::time::Duration::from_secs(30)
    }

    fn scratch(name: &str) -> TestDir {
        TestDir::new(&format!("jawata-transcript-{name}"))
    }

    /// A tiny transcript: two windows of his, a tool call that failed, an answer.
    fn transcript_file(dir: &Path, final_text: &str) -> String {
        let lines = [
            json!({"type": "user", "uuid": "u1", "timestamp": "2026-10-17T09:00:00Z",
                   "message": {"role": "user", "content": "first we need the switch for the works council"}}),
            json!({"type": "assistant", "uuid": "a1", "message": {"content": [
                {"type": "thinking", "thinking": "PRIVATE REASONING MARKER", "signature": "x"},
                {"type": "text", "text": "I will add the switch."},
                {"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "mvn  test"}}]}}),
            json!({"type": "user", "uuid": "r1", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "is_error": true, "content": "BIG OUTPUT"}]}}),
            json!({"type": "user", "uuid": "u2", "timestamp": "2026-10-17T09:05:00Z",
                   "message": {"role": "user", "content": "no size cap, just compression"}}),
            json!({"type": "assistant", "uuid": "a2", "message": {"content": [
                {"type": "text", "text": final_text}]}}),
        ];
        let path = dir.join("session.jsonl");
        std::fs::write(&path, lines.iter().map(|l| l.to_string()).collect::<Vec<_>>().join("\n")).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn payload(path: &str, extra: Value) -> String {
        let mut v = json!({"session_id": "s-1", "transcript_path": path});
        if let (Some(m), Some(e)) = (v.as_object_mut(), extra.as_object()) {
            for (k, val) in e {
                m.insert(k.clone(), val.clone());
            }
        }
        v.to_string()
    }

    // ---- what a window holds ---------------------------------------------------------------

    #[test]
    fn a_window_holds_his_words_the_agents_and_one_line_per_tool_call_and_no_output() {
        let dir = scratch("window");
        let path = transcript_file(&dir, "Understood.");
        let turn = stop::read_turn(&std::fs::read_to_string(&path).unwrap()).unwrap();

        assert_eq!(Some("u2".to_string()), turn.capture.key, "the window is keyed by the record that opened it");
        assert_eq!("no size cap, just compression", turn.capture.his);
        assert_eq!(vec!["Understood.".to_string()], turn.capture.agent);

        assert_eq!(1, turn.closed.len(), "the earlier window is kept in the history");
        let first = &turn.closed[0];
        assert_eq!("first we need the switch for the works council", first.his);
        assert_eq!(vec!["Bash mvn test failed".to_string()], first.tool_lines(),
            "one line per call, the key argument on one line, the failure marked");
        assert!(!format!("{first:?}").contains("BIG OUTPUT"), "tool output is never kept");
        assert!(!format!("{first:?}").contains("PRIVATE REASONING MARKER"), "reasoning is never kept");
    }

    // ---- capture ---------------------------------------------------------------------------

    /// F5 (R-G6a): a turn's capture keeps its state under the state folder the deploy names, nothing is built under `.claude`, and with
    /// no state folder the hook keeps nothing and asks the engine nothing.
    #[test]
    fn the_capture_state_is_kept_under_the_state_folder() {
        let dir = scratch("state-folder");
        let path = transcript_file(&dir, "Understood.");
        let folder = scratch("state-folder-state");
        let state = StateDir::new(folder.to_path_buf());
        let store = Stub::quiet();
        capture_current_with(Some(&state), Client::ClaudeCode, &payload(&path, json!({})), &store);

        assert!(folder.join("transcript").join("s-1.last").is_file(), "the stamp sits in `transcript` under the state folder");
        assert!(!folder.join(".claude").exists(), "no `.claude` folder is made");
        assert_eq!(Some(folder.join("transcript")), state_dir_in(Some(&state)));
        assert_eq!(Some(folder.to_path_buf()), signal_dir_in(Some(&state)));

        let none = Stub::quiet();
        capture_current_with(None, Client::ClaudeCode, &payload(&path, json!({})), &none);
        assert!(none.seen.borrow().is_empty(), "no state folder: the hook keeps no state and stores nothing");
    }

    #[test]
    fn a_turn_end_stores_every_unsaved_window_and_then_only_from_the_last_one_stored() {
        let dir = scratch("capture");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("capture-state");
        let store = Stub::quiet();
        capture_current_in(&state, None, Client::ClaudeCode, &payload(&path, json!({})), &store);

        {
            let seen = store.seen.borrow();
            assert_eq!(2, seen.len(), "with no stamp, the windows the tail holds are stored: {seen:?}");
            let r = &seen[1];
            assert_eq!("transcript_append", r["kind"]);
            assert_eq!("s-1", r["session"]);
            assert_eq!("u2", r["key"]);
            assert_eq!("claude-code", r["client"]);
            assert_eq!("turn", r["capture"]);
            assert_eq!("no size cap, just compression", r["his"]);
            assert_eq!("Understood.", r["agent"]);
            assert_eq!("2026-10-17T09:05:00Z", r["ts"]);
        }
        store.seen.borrow_mut().clear();
        capture_current_in(&state, None, Client::ClaudeCode, &payload(&path, json!({})), &store);
        let again = store.seen.borrow();
        assert_eq!(1, again.len(), "the second capture resumes at the last window stored: {again:?}");
        assert_eq!("u2", again[0]["key"], "which may have grown, so it is sent again");
    }

    /// The incident behind the stamp: a notification or a nudge opens a window in the middle of one
    /// turn, the tool calls are in the first, the answer in the second, and a capture of the last
    /// window alone lost the tool calls for good.
    #[test]
    fn a_turn_split_by_a_nudge_keeps_the_tool_calls_of_its_first_window() {
        let dir = scratch("split");
        let lines = [
            json!({"type": "user", "uuid": "u1", "timestamp": "2026-10-17T09:00:00Z",
                   "message": {"role": "user", "content": "read the only text file and say yes or no"}}),
            json!({"type": "assistant", "uuid": "a1", "message": {"content": [
                {"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "/x/zq7marker.txt"}}]}}),
            json!({"type": "user", "uuid": "n1", "timestamp": "2026-10-17T09:00:30Z",
                   "message": {"role": "user", "content": "[Your previous response had no visible output. Please answer.]"}}),
            json!({"type": "assistant", "uuid": "a2", "message": {"content": [{"type": "text", "text": "Yes."}]}}),
        ];
        let path = dir.join("split.jsonl");
        std::fs::write(&path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        let store = Stub::quiet();
        capture_current_in(&scratch("split-state"), None, Client::ClaudeCode,
            &payload(&path.to_string_lossy(), json!({})), &store);

        let seen = store.seen.borrow();
        assert!(seen.iter().any(|r| r["tools"].to_string().contains("zq7marker")),
            "the Read in the first window reached the engine: {seen:?}");
    }

    #[test]
    fn the_cadence_allows_one_capture_in_a_gap_and_claims_it_before_it_runs() {
        let dir = scratch("cadence");
        assert!(cadence_due_in(&dir, "s-1", 1_000, 120), "the first call is due");
        assert!(!cadence_due_in(&dir, "s-1", 1_050, 120), "50 seconds later it is not");
        assert!(cadence_due_in(&dir, "s-1", 1_121, 120), "past the gap it is due again");
        assert!(cadence_due_in(&dir, "s-2", 1_050, 120), "another session has its own clock");
    }

    // ---- after a compaction ------------------------------------------------------------------

    #[test]
    fn a_start_that_is_not_a_compaction_asks_the_engine_nothing() {
        let dir = scratch("startup");
        let path = transcript_file(&dir, "Understood.");
        let store = Stub::quiet();
        assert!(after_compaction_in(&scratch("startup-state"), None, Client::ClaudeCode, &payload(&path, json!({"source": "startup"})), &store).is_none());
        assert!(store.seen.borrow().is_empty());
    }

    #[test]
    fn after_a_compaction_every_window_is_stored_and_his_last_words_come_back() {
        let dir = scratch("compact");
        let path = transcript_file(&dir, "Understood.");
        let store = Stub {
            seen: RefCell::new(vec![]),
            verify: None,
            text: Some("[transcript] no size cap, just compression · when he said on 2026-10-17".into()),
        };
        let thread = after_compaction_in(&scratch("compact-state"), None, Client::ClaudeCode, &payload(&path, json!({"source": "compact"})), &store)
            .expect("the thread comes back");
        assert!(thread.contains("no size cap, just compression"), "{thread}");

        let seen = store.seen.borrow();
        let appends: Vec<&Value> = seen.iter().filter(|r| r["kind"] == "transcript_append").collect();
        assert_eq!(2, appends.len(), "both windows still in the file are stored");
        assert!(appends.iter().all(|r| r["capture"] == "compaction"));
        let recall = seen.iter().find(|r| r["kind"] == "recall").expect("then the thread is asked for");
        assert_eq!(json!("after_compaction"), recall["occasion"], "the occasion is named; the engine owns its lanes");
        assert!(recall.get("lanes").is_none(), "{recall}");
        assert_eq!(THREAD_MESSAGES, recall["recent"]);
        assert_eq!("s-1", recall["session"]);
    }

    // ---- what the first audit of C21 found ---------------------------------------------------

    /// A window whose opening lies further back than the tail a hook reads had no key, so it was
    /// skipped without a sound. Measured on this machine: one human window in twelve is that long.
    #[test]
    fn a_window_that_opened_before_the_tail_is_still_stored_under_its_own_key() {
        let dir = scratch("long");
        let mut lines = vec![json!({"type": "user", "uuid": "u-long", "timestamp": "2026-10-17T09:00:00Z",
            "message": {"role": "user", "content": "run the whole migration and report"}})];
        let filler = "x".repeat(20_000);
        for i in 0..80 {
            lines.push(json!({"type": "assistant", "uuid": format!("a{i}"), "message": {"content": [
                {"type": "tool_use", "id": format!("t{i}"), "name": "Bash", "input": {"command": format!("step {i} {filler}")}}]}}));
        }
        lines.push(json!({"type": "assistant", "uuid": "a-final", "message": {"content": [
            {"type": "text", "text": "Migration finished."}]}}));
        let path = dir.join("long.jsonl");
        std::fs::write(&path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > TRANSCRIPT_TAIL_BYTES, "the window is longer than the tail");

        let store = Stub::quiet();
        capture_current_in(&scratch("long-state"), None, Client::ClaudeCode,
            &payload(&path.to_string_lossy(), json!({})), &store);
        let seen = store.seen.borrow();
        let r = seen.iter().find(|r| r["key"] == "u-long")
            .unwrap_or_else(|| panic!("the long window was stored under the record that opened it: {seen:?}"));
        assert_eq!("run the whole migration and report", r["his"]);
        assert_eq!("Migration finished.", r["agent"]);
    }

    /// The client writes its own marker when he presses the interrupt key. It opens a window; it is
    /// not something he typed, and the thread handed back after a compaction must not be made of it.
    #[test]
    fn the_interrupt_marker_opens_a_window_and_is_not_his_words() {
        let dir = scratch("interrupt");
        let lines = [
            json!({"type": "user", "uuid": "u1", "timestamp": "2026-10-17T09:00:00Z",
                   "message": {"role": "user", "content": "start the long job please"}}),
            json!({"type": "assistant", "uuid": "a1", "message": {"content": [{"type": "text", "text": "Starting."}]}}),
            json!({"type": "user", "uuid": "i1", "timestamp": "2026-10-17T09:01:00Z",
                   "message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]}}),
            json!({"type": "assistant", "uuid": "a2", "message": {"content": [{"type": "text", "text": "Stopped."}]}}),
        ];
        let path = dir.join("interrupt.jsonl");
        std::fs::write(&path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        let store = Stub::quiet();
        capture_current_in(&scratch("interrupt-state"), None, Client::ClaudeCode,
            &payload(&path.to_string_lossy(), json!({})), &store);
        let seen = store.seen.borrow();
        assert!(seen.iter().all(|r| !r["his"].to_string().contains("interrupted")),
            "the marker is never stored as his words: {seen:?}");
        assert!(seen.iter().any(|r| r["key"] == "u1" && r["his"] == "start the long job please"));
    }

    /// A record job that runs out of time stops, leaves the stamp at the last window it stored, and
    /// the next capture carries on from there: nothing is skipped and nothing waits past the answer.
    #[test]
    fn a_capture_that_runs_out_of_time_stops_and_the_next_one_resumes() {
        struct Slow(RefCell<Vec<String>>);
        impl Store for Slow {
            fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, a: Value) -> Result<Value, QueryError> {
                std::thread::sleep(std::time::Duration::from_millis(80));
                self.0.borrow_mut().push(a["key"].as_str().unwrap_or("").to_string());
                Ok(json!({"appended": "stored"}))
            }
        }
        let dir = scratch("slow");
        let mut lines = vec![];
        for i in 0..6 {
            lines.push(json!({"type": "user", "uuid": format!("u{i}"), "timestamp": "2026-10-17T09:00:00Z",
                "message": {"role": "user", "content": format!("message number {i} of the session")}}));
            lines.push(json!({"type": "assistant", "uuid": format!("a{i}"), "message": {"content": [
                {"type": "text", "text": format!("answer {i}")}]}}));
        }
        let path = dir.join("slow.jsonl");
        std::fs::write(&path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        let state = scratch("slow-state");
        let how = Capture {
            kind: "turn",
            without_stamp: 8,
            until: std::time::Instant::now() + std::time::Duration::from_millis(400),
            reach: REACH_LIMIT_BYTES,
        };
        let p = payload(&path.to_string_lossy(), json!({}));

        let first = Slow(RefCell::new(vec![]));
        let n1 = store_unsaved(&state, None, Client::ClaudeCode, &p, &first, &how).stored;
        assert!(n1 >= 1 && n1 < 6, "stopped before the end: {n1}");
        let second = Slow(RefCell::new(vec![]));
        let how2 = Capture {
            kind: "turn",
            without_stamp: 8,
            until: std::time::Instant::now() + std::time::Duration::from_secs(5),
            reach: REACH_LIMIT_BYTES,
        };
        store_unsaved(&state, None, Client::ClaudeCode, &p, &second, &how2);
        let mut all: Vec<String> = first.0.borrow().clone();
        all.extend(second.0.borrow().iter().cloned());
        for i in 0..6 {
            assert!(all.contains(&format!("u{i}")), "window u{i} was stored by one run or the other: {all:?}");
        }
    }

    /// The catch-up after a compaction sends what is missing, not the whole history every time.
    #[test]
    fn a_compaction_catch_up_resumes_from_the_stamp_the_other_captures_keep() {
        let dir = scratch("resume");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("resume-state");
        let store = Stub::quiet();
        capture_current_in(&state, None, Client::ClaudeCode, &payload(&path, json!({})), &store);
        store.seen.borrow_mut().clear();
        after_compaction_in(&state, None, Client::ClaudeCode, &payload(&path, json!({"source": "compact"})), &store);
        let seen = store.seen.borrow();
        let appends: Vec<&Value> = seen.iter().filter(|r| r["kind"] == "transcript_append").collect();
        assert_eq!(1, appends.len(), "only the window the stamp names, which may have grown: {seen:?}");
        assert_eq!("u2", appends[0]["key"]);
    }

    // ---- the second audit: one clock for every optional job -----------------------------------

    /// A store that remembers how long it was told it could take.
    struct Limited(RefCell<Vec<std::time::Duration>>);
    impl Store for Limited {
        fn ask(&self, _: Value) -> Result<Answer, QueryError> {
            Ok(Answer::Nothing)
        }
        fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
            Ok(json!({"appended": "stored", "checked": true, "found": true}))
        }
        fn ask_value_within(&self, a: Value, within: std::time::Duration) -> Result<Value, QueryError> {
            self.0.borrow_mut().push(within);
            self.ask_value(a)
        }
    }

    #[test]
    fn an_ask_is_never_given_more_time_than_is_left_before_the_deadline() {
        let dir = scratch("within");
        let path = transcript_file(&dir, "Understood.");
        let store = Limited(RefCell::new(vec![]));
        let how = Capture {
            kind: "turn",
            without_stamp: 8,
            until: std::time::Instant::now() + std::time::Duration::from_millis(600),
            reach: REACH_LIMIT_BYTES,
        };
        store_unsaved(&scratch("within-state"), None, Client::ClaudeCode, &payload(&path, json!({})), &store, &how);
        let told = store.0.borrow();
        assert!(!told.is_empty(), "the windows were stored through the limited ask");
        assert!(told.iter().all(|d| *d <= std::time::Duration::from_millis(600)),
            "no ask is told it may take longer than what was left: {told:?}");
    }

    #[test]
    fn the_check_of_attributions_stops_at_its_deadline_and_asks_no_more() {
        struct Slow(RefCell<usize>);
        impl Store for Slow {
            fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
                std::thread::sleep(std::time::Duration::from_millis(120));
                *self.0.borrow_mut() += 1;
                Ok(json!({"checked": true, "found": true}))
            }
        }
        let dir = scratch("checkdeadline");
        let quotes = (1..=6)
            .map(|i| format!("He said \"quote number {i} about the lighthouse ledger rule\" there."))
            .collect::<Vec<_>>()
            .join("\n");
        let path = transcript_file(&dir, &quotes);
        let store = Slow(RefCell::new(0));
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        name_back_in(&scratch("checkdeadline-state"), None, Client::ClaudeCode,
            &payload(&path, json!({"stop_hook_active": false})), &store, until);
        let asked = *store.0.borrow();
        assert!(asked >= 1 && asked < 5, "the check stopped before it had asked all five: {asked}");
    }

    /// A window longer than anything the read will go back for cannot be stored; saying nothing
    /// there reads as having nothing to store.
    #[test]
    fn a_window_beyond_the_furthest_read_is_said_to_be_out_of_reach() {
        let dir = scratch("outofreach");
        let mut lines = vec![json!({"type": "user", "uuid": "u-far", "timestamp": "2026-10-17T09:00:00Z",
            "message": {"role": "user", "content": "start the very long job"}})];
        let filler = "y".repeat(20_000);
        for i in 0..70 {
            lines.push(json!({"type": "assistant", "uuid": format!("a{i}"), "message": {"content": [
                {"type": "tool_use", "id": format!("t{i}"), "name": "Bash", "input": {"command": format!("step {i} {filler}")}}]}}));
        }
        let path = dir.join("far.jsonl");
        std::fs::write(&path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        let signals = scratch("outofreach-signals");
        let store = Stub::quiet();
        let how = Capture { kind: "turn", without_stamp: 8, until: soon(), reach: TRANSCRIPT_TAIL_BYTES };
        store_unsaved(&scratch("outofreach-state"), Some(&signals), Client::ClaudeCode,
            &payload(&path.to_string_lossy(), json!({})), &store, &how);
        let log = std::fs::read_to_string(signals.join("outcomes.log")).unwrap_or_default();
        assert!(log.contains("transcript-window-out-of-reach"), "the loss is recorded: {log}");
    }

    #[test]
    fn a_stamp_that_has_scrolled_out_of_what_was_read_is_said_so() {
        let dir = scratch("stampgone");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("stampgone-state");
        std::fs::write(stamp_file(&state, "s-1"), "a-record-no-longer-in-the-file").unwrap();
        let signals = scratch("stampgone-signals");
        let how = Capture { kind: "turn", without_stamp: 8, until: soon(), reach: REACH_LIMIT_BYTES };
        store_unsaved(&state, Some(&signals), Client::ClaudeCode, &payload(&path, json!({})), &Stub::quiet(), &how);
        let log = std::fs::read_to_string(signals.join("outcomes.log")).unwrap_or_default();
        assert!(log.contains("transcript-stamp-out-of-reach"), "recorded: {log}");
    }

    // ---- the third audit: the read, the recall and the clock ---------------------------------

    #[test]
    fn a_record_job_never_ends_later_than_the_hooks_own_clock_allows() {
        assert!(ends_by(std::time::Duration::from_secs(60)) <= crate::safety::optional_work_ends(),
            "a share of a minute is cut to what the whole hook can spare");
    }

    /// One long window, read with almost no time left: the climb must not start a step it cannot pay
    /// for, because a read that overruns is how the answer the gate already holds gets killed.
    #[test]
    fn a_read_does_not_go_further_back_than_the_time_left_pays_for() {
        let dir = scratch("climbcost");
        let mut lines = vec![json!({"type": "user", "uuid": "u-far", "timestamp": "2026-10-17T09:00:00Z",
            "message": {"role": "user", "content": "start the long job"}})];
        let filler = "z".repeat(20_000);
        for i in 0..80 {
            lines.push(json!({"type": "assistant", "uuid": format!("a{i}"), "message": {"content": [
                {"type": "tool_use", "id": format!("t{i}"), "name": "Bash", "input": {"command": format!("s {i} {filler}")}}]}}));
        }
        let path = dir.join("cost.jsonl");
        std::fs::write(&path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        let p = payload(&path.to_string_lossy(), json!({}));
        let opened = |t: &stop::Turn| t.capture.key.is_some();

        let hurried = turn_reaching(&p, &opened, REACH_LIMIT_BYTES,
            std::time::Instant::now() + std::time::Duration::from_millis(5)).expect("the tail was read");
        assert!(hurried.1.capture.key.is_none(), "with 5 ms left it did not climb to 4 MiB");

        let unhurried = turn_reaching(&p, &opened, REACH_LIMIT_BYTES, soon()).expect("read");
        assert_eq!(Some("u-far".to_string()), unhurried.1.capture.key, "with time it reached the opening");
    }

    /// The last record is longer than the tail, so the tail holds no whole record: reading it fails.
    /// That is a reason to read further back, not a reason to lose the window without a sound.
    #[test]
    fn a_last_record_longer_than_the_tail_does_not_lose_the_window() {
        let dir = scratch("bigrecord");
        let lines = [
            json!({"type": "user", "uuid": "u-big", "timestamp": "2026-10-17T09:00:00Z",
                   "message": {"role": "user", "content": "write the big file"}}),
            json!({"type": "assistant", "uuid": "a-big", "message": {"content": [
                {"type": "tool_use", "id": "t1", "name": "Write",
                 "input": {"file_path": "/x/big.txt", "content": "q".repeat(2_000_000)}}]}}),
        ];
        let path = dir.join("big.jsonl");
        std::fs::write(&path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        let store = Stub::quiet();
        capture_current_in(&scratch("bigrecord-state"), None, Client::ClaudeCode,
            &payload(&path.to_string_lossy(), json!({})), &store);
        let seen = store.seen.borrow();
        assert!(seen.iter().any(|r| r["key"] == "u-big" && r["his"] == "write the big file"),
            "the window was stored although its last record is longer than the tail: {seen:?}");
    }

    #[test]
    fn a_transcript_that_cannot_be_read_at_all_is_recorded_not_skipped_in_silence() {
        let signals = scratch("unreadable-signals");
        let how = Capture { kind: "turn", without_stamp: 8, until: soon(), reach: REACH_LIMIT_BYTES };
        store_unsaved(&scratch("unreadable-state"), Some(&signals), Client::ClaudeCode,
            &payload("/nonexistent/transcript.jsonl", json!({})), &Stub::quiet(), &how);
        let log = std::fs::read_to_string(signals.join("outcomes.log")).unwrap_or_default();
        assert!(log.contains("transcript-unreadable"), "recorded: {log}");
    }

    #[test]
    fn the_thread_after_a_compaction_is_asked_for_within_the_clock_and_not_past_it() {
        struct Recalls(RefCell<Vec<std::time::Duration>>);
        impl Store for Recalls {
            fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                Ok(Answer::Text("[transcript] no size cap, just compression".into()))
            }
            fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
                Ok(json!({"appended": "stored"}))
            }
            fn ask_within(&self, a: Value, within: std::time::Duration) -> Result<Answer, QueryError> {
                self.0.borrow_mut().push(within);
                self.ask(a)
            }
        }
        let dir = scratch("recallclock");
        let path = transcript_file(&dir, "Understood.");
        let store = Recalls(RefCell::new(vec![]));
        let thread = after_compaction_in(&scratch("recallclock-state"), None, Client::ClaudeCode,
            &payload(&path, json!({"source": "compact"})), &store);
        assert!(thread.is_some(), "the thread comes back");
        let told = store.0.borrow();
        assert_eq!(1, told.len(), "the recall was asked through the limited ask");
        assert!(told[0] <= crate::safety::TOTAL_DEADLINE - crate::safety::ANSWER_RESERVE,
            "and was never told it could take longer than the clock allows: {told:?}");
    }

    // ---- before something is attributed to him ---------------------------------------------

    #[test]
    fn only_a_sentence_in_quotation_marks_beside_who_said_it_is_an_attribution() {
        let said = "He said \"we need the complete transcript in the store\" and then moved on.";
        assert_eq!(vec!["we need the complete transcript in the store".to_string()], attributed_quotes(said));

        assert!(attributed_quotes("The doc calls it \"the complete transcript lane\" throughout.").is_empty(),
            "a quotation with nobody said to have spoken it is not an attribution");
        assert!(attributed_quotes("He said \"no cap\" there.").is_empty(), "a phrase is not a sentence");

        let block = "In his words:\n> \"No size cap. Just compression. Keep it local.\"\nNext.";
        assert_eq!(vec!["No size cap. Just compression. Keep it local.".to_string()], attributed_quotes(block));
    }

    #[test]
    fn words_he_never_said_are_named_back_once() {
        let dir = scratch("nameback");
        let path = transcript_file(&dir, "He said \"we should rewrite everything in Rust tonight\" earlier.");
        let state = scratch("nameback-state");
        let store = Stub {
            seen: RefCell::new(vec![]),
            verify: Some(json!({"checked": true, "found": false})),
            text: None,
        };
        let first = name_back_in(&state, None, Client::ClaudeCode, &payload(&path, json!({"stop_hook_active": false})), &store, soon());
        match first {
            Some(crate::safety::Outcome::Emitted(s)) => {
                assert!(s.contains("block"), "{s}");
                assert!(s.contains("rewrite everything in Rust"), "the sentence is named: {s}");
            }
            other => panic!("expected a block naming the quote: {other:?}"),
        }
        let again = name_back_in(&state, None, Client::ClaudeCode, &payload(&path, json!({"stop_hook_active": false})), &store, soon());
        assert!(again.is_none(), "named once; the same sentence never holds the stop twice: {again:?}");
    }

    #[test]
    fn words_he_did_say_a_lane_that_could_not_check_and_a_retry_are_never_named() {
        let dir = scratch("nameback-quiet");
        let path = transcript_file(&dir, "He said \"we should rewrite everything in Rust tonight\" earlier.");
        let p = payload(&path, json!({"stop_hook_active": false}));

        let found = Stub { seen: RefCell::new(vec![]), verify: Some(json!({"checked": true, "found": true})), text: None };
        assert!(name_back_in(&scratch("q1"), None, Client::ClaudeCode, &p, &found, soon()).is_none(), "he did say it");

        let cannot = Stub { seen: RefCell::new(vec![]), verify: Some(json!({"checked": false, "found": false})), text: None };
        assert!(name_back_in(&scratch("q2"), None, Client::ClaudeCode, &p, &cannot, soon()).is_none(),
            "an off lane did not check, and not found would be a lie");

        let unfound = Stub { seen: RefCell::new(vec![]), verify: Some(json!({"checked": true, "found": false})), text: None };
        let retry = payload(&path, json!({"stop_hook_active": true}));
        assert!(name_back_in(&scratch("q3"), None, Client::ClaudeCode, &retry, &unfound, soon()).is_none(), "a retry is never held again");
        assert!(unfound.seen.borrow().is_empty(), "and the engine is not even asked");
    }

    // ---- before a compaction (28h S15, D40) -----------------------------------------------------

    /// Long enough that a test of something else never meets it.
    const TEST_BUDGET: std::time::Duration = std::time::Duration::from_secs(30);

    /// The story list the agent writes before a compaction, for session `s-1` (the tests' session).
    fn write_stories(state: &Path, text: &str) {
        std::fs::create_dir_all(state).unwrap();
        std::fs::write(stories_file(state, "s-1"), text).unwrap();
    }

    fn pre_compact(path: &str) -> String {
        payload(path, json!({"hook_event_name": "PreCompact", "trigger": "manual"}))
    }

    /// An engine that is up but refuses what it is sent.
    struct Refusing(RefCell<usize>);
    impl Store for Refusing {
        fn ask(&self, _: Value) -> Result<Answer, QueryError> {
            Ok(Answer::Nothing)
        }
        fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
            *self.0.borrow_mut() += 1;
            Err(QueryError::Unreachable("connection refused".into()))
        }
    }

    #[test]
    fn only_the_before_compaction_event_is_one() {
        assert!(is_pre_compact(&pre_compact("/x")));
        assert!(!is_pre_compact(&payload("/x", json!({"hook_event_name": "Stop"}))));
        assert!(!is_pre_compact(&payload("/x", json!({}))), "a payload with no event is a turn end, as before");
        assert!(!is_pre_compact("not json"));
    }

    #[test]
    fn before_a_compaction_every_unsaved_window_is_stored_as_a_compaction_capture_and_the_compaction_goes_ahead() {
        let dir = scratch("pre-saved");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-saved-state");
        write_stories(&state, "the amend quantity is the total, not the remainder\n");
        let store = Stub::quiet();
        let held = before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &store, TEST_BUDGET);
        assert!(held.is_none(), "a save that completed holds nothing: {held:?}");
        let seen = store.seen.borrow();
        let appends: Vec<&Value> = seen.iter().filter(|r| r["kind"] == "transcript_append").collect();
        assert_eq!(3, appends.len(), "both windows of the transcript and the story list are in the lane: {seen:?}");
        assert!(appends.iter().all(|r| r["capture"] == "compaction"), "named for what it is: {appends:?}");
        assert_eq!("u2", appends[1]["key"]);
        assert!(appends[2]["agent"].as_str().is_some_and(|a| a.contains("STORY LIST") && a.contains("amend quantity")),
            "the list is recorded in the agent's words: {:?}", appends[2]);
        assert!(!stories_file(&state, "s-1").exists(), "and consumed, so the next compaction asks again");
    }

    #[test]
    fn a_compaction_whose_save_failed_is_held_with_a_reason_that_says_what_to_do() {
        let dir = scratch("pre-failed");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-failed-state");
        let refusing = Refusing(RefCell::new(0));
        let held = before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &refusing, TEST_BUDGET)
            .expect("the engine took nothing, so the compaction is held");
        assert!(held.contains("not fully saved"), "{held}");
        assert!(held.contains("connection refused"), "the cause is named: {held}");
        assert!(held.contains("run the compaction again"), "and what to do: {held}");
    }

    #[test]
    fn a_transcript_that_cannot_be_read_holds_the_compaction_too() {
        let state = scratch("pre-unreadable-state");
        let held = before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact("/no/such/transcript.jsonl"), &Stub::quiet(), TEST_BUDGET);
        assert!(held.is_some_and(|r| r.contains("could not be read")), "nothing was saved because nothing was read");
    }

    #[test]
    fn the_third_failed_save_in_a_row_lets_the_compaction_through_and_a_good_save_resets_the_count() {
        let dir = scratch("pre-bound");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-bound-state");
        let signals = scratch("pre-bound-signals");
        let down = Refusing(RefCell::new(0));
        let ask = |store: &dyn Store| before_compaction_in(&state, Some(&signals), Client::ClaudeCode, &pre_compact(&path), store, TEST_BUDGET);
        assert!(ask(&down).is_some(), "first refusal");
        assert!(ask(&down).is_some(), "second refusal");
        assert!(ask(&down).is_none(), "the third attempt goes ahead: a broken engine does not freeze the session");
        let log = std::fs::read_to_string(signals.join("outcomes.log")).unwrap_or_default();
        assert!(log.contains("transcript-precompact-given-up"), "and the log says it gave up: {log}");
        // The count starts again after that, and a save that works clears it.
        assert!(ask(&down).is_some(), "counted afresh");
        write_stories(&state, "nothing worth storing");
        assert!(ask(&Stub::quiet()).is_none(), "the engine is back: saved, nothing held");
        assert!(ask(&down).is_some() && ask(&down).is_some(), "the good save reset the count to zero");
    }

    #[test]
    fn a_lane_switched_off_on_this_deployment_does_not_hold_a_compaction() {
        struct Off;
        impl Store for Off {
            fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
                Ok(json!({"appended": "disabled"}))
            }
        }
        let dir = scratch("pre-off");
        let path = transcript_file(&dir, "Understood.");
        let held = before_compaction_in(&scratch("pre-off-state"), None, Client::ClaudeCode, &pre_compact(&path), &Off, TEST_BUDGET);
        assert!(held.is_none(), "there is nowhere to save into, so nothing to hold for: {held:?}");
    }

    #[test]
    fn a_second_attempt_resumes_where_the_first_stopped() {
        let dir = scratch("pre-resume");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-resume-state");
        let store = Stub::quiet();
        before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &store, TEST_BUDGET);
        store.seen.borrow_mut().clear();
        before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &store, TEST_BUDGET);
        let seen = store.seen.borrow();
        assert_eq!(1, seen.len(), "only the window the stamp names, which may have grown: {seen:?}");
    }

    #[test]
    fn a_save_that_ran_out_of_time_holds_the_compaction() {
        // The windows not reached are still unsaved, so this is not a save that completed.
        struct SlowAsk;
        impl Store for SlowAsk {
            fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
                std::thread::sleep(std::time::Duration::from_millis(120));
                Ok(json!({"appended": "stored"}))
            }
        }
        let dir = scratch("pre-slow");
        let mut lines = vec![];
        for i in 0..6 {
            lines.push(json!({"type": "user", "uuid": format!("u{i}"), "timestamp": "2026-10-17T09:00:00Z",
                "message": {"role": "user", "content": format!("message number {i} of the session")}}));
            lines.push(json!({"type": "assistant", "uuid": format!("a{i}"), "message": {"content": [
                {"type": "text", "text": format!("answer {i}")}]}}));
        }
        let path = dir.join("slow.jsonl");
        std::fs::write(&path, lines.iter().map(Value::to_string).collect::<Vec<_>>().join("\n")).unwrap();
        let held = before_compaction_in(
            &scratch("pre-slow-state"), None, Client::ClaudeCode,
            &pre_compact(&path.to_string_lossy()), &SlowAsk, std::time::Duration::from_millis(400),
        );
        assert!(held.is_some_and(|r| r.contains("ran out of time")), "an incomplete save is not a saved one");
    }

    #[test]
    fn a_stamp_the_read_cannot_find_means_part_of_the_transcript_was_not_reached_and_the_next_try_is_clean() {
        let dir = scratch("pre-gap");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-gap-state");
        // The last window stored was one the read does not hold (it scrolled out of reach).
        std::fs::write(stamp_file(&state, "s-1"), "a-window-that-is-gone").unwrap();
        let store = Stub::quiet();
        let held = before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &store, TEST_BUDGET);
        assert!(held.is_some_and(|r| r.contains("beyond what could be read")), "the gap is named, not passed as saved");
        assert_eq!(2, store.seen.borrow().iter().filter(|r| r["kind"] == "transcript_append").count(),
            "what was read is still stored");
        write_stories(&state, "nothing worth storing");
        let again = before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &store, TEST_BUDGET);
        assert!(again.is_none(), "and the stamp moved, so the next attempt meets no gap: {again:?}");
    }

    #[test]
    fn each_session_has_its_own_count_of_refusals() {
        let dir = scratch("pre-sessions");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-sessions-state");
        let down = Refusing(RefCell::new(0));
        let other = payload(&path, json!({"hook_event_name": "PreCompact", "session_id": "s-other"}));
        let ask = |p: &str| before_compaction_in(&state, None, Client::ClaudeCode, p, &down, TEST_BUDGET);
        assert!(ask(&pre_compact(&path)).is_some());
        assert!(ask(&pre_compact(&path)).is_some());
        assert!(ask(&other).is_some(), "the other session's first failure is its first: one session's refusals are not another's");
    }

    #[test]
    fn a_payload_naming_no_session_goes_ahead_and_says_so_in_the_log() {
        let signals = scratch("pre-nosession-signals");
        let held = before_compaction_in(
            &scratch("pre-nosession-state"), Some(&signals), Client::ClaudeCode,
            r#"{"hook_event_name":"PreCompact"}"#, &Stub::quiet(), TEST_BUDGET,
        );
        assert!(held.is_none());
        let log = std::fs::read_to_string(signals.join("outcomes.log")).unwrap_or_default();
        assert!(log.contains("transcript-precompact-no-session"), "{log}");
    }

    /// What the start after a compaction hands back for session `s-1`.
    fn after(state: &Path, path: &str, store: &dyn Store) -> String {
        after_compaction_in(state, None, Client::ClaudeCode, &payload(path, json!({"source": "compact"})), store).unwrap_or_default()
    }

    #[test]
    fn a_saved_transcript_with_no_story_list_is_not_held_and_the_list_is_asked_for_after_the_compaction() {
        let dir = scratch("pre-nolist");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-nolist-state");
        let held = before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &Stub::quiet(), TEST_BUDGET);
        assert!(held.is_none(), "a missing list holds nothing: {held:?}");
        let asked = after(&state, &path, &Stub::quiet());
        assert!(asked.contains(&stories_file(&state, "s-1").display().to_string()), "it names where to write it: {asked}");
        assert!(asked.contains("nothing worth storing"), "and that an empty session may say so: {asked}");
        assert!(!after(&state, &path, &Stub::quiet()).contains(".stories"), "asked once for one compaction");
    }

    #[test]
    fn an_empty_story_file_is_no_story_list() {
        let dir = scratch("pre-emptylist");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-emptylist-state");
        write_stories(&state, "  \n");
        assert!(before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &Stub::quiet(), TEST_BUDGET).is_none());
        assert!(after(&state, &path, &Stub::quiet()).contains(".stories"), "and it is still asked for");
    }

    #[test]
    fn a_list_recorded_before_the_compaction_is_not_asked_for_again() {
        let dir = scratch("pre-had-list");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-had-list-state");
        write_stories(&state, "a lesson");
        assert!(before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &Stub::quiet(), TEST_BUDGET).is_none());
        assert!(!after(&state, &path, &Stub::quiet()).contains(".stories"));
    }

    #[test]
    fn a_list_written_after_the_compaction_is_recorded_at_the_end_of_a_turn() {
        let dir = scratch("turn-list");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("turn-list-state");
        write_stories(&state, "a gate that blocks a compaction can freeze a session");
        let store = Stub::quiet();
        capture_current_in(&state, None, Client::ClaudeCode, &payload(&path, json!({})), &store);
        let seen = store.seen.borrow();
        assert!(seen.iter().any(|r| r["agent"].as_str().is_some_and(|a| a.contains("STORY LIST") && a.contains("freeze a session"))), "{seen:?}");
        assert!(!stories_file(&state, "s-1").exists(), "consumed once the engine took it");
    }

    #[test]
    fn a_story_list_the_engine_would_not_take_holds_nothing_and_is_kept_for_the_next_try() {
        struct TakesWindowsRefusesList;
        impl Store for TakesWindowsRefusesList {
            fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, a: Value) -> Result<Value, QueryError> {
                if a["key"].as_str().is_some_and(|k| k.starts_with("stories-")) {
                    Err(QueryError::Unreachable("refused".into()))
                } else {
                    Ok(json!({"appended": "stored"}))
                }
            }
        }
        let dir = scratch("pre-listrefused");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-listrefused-state");
        write_stories(&state, "a lesson");
        let held = before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &TakesWindowsRefusesList, TEST_BUDGET);
        assert!(held.is_none(), "{held:?}");
        assert!(stories_file(&state, "s-1").exists(), "the file stays, so the next try sends it again");
    }

    #[test]
    fn a_lane_switched_off_asks_for_no_story_list() {
        struct Off;
        impl Store for Off {
            fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
                Ok(json!({"appended": "disabled"}))
            }
        }
        let dir = scratch("pre-offlist");
        let path = transcript_file(&dir, "Understood.");
        let held = before_compaction_in(&scratch("pre-offlist-state"), None, Client::ClaudeCode, &pre_compact(&path), &Off, TEST_BUDGET);
        assert!(held.is_none(), "nowhere to record it, so none is demanded: {held:?}");
    }

    #[test]
    fn a_lane_that_answers_disabled_to_the_list_asks_for_none_and_keeps_the_file() {
        // Asked directly: through the whole hold the lane's off state is learned from the first
        // window sent, and the list is never reached.
        struct Off;
        impl Store for Off {
            fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
                Ok(json!({"appended": "disabled"}))
            }
        }
        let state = scratch("pre-listoff-state");
        write_stories(&state, "a lesson");
        let missing = story_list_missing(&state, None, Client::ClaudeCode, "s-1", &Off, soon());
        assert!(missing.is_none(), "{missing:?}");
        assert!(stories_file(&state, "s-1").exists(), "nothing was recorded, so the file is not consumed");
    }

    /// An engine that answers every ask with one fixed answer, for the answers the real engine can send.
    struct Says(fn() -> Result<Value, QueryError>);
    impl Store for Says {
        fn ask(&self, _: Value) -> Result<Answer, QueryError> {
            Ok(Answer::Nothing)
        }
        fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
            (self.0)()
        }
    }

    /// The list is offered to `engine`; the answer is whether the list was taken (None) or why not.
    fn list_offered_to(engine: &Says, tag: &str) -> (Option<String>, bool) {
        let state = scratch(tag);
        write_stories(&state, "a lesson");
        let missing = story_list_missing(&state, None, Client::ClaudeCode, "s-1", engine, soon());
        (missing, stories_file(&state, "s-1").exists())
    }

    #[test]
    fn a_list_the_engine_answers_failed_to_is_not_taken_and_the_file_is_kept() {
        let (missing, kept) = list_offered_to(&Says(|| Ok(json!({"appended": "failed", "enabled": true}))), "list-failed");
        assert!(missing.is_some_and(|m| m.contains("failed")), "a failed save holds, and says what the engine said");
        assert!(kept, "the list waits for the next try");
    }

    #[test]
    fn a_list_the_engine_answers_nothing_known_to_is_not_taken_and_the_file_is_kept() {
        for (tag, answer) in [("list-missing", json!({"enabled": true})), ("list-unknown", json!({"appended": "queued"})), ("list-notext", json!({"appended": 7}))] {
            let state = scratch(tag);
            write_stories(&state, "a lesson");
            struct Fixed(Value);
            impl Store for Fixed {
                fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                    Ok(Answer::Nothing)
                }
                fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
                    Ok(self.0.clone())
                }
            }
            let missing = story_list_missing(&state, None, Client::ClaudeCode, "s-1", &Fixed(answer.clone()), soon());
            assert!(missing.is_some(), "{answer} is not the engine's word that it stored the list");
            assert!(stories_file(&state, "s-1").exists(), "{answer}: the list is kept");
        }
    }

    #[test]
    fn an_answer_carrying_an_error_does_not_take_the_list() {
        let (missing, kept) = list_offered_to(&Says(|| Ok(json!({"error": "the store is closed"}))), "list-error");
        assert!(missing.is_some() && kept);
        let (missing, kept) = list_offered_to(
            &Says(|| Err(QueryError::ToolRefused { code: "INVALID_PARAMETER".into(), message: "no session".into() })),
            "list-refused",
        );
        assert!(missing.is_some() && kept, "a refusing engine already held, and still does");
    }

    #[test]
    fn every_answer_the_engine_gives_for_a_stored_turn_takes_the_list() {
        for word in ["stored", "duplicate", "completed"] {
            let state = scratch(&format!("list-{word}"));
            write_stories(&state, "a lesson");
            struct Word(&'static str);
            impl Store for Word {
                fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                    Ok(Answer::Nothing)
                }
                fn ask_value(&self, _: Value) -> Result<Value, QueryError> {
                    Ok(json!({"appended": self.0, "enabled": true}))
                }
            }
            let missing = story_list_missing(&state, None, Client::ClaudeCode, "s-1", &Word(word), soon());
            assert!(missing.is_none(), "{word}: {missing:?}");
            assert!(!stories_file(&state, "s-1").exists(), "{word}: the list is consumed");
        }
    }

    #[test]
    fn a_list_the_engine_answers_failed_to_holds_nothing_and_is_kept() {
        struct ListFails;
        impl Store for ListFails {
            fn ask(&self, _: Value) -> Result<Answer, QueryError> {
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, a: Value) -> Result<Value, QueryError> {
                let list = a["key"].as_str().is_some_and(|k| k.starts_with("stories-"));
                Ok(json!({"appended": if list { "failed" } else { "stored" }}))
            }
        }
        let dir = scratch("pre-listfails");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-listfails-state");
        write_stories(&state, "a lesson");
        let held = before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &ListFails, TEST_BUDGET);
        assert!(held.is_none(), "{held:?}");
        assert!(stories_file(&state, "s-1").exists(), "kept for the next try");
    }

    #[test]
    fn a_window_the_engine_answers_failed_to_holds_the_compaction_and_is_not_stamped_as_saved() {
        let dir = scratch("pre-winfails");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-winfails-state");
        let held = before_compaction_in(
            &state,
            None,
            Client::ClaudeCode,
            &pre_compact(&path),
            &Says(|| Ok(json!({"appended": "failed"}))),
            TEST_BUDGET,
        );
        assert!(held.is_some_and(|m| m.contains("not fully saved")), "a window the engine could not write holds");
        assert!(!stamp_file(&state, "s-1").exists(), "and the stamp does not move past it");
    }

    #[test]
    fn a_story_list_is_not_asked_for_when_no_time_is_left() {
        let state = scratch("pre-listlate-state");
        write_stories(&state, "a lesson");
        let store = Stub::quiet();
        let past = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let missing = story_list_missing(&state, None, Client::ClaudeCode, "s-1", &store, past);
        assert!(missing.is_some_and(|m| m.contains("ran out of time")));
        assert!(store.seen.borrow().is_empty(), "no ask is made past the deadline");
        assert!(stories_file(&state, "s-1").exists(), "and the list waits for the next try");
    }

    #[test]
    fn the_same_list_sent_twice_has_the_same_key_and_a_different_list_a_different_one() {
        let dir = scratch("pre-listkey");
        let path = transcript_file(&dir, "Understood.");
        let key_of = |text: &str, tag: &str| {
            let state = scratch(tag);
            write_stories(&state, text);
            let store = Stub::quiet();
            before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &store, TEST_BUDGET);
            let seen = store.seen.borrow();
            seen.iter().find(|r| r["key"].as_str().is_some_and(|k| k.starts_with("stories-"))).unwrap()["key"].as_str().unwrap().to_string()
        };
        assert_eq!(key_of("one lesson", "pre-listkey-a"), key_of("one lesson", "pre-listkey-b"));
        assert_ne!(key_of("one lesson", "pre-listkey-c"), key_of("another lesson", "pre-listkey-d"));
    }

    #[test]
    fn a_story_list_the_engine_never_took_is_kept_after_a_give_up() {
        let dir = scratch("pre-stale");
        let path = transcript_file(&dir, "Understood.");
        let state = scratch("pre-stale-state");
        let down = Refusing(RefCell::new(0));
        write_stories(&state, "a list the engine never took");
        let ask = || before_compaction_in(&state, None, Client::ClaudeCode, &pre_compact(&path), &down, TEST_BUDGET);
        assert!(ask().is_some() && ask().is_some());
        assert!(ask().is_none(), "the third attempt goes ahead");
        assert!(stories_file(&state, "s-1").exists(), "and the list waits to be recorded when the engine is back");
    }

}
