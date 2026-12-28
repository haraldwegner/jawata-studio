//! The pipeline: role → cue → query → emit, driven by the table.
//!
//! One function, taking everything it needs as arguments, so the whole flow is
//! testable without a client, a resident, or a process exit. `main` is then a
//! thin shell: arm the watchdog, gather the real inputs, call this, exit.
//!
//! Every branch that ends without emitting returns a
//! [`SilenceReason`](crate::safety::SilenceReason). That is the invariant
//! Stage 8's log depends on, and the reason the return type is not an
//! `Option`.

#[cfg(test)]
use crate::testdir::TestDir;

use crate::config::HookConfig;
use crate::emit::{self, Emission};
use crate::query::{self, Answer, Endpoint, QueryError};
use crate::roles::{Availability, Client, Role};
use crate::safety::{Outcome, SilenceReason};

/// How the store is reached. Injected so the pipeline can be driven with a
/// stub — a hook whose only test needs a live JVM is a hook nobody tests.
pub trait Store {
    fn ask(&self, arguments: serde_json::Value) -> Result<Answer, QueryError>;

    /// How many hires of the engine are running right now (28h z20). A store that cannot be asked counts none, which is
    /// the old behaviour and the safe direction: a stop is held, not let through, on a number that could not be read.
    fn hires_running(&self) -> usize {
        0
    }

    /// The STRUCTURED answer, for the one caller that needs more than the
    /// rendered line: the recall gate reads `entries[].symbol` to tell a record
    /// anchored at the member from one anchored at its package, and the text
    /// line carries no anchor.
    ///
    /// A required method, not a defaulted one. A default returning "not
    /// supported" would let a Store implementation look complete while the gate
    /// silently never fires against it — the hollow-shape failure this codebase
    /// has already paid for once.
    fn ask_value(&self, arguments: serde_json::Value) -> Result<serde_json::Value, QueryError>;

    /// [`Store::ask`] that will not wait longer than `within`; see [`Store::ask_value_within`].
    fn ask_within(
        &self,
        arguments: serde_json::Value,
        within: std::time::Duration,
    ) -> Result<Answer, QueryError> {
        let _ = within;
        self.ask(arguments)
    }

    /// [`Store::ask_value`] that will not wait longer than `within`, for a job that is not the
    /// answer (a record, a check) and must leave the hook time to print what it has decided.
    /// The default asks without the limit, which is right for a store that answers at once.
    fn ask_value_within(
        &self,
        arguments: serde_json::Value,
        within: std::time::Duration,
    ) -> Result<serde_json::Value, QueryError> {
        let _ = within;
        self.ask_value(arguments)
    }
}

/// The real one.
pub struct LiveStore(pub Endpoint, pub Option<String>);

impl Store for LiveStore {
    fn hires_running(&self) -> usize {
        let mut own = self.0.clone();
        own.timeout = own.timeout.min(std::time::Duration::from_millis(800));
        // The hook sends no session id, so as itself it would be told only of plans nobody owns: it asks for every session's (z20).
        let ask = |endpoint: &query::Endpoint| {
            query::call_tool(endpoint, "plan_steps", serde_json::json!({"all": true}))
                .map(|answer| hires_running_in(&answer))
                .unwrap_or(0)
        };
        // 28h D58 (a): a hire can run in any workspace's engine; all are asked at once, within the same time limit.
        let engines = self.1.as_deref().map(|routes| engines_in(routes, own.timeout)).unwrap_or_default();
        if engines.is_empty() {
            return ask(&own);
        }
        std::thread::scope(|scope| {
            let asked: Vec<_> = engines.iter().map(|engine| scope.spawn(|| ask(engine))).collect();
            asked.into_iter().map(|answer| answer.join().unwrap_or(0)).sum()
        })
    }

    fn ask(&self, mut arguments: serde_json::Value) -> Result<Answer, QueryError> {
        with_budget(&mut arguments, self.0.timeout);
        query::ask(&self.0, arguments)
    }

    fn ask_value(&self, mut arguments: serde_json::Value) -> Result<serde_json::Value, QueryError> {
        with_budget(&mut arguments, self.0.timeout);
        query::ask_value(&self.0, arguments)
    }

    fn ask_within(
        &self,
        mut arguments: serde_json::Value,
        within: std::time::Duration,
    ) -> Result<Answer, QueryError> {
        let mut endpoint = self.0.clone();
        endpoint.timeout = endpoint.timeout.min(within);
        with_budget(&mut arguments, endpoint.timeout);
        query::ask(&endpoint, arguments)
    }

    fn ask_value_within(
        &self,
        mut arguments: serde_json::Value,
        within: std::time::Duration,
    ) -> Result<serde_json::Value, QueryError> {
        let mut endpoint = self.0.clone();
        endpoint.timeout = endpoint.timeout.min(within);
        with_budget(&mut arguments, endpoint.timeout);
        query::ask_value(&endpoint, arguments)
    }
}

/// Every workspace's engine, as the studio's routes file names them; none when there is no file to read.
fn engines_in(routes: &str, timeout: std::time::Duration) -> Vec<query::Endpoint> {
    let Ok(text) = std::fs::read_to_string(routes) else { return Vec::new() };
    let parsed: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    parsed["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            Some(query::Endpoint { url: w["url"].as_str()?.to_string(), token: w["token"].as_str()?.to_string(), timeout })
        })
        .collect()
}

/// How many hires of the engine are running, read from the answer of `plan_steps` (28h z20): the engine's own count
/// `hiresRunning` when it gives one (28h-bugfixes H20 (a): a lead waiting for its hires has no plan with an open step, so
/// no row), else each plan listed with `inFlight: true`, which has a hire working on it right now.
pub fn hires_running_in(answer: &serde_json::Value) -> usize {
    if let Some(count) = answer.get("hiresRunning").and_then(|n| n.as_u64()) {
        return count as usize;
    }
    answer
        .get("pending")
        .and_then(|p| p.as_array())
        .map(|plans| plans.iter().filter(|p| p.get("inFlight").and_then(|v| v.as_bool()) == Some(true)).count())
        .unwrap_or(0)
}

/// Margin for the round trip itself — request, JSON, response — so the store's
/// deadline fires with time left for its answer to reach us.
pub const BUDGET_MARGIN_MILLIS: u64 = 300;

/// Floor, mirroring the engine's own: below this a healthy read would be cut off
/// and a working store reported as an outage.
const BUDGET_FLOOR_MILLIS: u64 = 200;

/// Tell the store OUR deadline (jawata-mcp#37).
///
/// The engine bounds a retrieval and answers `KNOWLEDGE_UNAVAILABLE` when the
/// budget blows — but its default budget is 15 seconds, and this hook gives up
/// at 1500 ms. Without this, a wedged store still produced an anonymous
/// transport timeout here and the typed answer arrived ten times too late to be
/// read: the fix existed and its consumer could never see it.
///
/// Injected HERE rather than at each call site, so a caller cannot forget it —
/// a capability that three production sites turned off by picking the shorter
/// constructor is this repository's own recorded lesson.
fn with_budget(arguments: &mut serde_json::Value, timeout: std::time::Duration) {
    let budget = (timeout.as_millis() as u64)
        .saturating_sub(BUDGET_MARGIN_MILLIS)
        .max(BUDGET_FLOOR_MILLIS);
    if let Some(map) = arguments.as_object_mut() {
        map.insert("budget_ms".into(), serde_json::json!(budget));
    }
}

/// Run one hook invocation.
pub fn run(role: Role, config: &HookConfig, payload: &str, store: &dyn Store) -> Outcome {
    let client = match config.client() {
        Ok(c) => c,
        Err(reason) => return Outcome::Silent(reason),
    };
    // 28h z68, z61: agy speaks its own hook shapes; the adapter restates them and comes back through `run_for`.
    if client == Client::Antigravity {
        return crate::antigravity::run(role, config, payload, store);
    }
    run_for(client, role, config, payload, store)
}

/// One role for one client, on a payload in the shape the rules read.
pub(crate) fn run_for(client: Client, role: Role, config: &HookConfig, payload: &str, store: &dyn Store) -> Outcome {
    let Some(spec) = crate::roles::spec(role, client) else {
        return Outcome::Silent(SilenceReason::RoleAbsentOnClient);
    };
    if matches!(spec.availability, Availability::Absent { .. }) {
        return Outcome::Silent(SilenceReason::RoleAbsentOnClient);
    }

    match role {
        // The guard decides locally and never asks: it must answer while the
        // resident is down, and a guard that asked and failed open would leak
        // exactly the calls it exists to deny.
        Role::Guard => guard(client, payload),
        // Sprint 28g S21 — a session that starts AFTER A COMPACTION also gets the discussion back:
        // every window the transcript still holds is stored, and the last things he said ride on
        // top of the primer. Any other start asks the engine nothing extra.
        Role::Primer => {
            // 28h z170: after a compaction the context no longer holds what the recall showed, so it may be shown again.
            if payload_says_compact(payload) {
                if let (Some(state), Some(session)) = (crate::state::current(), session_id_in(payload)) {
                    crate::shownmemo::forget(&state, &session);
                }
            }
            let base = primer(client, config, store);
            match crate::transcript::after_compaction(client, payload, store) {
                None => base,
                Some(thread) => match base {
                    Outcome::Emitted(rendered) => {
                        Outcome::Emitted(prepend_context(client, &rendered, &thread))
                    }
                    Outcome::Silent(_) => emit_body(client, Role::Primer, thread),
                },
            }
        }
        // Stage 4: the recall gate runs BEFORE the ordinary injection, and only
        // on ToolRecall — a tool call about a symbol is the one event where the
        // store's answer can be checked against the call's own subject. In
        // Observe mode (the shipping default) it records what it WOULD have
        // held and falls through; only in Block mode does it stop the call.
        // Sprint 28g D40a — THE CATALOGUER'S OWN CALL GETS NOTHING, and it short-circuits
        // the WHOLE arm rather than only the injection at the end of it.
        //
        // The first version suppressed the ordinary recall alone and its test failed, which
        // is how the arm's real shape surfaced: the recall GATE runs first and asks the store
        // about the same member before the injection is ever reached. Every one of the four
        // steps here is keyed to a symbol the describing call names — and a crawl names one
        // per unit, so each unit paid for the lot.
        Role::ToolRecall if is_writing_call(payload) => Outcome::Silent(
            SilenceReason::NotThisLanesMoment(
                "a call that writes knowledge brings back none: a describing call writes a member's job, and a save or a change \
                 of an entry is not a question; the crawl and a step of many saves paid for it per call"
                    .into(),
            ),
        ),
        Role::ToolRecall => match recall_gate(client, config, payload, store) {
            Some(outcome) => outcome,
            // Sprint 28f Stage 8 D2 — THE AREA, on first opening a file in a package.
            //
            // Tried BEFORE the recall and returning in its own right, because the two
            // answer different questions: the recall says what is known about a symbol,
            // the area says what the part of the codebase you have just entered is FOR.
            // Opening an unfamiliar package is worth that once; the eleventh file in it
            // is not, so it fires once per package per session.
            // Sprint 28f Stage 8 D3 — the duplicate gate, on a WRITE rather than a
            // read. It goes before the area because the two are disjoint by
            // construction (one fires on an edit, one on a Read) and because a write
            // is the more consequential moment: the area is worth saying once when
            // you arrive somewhere, and this is worth saying before you add to it.
            None => match dup_gate(client, config, payload, store) {
                Some(outcome) => outcome,
                None => match area_on_open(client, payload, store) {
                    Some(outcome) => outcome,
                    None => recall(role, client, payload, store, None),
                },
            },
        },
        Role::UserPrompt => {
            // His word is the only grant, and this is the only place it is
            // readable: the Stop event carries no prompt. Noted before the
            // recall so a payload that fails to yield cues still records it —
            // the grant is not conditional on the store having anything to say.
            let mode = note_autonomy_from_prompt(payload);
            // With a line waiting, the recall gets a BUDGET rather than free
            // rein: it may spend 800 ms starting cue attempts, plus at most one
            // attempt's own timeout — comfortably inside the 4 s watchdog.
            // Without a line (no session), nothing waits and nothing is capped.
            let deadline = mode
                .as_ref()
                .map(|_| std::time::Instant::now() + std::time::Duration::from_millis(800));
            // 28h-bugfixes 2e W6 (row 28hb-248): the line is the person's mode of the main chat. A hire's
            // program runs this hook on the hire's brief, and "Do what THIS message asks and stop there"
            // ended hired workers after their first step. In a process the engine started for a hire the
            // line is not put into the context; the prompt is noted and the recall budgeted as before.
            let mode = mode.filter(|_| crate::hire::plan().is_none());
            // Sprint 28g S22 — NO CODE MAP ON A TYPED MESSAGE. Ruling 1, his words: "We are
            // talking about jobs in the discussions, never about code itself." The 28f build
            // asked the code lane on every typed message and always returned eight rows, the
            // pile the signed spec had ruled out. The agent asks the code lane by job when the
            // talk turns to functionality; this arm asks the lessons and nothing else.
            let extras: Vec<String> = [mode].into_iter().flatten().collect();
            match (extras, recall(role, client, payload, store, deadline)) {
                (e, out) if e.is_empty() => out,
                // The extra blocks ride ON TOP of whatever the recall said…
                (e, Outcome::Emitted(rendered)) => {
                    Outcome::Emitted(prepend_context(client, &rendered, &e.join("\n\n")))
                }
                // …and they do NOT depend on the recall saying anything. The
                // store being silent, unreachable or empty is a fact about the
                // store; the grant's state is a fact about this session, and
                // tying the second to the first would make the synchronisation
                // vanish exactly when the resident is down — a dependency
                // nothing about the grant justifies.
                (e, Outcome::Silent(_)) => {
                    emit_body(client, Role::UserPrompt, e.join("\n\n"))
                }
            }
        }
        // Sprint 28c: the autonomy signal, finally supplied. This line read
        // `Autonomy::Unknown` since Sprint 26, which made Rule B — "do not stop
        // when autonomy is granted and nothing is armed" — unreachable in the
        // shipped binary: it never fired in 267 recorded stops, while twenty
        // tests exercising `Granted` all passed. The rule was built, covered and
        // never given its input.
        Role::Stop => {
            // Sprint 28h S15 (D40): the client's before-a-compaction event is delivered to this
            // role's binary (one boundary role, two events), and it is NOT a turn end: the stop
            // gate judges nothing here. The transcript is saved first and a failed save holds the
            // compaction.
            if crate::transcript::is_pre_compact(payload) {
                return match crate::transcript::before_compaction(client, payload, store) {
                    Some(reason) => match crate::emit::render(client, &crate::emit::Emission::StopDecision { reason }) {
                        Some(rendered) => Outcome::Emitted(rendered),
                        None => Outcome::Silent(SilenceReason::CannotInject),
                    },
                    None => Outcome::Silent(SilenceReason::StopAllowed),
                };
            }
            let autonomy = crate::pipeline::session_autonomy(payload);
            let decided = stop_gate(client, payload, autonomy, store);
            // Sprint 28g S21 — the discussion lane, after the gate has decided and whatever it
            // decided: the window that just ended is stored, and a stop that is not already being
            // held checks the words it attributes to him. A capture changes nothing the gate said.
            crate::transcript::capture_current(client, payload, store);
            match decided {
                Outcome::Emitted(_) => decided,
                other => crate::transcript::name_back(client, payload, store).unwrap_or(other),
            }
        }
        // Sprint 28b D8: the ported observer arm (outcome capture, slip trail)
        // — no longer the stub that read as a dead channel.
        Role::Observer => {
            let observed = crate::observer::observe(client, payload, Some(config));
            // Sprint 28g S23 O1/O2 — the call after a halt carries the rule once, as a reminder. Only
            // where the client can receive one: taking it on a client that cannot inject would use
            // it up unseen.
            let can_inject = crate::roles::spec(Role::Observer, client).is_some_and(|s| s.can_inject);
            let reminder = if can_inject {
                config.state_dir().zip(session_id_in(payload)).and_then(|(st, s)| crate::watch::take_reminder(&st, &s))
            } else {
                None
            };
            let observed = match (reminder, observed) {
                (None, other) => other,
                (Some(line), Outcome::Emitted(rendered)) => {
                    Outcome::Emitted(prepend_context(client, &rendered, &line))
                }
                (Some(line), Outcome::Silent(_)) => emit_body(client, Role::Observer, line),
            };
            // Sprint 28g S21 — small dated steps while work goes on: at most one capture in two
            // minutes per session, so a long unattended stretch is never one unsaved block.
            crate::transcript::capture_on_cadence(client, payload, store);
            observed
        }
    }
}

/// The guard. Reads the command out of the payload and answers locally.
///
/// A payload it cannot read resolves to ALLOW, never to silence: on Cursor
/// this hook runs under `failClosed: true`, so emitting nothing is itself a
/// block on the user's command. "I could not tell" must therefore be an
/// explicit allow, which is the opposite of the default everywhere else in
/// this binary — and is why it is written down here.
/// Tools that CHANGE something, as opposed to reading it.
///
/// The same question `Turn::changed_code` asks, plus the two ways a commit or a
/// release actually happens here — a shell command and a file write. Reading is
/// never refused: answering him often requires it. Which of the ENGINE's tools
/// change code is the engine's own flag, read from the vendored surface
/// (`crate::surface`), under whichever spelling the client gives the name.
fn is_mutating_tool(tool: &str) -> bool {
    crate::editing_rules::current().is_ok_and(|r| r.is_editing_tool(tool)) || tool == "Bash" || crate::surface::changes_code(tool)
}

/// `Some(reason)` when this call would turn an answer into a launch pad.
///
/// Two conditions, both read from the transcript rather than inferred from
/// anything the agent says about itself: the window was opened by HIS OWN
/// message (not a harness notification, not our own push), and a substantial
/// answer has ALREADY been emitted inside it. The tool call now arriving is
/// therefore the turn-around.
///
/// SILENT WHEN IT CANNOT SEE. No transcript, an unreadable one, a window he did
/// not open — all return `None`. A guard that refuses on missing evidence would
/// block every session whose transcript it failed to read, which is a worse
/// failure than the one it prevents.
fn answering_then_working(payload: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(payload).ok()?;
    let path = v.get("transcript_path").and_then(|p| p.as_str())?;
    let text = read_tail(path, TRANSCRIPT_TAIL_BYTES).ok()?;
    let turn = crate::stop::read_turn(&text).ok()?;
    if !turn.human_window || !turn.answered_substantially {
        return None;
    }
    // A SUBAGENT'S WINDOW IS NOT HIS WINDOW. The premise of this whole rule is
    // that his own message opened the turn; in a sidechain the opening message
    // is the parent agent's prompt, and he is not reading any of it. Left in,
    // the one-shot reset below cannot end the refusal either — clearing
    // `answered_substantially` buys one call, and the subagent's next paragraph
    // sets it again, with no human message able to close the window.
    //
    // Measured 2026-09-04 on an architect seat run: SIX refusals in one
    // sidechain, all on read-only shell commands, and the seat reported its
    // gates NOT RUN. A seat that cannot verify is this product breaking its own
    // discipline, which is a worse outcome than any commit this rule prevents.
    if turn.sidechain {
        return None;
    }
    Some(format!(
        "{}, NOT ANSWER THEN WORK. He is in this window \
         — his own message opened it — and this turn has already emitted an \
         answer of {}+ characters. A change now is the turn-around he named: \
         \"You are not working on a plan but talking with me -> Hence, don't \
         turn around and work on something.\" If this IS the work he asked for, \
         make the change BEFORE the answer and let the answer be last. \
         Tool-based reads (Read, searches, MCP queries) are never refused here; \
         shell commands count as writes, because a commit is one. This refusal \
         fires ONCE per window: proceeding past it is permitted and on the \
         record — v3.17.5 repeated it and deadlocked a dispatch whose own \
         protocol required the answer first.",
        crate::stop::TURNAROUND_MARKER,
        crate::stop::ANSWER_LENGTH
    ))
}

/// The guard, framed by the observer's rule tier (Sprint 28g S23). The call is recorded first, so
/// the window counts every call the guard was asked about; the rule tier may halt it, then the
/// guard's own rules decide; and WHAT WAS DECIDED is recorded against the call afterwards. No
/// model is hired for the person's own conversation (28h D57 (d)): watching hired workers is the
/// engine's, against the instructions each was given.
fn guard(client: Client, payload: &str) -> Outcome {
    guard_in(crate::state::current(), client, payload)
}

/// The guard with the state folder named: production passes the process's, a test passes its own.
fn guard_in(state: Option<crate::state::StateDir>, client: Client, payload: &str) -> Outcome {
    let watched = watch_begin(state.as_ref(), payload);
    let outcome = match watched.as_ref().and_then(|w| w.halt.as_ref()) {
        Some(finding) => {
            emit_observer_signal("observer-halt", finding.class.name());
            emit_permission(client, false, finding.correction.clone())
        }
        None => guard_rules_in(state, client, payload),
    };
    if let Some(w) = &watched {
        crate::watch::end(&w.ticket, is_denial(&outcome));
    }
    outcome
}

/// Did this outcome refuse the call?
fn is_denial(outcome: &Outcome) -> bool {
    match outcome {
        Outcome::Emitted(s) => serde_json::from_str::<serde_json::Value>(s).is_ok_and(|v| {
            v["hookSpecificOutput"]["permissionDecision"] == "deny" || v["permission"] == "deny" || v["decision"] == "deny"
        }),
        Outcome::Silent(_) => false,
    }
}

/// Is this tool the agent program's own shell? Claude names it `Bash` and Cursor names it `Shell`.
/// jawata's own shell tool is `shell` in Cursor and `mcp__jawata-<server>__shell` in Claude Code.
/// The `jawata-author:` declaration and the duplicate declaration are made in that shell, so both
/// must be read from any of these names; otherwise a Cursor-brained main could never declare a reason.
/// A foreign server's `__shell` is not a shell: only the `mcp__jawata-` prefix is recognised.
/// MEASURED 2026-12-02 (cursor-agent 2026.11.19): Cursor hands a hook an MCP tool as `MCP:<tool>`
/// with no server in the name, so jawata's own shell arrives as `MCP:shell`. The payload names no
/// server, so another server's tool called `shell` cannot be told apart in that spelling.
fn is_shell_tool(tool: &str) -> bool {
    if tool.eq_ignore_ascii_case("Bash") || tool.eq_ignore_ascii_case("Shell") || tool == "MCP:shell" {
        return true;
    }
    let lower = tool.to_ascii_lowercase();
    // `mcp__jawata__shell` is the server registered as plain `jawata` (the managed service id);
    // `mcp__jawata-<server>__shell` is one registered per workspace. Anything else after `jawata`
    // (`mcp__jawatax__shell`) is another server.
    match lower.strip_prefix("mcp__jawata") {
        Some(rest) => rest == "__shell" || (rest.starts_with('-') && rest.ends_with("__shell")),
        None => false,
    }
}

/// Why this call is refused because it writes a file a running hire holds, given the engine's list
/// of what is held (`None` where this process was told of none). Only the agent program's own
/// editors are judged: a read names a path too, and reading a held file harms nobody.
fn held_denial(tool: &str, payload: &str, listing: Option<&str>) -> Option<String> {
    // Claude's editors, and Cursor's under the names it gives them.
    if !matches!(tool, "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "StrReplace" | "EditNotebook" | "Delete") {
        return None;
    }
    let path = edit_path_in(payload)?;
    let holder = crate::held::holder_in(listing?, &path)?;
    Some(crate::held::refusal(&path, &holder))
}

/// The guard's own rules, with the state folder named: production passes the process's, a test passes its own.
fn guard_rules_in(state: Option<crate::state::StateDir>, client: Client, payload: &str) -> Outcome {
    // THE EDIT HALF, FIRST. Sprint 28's binary read only a shell command and
    // never looked at which tool fired, so a front-door `Edit` of a `.java`
    // file went through unblocked — caught by the 3.7.3 dogfood, and the reason
    // this role was reverted to its script for months. A guard that enforces
    // half its contract is the failure this whole sprint exists to end.
    if let Some(tool) = tool_name_in(payload) {
        // D46: ONLY HIS TYPED COMMAND SWITCHES AUTOCONTINUE. An agent calling the Skill tool with
        // either name would produce the same wrapper the harness writes for a typed command, so
        // the call is refused here, before it can run. The switch belongs to the person typing.
        if tool.eq_ignore_ascii_case("Skill") {
            if let Some(name) = autocontinue_skill_in(payload) {
                return emit_permission(
                    client,
                    false,
                    format!(
                        "ONLY HIS TYPED COMMAND SWITCHES AUTOCONTINUE. '{name}' is not yours to run: \
                         the hook records the grant when the person types /autocontinue or \
                         /autocontinue-off, and cannot tell a Skill call of yours from his typing. \
                         Carry on without it."
                    ),
                );
            }
        }
        // 28hb-85 (K28): A FILE A RUNNING HIRE HOLDS IS NOT MAIN'S TO CHANGE. With autocontinue off main
        // changes code itself, and a hire started before the switch, or a reviewer hired beside it, may
        // still be running; two writers of one file undo each other. The engine names what is held only
        // to the brain it started as a chat's principal, so no other session is judged here.
        if let Some(refused) = held_denial(&tool, payload, crate::held::listing().as_deref()) {
            return emit_permission(client, false, refused);
        }
        // Sprint 28g S22 — A SHELL COMMAND CARRYING `jawata-duplicate:` OR `jawata-distinct:` IS
        // HOW AN AGENT ANSWERS THE DUPLICATE GATE. A write has no field to say it in, so the
        // declaration is made in a command and recorded for the session; the next write the gate
        // would have refused consumes it. The command is then judged like any other command.
        // 28h-bugfixes H18: recorded BEFORE the author branch below, which returns: a command that
        // declared both had its duplicate answer dropped, and the held write stayed held.
        if is_shell_tool(&tool) {
            note_duplicate_declaration(state.as_ref(), payload);
        }
        // A Bash command declaring `jawata-author:` OPENS the window rather
        // than being judged by it — authoring new code is not a refactor, and
        // the declaration is the audit trail.
        if is_shell_tool(&tool) && payload.contains(crate::guard::AUTHOR_DECLARATION) {
            let reason = after_marker(payload, crate::guard::AUTHOR_DECLARATION);
            match crate::editgate::parse_declaration(&reason) {
                // D2: a reason that names a tool and no failure has nothing to put on the record.
                crate::editgate::Declaration::Incomplete { tool } => {
                    return emit_permission(
                        client,
                        false,
                        format!(
                            "A DECLARATION THAT NAMES NO FAILURE - '{tool}:' says a tool is involved and not \
                             what it did. Say what happened (at least {} words), e.g. \
                             '{} {tool}: refused the move with SYMBOL_NOT_FOUND on an anonymous class'. \
                             The declaration then covers ONE edit that {tool} would have done.",
                            crate::editgate::MIN_FAILURE_WORDS,
                            crate::guard::AUTHOR_DECLARATION,
                        ),
                    )
                }
                crate::editgate::Declaration::Exception { tool, failure } => {
                    if let (Some(home), Some(session)) = (state.clone(), session_id_in(payload)) {
                        crate::editgate::open_exception(&home, &session, tool, &failure);
                        // The ledger: the failure is on the record where the next session reads it.
                        if let Some(dir) = state.as_ref().map(|s| s.path().to_path_buf()) {
                            crate::observer::emit_signal(&dir, "edit-exception-declared", &format!("{tool}: {failure}"));
                        }
                        // A reason of this shape is also authoring as far as every OTHER edit goes.
                        crate::editgate::open_window(&home, &session, &reason);
                    }
                }
                crate::editgate::Declaration::Authoring => {
                    if let (Some(home), Some(session)) = (state.clone(), session_id_in(payload)) {
                        crate::editgate::open_window(&home, &session, &reason);
                    }
                }
            }
            return emit_permission(client, true, String::new());
        }
        if let Some(path) = edit_path_in(payload) {
            // 28h z122, the second half: a `Write` over an existing .java file has its old half on disk. Read it,
            // and every run of lines that differs is a text pair judged below like an Edit's. A file that cannot be
            // read as text, or a call with no text, is not compared and keeps the declaration.
            let exists = std::path::Path::new(&path).exists();
            let mut on_disk = if exists { crate::editgate::OnDisk::Unread } else { crate::editgate::OnDisk::Nothing };
            let mut against_disk: Vec<(String, String)> = Vec::new();
            if exists && tool.eq_ignore_ascii_case("Write") && crate::editgate::rules_bind(&tool, &path) {
                if let (Ok(disk), Some(content)) = (std::fs::read_to_string(&path), crate::editgate::written_content(payload)) {
                    against_disk = crate::editgate::pairs_against(&disk, &content);
                    on_disk = crate::editgate::OnDisk::Compared;
                }
            }
            // D1: an edit that PERFORMS a refactoring a tool performs is refused by name - inside
            // an authoring window too, because the window is how forty-seven of them got through.
            if crate::editgate::rules_bind(&tool, &path) {
                // S14 (D24): a `Write` has no old text, so it is judged as a whole new file, which is
                // boilerplate when it is a test skeleton typed by hand.
                let written = crate::editgate::written_content(payload)
                    .filter(|_| tool.eq_ignore_ascii_case("Write"))
                    .and_then(|content| crate::editshape::classify_new_file(&content));
                let shapes = crate::editgate::edit_pairs(payload)
                    .into_iter()
                    .chain(against_disk)
                    // An old text inside a comment of the file is prose, whatever its words look like (28h-bugfixes z200).
                    .filter(|(old, _)| !old_text_in_comment(&path, old))
                    .filter_map(|(old, new)| crate::editshape::classify(&old, &new))
                    .chain(written);
                for shape in shapes {
                    let home = state.clone();
                    let session = session_id_in(payload);
                    if let crate::editgate::EditVerdict::Denied(reason) = crate::editgate::judge_shaped(
                        &shape,
                        &path,
                        home.as_ref(),
                        session.as_deref(),
                        crate::editgate::shape_check_enabled(),
                    ) {
                        return emit_permission(client, false, reason);
                    }
                }
            }
            let window_open = match (state.clone(), session_id_in(payload)) {
                (Some(home), Some(session)) => crate::editgate::window_is_open(&home, &session),
                _ => false,
            };
            match crate::editgate::judge_edit(&tool, &path, payload, window_open, on_disk) {
                crate::editgate::EditVerdict::Denied(reason) => {
                    return emit_permission(client, false, reason)
                }
                crate::editgate::EditVerdict::Allowed(_) => {
                    return emit_permission(client, true, String::new())
                }
                crate::editgate::EditVerdict::NotApplicable => {}
            }
        }
    }
    // DON'T TURN AROUND AND WORK — Harald, 2026-08-30, on the failure this
    // refuses: *"in a conversation is the other way round. You are not working
    // on a plan but talking with me -> Hence, don't turn around and work on
    // something."*
    //
    // WHY IT LIVES HERE AND NOT AT THE STOP GATE. The stop gate fires when the
    // turn is over: it can report a commit made mid-conversation, it cannot
    // prevent one. A control that must stop something from happening, built on
    // a channel that only runs afterwards, is the shape this project's own
    // architecture rules say to refuse — so it sits before the tool call, where
    // refusing still means something. Measured 2026-08-30 23:01:44: a commit
    // landed in his repository while he was mid-question, and the gate's record
    // for that window already read `NotGranted`.
    //
    // WRITES ONLY. Reading files to ANSWER him is exactly right and happened
    // several times that evening; it is turning the answer into a launch pad
    // that is refused.
    if let Some(tool) = tool_name_in(payload) {
        if is_mutating_tool(&tool) {
            if let Some(reason) = answering_then_working(payload) {
                return emit_permission(client, false, reason);
            }
        }
    }


    let command = command_in(payload).unwrap_or_default();

    // The dev-machine guards, folded in at v4.1.6. Two of the four police
    // PATHS rather than shell syntax, so they see the command AND the file a
    // reading or editing tool is about to touch — a containment rule that
    // watched only Bash would be satisfied while Read walked out of the
    // workspace.
    // studio#43: stamp when this command started, so the POST side has an
    // honest lower bound for "changed by THIS command". It happens before any
    // verdict because it is a fact about the command rather than about the
    // decision — and a denied command changes nothing, so a bound left behind
    // by one costs a scan that finds nothing.
    if let (Some(state), Some(session)) = (state.as_ref(), session_id_in(payload)) {
        crate::javawatch::stamp_command_start(state, &session);
    }

    let mut scan = command.clone();
    if let Some(path) = edit_path_in(payload) {
        scan.push(' ');
        scan.push_str(&path);
    }
    // agy keeps its own skills, rules and subagents in a folder under the home, as the other clients keep theirs in one the rule knows.
    let own_folders: &[&str] = if client == Client::Antigravity { &[crate::antigravity::OWN_FOLDER] } else { &[] };
    if let crate::guard::Verdict::Deny { reason } = crate::local::judge_payload(&scan, own_folders) {
        return emit_permission(client, false, reason);
    }
    // z129 (a): the try-first rule for the agent's OWN Grep, Glob and Read tools. A shell search over
    // (28h-bugfixes 4.6.30: after the workspace check, so a read outside the workspace is refused for that, not sent to jawata first.)
    // .java is refused unless it declares `jawata-fallback:`; the same search by the agent's own tool
    // passed unjudged. A shell command that declares it opens a one-use record, which the next refused
    // own read consumes.
    if let Some(tool) = tool_name_in(payload) {
        if is_shell_tool(&tool) {
            if let Some(cmd) = command_in(payload) {
                if cmd.contains(crate::guard::FALLBACK_DECLARATION) {
                    if let (Some(home), Some(session)) = (state.clone(), session_id_in(payload)) {
                        let reason = after_marker(&cmd, crate::guard::FALLBACK_DECLARATION);
                        crate::oneshot::open(&home, &session, "own-read", &[reason.as_str()]);
                    }
                }
            }
        }
        if ["Grep", "Glob", "Read"].iter().any(|n| tool.eq_ignore_ascii_case(n)) {
            let input = parse_payload(payload)
                .ok()
                .and_then(|v| v.get("tool_input").cloned())
                .unwrap_or(serde_json::Value::Null);
            let home = state.clone();
            let session = session_id_in(payload);
            let window = match (&home, &session) {
                (Some(h), Some(s)) => crate::editgate::window_is_open(h, s),
                _ => false,
            };
            let inline = payload.contains(crate::guard::FALLBACK_DECLARATION) || window;
            if let crate::guard::Verdict::Deny { reason } = crate::guard::judge_own_read(&tool, &input, inline) {
                let consumed = match (&home, &session) {
                    (Some(h), Some(s)) => crate::oneshot::take(h, s, "own-read", |_| true).is_some(),
                    _ => false,
                };
                if !consumed {
                    return emit_permission(client, false, reason);
                }
            }
        }
    }
    // One question where there were two. "Which repository" and "does the output
    // survive" used to be separate text rules; the bracket cannot be invoked without
    // an absolute directory, so the working-directory rule RETIRED with it instead of
    // being policed beside it.
    let capture = crate::local::unbracketed_gate(&command);
    let verdict = crate::guard::judge(&command);
    // D35: every full-suite attempt leaves one line — what it was, whether it was let
    // through, and the reason it declared — so the cadence can be READ afterwards. It is
    // written BEFORE the capture rule can return: a plain unbracketed `--full` is the
    // commonest refused attempt and used to leave no line at all.
    if let Some(runner) = crate::guard::full_suite_in(&command) {
        let (kind, reason) = crate::guard::suite_declaration_in(&command);
        let allowed = capture.is_none() && matches!(verdict, crate::guard::Verdict::Allow);
        emit_gate_signal(
            crate::cadence::SIGNAL,
            &crate::cadence::detail(allowed, kind, &reason, &runner),
        );
    }
    if let Some(crate::guard::Verdict::Deny { reason }) = capture {
        return emit_permission(client, false, reason);
    }
    let emission = match verdict {
        crate::guard::Verdict::Allow => Emission::Permission {
            allowed: true,
            reason: String::new(),
        },
        crate::guard::Verdict::Deny { reason } => Emission::Permission { allowed: false, reason },
    };
    permission_outcome(client, &emission)
}

