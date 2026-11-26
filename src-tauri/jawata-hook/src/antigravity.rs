//! Antigravity's (`agy`) events, as an adapter around the SAME roles (28h z68, z61).
//!
//! Every rule reads Claude Code's payload and transcript shapes, so agy's are restated in them, judged by the same code
//! ([`crate::pipeline::run_for`]), and the answer is written in agy's dialect by [`crate::emit`].
//!
//! **Measured against agy 1.5.17, 2026-11-26; every line below rests on it.**
//!
//! | event | what a hook can do there | role |
//! |---|---|---|
//! | `SessionStart` (once per new conversation, subagents too) | add text | primer |
//! | `PreInvocation` (before EVERY model call) | add text | prompt, and whatever is held |
//! | `PreToolUse` | refuse; add nothing to a call it lets through | guard, tool recall |
//! | `PostToolUse` | nothing | observer |
//! | `Stop` | `{"decision":"continue","reason":…}` | stop gate |
//!
//! agy reads ANY object a hook prints as an answer: `{}` or an empty decision REFUSES a call, `"allow"` approves it past agy's own
//! permission rules, a field it does not know fails the hook, and a non-zero exit refuses. A pass is said by printing nothing.
//!
//! So what the tool recall and the observer say is HELD in a file and given at the next `PreInvocation`, which is the next time the model
//! reads anything. agy has no event before a compaction and no start that follows one, so those two jobs of the Claude Code roles have no
//! place here.
//!
//! A subagent's conversation is the one with no typed words (`lastUserInput` empty): it gets no primer, prompt role or stop gate, as
//! Claude Code fires none of those for a subagent; its tool calls are guarded, recalled and observed like any.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::antigravity_log as log;
use crate::config::HookConfig;
use crate::emit::Emission;
use crate::pipeline::{run_for, Store};
use crate::roles::{Client, Role};
use crate::safety::{Outcome, SilenceReason};

/// The client name the deploy writes into `hook_config.json`.
pub const CLIENT: &str = "antigravity";

/// agy's own folder under the home: its skills, rules, subagents and artifacts, which it reads and writes as Claude Code does `.claude`.
pub(crate) const OWN_FOLDER: &str = ".gemini";

/// The folder beside the binary this adapter keeps its own files in; the undeploy removes it.
const STATE_DIR: &str = "state";

/// How much of agy's transcript is restated: the reader looks back from the end.
const SOURCE_TAIL_BYTES: u64 = 8 * 1024 * 1024;

/// A file of a conversation not touched for this long is removed when a new conversation starts.
const STATE_KEPT: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 60 * 60);

/// The words the stop gate leaves for the agent to fill in, which only the hook can know here.
const TRANSCRIPT_PLACEHOLDER: &str = "<this session's transcript path>";

struct Event<'a> {
    raw: Value,
    conversation: String,
    typed: String,
    state: &'a Path,
}