/// A permission as this client is told it. agy is told nothing for a pass, which is not a channel that failed.
fn permission_outcome(client: Client, emission: &Emission) -> Outcome {
    match emit::render(client, emission) {
        Some(rendered) => Outcome::Emitted(rendered),
        None if matches!(emission, Emission::Permission { allowed: true, .. }) => Outcome::Silent(SilenceReason::PassedThrough),
        None => Outcome::Silent(SilenceReason::CannotInject),
    }
}

#[cfg(test)]
thread_local! {
    /// A test points the observer's signals at a directory of its own; unset, a test writes none.
    pub(crate) static TEST_SIGNAL_DIR: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// The observer's KPI signals, written where every other signal is written. Under `cargo test`
/// they go to the directory the test named (this thread's), or nowhere: a test that drives a halt
/// through `run` must not write it into the developer's real log, where the counts
/// (`observer-kpi`) would include halts no agent ever made.
fn emit_observer_signal(signal: &str, detail: &str) {
    #[cfg(test)]
    {
        if let Some(dir) = TEST_SIGNAL_DIR.with(|d| d.borrow().clone()) {
            crate::observer::emit_signal(&dir, signal, detail);
        }
    }
    #[cfg(not(test))]
    emit_gate_signal(signal, detail);
}

/// What the observer made of one call before the guard's own rules saw it.
struct Watched {
    ticket: crate::watch::Ticket,
    halt: Option<crate::watch::Finding>,
}

/// Tier 1 of the observer on one call: record it, judge it, and say whether it halts.
///
/// A payload whose tool cannot be named is not watched: the guard that follows answers it, and
/// an observer that halts on what it cannot read turns every odd payload into a refusal.
fn watch_begin(state: Option<&crate::state::StateDir>, payload: &str) -> Option<Watched> {
    if !crate::watch::enabled() {
        return None;
    }
    let tool = tool_name_in(payload)?;
    let text = command_in(payload).or_else(|| edit_path_in(payload)).unwrap_or_default();
    let background = parse_payload(payload)
        .ok()
        .and_then(|v| v.get("tool_input")?.get("run_in_background")?.as_bool())
        .unwrap_or(false);
    let state = state?;
    let session = session_id_in(payload).unwrap_or_default();
    let (ticket, watched) = crate::watch::begin(state, &session, crate::watch::CallView::new(&tool, &text, background));
    let halt = match watched {
        crate::watch::Watched::Halt(finding) => Some(finding),
        crate::watch::Watched::Pass => None,
    };
    Some(Watched { ticket, halt })
}

/// Render one permission decision. Shared by the edit half and the shell half
/// so both speak the client's dialect through exactly one code path.
fn emit_permission(client: Client, allowed: bool, reason: String) -> Outcome {
    permission_outcome(client, &Emission::Permission { allowed, reason })
}

/// The autocontinue command a Skill call names, if it names one. The skill's name arrives under
/// `tool_input` as `skill` (also read as `name` and `command`), with or without a leading slash
/// or a `plugin:` prefix; both commands are matched, on the final segment.
fn autocontinue_skill_in(payload: &str) -> Option<String> {
    let value = parse_payload(payload).ok()?;
    let input = value.get("tool_input").unwrap_or(&value);
    let named = ["skill", "name", "command"].into_iter().find_map(|k| input.get(k)?.as_str())?;
    let last = named.trim().trim_start_matches('/').rsplit(':').next()?.to_ascii_lowercase();
    matches!(last.as_str(), "autocontinue" | "autocontinue-off").then(|| last)
}

/// Which tool fired, from either client's payload shape.
pub(crate) fn tool_name_in(payload: &str) -> Option<String> {
    let value: serde_json::Value = parse_payload(payload).ok()?;
    for key in ["tool_name", "toolName", "tool"] {
        if let Some(s) = value.get(key).and_then(|v| v.as_str()) {
            return Some(s.to_string());
        }
    }
    None
}

/// The `experience` verbs that write: a call with one of them is not a question, so nothing is recalled for it (28h z170).
const WRITING_VERBS: &[&str] =
    &["describe", "record", "promote", "promote_rule", "amend_rule", "retire_rule", "delete", "set_form", "transcript_append", "decide"];

/// Whether this tool call WRITES knowledge (the cataloguer's description first, then every save).
///
/// Keyed on the VERB rather than on the tool, because `experience` carries `recall`,
/// `nominate` and `record` too and a nominee is what those are for. The tool name is matched
/// by suffix: every client prefixes it differently and the workspace's own name is in the
/// middle (`mcp__jawata-javata-dev__experience`), so a full-name match would hold for one
/// workspace and fail silently in the next.
///
/// It reads `kind` under `tool_input` AND at the top level, which is the duplicate gate's own
/// recorded lesson: one client nests the call's arguments and the other does not, and a reader
/// of only the nested shape answers "not describing" for every call from the other.
fn is_writing_call(payload: &str) -> bool {
    match tool_name_in(payload) {
        Some(tool) if tool.ends_with("experience") => {}
        _ => return false,
    }
    let Ok(value) = parse_payload(payload) else {
        return false;
    };
    let describing = [value.get("tool_input"), Some(&value)]
        .into_iter()
        .flatten()
        .filter_map(|scope| scope.get("kind").and_then(|k| k.as_str()))
        .any(|kind| WRITING_VERBS.contains(&kind));
    describing
}

/// Whether a session start follows a compaction.
fn payload_says_compact(payload: &str) -> bool {
    parse_payload(payload).is_ok_and(|v| v.get("source").and_then(|s| s.as_str()) == Some("compact"))
}

/// The file an editing tool is about to write.
pub(crate) fn edit_path_in(payload: &str) -> Option<String> {
    let value: serde_json::Value = parse_payload(payload).ok()?;
    for path in [
        &["tool_input", "file_path"][..], // Claude Code, Edit/Write/MultiEdit
        &["tool_input", "path"][..],
        // studio#41: the notebook tools name their target differently, and the
        // shell guard this replaces read this field explicitly. Without it,
        // widening the matcher to NotebookEdit/NotebookRead would fire the hook
        // and judge nothing — a guard that runs and looks at no path.
        &["tool_input", "notebook_path"][..],
        &["file_path"][..], // Cursor
        &["path"][..],
        &["notebook_path"][..],
    ] {
        let mut cursor = &value;
        let mut found = true;
        for key in path {
            match cursor.get(key) {
                Some(next) => cursor = next,
                None => {
                    found = false;
                    break;
                }
            }
        }
        if found {
            if let Some(s) = cursor.as_str() {
                return Some(s.to_string());
            }
        }
    }
    None
}

/// The session this call belongs to — the authoring window's scope.
pub(crate) fn session_id_in(payload: &str) -> Option<String> {
    let value: serde_json::Value = parse_payload(payload).ok()?;
    for key in ["session_id", "sessionId", "conversation_id"] {
        if let Some(s) = value.get(key).and_then(|v| v.as_str()) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

/// The text following a declaration marker, trimmed and capped.
///
/// Capped because it lands in a file and in the audit trail: an unbounded
/// reason from a payload is an unbounded write.
fn after_marker(payload: &str, marker: &str) -> String {
    payload
        .find(marker)
        .map(|i| &payload[i + marker.len()..])
        .map(|rest| {
            rest.split(['"', '\\', '\n'])
                .next()
                .unwrap_or("")
                .trim()
                .chars()
                .take(200)
                .collect::<String>()
        })
        .unwrap_or_default()
}

/// The shell command, from either client's payload shape.
fn command_in(payload: &str) -> Option<String> {
    let value: serde_json::Value = parse_payload(payload).ok()?;
    for path in [
        &["tool_input", "command"][..],   // Claude Code, PreToolUse/Bash
        &["command"][..],                 // Cursor, beforeShellExecution
    ] {
        let mut cursor = &value;
        let mut found = true;
        for key in path {
            match cursor.get(key) {
                Some(next) => cursor = next,
                None => {
                    found = false;
                    break;
                }
            }
        }
        if found {
            if let Some(s) = cursor.as_str() {
                return Some(s.to_string());
            }
        }
    }
    None
}

fn primer(client: Client, config: &HookConfig, store: &dyn Store) -> Outcome {
    let answer = store.ask(serde_json::json!({
        "kind": "primer", "format": "text", "limit": 12
    }));
    let heading = "JAWATA domain primer (what this codebase is about):";

    // 28h-bugfixes 2e W7 (D13 item 3 (d)): the primer of a hire's session is at most 1,000 tokens, heading included,
    // in whole rows and in the store's own order.
    let hired = crate::hire::plan().is_some();
    let answer = match answer {
        Ok(Answer::Text(text)) if hired => Ok(Answer::Text(crate::hire::capped(
            &text,
            crate::hire::PRIMER_CHARS.saturating_sub(heading.chars().count() + 1),
        ))),
        other => other,
    };

    // Sprint 28b D9: the periodic failure reminder rides the primer — the
    // session's own opening, spoken by the agent. NO pop-up exists anywhere in
    // this sprint: the user's ruling was that the main agent tells him.
    // A hire is not the agent that tells him: the reminder is not put into a hire's session, and its weekly slot is
    // not spent there (2e W7).
    let owed = config.field_dir.as_ref().filter(|_| !hired).and_then(|field_dir| {
        let dir = std::path::Path::new(field_dir);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        crate::field::reminder_due(dir, now)
            .map(|(line, _carries_question)| (dir.to_path_buf(), now, line))
    });

    let outcome = match (answer, owed.as_ref()) {
        // The store had nothing to prime with, and a reminder is owed. The
        // reminder is then the WHOLE injected context, not a heading for an
        // answer that does not exist: it used to be prepended to the heading,
        // which `finish` DISCARDS on `Nothing`, so the user was told nothing
        // (28b closing audit, F3). D9's point is that the user who never opens
        // studio still learns jawata is failing for him — an empty primer is
        // no reason to withhold that.
        (Ok(Answer::Nothing), Some((_, _, line))) => {
            emit_body(client, Role::Primer, line.clone())
        }
        // Anything else keeps the store's own outcome and its classification:
        // a query failure or a contract mismatch must stay THE reason the
        // primer was silent, because that is the dead-channel fold's
        // numerator. The reminder rides along when there is something to ride.
        (answer, Some((_, _, line))) => {
            // NO SESSION, DELIBERATELY (Stage 5): the primer is the always-on
            // domain layer, not a nominee raised about a question the agent
            // asked. Demanding a disposition for it would turn the skip signal
            // into a session-start tax and teach the token as a reflex — the
            // failure the gate's own narrowness exists to avoid.
            finish(client, Role::Primer, answer, &format!("{line}\n\n{heading}"), "")
        }
        (answer, None) => finish(client, Role::Primer, answer, heading, ""),
    };

    // Recorded ONLY on a real emission — the discipline `observer.rs` already
    // follows for the nudge. A reminder the client never saw is still OWED;
    // burning its weekly slot for an emission that never happened is exactly
    // how the user gets told nothing while the ledger says he was told.
    if let (Outcome::Emitted(_), Some((dir, now, _))) = (&outcome, &owed) {
        crate::field::record_reminded(dir, *now);
    }
    outcome
}

/// Stage 4: the recall gate's I/O half — the pure decision lives in
/// [`crate::recallgate`].
///
/// `Some(outcome)` means the gate has spoken for this call; `None` means it has
/// nothing to say and the ordinary recall injection should run. It answers
/// `None` far more often than not, and that is the design: it fires only when a
/// record's own anchor IS the symbol the call is about.
///
/// FAILS OPEN at every step. No member cue, kill switch off, store unreachable,
/// answer unusable — all `None`. A gate that blocked when the knowledge layer
/// was down would turn an outage into a work stoppage, which is worse than the
/// miss it prevents.
fn recall_gate(
    client: Client,
    config: &HookConfig,
    payload: &str,
    store: &dyn Store,
) -> Option<Outcome> {
    let mode = crate::recallgate::Mode::parse(config.recall_gate.as_deref());
    let verdict = crate::recallgate::judge(mode, payload, |cue| {
        crate::lanes::ON_RECALL_GATE.ask(
            serde_json::json!({
                "kind": "recall",
                "symbol": cue,
            }),
            |request| store.ask_value(request),
        )
    });

    match verdict {
        // Nothing to say — the ordinary injection runs.
        crate::recallgate::Verdict::Disabled
        | crate::recallgate::Verdict::NoMemberCue
        | crate::recallgate::Verdict::NoAnchoredRecord => None,

        // The agent already said what it did. Recorded, then out of the way.
        crate::recallgate::Verdict::Dispositioned { token } => {
            emit_gate_signal("recall-dispositioned", &token);
            note_disposition(&session_id_in(payload).unwrap_or_default(), &token);
            None
        }

        // The knowledge layer could not answer. Recorded as ITS OWN fact — this
        // is exactly the distinction jawata-mcp#37 built, and folding it into
        // "nothing to gate on" would throw it away at the one consumer that
        // asked for it.
        crate::recallgate::Verdict::Unavailable { why } => {
            emit_gate_signal("recall-gate-unavailable", &why);
            None
        }

        crate::recallgate::Verdict::Undispositioned { cue, summary } => match mode {
            // OBSERVE (the shipping default): record what would have been held
            // and let the call through. Promotion to Block is decided on this
            // number, not on intent.
            crate::recallgate::Mode::Observe => {
                emit_gate_signal("recall-would-block", &cue);
                None
            }
            crate::recallgate::Mode::Block => {
                emit_gate_signal("recall-blocked", &cue);
                Some(emit_body(
                    client,
                    Role::ToolRecall,
                    crate::recallgate::steering(&cue, &summary),
                ))
            }
            crate::recallgate::Mode::Off => None,
        },
    }
}

/// Sprint 28f Stage 8 D3: the duplicate gate's I/O half — the pure decision
/// lives in [`crate::dupgate`].
///
/// `Some(outcome)` means the gate has spoken for this write; `None` means it has
/// nothing to say.
///
/// # Why it hangs on `ToolRecall` and not on the guard
///
/// The guard role "decides locally and never asks", and that is load-bearing: it
/// must answer while the resident is down, and a guard that asked and failed open
/// would leak exactly the calls it exists to deny. This gate DOES ask, and fails
/// open by design, so putting it there would have traded that invariant away for
/// an advisory. `ToolRecall` already holds the store and already receives the
/// edit payloads — D6 made the experience and domain lanes go silent on a bare
/// `Edit`, and this is the lane whose moment an edit actually IS.
///
/// # It REFUSES by default (Sprint 28g S22)
///
/// The write is held until the call carries `jawata-duplicate:` or `jawata-distinct:` with a
/// reason, as the 28f spec signed. `Observe` still exists for a project that wants to measure
/// first: it shows what Block would hold and denies nothing.
fn dup_gate(
    client: Client,
    config: &HookConfig,
    payload: &str,
    store: &dyn Store,
) -> Option<Outcome> {
    dup_gate_in(crate::state::current().as_ref(), client, config, payload, store)
}

/// Record the declaration a shell command made, so the duplicate gate can consume it.
fn note_duplicate_declaration(state: Option<&crate::state::StateDir>, payload: &str) {
    let (Some(home), Some(session)) = (state, session_id_in(payload)) else { return };
    if let Some(declaration) = crate::dupgate::declaration_in_command(payload) {
        // Bound to the refusal it answers: with none pending the agent has been shown no nominee,
        // so there is nothing to answer, and the line opens nothing.
        if !crate::dupgate::open_declaration(home, &session, &declaration) {
            emit_gate_signal("duplicate-declaration-unbound", declaration.reason());
        }
    }
}

/// True when the old text lies wholly inside a comment of the file at `path` (28h-bugfixes z200). An unreadable or
/// large file is not read, so the answer is false and the edit is judged as before.
fn old_text_in_comment(path: &str, old: &str) -> bool {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() <= 2_000_000 => std::fs::read_to_string(path)
            .map(|text| crate::editshape::lies_in_comment(&text, old))
            .unwrap_or(false),
        _ => false,
    }
}

/// True when the edit has old texts and every one of them lies in a comment: nothing for the duplicate gate to ask.
fn edits_only_in_comments(path: &str, payload: &str) -> bool {
    let pairs = crate::editgate::edit_pairs(payload);
    !pairs.is_empty() && pairs.iter().all(|(old, _)| old_text_in_comment(path, old))
}

fn dup_gate_in(
    state: Option<&crate::state::StateDir>,
    client: Client,
    config: &HookConfig,
    payload: &str,
    store: &dyn Store,
) -> Option<Outcome> {
    let tool = tool_name_in(payload)?;
    let path = edit_path_in(payload)?;
    if edits_only_in_comments(&path, payload) {
        return None;
    }
    let mode = crate::dupgate::Mode::parse(config.dup_gate.as_deref());
    let verdict = crate::dupgate::judge(mode, &tool, &path, payload, |file, draft| {
        store.ask_value(serde_json::json!({
            "kind": "duplicate_check",
            "filePath": file,
            "draft": draft,
            "replacing": crate::dupgate::replaced_text(payload),
        }))
    });

    match verdict {
        crate::dupgate::Verdict::Disabled
        | crate::dupgate::Verdict::NotAJavaEdit
        | crate::dupgate::Verdict::NoDraftMethods
        | crate::dupgate::Verdict::NoNominee => None,

        // Recorded as ITS OWN fact. Folding it into "nothing to say" would throw
        // away the one distinction this sprint exists to keep.
        crate::dupgate::Verdict::Unavailable { why } => {
            emit_gate_signal("duplicate-gate-unavailable", &why);
            None
        }

        crate::dupgate::Verdict::Nominated { method, job, location, existing_known } => {
            // The agent may already have answered the refusal, in a shell command, before
            // repeating this write. The declaration is bound to the refusal, so the log can say
            // which job each reason was given about; it is consumed here, once.
            if let (Some(home), Some(session)) = (state, session_id_in(payload)) {
                if let Some((declaration, declared_about)) = crate::dupgate::take_declaration(home, &session) {
                    let about = if declared_about.is_empty() { location.clone() } else { declared_about };
                    emit_gate_signal(declaration.signal(), &format!("{about} :: {}", declaration.reason()));
                    return None;
                }
                // Refused (or shown): remember the nominee, so the declaration that answers it can
                // be bound to it.
                crate::dupgate::note_refusal(home, &session, &method, &location);
            }
            match mode {
            crate::dupgate::Mode::Observe => {
                emit_gate_signal("duplicate-nominated", &location);
                Some(emit_body(
                    client,
                    Role::ToolRecall,
                    crate::dupgate::steering(&method, &job, &location, existing_known, false),
                ))
            }
            crate::dupgate::Mode::Block => {
                emit_gate_signal("duplicate-held", &location);
                Some(emit_permission(
                    client,
                    false,
                    crate::dupgate::steering(&method, &job, &location, existing_known, true),
                ))
            }
            crate::dupgate::Mode::Off => None,
            }
        }
    }
}

/// One line in the outcomes log the observer already owns, so the gate's
/// counters live where every other signal lives rather than in a second file
/// with its own idea of the format.
fn emit_gate_signal(signal: &str, detail: &str) {
    emit_gate_signal_in(crate::state::current().as_ref(), signal, detail);
}

/// The folder the gate's signals are written into: the state folder itself. None where the hook keeps no state.
fn gate_signal_dir_in(state: Option<&crate::state::StateDir>) -> Option<std::path::PathBuf> {
    state.map(|s| s.path().to_path_buf())
}

/// `emit_gate_signal` on a named state folder, so a test can drive it.
fn emit_gate_signal_in(state: Option<&crate::state::StateDir>, signal: &str, detail: &str) {
    if let Some(dir) = gate_signal_dir_in(state) {
        crate::observer::emit_signal(&dir, signal, detail);
    }
}

/// The line the recalled rows are put into the context under.
const RECALL_HEADING: &str = "JAWATA recalled candidate prior knowledge for this topic — these are \
    NOMINEES, not vouched answers; judge whether each fits before relying on it:";

/// `deadline`: stop STARTING new cue attempts once it has passed. Set only when
/// a mode line is waiting to be emitted (see the UserPrompt arm) — the line's
/// delivery must not be hostage to store latency. Measured on v3.17.5's second
/// CI attempt, Windows only: a dead localhost port there does not refuse
/// instantly the way Linux does, so several sequential cue attempts at 1.5 s
/// each walked past the 4 s watchdog and the process died with the mode line
/// unsaid — an EMPTY emission, the exact dependency this arm claims not to
/// have. The deadline bounds the damage to ONE hanging attempt.
fn recall(
    role: Role,
    client: Client,
    payload: &str,
    store: &dyn Store,
    deadline: Option<std::time::Instant>,
) -> Outcome {
    // Stage 5: the ledger is per session, so a skip is a property of ONE
    // conversation rather than of the machine.
    let session = session_id_in(payload).unwrap_or_default();

    let cues = match cues_for(role, payload) {
        Ok(c) => c,
        Err(reason) => return Outcome::Silent(reason),
    };

    // Sprint 28f Stage 8 D6 — A FILE EDIT ALONE TRIGGERS NOTHING.
    //
    // Each lane has a MOMENT, and a tool call is not the symptom lane's. An `Edit` or a
    // `Write` carries a PATH, and a path yields content tokens, so the symptom cue fires
    // on the file's own name and asks the store what it knows about a word like
    // "importer" — a question nobody asked, answered into every edit of every file.
    //
    // What survives on a tool call is the SYMBOL cue: a payload naming `Type#member` IS a
    // precise question, and it is the recall gate's own case. Symptoms keep their moment
    // at UserPrompt, where the words are the user's rather than a filename's.
    //
    // Scoped by ROLE and not by payload shape, because the rule is about which moment
    // this is — the same path text arriving at a prompt would be the user typing it.
    // A MEMBER cue, not merely a dotted one, and the difference is the whole rule. The
    // first version kept every symbol cue on a tool call and the bare-edit test stayed
    // green: `/src/importer/Classifier.java` is dotted, so the extractor reads a type name
    // out of the FILE NAME and asks the store about it. `Type#member` is what a tool call
    // genuinely names — it is the recall gate's own case — and a path carries no `#`.
    let symbols: Vec<String> = match role {
        Role::ToolRecall => cues
            .symbols
            .iter()
            .filter(|c| c.contains('#'))
            .cloned()
            .collect(),
        _ => cues.symbols.clone(),
    };
    let symptoms: &[String] = match role {
        Role::ToolRecall => &[],
        _ => &cues.symptoms,
    };
    if symbols.is_empty() && symptoms.is_empty() {
        // NOT `StoreHadNothing`: nothing was asked, and reporting an unasked question as
        // an answer the store gave is the confusion this vocabulary exists to prevent.
        return Outcome::Silent(SilenceReason::NotThisLanesMoment(
            "a tool call with no symbol cue is not the symptom lane's moment".into(),
        ));
    }

    // Sprint 28g S22 — THE OCCASION NAMES THE LANES, from the one table in `lanes`. A typed
    // message asks the lessons; a tool call naming a member asks the lessons and what that member
    // is for. Nothing here reads a lane off the wording of a cue.
    let occasion = match role {
        Role::ToolRecall => crate::lanes::ON_TOOL_CALL,
        _ => crate::lanes::ON_TYPED_MESSAGE,
    };

    // Symbol cues first — they are precise, and they fire independently of the
    // two-token gate. Then symptoms. The FIRST answer wins; an absence falls
    // through to the next cue, which is why an observed absence must be
    // distinguishable from a failure here.
    let mut last_failure: Option<QueryError> = None;
    let mut all_shown = false;
    let mut not_for_a_hire = false;
    for (key, cue) in symbols
        .iter()
        .map(|c| ("symbol", c))
        .chain(symptoms.iter().map(|c| ("symptom", c)))
    {
        if deadline.is_some_and(|d| std::time::Instant::now() >= d) {
            // Out of budget with a mode line waiting. Reported as a FAILURE,
            // never as the store having nothing — cues were deliberately not
            // asked, and "we did not look" must stay distinguishable from
            // "we looked and found nothing".
            return Outcome::Silent(SilenceReason::QueryFailed(
                "mode-line budget spent; remaining cue attempts skipped".into(),
            ));
        }
        match occasion.ask(
            serde_json::json!({
                "kind": "recall",
                "format": "text",
                key: cue,
            }),
            |request| store.ask(request),
        ) {
            Ok(Answer::Text(text)) => {
                // Sprint 28g D8e, second defect: candidates injected into conversational
                // prompts that cannot use them. A prompt naming NO symbol has no work item to
                // apply a similarity pile to, and when the engine says nothing is anchored the
                // pile is all that is left - injected on every turn of a conversation, under a
                // heading calling the rows candidates. Treated as an absence, so the next cue
                // is tried and the run ends silent. A prompt that DOES name a symbol keeps it.
                if role == Role::UserPrompt
                    && symbols.is_empty()
                    && crate::query::is_unanchored_pile(&text)
                {
                    continue;
                }
                // 28h-bugfixes 2e W7 (D13 item 3 (c), (e)): of this answer a hire is given the rows anchored to what its
                // prompt names, on a tool call only those that record a failure, and never a row found by resemblance;
                // heading included, at most 300 tokens. An answer holding none of these rows is an absence for a hire.
                let text = match crate::hire::plan() {
                    Some(_) => {
                        let which = if role == Role::ToolRecall {
                            crate::hire::Rows::RecordedFailures
                        } else {
                            crate::hire::Rows::Anchored
                        };
                        match crate::hire::rows(&text, which) {
                            Some(kept) => crate::hire::capped(
                                &kept,
                                crate::hire::NOMINEE_CHARS.saturating_sub(RECALL_HEADING.chars().count() + 1),
                            ),
                            None => {
                                not_for_a_hire = true;
                                continue;
                            }
                        }
                    }
                    None => text,
                };
                // 28h z170: each stored item once per session, and no more than a step's budget.
                let text = match crate::state::current().filter(|_| !session.is_empty()) {
                    Some(state) => match crate::shownmemo::fresh(&state, &session, &text, now_millis()) {
                        Some(fresh) => fresh,
                        None => {
                            all_shown = true;
                            continue;
                        }
                    },
                    None => text,
                };
                return finish(
                    client,
                    role,
                    Ok(Answer::Text(text)),
                    RECALL_HEADING,
                    &session,
                )
            }
            Ok(Answer::Nothing) => continue,
            Err(e) => {
                // Remember it, keep trying: one unreachable attempt should not
                // discard the cues we have not tried. But do NOT let the run
                // end reporting "the store had nothing" when it never answered.
                last_failure = Some(e);
            }
        }
    }
    match last_failure {
        // Sprint 28b D7: a contract mismatch is ITS OWN reason, never folded
        // into query-failed — the fold classifies it as answered-but-suppressed
        // (the dead-channel numerator), which query-failed is not.
        Some(crate::query::QueryError::ContractMismatch { ours, theirs }) => Outcome::Silent(
            SilenceReason::ContractMismatch(format!("ours={ours} theirs={theirs}")),
        ),
        Some(e) => Outcome::Silent(unusable_or_failed(e)),
        None if all_shown => Outcome::Silent(SilenceReason::NotThisLanesMoment(
            "every item the store answered was shown earlier in this session, or this step's limit is spent".into(),
        )),
        // 2e W7: the store answered, so this is not "the store had nothing"; none of its rows is one a hire is given.
        None if not_for_a_hire => Outcome::Silent(SilenceReason::NotThisLanesMoment(
            "the store answered, and none of its rows is one a hire is given: on a prompt the anchored rows, on a tool \
             call the anchored rows that record a failure"
                .into(),
        )),
        None => Outcome::Silent(SilenceReason::StoreHadNothing),
    }
}

fn now_millis() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

fn finish(
    client: Client,
    role: Role,
    answer: Result<Answer, QueryError>,
    heading: &str,
    session: &str,
) -> Outcome {
    match answer {
        Ok(Answer::Text(text)) => {
            let out = emit_body(client, role, format!("{heading}\n{text}"));
            if matches!(out, Outcome::Emitted(_)) {
                note_injection(session);
            }
            out
        }
        Ok(Answer::Nothing) => Outcome::Silent(SilenceReason::StoreHadNothing),
        Err(crate::query::QueryError::ContractMismatch { ours, theirs }) => Outcome::Silent(
            SilenceReason::ContractMismatch(format!("ours={ours} theirs={theirs}")),
        ),
        Err(e) => Outcome::Silent(unusable_or_failed(e)),
    }
}

/// Whether the rules read this file's path through jawata, so the area injection may look at it.
fn opens_a_file_the_rules_read_through_jawata(path: &str) -> bool {
    crate::editing_rules::current().map(|r| r.read_gated_suffix(path)).unwrap_or(false)
}

/// Put one body into this client's context, or say why it could not go.
///
/// The one place a body becomes an emission, so "was it actually delivered?"
/// has a single answer for every caller — the question D9's ledger has to ask
/// before it burns a week's slot.
/// Sprint 28f Stage 8 D2 — WHAT THIS PART OF THE CODEBASE IS FOR, once per package.
///
/// Fires on a tool call naming a `.java` file. The engine derives the package (which is
/// JDT's answer, not a directory name's) and answers with the area describing it and the
/// jobs inside it; this shows that ONCE per package per session, because opening an
/// unfamiliar package is worth an orientation and opening the eleventh file in it is not.
///
/// **`None` means "this is not that moment", and the caller falls through to the ordinary
/// recall.** Every reason to decline lands there: not a `.java` path, already shown, no
/// session to memo against, the store could not answer, or the package genuinely has
/// nothing written about it. An absence is NOT injected — the map at the prompt speaks its
/// absences because a reader asked a question there; here nobody asked, and a paragraph
/// saying "nothing is known about this package" on every file open is noise.
///
/// **The memo is written only when something was actually SHOWN.** Marking on the attempt
/// would spend the one injection on a store that was down, and the session would never see
/// that package again with nothing saying why.
fn area_on_open(client: Client, payload: &str, store: &dyn Store) -> Option<Outcome> {
    let path = edit_path_in(payload)?;
    if !opens_a_file_the_rules_read_through_jawata(&path) {
        return None;
    }
    let session = session_id_in(payload)?;
    let state = crate::state::current()?;

    let answer = store
        .ask_value(serde_json::json!({
            "kind": "describe",
            "action": "area",
            "filePath": path,
        }))
        .ok()?;
    // The engine names the package it derived; without it there is nothing to memo AGAINST,
    // and a memo keyed on the file path would re-inject for every file in the package —
    // which is the whole thing this is here to avoid.
    let package = answer.get("data")?.get("package")?.as_str()?.to_string();
    if crate::areamemo::already_shown(&state, &session, &package) {
        return None;
    }

    let text = store
        .ask(serde_json::json!({
            "kind": "describe",
            "action": "area",
            "filePath": path,
            "format": "text",
        }))
        .ok()?;
    let body = match text {
        Answer::Text(t) if !t.trim().is_empty() => t,
        _ => return None,
    };

    crate::areamemo::mark_shown(&state, &session, &package);
    Some(finish(
        client,
        Role::ToolRecall,
        Ok(Answer::Text(body)),
        "JAWATA — what this part of the codebase is for. These rows were written ABOUT it \
         by the cataloguer; they describe, they do not advise:",
        &session,
    ))
}

fn emit_body(client: Client, role: Role, body: String) -> Outcome {
    match emit::context_for(role, client, body) {
        Emission::Silent => Outcome::Silent(by_design_or_failed(role, client)),
        other => match emit::render(client, &other) {
            Some(rendered) => Outcome::Emitted(rendered),
            None => Outcome::Silent(by_design_or_failed(role, client)),
        },
    }
}

/// Stage 5: record that knowledge REACHED this session.
///
/// Called only on a real emission, and that is the whole point — the skip
/// ledger keys on INJECTED, never on the store having answered. On a client
/// that cannot inject, nothing is recorded and no session can later be accused
/// of ignoring what it was never given.
fn note_injection(session: &str) {
    if let Some(state) = crate::state::current() {
        crate::recallledger::record_injected(state.path(), session);
    }
}

/// Stage 5: record that the agent SAID what it did with recalled knowledge.
fn note_disposition(session: &str, token: &str) {
    if let Some(state) = crate::state::current() {
        crate::recallledger::record_disposition(state.path(), session, token);
    }
}

/// Why this role emitted nothing when the store HAD something to say.
///
/// The role table is the authority: a cell whose client cannot inject this
/// event is quiet BY DESIGN (Cursor's user-prompt and observer), and folding
/// that as `cannot-inject` marked every Cursor machine's channel permanently
/// dead — a built-in false alarm (C2 audit F2). A render that fails on a cell
/// which CAN inject is the real defect and keeps the old name.
fn by_design_or_failed(role: Role, client: Client) -> SilenceReason {
    match crate::roles::spec(role, client) {
        Some(spec) if !spec.can_inject => SilenceReason::RecordedNotInjected,
        _ => SilenceReason::CannotInject,
    }
}

/// The store ANSWERED — a 200 with a body — and the answer was unusable.
///
/// That is a different fact from never reaching the store, and it is the
/// historic two-week outage's own mechanism (a shape that drifted, read as an
/// absence). It counts toward the dead-channel condition; `query-failed` does
/// not, because nothing answered at all.
fn unusable_or_failed(e: QueryError) -> SilenceReason {
    match e {
        QueryError::ShapeChanged(_) => SilenceReason::AnswerUnusable("ShapeChanged".into()),
        QueryError::ToolRefused { code, .. } => {
            SilenceReason::AnswerUnusable(format!("ToolRefused:{code}"))
        }
        other => SilenceReason::QueryFailed(format!("{other:?}")),
    }
}

/// Pull the prompt out of the client's event payload.
///
/// Both clients put it under `prompt`; Claude's `PreToolUse` payload instead
/// carries a tool input. `serde_json`, never a regex — a payload whose shape
/// moved must be a named failure, not an empty prompt.
/// The payload's SHAPE — key NAMES only, plus `tool_name`'s value.
///
/// studio#6 and studio#7: both degrade paths below report that "the event shape
/// moved" and then do not say WHAT ARRIVED. Diagnosing either needs someone on
/// the affected platform to capture a raw payload by hand — which is literally
/// the "Next step" both issues carry, and why both have sat open since
/// 2026-08-15 waiting for a session nobody schedules. Naming the keys makes the
/// next run on that platform diagnose itself, as a side effect of running.
///
/// VALUES ARE NEVER INCLUDED, with one deliberate exception. A key NAME cannot
/// carry a file's contents, a typed prompt or a credential; a value can carry
/// all three, and this text goes to a log the user may hand to us. `tool_name`
/// is the exception because it is the harness's own enum — `Read`, `Bash`,
/// `Edit` — never user data, and it is the single most diagnostic field for a
/// shape that moved: it says WHICH event arrived in the shape we did not
/// recognise.
fn shape_of(value: &serde_json::Value) -> String {
    fn names(v: Option<&serde_json::Value>) -> String {
        match v {
            None => "<absent>".to_string(),
            Some(serde_json::Value::Object(map)) if map.is_empty() => "<empty>".to_string(),
            Some(serde_json::Value::Object(map)) => {
                let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
                keys.sort_unstable();
                keys.join(",")
            }
            Some(other) => format!("<not an object: {}>", kind_of(other)),
        }
    }
    fn kind_of(v: &serde_json::Value) -> &'static str {
        match v {
            serde_json::Value::Null => "null",
            serde_json::Value::Bool(_) => "bool",
            serde_json::Value::Number(_) => "number",
            serde_json::Value::String(_) => "string",
            serde_json::Value::Array(_) => "array",
            serde_json::Value::Object(_) => "object",
        }
    }
    let tool = value
        .get("tool_name")
        .and_then(|v| v.as_str())
        .unwrap_or("<absent>");
    format!(
        " [tool_name={tool} top={} tool_input={}]",
        names(Some(value)),
        names(value.get("tool_input"))
    )
}

/// Cues for a recall, derived PER ROLE — because the two roles receive
/// different kinds of text and the difference is load-bearing.
///
/// A UserPrompt payload is TYPED text: the slash-command rule applies. A
/// ToolRecall payload is a tool target — a symbol, a file path, a command —
/// and applying the typed rules to it is the 3.7.2 dogfood bug F2: every
/// absolute path begins with `/`, so every Read/Edit recall was skipped as a
/// "slash command" and the role went silent on Linux entirely.
fn cues_for(role: Role, payload: &str) -> Result<crate::cue::Cues, SilenceReason> {
    let value = parse_payload(payload)?;
    match role {
        Role::UserPrompt => {
            let prompt = string_at(&value, &["prompt"]).ok_or_else(|| {
                SilenceReason::PayloadUnreadable(format!(
                    "the payload carried no `prompt` — the event shape moved.{}",
                    shape_of(&value)
                ))
            })?;
            crate::cue::extract(&prompt)
                .map_err(|skip| SilenceReason::NoCues(format!("{skip:?}")))
        }
        _ => tool_cues(&value),
    }
}

/// Cues for a TOOL event, in the script generation's own priority order
/// (Sprint 21a dogfood: the subject identifiers win — a rename carrying
/// `symbol` + `newName` must query the OLD name, so `newName` is last):
/// the refactor-subject keys, then the edited file's type name
/// (`Foo.java` → `Foo`), then the raw strings through the untyped extractor.
fn tool_cues(value: &serde_json::Value) -> Result<crate::cue::Cues, SilenceReason> {
    for key in ["typeName", "symbol", "query", "newName"] {
        if let Some(sym) = string_at(value, &["tool_input", key]) {
            return Ok(crate::cue::Cues {
                symbols: vec![sym],
                symptoms: Vec::new(),
                content_tokens: 0,
            });
        }
    }
    if let Some(path) = string_at(value, &["tool_input", "file_path"]) {
        if let Some(sym) = crate::cue::symbol_from_path(&path) {
            return Ok(crate::cue::Cues {
                symbols: vec![sym],
                symptoms: Vec::new(),
                content_tokens: 0,
            });
        }
        return crate::cue::extract_tool_target(&path)
            .map_err(|skip| SilenceReason::NoCues(format!("{skip:?}")));
    }
    if let Some(cmd) = string_at(value, &["tool_input", "command"]) {
        return crate::cue::extract_tool_target(&cmd)
            .map_err(|skip| SilenceReason::NoCues(format!("{skip:?}")));
    }
    // A tool called with no arguments arrives as `"tool_input": {}` — a well-formed event with
    // nothing to recall about, which is a silence for want of cues and not a moved event shape.
    if value
        .get("tool_input")
        .and_then(|input| input.as_object())
        .is_some_and(|input| input.is_empty())
    {
        return Err(SilenceReason::NoCues("the tool was called with no arguments".to_string()));
    }
    // An ENGINE tool's arguments are the engine's own (`experience` takes kind/lane/limit, `run_tests`
    // takes action/sessionId), so a well-formed object with none of the cue keys is nothing to recall
    // about. The moved-shape alarm is kept for a host tool, a missing `tool_input` and a non-object.
    let engine_tool_with_arguments = value
        .get("tool_name")
        .and_then(|name| name.as_str())
        .is_some_and(crate::surface::is_engine_tool)
        && value.get("tool_input").is_some_and(|input| input.is_object());
    if engine_tool_with_arguments {
        return Err(SilenceReason::NoCues(
            "the engine tool's arguments name nothing to recall about".to_string(),
        ));
    }
    Err(SilenceReason::PayloadUnreadable(format!(
        "the payload carried no recognised tool input — the event shape moved.{}",
        shape_of(value)
    )))
}

/// A leading byte-order mark, removed.
///
/// `str::trim` does NOT remove U+FEFF — it is categorised as format, not
/// whitespace — so a BOM survives every emptiness check and then breaks
/// `serde_json` at line 1 column 1. Windows tooling emits one routinely.
fn strip_bom(payload: &str) -> &str {
    payload.strip_prefix('\u{FEFF}').unwrap_or(payload)
}

/// The first bytes, in hex, for an error that must say what it actually saw.
///
/// "payload is not JSON" names a category and nothing else: a BOM, a stray log
/// line and a truncated write are indistinguishable in it. Nine identical lines
/// in a live silence log could not be diagnosed from the log alone, which is the
/// same unfalsifiable-error shape this codebase keeps paying for.
fn payload_prefix(payload: &str) -> String {
    let hex: Vec<String> = payload.bytes().take(8).map(|b| format!("{b:02x}")).collect();
    hex.join(" ")
}

/// THE payload parser. Every site goes through it, so tolerance and diagnostics
/// are decided once rather than six times — four of the previous sites swallowed
/// the failure with `.ok()?` and reported nothing at all.
fn parse_payload(payload: &str) -> Result<serde_json::Value, SilenceReason> {
    let payload = strip_bom(payload);
    if payload.trim().is_empty() {
        return Err(SilenceReason::PayloadUnreadable("the event payload was empty".into()));
    }
    serde_json::from_str(payload).map_err(|e| {
        SilenceReason::PayloadUnreadable(format!(
            "payload is not JSON: {e} (first bytes: {})",
            payload_prefix(payload)
        ))
    })
}

/// The non-empty string at a key path, or `None` — an empty string is an
/// absence, not a cue.
fn string_at(value: &serde_json::Value, path: &[&str]) -> Option<String> {
    let mut cursor = value;
    for key in path {
        cursor = cursor.get(key)?;
    }
    cursor
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.to_string())
}