impl Event<'_> {
    fn subagent(&self) -> bool {
        self.typed.is_empty()
    }

    fn source(&self) -> Option<String> {
        let path = self.raw.get("transcriptPath")?.as_str()?;
        crate::pipeline::read_tail(path, SOURCE_TAIL_BYTES).ok()
    }

    fn file(&self, kind: &str) -> PathBuf {
        self.state.join(kind).join(format!("{}.jsonl", crate::pipeline::sanitize_session(&self.conversation)))
    }

    /// The transcript restated and written where the rules, and the stop gate's judge, can read it.
    fn transcript(&self, still_running: bool) -> Option<PathBuf> {
        let restated = log::restate(&self.source()?, self.subagent(), still_running);
        let path = self.file("transcripts");
        std::fs::create_dir_all(path.parent()?).ok()?;
        let part = path.with_extension(format!("part{}", std::process::id()));
        // The person's conversation, tool answers included: readable by this user only.
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&part).ok()?.write_all(restated.as_bytes()).ok()?;
        std::fs::rename(&part, &path).ok()?;
        Some(path)
    }

    /// A payload in the shape the roles read.
    fn payload(&self, transcript: Option<&Path>, more: Value) -> String {
        let mut payload = json!({
            "session_id": self.conversation,
            "cwd": self.raw.get("cwd").and_then(Value::as_str).unwrap_or_default(),
        });
        if let Some(path) = transcript {
            payload["transcript_path"] = json!(path);
        }
        if let Some(map) = more.as_object() {
            for (key, value) in map {
                payload[key.as_str()] = value.clone();
            }
        }
        payload.to_string()
    }

    /// Text for the model that this event cannot carry, kept for the next one that can.
    fn hold(&self, body: &str) {
        let path = self.file("held");
        let Some(dir) = path.parent() else { return };
        let _ = std::fs::create_dir_all(dir);
        let line = Value::String(body.to_string()).to_string() + "\n";
        if let Ok(mut file) = std::fs::OpenOptions::new().append(true).create(true).open(path) {
            let _ = file.write_all(line.as_bytes());
        }
    }

    /// What is held, once. Renamed before it is read, so a line held while this reads is not lost with it.
    fn take_held(&self) -> Vec<String> {
        let path = self.file("held");
        let taken = path.with_extension(format!("taken{}", std::process::id()));
        if std::fs::rename(&path, &taken).is_err() {
            return Vec::new();
        }
        let text = std::fs::read_to_string(&taken).unwrap_or_default();
        let _ = std::fs::remove_file(&taken);
        text.lines().filter_map(|l| serde_json::from_str::<String>(l).ok()).collect()
    }

    /// Whether the newest typed message has not been given to the prompt role yet; claims it.
    fn new_message(&self) -> bool {
        let Some(step) = self.source().as_deref().and_then(log::last_typed_step) else {
            return self.raw.get("invocationNum").and_then(Value::as_u64) == Some(0);
        };
        let path = self.file("prompted");
        if std::fs::read_to_string(&path).is_ok_and(|seen| seen.trim() == step.to_string()) {
            return false;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(path, step.to_string());
        true
    }
}

/// The text of an injection, when the outcome is one.
fn injected_body(outcome: &Outcome) -> Option<String> {
    let Outcome::Emitted(rendered) = outcome else { return None };
    let v: Value = serde_json::from_str(rendered).ok()?;
    v["injectSteps"][0]["systemMessage"]["systemMessage"].as_str().map(str::to_string)
}

/// For the events that can add nothing: text is held, a refusal goes through.
fn held(event: &Event, outcome: Outcome) -> Outcome {
    match injected_body(&outcome) {
        Some(body) => {
            event.hold(&body);
            Outcome::Silent(SilenceReason::PassedThrough)
        }
        None => outcome,
    }
}