/// The stop gate. Reads the transcript the HARNESS wrote — never a marker the
/// agent writes, because skipping such a write would be passing the gate.
///
/// Fails OPEN on every unreadable condition (no payload, no path, no file),
/// but RECORDS which one: the previous generation of this hook failed open
/// silently, and a silent fail-open is indistinguishable from a pass.
/// A session id reaches us from the client and becomes a FILE NAME, so it is
/// reduced to characters that cannot escape the directory.
pub(crate) fn sanitize_session(session: &str) -> String {
    let cleaned: String = session
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(120)
        .collect();
    if cleaned.is_empty() { "unknown".to_string() } else { cleaned }
}


/// The autonomy this session is under, read from the human's own word.
///
/// Returns `Unknown` when there is no session to key on — the same honest
/// position the counter takes: with no episode there is nothing to observe,
/// and `NotGranted` would claim we looked.
pub(crate) fn session_autonomy(payload: &str) -> crate::stop::Autonomy {
    let session = session_id_in(payload).unwrap_or_default();
    match studio_path() {
        Some(dir) => crate::autonomy::state(&dir, &session),
        None => crate::stop::Autonomy::Unknown,
    }
}

/// Record a grant or a revoke carried by this prompt, and return the MODE LINE
/// to inject into the model's context.
///
/// THE GRANT EXISTS TWICE, AND THIS LINE IS WHAT SYNCHRONISES THE COPIES.
/// Harald's diagnosis, 2026-08-31, after a night of the two disagreeing: *"If I
/// say 'autocontinue' then the hook puts the parameter to yes, but you still
/// have it in your context. And this is independent of the hook -> If I restart
/// the communication with a question you move on with the plan."*
///
/// The hook's copy is the file — cleared the instant he types. The agent's copy
/// is its context — "he told me to autocontinue" — and NOTHING ever cleared it:
/// measured that night, the file read NotGranted from 20:23 while the agent
/// kept executing the sprint plan for hours on its remembered copy. So the file
/// is now the single truth and its state is pushed into context on EVERY prompt
/// event, not only on transitions: re-asserted beats remembered, because a
/// remembered instruction is exactly what went stale.
///
/// `None` — inject nothing — when there is no session to have state about, or
/// no readable prompt. A line asserting the mode of a session we cannot
/// identify would be an invented fact in the model's context.
/// Whether the event that carried this prompt came from the machine — needle, fallback and
/// default as ONE decision.
///
/// It is a named function rather than a chain inside the caller for a reason the caller cannot
/// give: `studio_path()` is the process's state folder (28i R1.1 F5: the one the deploy names), so a test driving
/// `note_autonomy_from_prompt` would write grant files for invented sessions into his live
/// directory. Extracting the decision makes the whole of it — including the default, which is
/// the part that was wrong — reachable from a test, and leaves the caller a single expression
/// with no logic in it.
///
/// THE DEFAULT IS THE DEFECT THIS CLOSES, and it is stated here rather than buried: a miss used
/// to be scored as his keyboard, so every subagent handback — a report far longer than the
/// window the needle is sought in — cleared a grant he had just given. The needle stays
/// authoritative where it hits; `false` survives only where the client states no origins and
/// there has never been anything else to ask.
fn prompt_channel_is_machine(transcript_text: &str, prompt: &str) -> bool {
    crate::stop::prompt_came_from_machine(transcript_text, prompt)
        .or_else(|| crate::stop::last_user_turn_is_machine(transcript_text))
        .unwrap_or(false)
}

fn note_autonomy_from_prompt(payload: &str) -> Option<String> {
    let Ok(v) = parse_payload(payload) else { return None };
    let session = session_id_in(payload).unwrap_or_default();
    let prompt = string_at(&v, &["prompt"])?;
    let dir = studio_path()?;
    // HIS CHANNEL, ASKED OF THE EVENT. The payload names the transcript, the
    // transcript carries the entry, and the entry says whether this was a
    // keyboard or a tool result.
    //
    // THE `.unwrap_or(false)` WAS A FAIL-OPEN AND IT IS WHY THE GRANT KEPT DYING. The text belt
    // searches the transcript TAIL for the prompt's own text; a subagent handback is thousands
    // of characters of report, larger than that window, so the needle MISSED and the miss was
    // scored as his keyboard. The predicate that decides the channel had just been made general
    // and this caller went on deciding by text search, defaulting the wrong way.
    //
    // So a miss now ASKS rather than guesses: the last user record the transcript holds either
    // states `human` or it does not. The needle stays authoritative wherever it hits — `or_else`
    // never overrides a found answer — and `false` survives only for a client that states no
    // origins at all, where there has never been anything else to ask.
    let machine = string_at(&v, &["transcript_path"])
        .and_then(|path| read_tail(&path, TRANSCRIPT_TAIL_BYTES).ok())
        .map(|text| prompt_channel_is_machine(&text, &prompt))
        .unwrap_or(false);
    // studio#35: `note_prompt` marks the CHANNEL alive itself, so a later stop
    // can tell "he did not grant" from "nothing ever asked him".
    if crate::autonomy::note_prompt(&dir, &session, &prompt, machine) {
        crate::observer::emit_signal(
            &dir,
            "autonomy-changed",
            &format!("{:?}", crate::autonomy::state(&dir, &session)),
        );
    }
    if session.is_empty() {
        return None;
    }
    // The line asserts the state AFTER this prompt was noted — a harness
    // notification changes nothing and is told the standing state, which is
    // precisely what a wake-up needs to know and used to have to remember.
    let stray = if machine { None } else { crate::autonomy::stray_command(&prompt) };
    let from_engine = crate::autonomy::source(&dir, &session) == "the engine's state file";
    Some(mode_line(crate::autonomy::state(&dir, &session), from_engine, stray, crate::autonomy::engine_line().as_deref()))
}

/// The mode line the prompt hook puts at the top of a prompt's context: the standing state, and,
/// when his message carried a command on a line of its own that the grant did not act on, the
/// sentence that says so (S25-2 — it used to say nothing, and the grant stayed as it was while he
/// believed it had changed).
///
/// `from_engine` says the state was read from the engine's state file, as it is inside the jawata
/// chat, where his button switches it as well as his typed command (28h-bugfixes H14: the line said
/// only a typed /autocontinue arms it, main believed the line over his button and told him he was
/// wrong). Outside the chat the line is what it always was.
fn mode_line(state: crate::stop::Autonomy, from_engine: bool, stray: Option<&str>, engine_line: Option<&str>) -> String {
    let mut line = if let Some(text) = engine_line {
        let head = if matches!(state, crate::stop::Autonomy::Granted) { "AUTOCONTINUE: ON — " } else { "AUTOCONTINUE: OFF — " };
        format!("{head}{text}")
    } else { match (state, from_engine) {
        (crate::stop::Autonomy::Granted, true) => "AUTOCONTINUE: ON — plan-execution mode \
            (read from the engine's state file, which the chat's button and his typed /autocontinue \
            switch; re-asserted so your context cannot go stale). Work the plan; stop only at a \
            checkpoint the plan itself numbers. A decision arising mid-stage is RECORDED and raised at \
            that checkpoint, not a reason to stop; only a stage failing its written exit criteria \
            stops earlier. Only he ends this mode, with the chat's button or his typed \
            /autocontinue-off; his Esc stops only the turn, and his questions, other sessions' \
            messages and tool output do not end it."
            .to_string(),
        (crate::stop::Autonomy::Granted, false) => "AUTOCONTINUE: ON — plan-execution mode \
            (this line is the hook's own state, re-asserted so your context cannot go \
            stale). Work the plan; stop only at a checkpoint the plan itself numbers. \
            A decision arising mid-stage is RECORDED and raised at that checkpoint, \
            not a reason to stop; only a stage failing its written exit criteria \
            stops earlier. Only his typed /autocontinue-off ends this mode; \
            his Esc stops only the turn, and his questions, other \
            sessions' messages and tool output do not end it."
            .to_string(),
        (_, true) => "AUTOCONTINUE: OFF — conversation/dispatch mode (read from the engine's \
            state file, which the chat's button and his typed /autocontinue switch; if he says \
            he switched it on, believe him and say that this line reads off). Do what THIS \
            message asks and stop there. Do not continue plan work beyond it, and do not turn an \
            answer into the start of the next task — if he wants the plan resumed, he presses \
            the chat's button or types /autocontinue."
            .to_string(),
        (_, false) => "AUTOCONTINUE: OFF — conversation/dispatch mode (the hook's own state: \
            only his typed /autocontinue arms it). Do what THIS message asks and stop \
            there. Do not continue plan work beyond it, and do not turn an answer into \
            the start of the next task — if he wants the plan resumed, he types \
            /autocontinue."
            .to_string(),
    } };
    if let Some(command) = stray {
        line.push_str(&format!(
            " NOT APPLIED: this message carries {command} on a line of its own inside a longer \
            message, and a command counts only when it is the WHOLE message, so the state above \
            is unchanged. Tell him, in one sentence, to send {command} alone."
        ));
    }
    line
}

/// The hooks' state folder of this process (28i R1.1 F5); None where the hook keeps no state.
fn studio_dir() -> Option<crate::state::StateDir> {
    crate::state::current()
}

/// The same folder as a plain path, for the leaf modules that still take a folder (`autonomy`, `recallledger`, `observer::emit_signal`).
fn studio_path() -> Option<std::path::PathBuf> {
    studio_dir().map(|state| state.path().to_path_buf())
}

/// The file counting how often a session was bounced: `bounces/<session>` under the state folder. None without a state folder
/// or without a session, since a payload with no session cannot be counted against.
fn bounce_file_in(state: Option<&crate::state::StateDir>, session: &str) -> Option<std::path::PathBuf> {
    bounce_dir_in(state, session).map(|dir| dir.join(sanitize_session(session)))
}

/// The folder the per-session bounce, reseed, job and refusal files live in: `bounces` under the state folder.
fn bounce_dir_in(state: Option<&crate::state::StateDir>, session: &str) -> Option<std::path::PathBuf> {
    if session.is_empty() {
        return None;
    }
    state.map(|s| s.join("bounces"))
}

/// Put `line` at the TOP of an already-rendered context emission, in whichever
/// dialect it was rendered.
///
/// FAIL-SAFE TOWARD THE RECALL: anything unparseable returns the original
/// bytes untouched. Losing the mode line for one turn costs a re-assertion
/// that the next prompt repeats anyway; corrupting a rendered emission would
/// cost the recall AND the line.
fn prepend_context(client: Client, rendered: &str, line: &str) -> String {
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(rendered) else {
        return rendered.to_string();
    };
    let slot = match client {
        Client::ClaudeCode => v
            .get_mut("hookSpecificOutput")
            .and_then(|o| o.get_mut("additionalContext")),
        Client::Cursor => v.get_mut("additional_context"),
        Client::Antigravity => v.pointer_mut("/injectSteps/0/systemMessage/systemMessage"),
    };
    match slot {
        Some(serde_json::Value::String(body)) => {
            *body = format!("{line}\n\n{body}");
            v.to_string()
        }
        _ => rendered.to_string(),
    }
}

fn stop_gate(
    client: Client,
    payload: &str,
    autonomy: crate::stop::Autonomy,
    store: &dyn Store,
) -> Outcome {
    stop_gate_in(crate::state::current(), client, payload, autonomy, store)
}