fn prune(state: &Path) {
    for kind in ["transcripts", "held", "prompted"] {
        for entry in std::fs::read_dir(state.join(kind)).into_iter().flatten().flatten() {
            let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age > STATE_KEPT);
            if old {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}

/// The call of a tool event, under the roles' names.
fn call_of(raw: &Value) -> Option<(String, Value)> {
    let call = raw.get("toolCall")?;
    Some(log::restate_call(call.get("name")?.as_str()?, call.get("args")?))
}

/// Which calls a role is asked about: the matchers the Claude Code deploy writes, on the restated names.
fn asked_about(role: Role, tool: &str) -> bool {
    let engine = tool.starts_with("mcp__jawata");
    match role {
        Role::Guard => tool.starts_with("mcp__") || matches!(tool, "Bash" | "Read" | "Write" | "Edit"),
        Role::ToolRecall => engine || matches!(tool, "Write" | "Edit"),
        Role::Observer => engine || matches!(tool, "Bash" | "Read" | "Write" | "Edit"),
        _ => false,
    }
}

/// One hook event of agy's, with the adapter's files under `state`.
fn run_in(state: &Path, role: Role, config: &HookConfig, payload: &str, store: &dyn Store) -> Outcome {
    let raw: Value = match serde_json::from_str(payload) {
        Ok(v) => v,
        Err(e) => return Outcome::Silent(SilenceReason::PayloadUnreadable(e.to_string())),
    };
    let text = |key: &str| raw.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
    let (conversation, typed) = (text("conversationId"), text("lastUserInput"));
    let event = Event { conversation, typed, state, raw };
    let run = |restated: String| run_for(Client::Antigravity, role, config, &restated, store);
    let of_a_subagent = || Outcome::Silent(SilenceReason::NotThisLanesMoment("a subagent's conversation".into()));

    match role {
        Role::Guard | Role::ToolRecall | Role::Observer => {
            let Some((tool, input)) = call_of(&event.raw).filter(|(tool, _)| asked_about(role, tool)) else {
                return Outcome::Silent(SilenceReason::PassedThrough);
            };
            let transcript = event.transcript(false);
            let outcome = run(event.payload(transcript.as_deref(), json!({ "tool_name": tool, "tool_input": input })));
            if role == Role::Guard {
                outcome
            } else {
                held(&event, outcome)
            }
        }
        Role::Primer => {
            if event.subagent() {
                return of_a_subagent();
            }
            prune(state);
            let transcript = event.transcript(false);
            run(event.payload(transcript.as_deref(), json!({ "source": "startup" })))
        }
        Role::UserPrompt => {
            let mut bodies = event.take_held();
            let mut silent = Outcome::Silent(SilenceReason::PassedThrough);
            if !event.subagent() && event.new_message() {
                let transcript = event.transcript(false);
                let outcome = run(event.payload(transcript.as_deref(), json!({ "prompt": event.typed })));
                match injected_body(&outcome) {
                    Some(body) => bodies.insert(0, body),
                    None => silent = outcome,
                }
            }
            if bodies.is_empty() {
                return silent;
            }
            let all = Emission::Context { event: "PreInvocation", body: bodies.join("\n\n") };
            crate::emit::render(Client::Antigravity, &all).map_or(silent, Outcome::Emitted)
        }
        Role::Stop => {
            if event.subagent() {
                return of_a_subagent();
            }
            // old copies go at the end of a turn too, so they do not wait for a new conversation to be pruned
            prune(state);
            let still_running = event.raw.get("fullyIdle").and_then(Value::as_bool) == Some(false);
            let again = event.raw.get("executionNum").and_then(Value::as_u64).unwrap_or(0) > 0;
            let transcript = event.transcript(still_running);
            let outcome = run(event.payload(transcript.as_deref(), json!({ "stop_hook_active": again })));
            match (outcome, transcript) {
                (Outcome::Emitted(rendered), Some(path)) => {
                    // Inside a JSON string, so the path is put in as one.
                    let escaped = Value::String(path.to_string_lossy().into_owned()).to_string();
                    Outcome::Emitted(rendered.replace(TRANSCRIPT_PLACEHOLDER, escaped.trim_matches('"')))
                }
                (outcome, _) => outcome,
            }
        }
    }
}

/// One hook event of agy's, as the deployed binary meets it.
pub(crate) fn run(role: Role, config: &HookConfig, payload: &str, store: &dyn Store) -> Outcome {
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join(STATE_DIR)));
    match beside {
        Some(state) => run_in(&state, role, config, payload, store),
        None => Outcome::Silent(SilenceReason::NotConfigured),
    }
}

/// Takes on the agent's place before the call is judged.
///
/// agy starts a hook in the folder of `hooks.json`, not in the agent's, and sets no project variable: the roles' rules resolve relative
/// paths against the working directory and take the launch project from `CLAUDE_PROJECT_DIR`. Without this the containment rule has no
/// project and refuses the person's own files. For the one-shot hook process only: it changes process-wide state.
pub fn enter(payload: &str) {
    let Ok(raw) = serde_json::from_str::<Value>(payload) else { return };
    if let Some(cwd) = raw.get("cwd").and_then(Value::as_str) {
        let _ = std::env::set_current_dir(cwd);
    }
    if let Some(project) = raw.get("workspacePaths").and_then(|w| w.get(0)).and_then(Value::as_str) {
        std::env::set_var("CLAUDE_PROJECT_DIR", project);
    }
}