/// The stop gate on a named state folder: production passes the process's, a test passes its own.
fn stop_gate_in(
    state: Option<crate::state::StateDir>,
    client: Client,
    payload: &str,
    autonomy: crate::stop::Autonomy,
    store: &dyn Store,
) -> Outcome {
    use crate::stop::{self, StopFacts, StopVerdict};
    let studio = state.as_ref().map(|s| s.path().to_path_buf());

    let v = match parse_payload(payload) {
        Ok(v) => v,
        Err(reason) => return Outcome::Silent(reason),
    };
    let already_bounced = v
        .get("stop_hook_active")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    let Some(path) = v.get("transcript_path").and_then(|p| p.as_str()) else {
        return Outcome::Silent(SilenceReason::NoTranscript);
    };
    // BOUNDED, and from the END. Reading the whole file was measured at 4,983
    // ms of parsing on a 330 MB session transcript — past the 4,000 ms
    // watchdog, which exits the process from its own thread BEFORE the silence
    // log is written. The gate then stayed silent and recorded nothing: the
    // exact two-week-outage signature this stage exists to end, reproduced by
    // the stage's own code.
    //
    // Only the window since the last human message is needed, so the tail is
    // sufficient — and the read is now O(1) in session length rather than
    // O(history).
    let Ok(text) = read_tail(path, TRANSCRIPT_TAIL_BYTES) else {
        return Outcome::Silent(SilenceReason::NoTranscript);
    };
    let turn = match stop::read_turn(&text) {
        Ok(t) => t,
        Err(reason) => return Outcome::Silent(reason),
    };

    // RULE B's honest position: production passes `Unknown` from `run`,
    // because nothing readable here says whether the human granted autonomy.
    // It is a PARAMETER rather than a constant so the blocking paths — and the
    // anti-loop wire that guards them — are reachable from a test. Hard-coding
    // it made `stop_hook_active` hollow: seeding that read to either constant
    // left the whole suite green, so the anti-wedge valve could be deleted and
    // nothing would notice.

    // THE SKIP IS AN OBSERVATION, NOT A VERDICT — so it is recorded BEFORE the
    // gate decides, and whatever the gate decides.
    //
    // It used to live inside the Allow arm, which coupled a measurement to a
    // ruling by accident: harmless only while the gate almost never blocked.
    // The moment the communicator rule became unconditional, every unjudged
    // turn blocked and the skip stopped being recorded at all — silently
    // disabling the one signal Stage 5 exists to produce, in the commit that
    // was strengthening the gate. Caught by `the_skip_is_seen_end_to_end`,
    // which drives the real binary.
    //
    // Emitting it here is also strictly more honest: a turn that ignored its
    // recalled knowledge AND got bounced for another reason is still a turn
    // that ignored its recalled knowledge.
    let session = session_id_in(payload).unwrap_or_default();
    if let Some(dir) = studio.clone() {
        let ledger = crate::recallledger::verdict(&dir, &session);
        if ledger.is_skip() {
            // RECORDED, NOT BLOCKED — and the distinction is not a detail. The
            // Stop role's only injection shape is a BLOCK decision, which
            // bounces the agent back into the turn; a first version of this
            // line did exactly that, which would have wedged a session over an
            // observation. The skip is a measurement, and the number is what
            // decides whether it ever earns an interruption.
            crate::observer::emit_signal(
                &dir,
                "recall-skipped",
                &format!("injected={} disposed=0", ledger.injected),
            );
        }
    }

    // How many times this session has already been bounced for a missing
    // review. A file, because the harness tells us only "this is a retry" —
    // a bool cannot bound a loop. Kept beside the other per-session state.
    //
    // NO SESSION ID, NO COUNTER — and therefore no holding. A payload without a
    // session cannot be bounded (there is no episode to count against), and an
    // unbounded hold is the wedge the old valve rightly feared. So the retry is
    // treated as already spent: it passes. Better a missed review than a stuck
    // session, and the client that omits the id is the one giving that up.
    let bounce_dir = bounce_dir_in(state.as_ref(), &session);
    let bounce_file = bounce_file_in(state.as_ref(), &session);
    let bounces: u32 = if bounce_file.is_none() {
        stop::MAX_UNJUDGED_BOUNCES
    } else {
        bounce_file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0)
    };

    // The empty-turn count for Rule B's ceiling, and the turn recorded against
    // it. Recorded BEFORE the verdict and whatever the verdict says: the number
    // is about what this turn DID, and folding it into one verdict arm is how a
    // measurement silently becomes conditional on the thing it measures.
    let empty_turns = match (studio.clone(), autonomy) {
        (Some(dir), stop::Autonomy::Granted) => {
            let n = crate::autonomy::empty_turns(&dir, &session);
            // A bound that could not be persisted is SPENT, not zero. Reporting
            // it as zero would hold the session forever on a full disk or a
            // read-only home — the Cursor loop by another road, and silent.
            // THE BOUND COUNTS WHAT THE RULE IS ABOUT (2026-08-29). It used to
            // count turns with NO TOOL CALLS AT ALL, while Rule B fires on turns
            // that ARMED NOTHING — and those are different sets. The stranding
            // case measured that day sat exactly in the gap: a turn that edited
            // files and started no job has launches, so it reset the counter,
            // so the ceiling never advanced. With the valve no longer releasing
            // such a turn, an unadvancing ceiling would be an unbounded block —
            // the wedge the valve exists to prevent, arriving by another road.
            //
            // Counting `armed_anything()` aligns the bound with the rule: a
            // session that keeps working (arming jobs) never approaches it, and
            // one that keeps stopping with nothing running is released in two.
            // `worked_since_push`, AND THE REASONING ABOVE IS SUPERSEDED — it
            // argued the bound must count the rule's own predicate or the block is
            // unbounded. That is true of a bound on BLOCKS. It is not true here,
            // and the difference is what this ceiling is for.
            //
            // WHAT THE LOOP ACTUALLY COSTS. A push that produces real work is the
            // mechanism succeeding; capping it caps the feature. The only loop
            // worth stopping is push -> nothing -> push -> nothing, which burns
            // money and produces no output. So the counter advances on turns that
            // produced NOTHING and resets on turns that worked. An unbounded run
            // of WORKING turns is not a wedge, it is an unattended session doing
            // its job.
            //
            // MEASURED 2026-08-30 in v3.17.3's own log: six consecutive
            // `block RULE B`, `empty=0` on every one — because every one of those
            // turns did work, and every push produced more. Read as a runaway loop
            // it looks alarming; read against what a push COSTS it is the design
            // working. Harald's question is what settled it: "Why do you need this
            // at a limit at all?"
            //
            // I reverted this to `armed_anything()` earlier the same evening and
            // that was wrong — it reinstates the two-turn leash, where an
            // unattended editing run is released after two turns of real work.
            // The revert is recorded rather than hidden because the flip-flop is
            // the interesting part: the first reasoning was sound about a bound on
            // blocks and was applied to a bound on emptiness.
            if crate::autonomy::note_turn(&dir, &session, turn.worked_since_push) {
                n
            } else {
                crate::autonomy::MAX_EMPTY_TURNS
            }
        }
        _ => 0,
    };

    // THE SECOND BOUND, and it exists because the first one is blind to the
    // loop Harald actually asked about (2026-08-29: "We need to avoid endless
    // loops"). `empty_turns` counts turns that did NOTHING; a review that will
    // not converge does real work every round and resets it forever.
    let review_rounds = match (studio.clone(), autonomy) {
        (Some(dir), stop::Autonomy::Granted) => {
            // NOT THE COMMUNICATOR, and Harald's question found this before it
            // shipped (2026-08-29: "I do not start any helper by myself. What
            // is the problem here?"). The first version counted every `Agent`
            // launch — and the message reviewer IS an `Agent` launch, run once
            // per judged message. Four reviewed messages would have hit the
            // ceiling with no review loop anywhere near it, in a single
            // conversation. `arms_work` already carves the reviewer out for the
            // same underlying reason: it judges the message being sent, it is
            // not work that continues afterwards.
            let spawned = turn
                .launches
                .iter()
                .any(|l| l.name == "Agent" && !l.is_communicator());
            let n = crate::autonomy::review_rounds(&dir, &session);
            if crate::autonomy::note_review_round(&dir, &session, spawned) {
                if spawned {
                    n + 1
                } else {
                    n
                }
            } else {
                // Unpersistable bound: SPENT, never zero. Same direction as
                // every other ceiling here — a missed push beats a stuck night.
                crate::autonomy::MAX_REVIEW_ROUNDS
            }
        }
        _ => 0,
    };

    // NOTHING HERE ENDS THE GRANT. His Esc stops the turn and no more: `Turn::interrupted`
    // releases the interrupted stop (see `rule_b_engaged`), and the grant stands (his ruling
    // 2026-11-30; it replaces studio#33, which cleared the grant at this place). The agent's own
    // prose never ends it either: it can still STOP on a declared `DECISION:` line, but stopping
    // and revoking are different powers. What does end it: his `/autocontinue-off` (the prompt
    // hook) and the judge's RESERVED verdict (below, after the stop is judged).

    // THE ONLY STORE CALL THIS ROLE MAKES, and it is asked only when the turn
    // actually wrote markdown — so an ordinary turn still ends with no round
    // trip at all. The cost is paid by the turns that can owe something.
    let substrate = if turn.wrote_markdown { substrate_drift(store) } else { None };

    // COULD-NOT-VERIFY IS NOT CLEAN, and it must not be silent either. The rule
    // fails open on purpose — a hook that wedged a session because a resident
    // was down would be worse than the defect it fixes — but "I did not check"
    // and "there was nothing to find" are different facts, and only the first
    // one is a reason to look. Both known causes are live TODAY: the resident
    // may be down, and an engine older than the drift check answers with a
    // substrate block that has no drift number in it (v3.15.1 does exactly
    // that — the check shipped one commit after the tag). Left unsaid, this
    // gate would read as working while verifying nothing.
    if turn.wrote_markdown && substrate.is_none() {
        if let Some(dir) = studio.clone() {
            crate::observer::emit_signal(
                &dir,
                "substrate-unverified",
                "a story was written and the store could not say whether it arrived \
                 (resident down, or an engine older than the drift check)",
            );
        }
    }

    // Its own counter, beside the review one. Same no-session rule: a payload
    // without an id cannot be bounded, so the retry is treated as spent rather
    // than held — better a missed reseed than a stuck session.
    let reseed_file = bounce_dir
        .as_ref()
        .map(|d| d.join(format!("{}.reseed", sanitize_session(&session))));
    let reseed_bounces: u32 = match reseed_file.as_ref() {
        None => stop::MAX_RESEED_BOUNCES,
        Some(f) => std::fs::read_to_string(f)
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0),
    };

    // Sprint 28f Stage 8 D4. Its own counter beside the reseed one, and the same
    // no-session rule: a payload without an id cannot be bounded, so the hold is treated as
    // spent rather than applied — a missed nudge beats a stuck session.
    let job_file = bounce_dir
        .as_ref()
        .map(|d| d.join(format!("{}.jobs", sanitize_session(&session))));
    let job_bounces: u32 = match job_file.as_ref() {
        None => stop::MAX_JOB_BOUNCES,
        Some(f) => std::fs::read_to_string(f)
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0),
    };
    // Asked only when the turn actually wrote Java, so an ordinary turn pays no round trip.
    let jobs_missing = jobs_missing(store, &turn.changed_java_files, &turn.java_edits);

    // THE CONVERSATION-LOOP COUNTER (2026-08-29, Harald: "the conversation
    // loop counter needs to be reset correctly. Double check!"). The audit-fix
    // alarm counts REFUSE verdicts, but each verdict arrives via a background
    // notification and a notification opens a new window — so the per-window
    // count reset between every round and the alarm could never fire on the
    // loop it was built for, while firing happily on prose. The carry lives in
    // a per-session file and RESETS on exactly three things:
    //   - a REAL keyboard window (the human is steering; a new conversation);
    //   - a relayed "VERDICT: SIGN-OFF" (the loop converged);
    //   - an architect-seat run (the action the alarm demands — the alarm
    //     that cannot be answered is a wedge, not a gate).
    // It does NOT clear on Allow: repair turns between refusals are allowed
    // turns, and surviving them is the whole point of a loop counter.
    // On a retry (`already_bounced`) the current window was already added, so
    // the carry is used as-is rather than re-charged.
    let refusal_file = bounce_dir
        .as_ref()
        .map(|d| d.join(format!("{}.refusals", sanitize_session(&session))));
    let mut turn = turn;
    {
        let carried: usize = refusal_file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0);
        let architect_ran = turn.seats_invoked.iter().any(|s| s == "/refactor");
        let effective = if turn.human_window || turn.signoff_emitted || architect_ran {
            turn.refusals_emitted
        } else if already_bounced {
            carried.max(turn.refusals_emitted)
        } else {
            carried + turn.refusals_emitted
        };
        if let (Some(dir), Some(file)) = (bounce_dir.as_ref(), refusal_file.as_ref()) {
            if effective == 0 {
                let _ = std::fs::remove_file(file);
            } else if !already_bounced || turn.human_window || turn.signoff_emitted || architect_ran
            {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(file, effective.to_string());
            }
        }
        turn.refusals_emitted = effective;
    }

    // What only the engine and the hook's own files can say (z20): the hires running, where the autonomy was read
    // from, and the state the last Rule B block was made on. Asked only under a grant, where Rule B can speak.
    let engine = match (studio.clone(), autonomy) {
        (Some(dir), stop::Autonomy::Granted) => stop::EngineWatch {
            hires_running: store.hires_running(),
            autonomy_source: crate::autonomy::source(&dir, &session).to_string(),
            last_rule_b_fingerprint: crate::autonomy::last_rule_b_block(&dir, &session),
        },
        _ => stop::EngineWatch::default(),
    };
    let facts = StopFacts {
        already_bounced,
        turn,
        autonomy,
        bounces,
        empty_turns,
        review_rounds,
        substrate,
        reseed_bounces,
        jobs_missing,
        job_bounces,
        engine,
    };
    let owed_a_reseed = facts.owes_a_reseed();
    let owed_a_job = facts.jobs_missing.as_ref().is_some_and(|m| !m.is_empty());
    let verdict = stop::judge(&facts);

    // THE STATE A RULE B BLOCK WAS MADE ON is remembered, so the same block is not served twice on it (z20). Any other
    // verdict forgets it: only two stops in a row on one unchanged state are the loop.
    let repeated_rule_b = facts.autonomy == stop::Autonomy::Granted
        && verdict == StopVerdict::Allow
        && facts.repeats_the_last_rule_b_block();
    // A stop that is not under a grant forgets it too: after /autocontinue-off and /autocontinue the next block is a new
    // run of the loop and must be served, not mistaken for a repeat of the one made before the grant ended.
    if let Some(dir) = studio.clone() {
        let fingerprint = match (facts.autonomy, &verdict) {
            (stop::Autonomy::Granted, StopVerdict::Block { reason }) if stop::is_rule_b_block(reason) => Some(facts.rule_b_fingerprint()),
            _ => None,
        };
        crate::autonomy::note_rule_b_block(&dir, &session, fingerprint.as_deref());
    }

    // EVERY VERDICT IS RECORDED, and this is the auditor's non-optional finding of
    // 2026-08-30 rather than a nicety.
    //
    // This gate decides at every turn boundary and, until now, wrote nothing: not
    // which rule fired, not the autonomy state, not the counter. So each of the six
    // failures in this mechanism had to be reconstructed from the session transcript
    // — the 22:54 sleep took a fresh auditor and a byte-offset dig to reach one `if`,
    // and the counter's value at that moment could only be DEDUCED from source
    // because no record of it exists. Worse, findings 6 and 7 of that audit together
    // made "the fix was wrong" indistinguishable from "the fix was not the code
    // running".
    //
    // The verdict's own first line is the rule's name — every Block reason starts
    // with one ("RULE B:", "UNJUDGED MESSAGE", "TOO LONG:") — so no second list of
    // rule names is introduced here that could drift from the rules themselves.
    if let Some(dir) = studio.clone() {
        let head = match &verdict {
            StopVerdict::Allow if repeated_rule_b => {
                "allow (the same RULE B block, on a state that did not move, is not served twice)".to_string()
            }
            StopVerdict::Allow => "allow".to_string(),
            StopVerdict::Block { reason } => {
                let first = reason.lines().next().unwrap_or_default();
                format!("block {}", first.chars().take(48).collect::<String>())
            }
        };
        crate::observer::emit_signal(
            &dir,
            "stop-verdict",
            &format!(
                "{head} · autonomy={:?} empty={} worked={} armed={} pending={} bounced={}",
                facts.autonomy,
                facts.empty_turns,
                facts.turn.worked_since_push,
                facts.turn.armed_anything(),
                // Which launches still hold the turn, by name — the 03:13 sleep
                // took a byte-offset dig to learn WHAT the gate thought was armed.
                facts
                    .turn
                    .pending()
                    .map(|l| format!("{}:{}", l.name, l.task.as_deref().or(l.id.as_deref()).unwrap_or("?")))
                    .collect::<Vec<_>>()
                    .join(","),
                facts.already_bounced,
            ),
        );
    }

    // Counted against THIS rule, not against every block: a turn held for an
    // unjudged message has not spent a reseed chance, and charging it would let
    // the story rule be walked past by tripping a different one twice.
    if let (Some(dir), Some(file)) = (bounce_dir.as_ref(), reseed_file.as_ref()) {
        match (&verdict, owed_a_reseed) {
            (StopVerdict::Block { reason }, true)
                if reason.starts_with(stop::UNSTORED_STORY) =>
            {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(file, (reseed_bounces + 1).to_string());
            }
            // Cleared the moment nothing is owed — including the release past
            // the ceiling, so the next story starts with a full budget.
            (_, false) => {
                let _ = std::fs::remove_file(file);
            }
            _ => {}
        }
    }

    // Sprint 28f Stage 8 D4, the same discipline one rule over: counted against THIS rule
    // only, so a turn held for something else has not spent a describe chance — otherwise
    // the job rule could be walked past by tripping a different one twice.
    if let (Some(dir), Some(file)) = (bounce_dir.as_ref(), job_file.as_ref()) {
        match (&verdict, owed_a_job) {
            (StopVerdict::Block { reason }, true)
                if reason.starts_with(stop::UNDESCRIBED_MEMBERS) =>
            {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(file, (job_bounces + 1).to_string());
            }
            // Cleared the moment nothing is owed — including the release past the ceiling,
            // so the next undescribed member starts with a full budget.
            (_, false) => {
                let _ = std::fs::remove_file(file);
            }
            _ => {}
        }
    }

    // Count a bounce when we actually bounce; forget the count the moment the
    // turn is let through, so the ceiling is per-episode and not per-session.
    //
    // AND ONLY WHEN THE REVIEW RULE ITSELF BOUNCED (2026-08-29, measured live:
    // a Rule B push wrote bounce=1, and seven seconds later the review rule
    // showed "(2 of 3)" for a first offence). Charging every block to the
    // review ceiling let unrelated pushes SPEND it — three overnight Rule B
    // pushes and the next unjudged decision-ask sails through at the cap,
    // which is the exact leak the ceiling guards. The reseed counter earned
    // its own-rule charging for the same reason; the review counter now has
    // it too.
    // v4.0.1: THE CHARGE ARM IS GONE. It matched on a reason string — "UNJUDGED
    // MESSAGE" — that no rule has emitted since v4.0.0 retired the reviewer, so
    // the counter it maintained could only ever read zero. Keeping it left a
    // dead literal in the binary and a counter file that looked like live state.
    //
    // The clear-on-allow is gone with it: there is nothing left to clear.
    if let Some(file) = bounce_file.as_ref() {
        if matches!(verdict, StopVerdict::Allow) {
            let _ = std::fs::remove_file(file);
        }
    }

    match verdict {
        StopVerdict::Block { reason } => {
            match crate::emit::render(client, &crate::emit::Emission::StopDecision { reason }) {
                Some(rendered) => Outcome::Emitted(rendered),
                None => Outcome::Silent(SilenceReason::CannotInject),
            }
        }
        // Report WHICH allow this was. Logging `autonomy-unknown` for every
        // pass was fine only while production could not observe autonomy; the
        // moment Studio supplies it, every judged autonomous stop would file a
        // false reason.
        // Stage 5: the stop gate allows the turn — but this is also the LAST
        // moment anything can observe what the session did with the knowledge
        // it was handed. A session that took recalled knowledge and never said
        // one word about it is the failure that motivated the whole gate work,
        // and it is invisible at every earlier event, because at every earlier
        // event the agent might still speak.
        //
        // It never BLOCKS on this. The stop gate blocks on its own rules; a
        // skip is reported, and reporting it after the fact is the honest
        // shape — the agent cannot be asked to judge knowledge it has already
        // finished with.
        StopVerdict::Allow => {
            Outcome::Silent(match autonomy {
                crate::stop::Autonomy::Unknown => SilenceReason::AutonomyUnknown,
                _ => SilenceReason::StopAllowed,
            })
        }
    }
}

/// Ask the store whether anything under its file substrate is uningested.
///
/// A store that cannot answer yields `None`, and the gate then holds nothing.
/// Failing OPEN is deliberate and is not the inference this rule exists to
/// stop: "I could not ask" is recorded as not knowing, never as a clean store,
/// because the caller distinguishes `None` from a zero count. A hook that
/// wedged a session because a resident was down would be a worse defect than
/// the one it is fixing.
/// Sprint 28f Stage 8 D4 — which members this turn wrote have no job written.
///
/// **`None` is never "nothing is missing".** It means the question could not be answered:
/// the store was unreachable, the engine predates the verb, or — the commonest by far — no
/// project is loaded, which the engine REFUSES rather than answering with an empty list for
/// exactly this reason. The gate treats `None` as no ruling, so a resident that cannot see
/// never turns into a turn that is clean.
fn jobs_missing(
    store: &dyn Store,
    files: &[String],
    edits: &[crate::stop::JavaEdit],
) -> Option<Vec<String>> {
    if files.is_empty() {
        return None;
    }
    let mut request = serde_json::json!({
        "kind": "describe",
        "action": "jobs_for",
        "filePaths": files,
    });
    // REL44-43 — the question was "every member of every file this turn touched", so a one-line
    // edit to a class of twenty tests demanded twenty-three descriptions. Where every edit of a
    // file can be placed in it, the lines are sent and the engine asks only about the members
    // they fall in. A file that cannot be placed is simply not named, and the engine asks about
    // all of it, as it always did.
    let mut changed = serde_json::Map::new();
    for file in files {
        let texts: Vec<Option<&str>> = edits
            .iter()
            .filter(|e| &e.path == file)
            .map(|e| e.new_text.as_deref())
            .collect();
        let Ok(now) = std::fs::read_to_string(file) else { continue };
        if let Some(ranges) = written_ranges(&now, &texts) {
            changed.insert(
                file.clone(),
                serde_json::Value::Array(
                    ranges.iter().map(|(a, b)| serde_json::json!([a, b])).collect(),
                ),
            );
        }
    }
    if !changed.is_empty() {
        request["changedLines"] = serde_json::Value::Object(changed);
    }
    let data = store.ask_value(request).ok()?;
    let missing = data.get("missing")?.as_array()?;
    Some(missing.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
}

/// The lines (1-based, inclusive) that edits wrote in a file, found by placing each edit's new text
/// in the file as it now stands. `None` whenever any edit cannot be placed — a whole-file write, a
/// text a later edit removed, an empty text, no edits at all, or a text found so often that
/// guessing is worse than asking about the whole file — and `None` means ASK ABOUT THE WHOLE FILE.
/// A text found in several places counts every place: asking too much is the safe direction, and
/// silence about a member nobody described is not.
fn written_ranges(text: &str, new_texts: &[Option<&str>]) -> Option<Vec<(usize, usize)>> {
    const MOST_PLACES: usize = 8;
    let mut out = Vec::new();
    for new in new_texts {
        let new = new.as_ref()?.trim_end_matches('\n');
        if new.is_empty() {
            return None;
        }
        let extra = new.matches('\n').count();
        let mut from = 0;
        let mut found = 0;
        while let Some(at) = text[from..].find(new) {
            let at = from + at;
            let first = 1 + text[..at].matches('\n').count();
            out.push((first, first + extra));
            found += 1;
            if found > MOST_PLACES {
                return None;
            }
            from = at + new.len();
        }
        if found == 0 {
            return None;
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn substrate_drift(store: &dyn Store) -> Option<crate::stop::SubstrateDrift> {
    let data = store.ask_value(serde_json::json!({ "kind": "stats" })).ok()?;
    let substrate = data.get("substrate")?;
    // ABSENT means the store has no file substrate at all (nothing was ever
    // ingested from a root), which is a different answer from zero drift — and
    // it is the store's to give, not ours to assume.
    let count = substrate.get("unloadedFiles")?.as_u64()? as usize;
    let root = substrate.get("root").and_then(|r| r.as_str()).unwrap_or_default();
    let named = substrate
        .get("unloaded")
        .and_then(|u| u.as_array())
        .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    Some(crate::stop::SubstrateDrift { root: root.to_string(), count, named })
}

/// How much of a transcript's tail the stop gate reads. Generous enough to
/// hold many turns, small enough that parsing cannot approach the watchdog.
pub const TRANSCRIPT_TAIL_BYTES: u64 = 1_048_576;

/// Read at most `max` bytes from the END of a file, starting at a line
/// boundary so the first record is never half a line.
pub(crate) fn read_tail(path: &str, max: u64) -> std::io::Result<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let truncated = len > max;
    if truncated {
        // Seek ONE BYTE EARLIER than the window so we can tell whether the
        // boundary already fell on a record edge. Dropping the first line
        // unconditionally destroyed a COMPLETE record whenever it did —
        // measured: a 100-byte file of ten records, window 50, lost the whole
        // record at the boundary and returned four lines where five were
        // readable.
        f.seek(SeekFrom::Start(len - max - 1))?;
    }
    let mut buf = Vec::with_capacity((max + 1).min(len) as usize);
    f.take(max + 1).read_to_end(&mut buf)?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    if !truncated {
        return Ok(text);
    }
    // The probe byte decides. If it is a newline the window already began at a
    // record edge and everything after it is whole.
    if let Some(rest) = text.strip_prefix('\n') {
        // Even here the window may hold no COMPLETE record: the probe byte was
        // the only newline. Returning it would let read_turn parse zero records
        // and report "this turn launched nothing" — the manufactured absence
        // again, on the branch the first fix did not cover.
        // `contains` subsumes `ends_with`; the latter was dead.
        return if rest.contains('\n') {
            Ok(rest.to_string())
        } else {
            Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "transcript tail holds no complete record",
            ))
        };
    }
    {
        // Otherwise the first line is a fragment and must go.
        return match text.find('\n') {
            Some(i) => Ok(text[i + 1..].to_string()),
            // No newline anywhere in the window means we could not read a
            // single whole record. Returning the fragment would let the caller
            // parse zero records and report "this turn launched nothing" — a
            // manufactured absence, which is the failure this crate exists to
            // end. Say we could not look.
            None => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "transcript tail holds no complete record",
            )),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 28hb-85 (K28): main's own editor is refused a file a running hire holds, naming the holder; a file beside it, a read of
    /// the held file, and a session the engine told of nothing are not refused.
    #[test]
    fn an_edit_of_a_file_a_running_hire_holds_is_refused_naming_the_holder() {
        let root = std::env::temp_dir().join("jawata-held-pipeline-test");
        let listing = format!("{}\tAda · developer (hire plan-k28)", crate::held::comparable(&root.join("src/held")));
        let call = |tool: &str, file: &std::path::Path| {
            serde_json::json!({"tool_name": tool, "tool_input": {"file_path": file.to_string_lossy()}}).to_string()
        };
        let held = root.join("src/held/Theirs.java");
        let free = root.join("src/free/Mine.java");

        let edit = held_denial("Edit", &call("Edit", &held), Some(&listing));
        let write = held_denial("Write", &call("Write", &held), Some(&listing));
        assert!(edit.as_deref().is_some_and(|said| said.contains("Ada · developer (hire plan-k28)") && said.contains("Theirs.java")), "{edit:?}");
        assert!(write.is_some(), "a Write of the held file went through");
        assert_eq!(held_denial("Edit", &call("Edit", &free), Some(&listing)), None, "a file no hire holds was refused");
        assert_eq!(held_denial("Read", &call("Read", &held), Some(&listing)), None, "a read of the held file was refused");
        assert_eq!(held_denial("Edit", &call("Edit", &held), None), None, "a session told of nothing held was judged");
    }

    /// S25-2: the line names a command it did not act on, in both states, and says nothing extra
    /// when there is none — so the standing line he is used to is byte for byte what it was.
    #[test]
    fn the_mode_line_names_a_command_it_did_not_apply() {
        for state in [crate::stop::Autonomy::Granted, crate::stop::Autonomy::NotGranted] {
            for from_engine in [false, true] {
                let plain = mode_line(state, from_engine, None, None);
                let said = mode_line(state, from_engine, Some("/autocontinue-off"), None);
                assert!(!plain.contains("NOT APPLIED"), "{plain}");
                assert!(said.starts_with(&plain), "the standing state stays first and unchanged");
                assert!(said.contains("NOT APPLIED"), "{said}");
                assert!(said.contains("send /autocontinue-off alone"), "{said}");
            }
        }
        assert!(mode_line(crate::stop::Autonomy::Granted, false, None, None).starts_with("AUTOCONTINUE: ON"));
        assert!(mode_line(crate::stop::Autonomy::NotGranted, false, None, None).starts_with("AUTOCONTINUE: OFF"));
    }

    /// 28h-bugfixes H14: inside the jawata chat the state comes from the engine's file, which his button
    /// switches too, so the line says so and never that only a typed command arms it; outside the chat
    /// the line is byte for byte what it was.
    #[test]
    fn the_mode_line_names_the_engine_file_and_the_button_inside_the_chat() {
        for state in [crate::stop::Autonomy::Granted, crate::stop::Autonomy::NotGranted] {
            let inside = mode_line(state, true, None, None);
            assert!(inside.contains("read from the engine's state file"), "{inside}");
            assert!(inside.contains("the chat's button"), "{inside}");
            assert!(!inside.contains("only his typed /autocontinue arms it"), "{inside}");
        }
        assert!(mode_line(crate::stop::Autonomy::NotGranted, false, None, None)
            .contains("(the hook's own state: only his typed /autocontinue arms it)"));
        assert!(mode_line(crate::stop::Autonomy::Granted, false, None, None)
            .contains("(this line is the hook's own state, re-asserted so your context cannot go stale)"));
    }

    /// When the engine supplies its line, it REPLACES the built-in sentences; the state word leads.
    #[test]
    fn the_engines_line_replaces_the_built_in_sentences() {
        let text = "Run: stage 2 of 3, Team, paused: waits for Run or go on";
        let on = mode_line(crate::stop::Autonomy::Granted, false, None, Some(text));
        assert!(on.starts_with("AUTOCONTINUE: ON — "), "{on}");
        assert!(on.contains(text), "{on}");
        assert!(!on.contains("read from the engine's state file"), "{on}");
        let off = mode_line(crate::stop::Autonomy::NotGranted, false, None, Some(text));
        assert!(off.starts_with("AUTOCONTINUE: OFF — "), "{off}");
        assert!(off.contains(text), "{off}");
        let said = mode_line(crate::stop::Autonomy::Granted, false, Some("/autocontinue-off"), Some(text));
        let at = said.find(text).expect("the engine's text is in the line");
        let not_applied = said.find("NOT APPLIED").expect("the stray command is still named");
        assert!(at < not_applied, "the NOT APPLIED sentence comes after the engine's text: {said}");
    }

    /// REL44-43: the lines an edit wrote, found by placing its new text in the file as it now
    /// stands. Every doubtful case answers `None`, which means "ask about the whole file" — the
    /// direction a gate may be wrong in, because the other direction is a member nobody described
    /// and nobody was asked about.
    #[test]
    fn an_edits_lines_are_found_and_every_doubt_asks_about_the_whole_file() {
        let file = "one\ntwo\nthree\nfour\nfive\n";
        assert_eq!(
            written_ranges(file, &[Some("two\nthree")]),
            Some(vec![(2, 3)]),
            "a two-line edit is lines 2 to 3"
        );
        assert_eq!(
            written_ranges(file, &[Some("four\n")]),
            Some(vec![(4, 4)]),
            "the newline that ends the new text is not a second line"
        );
        assert_eq!(
            written_ranges(file, &[Some("one"), Some("five")]),
            Some(vec![(1, 1), (5, 5)]),
            "two edits are two ranges"
        );
        assert_eq!(written_ranges(file, &[Some("two"), None]), None, "a whole-file write anywhere means the whole file");
        assert_eq!(written_ranges(file, &[Some("not in the file")]), None, "text that is no longer there cannot be placed");
        assert_eq!(written_ranges(file, &[Some("")]), None, "an empty new text writes no line and cannot be placed");
        assert_eq!(written_ranges(file, &[]), None, "no edits, no ranges");
        let twice = "x\nsame\ny\nsame\n";
        assert_eq!(
            written_ranges(twice, &[Some("same")]),
            Some(vec![(2, 2), (4, 4)]),
            "a text found twice counts BOTH places: asking too much is the safe direction"
        );
    }

    /// A request names the lines only for a file whose every edit could be placed.
    #[test]
    fn the_request_carries_changed_lines_only_for_a_file_it_could_place() {
        struct Capture(std::cell::RefCell<Vec<serde_json::Value>>);
        impl Store for Capture {
            fn ask(&self, _: serde_json::Value) -> Result<Answer, QueryError> {
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, a: serde_json::Value) -> Result<serde_json::Value, QueryError> {
                self.0.borrow_mut().push(a);
                Ok(serde_json::json!({"missing": ["Placed#a"]}))
            }
        }
        let dir = TestDir::new("jawata-rel4443");
        let placed = dir.join("Placed.java").to_string_lossy().to_string();
        let whole = dir.join("Whole.java").to_string_lossy().to_string();
        std::fs::write(&placed, "class Placed {\n  void a() {\n    go();\n  }\n}\n").unwrap();
        std::fs::write(&whole, "class Whole {\n  void b() {}\n}\n").unwrap();
        let edits = vec![
            crate::stop::JavaEdit { path: placed.clone(), new_text: Some("go();".into()) },
            crate::stop::JavaEdit { path: whole.clone(), new_text: None },
        ];
        let store = Capture(Default::default());

        let missing = jobs_missing(&store, &[placed.clone(), whole.clone()], &edits);

        assert_eq!(missing, Some(vec!["Placed#a".to_string()]));
        let sent = store.0.borrow()[0].clone();
        let lines = &sent["changedLines"];
        assert_eq!(lines[&placed], serde_json::json!([[3, 3]]), "the edit that could be placed names its line: {sent}");
        assert!(lines.get(&whole).is_none(), "a whole-file write names no lines, so the engine asks about the whole file: {sent}");
        std::fs::remove_dir_all(&dir).ok();
    }

    /// THE DECISION THE GRANT PATH ACTUALLY MAKES — needle, fallback and default together.
    ///
    /// The three cases below are the whole of it. The second is the one that was broken and the
    /// third is the one that must never break: losing it would make the grant unrevokable, and
    /// revoking is the only withdrawal he has.
    #[test]
    fn the_channel_decision_covers_the_needle_the_fallback_and_the_default() {
        let human_last = String::new()
            + r#"{"type":"user","turnOrigin":"peer","message":{"content":"VERDICT: REFUSE"}}"# + "\n"
            + r#"{"type":"user","turnOrigin":"human","message":{"content":"resume the plan"}}"# + "\n";
        let peer_last = String::new()
            + r#"{"type":"user","turnOrigin":"human","message":{"content":"resume the plan"}}"# + "\n"
            + r#"{"type":"user","turnOrigin":"peer","message":{"content":"VERDICT: REFUSE"}}"# + "\n";

        // (1) THE NEEDLE HITS and stays authoritative — his own text, found, scored as his.
        assert!(
            !prompt_channel_is_machine(&human_last, "resume the plan"),
            "a prompt whose text is in the transcript on a human turn is his"
        );

        // (2) THE NEEDLE MISSES — the handback case, and the whole defect. The prompt is a
        // report far longer than the window, so it is not found; the last turn says `peer`.
        assert!(
            prompt_channel_is_machine(&peer_last, "a subagent report far too long to be found"),
            "a miss must ASK the last turn's channel, not score itself as his keyboard — this \
             is what cleared a granted autocontinue on the first handback after the predicate \
             shipped"
        );

        // (3) THE NEEDLE MISSES AND HE TYPED LAST — the direction that matters more.
        assert!(
            !prompt_channel_is_machine(&human_last, "text that is nowhere in this transcript"),
            "his own last turn must still read as his, or the grant stops being revocable"
        );

        // (4) NO ORIGINS STATED: the default survives, deliberately, because on such a client
        // there has never been a second thing to ask.
        let no_origins = String::from(r#"{"type":"user","message":{"content":"hi"}}"#) + "\n";
        assert!(
            !prompt_channel_is_machine(&no_origins, "nowhere in this transcript"),
            "with nothing to ask, the old default stands rather than being guessed the other way"
        );
    }

    /// REL44-50, found by the live check of 2026-10-19: a tool called with NO arguments (health_check
    /// is one) arrives with `"tool_input": {}`. That is a complete, correctly shaped event with
    /// nothing in it to recall about, so the silence log must say "no cues", not "the event shape
    /// moved" — the second wording sends a reader looking for a client change that did not happen.
    #[test]
    fn a_tool_called_with_no_arguments_is_no_cues_not_a_moved_event_shape() {
        let payload = serde_json::json!({
            "tool_name": "mcp__jawata-javata-dev__health_check",
            "session_id": "s-1",
            "tool_input": {}
        });
        match tool_cues(&payload) {
            Err(SilenceReason::NoCues(_)) => {}
            other => panic!("an empty tool input is no-cues, not payload-unreadable: {other:?}"),
        }
        // The control: a tool input that is NOT empty and carries nothing recognised is still the
        // moved-shape alarm, so the cure did not turn that alarm off.
        let moved = serde_json::json!({
            "tool_name": "Read", "tool_input": { "unexpected_field": "x" }
        });
        assert!(matches!(tool_cues(&moved), Err(SilenceReason::PayloadUnreadable(_))));
    }

    /// REL44-50 follow-up, found 2026-10-20: 109 silences since the 4.4.6 install read "the event shape
    /// moved" for ENGINE tools whose input is perfectly well formed but carries none of the keys a
    /// recall is cued from (`experience` with `format,kind,lane,limit`; `run_tests`; `compile_workspace`;
    /// `hire`; `data`). The engine's own tools take arguments the cue list does not know, so for them a
    /// non-empty object with no cue key is "nothing to recall about". The alarm stays for a host tool
    /// (`Read` with an unexpected field), a missing `tool_input` and a `tool_input` that is not an object.
    #[test]
    fn an_engine_tool_with_arguments_that_name_no_cue_is_no_cues_not_a_moved_event_shape() {
        for (tool, input) in [
            ("mcp__jawata-javata-dev__experience", serde_json::json!({"format":"text","kind":"recall","lane":"experience","limit":5})),
            ("mcp__jawata-javata-dev__run_tests", serde_json::json!({"action":"status","sessionId":"x"})),
            ("mcp__jawata-javata-dev__compile_workspace", serde_json::json!({"summary":true})),
            ("mcp__jawata-patterns__hire", serde_json::json!({"hirer":"pm","seat":"worker"})),
            ("health_check", serde_json::json!({"projectKey":"p"})),
        ] {
            let payload = serde_json::json!({"tool_name": tool, "tool_input": input});
            assert!(
                matches!(tool_cues(&payload), Err(SilenceReason::NoCues(_))),
                "{tool}: an engine tool's own arguments are no-cues: {:?}",
                tool_cues(&payload)
            );
        }
        let host = serde_json::json!({"tool_name":"Read","tool_input":{"unexpected_field":"x"}});
        assert!(matches!(tool_cues(&host), Err(SilenceReason::PayloadUnreadable(_))), "a host tool keeps the alarm");
        let missing = serde_json::json!({"tool_name":"mcp__jawata-javata-dev__experience"});
        assert!(matches!(tool_cues(&missing), Err(SilenceReason::PayloadUnreadable(_))), "no tool_input keeps the alarm");
        let not_object = serde_json::json!({"tool_name":"mcp__jawata-javata-dev__experience","tool_input":"x"});
        assert!(matches!(tool_cues(&not_object), Err(SilenceReason::PayloadUnreadable(_))), "a non-object tool_input keeps the alarm");
    }

    /// studio#6 / studio#7: when the event shape moves, the degrade line must say
    /// WHAT ARRIVED — otherwise diagnosing it needs a human sitting on the
    /// affected platform capturing a payload by hand, which is why both issues
    /// have been open since 2026-08-15.
    ///
    /// The third assertion is the one that matters: a VALUE must never reach the
    /// log. Key names are safe; values carry prompts, file contents and
    /// credentials, and this text goes somewhere a user may share.
    #[test]
    fn a_moved_event_shape_names_the_keys_that_arrived_and_never_their_values() {
        let payload = serde_json::json!({
            "tool_name": "Read",
            "session_id": "s-1",
            "tool_input": { "unexpected_field": "/home/u/SECRET-DO-NOT-LEAK" }
        });
        let Err(SilenceReason::PayloadUnreadable(why)) = tool_cues(&payload) else {
            panic!("an unrecognised tool input must report payload-unreadable");
        };
        assert!(why.contains("tool_name=Read"), "names WHICH event arrived: {why}");
        assert!(why.contains("unexpected_field"), "names the key that arrived: {why}");
        assert!(
            !why.contains("SECRET-DO-NOT-LEAK"),
            "a VALUE must never reach the log — only key names: {why}"
        );

        // The prompt half (studio#7), through the role dispatcher.
        let prompt_payload = r#"{"tool_name":"UserPromptSubmit","typed":"SECRET-PROMPT-TEXT"}"#;
        let Err(SilenceReason::PayloadUnreadable(why)) =
            cues_for(Role::UserPrompt, prompt_payload)
        else {
            panic!("a payload with no `prompt` must report payload-unreadable");
        };
        assert!(why.contains("typed"), "names the key that arrived instead: {why}");
        assert!(
            !why.contains("SECRET-PROMPT-TEXT"),
            "the typed prompt must never reach the log: {why}"
        );

        // And the control: a payload we DO understand still yields cues, so the
        // instrumentation did not turn a working path into a reported one.
        let good = serde_json::json!({"tool_name":"Edit","tool_input":{"symbol":"com.foo.Bar"}});
        assert!(tool_cues(&good).is_ok(), "a recognised shape is unaffected");
    }

    /// studio#41: the guard's matcher was widened to the READING tools, and a
    /// containment rule can only judge a path it can find. `edit_path_in` had
    /// three production callers and no test at all, so the field list was
    /// asserted by nothing.
    ///
    /// The notebook case is the discriminator: `notebook_path` is the field the
    /// superseded `guard-workspace.sh` read explicitly, and without it widening
    /// the matcher to NotebookEdit/NotebookRead fires the hook and judges
    /// nothing — a guard that runs and looks at no path, which reads from
    /// outside exactly like a guard that allowed it.
    #[test]
    fn the_path_a_reading_tool_names_is_found_however_it_spells_it() {
        let read = r#"{"tool_name":"Read","tool_input":{"file_path":"/x/a.txt"}}"#;
        assert_eq!(edit_path_in(read).as_deref(), Some("/x/a.txt"));

        let glob = r#"{"tool_name":"Glob","tool_input":{"path":"/x/dir","pattern":"*.rs"}}"#;
        assert_eq!(edit_path_in(glob).as_deref(), Some("/x/dir"));

        // The one the widening actually needed.
        let notebook = r#"{"tool_name":"NotebookRead","tool_input":{"notebook_path":"/x/n.ipynb"}}"#;
        assert_eq!(
            edit_path_in(notebook).as_deref(),
            Some("/x/n.ipynb"),
            "a notebook names its target differently, and an unfound path is judged as no path"
        );

        // Cursor's flat spelling, and the absence case — so the test cannot
        // pass by the extractor returning something for everything.
        let flat = r#"{"file_path":"/x/b.txt"}"#;
        assert_eq!(edit_path_in(flat).as_deref(), Some("/x/b.txt"));
        let none = r#"{"tool_name":"Bash","tool_input":{"command":"ls"}}"#;
        assert_eq!(edit_path_in(none), None, "a command names no file");
    }

    struct Stub(Result<Answer, QueryError>);
    impl Store for Stub {
        fn ask(&self, _: serde_json::Value) -> Result<Answer, QueryError> {
            self.0.clone()
        }
        fn ask_value(&self, _: serde_json::Value) -> Result<serde_json::Value, QueryError> {
            // These tests exercise the TEXT path. A stub that answered the
            // structured question too would let a gate test pass against a
            // fixture nobody wrote.
            Err(QueryError::ShapeChanged("this stub answers only the text path".into()))
        }
    }

    /// 28h z20: a plan listed as `inFlight` has a hire working on it; a plan merely waiting for its gate has none.
    #[test]
    fn running_hires_are_the_plans_listed_in_flight() {
        let answer = serde_json::json!({"pending": [
            {"planId": "a", "passedStep": 0, "inFlight": true,  "step": {"index": 1, "tool": "compile_workspace", "arguments": {}}},
            {"planId": "b", "passedStep": 1, "inFlight": false, "step": {"index": 2, "tool": "run_tests", "arguments": {}}},
            {"planId": "c", "passedStep": 0, "inFlight": true,  "step": {"index": 1, "tool": "compile_workspace", "arguments": {}}}
        ]});
        assert_eq!(2, hires_running_in(&answer));
        assert_eq!(0, hires_running_in(&serde_json::json!({"pending": []})), "nothing waiting, nothing running");
        assert_eq!(0, hires_running_in(&serde_json::json!({"unexpected": true})), "an answer of another shape counts none");
    }

    /// 28h-bugfixes H20 (a): the engine's own count of running hires decides when the answer carries it, so a lead waiting
    /// for its hires (its plan has no open step, so no row) is counted; an older engine without it is read by its rows.
    #[test]
    fn running_hires_are_the_engines_own_count_when_it_gives_one() {
        let waiting_lead = serde_json::json!({"pending": [], "hiresRunning": 2});
        assert_eq!(2, hires_running_in(&waiting_lead), "two hires run and no plan has an open step: none were counted");
        let older = serde_json::json!({"pending": [{"planId": "a", "inFlight": true}]});
        assert_eq!(1, hires_running_in(&older), "CONTROL: an engine without the count is read by its in-flight rows");
    }

    fn config(client: &str) -> HookConfig {
        HookConfig {
            url: "http://127.0.0.1:1/mcp".into(),
            token: "t".into(),
            client: client.into(),
            timeout_ms: Some(50),
            field_dir: None,
            recall_gate: None,
            dup_gate: None, seats_dir: None, routes_file: None, state_dir: None,
        }
    }

    /// Records every request it is asked and answers each kind of ask by its own rule, so a test
    /// can say WHAT the hook asked — which verb, which lanes — and not only what came back.
    pub(super) struct Recording {
        seen: std::sync::Mutex<Vec<serde_json::Value>>,
        recall: Result<Answer, QueryError>,
        /// The answer to `duplicate_check`; `None` means the engine could not answer it.
        nominee: Option<serde_json::Value>,
    }
    impl Recording {
        pub(super) fn new(recall: Result<Answer, QueryError>) -> Self {
            Recording { seen: std::sync::Mutex::new(Vec::new()), recall, nominee: None }
        }
        pub(super) fn answering_duplicate_check_with(mut self, answer: serde_json::Value) -> Self {
            self.nominee = Some(answer);
            self
        }
        pub(super) fn requests(&self) -> Vec<serde_json::Value> {
            self.seen.lock().unwrap().clone()
        }
    }
    impl Store for Recording {
        fn ask(&self, q: serde_json::Value) -> Result<Answer, QueryError> {
            self.seen.lock().unwrap().push(q);
            self.recall.clone()
        }
        fn ask_value(&self, q: serde_json::Value) -> Result<serde_json::Value, QueryError> {
            let verb = q.get("kind").and_then(|k| k.as_str()).map(str::to_string);
            self.seen.lock().unwrap().push(q);
            match (verb.as_deref(), &self.nominee) {
                (Some("duplicate_check"), Some(answer)) => Ok(answer.clone()),
                _ => Err(QueryError::ShapeChanged("this stub answers only what a test gave it".into())),
            }
        }
    }

    /// Sprint 28f Stage 8 D2 — the area injection is scoped to JAVA, and a non-Java path
    /// must not even ask.
    ///
    /// **WHAT THIS DOES NOT COVER, said rather than implied.** The end-to-end injection —
    /// ask, memo, show once — is not driven here, because `area_on_open` takes the state
    /// folder from `state::current()`, which no unit test program has (no config sits beside
    /// it). What IS covered: the memo's own
    /// behaviour, in `areamemo`'s four unit tests — unshown until marked, per session and
    /// per package, a name that cannot walk out of its directory, and an unreadable memo
    /// reading as NOT shown so a failure costs a repeated paragraph rather than a lost
    /// orientation — plus the ordering below.
    #[test]
    fn the_area_injection_does_not_fire_on_a_non_java_file() {
        // The stub answers the TEXT path only, so if this reached the area query at all it
        // would fall through anyway — which is why the assertion is about WHICH answer
        // arrives: the ordinary recall's, with its own heading.
        let store = Stub(Ok(Answer::Text("[lesson] a line".into())));
        let out = run(
            Role::ToolRecall,
            &config("claude-code"),
            r#"{"tool_input":{"symbol":"com.example.Importer#classify","file_path":"/src/notes.md"}}"#,
            &store,
        );
        match out {
            Outcome::Emitted(s) => assert!(
                s.contains("NOMINEES"),
                "a non-Java path is the recall's business and not the area's: {s}"
            ),
            other => panic!("expected the ordinary recall: {other:?}"),
        }
    }

    /// The area injection asks the rules, not a literal, which files it opens on.
    #[test]
    fn the_area_injection_asks_the_rules_which_files_it_opens_on() {
        const KOTLIN_ONLY: &str = r#"{"version":1,"editors":["Edit","MultiEdit","NotebookEdit","Write"],"languages":[{"language":"kotlin","extensions":[".kt"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#;
        let under_kotlin = crate::editing_rules::with_rules(KOTLIN_ONLY, || {
            (
                opens_a_file_the_rules_read_through_jawata("/p/src/A.java"),
                opens_a_file_the_rules_read_through_jawata("/p/src/A.kt"),
            )
        });
        assert_eq!((false, true), under_kotlin, "under kotlin-only rules: .java is not read through jawata, .kt is");
        assert!(opens_a_file_the_rules_read_through_jawata("/p/src/A.java"), "under the java rules .java is read through jawata");
        assert!(!opens_a_file_the_rules_read_through_jawata("/p/src/A.md"), "under the java rules .md is not");
    }

    /// Sprint 28f Stage 8 D6 — A FILE EDIT ALONE TRIGGERS NOTHING.
    ///
    /// An `Edit` carries a PATH, a path yields content tokens, and the symptom cue used to
    /// fire on the file's own name — asking the store what it knows about a word like
    /// "importer", into every edit of every file. A tool call is not that lane's moment.
    #[test]
    fn a_bare_edit_asks_nothing_and_says_which_rule_stopped_it() {
        // The stub would ANSWER if asked, so a silence here is the rule and not an
        // empty store — without that, this passes against a store with nothing in it.
        let store = Stub(Ok(Answer::Text("[lesson] a line".into())));
        let out = run(
            Role::ToolRecall,
            &config("claude-code"),
            r#"{"tool_name":"Edit","tool_input":{"file_path":"/src/importer/Classifier.java"}}"#,
            &store,
        );
        match out {
            Outcome::Silent(SilenceReason::NotThisLanesMoment(why)) => {
                assert!(why.contains("no symbol cue"), "the reason names the rule: {why}");
            }
            other => panic!(
                "a bare edit must ask nothing, and must not report it as the store having \
                 nothing — that is a claim about the store: {other:?}"
            ),
        }
    }

    /// THE CONTROL, and without it the rule above is satisfied by a tool path that asks
    /// nothing ever. A payload naming `Type#member` IS a precise question and still fires.
    #[test]
    fn a_tool_call_naming_a_member_still_asks() {
        let store = Stub(Ok(Answer::Text("[lesson] a line".into())));
        let out = run(
            Role::ToolRecall,
            &config("claude-code"),
            r#"{"tool_name":"Read","tool_input":{"file_path":"com.example.Importer#classify"}}"#,
            &store,
        );
        match out {
            Outcome::Emitted(s) => assert!(s.contains("[lesson] a line"), "asked: {s}"),
            other => panic!("a symbol cue keeps its moment on a tool call: {other:?}"),
        }
    }

    /// AND THE SYMPTOM LANE KEEPS ITS OWN MOMENT — the user's words, not a filename's.
    #[test]
    fn a_prompt_still_fires_the_symptom_lane() {
        let store = Stub(Ok(Answer::Text("[lesson] a line".into())));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"the importer classifier regression"}"#,
            &store,
        );
        match out {
            Outcome::Emitted(s) => assert!(
                s.contains("[lesson] a line"),
                "the rule is scoped to the tool-call moment, not to the cue's shape: {s}"
            ),
            other => panic!("expected an emission: {other:?}"),
        }
    }

    /// (i) A TYPED MESSAGE TRIGGERS NO CODE-LANE REQUEST. Ruling 1: the discussion is about jobs,
    /// never about code, and the agent asks the code lane itself when the talk turns to
    /// functionality. The hook asks the lessons and, since Sprint 28g D45, the accepted rules whose
    /// situation the message names — once per cue, and nothing else.
    #[test]
    fn a_typed_message_asks_the_lessons_and_never_the_code_lane() {
        let store = Recording::new(Ok(Answer::Text("[lesson] a line".into())));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"the importer classifier regression"}"#,
            &store,
        );
        assert!(matches!(out, Outcome::Emitted(_)), "PROOF OF LIFE: the lesson arrived: {out:?}");
        let asked = store.requests();
        assert!(!asked.is_empty(), "the hook must have asked something, or this proves nothing");
        for request in &asked {
            assert_eq!(
                Some("recall"),
                request["kind"].as_str(),
                "a typed message asks a recall and no nomination, so no code map: {request}"
            );
            assert_eq!(
                Some("typed_message"),
                request["occasion"].as_str(),
                "it names its OCCASION and the engine owns which lanes that asks (ARCH-C22-5): {request}"
            );
            assert!(request.get("lanes").is_none(), "the lane list is the fallback, not the ask: {request}");
        }
    }

    /// A tool call naming a member asks the lessons and what that member is for.
    #[test]
    fn a_tool_call_naming_a_member_names_its_lanes_and_the_gate_names_its_own() {
        let store = Recording::new(Ok(Answer::Text("[lesson] a line".into())));
        let _ = run(
            Role::ToolRecall,
            &config("claude-code"),
            r#"{"tool_name":"Read","tool_input":{"file_path":"com.example.Importer#classify"}}"#,
            &store,
        );
        let all = store.requests();
        // The ordinary injection asks for text; the recall gate asks for the structured answer.
        let injection: Vec<_> =
            all.iter().filter(|r| r["format"].as_str() == Some("text")).collect();
        assert!(!injection.is_empty(), "PROOF OF LIFE: the injection recall was asked: {all:?}");
        for request in injection {
            assert_eq!(Some("tool_call"), request["occasion"].as_str(), "{request}");
            assert!(request.get("lanes").is_none(), "{request}");
        }
        let gate: Vec<_> = all.iter().filter(|r| r["format"].is_null()).collect();
        assert!(!gate.is_empty(), "PROOF OF LIFE: the recall gate asked as well: {all:?}");
        for request in gate {
            assert_eq!(
                Some("recall_gate"),
                request["occasion"].as_str(),
                "the gate asks records anchored at the member, not the jobs describing it: {request}"
            );
            assert!(request.get("lanes").is_none(), "{request}");
        }
    }

    /// A store that behaves like an engine older than 4.4.10: a request that names an OCCASION is
    /// refused (it knows only lane lists); a request that names lanes is answered.
    struct EngineWithoutOccasions {
        seen: std::sync::Mutex<Vec<serde_json::Value>>,
    }
    impl EngineWithoutOccasions {
        fn new() -> Self {
            EngineWithoutOccasions { seen: std::sync::Mutex::new(Vec::new()) }
        }
        fn requests(&self) -> Vec<serde_json::Value> {
            self.seen.lock().unwrap().clone()
        }
    }
    impl Store for EngineWithoutOccasions {
        fn ask(&self, q: serde_json::Value) -> Result<Answer, QueryError> {
            self.seen.lock().unwrap().push(q.clone());
            if q.get("occasion").is_some() {
                return Err(QueryError::ToolRefused {
                    code: "INVALID_PARAMETER".into(),
                    message: "Invalid parameter 'lane': recall names no lane".into(),
                });
            }
            Ok(Answer::Text("[lesson] a line".into()))
        }
        fn ask_value(&self, q: serde_json::Value) -> Result<serde_json::Value, QueryError> {
            self.seen.lock().unwrap().push(q.clone());
            if q.get("occasion").is_some() {
                return Err(QueryError::ToolRefused {
                    code: "INVALID_PARAMETER".into(),
                    message: "Invalid parameter 'lane': recall names no lane".into(),
                });
            }
            Err(QueryError::ShapeChanged("this stub answers only what a test gave it".into()))
        }
    }

    /// ARCH-C22-5, the client half. The table of which lanes an occasion asks lives in the engine;
    /// the hook names the occasion. An engine that does not know occasions refuses that, and the
    /// hook asks again by lane list, so a studio that lands before its engine (the cache window of
    /// every release) still recalls instead of going silent.
    #[test]
    fn an_engine_that_refuses_the_occasion_is_asked_again_by_lane_list() {
        let store = EngineWithoutOccasions::new();
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"the importer classifier regression"}"#,
            &store,
        );
        assert!(matches!(out, Outcome::Emitted(_)), "the fallback answered, so a lesson arrived: {out:?}");
        let asked = store.requests();
        let first = &asked[0];
        assert_eq!(Some("typed_message"), first["occasion"].as_str(), "{first}");
        let second = &asked[1];
        assert_eq!(serde_json::json!(["experience", "rules"]), second["lanes"], "{second}");
        assert!(second.get("occasion").is_none(), "{second}");
    }

    /// Only the refusal of the occasion is retried. Any other failure is the store's own and is not
    /// asked twice: a second ask of a store that is down would double the wait inside a deadline.
    #[test]
    fn a_failure_that_is_not_the_occasion_is_not_asked_twice() {
        let store = Recording::new(Err(QueryError::Unreachable("the resident is down".into())));
        let _ = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"the importer classifier regression"}"#,
            &store,
        );
        let asked = store.requests();
        assert!(!asked.is_empty());
        for request in &asked {
            assert_eq!(Some("typed_message"), request["occasion"].as_str(), "{request}");
        }
    }

    /// What the engine answers when nothing is ANCHORED to a cue: it says so in words, then offers
    /// a similarity pile. The wording is the producer's (`ExperienceRetrieval`, pinned on its own
    /// side by `RecallSaysTheAbsenceTest`).
    const UNANCHORED_PILE: &str = "NOTHING IS ANCHORED TO THIS CUE — the store holds no entry for \
        it. What follows are NOMINEES ranked by resemblance, not answers.\nIn a similar \
        situation: [lesson] something that merely shares words";

    /// D8e, the second defect: *"recalled candidates are injected into conversational prompts that
    /// cannot use them"*. A prompt that names no symbol has no work item to apply a similarity
    /// pile to, so injecting one — on every turn, under a heading calling the rows candidates —
    /// is noise the reader learns to skip, and then skips the one that mattered.
    #[test]
    fn a_conversational_prompt_gets_no_similarity_pile() {
        let store = Stub(Ok(Answer::Text(UNANCHORED_PILE.into())));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"the importer classifier regression"}"#,
            &store,
        );
        assert!(
            matches!(out, Outcome::Silent(_)),
            "a symptom-only prompt with nothing anchored injects nothing: {out:?}"
        );
    }

    /// The CONTROL for the case above, without which it could pass against a hook that
    /// suppressed every unanchored answer: a prompt that names a symbol is working on
    /// something, and nominees by resemblance may help it.
    #[test]
    fn a_prompt_naming_a_symbol_keeps_its_nominees_when_nothing_is_anchored() {
        let store = Stub(Ok(Answer::Text(UNANCHORED_PILE.into())));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"why does ProjectImporter#isTestSourceRoot return null"}"#,
            &store,
        );
        match out {
            Outcome::Emitted(s) => assert!(s.contains("NOMINEES"), "{s}"),
            other => panic!("a prompt naming a symbol keeps its nominees: {other:?}"),
        }
    }

    #[test]
    fn a_recall_with_an_answer_injects_it() {
        let store = Stub(Ok(Answer::Text("[lesson] a line".into())));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"the importer classifier regression"}"#,
            &store,
        );
        match out {
            Outcome::Emitted(s) => {
                let v: serde_json::Value = serde_json::from_str(&s).unwrap();
                let ctx = v["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
                assert!(ctx.contains("NOMINEES"), "the label must say what these are");
                assert!(ctx.contains("[lesson] a line"));
            }
            other => panic!("expected an emission: {other:?}"),
        }
    }

    #[test]
    fn an_unreachable_store_is_never_reported_as_an_absence() {
        // THE hazard: the resident is down. This must not end the run saying
        // "the store had nothing", which is a claim about the store.
        let store = Stub(Err(QueryError::Unreachable("connection refused".into())));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"importer classifier regression"}"#,
            &store,
        );
        match out {
            Outcome::Silent(SilenceReason::QueryFailed(why)) => {
                assert!(why.contains("Unreachable"), "{why}")
            }
            other => panic!("an unreachable store must be QueryFailed, got {other:?}"),
        }
    }

    #[test]
    fn a_contract_mismatch_is_its_own_reason_never_query_failed() {
        // Sprint 28b D7 (C2 audit F1): the recall path — deleting the
        // ContractMismatch arm folds this into QueryFailed and turns it red.
        let store = Stub(Err(QueryError::ContractMismatch { ours: 1, theirs: "2".into() }));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"importer classifier regression"}"#,
            &store,
        );
        match out {
            Outcome::Silent(SilenceReason::ContractMismatch(detail)) => {
                assert!(detail.contains("ours=1") && detail.contains("theirs=2"), "{detail}");
            }
            other => panic!("a mismatch must be its own typed reason, got {other:?}"),
        }
    }

    #[test]
    fn a_contract_mismatch_on_the_primer_path_is_typed_too() {
        // The finish() arm (primer goes through finish, not the cue loop).
        let store = Stub(Err(QueryError::ContractMismatch { ours: 1, theirs: "3".into() }));
        let out = run(Role::Primer, &config("claude-code"), "{}", &store);
        match out {
            Outcome::Silent(SilenceReason::ContractMismatch(detail)) => {
                assert!(detail.contains("theirs=3"), "{detail}");
            }
            other => panic!("expected the typed mismatch on the primer path, got {other:?}"),
        }
    }

    #[test]
    fn an_observed_absence_says_so_and_is_not_a_failure() {
        let store = Stub(Ok(Answer::Nothing));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"importer classifier regression"}"#,
            &store,
        );
        assert_eq!(Outcome::Silent(SilenceReason::StoreHadNothing), out);
    }

    // ---- D9's reminder: it is ledgered when it is SPOKEN, and only then ----

    fn field_config(client: &str, dir: &std::path::Path) -> HookConfig {
        HookConfig {
            field_dir: Some(dir.to_string_lossy().into_owned()),
            ..config(client)
        }
    }

    fn primer_scratch(name: &str) -> TestDir {
        TestDir::new(&format!("jawata-primer-{name}"))
    }

    /// A field directory that genuinely OWES a reminder: unposted failures in
    /// the pile, no ledger yet, neither switch set.
    fn seed_owed_reminder(dir: &std::path::Path) {
        let mut pile = String::from("{\"pileFormat\":1,\"contract\":1}\n");
        for _ in 0..3 {
            pile.push_str(
                "{\"t\":1,\"tool\":\"run_tests\",\"kind\":\"run\",\"ok\":false,\
                 \"code\":\"RUNNER_TIMEOUT\",\"lat\":5,\"client\":\"claude_code\",\
                 \"ver\":\"3_11_0\"}\n",
            );
        }
        std::fs::write(dir.join("pile.jsonl"), pile).unwrap();
        assert!(
            crate::field::reminder_due(dir, 40 * crate::field::REMINDER_INTERVAL_MILLIS)
                .is_some(),
            "the fixture must actually owe a reminder, or the assertions below prove nothing"
        );
    }

    /// 28b closing audit, F3 — the reminder was SWALLOWED and burned its
    /// weekly slot anyway. It was prepended to the primer's HEADING, and
    /// `finish` discards the heading when the store answers `Nothing`, but
    /// `record_reminded` had already fired. Observed live:
    /// `role primer: SILENT [store-had-nothing]` while `reminded.log` gained a
    /// `shown` line — the user was told nothing, the ledger said he was, and
    /// the next reminder was blocked for seven days.
    #[test]
    fn a_reminder_owed_still_reaches_the_user_when_the_store_has_nothing() {
        let dir = primer_scratch("empty-store");
        seed_owed_reminder(&dir);
        let store = Stub(Ok(Answer::Nothing));
        let out = run(Role::Primer, &field_config("claude-code", &dir), "{}", &store);
        match &out {
            Outcome::Emitted(s) => {
                let v: serde_json::Value = serde_json::from_str(s).unwrap();
                let ctx = v["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
                assert!(
                    ctx.contains("/report") && ctx.contains("failed tool calls"),
                    "the reminder itself is the injected context when the primer has \
                     nothing else to say: {ctx}"
                );
                assert!(
                    !ctx.contains("domain primer"),
                    "and it does not carry a heading for an answer that does not exist: {ctx}"
                );
            }
            other => panic!("a reminder that is owed must reach the user: {other:?}"),
        }
        let (last_shown, strikes) = crate::field::reminder_ledger(&dir);
        assert!(last_shown > 0, "a SPOKEN reminder is ledgered");
        assert_eq!(1, strikes, "and counts one unanswered strike");
    }

    /// The other half: a reminder the client never saw is still OWED. Anything
    /// that stops the primer emitting must leave the ledger untouched — the
    /// exact discipline `observer.rs` already follows for the nudge
    /// ("Recorded ONLY on a real emission").
    #[test]
    fn a_reminder_the_user_never_saw_is_not_ledgered() {
        let dir = primer_scratch("suppressed");
        seed_owed_reminder(&dir);
        // The store never answered. The primer stays silent with the FAILURE as
        // its reason — the dead-channel fold's numerator depends on that
        // classification, so the reminder cannot claim the slot here.
        let store = Stub(Err(QueryError::Unreachable("connection refused".into())));
        let out = run(Role::Primer, &field_config("claude-code", &dir), "{}", &store);
        assert!(
            matches!(out, Outcome::Silent(SilenceReason::QueryFailed(_))),
            "the store failure stays the reason: {out:?}"
        );
        assert_eq!(
            (0, 0),
            crate::field::reminder_ledger(&dir),
            "nothing was spoken, so nothing is recorded and the reminder is still owed"
        );
    }

    /// And the ordinary path still works: the store answered, so the reminder
    /// rides the primer's own opening and IS ledgered.
    #[test]
    fn a_reminder_rides_a_primer_that_has_something_to_say() {
        let dir = primer_scratch("with-answer");
        seed_owed_reminder(&dir);
        let store = Stub(Ok(Answer::Text("[domain] this codebase indexes ledgers".into())));
        let out = run(Role::Primer, &field_config("claude-code", &dir), "{}", &store);
        match &out {
            Outcome::Emitted(s) => {
                let v: serde_json::Value = serde_json::from_str(s).unwrap();
                let ctx = v["hookSpecificOutput"]["additionalContext"].as_str().unwrap();
                assert!(ctx.contains("/report"), "the reminder is there: {ctx}");
                assert!(ctx.contains("indexes ledgers"), "and so is the primer: {ctx}");
            }
            other => panic!("expected both: {other:?}"),
        }
        assert_eq!(1, crate::field::reminder_ledger(&dir).1);
    }

    /// Cursor's prompt hook cannot inject context — the role table says so.
    /// That is quiet BY DESIGN, and it must not read as a dead channel: with
    /// `cannot-inject` here, every Cursor machine's user-prompt channel folded
    /// as permanently dead — a built-in false alarm (C2 audit F2).
    #[test]
    fn cursor_queries_the_prompt_hook_but_emits_nothing() {
        let store = Stub(Ok(Answer::Text("[lesson] a line".into())));
        let out = run(
            Role::UserPrompt,
            &config("cursor"),
            r#"{"prompt":"importer classifier regression"}"#,
            &store,
        );
        assert_eq!(Outcome::Silent(SilenceReason::RecordedNotInjected), out);
        assert!(
            crate::field::LEGITIMATELY_QUIET.contains(&"recorded-not-injected"),
            "and the fold must classify it as quiet, not dead"
        );
    }

    /// C2 audit F1: the store ANSWERED and the answer was unusable — the
    /// historic two-week outage's own mechanism. It is its own reason and
    /// counts toward the dead-channel condition; `query-failed` (nothing
    /// answered at all) does not.
    #[test]
    fn an_answered_but_unusable_reply_is_not_query_failed() {
        for (error, expected) in [
            (QueryError::ShapeChanged("data was null".into()), "ShapeChanged"),
            (
                QueryError::ToolRefused { code: "BAD".into(), message: "m".into() },
                "ToolRefused:BAD",
            ),
        ] {
            match run(
                Role::UserPrompt,
                &config("claude-code"),
                r#"{"prompt":"importer classifier regression"}"#,
                &Stub(Err(error)),
            ) {
                Outcome::Silent(SilenceReason::AnswerUnusable(detail)) => {
                    assert_eq!(expected, detail)
                }
                other => panic!("an answered-but-unusable reply must be typed: {other:?}"),
            }
        }
        // …while never reaching the store keeps its own name.
        match run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"importer classifier regression"}"#,
            &Stub(Err(QueryError::Unreachable("refused".into()))),
        ) {
            Outcome::Silent(SilenceReason::QueryFailed(_)) => {}
            other => panic!("an unreachable store is not an unusable answer: {other:?}"),
        }
    }

    #[test]
    fn a_role_absent_on_the_client_says_so() {
        let store = Stub(Ok(Answer::Text("x".into())));
        assert_eq!(
            Outcome::Silent(SilenceReason::RoleAbsentOnClient),
            run(Role::Stop, &config("cursor"), "{}", &store)
        );
    }

    #[test]
    fn a_moved_payload_is_named_not_treated_as_an_empty_prompt() {
        let store = Stub(Ok(Answer::Text("x".into())));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"userMessage":"the field was renamed"}"#,
            &store,
        );
        match out {
            Outcome::Silent(SilenceReason::PayloadUnreadable(why)) => {
                assert!(why.contains("shape moved"), "{why}")
            }
            other => panic!("a moved payload must name itself: {other:?}"),
        }
    }

    #[test]
    fn a_slash_command_is_skipped_with_the_cue_modules_reason() {
        let store = Stub(Ok(Answer::Text("x".into())));
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"/memorize this"}"#,
            &store,
        );
        match out {
            Outcome::Silent(SilenceReason::NoCues(why)) => assert!(why.contains("SlashCommand")),
            other => panic!("expected NoCues: {other:?}"),
        }
    }

    #[test]
    fn the_whole_pipeline_survives_every_shape_without_panicking() {
        // The boundary catches panics; not needing it is better.
        let stubs = [
            Ok(Answer::Text("x".into())),
            Ok(Answer::Nothing),
            Err(QueryError::Status(503)),
            Err(QueryError::ShapeChanged("data moved".into())),
            Err(QueryError::ToolRefused { code: "X".into(), message: "y".into() }),
        ];
        let payloads = ["", "{}", "not json", r#"{"prompt":""}"#, r#"{"prompt":"a b c"}"#];
        for stub in stubs {
            for payload in payloads {
                for client in ["claude-code", "cursor", "windsurf"] {
                    for role in [Role::Primer, Role::UserPrompt, Role::Guard, Role::Stop] {
                        let out = run(role, &config(client), payload, &Stub(stub.clone()));
                        // C5 audit F7: `len() > 3` made this a panic smoke
                        // test wearing an assertion, and the Emitted arm was
                        // never checked at all. Both arms now carry a real
                        // obligation — anything we emit must be JSON the
                        // client can read, and anything silent must name a
                        // cause a log could print.
                        match out {
                            Outcome::Emitted(text) => {
                                serde_json::from_str::<serde_json::Value>(&text).unwrap_or_else(
                                    |e| panic!("emitted non-JSON for {role:?}/{client}: {e}\n{text}"),
                                );
                                assert!(!text.contains('\n'), "an emission must be one line");
                            }
                            Outcome::Silent(reason) => {
                                // C5 audit round 2, R5: "non-empty and contains
                                // an uppercase char" is true of every derived
                                // Debug on a PascalCase enum — it could not
                                // fail. The real obligation is that the reason
                                // FITS: a run that never reached the store must
                                // not claim the store had nothing, which is the
                                // specific lie this crate exists to stop.
                                if matches!(reason, SilenceReason::StoreHadNothing) {
                                    assert!(
                                        matches!(stub, Ok(Answer::Nothing)),
                                        "reported StoreHadNothing for {role:?}/{client} with \
                                         payload {payload:?} while the store answered \
                                         {stub:?} — that is a claim about the store this run \
                                         never earned"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }

        use crate::stop::{Autonomy, StopFacts, StopVerdict, Turn, ToolUse};

    /// THE WIRE TEST. Seeding `Role::Stop => stop_gate(...)` back to
    /// `CannotInject` left all eleven suites green — the gate was HOLLOW, the
    /// very shape this sprint exists to catch, one hour after building the
    /// detector for it. Every assertion below goes through `run`, so the arm
    /// in the match is load-bearing.
    fn transcript(body: &str) -> TestDir {
        let p = TestDir::new("jawata-stopwire").child(format!("t-{}.jsonl", body.len()));
        std::fs::write(&p, body).unwrap();
        p
    }


    #[test]
    fn stop_reaches_the_gate_through_run() {
        // A turn with no communicator and nothing armed. Autonomy is Unknown in
        // production today, so the honest outcome is the RECORDED reason — not
        // a block, and not the inherited CannotInject the hollow arm produced.
        let p = transcript(
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"done\"}]}}\n",
        );
        // serde_json, NOT format!. A Windows path is C:\Users\... and a raw
        // backslash in a JSON string is an ESCAPE — the payload parsed on Linux
        // and was invalid JSON on Windows, where these tests had never run until
        // the crate's tests became a CI gate.
        let payload = serde_json::json!({
            "transcript_path": p.as_path(), "stop_hook_active": false
        }).to_string();
        let out = run(Role::Stop, &config("claude-code"), &payload, &Stub(Ok(Answer::Nothing)));
        // The review rule went back to decision-class scope on 2026-08-20, so a
        // ROUTINE turn like this one is allowed and the honest outcome is the
        // recorded reason. Seeding the arm back to CannotInject still breaks
        // this, which is what the wire test is for.
        assert_eq!(
            Outcome::Silent(SilenceReason::AutonomyUnknown),
            out,
            "Stop must reach the gate and record why it did not enforce"
        );
    }

    #[test]
    fn a_stop_payload_without_a_transcript_names_itself_through_run() {
        let out = run(Role::Stop, &config("claude-code"), "{}", &Stub(Ok(Answer::Nothing)));
        assert_eq!(Outcome::Silent(SilenceReason::NoTranscript), out);
    }

    /// The gate's blocking path renders the third dialect. Driven at the
    /// judge+emit seam because production cannot yet produce `Granted`.
    #[test]
    fn a_block_renders_claudes_stop_dialect() {
        let facts = StopFacts {
            empty_turns: 0,
            review_rounds: 0,
            already_bounced: false,
            bounces: 0,
            turn: Turn { final_text: "summary".into(), launches: vec![], carried: vec![], refusals_emitted: 0, human_window: false, sidechain: false, signoff_emitted: false, interrupted: false, narration: String::new(), degraded_consumed: 0, seats_invoked: vec![], gate_ran: true, changed_code: false, wrote_markdown: false, changed_java_files: vec![], java_edits: vec![], worked_since_push: false, answered_substantially: false, capture: Default::default(), closed: vec![] },
            autonomy: Autonomy::Granted,
            substrate: None,
            reseed_bounces: 0, jobs_missing: None, job_bounces: 0,
            // Rule B is the hire arm only (28hb-12): a running hire whose report does not arrive as a turn is what blocks.
            engine: crate::stop::EngineWatch { hires_running: 1, autonomy_source: "this hook's grant file".into(), ..Default::default() },
        };
        let StopVerdict::Block { reason } = crate::stop::judge(&facts) else {
            panic!("must block");
        };
        let rendered = crate::emit::render(
            crate::roles::Client::ClaudeCode,
            &crate::emit::Emission::StopDecision { reason },
        )
        .expect("claude renders a stop decision");
        let v: serde_json::Value = serde_json::from_str(&rendered).expect("valid JSON");
        assert_eq!("block", v["decision"], "got {rendered}");
        // The blocking rule for this fixture is Rule B — granted, nothing armed,
        // a hire running (28hb-12: the judge is retired). The subject here is the DIALECT, not which rule fired,
        // so it pins that a reason reaches the client at all.
        assert!(v["reason"].as_str().unwrap().contains("RULE B"), "got {rendered}");
    }

    /// Cursor has no Stop event, so the dialect must render to nothing at all
    /// rather than to an empty object a client could read as a decision.
    #[test]
    fn cursor_renders_no_stop_decision() {
        assert_eq!(
            None,
            crate::emit::render(
                crate::roles::Client::Cursor,
                &crate::emit::Emission::StopDecision { reason: "x".into() }
            )
        );
    }

    #[test]
    fn the_communicator_never_counts_as_armed_work() {
        let c = ToolUse {
            name: "Agent".into(),
            subagent: Some("communicator".into()),
            backgrounded: false,
            id: None,
            task: None,
            completed: false,
            output: None,
        };
        assert!(!c.arms_work(), "a foreground consultation has answered; nothing is pending");
    }

    /// HOLLOW-WIRE FIX. A sweep that seeded every arm of `run` found the guard
    /// arm load-bearing for NOTHING: `guard::judge` is well unit-tested, but no
    /// test drove it through the pipeline, so the arm could be deleted and all
    /// 132 tests stayed green. Production reaches it; a regression would not
    /// have been caught.
    #[test]
    fn the_guard_reaches_its_verdict_through_run() {
        let out = run(
            Role::Guard,
            &config("claude-code"),
            r#"{"tool_input":{"command":"grep -rn 'foo' src/main/java/Thing.java"}}"#,
            &Stub(Ok(Answer::Nothing)),
        );
        match out {
            Outcome::Emitted(s) => {
                let v: serde_json::Value = serde_json::from_str(&s).unwrap();
                assert_eq!("deny", v["hookSpecificOutput"]["permissionDecision"], "got {s}");
            }
            other => panic!("the guard must decide through run: {other:?}"),
        }
    }

    /// A state folder of a test's own, over a TestDir that removes itself: no test here touches a real home.
    fn state_scratch(name: &str) -> (TestDir, crate::state::StateDir) {
        let dir = TestDir::new(&format!("jawata-pipeline-{name}"));
        let state = crate::state::StateDir::new(dir.to_path_buf());
        (dir, state)
    }

    fn denial_reason(out: &Outcome) -> Option<String> {
        match out {
            Outcome::Emitted(s) => {
                let v: serde_json::Value = serde_json::from_str(s).unwrap();
                (v["hookSpecificOutput"]["permissionDecision"] == "deny")
                    .then(|| v["hookSpecificOutput"]["permissionDecisionReason"].as_str().unwrap_or("").to_string())
            }
            _ => None,
        }
    }

    /// D46 STAGE 25 A3 — AN AGENT CANNOT RUN THE TWO SWITCHES. A Skill call naming `autocontinue`
    /// or `autocontinue-off`, in any spelling the harness might give it, is denied with the reason
    /// that names the rule; every other skill, and every other tool carrying the word, passes.
    /// Driven through `run`, the real entry the PreToolUse hook takes.
    #[test]
    fn an_agents_skill_call_of_either_autocontinue_command_is_refused() {
        let session = format!("a3-skill-{}-{}", std::process::id(), line!());
        let guard = |tool: &str, input: serde_json::Value| {
            let payload = serde_json::json!({ "session_id": session, "tool_name": tool, "tool_input": input }).to_string();
            run(Role::Guard, &config("claude-code"), &payload, &Stub(Ok(Answer::Nothing)))
        };
        for skill in ["autocontinue", "/autocontinue", "autocontinue-off", "/autocontinue-off", "jawata:autocontinue-off", "AutoContinue"] {
            let out = guard("Skill", serde_json::json!({ "skill": skill }));
            let reason = denial_reason(&out).unwrap_or_else(|| panic!("{skill:?} must be refused: {out:?}"));
            assert!(reason.contains("TYPED COMMAND"), "the refusal names the rule: {reason}");
        }
        // The controls: another skill is not refused, and the word in another tool's input is not a Skill call.
        assert_eq!(None, denial_reason(&guard("Skill", serde_json::json!({ "skill": "btw" }))), "other skills pass");
        assert_eq!(
            None,
            denial_reason(&guard("Skill", serde_json::json!({ "skill": "sprint", "args": "autocontinue" }))),
            "the word in a skill's arguments is not the command"
        );
        assert_eq!(
            None,
            denial_reason(&guard("Read", serde_json::json!({ "file_path": "/home/x/notes-autocontinue.txt" }))),
            "a different tool is not judged by this rule"
        );
    }

    /// Sprint 28g S23 O1/O3 — THE WIRE, NOT THE PART. `watch::judge` has its own unit tests; this
    /// drives real calls through `run`: the first long foreground wait is refused with the
    /// correction, the same class again in the window passes, the call after the refusal carries
    /// the reminder exactly once on the observer's event, the guard's decision is recorded against
    /// each call, and the halt reached the SIGNAL LOG the count reads — written by the hook, read
    /// by `read_kpi`, with nothing typed in between.
    #[test]
    fn tier_one_halts_once_through_run_the_next_call_carries_the_reminder_and_the_count_sees_it() {
        let session = format!("o1-wire-{}-{}", std::process::id(), line!());
        let signals = TestDir::new("o1-signals");
        let (_state_dir, state) = state_scratch("o1-wire");
        let mut observer_config = config("claude-code");
        observer_config.state_dir = Some(state.path().to_string_lossy().into_owned());
        TEST_SIGNAL_DIR.with(|d| *d.borrow_mut() = Some(signals.clone()));
        let payload = |command: &str| {
            serde_json::json!({ "session_id": session, "tool_name": "Bash", "tool_input": { "command": command } })
                .to_string()
        };
        let guard = |command: &str| guard_in(Some(state.clone()), Client::ClaudeCode, &payload(command));

        let first = guard("gh run watch 123 --exit-status");
        let reason = denial_reason(&first).unwrap_or_else(|| panic!("the first long wait is halted: {first:?}"));
        assert!(reason.contains("run_in_background"), "the correction names the way out: {reason}");
        assert_eq!(None, denial_reason(&guard("gh run watch 456 --exit-status")), "the same class passes inside the window");

        let window = crate::watch::load(&state, &session);
        assert_eq!(
            window.calls.iter().map(|c| (c.n, c.refused)).collect::<Vec<_>>(),
            vec![(1, true), (2, false)],
            "the guard's decision is recorded against each call"
        );

        let observer_payload = serde_json::json!({
            "session_id": session,
            "tool_name": "Bash",
            "tool_input": { "command": "ls" },
            "tool_response": { "stdout": "" },
        })
        .to_string();
        let first_look = run(Role::Observer, &observer_config, &observer_payload, &Stub(Ok(Answer::Nothing)));
        match &first_look {
            Outcome::Emitted(s) => assert!(s.contains("run_in_background"), "the reminder rides on the next call: {s}"),
            other => panic!("a halt leaves a reminder for the next call: {other:?}"),
        }
        let second_look = run(Role::Observer, &observer_config, &observer_payload, &Stub(Ok(Answer::Nothing)));
        assert!(
            !matches!(&second_look, Outcome::Emitted(s) if s.contains("run_in_background")),
            "the reminder is delivered once: {second_look:?}"
        );

        // The count: what the hook wrote is what the report reads.
        let log = std::fs::read_to_string(signals.join("outcomes.log")).expect("the hook wrote its signal");
        let kpi = crate::watch::read_kpi(&log, None);
        assert_eq!(kpi.first_tier.get("foreground-wait"), Some(&1), "one halt, counted by its rule: {log}");
        TEST_SIGNAL_DIR.with(|d| *d.borrow_mut() = None);
    }

    /// A reminder is taken only where the client can receive one: on Cursor's observer event
    /// (which cannot inject) it must stay, not be used up unseen.
    #[test]
    fn a_reminder_is_not_used_up_on_a_client_that_cannot_receive_it() {
        let session = format!("o1-cursor-{}-{}", std::process::id(), line!());
        let (_dir, state) = state_scratch("o1-cursor");
        let mut cursor_config = config("cursor");
        cursor_config.state_dir = Some(state.path().to_string_lossy().into_owned());
        crate::watch::set_reminder(&state, &session, "carry the rule");
        let payload = serde_json::json!({ "conversation_id": session, "session_id": session, "tool_name": "Shell" }).to_string();
        let _ = run(Role::Observer, &cursor_config, &payload, &Stub(Ok(Answer::Nothing)));
        assert_eq!(
            crate::watch::take_reminder(&state, &session).as_deref(),
            Some("carry the rule"),
            "a client that cannot inject leaves the reminder for one that can"
        );
    }

    /// Sprint 28g S23 O1 — "Tier 1 makes no model call (asserted on the call record)". The only way
    /// this hook reaches a model is through the resident. Two records are kept while the guard is
    /// driven through `run` for each rule class: every ask of the store, and every connection to
    /// the resident's address (a listener stands where the endpoint points). Neither may move.
    /// A call to a model by some other road is not observable here; there is no other road in this
    /// crate, and `guard` is not handed the store.
    #[test]
    fn the_guard_with_the_observer_makes_no_model_call() {
        struct Recording(std::cell::RefCell<Vec<String>>);
        impl Store for Recording {
            fn ask(&self, a: serde_json::Value) -> Result<Answer, QueryError> {
                self.0.borrow_mut().push(a.to_string());
                Ok(Answer::Nothing)
            }
            fn ask_value(&self, a: serde_json::Value) -> Result<serde_json::Value, QueryError> {
                self.0.borrow_mut().push(a.to_string());
                Err(QueryError::ShapeChanged("recording".into()))
            }
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut cfg = config("claude-code");
        cfg.url = format!("http://{}/mcp", listener.local_addr().unwrap());

        let store = Recording(std::cell::RefCell::new(Vec::new()));
        let (_dir, state) = state_scratch("o1-norecord");
        let session = format!("o1-norecord-{}-{}", std::process::id(), line!());
        let payload = |command: &str| {
            serde_json::json!({ "session_id": session, "tool_name": "Bash", "tool_input": { "command": command } })
                .to_string()
        };
        let mut denied = 0;
        for command in [
            "gh run watch 1",                // foreground-wait
            "build/patch-streak-gate.sh v1", // rogue-gate
            "# jawata-author: a\nls",
            "# jawata-author: b\nls",
            "# jawata-author: c\nls",
            "# jawata-author: d\nls",
            "# jawata-author: e\nls", // script-habit
        ] {
            let out = guard_in(Some(state.clone()), Client::ClaudeCode, &payload(command));
            if denial_reason(&out).is_some() {
                denied += 1;
            }
        }
        assert!(denied >= 3, "the rules really fired in this run ({denied} refusals), or the assertions below are empty");
        assert!(store.0.borrow().is_empty(), "the observer's first tier asked the store: {:?}", store.0.borrow());
        match listener.accept() {
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            other => panic!("the first tier reached the resident: {other:?}"),
        }
    }

    /// 28h D57 (d) — "No observer on the main chat": the hook hires no observer for the person's own
    /// conversation, whatever the Seats view says. Twenty calls of one main-chat turn, with the
    /// observer seat present and switched ON: no window is handed over (no brief, no in-flight
    /// marker) and nothing reaches the resident, where a hire would be made. Watching hired workers
    /// is the engine's, and the rule checks that need no model still refuse.
    #[test]
    fn a_long_main_chat_turn_starts_no_observer_hire() {
        let session = format!("d57d-main-{}-{}", std::process::id(), line!());
        let (_dir, state) = state_scratch("d57d-main");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let seats = TestDir::new("d57d-seats");
        std::fs::write(seats.join("observer.md"), "---\nname: observer\n---\nbody").unwrap();
        let mut cfg = config("claude-code");
        cfg.url = format!("http://{}/mcp", listener.local_addr().unwrap());
        cfg.seats_dir = Some(seats.to_string_lossy().into_owned());
        let payload = |command: &str| {
            serde_json::json!({ "session_id": session, "tool_name": "Bash", "tool_input": { "command": command } })
                .to_string()
        };

        let refused = guard_in(Some(state.clone()), Client::ClaudeCode, &payload("gh run watch 1"));
        for _ in 0..20 {
            guard_in(Some(state.clone()), Client::ClaudeCode, &payload("echo more"));
        }

        let key = sanitize_session(&session);
        let brief = state.join("watch").join(format!("{key}.brief"));
        let marker = state.join("editgate").join(format!("{key}.observer-judging"));
        let (brief_written, marker_written) = (brief.exists(), marker.exists());
        let reached = listener.accept();
        assert!(denial_reason(&refused).is_some(), "the rule checks still refuse: {refused:?}");
        assert!(!brief_written, "a window was handed to an observer for the main chat");
        assert!(!marker_written, "an observer judge was started for the main chat");
        match reached {
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            other => panic!("the main chat's calls reached the resident, where an observer would be hired: {other:?}"),
        }
    }

    /// Same sweep, same hole: every existing test passed `Role::UserPrompt`,
    /// which shares an arm with `ToolRecall`, so the recall role was never
    /// itself exercised. Asserting the EVENT NAME pins the role rather than
    /// merely the shared code path.
    ///
    /// Sprint 28f Stage 8 D6 CHANGED ITS PAYLOAD, not its subject. This test is about the
    /// ROLE reaching the store and emitting a `PreToolUse` envelope; it used a bare `.java`
    /// PATH, which no longer asks anything — a tool call fires on a `Type#member` cue now,
    /// and a path is not one. The member form keeps the test measuring what it names.
    #[test]
    fn tool_recall_reaches_the_store_through_run() {
        let store = Stub(Ok(Answer::Text("[lesson] a line".into())));
        let out = run(
            Role::ToolRecall,
            &config("claude-code"),
            r#"{"tool_input":{"symbol":"com.example.Importer#classify"}}"#,
            &store,
        );
        match out {
            Outcome::Emitted(s) => {
                let v: serde_json::Value = serde_json::from_str(&s).unwrap();
                assert_eq!("PreToolUse", v["hookSpecificOutput"]["hookEventName"], "got {s}");
            }
            other => panic!("expected a PreToolUse recall: {other:?}"),
        }
    }

    /// 3.7.2 dogfood F2, pinned at the run() level: an ABSOLUTE path is not a SLASH
    /// COMMAND. On Linux every absolute path begins with `/`, and applying the typed
    /// slash-command rule to a tool target made every Read/Edit recall silent.
    ///
    /// **Sprint 28f Stage 8 D6 changed the OUTCOME and not the SUBJECT, and this is the
    /// one place that distinction has to be held.** The path is silent now — a tool call
    /// fires on a `Type#member` cue, and a path is not one — so the old assertion (it must
    /// recall, with the `.java` stem as the cue) is gone with the behaviour it guarded.
    /// What survives is the bug this test exists for: the silence must be
    /// `NotThisLanesMoment` and must NEVER be `NoCues(SlashCommand)`, which is the 3.7.2
    /// signature. Asserting the REASON is what keeps the guard pointed at its own subject
    /// rather than at whichever silence happens to be current.
    #[test]
    fn an_absolute_path_is_silent_for_its_lane_and_never_as_a_slash_command() {
        let store = Stub(Ok(Answer::Text("[lesson] a line".into())));
        let out = run(
            Role::ToolRecall,
            &config("claude-code"),
            r#"{"tool_input":{"file_path":"/home/u/org/jawata/core/ProjectImporter.java"}}"#,
            &store,
        );
        match out {
            Outcome::Silent(SilenceReason::NotThisLanesMoment(_)) => {}
            Outcome::Silent(SilenceReason::NoCues(why)) => panic!(
                "the 3.7.2 bug, back: an absolute path read as a slash command ({why})"
            ),
            other => panic!("expected the lane-moment silence: {other:?}"),
        }
    }

    /// The subject-key priority carried over from the script generation: a
    /// rename carrying `symbol` AND `newName` queries the OLD name.
    #[test]
    fn tool_recall_prefers_the_subject_key_over_new_name_and_path() {
        struct SymbolAsserting;
        impl Store for SymbolAsserting {
            fn ask(&self, args: serde_json::Value) -> Result<Answer, QueryError> {
                assert_eq!("com.example.Old#field", args["symbol"]);
                Ok(Answer::Text("[hazard] a line".into()))
            }
            fn ask_value(&self, _: serde_json::Value) -> Result<serde_json::Value, QueryError> {
                Err(QueryError::ShapeChanged("text path only".into()))
            }
        }
        let out = run(
            Role::ToolRecall,
            &config("claude-code"),
            r#"{"tool_input":{"newName":"renamed","symbol":"com.example.Old#field","file_path":"/x/Y.java"}}"#,
            &SymbolAsserting,
        );
        assert!(matches!(out, Outcome::Emitted(_)), "{out:?}");
    }

    /// Sprint 28g D40a — a describing call is silenced DELIBERATELY, and named as such.
    ///
    /// WHAT THIS PROVES, corrected at C14 after an audit measured the first version's claim and
    /// found it false. The original fixture passed `"unit":"com.example.Thing#close"` — a member
    /// FQN. The product sends no such thing: `describeNext` emits `unit` as the unit's own PATH
    /// and `describeDone` consumes it as one, and none of the four describe actions (`area`,
    /// `next`, `done`, `jobs_for`) carries a `#`-bearing string at all. That fabricated `#` is
    /// the single thing that made the recall gate's `member_cues` fire, so the first version's
    /// mutation went red for a reason production traffic never produces.
    ///
    /// MEASURED on the real payload shape, with this arm disabled: the outcome is
    /// `Silent(PayloadUnreadable("the payload carried no recognised tool input — the event shape
    /// moved"))` and the panicking store is NEVER asked. So "nothing is asked" was ALREADY TRUE
    /// before this arm existed, and the deliverable is NOT that it became true.
    ///
    /// What the arm actually buys is honesty, and it is worth having: without it a well-formed
    /// describing call falls through to a diagnostic claiming THE EVENT SHAPE MOVED, which is a
    /// false report about a call the product makes on purpose. With it, the silence says which
    /// lane's moment this is not. The assertion below reads that reason rather than the absence,
    /// because the absence cannot discriminate.
    ///
    /// The store still PANICS if asked — kept as a standing floor rather than as this test's
    /// discriminator, so a future change that DID start asking would fail loudly here.
    #[test]
    fn a_describing_call_is_silenced_by_name_not_by_accident() {
        struct NeverAsk;
        impl Store for NeverAsk {
            fn ask(&self, args: serde_json::Value) -> Result<Answer, QueryError> {
                panic!("a describing call must ask nothing; asked: {args}");
            }
            fn ask_value(&self, args: serde_json::Value) -> Result<serde_json::Value, QueryError> {
                panic!("a describing call must ask nothing; asked: {args}");
            }
        }
        // The shape the product really sends: `unit` is a path, and carries no member cue.
        let real = run(
            Role::ToolRecall,
            &config("claude-code"),
            r#"{"tool_name":"mcp__jawata-javata-dev__experience","tool_input":{"kind":"describe","action":"done","unit":"/tmp/proj/src/com/example/Thing.java","contentHash":"abc"}}"#,
            &NeverAsk,
        );
        match real {
            Outcome::Silent(SilenceReason::NotThisLanesMoment(why)) => {
                assert!(
                    why.contains("describing call"),
                    "the silence must NAME the describing call rather than report a moved event \
                     shape, which is what this payload got before the arm existed: {why}"
                );
            }
            other => panic!("expected the named describing-call silence: {other:?}"),
        }

        // A FORWARD GUARD, labelled as one: no describe action carries a member FQN today, so
        // this shape is hypothetical. If one ever does, the arm must still win over the recall
        // gate — which is the only case where this suppression prevents a real store ask.
        let with_a_member_cue = run(
            Role::ToolRecall,
            &config("claude-code"),
            r#"{"tool_name":"mcp__jawata-javata-dev__experience","tool_input":{"kind":"describe","action":"jobs_for","symbol":"com.example.Thing#close"}}"#,
            &NeverAsk,
        );
        assert!(
            matches!(
                with_a_member_cue,
                Outcome::Silent(SilenceReason::NotThisLanesMoment(_))
            ),
            "a describing call that DID carry a member cue must still be silenced by the verb, \
             not handed to the recall gate: {with_a_member_cue:?}"
        );
    }

    /// THE CONTROL: the suppression is keyed to the verb, so a question on the same member still recalls.
    ///
    /// Until 28h z170 a `record` call recalled too, to show a prior row about the same member before it was written twice. Saving now
    /// draws nothing (D58 (e)): one step with twenty saves drew twenty blocks and stalled the session, and the engine's own answer to a
    /// `record` already says what the store holds about that member.
    #[test]
    fn a_recording_call_draws_nothing_and_a_question_about_the_same_member_still_does() {
        let ask = |kind: &str| {
            run(
                Role::ToolRecall,
                &config("claude-code"),
                &format!(r#"{{"tool_name":"mcp__jawata-javata-dev__experience","tool_input":{{"kind":"{kind}","symbol":"com.example.Thing#close"}}}}"#),
                &Stub(Ok(Answer::Text("[lesson] a prior row".into()))),
            )
        };
        let saved = ask("record");
        assert!(matches!(saved, Outcome::Silent(_)), "{saved:?}");
        let asked = ask("recall");
        assert!(matches!(asked, Outcome::Emitted(_)), "{asked:?}");
    }

    /// The other client's payload shape: the arguments at the top level rather than nested.
    ///
    /// The duplicate gate records this exact trap — a reader of only the nested shape answers
    /// "not describing" for every call from the client that does not nest, which is a
    /// suppression that silently holds for one client and not the other.
    #[test]
    fn a_describing_call_is_recognised_unnested_too() {
        assert!(is_writing_call(
            r#"{"tool_name":"mcp__jawata-patterns__experience","kind":"describe","unit":"com.example.Thing#close"}"#
        ));
        assert!(!is_writing_call(
            r#"{"tool_name":"mcp__jawata-patterns__experience","kind":"recall","symbol":"com.example.Thing#close"}"#
        ));
        assert!(
            !is_writing_call(r#"{"tool_name":"Edit","tool_input":{"kind":"describe"}}"#),
            "a non-experience tool naming a kind is not the cataloguer"
        );
    }

    /// And the TYPED slash-command skip still holds for the prompt role —
    /// the fix must not have widened UserPrompt.
    #[test]
    fn user_prompt_still_skips_slash_commands_after_the_path_fix() {
        let out = run(
            Role::UserPrompt,
            &config("claude-code"),
            r#"{"prompt":"/sprint resume"}"#,
            &Stub(Ok(Answer::Text("x".into()))),
        );
        match out {
            Outcome::Silent(SilenceReason::NoCues(why)) => assert!(why.contains("SlashCommand")),
            other => panic!("expected NoCues(SlashCommand): {other:?}"),
        }
    }

    /// Sprint 28b D8: the observer arm is PORTED — an uneventful payload is
    /// quiet with its own honest reason (nothing-to-observe, legitimately
    /// quiet in the reach fold), never the stub's cannot-inject that read as
    /// a permanently dead channel (C2 audit F2).
    #[test]
    fn the_observer_stays_silent_through_run_and_says_why() {
        let payload = serde_json::json!({
            "tool_name": "search_symbols", "session_id": "s", "tool_input": {}
        })
        .to_string();
        assert_eq!(
            Outcome::Silent(SilenceReason::NothingToObserve),
            run(Role::Observer, &config("claude-code"), &payload, &Stub(Ok(Answer::Nothing)))
        );
    }

    /// N1: the window boundary landing EXACTLY on a record edge used to destroy
    /// the whole record that began there — the unconditional first-line drop.
    #[test]
    fn a_window_boundary_on_a_record_edge_keeps_every_record() {
        let d = TestDir::new("jawata-tail");
        let p = d.join("edge.jsonl");
        // Ten 10-byte records; a 50-byte window falls exactly on an edge.
        let body: String = (0..10).map(|i| format!("L{i:08}\n")).collect();
        std::fs::write(&p, &body).unwrap();
        let got = read_tail(p.to_str().unwrap(), 50).expect("reads");
        assert_eq!(5, got.lines().count(), "five whole records fit the window: {got:?}");
        assert!(got.starts_with("L00000005"), "the edge record must survive: {got:?}");
    }

    /// N2: a window holding no complete record used to come back as an empty
    /// turn — a MANUFACTURED absence, read downstream as "this turn launched
    /// nothing". It must say it could not look.
    #[test]
    fn a_window_with_no_complete_record_is_an_error_not_an_empty_turn() {
        let d = TestDir::new("jawata-tail");
        let p = d.join("no-newline.jsonl");
        std::fs::write(&p, "x".repeat(500)).unwrap();
        assert!(
            read_tail(p.to_str().unwrap(), 50).is_err(),
            "an unreadable window must not become a positive 'nothing happened'"
        );
    }

    #[test]
    fn a_file_smaller_than_the_window_is_returned_whole() {
        let d = TestDir::new("jawata-tail");
        let p = d.join("small.jsonl");
        std::fs::write(&p, "a\nb\nc\n").unwrap();
        assert_eq!("a\nb\nc\n", read_tail(p.to_str().unwrap(), 4096).expect("reads"));
    }

    /// F5: the anti-loop wire. `stop_hook_active` is read from the payload and
    /// feeds `judge`'s short-circuit, but seeding that read to either constant
    /// used to leave all 140 tests green — the valve that stops the gate
    /// wedging a session could be deleted unnoticed. These two drive the same
    /// transcript through `stop_gate` under Granted, differing ONLY in the JSON
    /// key, and must disagree.
    ///
    /// THE FIXTURE CHANGED 2026-08-29, and the reason is the point. It used to
    /// be a bare "done" with no tool calls, which disagreed via RULE B — and
    /// Rule B is now EXCLUDED from the valve, because releasing a retry that
    /// armed nothing is exactly how a session ends up stranded mid-task. Under
    /// that contract both passes block, they agree, and this wire becomes
    /// untestable.
    ///
    /// So the disagreement is driven through a rule the valve still covers: the
    /// length budget. The turn ARMS WORK (a backgrounded Bash), so Rule B has
    /// nothing to say, and its final text is over budget with no communicator —
    /// which blocks on the first pass and is released on the retry. The guard's
    /// purpose is unchanged; only the rule carrying it moved.
    #[test]
    fn the_anti_loop_flag_is_read_from_the_payload() {
        let d = TestDir::new("jawata-antiloop");
        let p = d.join("t.jsonl");
        let long_text = "x".repeat(crate::stop::LENGTH_BUDGET + 200);
        std::fs::write(
            &p,
            format!(
                "{}\n",
                serde_json::json!({
                    "type": "assistant",
                    "message": {"content": [
                        {"type": "tool_use", "name": "Bash",
                         "input": {"run_in_background": true}},
                        {"type": "text", "text": long_text}
                    ]}
                })
            ),
        )
        .unwrap();

        let first = serde_json::json!({"transcript_path": p, "stop_hook_active": false}).to_string();
        let again = serde_json::json!({"transcript_path": p, "stop_hook_active": true}).to_string();

        let blocked = stop_gate(Client::ClaudeCode, &first, crate::stop::Autonomy::Granted, &Stub(Err(QueryError::Status(503))));
        assert!(
            matches!(blocked, Outcome::Emitted(_)),
            "first pass under autonomy must block: {blocked:?}"
        );
        let allowed = stop_gate(Client::ClaudeCode, &again, crate::stop::Autonomy::Granted, &Stub(Err(QueryError::Status(503))));
        assert!(
            !matches!(allowed, Outcome::Emitted(_)),
            "a second pass must NOT block again — that wedges the session: {allowed:?}"
        );
    }

    /// A store that says only how many hires of the engine run (28hb-12 coverage: the deleted gate tests used this stub).
    struct HiresRunning(usize);
    impl Store for HiresRunning {
        fn ask(&self, _: serde_json::Value) -> Result<Answer, QueryError> {
            Err(QueryError::Status(503))
        }
        fn ask_value(&self, _: serde_json::Value) -> Result<serde_json::Value, QueryError> {
            Err(QueryError::ShapeChanged("this stub answers only the hire count".into()))
        }
        fn hires_running(&self) -> usize {
            self.0
        }
    }

    /// A payload for a session whose grant is THIS HOOK'S OWN FILE (written in a state folder of the test's own, which the
    /// gate reads through `stop_gate_in`), over a transcript whose last turn armed nothing. Returns the payload, the state
    /// folder and the two TestDirs that remove themselves.
    fn a_granted_stop_payload(label: &str) -> (String, crate::state::StateDir, (TestDir, TestDir)) {
        let session = format!("{label}-{}-{}", std::process::id(), line!());
        let state_folder = TestDir::new(&format!("jawata-pipeline-{label}"));
        let state = crate::state::StateDir::new(state_folder.to_path_buf());
        std::fs::create_dir_all(state.join("autonomy")).unwrap();
        std::fs::write(state.join("autonomy").join(sanitize_session(&session)), "0").unwrap();
        let d = TestDir::new("jawata-hire-gate");
        let p = d.join("t.jsonl");
        std::fs::write(&p, "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"done\"}]}}\n").unwrap();
        let payload = serde_json::json!({"session_id": session, "transcript_path": p, "stop_hook_active": false}).to_string();
        (payload, state, (state_folder, d))
    }

    /// 28hb-12 coverage lost with the judge: THE ENGINE'S HIRE COUNT REACHES THE GATE. Under this hook's own grant file a
    /// hire's report does not arrive as a turn, so a stop with a hire running is held and told to call `hire_wait`; the
    /// same stop with no hire running is allowed.
    #[test]
    fn the_stop_gate_waits_for_a_hire_the_engine_has_running() {
        let (payload, state, _folder) = a_granted_stop_payload("hire-gate");
        let held = stop_gate_in(Some(state), Client::ClaudeCode, &payload, crate::stop::Autonomy::Granted, &HiresRunning(1));
        let Outcome::Emitted(rendered) = &held else {
            panic!("a running hire must hold the stop: {held:?}");
        };
        assert!(rendered.contains("RULE B") && rendered.contains("hire_wait"), "the block says to collect the report: {rendered}");

        let (payload, state, _folder) = a_granted_stop_payload("hire-gate-none");
        let free = stop_gate_in(Some(state), Client::ClaudeCode, &payload, crate::stop::Autonomy::Granted, &HiresRunning(0));
        assert!(!matches!(free, Outcome::Emitted(_)), "CONTROL: no hire running, nothing armed: the stop is allowed: {free:?}");
    }

    /// 28hb-12 coverage lost with the judge: THE REPEAT CHECK IS WIRED THROUGH THE GATE. The same hire block on a state
    /// that did not move is served once; the second identical stop passes, and a changed state (a second hire) is served again.
    #[test]
    fn the_stop_gate_lets_the_same_rule_b_block_through_the_second_time_on_an_unmoved_state() {
        let (payload, state, _folder) = a_granted_stop_payload("hire-repeat");
        let granted = crate::stop::Autonomy::Granted;
        let first = stop_gate_in(Some(state.clone()), Client::ClaudeCode, &payload, granted, &HiresRunning(1));
        let second = stop_gate_in(Some(state), Client::ClaudeCode, &payload, granted, &HiresRunning(1));
        assert!(matches!(first, Outcome::Emitted(_)), "the first stop is held: {first:?}");
        assert!(!matches!(second, Outcome::Emitted(_)), "the second identical stop passes: {second:?}");

        // CONTROL, in a session of its own (a third empty stop would meet the ceiling): a state that moved is served again.
        let (payload, state, _folder) = a_granted_stop_payload("hire-moved");
        let first = stop_gate_in(Some(state.clone()), Client::ClaudeCode, &payload, granted, &HiresRunning(1));
        let moved = stop_gate_in(Some(state), Client::ClaudeCode, &payload, granted, &HiresRunning(2));
        assert!(matches!(first, Outcome::Emitted(_)), "the first stop is held: {first:?}");
        assert!(matches!(moved, Outcome::Emitted(_)), "a second hire changes the state, so the block is served again: {moved:?}");
    }

    /// F2: the probe-is-newline branch was correct but UNFORCED — mutating its
    /// guard to `if true` left all 141 tests green. The existing manufactured-
    /// absence test uses a window with no newline at all, so it takes the other
    /// branch.
    #[test]
    fn a_window_whose_only_newline_is_the_probe_byte_is_an_error() {
        let d = TestDir::new("jawata-probe");
        let p = d.join("probe.jsonl");
        // 60 bytes: a newline exactly at the probe position, then no other.
        let mut body = "A".repeat(9);
        body.push('\n');
        body.push_str(&"B".repeat(50));
        std::fs::write(&p, &body).unwrap();
        assert!(
            read_tail(p.to_str().unwrap(), 50).is_err(),
            "a window holding no COMPLETE record must not become an empty turn"
        );
    }

    #[test]
    fn a_probe_newline_followed_by_a_complete_record_is_read() {
        let d = TestDir::new("jawata-probe");
        let p = d.join("probe-ok.jsonl");
        let body = format!("{}\n{}\n", "A".repeat(9), "B".repeat(40));
        std::fs::write(&p, &body).unwrap();
        let got = read_tail(p.to_str().unwrap(), 50).expect("reads");
        assert!(got.starts_with('B'), "the whole record must survive: {got:?}");
    }

    /// F3: the autonomy -> reason branch was unforced — reverting it to always
    /// log `autonomy-unknown` left all 141 tests green, so the moment Studio
    /// supplies real autonomy every judged stop would file a false reason.
    #[test]
    fn a_judged_allow_is_not_logged_as_autonomy_unknown() {
        let d = TestDir::new("jawata-judged");
        let p = d.join("t.jsonl");
        std::fs::write(
            &p,
            // The catch-all rule (every stop needs a communicator pass) is not this
            // test's subject — it is about WHICH allow gets logged — so the pass is
            // part of the fixture.
            concat!(
                "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\"name\":\"Agent\",\"input\":{\"subagent_type\":\"communicator\"}}]}}\n",
                "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"x\"}]}}\n",
            ),
        )
        .unwrap();
        let payload = serde_json::json!({"transcript_path": p, "stop_hook_active": false}).to_string();

        assert_eq!(
            Outcome::Silent(SilenceReason::StopAllowed),
            stop_gate(Client::ClaudeCode, &payload, crate::stop::Autonomy::NotGranted, &Stub(Err(QueryError::Status(503)))),
            "a KNOWN autonomy that allows must not claim it was unknown"
        );
        assert_eq!(
            Outcome::Silent(SilenceReason::AutonomyUnknown),
            stop_gate(Client::ClaudeCode, &payload, crate::stop::Autonomy::Unknown, &Stub(Err(QueryError::Status(503)))),
            "and unknown must still say unknown"
        );
    }

    /// F4 (re-pinned at 28b D8): the Observer table and the code must not
    /// drift apart. The rows now declare the PORTED capability — a store
    /// query (the slip bridge) on both clients, an emission
    /// only where the client can inject (Claude Code's PostToolUse; Cursor's
    /// afterMCPExecution cannot) — and the pipeline actually makes them: a
    /// slip payload emits the steering on Claude Code and is recorded-not-
    /// injected on Cursor.
    #[test]
    fn the_observer_table_matches_what_the_pipeline_does() {
        for client in [Client::ClaudeCode, Client::Cursor] {
            let spec = crate::roles::spec(Role::Observer, client).expect("observer row");
            assert!(spec.concerns.query, "the port bridges slips to the store");
        }
        assert!(crate::roles::spec(Role::Observer, Client::ClaudeCode).unwrap().can_inject);
        assert!(!crate::roles::spec(Role::Observer, Client::Cursor).unwrap().can_inject);
        // An unreadable payload is quiet with its own reason — never a crash,
        // never the dead-channel numerator.
        assert_eq!(
            Outcome::Silent(SilenceReason::PayloadUnreadable("observer payload".into())),
            run(Role::Observer, &config("claude-code"), "", &Stub(Ok(Answer::Nothing)))
        );
    }

}

#[cfg(test)]
mod payload_parsing_tests {
    use super::tests::Recording;
    use super::*;

    /// A byte-order mark must not make a payload unreadable.
    ///
    /// Nine lines of a live Windows silence log said "payload is not JSON:
    /// expected value at line 1 column 1" — every user-prompt and every stop
    /// invocation, so recall and the stop gate were dead on that platform while
    /// the install looked complete. Reproduced by prefixing a BOM: `str::trim`
    /// does not remove U+FEFF (it is format, not whitespace), so it survives the
    /// emptiness check and breaks serde at the first column.
    #[test]
    fn a_byte_order_mark_does_not_make_a_payload_unreadable() {
        let plain = r#"{"prompt":"hello"}"#;
        let with_bom = format!("\u{FEFF}{plain}");

        let a = parse_payload(plain).expect("plain payload parses");
        let b = parse_payload(&with_bom).expect("a BOM-prefixed payload must parse too");
        assert_eq!(a, b, "the BOM must not change the parsed value");
    }

    /// An empty payload keeps its OWN diagnosis, rather than being reported as
    /// malformed JSON. They have different causes and different fixes.
    #[test]
    fn an_empty_payload_is_still_reported_as_empty() {
        for empty in ["", "   ", "\u{FEFF}", "\u{FEFF}  "] {
            match parse_payload(empty) {
                Err(SilenceReason::PayloadUnreadable(m)) => {
                    assert!(m.contains("empty"), "{empty:?} should read as empty, got {m}")
                }
                other => panic!("{empty:?} must be unreadable-empty, got {other:?}"),
            }
        }
    }

    /// A genuinely malformed payload NAMES WHAT IT SAW.
    ///
    /// "payload is not JSON" alone is unfalsifiable: a BOM, a stray log line and
    /// a truncated write all produce it, and a live log full of them could not
    /// be diagnosed without reproducing the bug locally — which is exactly what
    /// this codebase keeps paying for.
    #[test]
    fn a_malformed_payload_reports_the_bytes_it_saw() {
        match parse_payload("not json at all") {
            Err(SilenceReason::PayloadUnreadable(m)) => {
                assert!(m.contains("first bytes:"), "must name the bytes: {m}");
                assert!(m.contains("6e"), "'n' of \"not\" is 0x6e: {m}");
            }
            other => panic!("expected an unreadable payload, got {other:?}"),
        }
    }

    // ---- jawata-mcp#37: our deadline must reach the store -------------------

    use std::time::Duration;

    // ---- Stage 5: the skip signal ----------------------------------------

    /// The skip is an OBSERVATION and must never bounce the agent back into a
    /// turn. The Stop role's only injection shape is a block decision, and the
    /// first version of this reached for it — which would have wedged a session
    /// over a measurement. This pins the rule the code now follows.
    #[test]
    fn a_recall_skip_is_recorded_and_never_blocks_the_stop() {
        let (home, state) = state_scratch("skip");
        let dir = state.path().to_path_buf();

        // A session that took knowledge and said nothing.
        crate::recallledger::record_injected(&dir, "s-skip");
        crate::recallledger::record_injected(&dir, "s-skip");
        let v = crate::recallledger::verdict(&dir, "s-skip");
        assert!(v.is_skip(), "fixture must actually be a skip: {v:?}");

        // The signal is a LOG LINE, not a decision: emitting it must not
        // produce anything the client would read as "block".
        crate::observer::emit_signal(&dir, "recall-skipped", "injected=2 disposed=0");
        let log = std::fs::read_to_string(dir.join("outcomes.log")).unwrap();
        assert!(log.contains("recall-skipped"), "the skip must be recorded: {log}");
        assert!(
            !log.contains("\"decision\"") && !log.to_lowercase().contains("block"),
            "the skip signal must not carry a stop decision: {log}"
        );
        assert!(!home.join(".claude").exists(), "nothing named .claude is made under the state folder");
    }

    /// The false-accusation guard, at the level that matters: a session which
    /// disposed of what it was given is not a skip, so nothing is recorded.
    #[test]
    fn a_session_that_answered_leaves_no_skip() {
        let (_home, state) = state_scratch("noskip");
        let dir = state.path().to_path_buf();

        crate::recallledger::record_injected(&dir, "s-ok");
        crate::recallledger::record_disposition(&dir, "s-ok", "recall-applied");
        assert!(!crate::recallledger::verdict(&dir, "s-ok").is_skip());
    }

    // ---- Stage 4: the recall gate, WIRED ---------------------------------

    struct GateStore {
        anchor: &'static str,
        asked_structured: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }
    impl Store for GateStore {
        fn ask(&self, _: serde_json::Value) -> Result<Answer, QueryError> {
            Ok(Answer::Text("[lesson] the ordinary injection".into()))
        }
        fn ask_value(&self, args: serde_json::Value) -> Result<serde_json::Value, QueryError> {
            self.asked_structured.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            assert_eq!("recall", args["kind"], "the gate asks the store for a recall");
            Ok(serde_json::json!({
                "result": "match",
                "entries": [{"symbol": self.anchor, "summary": "the pool already resolves these"}]
            }))
        }
    }

    fn member_call() -> &'static str {
        r#"{"tool_input":{"symbol":"com.example.Importer#addDependencyEntries"}}"#
    }

    /// This module's own config — the sibling test module's helper is private
    /// to it, and reaching across would couple two test modules for one line.
    fn gate_config(client: &str) -> HookConfig {
        HookConfig {
            url: "http://127.0.0.1:1/mcp".into(),
            token: "t".into(),
            client: client.into(),
            timeout_ms: Some(50),
            field_dir: None,
            recall_gate: None,   // absent = Observe, the shipping default
            dup_gate: None, seats_dir: None, routes_file: None, state_dir: None, // absent = Block, the signed default; left at the real
                                 // default on purpose, so this test would notice the duplicate
                                 // gate answering on a payload the recall gate owns
        }
    }

    fn gate_store(asked: std::sync::Arc<std::sync::atomic::AtomicUsize>) -> GateStore {
        GateStore { anchor: "com.example.Importer#addDependencyEntries", asked_structured: asked }
    }

    /// The payload a real `Write` of a `.java` file arrives as — the write NESTED
    /// under `tool_input`, which is where it actually comes from.
    fn java_write() -> &'static str {
        r#"{"tool_name":"Write","tool_input":{"file_path":"/p/src/Reader.java",
            "content":"/** Parses a unit and resolves bindings. */\nclass R { Tree go(S s){return null;} }"}}"#
    }

    /// The store the duplicate gate talks to: it asserts the question it is
    /// asked, so a gate that reached it with the wrong verb fails here rather
    /// than silently getting an answer meant for something else.
    struct DupStore {
        asked: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        draft_seen: std::sync::Arc<std::sync::Mutex<String>>,
    }
    impl Store for DupStore {
        fn ask(&self, _: serde_json::Value) -> Result<Answer, QueryError> {
            Ok(Answer::Text("[lesson] the ordinary injection".into()))
        }
        fn ask_value(&self, args: serde_json::Value) -> Result<serde_json::Value, QueryError> {
            assert_eq!("duplicate_check", args["kind"], "the duplicate gate's own verb");
            self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            *self.draft_seen.lock().unwrap() =
                args["draft"].as_str().unwrap_or_default().to_string();
            Ok(serde_json::json!({
                "nominees": [{
                    "method": "go",
                    "job": "Parse a compilation unit with binding resolution",
                    "location": "org.jawata.mcp.tools.shared.SourceScan#parse"
                }]
            }))
        }
    }

    /// THE WIRING, for the duplicate gate — and it caught a real defect.
    ///
    /// `dupgate::judge` is unit-tested on its own, and every one of those tests
    /// handed it a payload shaped the way the module expected: the write at the
    /// TOP LEVEL. A real payload nests it under `tool_input`, so the gate read no
    /// draft, answered "no draft methods" and asked the store nothing — inert on
    /// every real write while eleven unit tests stayed green. That is this
    /// repository's recorded failure shape, and only driving `run()` finds it.
    #[test]
    fn the_duplicate_gate_is_on_the_edit_path_and_sees_the_real_payload_shape() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let draft = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let store = DupStore { asked: asked.clone(), draft_seen: draft.clone() };
        let out = run(Role::ToolRecall, &gate_config("claude-code"), java_write(), &store);

        assert_eq!(
            1,
            asked.load(std::sync::atomic::Ordering::SeqCst),
            "the gate never asked the store — it is present but not wired"
        );
        assert!(
            draft.lock().unwrap().contains("Tree go"),
            "and it must forward the DRAFT, not an empty string: {:?}",
            draft.lock().unwrap()
        );
        match out {
            Outcome::Emitted(text) => assert!(
                text.contains("SourceScan#parse") && text.contains("may already be done"),
                "the gate names the nominee: {text}"
            ),
            other => panic!("expected the refusal, got {other:?}"),
        }
    }

    /// Control for the test below: the same rename-shaped Edit of a .java file under the default Java rules is denied.
    #[test]
    fn control_a_rename_shaped_edit_of_a_java_file_is_denied_under_the_java_rules() {
        let store = Recording::new(Ok(Answer::Nothing));
        let edit = r#"{"tool_name":"Edit","tool_input":{"file_path":"/tmp/x/A.java","symbol":"Foo#size","old_string":"class Foo {","new_string":"class Bar {"}}"#;
        let outcome = guard_rules_in(None, Client::ClaudeCode, edit);
        let denied = match &outcome {
            Outcome::Emitted(text) => serde_json::from_str::<serde_json::Value>(text)
                .map(|v| v["hookSpecificOutput"]["permissionDecision"] == "deny")
                .unwrap_or(false),
            Outcome::Silent(_) => false,
        };
        assert!(denied, "the java rules refuse the rename-shaped edit: {outcome:?}");
    }

    /// A rename-shaped Edit of a file whose language the rules do not bind is not refused by the pipeline.
    #[test]
    fn a_rename_shaped_edit_of_a_file_the_rules_do_not_bind_is_not_refused() {
        const KOTLIN_ONLY: &str = r#"{"version":1,"editors":["Edit","MultiEdit","NotebookEdit","Write"],"languages":[{"language":"kotlin","extensions":[".kt"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#;
        let edit = r#"{"tool_name":"Edit","tool_input":{"file_path":"/tmp/x/A.java","symbol":"Foo#size","old_string":"class Foo {","new_string":"class Bar {"}}"#;
        let outcome = crate::editing_rules::with_rules(KOTLIN_ONLY, || guard_rules_in(None, Client::ClaudeCode, edit));
        let denied = match &outcome {
            Outcome::Emitted(text) => serde_json::from_str::<serde_json::Value>(text)
                .map(|v| v["hookSpecificOutput"]["permissionDecision"] == "deny")
                .unwrap_or(false),
            Outcome::Silent(_) => false,
        };
        assert!(!denied, "a file of a language the rules do not bind is not refused: {outcome:?}");
    }

    /// 28h z106: an edit carries the text it replaces, and the engine is given it, so a method
    /// that text already held is not asked about as new.
    #[test]
    fn an_edit_sends_the_text_it_replaces_with_the_draft() {
        let store = Recording::new(Ok(Answer::Nothing)).answering_duplicate_check_with(nominee_answer());
        let edit = r#"{"tool_name":"Edit","tool_input":{"file_path":"/p/src/ReaderTest.java",
            "old_string":"void reads() { assertEquals(1, 1); }",
            "new_string":"void reads() { assertEquals(1, 2); }"}}"#;
        run(Role::ToolRecall, &gate_config("claude-code"), edit, &store);

        let asked = store.requests().into_iter().find(|r| r["kind"].as_str() == Some("duplicate_check"));
        assert_eq!(
            Some("void reads() { assertEquals(1, 1); }"),
            asked.as_ref().and_then(|r| r["replacing"].as_str()),
            "{asked:?}"
        );
    }

    /// (h) 28hb-5: a comment-only Edit of an existing .java file sends no duplicate_check through `run`.
    #[test]
    fn a_comment_only_edit_of_a_java_file_sends_no_duplicate_check() {
        let dir = std::env::temp_dir().join(format!("jawata-row4h-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let file = dir.join("FooTest.java");
        std::fs::write(
            &file,
            "class FooTest {\n    /** Counts the entries which are logged. */\n    @Test void counts() { assertEquals(3, 3); }\n}\n",
        )
        .expect("write the scratch file");
        let payload = serde_json::json!({
            "tool_name": "Edit",
            "tool_input": {
                "file_path": file.to_string_lossy(),
                "old_string": "    /** Counts the entries which are logged. */",
                "new_string": "    /** Counts the entries that are logged. */",
            }
        })
        .to_string();
        let store = Recording::new(Ok(Answer::Nothing)).answering_duplicate_check_with(nominee_answer());
        run(Role::ToolRecall, &gate_config("claude-code"), &payload, &store);
        let asked = store.requests().into_iter().any(|r| r["kind"].as_str() == Some("duplicate_check"));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!asked, "a comment-only edit must not reach the duplicate gate's engine");
    }

    /// 28hb-5 row 4b: a MID-LINE fragment inside a Javadoc line sends no duplicate_check through `run`.
    /// Stripping cannot see such a fragment, so only the file lookup (lies_in_comment) keeps it out.
    #[test]
    fn a_mid_line_fragment_in_a_javadoc_sends_no_duplicate_check() {
        let dir = std::env::temp_dir().join(format!("jawata-row4b-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let file = dir.join("CounterTest.java");
        std::fs::write(
            &file,
            "class CounterTest {\n    /**\n     * Counts the entries which, when skipped, are logged.\n     */\n    void counts() { List<Integer> list = new ArrayList<>(); list.add(5); }\n}\n",
        )
        .expect("write the scratch file");
        let payload = serde_json::json!({
            "tool_name": "Edit",
            "tool_input": {
                "file_path": file.to_string_lossy(),
                "old_string": "entries which, when skipped,",
                "new_string": "entries that, when skipped,",
            }
        })
        .to_string();
        let store = Recording::new(Ok(Answer::Nothing)).answering_duplicate_check_with(nominee_answer());
        run(Role::ToolRecall, &gate_config("claude-code"), &payload, &store);
        let asked = store
            .requests()
            .into_iter()
            .filter(|r| r["kind"].as_str() == Some("duplicate_check"))
            .count();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(0, asked, "a mid-line fragment in a Javadoc must not reach the duplicate gate's engine");
    }

    /// 28hb-5 row 4b control: a fragment inside a CODE line of the same file still makes one duplicate_check.
    #[test]
    fn a_mid_line_fragment_in_code_still_sends_the_duplicate_check() {
        let dir = std::env::temp_dir().join(format!("jawata-row4b-code-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let file = dir.join("CounterTest.java");
        std::fs::write(
            &file,
            "class CounterTest {\n    /**\n     * Counts the entries which, when skipped, are logged.\n     */\n    void counts() { List<Integer> list = new ArrayList<>(); list.add(5); }\n}\n",
        )
        .expect("write the scratch file");
        let payload = serde_json::json!({
            "tool_name": "Edit",
            "tool_input": {
                "file_path": file.to_string_lossy(),
                "old_string": "list.add(5)",
                "new_string": "list.add(6)",
            }
        })
        .to_string();
        let store = Recording::new(Ok(Answer::Nothing)).answering_duplicate_check_with(nominee_answer());
        run(Role::ToolRecall, &gate_config("claude-code"), &payload, &store);
        let asked = store
            .requests()
            .into_iter()
            .filter(|r| r["kind"].as_str() == Some("duplicate_check"))
            .count();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(1, asked, "a code fragment must reach the duplicate gate's engine exactly once");
    }

    /// (f) A WRITE THAT ADDS A METHOD, WITH A NOMINEE AND NO DECLARATION, IS REFUSED — by
    /// default, and the refusal names the nominated job and its location.
    #[test]
    fn a_write_with_a_nominee_and_no_declaration_is_refused_by_default() {
        let store = Recording::new(Ok(Answer::Nothing)).answering_duplicate_check_with(nominee_answer());
        let out = run(Role::ToolRecall, &gate_config("claude-code"), java_write(), &store);
        match out {
            Outcome::Emitted(text) => {
                assert!(text.contains("permissionDecision") && text.contains("deny"), "{text}");
                assert!(text.contains("SourceScan#parse"), "the location is named: {text}");
                assert!(text.contains("Parse a compilation unit"), "and so is the job: {text}");
                assert!(text.contains("jawata-distinct:"), "and both declarations: {text}");
            }
            other => panic!("the default must refuse, got {other:?}"),
        }
    }

    /// (g) THE SAME WRITE, AFTER EITHER DECLARATION IS MADE IN A SHELL COMMAND, PROCEEDS — and it
    /// is the refusal that makes the declaration count.
    #[test]
    fn the_same_write_after_either_declaration_proceeds() {
        for declaration in [
            "echo 'jawata-duplicate: the shared reader cannot see this format'",
            "echo 'jawata-distinct: that job reads files and this one reads a string'",
        ] {
            let (_dir, home) = state_scratch("dup-g");
            let write = sessioned_write("s-g");
            let store = Recording::new(Ok(Answer::Nothing)).answering_duplicate_check_with(nominee_answer());
            let ask = || dup_gate_in(Some(&home), Client::ClaudeCode, &gate_config("claude-code"), &write, &store);
            let refused = |o: &Option<Outcome>| matches!(o, Some(Outcome::Emitted(t)) if t.contains("deny"));

            assert!(refused(&ask()), "PROOF OF LIFE: refused first");
            note_duplicate_declaration(Some(&home), &shell_payload("s-g", declaration));
            assert!(!refused(&ask()), "{declaration}: the repeated write proceeds");
        }
    }

    fn sessioned_write(session: &str) -> String {
        serde_json::json!({
            "session_id": session,
            "tool_name": "Write",
            "tool_input": {"file_path": "/p/src/Reader.java", "content": "class R { Tree go(S s){return null;} }"}
        })
        .to_string()
    }

    fn shell_payload(session: &str, command: &str) -> String {
        serde_json::json!({
            "session_id": session,
            "tool_name": "Bash",
            "tool_input": {"command": command}
        })
        .to_string()
    }

    /// A DECLARATION WITH NO REFUSAL TO ANSWER OPENS NOTHING: said before any nominee was shown, or
    /// a command that merely mentions the token, it is not a judgement about anything.
    #[test]
    fn a_declaration_before_any_refusal_or_a_mere_mention_opens_nothing() {
        let (_dir, home) = state_scratch("dup-pre");
        let write = sessioned_write("s-pre");
        let store = Recording::new(Ok(Answer::Nothing)).answering_duplicate_check_with(nominee_answer());
        let ask = || dup_gate_in(Some(&home), Client::ClaudeCode, &gate_config("claude-code"), &write, &store);
        let refused = |o: &Option<Outcome>| matches!(o, Some(Outcome::Emitted(t)) if t.contains("deny"));

        // Before the gate has said anything.
        note_duplicate_declaration(Some(&home), &shell_payload("s-pre", "echo 'jawata-distinct: said in advance'"));
        assert!(refused(&ask()), "a declaration made before any refusal must not wave the write through");

        // A command that merely mentions the token.
        note_duplicate_declaration(Some(&home), &shell_payload("s-pre", "grep -rn \"jawata-distinct:\" src"));
        assert!(refused(&ask()), "a grep that names the token is not a declaration");
    }

    /// (h) WITH THE ENGINE UNAVAILABLE THE WRITE PROCEEDS — an outage is not a work stoppage.
    #[test]
    fn an_unavailable_engine_does_not_hold_the_write() {
        let store = Recording::new(Ok(Answer::Nothing)); // no nominee: duplicate_check errors
        let out = run(Role::ToolRecall, &gate_config("claude-code"), java_write(), &store);
        assert!(
            !matches!(&out, Outcome::Emitted(text) if text.contains("deny")),
            "an engine that cannot answer must never hold a write: {out:?}"
        );
        assert!(
            store.requests().iter().any(|r| r["kind"].as_str() == Some("duplicate_check")),
            "PROOF OF LIFE: the gate did ask, and the engine did fail: {:?}",
            store.requests()
        );
    }

    /// THE WAY OUT OF THE REFUSAL, end to end. A `Write` has no field to carry a declaration, so a
    /// refusal that accepted one only inside the call could never be satisfied. The agent says it in
    /// a shell command; the guard records it; the repeated write proceeds — ONCE.
    #[test]
    fn a_shell_declaration_lets_the_repeated_write_through_once() {
        let (_dir, home) = state_scratch("dup-pipe");
        let write = serde_json::json!({
            "session_id": "s-dup",
            "tool_name": "Write",
            "tool_input": {
                "file_path": "/p/src/Reader.java",
                "content": "class R { Tree go(S s){return null;} }"
            }
        })
        .to_string();
        let ask = |store: &Recording| {
            dup_gate_in(Some(&home), Client::ClaudeCode, &gate_config("claude-code"), &write, store)
        };
        let refused = |o: &Option<Outcome>| matches!(o, Some(Outcome::Emitted(t)) if t.contains("deny"));

        let store = Recording::new(Ok(Answer::Nothing)).answering_duplicate_check_with(nominee_answer());
        assert!(refused(&ask(&store)), "PROOF OF LIFE: with no declaration the write is refused");

        // The shell command that carries the declaration.
        let say = serde_json::json!({
            "session_id": "s-dup",
            "tool_name": "Bash",
            "tool_input": {"command": "echo 'jawata-distinct: that job reads files, this one reads a string'"}
        })
        .to_string();
        note_duplicate_declaration(Some(&home), &say);

        assert!(!refused(&ask(&store)), "the repeated write proceeds");
        assert!(refused(&ask(&store)), "and the same line covers no second write");
    }

    /// A state folder of a test's own, over a TestDir that removes itself: no test here touches a real home.
    fn state_scratch(name: &str) -> (TestDir, crate::state::StateDir) {
        let dir = TestDir::new(&format!("jawata-pipeline-{name}"));
        let state = crate::state::StateDir::new(dir.to_path_buf());
        (dir, state)
    }

    #[test]
    fn the_bounce_counter_is_kept_under_the_state_folder() {
        let (dir, state) = state_scratch("bounce");
        assert_eq!(
            Some(dir.join("bounces").join("s-bounce")),
            bounce_file_in(Some(&state), "s-bounce"),
            "the counter is bounces/<session> under the state folder"
        );
        assert_eq!(None, bounce_file_in(None, "s-bounce"), "no state folder, no counter");
        assert_eq!(None, bounce_file_in(Some(&state), ""), "no session, no counter");
        assert_eq!(Some(dir.join("bounces")), bounce_dir_in(Some(&state), "s-bounce"));
        assert!(!dir.join(".claude").exists(), "nothing named .claude is made under the state folder");
    }

    #[test]
    fn gate_signals_land_in_the_state_folders_outcomes_log() {
        let (dir, state) = state_scratch("signal");
        emit_gate_signal_in(Some(&state), "duplicate-held", "a.b.C#d");
        let log = std::fs::read_to_string(dir.join("outcomes.log")).expect("outcomes.log sits directly under the state folder");
        assert!(log.contains("duplicate-held") && log.contains("a.b.C#d"), "the signal is in it: {log}");
        assert!(!dir.join(".claude").exists(), "nothing named .claude is made under the state folder");
        emit_gate_signal_in(None, "duplicate-held", "nowhere");
    }

    fn author_payload(tool: &str, session: &str, command: &str) -> String {
        serde_json::json!({
            "session_id": session,
            "tool_name": tool,
            "tool_input": {"command": command}
        })
        .to_string()
    }

    /// 28h-bugfixes H18: ONE shell command that declares both the authoring window and an answer to the
    /// duplicate gate records BOTH. The author branch returned before the duplicate declaration was read,
    /// so the `jawata-distinct:` was dropped and the held write stayed held (the store's record of hires
    /// that returned no change; the main seat's own note: a first declaration "plus a jawata-author
    /// clause did not" clear the hold).
    #[test]
    fn one_command_with_both_declarations_records_the_duplicate_one_too() {
        let (_dir, home) = state_scratch("both");
        let session = format!("both-declarations-{}-{}", std::process::id(), line!());
        crate::dupgate::note_refusal(&home, &session, "pkg.Type#job", "Type.java:1");
        let out = guard_rules_in(
            Some(home.clone()),
            Client::ClaudeCode,
            &author_payload(
                "mcp__jawata__shell",
                &session,
                "echo 'jawata-author: writing the new test; jawata-distinct: that job counts rows, this one counts files'",
            ),
        );
        let taken = crate::dupgate::take_declaration(&home, &session);
        let window_opened = crate::editgate::window_is_open(&home, &session);
        assert!(!is_denial(&out), "a declaration is allowed: {out:?}");
        assert!(window_opened, "CONTROL: the authoring window did not open");
        assert!(
            taken.as_ref().is_some_and(|(declared, _)| declared.reason().contains("counts rows")),
            "the jawata-distinct of a command that also declares jawata-author was dropped"
        );
    }

    /// THE AGENT PROGRAM'S OWN SHELL IS `Bash` IN CLAUDE AND `Shell` IN CURSOR. A `jawata-author:`
    /// declaration made in Cursor's shell opens the authoring window exactly as Claude's does.
    #[test]
    fn a_declaration_in_the_shell_named_shell_opens_the_window_as_bash_does() {
        let (_dir, home) = state_scratch("shell-open");
        let session = format!("shell-author-open-{}-{}", std::process::id(), line!());
        let out = guard_rules_in(Some(home.clone()), Client::ClaudeCode, &author_payload("Shell", &session, "echo jawata-author: adding a new class"));
        assert!(!is_denial(&out), "a declaration is allowed: {out:?}");
        assert!(crate::editgate::window_is_open(&home, &session), "Shell opens the authoring window");
    }

    /// P1: jawata's own shell tool, in the spelling Claude Code gives it, opens the authoring window.
    #[test]
    fn a_declaration_in_jawatas_shell_tool_opens_the_window() {
        let (_dir, home) = state_scratch("jawata-shell-open");
        let session = format!("jawata-shell-open-{}-{}", std::process::id(), line!());
        let out = guard_rules_in(
            Some(home.clone()),
            Client::ClaudeCode,
            &author_payload("mcp__jawata-javata-dev__shell", &session, "echo jawata-author: adding a new class"),
        );
        assert!(!is_denial(&out), "a declaration is allowed: {out:?}");
        assert!(crate::editgate::window_is_open(&home, &session), "jawata's shell tool opens the authoring window");
    }

    /// P2: the bare `shell` name Cursor passes opens the authoring window (passes before the change; pins Cursor's spelling).
    #[test]
    fn a_declaration_in_the_bare_shell_tool_opens_the_window() {
        let (_dir, home) = state_scratch("bare-shell-open");
        let session = format!("bare-shell-open-{}-{}", std::process::id(), line!());
        let out = guard_rules_in(Some(home.clone()), Client::ClaudeCode, &author_payload("shell", &session, "echo jawata-author: adding a new class"));
        assert!(!is_denial(&out), "a declaration is allowed: {out:?}");
        assert!(crate::editgate::window_is_open(&home, &session), "the bare shell name opens the authoring window");
    }

    /// MEASURED 2026-12-02 against cursor-agent 2026.11.19: Cursor sends jawata's own shell tool to a
    /// hook as `MCP:shell` (no server in the name), so that is the spelling a hired Cursor worker's
    /// declaration arrives in. It opens the authoring window as `Bash` does; `MCP:` + another tool does not.
    #[test]
    fn a_declaration_in_the_tool_cursor_names_mcp_shell_opens_the_window() {
        let (_dir, home) = state_scratch("mcp-colon-shell");
        let session = format!("mcp-colon-shell-open-{}-{}", std::process::id(), line!());
        let out = guard_rules_in(Some(home.clone()), Client::ClaudeCode, &author_payload("MCP:shell", &session, "echo jawata-author: adding a new class"));
        assert!(!is_denial(&out), "a declaration is allowed: {out:?}");
        assert!(crate::editgate::window_is_open(&home, &session), "MCP:shell opens the authoring window");
        for (i, tool) in ["MCP:shellfish", "MCP:read_file", "MCP:"].iter().enumerate() {
            let other = format!("mcp-colon-other-{}-{}-{}", std::process::id(), line!(), i);
            let _ = guard_rules_in(Some(home.clone()), Client::ClaudeCode, &author_payload(tool, &other, "echo jawata-author: adding a new class"));
            assert!(!crate::editgate::window_is_open(&home, &other), "{tool} opens no authoring window");
        }
    }

    /// THE PATH A HIRED CURSOR WORKER TAKES, through the guard's own entry point and not around it: a
    /// write was held (a pending note), the worker declares in jawata's shell, which Cursor names
    /// `MCP:shell`, and the declaration must be recorded for the repeat write. The test above it
    /// calls `note_duplicate_declaration` directly, which skips the tool-name check, so it stayed
    /// green while the live declaration was dropped.
    #[test]
    fn a_duplicate_declaration_in_the_tool_cursor_names_mcp_shell_is_recorded() {
        let (_dir, home) = state_scratch("mcp-colon-dup");
        let session = format!("mcp-colon-shell-dup-{}-{}", std::process::id(), line!());
        crate::dupgate::note_refusal(&home, &session, "Nominee#method", "/p/src/Nominee.java");
        let _ = guard_rules_in(
            Some(home.clone()),
            Client::ClaudeCode,
            &author_payload("MCP:shell", &session, "echo 'jawata-distinct: the nominee reads files, this one reads a string'"),
        );
        let taken = crate::dupgate::take_declaration(&home, &session);
        assert!(taken.is_some(), "the declaration made in MCP:shell is recorded for the held write");
    }

    /// MEASURED 2026-12-02 in a Claude Code session whose jawata server is registered as plain `jawata`
    /// (the managed service id): the shell tool is `mcp__jawata__shell`, with no `-` after `jawata`.
    /// A declaration made in it was not recorded, so a repeat write was held again. The name is jawata's
    /// shell; a server whose name merely starts with `jawata` is not.
    #[test]
    fn a_declaration_in_the_shell_of_the_server_named_plain_jawata_is_recorded() {
        let (_dir, home) = state_scratch("plain-jawata-dup");
        let session = format!("plain-jawata-dup-{}-{}", std::process::id(), line!());
        crate::dupgate::note_refusal(&home, &session, "Nominee#method", "/p/src/Nominee.java");
        let _ = guard_rules_in(
            Some(home.clone()),
            Client::ClaudeCode,
            &author_payload("mcp__jawata__shell", &session, "echo 'jawata-distinct: the nominee reads files, this one reads a string'"),
        );
        let taken = crate::dupgate::take_declaration(&home, &session);
        assert!(taken.is_some(), "the declaration made in mcp__jawata__shell is recorded for the held write");

        for (i, tool) in ["mcp__jawatax__shell", "mcp__jawata__shellfish", "mcp__other__shell", "mcp__jawata__"].iter().enumerate() {
            let other = format!("plain-jawata-foreign-{}-{}-{}", std::process::id(), line!(), i);
            let _ = guard_rules_in(Some(home.clone()), Client::ClaudeCode, &author_payload(tool, &other, "echo jawata-author: adding a new class"));
            assert!(!crate::editgate::window_is_open(&home, &other), "{tool} opens no authoring window");
        }
    }

    /// P3: another server's shell tool, and a name that only looks like jawata's shell, open no window.
    #[test]
    fn a_declaration_in_another_servers_shell_tool_does_not_open_the_window() {
        let (_dir, home) = state_scratch("foreign-shell");
        for (i, tool) in ["mcp__other-server__shell", "mcp__jawata-x__shellfish"].iter().enumerate() {
            let session = format!("foreign-shell-{}-{}-{}", std::process::id(), line!(), i);
            let _ = guard_rules_in(Some(home.clone()), Client::ClaudeCode, &author_payload(tool, &session, "echo jawata-author: adding a new class"));
            assert!(!crate::editgate::window_is_open(&home, &session), "{tool} opens no authoring window");
        }
    }

    /// A declaration in Cursor's shell that names a tool and no failure is refused by the same rule as Bash's.
    #[test]
    fn a_declaration_in_the_shell_named_shell_that_names_no_failure_is_refused() {
        let (_dir, home) = state_scratch("shell-refuse");
        let session = format!("shell-author-refuse-{}-{}", std::process::id(), line!());
        let out = guard_rules_in(
            Some(home.clone()),
            Client::ClaudeCode,
            &author_payload("Shell", &session, "echo jawata-author: change_method_signature: broken"),
        );
        assert!(
            matches!(&out, Outcome::Emitted(s) if s.contains("DECLARATION THAT NAMES NO FAILURE")),
            "Shell names no failure is refused: {out:?}"
        );
    }

    /// CONTROL: the same declaration text in a Read call is not a shell command and opens no window.
    #[test]
    fn the_same_declaration_text_in_a_read_call_opens_no_window() {
        let (_dir, home) = state_scratch("read-call");
        let session = format!("shell-author-read-{}-{}", std::process::id(), line!());
        let _ = guard_rules_in(Some(home.clone()), Client::ClaudeCode, &author_payload("Read", &session, "echo jawata-author: adding a new class"));
        assert!(!crate::editgate::window_is_open(&home, &session), "a Read call opens no authoring window");
    }

    fn nominee_answer() -> serde_json::Value {
        serde_json::json!({
            "nominees": [{
                "method": "go",
                "job": "Parse a compilation unit with binding resolution",
                "location": "org.jawata.mcp.tools.shared.SourceScan#parse"
            }]
        })
    }

    /// BLOCK ACTUALLY DENIES — the arm nothing drove.
    ///
    /// `Block` is the signed default and an operator can also set `dup_gate=block`
    /// explicitly; either way the pipeline answers with a PERMISSION DENIAL rather than an
    /// advisory.
    ///
    /// Driving `run()` rather than `judge()` is the point: `judge` never reads the
    /// mode past the kill switch, so Block and Observe are the SAME verdict there.
    /// The whole difference lives in the pipeline, which is what this enters.
    #[test]
    fn block_denies_the_write_and_says_what_to_open() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let store = DupStore {
            asked: asked.clone(),
            draft_seen: std::sync::Arc::new(std::sync::Mutex::new(String::new())),
        };
        let mut config = gate_config("claude-code");
        config.dup_gate = Some("block".into());

        let out = run(Role::ToolRecall, &config, java_write(), &store);

        assert_eq!(
            1,
            asked.load(std::sync::atomic::Ordering::SeqCst),
            "Block must still ASK — a mode that denies without consulting the store \
             would deny every Java write outright"
        );
        match out {
            Outcome::Emitted(text) => {
                // The denial is a permission decision, not an advisory body. Asserting
                // only on the prose would pass over an Observe-shaped emission carrying
                // the same sentence, which is exactly the two arms being confused.
                assert!(
                    text.contains("\"permissionDecision\"") || text.contains("deny"),
                    "Block must render a DENIAL, not the advisory Observe renders: {text}"
                );
                assert!(
                    text.contains("SourceScan#parse"),
                    "and a denial that does not say what to open instead is a wall: {text}"
                );
            }
            other => panic!("Block must emit a decision, got {other:?}"),
        }
    }

    /// THE CONTROL, and without it the case above passes over a pipeline that denies
    /// in BOTH modes — which is the defect an untested Block arm invites.
    #[test]
    fn observe_on_the_same_payload_does_not_deny() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let store = DupStore {
            asked: asked.clone(),
            draft_seen: std::sync::Arc::new(std::sync::Mutex::new(String::new())),
        };
        // The SAME payload and the SAME store; only the mode differs.
        let mut config = gate_config("claude-code");
        config.dup_gate = Some("observe".into());
        let out = run(Role::ToolRecall, &config, java_write(), &store);

        match out {
            Outcome::Emitted(text) => assert!(
                !text.contains("\"permissionDecision\""),
                "observe advises when it is asked for; it must not deny: {text}"
            ),
            other => panic!("expected the advisory, got {other:?}"),
        }
    }

    /// A NON-Java write must not reach the gate at all — the commonest call in
    /// any session, and paying a round trip on each would be the cost that gets
    /// a gate switched off.
    #[test]
    fn a_non_java_write_never_asks() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let store = DupStore {
            asked: asked.clone(),
            draft_seen: std::sync::Arc::new(std::sync::Mutex::new(String::new())),
        };
        let payload = r#"{"tool_name":"Write","tool_input":{"file_path":"/p/notes.md","content":"hi"}}"#;
        let _ = run(Role::ToolRecall, &gate_config("claude-code"), payload, &store);
        assert_eq!(0, asked.load(std::sync::atomic::Ordering::SeqCst));
    }

    /// THE WIRING. `recallgate::judge` is unit-tested on its own, but a pure
    /// function nothing calls is this repository's recorded failure shape — a
    /// release shipped its headline inert exactly that way. So this drives
    /// `run()` and asserts the gate was REACHED: the structured question is one
    /// only the gate asks.
    #[test]
    fn the_gate_is_on_the_tool_recall_path_not_merely_present() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let _ = run(Role::ToolRecall, &gate_config("claude-code"), member_call(), &gate_store(asked.clone()));
        assert_eq!(
            1,
            asked.load(std::sync::atomic::Ordering::SeqCst),
            "the gate never asked the store — it is present but not wired"
        );
    }

    /// OBSERVE IS THE SHIPPING DEFAULT, and observe does not block.
    #[test]
    fn observe_mode_records_but_lets_the_call_through() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        match run(Role::ToolRecall, &gate_config("claude-code"), member_call(), &gate_store(asked)) {
            Outcome::Emitted(text) => assert!(
                text.contains("ordinary injection"),
                "observe must fall through to the normal recall, got: {text}"
            ),
            other => panic!("observe must not hold the call: {other:?}"),
        }
    }

    /// A USER PROMPT IS NOT A TOOL CALL. The gate's soundness claim is that the
    /// record's anchor IS the symbol the call is about; a typed prompt has no
    /// such subject, so the gate must not run there.
    #[test]
    fn the_gate_does_not_run_on_the_user_prompt_role() {
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let _ = run(
            Role::UserPrompt,
            &gate_config("claude-code"),
            r#"{"prompt":"what about com.example.Importer and the bundle pool"}"#,
            &gate_store(asked.clone()),
        );
        assert_eq!(
            0,
            asked.load(std::sync::atomic::Ordering::SeqCst),
            "the gate ran on a typed prompt — it belongs to tool calls only"
        );
    }

    /// FAIL OPEN, against the shape jawata-mcp#37 introduced: an unreadable
    /// knowledge layer must never hold a tool call.
    #[test]
    fn an_unavailable_store_never_holds_the_call() {
        struct Outage;
        fn outage() -> QueryError {
            QueryError::ToolRefused {
                code: "KNOWLEDGE_UNAVAILABLE".into(),
                message: "the store did not answer within 1200ms".into(),
            }
        }
        impl Store for Outage {
            fn ask(&self, _: serde_json::Value) -> Result<Answer, QueryError> {
                Err(outage())
            }
            fn ask_value(&self, _: serde_json::Value) -> Result<serde_json::Value, QueryError> {
                Err(outage())
            }
        }
        match run(Role::ToolRecall, &gate_config("claude-code"), member_call(), &Outage) {
            Outcome::Silent(_) => {}
            Outcome::Emitted(text) => assert!(
                !text.contains("JAWATA GATE"),
                "an outage must never produce a gate hold: {text}"
            ),
        }
    }

    #[test]
    fn the_store_is_told_our_deadline_and_it_fires_before_ours() {
        let mut args = serde_json::json!({"kind": "recall", "symbol": "com.example.Foo#bar"});
        with_budget(&mut args, Duration::from_millis(1_500));
        let budget = args["budget_ms"].as_u64().expect("the budget must travel with the ask");

        assert!(
            budget < 1_500,
            "a store deadline at or past ours is unreachable: its typed answer would arrive \
             after this process has already given up, which is the state #37 was filed about"
        );
        assert!(budget >= BUDGET_FLOOR_MILLIS, "and not so tight it cuts off a healthy read");
    }

    #[test]
    fn an_absurdly_short_timeout_still_asks_for_a_workable_budget() {
        // saturating_sub would otherwise hand the store a 0 ms deadline, and a
        // store told to answer in no time answers UNAVAILABLE every time — a
        // manufactured outage, which is worse than the timeout it replaced.
        let mut args = serde_json::json!({"kind": "recall"});
        with_budget(&mut args, Duration::from_millis(50));
        assert_eq!(BUDGET_FLOOR_MILLIS, args["budget_ms"].as_u64().unwrap());
    }

    #[test]
    fn every_live_ask_carries_the_budget_no_call_site_can_forget_it() {
        // The injection is in `LiveStore::ask`, not at the call sites, so this
        // asserts the seam rather than one caller's discipline. The URL is
        // unroutable on purpose: we are asserting what was SENT, not an answer.
        let live = LiveStore(Endpoint {
            url: "http://127.0.0.1:1/mcp".into(),
            token: "t".into(),
            timeout: Duration::from_millis(1_500),
        }, None);
        // `ask` fails (nothing is listening) — the point is that it fails as an
        // Unreachable transport error, having gone through the budget seam,
        // rather than never reaching it.
        assert!(matches!(
            live.ask(serde_json::json!({"kind": "recall"})),
            Err(QueryError::Unreachable(_))
        ));
        let mut args = serde_json::json!({"kind": "recall"});
        with_budget(&mut args, live.0.timeout);
        assert!(args["budget_ms"].is_number());
    }
}

#[cfg(test)]
mod hires_across_workspaces_tests {
    use super::*;
    use std::time::Duration;

    /// A stand-in engine that answers every question with one hire running.
    fn engine() -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut buffer = [0u8; 8192];
                let _ = stream.read(&mut buffer);
                let inner = serde_json::json!({"success": true, "data": {"pending": [{"inFlight": true}, {"inFlight": false}]}});
                let body = serde_json::json!({"jsonrpc": "2.0", "id": 1, "result": {"content": [{"type": "text", "text": inner.to_string()}]}}).to_string();
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        url
    }

    /// 28h D58 (a): with one server for all workspaces a session can hire in any of them, so a stop asks every engine.
    #[test]
    fn a_stop_counts_the_running_hires_of_every_workspace_in_the_routes_file() {
        let (one, two) = (engine(), engine());
        let dir = std::env::temp_dir().join(format!("jw-hook-routes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let routes = dir.join("routes.json");
        std::fs::write(&routes, serde_json::json!({"workspaces": [{"url": one, "token": "t"}, {"url": two, "token": "t"}]}).to_string()).unwrap();
        let own = Endpoint { url: one.clone(), token: "t".into(), timeout: Duration::from_millis(1_500) };

        assert_eq!(LiveStore(own.clone(), Some(routes.display().to_string())).hires_running(), 2);
        assert_eq!(LiveStore(own.clone(), None).hires_running(), 1, "no routes file: the hook's own engine");
        assert_eq!(LiveStore(own, Some(dir.join("gone.json").display().to_string())).hires_running(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod mutating_tool_tests {
    use super::*;

    /// REL44-37: the answering-then-working gate refuses a WRITE after he has been answered. It matched the
    /// engine's tools bare, and Claude Code names them `mcp__<server>__<tool>`, so a refactoring made after
    /// an answer was never refused - while `Edit` was.
    #[test]
    fn an_engine_tool_that_changes_code_is_a_write_under_the_name_the_client_gives_it() {
        for write in [
            "mcp__jawata-javata-dev__rename_symbol",
            "mcp__jawata-patterns__hierarchy",
            "mcp__jawata-x__data",
            "mcp__jawata-x__dependency",
            "extract",
            "Edit",
            "Bash",
        ] {
            assert!(is_mutating_tool(write), "{write} writes and must be treated as a write");
        }
        for read in [
            "mcp__jawata-javata-dev__search_symbols",
            "mcp__jawata-javata-dev__compile_workspace",
            "mcp__jawata-javata-dev__experience",
            "mcp__jawata-x__move_method", // retired
            "Read",
        ] {
            assert!(!is_mutating_tool(read), "{read} writes nothing and answering him may need it");
        }
    }

    #[test]
    fn the_tools_that_change_something_are_the_rules_editors_and_the_shell() {
        let kotlin = r#"{"version":1,"editors":["Edit","MultiEdit","NotebookEdit","Write"],"languages":[{"language":"kotlin","extensions":[".kt"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#;
        crate::editing_rules::with_rules(kotlin, || {
            assert!(is_mutating_tool("MultiEdit"), "MultiEdit is an editor of the rules");
            assert!(is_mutating_tool("Bash"), "Bash is the shell");
            assert!(!is_mutating_tool("Read"), "Read changes nothing");
        });
        crate::editing_rules::with_rules(r#"{"version":1,"editors":["Poke"],"languages":[]}"#, || {
            assert!(is_mutating_tool("Poke"), "Poke is the rules' only editor");
            assert!(!is_mutating_tool("Write"), "Write is not an editor of these rules");
        });
        crate::editing_rules::with_rules("garbage", || {
            assert!(!is_mutating_tool("Write"), "unusable rules name no editor");
            assert!(is_mutating_tool("Bash"), "Bash still is the shell");
        });
    }
}
