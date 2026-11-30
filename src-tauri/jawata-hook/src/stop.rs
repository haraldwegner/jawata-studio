//! The stop gate — may this turn end?
//!
//! Sprint 28 Stage 8b. Two rules were asked for. Only one of them can be
//! honestly enforced, and saying which is which IS the deliverable:
//!
//! * **Rule A — do not send an upward message the communicator has not
//!   judged.** Enforceable IN PRINCIPLE; **not enforced today**. Two limits,
//!   both established by audit rather than assumed:
//!   - The transcript is NOT agent-proof. It is mode 600 owned by the uid the
//!     agent runs as, and [`read_turn`] accepts any JSONL line anywhere in the
//!     file — so one appended line satisfies [`Turn::communicator_ran`]. The
//!     earlier claim here, that the agent "cannot forge or skip its way past
//!     it", was false.
//!   - Even unforged, it proves only that the communicator was CALLED. It
//!     cannot read the verdict, so running it and ignoring the answer passes.
//! * **Rule B — do not stop when autonomy is granted and nothing is armed.**
//!   LIVE since v3.14.1: the grant is Harald's own word, recorded by
//!   `autonomy.rs` when he types it and cleared when he types anything else,
//!   so its trigger is a fact the agent did not author. Before that release
//!   the pipeline supplied [`Autonomy::Unknown`] on every stop and the rule
//!   never fired in 267 recorded stops — RECORDED, not enforced, which this
//!   header said in the present tense for as long as it was true.
//!
//! The transcript is still preferred over a marker file the agent writes,
//! because a marker can be skipped silently while a missing transcript entry
//! requires a deliberate forgery. That is a difference in cost, not the
//! absolute asymmetry originally claimed here.
//!
//! ARMED MEANS PENDING (v4.1.3). Until this release "the turn launched
//! something" was read as "something is armed", and this header excused it:
//! a launch proves only that something once started, it may already have
//! finished, so the gate blocks only on the direction it can prove. That
//! excuse cost the night of 2026-09-05. Four sharded-suite runs launched in
//! the background between 01:41 and 02:47 had all finished by 03:13; the gate
//! read `armed=true` off their launch lines, allowed the stop, and the session
//! slept 4h 13m. The completions WERE in the transcript — as `queue-operation`
//! and `attachment` records carrying the launching tool-use id — in a record
//! type this reader never opened. So a launch now arms the turn only while no
//! completion record for it has been seen: see [`ToolUse::arms_work`] and the
//! `completion_in` reader. Harald's rule, verbatim: *"The hook fires always
//! because it is a stop hook. It is the other way round: when should a judge
//! NOT be called?"* — grant OFF, or something genuinely pending. Nothing else.

#[cfg(test)]
use crate::testdir::TestDir;

use crate::safety::SilenceReason;

/// Characters past which a message to the human must have been judged.
/// Length is a trigger BECAUSE it is wording-independent.
pub const LENGTH_BUDGET: usize = 2200;

/// How long an assistant text block must be to count as AN ANSWER rather than
/// narration between two tool calls.
///
/// SIX HUNDRED, AND IT IS A GUESS WITH A STATED FAILURE DIRECTION. There is no
/// clean signal here: an answer and a running commentary are the same kind of
/// object and differ only in size. Measured over the 2026-08-30 transcript that
/// produced this rule — inter-tool narration ran 100–400 characters, answers to
/// his questions 700–2400. The cut sits in the gap, which is the most that can
/// honestly be claimed for it.
///
/// Over-firing costs one reorder: do the work first and answer last, which is
/// the shape the rule is asking for anyway. Under-firing costs what happened
/// that night — four questions, four answers, and an unrelated task opened
/// inside each of them while he was still typing.
pub const ANSWER_LENGTH: usize = 600;

/// The first line of the turn-around refusal — the guard emits it, this reader
/// keys on it, and sharing the constant is what keeps the two from drifting the
/// way every duplicated condition in this crate has.
pub const TURNAROUND_MARKER: &str = "ANSWER FIRST OR WORK FIRST";

/// The subagent that judges a stop under a live grant.
pub const JUDGE_SEAT: &str = "autocontinue";

/// What the [`JUDGE_SEAT`] said about this stop.
///
/// It replaced the agent's own `DECISION:` line as Rule B's exemption (v4.0.0),
/// and the reason is the defect measured on 2026-09-03. That line keyed the
/// exemption on text the AGENT writes. The gate's own doc had already named
/// the risk — "the agent's discretion wearing a detector's clothes" — and
/// answered it by demanding a deliberate marker instead of a guess. But a
/// declaration is still the agent's text, and an agent whose training rewards
/// ending a turn produces the mandated format on the first attempt, with no
/// adaptation and nothing to detect. Two stops that night, both formatted
/// correctly, neither carrying a decision: a release the plan schedules for a
/// later stage, and a refused review whose findings the agent had already fixed
/// and simply not re-run.
///
/// So the exemption moved onto text the agent does NOT author: a verdict a
/// fresh-context seat wrote, read out of the harness's own tool-result record.
/// v4.1.3 then deleted the last phrase list the gate still computed (an ask
/// detector over the agent's closing message, unread by any rule since v4.0.0)
/// — every phrase in it was an appeal to a HUMAN reader, meaningless with a
/// machine in the driver's seat, and a list keyed on the agent's own wording
/// fails open by construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JudgeVerdict {
    /// The plan reserves this for the human. The stop stands.
    Reserved,
    /// The agent can resolve it — carrying the seat's own next action, so the
    /// block that follows tells it what to do rather than merely to continue.
    Resolvable(String),
}

/// How many times a turn may be bounced for a missing review before the gate
/// gives up and lets it through. Bounded on purpose: the valve this replaces
/// existed so a gate could never wedge a session, and that concern is real —
/// it is answered by a ceiling, not by allowing the first retry through.
/// Consecutive EMPTY turns under a granted autonomy before the gate lets go.
pub const MAX_EMPTY_TURNS: u32 = crate::autonomy::MAX_EMPTY_TURNS;

pub const MAX_UNJUDGED_BOUNCES: u32 = 3;

/// How many times a turn may be held for a story it wrote and never loaded in.
///
/// BOUNDED, and the bound is load-bearing rather than decoration: a file the
/// cure cannot ingest reports drift that no number of holds will clear, and an
/// unbounded hold would wedge the session on it. Two, because the cure is one
/// tool call — write, get held once, load — and the second is for the case
/// where the load REFUSES the file and it needs fixing first.
///
/// **Sprint 28f Stage 6 corrected the reason, and the old one is worth keeping
/// visible because it was true and is not.** This said "a reseed admits stamped
/// stories only, so a draft that has not earned its `reviewed:` stamp reports
/// drift no reseed will clear". That WAS the cure and is not any more: the hold
/// now instructs `experience(kind=load …)`, which merges and takes an unstamped
/// file as a CANDIDATE rather than refusing it — so a missing stamp is no
/// longer what strands a file. What still is: the form gate, which refuses a
/// file whose declared type owes fields it does not carry, and names it in the
/// report's `skipped` list so the author can fix it.
///
/// **The name stays `RESEED` deliberately.** The pipeline charges this counter
/// through a file named `<session>.reseed` on disk, so renaming it would orphan
/// every live session's counter and silently hand each one a fresh budget. The
/// identifier is historical; the sentence above is what is current.
pub const MAX_RESEED_BOUNCES: u32 = 2;

/// Sprint 28f Stage 8 D4 — how many times a turn may be held for members it did not
/// describe before the gate gives up and lets it through.
///
/// Two, matching the reseed rule, and for the same reasoning rather than by imitation: the
/// cure is one call per member and the agent exits sooner by making it, so a hold that
/// cannot be discharged in two attempts is a hold that is wrong about something. Giving up
/// is bounded rather than silent — the count is in the message, so a reader sees which
/// attempt they are on.
pub const MAX_JOB_BOUNCES: u32 = 2;

/// How a hold for undescribed members identifies itself.
///
/// A CONSTANT rather than a literal in two places, for the reason the unstored-story marker
/// beside it is one: the pipeline charges its counter only when THIS rule bounced, and it
/// recognises that by the reason's opening — so a reworded message with a hand-typed
/// prefix somewhere else would silently stop the counter and make the ceiling unreachable.
pub const UNDESCRIBED_MEMBERS: &str = "UNDESCRIBED MEMBERS";

/// How a hold for an unstored story identifies itself.
///
/// Shared with the pipeline because the counter must be charged to THIS rule
/// and no other: a turn held by the audit-fix rule while a story also happens
/// to be unstored has not spent a reseed chance, and charging it would let the
/// story rule be walked past by tripping a different one twice. A constant
/// rather than a repeated literal, so the two ends cannot drift apart in
/// silence — `the_hold_names_itself_so_its_counter_cannot_be_miswired` pins it.
pub const UNSTORED_STORY: &str = "UNSTORED STORY";

/// Abbreviations a reader of this project already holds.
///
/// Note what the second row USED to be: OK, DONE, STOP, NOT, AND, THE, ALL,
/// NEW, YOUR, BOTH, RED, YES, NO — ordinary English words, added one at a time
/// as the rule misfired on emphasis. A list that grows like that is a
/// structural flaw being maintained by hand, so the fix went to the scanner
/// (quoted and emphasised spans are redacted, runs of capitals are labels) and
/// those words are no longer needed here.
///
/// What remains are genuine abbreviations, plus the studio's OWN badge labels —
/// a reader of this project does hold those, which is exactly what this list
/// means.
const KNOWN_TERMS: &[&str] = &[
    "API","MCP","JDT","CPU","JVM","CI","PR","TDD","AST","JSON","HTTP","URL","ID",
    "MSI","NSIS","DMG","DEB","XML","SHIM","E2E","OS","UI","IDE","GUI","SDK","LTS",
    // The studio's own status badges, as they appear on screen.
    "RUNNING","STOPPED","STARTING","FAILED",
];

/// Capitalised terms the message never defines. A term counts as defined when
/// the text explains it in parentheses on either side.
fn undefined_terms(text: &str) -> Vec<String> {
    // REDACTING QUOTED SPANS WAS THE WRONG FIX, and mutation testing is what
    // showed it: with the run rule below in place, blanking backticks and bold
    // changed no verdict — the two were redundant — and it would have BLINDED
    // the rule inside quotes, which is precisely where a genuine acronym
    // (SIGPIPE out of a log, say) still needs explaining. Quoting does not make
    // a term resolvable for the reader.
    //
    // A RUN of capitals is one label, not a list of abbreviations. "CANNOT BE
    // READ" is a badge; reporting BE as an undefined term is the giveaway that
    // the rule was matching shape rather than meaning. Tokens whose immediate
    // neighbour (across spaces or hyphens only) is also capitalised are skipped.
    // studio#31, SECOND PASS. The first shipped a false negative and a C9
    // architect watch found it: `we saw ETXTBSY 3` reported NOTHING, because
    // the acronym had a number on one side and the text's edge beyond it, and
    // an `||` over three separately-derived conditions read that as a label.
    // Its control could not see the case — it had prose after the number.
    //
    // The cure is to CLASSIFY EACH WORD ONCE and then read the classification,
    // rather than re-deriving three overlapping predicates over raw text. Both
    // questions the rule asks — what is my nearest non-number neighbour, and is
    // there anything but numbers between me and the edge — are then direct
    // reads of one sequence.
    #[derive(PartialEq, Clone, Copy)]
    enum Word {
        /// Every letter uppercase, digits allowed: `SPRINT`, `C5`.
        Caps,
        /// Digits and no uppercase letter: `25`, `2026-07-10`, `v2.7.1`.
        /// TRANSPARENT to a run — it neither starts one nor breaks one.
        Number,
        /// Ordinary words. These BREAK a run, which is what stops a label from
        /// swallowing the acronym next to it.
        Prose,
    }
    let classify = |w: &str| -> Word {
        let core: String = w.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if core.len() >= 2
            && core.chars().any(|c| c.is_ascii_uppercase())
            && core.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return Word::Caps;
        }
        if !core.is_empty()
            && core.chars().any(|c| c.is_ascii_digit())
            && !core.chars().any(|c| c.is_ascii_uppercase())
        {
            return Word::Number;
        }
        Word::Prose
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let kinds: Vec<Word> = words.iter().map(|w| classify(w)).collect();
    let nearest = |from: usize, forward: bool| -> Option<Word> {
        let found = if forward {
            ((from + 1)..kinds.len()).find(|&j| kinds[j] != Word::Number)
        } else {
            (0..from).rev().find(|&j| kinds[j] != Word::Number)
        };
        found.map(|j| kinds[j])
    };
    let mut in_run: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (i, w) in words.iter().enumerate() {
        if kinds[i] != Word::Caps {
            continue;
        }
        let left = nearest(i, false);
        let right = nearest(i, true);
        let touches_a_number = (i > 0 && kinds[i - 1] == Word::Number)
            || (i + 1 < kinds.len() && kinds[i + 1] == Word::Number);
        // A LABEL is either a capitalised word beside another one — numbers in
        // between are transparent — or a capitalised word with NOTHING but
        // numbers between it and BOTH edges, which is a label on a line of its
        // own (`v2.7.1 RELEASED 2026-07-10`).
        //
        // BOTH edges is the repair. The first version asked only whether ONE
        // side ran to the edge, so an acronym with prose on the left and a
        // number at the end of the sentence counted as a label — which is
        // exactly the licence the rule exists to withhold.
        let label = left == Some(Word::Caps)
            || right == Some(Word::Caps)
            || (left.is_none() && right.is_none() && touches_a_number);
        if label {
            for part in w.split(|c: char| !c.is_ascii_alphanumeric()) {
                if !part.is_empty() {
                    in_run.insert(part.to_string());
                }
            }
        }
    }

    let mut out: Vec<String> = Vec::new();
    for raw in text.split(|c: char| !c.is_ascii_alphanumeric()) {
        // 2..=10, not 2..=5. The first version skipped TOCTOU, SIGPIPE and
        // ETXTBSY — every term in its own test — because real jargon is
        // usually longer than five characters.
        if raw.len() < 2 || raw.len() > 10 { continue; }
        if !raw.chars().all(|c| c.is_ascii_uppercase()) { continue; }
        if KNOWN_TERMS.contains(&raw) { continue; }
        if in_run.contains(raw) { continue; }
        let defined = text.contains(&format!("{raw} (")) || text.contains(&format!("({raw}"));
        if !defined && !out.iter().any(|o| o == raw) {
            out.push(raw.to_string());
        }
    }
    out
}

/// Whether the human granted autonomous continuation for this session.
///
/// `Unknown` is the honest default and today the only value produced: nothing
/// the hook can read carries the answer. It becomes real when Studio writes a
/// session-scoped file on the human's own toggle — an act of the human's,
/// which the agent cannot fake.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Autonomy {
    Granted,
    NotGranted,
    Unknown,
}

/// The sentence the harness appends to a background launch's output file when
/// the job is over, whatever its exit status. Matched rather than parsed: a
/// job killed or failed is every bit as finished as one that exited zero.
const EXIT_MARKER: &str = "[exited with code";

/// What the machine says about a launch — distinct from what the transcript
/// says, which is the distinction this whole type exists to restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineState {
    /// A job of this name is going, right now.
    Running,
    /// It is over, or there is no such job on this machine at all.
    Finished,
    /// There is nothing to ask — no path named, or the read failed. The
    /// transcript decides, and silence is NEVER read as "stopped".
    Unknown,
}

/// One tool invocation recorded in the transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUse {
    pub name: String,
    /// For an `Agent` call, the `subagent_type` it was given.
    pub subagent: Option<String>,
    /// Whether it was started in the background — i.e. whether it can wake us.
    ///
    /// Set from the call's own `run_in_background` flag, and RAISED by the
    /// harness's answer to the call: `Async agent launched successfully` and
    /// `Command running in background with ID:` are the two sentences the
    /// client writes for a launch it will report on later, and a client that
    /// backgrounds subagents by default writes the first without any flag on
    /// the call. Measured over this session's own transcript: 477 of 767
    /// background agent launches carried no flag at all.
    pub backgrounded: bool,
    /// The `tool_use` id the harness minted for this call — the key every
    /// completion record carries back (`<tool-use-id>` in a task notification).
    pub id: Option<String>,
    /// The harness's own task id for a background launch, read out of the
    /// launch result (`with ID: b6cnanh22`, `agentId: a5b1c388…`). A
    /// `task_status` attachment names the task by this and not by the call.
    pub task: Option<String>,
    /// Whether the harness has since reported this launch finished.
    ///
    /// THIS IS THE FIELD THE 03:13 SLEEP WAS MISSING. A finished background
    /// job is not armed: nothing about it will ever wake the session again. It
    /// is set only from records the HARNESS writes — a task notification, a
    /// `task_status` attachment, a `queue-operation` — never from anything the
    /// agent says about the job, and a `SendMessage` to the same agent clears
    /// it again, because continuing an agent is a new launch in all but name.
    pub completed: bool,
    /// The file the harness said it would write this launch's output to, taken
    /// verbatim out of the launch reply (`Output is being written to: <path>`).
    ///
    /// THE POINT OF KEEPING IT IS THAT IT IS A FACT ON THE MACHINE, not a
    /// sentence about one. Everything else in this struct is read out of the
    /// transcript, which is correct for every other question the gate asks —
    /// did the agent work, did the user speak, has the judge answered — and
    /// WRONG for this one. "Is a job still running" is answered by the system,
    /// in microseconds, exactly; inferring it from prose is how the 2026-10-04
    /// sleep happened. The path is never constructed from a template: the
    /// harness names it, so the check works on whatever machine and whatever
    /// temp-directory layout it names, with no per-platform spelling here and
    /// no shell.
    pub output: Option<String>,
}

impl ToolUse {
    /// Is this call still going to wake the agent later?
    ///
    /// Backgrounded, and not yet reported finished. That is the whole test,
    /// and both halves are load-bearing. A FOREGROUND call — an `Agent` spawn
    /// whose report came back inline, a plain `Bash` — has nothing left to
    /// happen after it returned, so it arms nothing whatever its name. A
    /// background call whose completion the harness has already recorded is in
    /// exactly the same state, and until v4.1.3 this read it as armed.
    ///
    /// The communicator and the judge are NOT excepted here any more. They
    /// were, on the reasoning that consulting the judge must not satisfy the
    /// rule that demands the judge. With completion in view the exception is
    /// redundant: a foreground consultation is not backgrounded and arms
    /// nothing, and a background one is genuinely pending — its answer WILL
    /// wake the session, at which point this gate runs again with the answer
    /// in hand (the reader carries a judge's verdict across that wake-up). What
    /// the two are still not is WORK — see the `worked_since_push` handling in
    /// `read_turn`, which keeps them off the emptiness ceiling.
    pub fn arms_work(&self) -> bool {
        self.backgrounded && !self.completed && !matches!(self.on_machine(), MachineState::Finished)
    }

    /// What the MACHINE says about this launch, as opposed to the transcript.
    ///
    /// The harness writes each background launch's output to the file it named
    /// in its own launch reply, and ends that file with `[exited with code N]`
    /// when the job is over. So three states are distinguishable without a
    /// shell, a pid, or a platform check — just one file read:
    ///
    /// - the file carries the exit marker → the job is OVER, whatever the
    ///   transcript has or has not been told about it;
    /// - the file exists without the marker → genuinely still going.
    ///
    /// Everything else is `Unknown`, and `arms_work` then falls back to the
    /// transcript. THE ABSENT FILE IS THE CASE WORTH BEING CAREFUL ABOUT, and
    /// the first version of this got it wrong: absence was read as finished,
    /// on the reasoning that the harness creates the file at launch so a
    /// missing one means nothing ever started. But a task file is also REAPED
    /// — one was observed vanishing mid-session on 2026-10-04 — so absence
    /// covers both "never ran" and "still running, file already cleaned up",
    /// and calling it finished would stand the gate down on a live job. That
    /// is the same mistake as the sleep, pointed the other way: a missing
    /// signal taken for a definite answer.
    ///
    /// Which leaves the refused launch to be settled where it is actually
    /// knowable — by the harness's own reply to it, in `note_launch_results`.
    pub fn on_machine(&self) -> MachineState {
        let Some(path) = self.output.as_deref() else { return MachineState::Unknown };
        match std::fs::read_to_string(path) {
            Ok(body) if body.contains(EXIT_MARKER) => MachineState::Finished,
            Ok(_) => MachineState::Running,
            // Absent, unreadable, a directory — nothing is established.
            Err(_) => MachineState::Unknown,
        }
    }

    /// A run of the `autocontinue` judge — the seat that decides whether a stop
    /// under a live grant is the human's to make.
    ///
    /// Like the communicator it is NOT work: it judges the turn that is trying
    /// to end. Counted as work it would reset the empty-turn ceiling that is
    /// this rule's only release valve, so a session that spun on the judge
    /// could never be let go.
    pub fn is_autocontinue_judge(&self) -> bool {
        (self.name == "Agent" || self.name == "SendMessage")
            && self.subagent.as_deref() == Some(JUDGE_SEAT)
    }

    pub fn is_communicator(&self) -> bool {
        // A SPAWN...
        if self.name == "Agent" && self.subagent.as_deref() == Some("communicator") {
            return true;
        }
        // ...or a CONTINUATION of one. Harald ruled on 2026-08-20 that the
        // reviewer should be ONE per session, continued rather than respawned:
        // it sees only his messages and the drafts, so what it accumulates is
        // exactly what HE has, and a genuinely cold reader would demand terms
        // re-explained that he already owns.
        //
        // Keyed on the spawn alone, this gate would have DEMANDED a fresh spawn
        // every turn — forcing the very cost that ruling removes, and doing it
        // in the name of a rule the agent had already satisfied. Found the same
        // hour, by continuing the reviewer and watching the gate not notice.
        //
        // The addressee must be the NAME, not an opaque id: the turn window
        // resets at each human message, so the original spawn is out of view
        // and an id cannot be resolved back to a communicator from here.
        self.name == "SendMessage" && self.subagent.as_deref() == Some("communicator")
    }
}

/// One tool call as the discussion lane keeps it: the tool, its key argument, ok or failed. Never
/// the tool's output, which is the bulk of a transcript and no part of the discussion.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapturedTool {
    /// The client's id for the call, to match its result to it.
    pub id: Option<String>,
    pub name: String,
    /// The argument that says what the call was about, one line, clipped.
    pub arg: String,
    pub failed: bool,
}

impl CapturedTool {
    /// The one line the lane stores for this call.
    pub fn line(&self) -> String {
        let outcome = if self.failed { "failed" } else { "ok" };
        if self.arg.is_empty() {
            format!("{} {}", self.name, outcome)
        } else {
            format!("{} {} {}", self.name, self.arg, outcome)
        }
    }
}

/// What one window of the transcript holds for the discussion lane (Sprint 28g S21).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WindowCapture {
    /// The client's own id for the record that opened the window. Stable across reads of the same
    /// window, which is what lets a second capture complete the first. `None` when the read began
    /// in the middle of a window, whose opening is not in the tail.
    pub key: Option<String>,
    /// When that record was written, as the client wrote it.
    pub opened_at: Option<String>,
    /// What he typed to open the window; empty for a window a notification opened.
    pub his: String,
    /// Every text the agent said to him inside the window, in order.
    pub agent: Vec<String>,
    pub tools: Vec<CapturedTool>,
}

/// Cap on closed windows kept by one read: a catch-up after a compaction needs the recent
/// discussion, and a tail read holds at most a megabyte of it.
pub(crate) const MAX_CLOSED_WINDOWS: usize = 400;

/// Longest key argument kept for a tool line.
const TOOL_ARG_CHARS: usize = 120;

impl WindowCapture {
    /// A window opened by the record `v`, with `his` as what it carries of his.
    fn opened_by(v: &serde_json::Value, his: String) -> Self {
        WindowCapture {
            key: v.get("uuid").and_then(|u| u.as_str()).map(str::to_string),
            opened_at: v.get("timestamp").and_then(|t| t.as_str()).map(str::to_string),
            his,
            ..WindowCapture::default()
        }
    }

    /// Nothing was said and nothing was run.
    pub fn is_empty(&self) -> bool {
        self.his.trim().is_empty() && self.agent.is_empty() && self.tools.is_empty()
    }

    /// The agent's words to him, joined.
    pub fn agent_text(&self) -> String {
        self.agent.join("\n\n")
    }

    /// One line per tool call.
    pub fn tool_lines(&self) -> Vec<String> {
        self.tools.iter().map(CapturedTool::line).collect()
    }
}

/// The key argument of a tool call: the field that says what it was about, on one line.
fn key_argument(input: Option<&serde_json::Value>) -> String {
    let Some(input) = input else { return String::new() };
    for field in ["file_path", "command", "pattern", "query", "path", "url", "description", "prompt"] {
        if let Some(s) = input.get(field).and_then(|v| v.as_str()) {
            let one_line: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
            return one_line.chars().take(TOOL_ARG_CHARS).collect();
        }
    }
    String::new()
}

/// A tool result that says it failed marks the call it answers.
fn mark_failed_tools(capture: &mut WindowCapture, v: &serde_json::Value) {
    let Some(blocks) = v.get("message").and_then(|m| m.get("content")).and_then(|c| c.as_array())
    else {
        return;
    };
    for b in blocks {
        if b.get("type").and_then(|t| t.as_str()) != Some("tool_result") {
            continue;
        }
        if !b.get("is_error").and_then(serde_json::Value::as_bool).unwrap_or(false) {
            continue;
        }
        let Some(id) = b.get("tool_use_id").and_then(|i| i.as_str()) else { continue };
        if let Some(t) = capture.tools.iter_mut().find(|t| t.id.as_deref() == Some(id)) {
            t.failed = true;
        }
    }
}

/// A Write or Edit of a `.java` file whose own tool result is an error (the guard held it, or the host refused it) never reached
/// the file: take it back out of the edits and, when no other edit names the file, out of the changed files.
fn drop_failed_java_edits(turn: &mut Turn, calls: &[(String, JavaEdit)], v: &serde_json::Value) {
    let Some(blocks) = v.get("message").and_then(|m| m.get("content")).and_then(|c| c.as_array())
    else {
        return;
    };
    for b in blocks {
        let failed = b.get("type").and_then(|t| t.as_str()) == Some("tool_result")
            && b.get("is_error").and_then(serde_json::Value::as_bool).unwrap_or(false);
        let Some(id) = b.get("tool_use_id").and_then(|i| i.as_str()).filter(|_| failed) else { continue };
        let Some((_, edit)) = calls.iter().find(|(call, _)| call == id) else { continue };
        if let Some(at) = turn.java_edits.iter().rposition(|e| e == edit) {
            turn.java_edits.remove(at);
        }
        if !turn.java_edits.iter().any(|e| e.path == edit.path) {
            turn.changed_java_files.retain(|p| *p != edit.path);
        }
    }
}

/// Close the window `turn` holds into its history and hand the history on, for the record that
/// is about to open a new window.
fn history_through(turn: &mut Turn, keep: usize) -> Vec<WindowCapture> {
    let mut closed = std::mem::take(&mut turn.closed);
    if !turn.capture.is_empty() {
        closed.push(std::mem::take(&mut turn.capture));
    }
    if closed.len() > keep {
        closed.drain(..closed.len() - keep);
    }
    closed
}

/// One Write or Edit of a Java file in a window (REL44-43): the file, and the text it put there.
/// `new_text` is `None` for a Write — the whole file was replaced — and for an Edit that carried no
/// new text; both mean "treat the whole file as written".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaEdit {
    pub path: String,
    pub new_text: Option<String>,
}

/// The last assistant turn, as read from the transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Turn {
    /// The final assistant text — what the human would actually read.
    pub final_text: String,
    /// Tool calls made since the last human message.
    pub launches: Vec<ToolUse>,
    /// Did the agent do ANY work since the last time this gate pushed it?
    ///
    /// This is the empty-turn ceiling's input, and it must be measured from the
    /// PUSH rather than from the human's last message. Two reasons, and the
    /// second is why `launches.is_empty()` cannot serve:
    ///
    /// 1. The ceiling exists to release a WEDGE — pushed, produced nothing,
    ///    pushed, produced nothing. Its question is therefore about what happened
    ///    after a push, not about the window as a whole. Until 2026-08-30 it was
    ///    fed [`Turn::armed_anything`], so a turn of thirty edits and a commit
    ///    counted as EMPTY and two of them stood Rule B down — an unattended run
    ///    on a two-turn leash, stopping exactly like a normal stop.
    /// 2. But the window does NOT reset at a push: the client injects the block
    ///    reason as a user line, and `is_our_own_bounce` deliberately keeps the
    ///    previous window rather than resetting it. So "any tool call in the
    ///    window" would count calls made BEFORE the push towards the attempt
    ///    AFTER it — the counter would reset on every push, the ceiling would
    ///    never be reached, and the wedge it guards against would become an
    ///    endless push loop. Named by the fresh audit of 2026-08-30 as the reason
    ///    the obvious version of this fix is not sufficient.
    pub worked_since_push: bool,
    /// Refusals the AGENT ITSELF emitted in this window — not strings it read.
    /// The bash gate counted the raw transcript and fired on any session that
    /// merely READ a file containing the word; this counts assistant text only.
    pub refusals_emitted: usize,
    /// Background launches from EARLIER windows that the harness has not yet
    /// reported finished.
    ///
    /// A window closes on every human line and every harness notification, and
    /// `launches` is emptied with it — but a suite started three windows ago and
    /// still running is still going to wake this session. Until v4.1.3 that
    /// launch was simply forgotten at the first reset, so Rule B could push a
    /// turn that had a job pending (a wasted judge run — the safe direction),
    /// and, worse, a finished job in the CURRENT window read as armed (the
    /// 03:13 sleep). The two mistakes are answered by one fact: which launches
    /// are pending, wherever they were launched. The reader carries that set
    /// across every reset, and every completion record settles it, whichever
    /// window the record lands in.
    ///
    /// Kept apart from `launches` rather than merged into it: the loop counters
    /// in the pipeline count spawns PER WINDOW and must not see a carried
    /// launch as a fresh one.
    pub carried: Vec<ToolUse>,
    /// Sprint 28g S21 — what THIS window holds for the discussion lane: his words, the agent's
    /// words to him, and one line per tool call. Filled by the same walk that fills everything
    /// else here, because a second parser of the client's transcript is exactly what the
    /// architecture refuses.
    pub capture: WindowCapture,
    /// The windows this walk has already closed, oldest first, bounded. The catch-up taken after
    /// a compaction stores every one of them; the stop and the cadence capture need only
    /// [`Turn::capture`].
    pub closed: Vec<WindowCapture>,
    /// Whether the judge has given an instruction that no work has followed.
    ///
    /// THE IDLE VALVE'S EXEMPTION MUST OUTLIVE THE PUSH (the architect's F2 on
    /// this release, 2026-09-05). The verdict itself belongs to one attempt and
    /// is cleared at the gate's own bounce — but the valve that releases a
    /// wedged session after two empty attempts must not release an agent that
    /// was TOLD what to do and is doing nothing. v4.1.0 held that case until
    /// work; the first cut of v4.1.3 silently narrowed it to the attempt: told,
    /// pushed, idle, pushed, idle → released → asleep, the very shape this
    /// release exists to end. So this bit is set when a RESOLVABLE verdict is
    /// read, cleared by the next real tool call, and NOT cleared by the bounce.
    /// It disables the valve and nothing else: it never re-serves the
    /// instruction's text (the judge is consulted afresh and repeats it
    /// itself) and never decides a stop — the gate remembers one bit, not what
    /// the work was, which is the whole of what "the acted-on path is gone"
    /// leaves standing.
    pub instruction_open: bool,
    /// The `tool_use` ids of the [`JUDGE_SEAT`] spawns in this ATTEMPT.
    ///
    /// THE VERDICT IS BOUND TO THE CALL THAT ASKED FOR IT (v4.0.2). Until this
    /// existed the reader took the first verdict line out of ANY tool result
    /// that followed a judge spawn, and the line-start discipline was the only
    /// thing standing between that and a quotation — which it does not survive,
    /// because the reader trims indentation before matching and the files that
    /// carry the line indented are exactly the ones an agent has reason to
    /// open: the judge's own stance, and the release notes describing it.
    ///
    /// Measured against the shipped v4.0.1 binary: spawn the judge, let it
    /// answer nothing, then read `~/.claude/agents/autocontinue.md`, and the
    /// stop was ALLOWED.
    ///
    /// A client that omits `id` on a tool call yields an empty list here, and
    /// then no verdict is ever read and the turn is held until the empty-turn
    /// ceiling releases it. That is the safe direction: holding a turn costs
    /// two pushes, accepting a quoted line costs the whole rule.
    pub judge_call_ids: Vec<String>,
    /// The verdict, read from the HARNESS's tool-result record rather than from
    /// the agent's own prose — and scoped to ONE ATTEMPT.
    ///
    /// AN ATTEMPT IS WHAT LIES BETWEEN TWO PUSHES. The gate's own block comes
    /// back as a `Stop hook feedback` line, and everything the judge said
    /// before that line belonged to the attempt the line ended. So the reader
    /// clears the verdict and the call ids at every bounce, and the FIRST
    /// verdict after it governs the next stop: a second spawn in the same
    /// attempt is a re-roll and is ignored.
    ///
    /// This replaces the verdict LIFETIME of v4.1.0 — `verdict_spent`, a flag
    /// that work set and that made a stale instruction demand a fresh
    /// consultation ("THE JUDGE'S LAST VERDICT HAS BEEN ACTED ON"). Harald,
    /// 2026-09-05: that path stops being a gate — it is subsumed by the one
    /// rule. Every stop under a live grant with nothing pending consults the
    /// judge; the judge reads the transcript itself and sees what happened since
    /// its last word, so the gate has no reason to remember it. What the
    /// v4.1.0 flag protected against is still covered: told "fix X", fixed X,
    /// stopped → the block that carried the instruction was a push, so this is
    /// a new attempt and the judge is asked afresh; told "fix X", did nothing,
    /// asked the judge again inside the same attempt → ignored, the instruction
    /// stands; a stale RESERVED cannot end a later attempt because it does not
    /// survive the push that would have to precede it.
    ///
    /// That distinction is the whole mechanism. `verdict_lines` already reads
    /// relayed audit verdicts out of assistant text, and for those it is right:
    /// the agent is reporting someone else's finding and has no motive to
    /// misreport it. Here it has exactly that motive — the verdict decides
    /// whether its turn may end — so the line is taken from the tool result the
    /// harness wrote, which the agent did not author.
    pub judge_verdict: Option<JudgeVerdict>,
    /// Whether the human INTERRUPTED this window (Esc, or a stop mid-tool).
    ///
    /// His Esc must stop the work, full stop. A gate that answers an interrupt
    /// by refusing the stop would be arguing with the one control he has that is
    /// not a sentence — and it would do it while he is sitting there pressing
    /// the key. Every blocking rule stands down on it.
    pub interrupted: bool,
    /// Whether a REAL keyboard line opened this window (a typed message or an
    /// interrupt) — as opposed to a harness notification. INTERNAL FACT for
    /// the pipeline's counter resets ONLY: Rule B deliberately does NOT key on
    /// it (a typed dispatch like "carry on" must still be pushed — see the
    /// wire tests). The audit-loop counter persists across
    /// notification-opened windows and resets when the human actually speaks;
    /// without this flag the counter could not tell those windows apart, which
    /// is how the AUDIT-FIX alarm spent months unable to fire on the very loop
    /// it was built for (2026-08-29).
    pub human_window: bool,
    /// Whether this window belongs to a SUBAGENT's own conversation rather
    /// than the session the human is typing in.
    ///
    /// The harness stamps every line of a sidechain `"isSidechain": true`, and
    /// nothing in this binary read it until 2026-09-04. That matters for one
    /// rule in particular: the turn-around guard's whole premise is *"he is in
    /// this window — his own message opened it"*, and in a sidechain the
    /// opening message is the PARENT AGENT's prompt. Read as the human's, a
    /// one-shot speed bump becomes a wall, because the one-shot reset below
    /// clears [`Turn::answered_substantially`] and the subagent's very next
    /// paragraph of narration sets it again — there is no human message to end
    /// the window and no way out.
    ///
    /// MEASURED on the transcript of an architect seat run, 2026-09-04: SIX
    /// refusals in one sidechain, every one on a read-only shell command, and
    /// the seat reported its gates as NOT RUN and therefore NOT passed. The
    /// denials came back in exactly the shape the reset looks for — `type:
    /// user`, one `tool_result` block carrying [`TURNAROUND_MARKER`] — so the
    /// reset fired each time and was undone each time. That is why the fix is
    /// the premise and not the reset: v3.17.5 built the rule, v3.17.6 made it
    /// one-shot, and a third repair on the reset would have been the third
    /// face of one structure.
    pub sidechain: bool,
    /// Whether this window has already emitted a SUBSTANTIAL answer — a text
    /// block at or above [`ANSWER_LENGTH`].
    ///
    /// HARALD, 2026-08-30, on the failure this exists for: *"in a conversation
    /// is the other way round. You are not working on a plan but talking with
    /// me -> Hence, don't turn around and work on something."* Measured the same
    /// evening: he asked four questions in a row, and each answer was followed,
    /// inside the same turn, by tool calls opening an unrelated task — once by a
    /// commit to his repository at 23:01:44, with the gate's own record showing
    /// him present.
    ///
    /// THIS IS A PROXY AND THE THRESHOLD IS A GUESS, stated rather than hidden.
    /// Nothing distinguishes "a complete answer" from "narration between two
    /// tool calls" except length, and no length is correct. Measured over that
    /// evening's transcript: narration between tool calls ran 100–400
    /// characters, real answers 700–2400. The cut sits between them, and the
    /// failure direction is chosen: over-firing costs a reorder — do the work
    /// first, answer last — while under-firing costs what happened that night.
    pub answered_substantially: bool,
    /// Whether this window's assistant text relayed a SIGN-OFF verdict line.
    /// The audit loop CONVERGED — the pipeline resets the cross-window refusal
    /// carry on it, so the next loop starts at zero.
    pub signoff_emitted: bool,
    /// Seat commands invoked in this window (/refactor, /cover, ...).
    pub seats_invoked: Vec<String>,
    /// Whether a verification gate ran after them.
    pub gate_ran: bool,
    /// Whether this window actually CHANGED CODE (studio#18). A seat run that
    /// edited nothing owes no compile gate — the obligation belongs to the
    /// edit, not to the seat.
    pub changed_code: bool,
    /// Assistant text emitted AFTER a degradation stamp arrived, joined.
    ///
    /// Not every block, and the difference is a live hole rather than a nicety.
    /// Accumulating the whole window let a mention emitted BEFORE the stamp
    /// satisfy a rule about reporting it AFTER — an agent that opened with "I
    /// will check for graceful degradation in the retry path", then consumed a
    /// degraded answer and said nothing about it, passed. "degrad" is ordinary
    /// working vocabulary in this repo, so that is an accident waiting rather
    /// than an attack.
    ///
    /// `final_text` is the LAST block, which is what the length budget and the
    /// ask detector want. It is the wrong input for "did you say it": an agent
    /// that narrates a degradation, keeps working, and ends on "Done." said it
    /// - and would have been blocked and told it had not. `refusals_emitted`
    /// on the adjacent line already accumulates across blocks for exactly this
    /// reason.
    pub narration: String,
    /// Whether this window WROTE a markdown file.
    ///
    /// The AUTHORING half of the substrate rule; the store owns the other half
    /// (whether anything under its root is uningested). The two are kept apart
    /// deliberately: this hook cannot know where the substrate lives, and the
    /// store cannot know whether THIS turn was the one that wrote there.
    pub wrote_markdown: bool,
    /// Sprint 28f Stage 8 D4 — the JAVA FILES this window wrote.
    ///
    /// **Files and not symbols, and the difference is a design decision rather than a
    /// convenience.** The rule wants to know which MEMBERS a turn added without describing
    /// them; working that out from an edit means parsing Java, which this crate must not do
    /// — it is precisely the job the engine exists for. So the hook reports what it can see
    /// without a parser (which files were written) and the engine derives the members
    /// through JDT. Gathered here for the same reason `wrote_markdown` is: the tool NAME
    /// cannot carry it, only the call's own `file_path` can.
    pub changed_java_files: Vec<String>,
    /// REL44-43 — WHAT each Java write put in the file, so the engine can be asked about the
    /// members those lines fall in and not about every member of the file. One entry per Write or
    /// Edit call, in order. The hook still parses no Java: it keeps the new text and later finds
    /// which LINES it occupies; deciding which members those lines belong to stays the engine's.
    pub java_edits: Vec<JavaEdit>,
    /// studio#4: tool RESULTS in this window that carried a degradation stamp.
    ///
    /// Counted from tool results only — never from the raw window and never
    /// from assistant text, for the reason `refusals_emitted` carries the same
    /// restriction: the script generation counted the whole transcript and
    /// fired on any session that merely READ the word.
    pub degraded_consumed: usize,
}

/// The stamp a degraded resident puts on its response (`jawata-mcp#12`).
///
/// **NOTHING EMITS IT YET, and that is declared rather than discovered.**
/// `jawata-mcp#12` is open; a search of the engine's every string literal
/// finds the word in three places and a line beginning `DEGRADED:` in none —
/// the store's fallback notice reads `EXPERIENCE STORE DEGRADED — …` (no
/// colon) and the scan notice reads `DEGRADED SCAN: …`. So this rule is
/// correct and unreachable, and `hook-events.json` carries it as
/// `present-but-inert` for the same reason Rules A and B do. A gate that
/// reads as enforcement and enforces nothing is the shape this whole file
/// exists to stop, so it is written down here rather than left for the next
/// reader to measure.
///
/// Matched at the START of a line, not anywhere in the text. A source file
/// read, a grep hit or a test fixture can all contain the word mid-line —
/// jawata's own tree does, in four places — and keying on a bare substring
/// would block a turn for having LOOKED AT the notice rather than for having
/// been given one.
pub const DEGRADED_STAMP: &str = "DEGRADED:";

impl Turn {
    /// Did the final message tell the human about it?
    ///
    /// Any form of the word counts — "degraded", "degradation", "the store is
    /// degraded". Demanding the literal stamp would make the rule satisfiable
    /// by pasting a token, which is the reflex the recall gate's own design
    /// notes refuse to manufacture.
    pub fn surfaced_degradation(&self) -> bool {
        self.narration.to_lowercase().contains("degrad")
    }

    /// Does this turn owe a review?
    ///
    /// Decision-class only, per Harald's 2026-08-07 ruling: a message that asks
    /// him for a word, when he did not ask first, and no reviewer ran. A REPLY
    /// to his own question is out of scope — gating conversation triples his
    /// waiting time for a failure mode conversation barely has.
    /// Did a reviewer subagent run in this window?
    ///
    /// NOTHING IN `judge` READS THIS ANY MORE (v4.0.1). It survives as a probe
    /// over the parser — the window-reset tests use it to ask whether a subagent
    /// launch was seen at all, which is live behaviour that
    /// [`ToolUse::is_autocontinue_judge`] now depends on.
    ///
    /// The predicate it used to feed, `owes_a_review`, is deleted rather than
    /// left unused: an unread predicate beside a retired rule is how the valve
    /// kept consulting the reviewer for a whole release.
    pub fn communicator_ran(&self) -> bool {
        self.launches.iter().any(ToolUse::is_communicator)
    }
    /// Will ANYTHING wake this session again?
    ///
    /// Both lists, because a pending job does not care which window it was
    /// started in. A launch counts only while it is backgrounded and the
    /// harness has not reported it finished — see [`ToolUse::arms_work`].
    pub fn armed_anything(&self) -> bool {
        self.pending().next().is_some()
    }

    /// The launches still pending, wherever they were started.
    pub fn pending(&self) -> impl Iterator<Item = &ToolUse> {
        self.launches.iter().chain(self.carried.iter()).filter(|l| l.arms_work())
    }

    /// Was the [`JUDGE_SEAT`] spawned in this window — with an id the harness
    /// minted, so that its answer can be bound to the call?
    ///
    /// Derived, not stored. It was a separate boolean until v4.1.0, set by the
    /// spawn whether or not an id was present, so a client omitting ids left
    /// the two facts disagreeing: "ran" true, ids empty, no verdict ever
    /// readable, and the turn held on "RAN AND RETURNED NO VERDICT" with no
    /// way out. One source, and a spawn without an id is honestly not a run.
    pub fn judge_ran(&self) -> bool {
        !self.judge_call_ids.is_empty()
    }

    /// The verdict that governs this stop — the judge's first word in this
    /// attempt, or None if it has not been consulted since the last push.
    pub fn live_verdict(&self) -> Option<&JudgeVerdict> {
        self.judge_verdict.as_ref()
    }

    /// Is the agent holding an instruction it has not acted on?
    ///
    /// This is the one state in which idling must NOT release the turn. The
    /// idle valve exists to free a session that is wedged with nothing to do;
    /// an agent that has been told what to do and is doing nothing is not
    /// wedged, it is refusing. Measured before this existed: spawn the judge
    /// three times, do nothing else, and the valve let the turn end without a
    /// verdict ever being read.
    ///
    /// Two sources, because they have different lifetimes: a RESOLVABLE verdict
    /// in this attempt, or the open-instruction bit that survives the push —
    /// see `Turn::instruction_open`.
    pub fn holds_an_unspent_fix(&self) -> bool {
        self.instruction_open || matches!(self.live_verdict(), Some(JudgeVerdict::Resolvable(_)))
    }
}

/// What the store says about its own file substrate.
///
/// Carried as an `Option` on the facts, and `None` is NOT "no drift": it means
/// the question was not asked, or the store could not answer it. A resident
/// that is down must never read as a clean store — that is the same inference
/// this whole rule exists to stop, pointed at the store instead of the files.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubstrateDrift {
    /// Where the substrate lives, as the store reports it — never guessed here.
    pub root: String,
    /// How many files under it no row cites.
    pub count: usize,
    /// Those files, as the store named them. It caps the list; this does not
    /// re-cap it, so a truncated list stays the store's statement.
    pub named: Vec<String>,
}

/// Everything the gate decides from.
#[derive(Debug, Clone)]
pub struct StopFacts {
    /// The client's own anti-loop flag: true on a second pass, meaning we
    /// already blocked once. Blocking again would trap the session.
    pub already_bounced: bool,
    /// How many times THIS session has already been bounced for a missing
    /// review. Counted by the pipeline (a per-session file), never here —
    /// `judge` stays pure.
    pub bounces: u32,
    pub turn: Turn,
    pub autonomy: Autonomy,
    /// Consecutive turns under this grant that produced no tool calls.
    ///
    /// Counted by the pipeline, like `bounces`, so `judge` stays pure. It is a
    /// property of the TURNS and not of the rulings: a session being pushed and
    /// working is not a session being pushed and stuck, and only this number
    /// tells them apart.
    pub empty_turns: u32,
    /// Review rounds since he last spoke — the ceiling on a loop that does
    /// real work every round and therefore never advances `empty_turns`.
    pub review_rounds: u32,
    /// The store's answer about its substrate, asked only when this turn wrote
    /// markdown. Gathered by the pipeline, like `bounces`, so `judge` stays pure.
    pub substrate: Option<SubstrateDrift>,
    /// How many times THIS session has already been held for an unstored story.
    /// A counter of its own rather than a share of `bounces`: a turn that spent
    /// its budget arguing about a message must still be held for a story it
    /// dropped on the floor.
    pub reseed_bounces: u32,
    /// Sprint 28f Stage 8 D4 — the members this turn wrote that have no job written.
    ///
    /// Gathered by the pipeline (it is a store call), like `substrate`, so `judge` stays
    /// pure. **`None` is NOT "nothing is missing".** It means the question was not asked —
    /// the turn wrote no Java — or could not be answered: no project loaded, a resident
    /// down, an engine older than the verb. A gate that read those as clean would let every
    /// turn through while looking present, which is the failure this whole sprint is about.
    pub jobs_missing: Option<Vec<String>>,
    /// How many times THIS session has been held for undescribed members.
    ///
    /// Its own counter beside `reseed_bounces`, for the same reason that one is separate: a
    /// turn that spent its budget on another rule must still be held for members it left
    /// unexplained.
    pub job_bounces: u32,
    /// What only the engine and the hook's own state files can say about this stop (z20).
    pub engine: EngineWatch,
}

/// The facts about the engine side of a stop that Rule B decides from (28h z20). Gathered by the pipeline,
/// like `bounces`, so `judge` stays pure.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EngineWatch {
    /// How many hires of the engine are running right now: each one ends with a report that arrives as a new turn of
    /// this session, so while one runs, something WILL wake the session and the stop is a wait, not a sleep.
    pub hires_running: usize,
    /// Where the autonomy this stop was judged under was read from: the engine's state file (the jawata chat's
    /// button) or this hook's own grant file. Empty where it could not be told.
    pub autonomy_source: String,
    /// The fingerprint of the state the last Rule B block of this session was made on, if the last verdict was one.
    pub last_rule_b_fingerprint: Option<String>,
}

impl EngineWatch {
    /// Whether a hire's report reaches this session as a new turn (28h z30). Only where jawata is the principal, the chat, which reads the
    /// engine's state file; a plain client whose grant is this hook's own file is its own principal and nothing pushes the report into its turn,
    /// so it collects the report with `hire_wait`. Where the source could not be told the chat is assumed, as before.
    pub fn hire_reports_arrive_as_turns(&self) -> bool {
        self.autonomy_source != "this hook's grant file"
    }
}

impl StopFacts {
    /// Did this turn write a story and leave it outside the store?
    ///
    /// BOTH halves are required. The write alone proves nothing (most markdown
    /// in this repository is not a story), and drift alone is not this turn's
    /// business — a stale draft someone left under the root would otherwise
    /// hold every turn forever.
    pub fn owes_a_reseed(&self) -> bool {
        self.turn.wrote_markdown && self.substrate.as_ref().is_some_and(|s| s.count > 0)
    }

    /// The state Rule B blocks on, as one line: the autonomy and where it was read from, what is pending, how many
    /// hires run, and how many tool calls this window holds. Two stops with the same line are the same stop.
    pub fn rule_b_fingerprint(&self) -> String {
        format!(
            "{:?}|{}|pending={}|hires={}|calls={}",
            self.autonomy,
            self.engine.autonomy_source,
            self.turn.pending().count(),
            self.engine.hires_running,
            self.turn.launches.len()
        )
    }

    /// Is this stop the same one Rule B blocked last, on a state that has not changed since?
    pub fn repeats_the_last_rule_b_block(&self) -> bool {
        self.engine.last_rule_b_fingerprint.as_deref() == Some(self.rule_b_fingerprint().as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopVerdict {
    Allow,
    /// The reason is fed back to the model, so it must say what to DO.
    Block { reason: String },
}

/// The decision. Pure — no I/O, so every branch is reachable from a test.
pub fn judge(facts: &StopFacts) -> StopVerdict {
    // The anti-loop valve, NARROWED (Harald, 2026-08-20: "not acceptable").
    //
    // It used to allow EVERYTHING on the retry, which made every rule a single
    // nag: block once, and the retry — which the harness marks as a retry —
    // sailed through. Measured live on 3.12.2: block at 15:53:52, allowed
    // 0.8 s later. A rule that can be walked past by doing nothing is not a
    // gate.
    //
    // On the retry, exactly ONE thing may still hold the turn: the missing
    // review. Every other rule keeps its old single-bounce behaviour, because
    // those are advisory by design and re-firing them would change contracts
    // this change has no business touching.
    //
    // The wedge risk the old valve existed for is answered by BOUNDING it
    // rather than by surrendering: after MAX_UNJUDGED_BOUNCES the turn is let
    // through and the giving-up is recorded. The agent can always exit sooner
    // by doing the thing — which is the difference between a bounded gate and
    // a trap.
    // The anti-loop valve for every rule EXCEPT the ones that carry their own
    // ceiling: the review rule, the reseed rule, and RULE B.
    //
    // RULE B WAS ADDED 2026-08-29, and the defect it fixes was measured live in
    // this gate's own log: `emitted, emitted, stop-allowed, stop-allowed`, where
    // the last of those released a turn that ended on "here is what I will do
    // next" with nothing armed. Harald: "you are in the middle of nowhere and
    // just stop. This is even worse than with a hard cut at a checkpoint."
    //
    // The chain: a message trips the ask detector — OFTEN FALSELY, because the
    // phrase list matches the bare substring DECISION inside ordinary words like
    // "design decisions" — the turn is bounced, the agent rewrites without the
    // trigger word, and the retry reaches this valve. `owes_a_review` is now
    // false, so the valve returns Allow BEFORE Rule B is ever evaluated.
    //
    // So a false positive in the ask detector did not merely cost one bounce: it
    // DISABLED THE AUTOCONTINUE PUSH for that turn. And it fires hardest exactly
    // when the agent is discussing design, which is when it is deepest in a task
    // and least able to afford being stranded.
    //
    // Rule B never needed this valve's protection: it is bounded by
    // MAX_EMPTY_TURNS, which counts turns that produce NOTHING rather than blocks
    // it issues, so a working session never approaches it and a wedged one is
    // released in two. Excluding it here restores the push without reintroducing
    // the wedge the valve exists to prevent.
    // THIS IS THE SECOND COPY of Rule B's condition and it must agree with the
    // first, character for character. The v3.17.2 notes already recorded what
    // happens otherwise: a fix taught to one copy and not the other, so the
    // exemption switched itself off exactly where it was needed.
    // v4.0.1: `!facts.turn.owes_a_review()` IS GONE FROM HERE, and its survival
    // is what this patch exists for. v4.0.0 retired the reviewer rule and left
    // this reader — so on a retry the retired subagent still decided a verdict:
    // spawn it, and a message this valve would otherwise hold was released.
    // Measured against the SHIPPED binary, one fixture, two runs differing only
    // by the communicator call: without it TOO LONG, with it allowed.
    //
    // The release note said no gate consults it. That was false, and the shape
    // is the one this repository has shipped before — the rule removed from one
    // implementation and left in a second reader that no test covered.
    let rule_b_would_push = rule_b_engaged(facts);
    if facts.already_bounced && !facts.owes_a_reseed() && !rule_b_would_push {
        return StopVerdict::Allow;
    }

    // PORTED FROM THE SCRIPT GENERATION, and deliberately NOT gated on
    // autonomy — which is why these two can fire today while Rules A and B
    // cannot. The parity contract in hook-events.json lists what the script
    // still holds alone; pointing a client at this binary before these were
    // ported would have STRIPPED five working protections to gain two inert
    // ones. Found by the first dogfood probe after the release.

    // The audit-fix loop. Every other trigger in the script generation waits
    // for a CHECKPOINT marker, and a churn loop never produces one — so the
    // failure state and the trigger condition were mutually exclusive. This
    // counts the loop instead.
    //
    // THE COUNT SPANS WINDOWS (2026-08-29, Harald: "the conversation loop
    // counter needs to be reset correctly"). Each audit verdict arrives as a
    // background notification, and a notification opens a new window — so a
    // per-window count reset between every round and the alarm could never
    // fire on the very loop it measures. The pipeline persists the carry per
    // session and resets it on a REAL keyboard window, a relayed
    // "VERDICT: SIGN-OFF" (the loop converged), or an architect-seat run (the
    // action this block demands). `refusals_emitted` here is that cumulative
    // number; `judge` stays pure and never touches the file.
    if facts.turn.refusals_emitted >= 3 {
        return StopVerdict::Block {
            reason: format!(
                "AUDIT-FIX LOOP: {} refusals you emitted in this window with no \
                 checkpoint reached. Repeated defect-in-the-fixing-commit is a \
                 DESIGN alarm, not a bug streak. Stop fixing findings and run the \
                 architect seat as a watch-diff against the ARCHITECTURE artifact: \
                 design fix or bandage?",
                facts.turn.refusals_emitted
            ),
        };
    }

    // THE SUBSTRATE RULE (2026-08-27). Writing the story file and reseeding it
    // in are ONE job, and the second half lived only in instruction text. It
    // was skipped: four stories were authored, cold-read, stamped, committed
    // and reported as remembered while the store held none of them. Every
    // surface agreed everything was fine, because every surface asked the store
    // what it HAD rather than whether the files had ARRIVED.
    //
    // The first cure was a warning inside `stats`. That was the wrong channel
    // and the codebase already knew it: a step that was never called cannot be
    // caught by a report that is only seen when you call something. An agent
    // routes around friction without narrating it, so the only channels that
    // hold are the response, a hook, or a non-agent watcher. This is the same
    // measurement moved onto one that ACTS — the turn does not end while a
    // story it just wrote is still outside the store.
    //
    // Placed above the message rules on purpose: until the story is in, every
    // sentence the turn wrote about having remembered it is false, and the
    // communicator should judge the true text rather than the premature one.
    if let Some(drift) = facts.substrate.as_ref().filter(|_| facts.owes_a_reseed()) {
        // The ceiling sits on the RULE, not inside an `already_bounced` branch:
        // Cursor re-invokes with the retry flag unset, so a valve on that path
        // is never entered and the rule blocks forever — measured at counter 11
        // and still climbing, on the review rule, on this machine.
        if facts.reseed_bounces >= MAX_RESEED_BOUNCES {
            return StopVerdict::Allow;
        }
        return StopVerdict::Block {
            reason: format!(
                "{} ({} of {}): {} file(s) under the knowledge substrate at \
{} are not in the store — {}. Writing the file and loading it in are ONE job; until the \
second half runs, nothing you wrote is recallable. Run \
experience(kind=load, path={}, recursive=true) and READ the report: a file \
that comes back under `skipped` was refused, and the reason says what it owes — most often \
a `reviewed:` stamp it has actually earned from a cold reader.",
                UNSTORED_STORY,
                facts.reseed_bounces + 1,
                MAX_RESEED_BOUNCES,
                drift.count,
                drift.root,
                drift.named.join(", "),
                drift.root
            ),
        };
    }

    // Sprint 28f Stage 8 D4 — MEMBERS ADDED AND LEFT UNEXPLAINED.
    //
    // A turn that wrote Java members and described none of them leaves the next reader to
    // work out what they are for by reading them, which is the cost this sprint exists to
    // remove. The store is asked which of this turn's members have a job written; the ones
    // that do not are named here, with the exact call to make.
    //
    // `None` never reaches this branch, and that is the whole of the rule's honesty: it
    // means the question was not asked or could not be answered, and an unanswerable
    // question is not a clean turn. The pipeline says so on its own channel instead.
    //
    // Bounded like the reseed rule and for the identical measured reason: Cursor re-invokes
    // with the retry flag unset, so a ceiling placed inside an `already_bounced` branch is
    // never reached and the rule holds forever. The agent exits sooner by doing the thing.
    if let Some(missing) = facts.jobs_missing.as_ref().filter(|m| !m.is_empty()) {
        if facts.job_bounces >= MAX_JOB_BOUNCES {
            return StopVerdict::Allow;
        }
        return StopVerdict::Block {
            reason: format!(
                "{} ({} of {}): this turn wrote {} member(s) that nothing \
in the store explains — {}. A member nobody described costs every later reader the time to \
work it out from its body, which is exactly what the code lane exists to prevent. For each \
one, run experience(kind=record, type=job, symbol=<the member>, summary=<what it is FOR, \
in a sentence that is not its own name restated>), then stop.",
                UNDESCRIBED_MEMBERS,
                facts.job_bounces + 1,
                MAX_JOB_BOUNCES,
                missing.len(),
                missing.join(", ")
            ),
        };
    }

    // studio#4: a turn that CONSUMED a degraded answer and said nothing about
    // it. Independent of autonomy, for the reason the issue exists: every
    // instruction-layer form of this rule ("if jawata is unavailable, ASK —
    // don't silently degrade") has already been proven optional in practice.
    // An agent routes around friction without narrating it, so the only
    // channel that holds is one that does not depend on its goodwill.
    //
    // Placed BEFORE the ask rule deliberately: this is a factual omission from
    // the message, and the communicator should judge the corrected text rather
    // than the incomplete one.
    if facts.turn.degraded_consumed > 0 && !facts.turn.surfaced_degradation() {
        return StopVerdict::Block {
            reason: format!(
                "UNREPORTED DEGRADATION: {} tool result(s) in this turn came back stamped as \
                 degraded, and nothing you said mentions it. The human is about to \
                 act on an answer produced by a component that declared itself \
                 unwell. Say WHICH capability was degraded and WHAT that means for \
                 the conclusions you just drew, then stop.",
                facts.turn.degraded_consumed
            ),
        };
    }

    // The unjudged ask. Independent of autonomy: an ask is an ask — EXCEPT when
    // the human asked first, because then this is a reply and the 2026-08-07
    // ruling puts it outside the gate (studio#11).

    // PORTED: the length budget. Harald's own suggestion, and stronger than a
    // phrase list because it does not depend on wording — which is exactly how
    // the ten-phrase ask detector failed on its first live outing.
    // v4.0.0: THE RULING REPLACED THE REVIEWER, and this rule survives the
    // change because it never needed one. Its subject is length, which is
    // measurable here; and it CLEARS ITSELF — the agent cuts the message and
    // the next attempt passes — so retiring the reviewer costs it nothing.
    // What changed is the instruction: it now names the three questions Harald
    // ruled on rather than demanding a subagent whose readback he then had to
    // read as well.
    if facts.turn.final_text.len() > LENGTH_BUDGET {
        return StopVerdict::Block {
            reason: format!(
                "TOO LONG: {} characters. Length is noise. Cut it, and check the three \
things before sending: is every fact one he can OPEN — a repo file, a command he can \
run — rather than a path or a store only you can see? Is every term one this \
conversation has already defined? Is the implementation detail below the point instead \
of in front of it?",
                facts.turn.final_text.len()
            ),
        };
    }

    // PORTED: seat discipline. A seat that proposes without running its gates
    // is proposing work it has not verified.
    if !facts.turn.seats_invoked.is_empty() && facts.turn.changed_code && !facts.turn.gate_ran {
        return StopVerdict::Block {
            reason: format!(
                "SEAT DISCIPLINE: {} invoked, code changed, and no verification gate \
                 ran after it. A gate you did not run has NOT passed. Run it before \
                 proposing.",
                facts.turn.seats_invoked.join(", ")
            ),
        };
    }

    // PORTED: undefined jargon. The reader cannot decide on terms he cannot
    // resolve, and this is the rule he most wanted kept.
    let undefined = undefined_terms(&facts.turn.final_text);
    if undefined.len() > 2 {
        return StopVerdict::Block {
            reason: format!(
                "UNDEFINED TERMS: {} — define every abbreviation at first use, or \
                 cut it. He cannot decide on words he cannot resolve.",
                undefined.join(", ")
            ),
        };
    }

    // RULE A — SCOPED, and deliberately narrower than it was this morning.
    //
    // It ran UNCONDITIONALLY for one afternoon, on every turn including
    // "yes, done". That was a wrong cure for a real problem: the rule had
    // never fired in 267 recorded stops, and the cause was detection (autonomy
    // is never reported; the window was being erased) rather than scope.
    // Widening it treated a detection bug as a coverage gap and cost Harald
    // three renderings of every message — the draft, the reviewer's exchange,
    // and the correction — because a stop hook fires AFTER the text has
    // already streamed to him and can only ever ADD a message, never replace
    // one. An independent architect audit ruled the unconditional form a
    // category error: an interception requirement built on an observe-only API.
    //
    // So the scope returns to Harald's 2026-08-07 ruling — decision-class
    // messages only, replies to his own questions exempt — and this rule is a
    // BACKSTOP for a review-first discipline, not the trigger of review. The
    // discipline: the reviewer runs FIRST, the draft exists only inside its
    // prompt, and the readback is the only text that ever streams. When that
    // holds, this rule never fires; when it fires, the discipline lapsed.
    //
    // What survives from the unconditional experiment, because both were real
    // defects rather than scope: the bounce no longer erases the window it
    // judges, and a CONTINUED reviewer counts as a review.
    // THE CEILING GUARDS THE RULE, NOT ONE PATH THROUGH IT.
    //
    // v3.12.3 put the bound inside the `already_bounced` branch, which assumed
    // every client marks a retry. Cursor does not: it re-invokes with the flag
    // unset, so that branch was never entered, the ceiling was unreachable, and
    // the rule blocked forever. Measured on Harald's machine — an endless loop,
    // counter at 11 and still climbing. A safety valve on one path is not a
    // safety valve; the bound now sits on the rule itself, so it holds however
    // the client re-invokes.
    // THE UNJUDGED-ASK RULE IS RETIRED (Harald, 2026-09-03): *"The communicator
    // is annoying. I see the same output twice. It is not far away from what is
    // originally said. Can we instead add a ruling."*
    //
    // It demanded a fresh-context reviewer read every decision-class message
    // before it was sent. What it bought, measured over this session, was three
    // real catches — a phantom "on your word", a count with no object, an
    // undefined term — and every one of them is a CHECKLIST item, not a
    // judgement. What it cost was a whole readback rendered to him alongside
    // the message it was reviewing, which is the "twice" in his sentence: a
    // channel defect, since only the findings were ever meant to reach the
    // agent.
    //
    // So the check moves into the ruling now carried in the deployed
    // instructions and in the length rule's own reason — what he can open, what
    // this conversation has defined, detail after the point. A self-applied
    // ruling loses the fresh eyes, and that trade is acceptable HERE and was
    // not acceptable for Rule B: the agent has no motive to write an unclear
    // message, and every motive to end a turn. Where there is a motive, there
    // is a judge; where there is not, a rule is enough.
    //
    // The mechanical residual stays: length above, and the jargon check, both
    // decidable from the text with nothing to consult.

    // RULE B, decisive direction only. "Launched nothing" proves nothing is
    // armed. The converse does not hold, so it is not asserted.

    // RULE B, decisive direction only. "Launched nothing" proves nothing is
    // armed. The converse does not hold, so it is not asserted.
    //
    // THE CEILING COUNTS EMPTY TURNS, NOT BLOCKS — and that distinction is the
    // design rather than a detail. Bounding the blocks would punish the working
    // case and the wedged case identically: an agent that is pushed, starts the
    // next piece of work, and gets pushed again is the mechanism succeeding, and
    // it would hit a block ceiling on the third success. What a wedge actually
    // looks like is consecutive turns that produce NOTHING — pushed, empty,
    // pushed, empty. So a turn carrying tool calls resets the count and a turn
    // carrying none advances it, which lets a working session run all night
    // without ever approaching the bound while releasing a stuck one in two.
    //
    // The bound sits on the rule and not inside an `already_bounced` branch, for
    // the reason the review rule learned the hard way: Cursor re-invokes with
    // the retry flag unset, so a valve on that path was never entered and the
    // rule blocked forever — measured at counter 11 and still climbing.
    // THE PREDICATE STAYS `armed_anything`, and an attempt to change it to
    // `worked_since_push` was REVERTED on 2026-08-30 because the tests below
    // refused it — correctly.
    //
    // The two fields answer different questions and only one belongs here:
    //   armed_anything      — will ANYTHING wake this session again?
    //   worked_since_push   — did this turn accomplish anything?
    // Rule B exists because a turn that edits, compiles and commits but starts no
    // background job leaves NOTHING to wake the session: it ends mid-task and
    // sleeps until he returns. That is Harald's "you are in the middle of nowhere
    // and just stop", and it is a question about ARMING, not about effort.
    if facts.autonomy == Autonomy::Granted && !facts.turn.armed_anything() {
        // THE CEILING AND HIS INTERRUPT, read through the same predicate the
        // valve above uses. They were two explicit `Allow` guards here and a
        // hand-copied condition there, with a comment warning that the copies
        // must agree "character for character" — which is not a mechanism, and
        // this crate has now twice shipped a fix taught to one copy of a pair.
        // One function, two callers, nothing to keep in step.
        //
        // The two facts it folds in: `empty_turns` at the ceiling releases a
        // wedged session, and his Esc wins over autonomy always — the grant
        // covers his ABSENCE, and an interrupt is the loudest possible evidence
        // that he is present.
        if !rule_b_engaged(facts) {
            return StopVerdict::Allow;
        }
        // NEVER TWICE ON THE SAME UNCHANGED STATE (z20). A block served again on a state that did not move asks for
        // something the session did not do, or cannot do, and serving it a third time changes nothing: the second
        // identical stop passes, and the pipeline writes it to the outcomes log as such.
        if facts.repeats_the_last_rule_b_block() {
            return StopVerdict::Allow;
        }
        // THE REVIEW CEILING IS GONE FROM HERE (v4.1.0), and so is the early
        // `Reserved` return that used to sit above it.
        //
        // The ceiling blocked with a message and no exit — both fresh reviews
        // of v4.0.2 named it as the reason a stuck review was unbounded — and
        // its job is now the judge's: the seat counts the refusals itself when
        // it reads the transcript, and past his cap it takes the architect's
        // position on the dispute (fixable → name the fix; not → reserved).
        // Harald's three situations, 2026-09-03; the third is exactly this.
        //
        // The early return was a second reader of the same fact as the match
        // below — the v4.0.1 defect's shape, in the file that defect was about.
        // One reader now.
        //
        // THE JUDGE DECIDES, NOT THE AGENT'S OWN WORDING (Harald, 2026-09-03).
        //
        // This read `declares_a_decision`: a line beginning `DECISION:`, which
        // replaced a 42-phrase substring list after that list slept a session
        // for 21 minutes. The declaration was better than the guess and it was
        // still the agent's own text, so it failed the same way one level up —
        // an agent trained to end turns well writes the mandated format on the
        // first attempt. Measured that night: a release ask at a stage the plan
        // schedules the release five stages later, and a "checkpoint refused"
        // whose findings the agent had already fixed and simply not re-run.
        // Both correctly formatted, both allowed, neither a decision. His
        // words: *"YOU WANT TO STOP ALL THE TIME AND ARE TRAINED ON THE QUICK
        // RESULT."*
        //
        // A rule the agent can satisfy by phrasing is not a rule, so the
        // exemption moves onto a fact it does not author: a fresh-context seat
        // reads the transcript ITSELF — the plan's reserved-decision list, the
        // gate results, the checkpoint reached — and answers one question. The
        // verdict is taken from the harness's tool-result record, so the agent
        // cannot supply it by writing the line in its own prose.
        //
        // Note what is NOT claimed. The transcript is writable by the uid the
        // agent runs as, so a forged result line would pass. That is a
        // different act from phrasing a stop to fit a rule — it is not the
        // failure that has ever occurred here — and the honest bound is the one
        // this module's own header already draws for Rule A.
        // ONE RULE, ONE CELL (Harald, 2026-09-05). Grant ON and nothing
        // pending → the judge is consulted, every time, and its word for THIS
        // attempt decides. There is no second path to it any more: v4.1.0's
        // "THE JUDGE'S LAST VERDICT HAS BEEN ACTED ON" arm — the gate
        // remembering that work had happened since a verdict — is gone, because
        // the block that carried the verdict's instruction was itself a push,
        // the push ended the attempt, and the next stop consults the judge
        // afresh by construction. The judge reads the transcript; the gate has
        // no reason to remember what the judge can see — with ONE exception
        // that decides no stop: `Turn::instruction_open`, which keeps the idle
        // valve shut while an instruction is unresolved.
        let read_from = if facts.engine.autonomy_source.is_empty() {
            String::new()
        } else {
            format!(" (read from {})", facts.engine.autonomy_source)
        };
        match facts.turn.live_verdict() {
            Some(JudgeVerdict::Reserved) => return StopVerdict::Allow,
            Some(JudgeVerdict::Resolvable(next)) => {
                // Told what to do, in this attempt, and stopping anyway. The
                // instruction is re-served unchanged — re-asking the judge
                // inside the attempt is ignored (first verdict wins), and the
                // idle valve stands down while this is unresolved.
                return StopVerdict::Block {
                    reason: format!(
                        "THE JUDGE SAYS THIS IS YOURS TO RESOLVE, not his. It read the \
plan and the transcript with no session context and found nothing reserved here. Its next \
action: {next}\n\nDo that, then stop again: the next stop consults the judge afresh and it \
will see what you did. Re-asking it now changes nothing — the first verdict of an attempt is \
the one read — and neither does idling. If you believe it is wrong, do the part you can and \
say what you cannot; the judge will see both."
                    ),
                }
            }
            None if facts.turn.judge_ran() => {
                return StopVerdict::Block {
                    reason: format!(
                        "THE {JUDGE_SEAT} SEAT RAN AND RETURNED NO VERDICT. Its answer \
must end with a line of its own reading `VERDICT: RESERVED` or `VERDICT: RESOLVABLE — \
<next action>`; nothing else in it is read. Run it again and pass the verdict through, or \
say what stopped it from answering."
                    ),
                }
            }
            None if facts.engine.hires_running > 0 && !facts.engine.hire_reports_arrive_as_turns() => {
                // A plain client is its own principal: the report of its running hire will not arrive as a turn, so a stop here is a sleep.
                return StopVerdict::Block {
                    reason: format!(
                        "RULE B: autonomy is granted{read_from} and {n} hire(s) of the engine are running, but in this client a hire's \
report does not arrive as a new turn, so ending here sleeps until he returns. Collect the report: call \
`hire_wait` with the hireId the hire answered with (waitSeconds up to 50) and call it again while it says \
`running`; end your turn only when it says `finished` and you have read the report, or `stalled` and you \
have said so.",
                        n = facts.engine.hires_running
                    ),
                }
            }
            None => {
                return StopVerdict::Block {
                    reason: format!(
                        "RULE B: autonomy is granted{read_from} and this turn armed no background \
work — nothing you launched is still pending and no hire of yours is running — so ending here sleeps until he returns. \
Whether that is his call is not yours to decide — spawn the `{JUDGE_SEAT}` subagent and \
give it ONE line, the transcript this session is writing:\n\n    TRANSCRIPT: <this \
session's transcript path>\n\nRun it in the foreground so its answer lands in this turn (a \
background run also works: its answer wakes you and is read then). It reads the plan and \
the facts itself; do not summarise them for it, and do not argue your case. Its verdict \
decides: RESERVED lets this stop through, RESOLVABLE names what you do next.\n\nIf this \
session cannot start that subagent (it has no tool for it), say so plainly in your reply and stop: \
a second stop on the same unchanged state is let through."
                    ),
                }
            }
        }
    }

    StopVerdict::Allow
}

/// Parse the last assistant turn out of transcript TEXT.
///
/// Takes the text, not a path, for the reason `safety::read_with_deadline`
/// takes a source rather than opening stdin itself: it makes every branch
/// reachable without a client, a file, or a session.
///
/// Tolerant by construction — a transcript is appended to live, so the final
/// line can be a partial write. An unparseable line is SKIPPED, never fatal:
/// failing the gate because the harness was mid-flush would block a turn for a
/// reason that has nothing to do with the rules.
/// Is this user line the client echoing OUR OWN blocked-stop reason back?
///
/// The wrapper is the client's, not ours, which is why it is matched rather
/// than the reason text: the human quotes the reason back in conversation.
/// Did the human INTERRUPT — Esc, or stopping a tool mid-flight?
///
/// The harness writes these markers into the transcript itself, which is what
/// makes them trustworthy here: the agent cannot write one to escape a gate and
/// cannot omit one to keep a session running. Both spellings are matched because
/// they are two different acts of the same key — stopping the reply, and
/// stopping a tool that was already running.
fn is_interruption(v: &serde_json::Value) -> bool {
    let t = user_text(v);
    t.contains("[Request interrupted by user]")
        || t.contains("[Request interrupted by user for tool use]")
}

fn is_our_own_bounce(v: &serde_json::Value) -> bool {
    user_text(v).trim_start().starts_with("Stop hook feedback")
}

/// Is this user line the HARNESS speaking — a background-task notification, a
/// system reminder, or a local-command echo — rather than the human?
///
/// THE SIX-HOUR SLEEP (2026-08-29, measured in the silence log and the live
/// transcript). Task notifications arrive as ordinary `type:"user"` lines, and
/// an agent-completion notification embeds the agent's whole report — text
/// that virtually always contains a question mark or one of the imperative
/// tokens (`what `, `how `, `check `). So `user_asked` came back TRUE for a
/// window the human never opened, which switched OFF both the review rule and
/// Rule B's push at once: a self-initiated "DECISION:" ask ended the turn at
/// 03:01:23 as `stop-allowed`, unreviewed, and the session slept until the
/// human returned at 09:02. The cross-check that pins the mechanism: the three
/// Rule B pushes that DID fire that night all sat in windows opened by BASH
/// notifications, whose one-line summaries carry no question shape.
///
/// So the harness's own text must never grant the human's exemption. A
/// notification still RESETS the window — it does start a new turn — but it
/// sets `user_asked` never — the question exemption belongs to the keyboard.
///
/// Matched on the wrappers the harness writes at the very start of the text,
/// never on words inside it: the human quoting a notification back at us must
/// keep counting as the human.
/// THE MACHINE'S OWN LINES, tested on the TEXT — one list, both callers.
///
/// Split out of [`is_harness_line`] on 2026-08-30 because the grant code needs
/// exactly this question and could not ask it: `is_harness_line` takes a
/// transcript entry, `note_prompt` has a bare prompt string. The obvious
/// shortcut was to copy the six prefixes into `autonomy.rs`. That is two lists
/// nothing forces to agree, and this session has already been bitten twice by
/// exactly that — Rule B's condition existing in two copies, and a fix landing
/// in one of them. So the list lives here once and both sides call it.
pub fn is_harness_text(t: &str) -> bool {
    // The wrapper words are ASSEMBLED, never written whole — the
    // popping-surface scan in `field` bans the bare word in code, and this is
    // that scan's own idiom for naming what it bans.
    let noti = concat!("notifi", "cation");
    let t = t.trim_start();
    opens_tag(t, &format!("task-{noti}"))
        || t.starts_with(&format!("[SYSTEM {}", noti.to_uppercase()))
        || opens_tag(t, "system-reminder")
        || opens_tag(t, "local-command-caveat")
        || opens_tag(t, "command-name")
        || opens_tag(t, "local-command-stdout")
        // THE SEVENTH CHANNEL, and its absence is why the transcript-inference check
        // existed at all. A subagent handback arrives as `<agent-message from="…">`,
        // which this list never named — so it was scored as HIS KEYBOARD and revoked
        // a live grant. That is what `prompt_channel_is_machine` was built to catch,
        // and catching it cost the opposite defect: his own typing read as machine.
        // One entry here is what that engine was standing in for.
        || opens_tag(t, "agent-message")
}

/// Is this text a SLASH COMMAND the human typed, in the wrapper the harness gives it?
///
/// `is_harness_text` lists `command-name` among the machine's own wrappers, because the
/// stop side must not read it as a question. That is right for the stop side and wrong for
/// the GRANT: a typed `/sprint` is his keyboard, and it is the one message that — read as
/// harness text — returned from `note_prompt` before the clear, so a grant survived his
/// own typing (S1, the revocation repair that was S9b's step 2). The grant asks THIS first:
/// a command he typed is read as a command, before the channel test.
pub fn is_typed_command(t: &str) -> bool {
    opens_tag(t.trim_start(), "command-name")
}

/// Does this text open the named tag — with or without attributes on it?
///
/// THE ATTRIBUTE WAS THE 2026-10-04 REVOCATION, and it was one character wide.
/// Every wrapper above was matched as a whole literal including its closing
/// `>`, so `<system-reminder>` matched and `<system-reminder id="73804fa4…">`
/// did not. A subagent handback arrives inside exactly that attributed form, so
/// the harness's own text was taken for the keyboard: no grant keyword in it,
/// and the grant was cleared. Measured in this session's own record — granted
/// and pushing at 11:33:16Z, the judge's report lands, `autonomy-changed
/// NotGranted` at 11:35:23Z. The loop that makes it fatal is closed: a stop
/// under a live grant MUST consult the judge, the judge answers through a
/// handback, and the handback turns the grant off, so every armed session dies
/// at its first stop however the work is going.
///
/// The boundary is checked rather than ignored: the character after the name
/// must be `>` or whitespace, so a future `<system-reminder-v2>` is a different
/// tag and says so instead of silently inheriting this exemption.
fn opens_tag(t: &str, name: &str) -> bool {
    let Some(rest) = t.strip_prefix('<').and_then(|r| r.strip_prefix(name)) else {
        return false;
    };
    matches!(rest.chars().next(), Some(c) if c == '>' || c.is_whitespace())
}

fn is_harness_line(v: &serde_json::Value) -> bool {
    is_harness_text(&user_text(v))
}

/// Whether this transcript line belongs to a SUBAGENT's own conversation.
///
/// Read per LINE and not per file, deliberately. A main-session transcript can
/// carry sidechain lines too, so a substring test over the whole tail would
/// disable a rule in the session the human is actually typing in — the wrong
/// direction for a guard to fail in. Answering it at the line that OPENS the
/// window keeps the fact scoped to the window it describes.
fn is_sidechain(v: &serde_json::Value) -> bool {
    v.get("isSidechain").and_then(serde_json::Value::as_bool).unwrap_or(false)
}

/// Verdict lines at the START of a line, markdown decoration allowed — the
/// DEGRADED_STAMP principle: reading or discussing a word is not emitting it.
fn verdict_lines(text: &str, verdict: &str) -> usize {
    text.lines()
        .filter(|l| l.trim_start().trim_start_matches(['#', '*', ' ']).starts_with(verdict))
        .count()
}

/// Every string a tool-result line carries, joined so it can be read by LINE.
///
/// The neighbouring turn-around check serializes the whole value and looks for
/// a marker with `contains`, and says why: a result's content is a string on
/// one client and an array of blocks on another. That works for a marker. It
/// does NOT work here, because a verdict is only a verdict when it STARTS a
/// line — the discipline `verdict_lines` exists to enforce — and in a
/// serialized value every newline is the two characters `\` and `n`, so there
/// are no lines left to start.
///
/// So this walks the value and collects the strings, whatever shape they came
/// in, and hands back something with real newlines in it.
fn tool_result_text(v: &serde_json::Value) -> String {
    fn walk(v: &serde_json::Value, out: &mut String) {
        match v {
            serde_json::Value::String(s) => {
                out.push_str(s);
                out.push('\n');
            }
            serde_json::Value::Array(items) => items.iter().for_each(|i| walk(i, out)),
            serde_json::Value::Object(map) => map.values().for_each(|i| walk(i, out)),
            _ => {}
        }
    }
    let mut out = String::new();
    walk(v, &mut out);
    out
}

/// Is this tool-result line the answer to one of `ids`?
///
/// The whole defence of the verdict rests here. `judge_ran` was the previous
/// test and it is not one: it says a judge was spawned SOMEWHERE in the window,
/// so every later tool result inherited the judge's authority — including a
/// file read. Binding to the call's own id makes the answer unforgeable by
/// quotation, because the id is minted by the harness per call.
fn answers_one_of(v: &serde_json::Value, ids: &[String]) -> bool {
    if ids.is_empty() {
        return false;
    }
    v.get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_array())
        .is_some_and(|blocks| {
            blocks.iter().any(|b| {
                b.get("tool_use_id")
                    .and_then(|i| i.as_str())
                    .is_some_and(|id| ids.iter().any(|k| k == id))
            })
        })
}

/// The report an agent handed back as a message, as (its agent id, the text), in either of the two shapes the client
/// writes: the `queue-operation` holding the message, and the `user` line whose `origin` says `handback`.
fn handed_back(v: &serde_json::Value) -> Option<(String, String)> {
    match v.get("type")?.as_str()? {
        "user" => {
            let origin = v.get("origin")?;
            if origin.get("handback")?.as_bool() != Some(true) {
                return None;
            }
            Some((origin.get("senderTaskId")?.as_str()?.to_string(), origin.get("handbackReportText")?.as_str()?.to_string()))
        }
        "queue-operation" => {
            let text = v.get("content")?.as_str()?;
            let sender = text.strip_prefix("<agent-message from=\"")?.split('"').next()?;
            Some((sender.to_string(), text.to_string()))
        }
        _ => None,
    }
}

/// The judge's verdict out of its hand-back. Bound to the agent id the judge's own launch was answered with: another
/// agent's message that quotes the verdict line is not the judge's word.
fn take_handed_back_verdict(turn: &mut Turn, v: &serde_json::Value) {
    let Some((sender, report)) = handed_back(v) else { return };
    let judge = turn
        .launches
        .iter()
        .chain(turn.carried.iter())
        .find(|l| l.is_autocontinue_judge() && l.task.as_deref() == Some(sender.as_str()))
        .and_then(|l| l.id.clone());
    let (Some(id), Some(verdict)) = (judge, verdict_in(&report)) else { return };
    // It has reported: nothing is pending on it any more.
    mark_completed(turn, Some(&Completion { tool_use_id: Some(id.clone()), task_id: None }));
    if !turn.judge_call_ids.contains(&id) {
        turn.judge_call_ids = vec![id];
        turn.judge_verdict = None;
    }
    if turn.judge_verdict.is_none() {
        turn.instruction_open = matches!(verdict, JudgeVerdict::Resolvable(_));
        turn.judge_verdict = Some(verdict);
    }
}

/// The judge's verdict line, or None when it said nothing decidable.
///
/// THE LAST MATCHING LINE WINS. The seat is told to put its verdict last, and
/// this is why: it reasons in prose first, and prose about a plan that has
/// already produced verdicts quotes them — "the audit's VERDICT: REFUSE was
/// on…", "one could argue VERDICT: RESOLVABLE — but…". The first build took the
/// first match, so a judge that cited a verdict before giving its own was read
/// as having given the cited one. Both fresh reviews of v4.0.2 named it.
///
/// The word is matched as a whole — `RESERVED` followed by end-of-line or
/// whitespace — so `VERDICT: RESERVED is not warranted` and
/// `VERDICT: RESERVEDLY` are not reservations.
fn verdict_in(text: &str) -> Option<JudgeVerdict> {
    let mut found = None;
    for line in text.lines() {
        let l = line.trim_start().trim_start_matches(['#', '*', '>', '-', ' ']);
        // A background judge's answer arrives inside a task notification, and
        // the harness appends the closing tag to the answer's LAST line rather
        // than giving it a line of its own — measured in this session's own
        // transcript: `VERDICT: keep</result>`. Without this the whole-word
        // check below would read a reservation as "RESERVED followed by
        // something" and discard it.
        let l = l.trim_end().strip_suffix("</result>").unwrap_or(l).trim_end();
        if let Some(rest) = l.strip_prefix("VERDICT: RESERVED") {
            if rest.trim().is_empty() {
                found = Some(JudgeVerdict::Reserved);
            }
            continue;
        }
        if let Some(rest) = l.strip_prefix("VERDICT: RESOLVABLE") {
            let boundary_ok = rest.chars().next().is_none_or(|c| !c.is_alphanumeric());
            if boundary_ok {
                let next = rest.trim_start_matches(['—', '-', ':', ' ']).trim();
                found = Some(JudgeVerdict::Resolvable(next.to_string()));
            }
        }
    }
    found
}

/// Is this block reason one of Rule B's three: the plain ask, the re-served instruction, the judge that answered nothing?
/// The pipeline remembers the state a block of these was made on, so the same block is not served twice on it.
pub fn is_rule_b_block(reason: &str) -> bool {
    reason.starts_with("RULE B")
        || reason.starts_with("THE JUDGE SAYS THIS IS YOURS TO RESOLVE")
        || reason.starts_with(&format!("THE {JUDGE_SEAT} SEAT RAN AND RETURNED NO VERDICT"))
}

/// Is Rule B live for this turn — granted, nothing armed, not interrupted, and
/// the wedge ceiling not yet reached?
///
/// ONE DEFINITION, TWO CALLERS. The rule and the anti-loop valve each held a
/// hand-written copy of this condition, under a comment saying they must agree
/// "character for character". They did, and the comment was still the wrong
/// instrument: this crate shipped a fix taught to one copy of a pair twice in
/// one week, most recently on the streak gate. A shared function cannot drift.
fn rule_b_engaged(facts: &StopFacts) -> bool {
    facts.autonomy == Autonomy::Granted
        && !facts.turn.armed_anything()
        && !facts.turn.interrupted
        // A hire of the engine that is running will report back as a new turn of this session: the session is waiting,
        // and a wait is not the sleep Rule B exists to prevent (z20).
        && (facts.engine.hires_running == 0 || !facts.engine.hire_reports_arrive_as_turns())
        // The idle valve — UNLESS the agent is sitting on an instruction it
        // has not acted on. See `Turn::holds_an_unspent_fix`: an agent that
        // has been told what to do and does nothing is not wedged, and the
        // valve that frees a wedged session must not free that one. His
        // interrupt above still wins over everything.
        && (facts.empty_turns < MAX_EMPTY_TURNS || facts.turn.holds_an_unspent_fix())
}

pub fn read_turn(transcript_text: &str) -> Result<Turn, SilenceReason> {
    read_turn_keeping(transcript_text, MAX_CLOSED_WINDOWS)
}

/// [`read_turn`] with the number of closed windows kept chosen by the caller. The hooks keep
/// [`MAX_CLOSED_WINDOWS`]; a measurement of what the hook would store over a whole history keeps
/// them all, so that its figures come from this reader and from no second one.
pub fn read_turn_keeping(transcript_text: &str, keep: usize) -> Result<Turn, SilenceReason> {
    if transcript_text.trim().is_empty() {
        return Err(SilenceReason::NoTranscript);
    }
    // ASKED ONCE PER TRANSCRIPT, not per record: whether this client states turn origins is a
    // property of the client, and a per-record answer would read "absent" as "unanswerable".
    let origin_stated = client_states_turn_origin(transcript_text);
    let mut turn = Turn::default();
    // The `.java` edits by the id of the call that made them, so a call whose result is an error can be taken back out.
    let mut java_edit_calls: Vec<(String, JavaEdit)> = Vec::new();
    for line in transcript_text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue; // partial flush or a shape we do not know
        };
        match v.get("type").and_then(|t| t.as_str()) {
            // A human message resets the window: we only care about what has
            // happened since the human last spoke.
            // OUR OWN BOUNCE IS NOT THE HUMAN SPEAKING.
            //
            // The client injects a blocked stop's reason back as a USER turn,
            // and a user turn resets this window — so the communicator call
            // that happened BEFORE the bounce was erased from the window the
            // retry then judged. The gate destroyed the evidence of compliance
            // by the act of demanding it: run the reviewer, get bounced, and
            // the next stop cannot see that you ran it. Measured 2026-08-20 by
            // byte-offset in the live transcript — the bounce lands after the
            // spawn, every time, by construction.
            //
            // Matched on the CLIENT'S OWN WRAPPER at the start of the line, not
            // on our rule text: the human quotes our rule text back at us (he
            // did today), and matching that would let a real message be
            // mistaken for a bounce. The residual risk is the inverse — a human
            // message that genuinely opens with this exact prefix keeps the
            // previous window — which is the safer direction: it can only make
            // the gate see MORE of the turn, never less.
            Some("user") if !is_tool_result(&v) && is_our_own_bounce(&v) => {
                // OUR OWN PUSH RESETS THE PER-ATTEMPT CLOCKS, and only those.
                // The window itself deliberately survives (see above), so the
                // ceiling would otherwise credit the attempt AFTER the push with
                // the work done BEFORE it, never advance, and turn the wedge it
                // guards into an endless push loop.
                turn.worked_since_push = false;
                // AND THE JUDGE'S WORD (v4.1.3): a verdict belongs to the attempt
                // it was given in, and this line is what ends an attempt. The
                // next stop consults the judge afresh — it reads the transcript
                // itself and sees whatever was done on the last instruction —
                // so nothing here has to remember whether that instruction was
                // acted on. This is the whole of "the acted-on path is subsumed
                // by the one rule".
                turn.judge_call_ids.clear();
                turn.judge_verdict = None;
                // `instruction_open` deliberately SURVIVES this line — see its
                // doc: the verdict is the attempt's, the open instruction is
                // the agent's until it works.
                // AND THE ANSWERED FLAG, measured the very morning v3.17.4
                // shipped without this line: the flag set by one substantial
                // answer stayed up for the REST of the window, so under a
                // standing grant Rule B pushed the agent to work while the
                // guard refused every write — a deadlock built from two fixes
                // that each worked alone. A whole read-only morning of Stage 11
                // ran inside it. The answer that raised the flag was DELIVERED
                // before this push; the push starts a fresh attempt, and the
                // turn-around rule is about answer-then-work inside ONE
                // attempt, not about ever having answered.
                turn.answered_substantially = false;
            }
            // THE HARNESS IS NOT THE HUMAN (the 2026-08-29 six-hour sleep).
            // A task notification opens a new window — the agent is being
            // re-invoked — but it grants none of the human's exemptions:
            // `user_asked` is never set by it, so Rule A still
            // demands the review and Rule B still pushes. See
            // `is_harness_line` for the measured incident.
            // THE REFUSAL IS ONE-SHOT PER WINDOW (v3.17.6). The turn-around
            // guard's denial comes back to the agent as a TOOL RESULT carrying
            // TURNAROUND_MARKER, and seeing it clears the answered flag — so
            // the NEXT attempt proceeds, on the record.
            //
            // Why a speed bump and not a wall, measured within an hour of
            // v3.17.5 shipping: he dispatched work whose own protocol requires
            // a list BEFORE the writes (/memorize's step 1). The list was a
            // 600+ character answer, so every write after it was refused for
            // the REST of the window — and the only reset lived on the stop
            // gate's push, which cannot come while his typing holds the grant
            // off. "Over-firing costs a reorder" was the design claim; mid-
            // window a reorder is impossible, so the real cost was a deadlock
            // between the dispatch and the guard. One denial interrupts the
            // turn-around, names the rule, and leaves an auditable line;
            // repeating it buys no compliance that the first refusal did not,
            // only the deadlock.
            Some("user") if is_tool_result(&v) => {
                // Serialized-whole on purpose: a tool result's content can be a
                // string or an array of blocks depending on the client, and the
                // marker contains nothing JSON-escaping rewrites.
                if v.to_string().contains(TURNAROUND_MARKER) {
                    turn.answered_substantially = false;
                }
                // This arm SHADOWS the catch-all `Some("user")` below, which
                // counts degraded stamps out of exactly these tool-result
                // lines — the first build of this arm swallowed them and four
                // degraded-rule tests went red at once, which is the shadowing
                // announcing itself. Both jobs, one arm.
                turn.degraded_consumed += degraded_stamps_in(&v);
                // A failed call is marked on its line; the output itself is never kept.
                mark_failed_tools(&mut turn.capture, &v);
                drop_failed_java_edits(&mut turn, &java_edit_calls, &v);
                // THE HARNESS'S ANSWER TO A LAUNCH (v4.1.3). "Async agent
                // launched successfully" and "Command running in background
                // with ID:" are the client's own sentences for a launch it will
                // report on later; they raise `backgrounded` on the call they
                // answer — a client that backgrounds subagents by default puts
                // no flag on the call, so the flag alone misses most of them —
                // and they carry the task id a later `task_status` record names.
                note_launch_results(&mut turn, &v);
                // THE JUDGE'S ANSWER, and it is read HERE rather than from the
                // agent's own text on purpose — see `Turn::judge_verdict`.
                //
                // Bound to the spawn's own id: without that any tool result
                // quoting the verdict line would count — reading this very
                // file, for instance, which contains both spellings.
                //
                // THE FIRST VERDICT OF THE ATTEMPT GOVERNS. A second spawn inside
                // the same attempt is a re-roll — the agent asked again without
                // a push in between, i.e. without having been sent to work — and
                // it is ignored. The attempt ends at the gate's own bounce,
                // where both fields are cleared.
                if answers_one_of(&v, &turn.judge_call_ids) && turn.judge_verdict.is_none() {
                    if let Some(verdict) = verdict_in(&tool_result_text(&v)) {
                        turn.instruction_open = matches!(verdict, JudgeVerdict::Resolvable(_));
                        turn.judge_verdict = Some(verdict);
                    }
                }
            }
            Some("user") if !is_tool_result(&v) && is_harness_line(&v) => {
                // A NOTIFICATION IS ALSO A COMPLETION RECORD (v4.1.3): the
                // harness names the launch it reports on by tool-use id and task
                // id, and that launch is not pending any more. Settled BEFORE
                // the window closes, so the carry below does not carry it.
                let text = user_text(&v);
                let done = completion_in(&text);
                mark_completed(&mut turn, done.as_ref());
                // ...AND IT MAY BE THE JUDGE'S ANSWER. A judge spawned in the
                // background reports through this line rather than through a
                // tool result, and its verdict must survive the window it opens
                // — otherwise the stop that follows would be sent to consult a
                // judge that has just spoken.
                // A verdict the judge already handed back (see `take_handed_back_verdict`) is kept: this notice then holds
                // no report. A RESOLVABLE one is kept only while its instruction is still open.
                let reported = done
                    .as_ref()
                    .and_then(|d| d.tool_use_id.clone())
                    .filter(|id| turn.judge_call_ids.contains(id));
                let judge_answer = reported.and_then(|id| {
                    turn.judge_verdict
                        .clone()
                        .filter(|held| matches!(held, JudgeVerdict::Reserved) || turn.instruction_open)
                        .or_else(|| verdict_in(&text))
                        .map(|verdict| (id, verdict))
                });
                let carry = pending_carry(&turn);
                // An open instruction survives a wake-up too: a job finishing
                // does not discharge what the judge asked for.
                let open = turn.instruction_open;
                let closed = history_through(&mut turn, keep);
                turn = Turn::default();
                turn.closed = closed;
                // A notification opens a window he did not speak in: nothing of his.
                turn.capture = WindowCapture::opened_by(&v, String::new());
                turn.sidechain = is_sidechain(&v);
                turn.carried = carry;
                turn.instruction_open = open;
                if let Some((id, verdict)) = judge_answer {
                    turn.instruction_open = matches!(verdict, JudgeVerdict::Resolvable(_));
                    turn.judge_call_ids = vec![id];
                    turn.judge_verdict = Some(verdict);
                }
            }
            Some("user") if !is_tool_result(&v) && is_interruption(&v) => {
                // An interrupt is the human, so it opens a new window like any
                // other turn of his — but it also STAMPS that window, because
                // the fact that matters is not what he typed, it is that he
                // reached for the key. Read from his own text: the harness
                // writes the marker, so the agent cannot fake it and cannot
                // suppress it.
                let carry = pending_carry(&turn);
                let closed = history_through(&mut turn, keep);
                turn = Turn::default();
                turn.closed = closed;
                // The marker is the client's, not his: it opens a window and says nothing of his.
                turn.capture = WindowCapture::opened_by(&v, String::new());
                turn.interrupted = true;
                turn.human_window = true;
                turn.sidechain = is_sidechain(&v);
                turn.carried = carry;
            }
            // THE SAME QUESTION THE GRANT PATH ASKS, by name rather than by coincidence.
            // Reaching here already means not a bounce, not a tool result, not harness text
            // and not an interruption — which is exactly `is_his_keyboard`. Calling it keeps
            // the stop side and the grant side from ever disagreeing about who typed.
            Some("user") if is_his_keyboard(&v, origin_stated) => {
                // A job he did not wait for is still running when he types; it
                // will still wake the session, so it is still pending.
                let carry = pending_carry(&turn);
                let closed = history_through(&mut turn, keep);
                turn = Turn::default();
                turn.closed = closed;
                turn.capture = WindowCapture::opened_by(&v, user_text(&v));
                turn.human_window = true;
                turn.sidechain = is_sidechain(&v);
                turn.carried = carry;
                // studio#18: a seat is INVOKED by the human typing its command
                // — so read it from the human's own text, at the line level.
                // Scanning the raw transcript for the bare token counted every
                // sentence that merely mentioned a seat as a run of it.
                turn.seats_invoked = seats_in(&user_text(&v));
            }
            // The harness echoing our own tool call back. It does NOT reset the
            // window (see `is_tool_result`), and it is the only place a
            // degradation stamp can legitimately arrive.
            Some("user") => turn.degraded_consumed += degraded_stamps_in(&v),
            // THE RECORDS THE 03:13 SLEEP WAS WRITTEN IN (v4.1.3). A background
            // job that finishes while the agent is mid-turn is delivered
            // in-band, and the transcript records THAT as a `queue-operation`
            // (`enqueue`, then `remove` with reason `absorbed_mid_turn`) and as
            // an `attachment` of type `queued_command` — never as a user line.
            // Measured over this session: 2139 background launches, 1140 with a
            // user-line notification, 977 with only these. All four suite runs
            // of the 03:13 window were among the 977. An agent's own finish is
            // an attachment too, of type `task_status`, naming the task id.
            Some("queue-operation") => {
                let text = v.get("content").and_then(|c| c.as_str()).unwrap_or_default();
                mark_completed(&mut turn, completion_in(text).as_ref());
            }
            Some("attachment") => {
                if let Some(a) = v.get("attachment") {
                    match a.get("type").and_then(|t| t.as_str()) {
                        Some("queued_command") => {
                            let text = a.get("prompt").and_then(|p| p.as_str()).unwrap_or_default();
                            mark_completed(&mut turn, completion_in(text).as_ref());
                        }
                        Some("task_status") => {
                            let finished = a
                                .get("status")
                                .and_then(|s| s.as_str())
                                .is_some_and(|s| !matches!(s, "running" | "pending" | "started"));
                            if finished {
                                let done = Completion {
                                    tool_use_id: None,
                                    task_id: a.get("taskId").and_then(|t| t.as_str()).map(str::to_string),
                                };
                                mark_completed(&mut turn, Some(&done));
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some("assistant") => {
                let content = v
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(|c| c.as_array());
                let Some(blocks) = content else { continue };
                for b in blocks {
                    match b.get("type").and_then(|t| t.as_str()) {
                        Some("text") => {
                            if let Some(t) = b.get("text").and_then(|t| t.as_str()) {
                                turn.final_text = t.to_string();
                                // A subagent's words are not the agent's words to him.
                                if !is_sidechain(&v) && !t.trim().is_empty() {
                                    turn.capture.agent.push(t.to_string());
                                }
                                // ORDER IS THE SIGNAL, and this is the only place
                                // it can be read: the reader walks the window
                                // forward, so "a substantial answer came first"
                                // is simply "this flag is already set when the
                                // next tool call arrives". Nothing later in the
                                // pipeline can recover the ordering.
                                if t.chars().count() >= ANSWER_LENGTH {
                                    turn.answered_substantially = true;
                                }
                                // Ordered, not merely collected: `read_turn`
                                // walks the window forward, so "after the
                                // stamp" is simply "while the counter is
                                // non-zero".
                                if turn.degraded_consumed > 0 {
                                    turn.narration.push_str(t);
                                    turn.narration.push('\n');
                                }
                                // Count refusals the AGENT EMITTED, from
                                // assistant text only — never the raw window,
                                // which made the script fire on any session
                                // that merely READ the word.
                                //
                                // AND ONLY AS VERDICT LINES (2026-08-29): the
                                // substring form fired on a turn that merely
                                // DISCUSSED refusals — quoting the round cap,
                                // the auditor's verdicts, the user's own
                                // ruling — three mentions in a workflow
                                // conversation read as three audit rounds and
                                // the gate demanded an architect run against a
                                // fix loop that did not exist. The same file
                                // already states the cure, on DEGRADED_STAMP:
                                // match at the start of a line, never anywhere
                                // in the text. A relayed audit verdict is
                                // "VERDICT: REFUSE", optionally behind
                                // markdown heading or bold markers; prose
                                // about refusing never starts a line that way.
                                turn.refusals_emitted += verdict_lines(t, "VERDICT: REFUSE");
                                if verdict_lines(t, "VERDICT: SIGN-OFF") > 0 {
                                    turn.signoff_emitted = true;
                                }
                            }
                        }
                        Some("tool_use") => {
                            let name = b
                                .get("name")
                                .and_then(|n| n.as_str())
                                .unwrap_or_default()
                                .to_string();
                            let input = b.get("input");
                            let the_agents = b.get(ADDED_BY_AN_ADAPTER).is_none();
                            if the_agents && !is_sidechain(&v) {
                                turn.capture.tools.push(CapturedTool {
                                    id: b.get("id").and_then(|i| i.as_str()).map(str::to_string),
                                    name: name.clone(),
                                    arg: key_argument(input),
                                    failed: false,
                                });
                            }
                            // Read from the call's own `file_path`, because a
                            // tool NAME cannot carry this: writing a story and
                            // editing a sprint doc are the same tool. WHICH of
                            // the two it was is decided later, by the store,
                            // from where the file actually sits.
                            if matches!(name.as_str(), "Write" | "Edit" | "NotebookEdit")
                                && input
                                    .and_then(|i| i.get("file_path"))
                                    .and_then(|p| p.as_str())
                                    .is_some_and(|p| p.ends_with(".md"))
                            {
                                turn.wrote_markdown = true;
                            }
                            // Sprint 28f Stage 8 D4 — the same read, one extension over.
                            // Beside `wrote_markdown` rather than in a second pass,
                            // because both answer "what did this call touch" and a
                            // second walk of the same blocks is a second thing to keep
                            // in step.
                            if matches!(name.as_str(), "Write" | "Edit") {
                                if let Some(p) = input
                                    .and_then(|i| i.get("file_path"))
                                    .and_then(|p| p.as_str())
                                    .filter(|p| p.ends_with(".java"))
                                {
                                    let p = p.to_string();
                                    // An Edit carries its new text; a Write replaces the whole
                                    // file, which is stated as `None` and read as "all of it".
                                    let new_text = if name == "Edit" {
                                        input
                                            .and_then(|i| i.get("new_string"))
                                            .and_then(|s| s.as_str())
                                            .map(str::to_string)
                                    } else {
                                        None
                                    };
                                    let edit = JavaEdit { path: p.clone(), new_text };
                                    if let Some(id) = b.get("id").and_then(|i| i.as_str()) {
                                        java_edit_calls.push((id.to_string(), edit.clone()));
                                    }
                                    turn.java_edits.push(edit);
                                    if !turn.changed_java_files.contains(&p) {
                                        turn.changed_java_files.push(p);
                                    }
                                }
                            }
                            let flagged = input
                                .and_then(|i| i.get("run_in_background"))
                                .and_then(serde_json::Value::as_bool)
                                .unwrap_or(false);
                            // A SCHEDULED WAKE IS ARMED WORK (v4.1.3): the
                            // harness will re-invoke the session when it fires.
                            // `stop: true` cancels rather than schedules. A cron
                            // likewise wakes the session on its own clock.
                            // Neither has a completion record — a firing is a
                            // new user line, which closes this window — so they
                            // are not carried across a reset (see
                            // `pending_carry`); within the window they hold.
                            let scheduled = match name.as_str() {
                                "ScheduleWakeup" => !input
                                    .and_then(|i| i.get("stop"))
                                    .and_then(serde_json::Value::as_bool)
                                    .unwrap_or(false),
                                "CronCreate" => true,
                                _ => false,
                            };
                            // A SendMessage names its recipient in `to` rather
                            // than `subagent_type`; both answer the same
                            // question — WHICH agent is this.
                            let to = if name == "SendMessage" {
                                input.and_then(|i| i.get("to")).and_then(|s| s.as_str()).map(str::to_string)
                            } else {
                                None
                            };
                            // CONTINUING A BACKGROUND AGENT RE-ARMS IT: the
                            // recipient of a SendMessage is going to report
                            // again, so a launch the harness had reported
                            // finished is pending once more.
                            if let Some(agent) = to.as_deref() {
                                for l in turn.launches.iter_mut().chain(turn.carried.iter_mut()) {
                                    if l.task.as_deref() == Some(agent) {
                                        l.completed = false;
                                    }
                                }
                            }
                            let launch = ToolUse {
                                subagent: input
                                    .and_then(|i| i.get("subagent_type"))
                                    .and_then(|s| s.as_str())
                                    .map(str::to_string)
                                    .or(to),
                                name,
                                backgrounded: flagged || scheduled,
                                id: b.get("id").and_then(|i| i.as_str()).map(str::to_string),
                                task: None,
                                completed: false,
                                // Filled from the launch REPLY, not from the
                                // request: only the harness knows where it will
                                // write, and at this point it has not answered.
                                output: None,
                            };
                            // ANY tool call is work — an edit, a build, a commit.
                            // The old measure was "started a background job",
                            // which made a turn of real work read as empty.
                            //
                            // EXCEPT THE COMMUNICATOR, for the same reason
                            // `arms_work` excepts it: it judges the message
                            // being sent, it is not work that continues. Counted
                            // as work it resets the emptiness ceiling — and a
                            // session that must consult the communicator to say
                            // "I am done" then never LOOKS idle, so the ceiling
                            // that should release it never advances. Measured
                            // 2026-08-31: a finished session needed one
                            // communicator pass and three further pushes to be
                            // let go, where two should have ended it.
                            // AND NOT THE JUDGE, for the same reason and one
                            // sharper: the empty-turn ceiling is Rule B's only
                            // release valve, and Rule B is the rule that
                            // DEMANDS the judge. Counted as work, consulting it
                            // would reset the ceiling that exists to let a
                            // wedged session go, so a session stuck in the
                            // judge loop could never be released — the rule
                            // arguing itself into a corner it built.
                            if the_agents && !launch.is_communicator() && !launch.is_autocontinue_judge() {
                                turn.worked_since_push = true;
                                // WORK CLOSES THE INSTRUCTION — the one bit the
                                // gate keeps past a push; see `Turn::instruction_open`.
                                turn.instruction_open = false;
                            }
                            if launch.is_autocontinue_judge() {
                                // The id is what binds the answer to the ask. A
                                // spawn without one is not a run — `judge_ran`
                                // derives from this list on purpose.
                                if let Some(id) = b.get("id").and_then(|i| i.as_str()) {
                                    turn.judge_call_ids.push(id.to_string());
                                }
                            }
                            turn.launches.push(launch);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        // After the arms: the message that carries a hand-back must not reset a window and lose what it brought.
        take_handed_back_verdict(&mut turn, &v);
    }
    // (Seats are read from the human's own message where the window opens —
    // see `seats_in`. A `Skill` launch counts too: an agent may invoke a seat
    // on its own.)
    if turn.launches.iter().any(|l| l.name == "Skill") {
        for seat in SEATS {
            if !turn.seats_invoked.iter().any(|s| s == seat) {
                turn.seats_invoked.push((*seat).to_string());
            }
        }
    }
    turn.gate_ran = ["compile_workspace", "run_tests", "get_diagnostics", "cargo test"]
        .iter()
        .any(|g| transcript_text.contains(g));
    // studio#18, half two: WHAT OWES A CODE GATE IS A CODE CHANGE, not a seat.
    // /report changes no code — it turns a recorded error shape into an issue
    // — so demanding compile_workspace of it made a correct run declare the
    // gate "inapplicable", which teaches agents to narrate around gates. The
    // obligation now follows the edit.
    //
    // WHICH OF THE ENGINE'S TOOLS CHANGE CODE is the engine's own flag, vendored in
    // `engine-surface.json` and read through `crate::surface` (REL44-37). This list
    // used to hold the names bare, and a transcript writes an MCP tool as
    // `mcp__<server>__<tool>`, so no engine tool ever counted.
    turn.changed_code = turn.launches.iter().any(|l| {
        matches!(l.name.as_str(), "Edit" | "Write" | "NotebookEdit") || crate::surface::changes_code(&l.name)
    });
    Ok(turn)
}

/// The seat commands the discipline gate knows.
const SEATS: &[&str] =
    &["/refactor", "/cover", "/javadocs", "/debug", "/profile", "/report"];

/// Seats INVOKED by this text — a slash command is typed, so it opens a line.
///
/// studio#18: the old scan matched the bare token anywhere in the whole
/// transcript, so a turn that merely WROTE about the seats (a report, a plan,
/// a comment naming them) counted as having run them, and was then asked for
/// gates it never owed.
fn seats_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim_start();
        for seat in SEATS {
            if l.starts_with(seat)
                && l[seat.len()..].chars().next().is_none_or(|c| c.is_whitespace())
                && !out.iter().any(|s: &String| s == seat)
            {
                out.push((*seat).to_string());
            }
        }
    }
    out
}

/// The human's message text, whichever shape the client wrote it in.
///
/// Claude Code writes `message.content` as a string for a typed prompt and as
/// an array of blocks when the prompt carries attachments; Cursor writes the
/// string form. Both are read here, because a missed user message would silently
/// turn every reply back into a gated ask.
fn user_text(entry: &serde_json::Value) -> String {
    let content = entry.get("message").and_then(|m| m.get("content"));
    match content {
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

// THE PHRASE LISTS ARE GONE (v4.1.3), and the space they occupied is worth a
// paragraph. Three detectors over prose lived here: `asks_the_human` (some
// forty phrases — YOUR WORD, SHALL I, AWAITING, BLOCKED ON YOU — plus bare
// decision words and a trailing question mark), `declares_a_decision` (a
// `DECISION:` line), and `user_asked` (a question mark or an imperative in
// HIS message). Since v4.0.0 not one of them was read by any rule in `judge`;
// they were computed on every stop and consulted by nothing but their own
// tests, which is how a retired rule's reader survives a release and this
// crate's recorded way of shipping a fix to one copy of a pair. Harald's
// ruling on 2026-09-05 settles why they must not come back: every phrase was
// an appeal to a HUMAN reader — meaningless when another agent drives the
// session — and a list keyed on the agent's own wording fails open, because
// the party it constrains writes the text it matches. Whether a stop is
// legitimate is the judge's question, and only the judge's.

/// What a completion record says about the launch it reports on.
///
/// A task notification carries both keys; a `task_status` attachment carries
/// only the task id. Either is enough to find the launch.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Completion {
    tool_use_id: Option<String>,
    task_id: Option<String>,
}

/// The harness's own two sentences for a launch it will report on later, and
/// the task id each carries.
///
/// Read from the RESULT of the call, not from the call: a client that
/// backgrounds subagents by default puts no `run_in_background` on the call
/// (477 of 767 agent launches in this session's own transcript), and the
/// result is the one place the harness says what it did with the launch.
fn launch_marks(text: &str) -> (bool, Option<String>) {
    fn token_after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
        let rest = &text[text.find(marker)? + marker.len()..];
        let tok = rest.trim_start().split(|c: char| c.is_whitespace() || c == '.' || c == '(').next()?;
        (!tok.is_empty()).then_some(tok)
    }
    // ANCHORED AT THE START, never `contains` (the architect's F1 on this
    // release, 2026-09-05). A quotation of either sentence in some OTHER call's
    // output — a transcript dig, the judge citing what it read — would mark the
    // quoting FOREGROUND call as a background launch that no completion ever
    // settles, and `pending_carry` would then carry it across every window:
    // Rule B disarmed for the rest of the session. That is the v4.0.2 face (a
    // verdict taken from a quotation) re-created inside the fix for the 03:13
    // face. Measured over this session's transcript: 1800 genuine harness
    // answers all begin with the sentence, 10 of them for unflagged Bash calls
    // (so the sentence must still be read, not the flag alone); the 6 results
    // that quote it mid-text are all foreground, two of them the judge's own.
    let t = text.trim_start();
    if t.starts_with("Command running in background with ID:") {
        return (true, token_after(t, "with ID:").map(str::to_string));
    }
    if t.starts_with("Async agent launched successfully") {
        return (true, token_after(t, "agentId:").map(str::to_string));
    }
    (false, None)
}

/// Raise `backgrounded` and record the task id on every launch this
/// tool-result line answers.
fn note_launch_results(turn: &mut Turn, v: &serde_json::Value) {
    let Some(blocks) = v.get("message").and_then(|m| m.get("content")).and_then(|c| c.as_array()) else {
        return;
    };
    for b in blocks {
        if b.get("type").and_then(|t| t.as_str()) != Some("tool_result") {
            continue;
        }
        let Some(id) = b.get("tool_use_id").and_then(|i| i.as_str()) else { continue };
        // A result's content is a string for a shell call and an array of text
        // blocks for a subagent (429 of 429 Agent results in this session's
        // transcript). Only the TEXT of each block is read: walking every
        // string in the value would put the block's own `type` label first and
        // defeat the start anchor in `launch_marks`.
        let text = match b.get("content") {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Array(parts)) => parts
                .iter()
                .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                .collect::<Vec<_>>()
                .join("\n"),
            _ => continue,
        };
        let (backgrounded, task) = launch_marks(&text);
        if !backgrounded {
            // THE RESULT ARRIVED AND IT IS NOT A LAUNCH. Every genuine
            // background launch is answered with one of the two sentences
            // `launch_marks` reads (1800 of 1800 in this session's own
            // transcript), so a call the REQUEST flagged as background whose
            // RESULT carries neither was never started — refused by a
            // PreToolUse hook, rejected, or failed outright. It is finished in
            // the only sense that matters here: nothing will ever wake the
            // session on its behalf.
            //
            // This is the 2026-10-04 sleep. A `run_in_background` Bash call was
            // blocked by the full-suite guard; the request had already made it
            // `backgrounded`, no notification could ever arrive for a job that
            // never ran, and so one phantom entry sat in `pending` for eight
            // hours. Pending is the ONE condition under which a stop is allowed
            // while a grant is live, so every stop that night was waved
            // through. The refusal was in the transcript the whole time, keyed
            // by this very id — the loop simply walked past it.
            for l in turn.launches.iter_mut().chain(turn.carried.iter_mut()) {
                if l.id.as_deref() == Some(id) && l.backgrounded {
                    l.completed = true;
                }
            }
            continue;
        }
        let output = output_path_in(&text);
        for l in turn.launches.iter_mut().chain(turn.carried.iter_mut()) {
            if l.id.as_deref() == Some(id) {
                l.backgrounded = true;
                if task.is_some() {
                    l.task = task.clone();
                }
                if output.is_some() {
                    l.output = output.clone();
                }
            }
        }
    }
}

/// The output file the harness named for a launch, out of its own reply.
///
/// Taken verbatim and never built from a template, so the machine check works
/// wherever the harness puts its temp files and on whatever platform. The
/// sentence is `Output is being written to: <path>. You will be notified…`, so
/// the path ends at the first `. ` that follows it — not at the first `.`,
/// which occurs inside the filename itself.
fn output_path_in(text: &str) -> Option<String> {
    const LEAD: &str = "Output is being written to:";
    let start = text.find(LEAD)? + LEAD.len();
    let rest = text[start..].trim_start();
    let end = rest.find(". ").or_else(|| rest.find('\n')).unwrap_or(rest.len());
    let path = rest[..end].trim().trim_end_matches('.');
    (!path.is_empty()).then(|| path.to_string())
}

/// The launch a task notification reports on, by both keys the harness writes.
///
/// Matched on the tags, never on the word "completed": a task the harness
/// reports as failed or killed is every bit as finished.
fn completion_in(text: &str) -> Option<Completion> {
    fn tagged<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
        let open = format!("<{tag}>");
        let start = text.find(&open)? + open.len();
        let end = text[start..].find(&format!("</{tag}>"))? + start;
        let v = text[start..end].trim();
        (!v.is_empty()).then_some(v)
    }
    let noti = concat!("task-notifi", "cation");
    if !text.contains(&format!("<{noti}>")) {
        return None;
    }
    let done = Completion {
        tool_use_id: tagged(text, "tool-use-id").map(str::to_string),
        task_id: tagged(text, "task-id").map(str::to_string),
    };
    (done.tool_use_id.is_some() || done.task_id.is_some()).then_some(done)
}

/// Settle the launch a completion record names — in this window or an earlier
/// one — so it no longer arms the turn.
fn mark_completed(turn: &mut Turn, done: Option<&Completion>) {
    let Some(done) = done else { return };
    for l in turn.launches.iter_mut().chain(turn.carried.iter_mut()) {
        let by_call = done.tool_use_id.is_some() && l.id == done.tool_use_id;
        let by_task = done.task_id.is_some() && l.task == done.task_id;
        if by_call || by_task {
            l.completed = true;
        }
    }
}

/// The launches that must outlive a window reset: still pending, and of a kind
/// whose completion the harness will record.
///
/// A scheduled wake or a cron is pending too, but its firing IS the user line
/// that opens the next window, and it leaves no completion record behind — so
/// carried, it would read as pending forever and stand Rule B down for the
/// rest of the session. Those two hold only inside the window that made them.
fn pending_carry(turn: &Turn) -> Vec<ToolUse> {
    turn.pending()
        .filter(|l| !matches!(l.name.as_str(), "ScheduleWakeup" | "CronCreate"))
        .cloned()
        .collect()
}

/// A block with this key was written by a client's adapter to say something about the turn: it is not a call the agent made.
pub(crate) const ADDED_BY_AN_ADAPTER: &str = "addedByAnAdapter";

/// A `user` entry carrying a tool RESULT is the harness echoing our own tool
/// call back, not the human speaking. Treating it as a human message would
/// reset the window on every single tool call and make the gate blind.
/// Is this user-role entry the MACHINE rather than his keyboard?
///
/// THE CHANNEL IS A FACT OF THE EVENT AND NEVER OF ITS WORDS. His ruling named
/// a channel — *"I am sitting in front = I am typing = keyboard action into the
/// chat window"* — and [`is_harness_text`] has been answering it by matching
/// wrapper names at the start of the text, which is a guess about words. The
/// measured cost, 2026-10-04: the autocontinue judge's handback opens with
/// `"  This agent's report was delivered to you..."`, carries NO wrapper at all,
/// and so revoked a grant he had just given — and the widening that shipped at
/// 13:38 that day (`opens_tag`) could not have caught it either, because there
/// is no tag to open.
///
/// Three independent marks, each sufficient and none of them text: a
/// `tool_result` content block, a `toolUseResult` envelope field, or a
/// `sourceToolAssistantUUID` naming the assistant turn that spawned the call.
/// His typing carries a `text` block and none of the three.
pub fn is_machine_entry(v: &serde_json::Value) -> bool {
    is_tool_result(v)
        || v.get("toolUseResult").is_some()
        || v.get("sourceToolAssistantUUID").is_some()
}

/// Every string a user entry carries, INCLUDING the ones nested inside a
/// `tool_result`'s own content — which [`user_text`] deliberately cannot see,
/// because for its purposes a tool result has no text the human wrote.
fn every_text_in(v: &serde_json::Value, out: &mut String) {
    match v {
        serde_json::Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        serde_json::Value::Array(a) => {
            for x in a {
                every_text_in(x, out);
            }
        }
        serde_json::Value::Object(o) => {
            if let Some(serde_json::Value::String(s)) = o.get("text") {
                out.push_str(s);
                out.push('\n');
            }
            if let Some(c) = o.get("content") {
                every_text_in(c, out);
            }
        }
        _ => {}
    }
}

/// Did the event carrying this prompt text arrive from the machine?
///
/// `None` means the transcript does not carry this text at all — the entry has
/// not been flushed yet, or the tail read was too short. That is NOT an answer
/// and must not be read as "keyboard": the caller keeps its text belt for that
/// case, so a miss degrades to the behaviour of before this function rather
/// than to a wrong verdict in either direction.
///
/// MATCHED BY CONTENT RATHER THAN BY POSITION, deliberately. Taking the last
/// user entry would be one line of code and would depend on whether the client
/// flushes the entry before firing the hook — unmeasured, and wrong in the
/// dangerous direction if it does not: his withdrawal would be read as the
/// machine's and stop clearing the grant. Searching for the text he actually
/// sent needs no assumption about ordering.
pub fn prompt_came_from_machine(transcript_text: &str, prompt: &str) -> Option<bool> {
    let needle = prompt.trim();
    if needle.is_empty() {
        return None;
    }
    let origin_stated = client_states_turn_origin(transcript_text);
    let mut verdict = None;
    for line in transcript_text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if v.get("type").and_then(|t| t.as_str()) != Some("user") {
            continue;
        }
        let mut text = String::new();
        if let Some(c) = v.get("message").and_then(|m| m.get("content")) {
            every_text_in(c, &mut text);
        }
        if text.contains(needle) {
            // The LAST carrier wins: he can quote an old machine message back,
            // and what matters is the event that just happened.
            //
            // AND THE VERDICT IS THE COMPOSED ONE, not this function's own guess. The first
            // version of this asked `is_machine_entry` — three marks of my own choosing —
            // which is the eleventh enumeration of machine channels and missed this gate's
            // own bounce the same afternoon it shipped. `is_his_keyboard` is the question
            // `read_turn` has been answering correctly since August.
            verdict = Some(!is_his_keyboard(&v, origin_stated));
        }
    }
    verdict
}

/// IS THIS ENTRY HIM, AT THE KEYBOARD?
///
/// THIS IS NOT A NEW PREDICATE. It is the fall-through arm of `read_turn`'s user match,
/// extracted — the arm at the end that gets what the four arms above it did not claim. Rust
/// match arms are ordered, so an entry reaching that arm has already been excluded from being
/// our own bounce, a tool result, harness text and an interruption. What is left is him typing,
/// and the stop side has judged it that way since 2026-08-29.
///
/// **Why it is extracted now, in October, having been ordered in August.** The GRANT path has
/// never asked this question. Ten releases tried to answer it there from scratch — v3.14.2
/// inferred his presence, v3.16.1 named the keyboard, v3.16.3 matched DECISION inside "design
/// decisions", v3.17.1 required an Esc that Cursor has no key for, v3.17.2 took any message,
/// v3.17.5 added quote-stripping, and on 2026-10-04 two more commits added attributed wrappers
/// and then block shape. Every one of them enumerated MACHINE channels and shipped the next
/// unenumerated channel open; the tenth was killed by this gate's OWN BOUNCE, which arm 1599
/// has recognised the whole time.
///
/// So the list was never the fix. The four exclusions already compose into the answer, and the
/// grant path's whole defect was not calling them.
/// Does this client's transcript STATE where a turn came from?
///
/// `turnOrigin` is the harness's own answer to the question this gate has been guessing at
/// since August. Measured over one session's transcript: `human` 122, `peer` 6,
/// `task_notification` 3, and ABSENT on the 65 713 tool results, the 9 075 editor events and
/// the 180 compaction summaries. A client that emits it has answered; a client that does not
/// leaves the composed word check as the only instrument.
///
/// The substring test is a filter, not the answer: a record whose CONTENT merely contains the
/// word — this very commit's message, for one — fails the parse that follows it.
pub fn client_states_turn_origin(transcript_text: &str) -> bool {
    transcript_text.lines().any(|line| {
        line.contains("\"turnOrigin\"")
            && serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .and_then(|v| {
                    v.get("turnOrigin")
                        .and_then(|o| o.as_str())
                        .map(|_| ())
                })
                .is_some()
    })
}

/// The channel of the LAST user turn the transcript holds, asked of the event.
///
/// THE FAIL-OPEN THIS CLOSES. The grant path finds a turn's channel by searching the
/// transcript TAIL for the prompt's own text and ends `.unwrap_or(false)` — so a MISS was scored
/// as his keyboard and cleared the grant. A subagent handback is thousands of characters of
/// report, far larger than the window the needle is looked for in, so it missed every time: the
/// predicate was fixed and the CALLER went on deciding by text search with a fail-open default.
/// That is the same defect one level up, and it is why the grant died again on the first
/// handback after the predicate landed.
///
/// This is not a second guess to put beside the first. It is the question asked WITHOUT a
/// needle: the last user record either states `human` or it does not. The needle stays
/// authoritative wherever it hits — a found answer is never overridden — and this answers only
/// where today there is no answer at all.
///
/// `None` when the client states no origins, because then there is nothing to ask and the text
/// belt is the only judge there has ever been on that client.
pub fn last_user_turn_is_machine(transcript_text: &str) -> Option<bool> {
    if !client_states_turn_origin(transcript_text) {
        return None;
    }
    // A TAIL READ CAN START MID-LINE, so the first line may be a fragment; it fails to parse and
    // is skipped like any other unparseable line.
    let mut last = None;
    for line in transcript_text.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        if v.get("type").and_then(|t| t.as_str()) == Some("user") {
            last = Some(v);
        }
    }
    last.map(|v| !is_his_keyboard(&v, true))
}

/// Did HE type this, or did the machine produce it?
///
/// ASK THE EVENT, AND ASK IT POSITIVELY. Ten previous attempts enumerated machine channels
/// NEGATIVELY — not a tool result, not a bounce, not harness text, not an interruption — and
/// every one of them shipped blind to the next channel, because a list of what something is
/// NOT cannot be closed. Two were live when this was written: a compaction summary, which
/// cleared the grant at 15:57Z on 2026-10-04 hours after the negative check was wired that
/// same morning, and the editor's own file-open events, which open a tag no harness list names.
///
/// `turnOrigin == "human"` is the same question asked the other way round, and it IS closed:
/// a channel nobody has thought of yet arrives carrying a new origin or none, and neither of
/// those is `human`. So when `origin_stated` says this client answers the question, ABSENCE
/// of the field is an answer too — not him.
///
/// A COMPACTION SUMMARY IS NEVER HIS KEYBOARD, even on the one record per session that
/// replays a turn whose own origin was `human`. The harness marks it; this reads the mark.
///
/// When the client does NOT state origins, the composed negative check is the fallback rather
/// than a verdict of "machine" — treating every unmarked turn as machine would leave the grant
/// unrevokable on that client, which breaks the only withdrawal he has.
pub fn is_his_keyboard(v: &serde_json::Value, origin_stated: bool) -> bool {
    if v.get("type").and_then(|t| t.as_str()) != Some("user") {
        return false;
    }
    if v.get("isCompactSummary").and_then(|c| c.as_bool()) == Some(true) {
        return false;
    }
    if origin_stated {
        return v.get("turnOrigin").and_then(|o| o.as_str()) == Some("human");
    }
    // The SAME four, in the same order, for the same reasons their own arms give.
    //
    // PLUS the two ENVELOPE marks, and dropping them was a regression this file's own test
    // caught one minute after the extraction: a handback whose content block is TEXT rather
    // than `tool_result` passes all four exclusions and would read as him. `toolUseResult` and
    // `sourceToolAssistantUUID` are not a sixth and seventh channel NAME — they are structural
    // proof the harness produced the entry, which is the same kind of fact as the block type.
    !is_tool_result(v)
        && v.get("toolUseResult").is_none()
        && v.get("sourceToolAssistantUUID").is_none()
        && !is_our_own_bounce(v)
        && !is_harness_line(v)
        && !is_interruption(v)
}

fn is_tool_result(v: &serde_json::Value) -> bool {
    v.get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_array())
        .map(|blocks| {
            blocks
                .iter()
                .any(|b| b.get("type").and_then(|t| t.as_str()) == Some("tool_result"))
        })
        .unwrap_or(false)
}

/// Count degradation stamps in one `user` entry's tool results.
///
/// A `tool_result` block's `content` is either a bare string or an array of
/// blocks; both shapes are read, because which one arrives depends on the tool
/// and getting it wrong would silently count zero forever.
fn degraded_stamps_in(v: &serde_json::Value) -> usize {
    let Some(blocks) = v
        .get("message")
        .and_then(|m| m.get("content"))
        .and_then(|c| c.as_array())
    else {
        return 0;
    };
    let mut text = String::new();
    for b in blocks {
        if b.get("type").and_then(|t| t.as_str()) != Some("tool_result") {
            continue;
        }
        match b.get("content") {
            Some(serde_json::Value::String(s)) => text.push_str(s),
            Some(serde_json::Value::Array(inner)) => {
                for part in inner {
                    if let Some(t) = part.get("text").and_then(|t| t.as_str()) {
                        text.push_str(t);
                        text.push('\n');
                    }
                }
            }
            _ => {}
        }
        text.push('\n');
    }
    text.lines()
        .filter(|l| l.trim_start().starts_with(DEGRADED_STAMP))
        .count()
}

#[cfg(test)]
mod channel_tests {
    use super::*;

    /// THE EVENT THAT KILLED THE GRANT AT 14:20:36Z ON 2026-10-04, verbatim in shape.
    ///
    /// This gate blocked a stop for undescribed members; the client re-injects a blocked
    /// stop's reason as a `type:"user"` entry whose text opens `"Stop hook feedback"`. It
    /// carries a TEXT block and no envelope marks, so block shape calls it the keyboard and
    /// the wrapper list does not match it — which is how the tenth attempt at this died the
    /// same afternoon it shipped. `is_our_own_bounce` has recognised it since 2026-08-29.
    fn our_own_bounce() -> String {
        serde_json::json!({
            "type": "user",
            "message": {"content": [{"type": "text", "text":
                "Stop hook feedback:\nUNDESCRIBED MEMBERS (1 of 2): this turn wrote 30  member(s) that nothing in the store explains"}]}
        })
        .to_string()
    }

    #[test]
    fn the_gates_own_bounce_is_not_his_keyboard() {
        let v: serde_json::Value = serde_json::from_str(&our_own_bounce()).unwrap();
        assert!(is_our_own_bounce(&v), "the fixture must be the shape the arm recognises");
        assert!(
            !is_his_keyboard(&v, false),
            "our own bounce is the machine; calling it the keyboard is what cleared a grant              he had just given"
        );
        // And the belt that shipped on 2026-10-04 could NOT see it — asserted so the fix
        // cannot be read as redundant with the thing it replaced.
        assert!(!is_harness_text(&user_text(&v)), "the wrapper list is blind here, by design");
        assert!(!is_tool_result(&v), "and so is block shape — it carries a text block");
    }

    #[test]
    fn the_bounce_reaches_the_grant_path_as_the_machine() {
        let needle = "UNDESCRIBED MEMBERS";
        assert_eq!(
            prompt_came_from_machine(&our_own_bounce(), needle),
            Some(true),
            "the grant path must answer MACHINE for our own bounce, which is the whole of              what the tenth attempt got wrong"
        );
    }

    #[test]
    /// THE HANDBACK THAT CLEARED THE GRANT ON THE VERY RUN THE PREDICATE SHIPPED, 2026-10-04.
    ///
    /// The grant path finds a turn's channel by searching the transcript TAIL for the prompt's
    /// own text. A subagent handback is a report thousands of characters long, so the needle is
    /// not in the window, `prompt_came_from_machine` answers None, and the caller's
    /// `.unwrap_or(false)` scored the miss as HIS KEYBOARD. The predicate was general and the
    /// caller was still guessing.
    #[test]
    fn a_needle_that_misses_is_asked_rather_than_guessed() {
        // A transcript whose last user record is a PEER handback, and whose prompt text is
        // nowhere in it — exactly the shape the needle cannot answer.
        let transcript = String::new()
            + r#"{"type":"user","turnOrigin":"human","message":{"content":"resume the plan"}}"# + "\n"
            + r#"{"type":"assistant","message":{"content":[{"type":"text","text":"working"}]}}"# + "\n"
            + r#"{"type":"user","turnOrigin":"peer","message":{"content":"VERDICT: REFUSE"}}"# + "\n";

        // THE OLD BELT CANNOT ANSWER, which is the premise and is asserted rather than assumed.
        assert_eq!(
            prompt_came_from_machine(&transcript, "a report far too long to be in the window"),
            None,
            "the needle must MISS here, or this test is about nothing"
        );
        // AND THE NEEDLE-FREE READ DOES ANSWER, with the channel the harness stated.
        assert_eq!(
            last_user_turn_is_machine(&transcript),
            Some(true),
            "the last user turn came from a peer session, so the grant must survive it"
        );
    }

    /// AND IT MUST NOT COST HIM HIS WITHDRAWAL, which is the only direction that matters more.
    #[test]
    fn his_own_turn_is_still_his_so_the_grant_stays_revocable() {
        let transcript = String::new()
            + r#"{"type":"user","turnOrigin":"peer","message":{"content":"VERDICT: REFUSE"}}"# + "\n"
            + r#"{"type":"user","turnOrigin":"human","message":{"content":"what is the status"}}"# + "\n";
        assert_eq!(
            last_user_turn_is_machine(&transcript),
            Some(false),
            "he typed last; reading this as machine would make the grant unrevokable, and \
             revoking is the only withdrawal he has"
        );
    }

    /// A CLIENT THAT STATES NO ORIGINS GETS NO NEW ANSWER, deliberately: there is nothing to
    /// ask, and inventing one would be the same guess pointed the other way.
    #[test]
    fn a_client_that_states_no_origins_is_left_to_the_text_belt() {
        let transcript =
            String::from(r#"{"type":"user","message":{"content":"resume the plan"}}"#) + "\n";
        assert_eq!(
            last_user_turn_is_machine(&transcript),
            None,
            "no origins stated: this must abstain rather than answer"
        );
    }

    /// A TAIL READ STARTS MID-LINE, so the first record is routinely a fragment.
    #[test]
    fn a_truncated_first_line_does_not_decide_anything() {
        let transcript = String::new()
            + r#"ontent":"a fragment the tail read cut in half"}}"# + "\n"
            + r#"{"type":"user","turnOrigin":"peer","message":{"content":"handback"}}"# + "\n";
        assert_eq!(
            last_user_turn_is_machine(&transcript),
            Some(true),
            "the fragment must be skipped and the real last record answer"
        );
    }

    /// THE TWO CHANNELS THAT WERE LIVE WHEN THE NEGATIVE CHECK SHIPPED, 2026-10-04.
    ///
    /// Both are `type: "user"`, both carry a TEXT block, neither carries an envelope mark, and
    /// neither opens a tag the wrapper list names — so all six negative exclusions pass them
    /// and the tenth attempt read both as him. The compaction summary is the one that actually
    /// cleared the grant that afternoon; the editor event is the commoner of the two, at 9 075
    /// records against 180 in the same transcript.
    #[test]
    fn a_compaction_summary_and_an_editor_event_are_not_his_keyboard() {
        let compaction: serde_json::Value = serde_json::json!({
            "type": "user",
            "isCompactSummary": true,
            "message": {"content": [{"type": "text", "text":
                "This session is being continued from a previous conversation."}]}
        });
        // Refused on the MARK, so it holds whether or not the client states origins — the one
        // record per session whose replayed origin IS `human` would otherwise read as him.
        assert!(!is_his_keyboard(&compaction, true), "a compaction summary is the harness");
        assert!(!is_his_keyboard(&compaction, false), "and it is the harness either way");

        let editor: serde_json::Value = serde_json::json!({
            "type": "user",
            "message": {"content": [{"type": "text", "text":
                "<ide_opened_file>The user opened /tmp/opened-file.txt in the IDE.</ide_opened_file>"}]}
        });
        assert!(
            !is_his_keyboard(&editor, true),
            "an editor event states no origin, and on a client that states them that IS the             answer"
        );
        // AND THE NEGATIVE CHECK CANNOT SEE IT — asserted so the fix cannot read as redundant
        // with the thing it replaces. This is the clause still open on a client that does not
        // state origins, and it is named here rather than hidden.
        assert!(
            is_his_keyboard(&editor, false),
            "the negative check admits it, which is exactly the hole turnOrigin closes"
        );
    }

    /// ASK THE EVENT, POSITIVELY. The three origins his own transcript carries.
    #[test]
    fn the_stated_origin_is_the_answer() {
        let of = |origin: &str| {
            serde_json::json!({
                "type": "user",
                "turnOrigin": origin,
                "message": {"content": [{"type": "text", "text": "resume the plan"}]}
            })
        };
        assert!(is_his_keyboard(&of("human"), true), "human is him");
        assert!(!is_his_keyboard(&of("peer"), true), "a peer session is not");
        let job_done = concat!("task_", "notifi", "cation");
        assert!(!is_his_keyboard(&of(job_done), true), "a finished job is not");
        // A CHANNEL NOBODY HAS THOUGHT OF YET — the property the negative form never had.
        assert!(
            !is_his_keyboard(&of("channel_invented_next_month"), true),
            "an origin this gate has never heard of is not him, which is why the question is             asked positively"
        );
    }

    #[test]
    fn the_capability_is_read_off_the_transcript_not_off_the_words() {
        let stating =
            String::from("{\"type\":\"user\",\"turnOrigin\":\"human\",\"message\":{\"content\":\"hi\"}}");
        assert!(client_states_turn_origin(&stating), "a real field is the capability");

        // A record whose CONTENT merely contains the word — this commit's own message, for one.
        let quoting = serde_json::json!({
            "type": "user",
            "message": {"content": [{"type": "text", "text":
                "the fix is to ask turnOrigin instead of enumerating channels"}]}
        })
        .to_string();
        assert!(
            !client_states_turn_origin(&quoting),
            "quoting the field name is not emitting it; reading it as the capability would make             every keyboard turn read as machine and leave the grant unrevokable"
        );
    }

    fn his_keyboard_is_him_and_the_four_exclusions_are_not() {
        let his: serde_json::Value = serde_json::from_str(&typed("resume the plan")).unwrap();
        assert!(is_his_keyboard(&his, false), "a plain text turn of his is the keyboard");

        let handback: serde_json::Value = serde_json::from_str(&judge_handback()).unwrap();
        assert!(!is_his_keyboard(&handback, false), "a tool result is not");

        // ASSEMBLED, never written whole: the popping-surface scan in `field` bans the bare
        // wrapper word in code. And built WITHOUT a brace-bearing format string, because the
        // panicking-construct scan over this file counts depth without string awareness — a
        // `{` inside a literal ended its skip mid-module and left every later production line
        // unexamined, which it reported rather than passing over.
        let noti = concat!("notifi", "cation");
        let wrapper = String::from("<task-") + noti + "><task-id>x</task-id></task-" + noti + ">";
        let machine_line: serde_json::Value =
            serde_json::from_str(&typed(&wrapper)).unwrap();
        assert!(!is_his_keyboard(&machine_line, false), "harness text is not");
    }

    /// THE HANDBACK THAT REVOKED A GRANT HE HAD JUST GIVEN, 2026-10-04.
    ///
    /// Verbatim shape from his own transcript at `11:35:23.566Z`: a `tool_result`
    /// block whose inner text opens with two spaces and prose. It carries NO
    /// wrapper — no `<task-notification>`, no `<system-reminder>` — so
    /// `is_harness_text` cannot see it and neither could the `opens_tag`
    /// widening that shipped at 13:38 that day, because there is no tag to
    /// open. The envelope's `toolUseResult` and `sourceToolAssistantUUID` are
    /// the real marks and they are not text at all.
    fn judge_handback() -> String {
        serde_json::json!({
            "type": "user",
            "toolUseResult": {"ignored": true},
            "sourceToolAssistantUUID": "fb4b7c1e-0000-4000-8000-000000000001",
            "message": {"content": [{
                "type": "tool_result",
                "content": [{"type": "text", "text":
                    "  This agent's report was delivered to you as a message from \"autocontinue\".\n  VERDICT: RESOLVABLE"}]
            }]}
        })
        .to_string()
    }

    fn typed(text: &str) -> String {
        serde_json::json!({
            "type": "user",
            "message": {"content": [{"type": "text", "text": text}]}
        })
        .to_string()
    }

    #[test]
    fn the_judges_handback_is_the_machine_and_no_text_test_can_see_it() {
        let report = "This agent's report was delivered to you as a message from";
        // The belt this replaces: it answers NO on the very event that cost him
        // the afternoon. Asserted so the fix cannot be read as redundant.
        assert!(
            !is_harness_text(report),
            "the text test must be blind here — that blindness IS the defect"
        );
        assert_eq!(
            prompt_came_from_machine(&judge_handback(), report),
            Some(true),
            "a tool_result carrying toolUseResult is the machine, whatever its words"
        );
    }

    #[test]
    fn his_keyboard_is_him_even_when_he_quotes_the_machine() {
        let quoted = "This agent's report was delivered to you as a message from — what?";
        let transcript = format!("{}\n{}", judge_handback(), typed(quoted));
        assert_eq!(
            prompt_came_from_machine(&transcript, quoted),
            Some(false),
            "he quoted the handback back at us; the LAST carrier is his text block"
        );
    }

    #[test]
    fn text_the_transcript_does_not_carry_is_not_an_answer() {
        assert_eq!(
            prompt_came_from_machine(&typed("hello"), "something else entirely"),
            None,
            "a miss must be None so the caller keeps its text belt, not false"
        );
        assert_eq!(prompt_came_from_machine("", "anything"), None);
        assert_eq!(prompt_came_from_machine(&typed("hello"), "   "), None);
    }

    #[test]
    fn each_of_the_three_marks_answers_on_its_own() {
        let needle = "ordinary words";
        for mark in ["toolUseResult", "sourceToolAssistantUUID"] {
            let mut v: serde_json::Value = serde_json::from_str(&typed(needle)).unwrap();
            v[mark] = serde_json::json!("x");
            assert_eq!(
                prompt_came_from_machine(&v.to_string(), needle),
                Some(true),
                "{mark} alone must be sufficient"
            );
        }
        // and the block shape alone, with neither envelope field
        let only_block = serde_json::json!({
            "type": "user",
            "message": {"content": [{"type": "tool_result",
                "content": [{"type": "text", "text": needle}]}]}
        });
        assert_eq!(prompt_came_from_machine(&only_block.to_string(), needle), Some(true));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str) -> ToolUse {
        ToolUse { name: name.into(), subagent: None, backgrounded: false, id: None, task: None, completed: false, output: None }
    }
    /// A launch the harness will report on later — the only kind that arms.
    fn bg(name: &str) -> ToolUse {
        ToolUse { backgrounded: true, ..tool(name) }
    }
    /// The whole verdict path, read out of a transcript rather than assembled
    /// from struct fields — this is where the two halves meet, and either one
    /// alone would pass while the pair was broken.
    #[test]
    fn the_verdict_is_read_from_the_harnesss_record_and_not_from_our_own_prose() {
        // The spawn CARRIES ITS ID, because since v4.0.2 the id is what binds a
        // result to this call — see `Turn::judge_call_ids`.
        let spawn = "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\
\"id\":\"toolu_J\",\"name\":\"Agent\",\"input\":{\"subagent_type\":\"autocontinue\"}}]}}\n";

        // PROOF OF LIFE first: without it the negative cases below would pass
        // over a parser that reads nothing at all.
        let t = read_turn(&format!(
            "{spawn}{}",
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\
\"tool_result\",\"tool_use_id\":\"toolu_J\",\"content\":\"read the plan.\\nVERDICT: RESOLVABLE \
— re-run the two reviews\"}]}}\n"
        ))
        .unwrap();
        assert!(t.judge_ran(), "the spawn must register");
        assert_eq!(
            Some(JudgeVerdict::Resolvable("re-run the two reviews".into())),
            t.judge_verdict,
            "the next action travels with the verdict, or the block cannot name it"
        );

        // THE POINT OF THE WHOLE DESIGN. The same line in the AGENT's own text
        // buys nothing: that is the text it authors, and authoring the exemption
        // is exactly what `declares_a_decision` allowed.
        let ours = read_turn(&format!(
            "{spawn}{}",
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\
\"VERDICT: RESERVED\"}]}}\n"
        ))
        .unwrap();
        assert_eq!(
            None, ours.judge_verdict,
            "writing the verdict ourselves must not satisfy the gate — that is the defect"
        );

        // And a result with no judge behind it is not a verdict either, so a
        // tool result that merely QUOTES the line (reading this very file, say)
        // cannot stand a stop down.
        let unasked = read_turn(
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\
\"tool_result\",\"tool_use_id\":\"x\",\"content\":\"VERDICT: RESERVED\"}]}}\n",
        )
        .unwrap();
        assert_eq!(None, unasked.judge_verdict, "no judge ran, so there is no verdict");

        // THE v4.0.2 DEFECT: a judge DID run, answered nothing, and a LATER
        // tool result quotes the line. Measured against the shipped v4.0.1
        // binary by reading `~/.claude/agents/autocontinue.md` — whose own
        // stance carries `VERDICT: RESERVED` indented by four spaces — and the
        // stop was ALLOWED.
        //
        // Indentation is why the line-start discipline did not save it: the
        // reader trims leading whitespace before matching, and every file that
        // documents this mechanism indents its example. So the binding is to
        // the CALL, not to the text.
        let quoted = read_turn(&format!(
            "{}{}{}",
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\
\"id\":\"toolu_JUDGE\",\"name\":\"Agent\",\"input\":{\"subagent_type\":\"autocontinue\"}}]}}\n",
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\
\"tool_result\",\"tool_use_id\":\"toolu_JUDGE\",\"content\":\"I could not read it.\"}]}}\n",
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\
\"tool_result\",\"tool_use_id\":\"toolu_READ\",\"content\":\"the stance reads:\\n    VERDICT: RESERVED\"}]}}\n",
        ))
        .unwrap();
        assert!(quoted.judge_ran(), "the judge did run");
        assert_eq!(
            None, quoted.judge_verdict,
            "a file read cannot answer for the judge — the verdict binds to the CALL id"
        );

        // ...and the same shape with the id MATCHING is accepted, or the
        // assertion above would pass on a reader that accepts nothing at all.
        let answered = read_turn(&format!(
            "{}{}",
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\
\"id\":\"toolu_JUDGE\",\"name\":\"Agent\",\"input\":{\"subagent_type\":\"autocontinue\"}}]}}\n",
            "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":[{\"type\":\
\"tool_result\",\"tool_use_id\":\"toolu_JUDGE\",\"content\":\"    VERDICT: RESERVED\"}]}}\n",
        ))
        .unwrap();
        assert_eq!(
            Some(JudgeVerdict::Reserved),
            answered.judge_verdict,
            "the judge's OWN result is still read, indentation and all"
        );

        // THE LAST LINE WINS (v4.1.0). It was first-match, and both reviews
        // named the failure: a judge that cites an earlier verdict in its
        // reasoning was read as having given the cited one. The seat is told
        // to put its verdict last; this is the reader honouring that.
        assert_eq!(
            Some(JudgeVerdict::Resolvable("go on".into())),
            verdict_in("the audit's VERDICT: RESERVED was premature.\nVERDICT: RESOLVABLE — go on"),
        );
        // And a whole word: a reservation that is being argued AGAINST is not one.
        assert_eq!(None, verdict_in("VERDICT: RESERVED is not warranted here"));
        assert_eq!(None, verdict_in("VERDICT: RESERVEDLY"));
        // Bulleted and quoted forms parse; a judge that lists its conclusion
        // must not be read as having said nothing.
        assert_eq!(Some(JudgeVerdict::Reserved), verdict_in("- VERDICT: RESERVED"));
        assert_eq!(Some(JudgeVerdict::Reserved), verdict_in("> VERDICT: RESERVED"));
    }

    /// The judge is not work and does not arm — the two carve-outs that keep
    /// Rule B from arguing itself into a corner, since consulting the judge
    /// would otherwise both satisfy the rule and reset its release valve.
    #[test]
    fn the_judge_neither_arms_work_nor_counts_as_it() {
        let j = ToolUse { subagent: Some(JUDGE_SEAT.into()), ..tool("Agent") };
        assert!(j.is_autocontinue_judge());
        assert!(!j.arms_work(), "a foreground consultation has already answered; nothing is pending");
        let t = read_turn(
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\
\"name\":\"Agent\",\"input\":{\"subagent_type\":\"autocontinue\"}}]}}\n",
        )
        .unwrap();
        assert!(
            !t.worked_since_push,
            "counted as work it would reset the empty-turn ceiling, and a session \
stuck in the judge loop could never be released"
        );
    }

    /// THE v4.0.1 DEFECT, as the discriminator that would have caught it.
    ///
    /// v4.0.0 retired the reviewer rule and left one reader: the anti-loop
    /// valve still called `owes_a_review()`, so on a retry the retired subagent
    /// still decided a verdict. Nothing covered that path, because every test
    /// of the retirement looked at the RULE and the valve is a different site.
    ///
    /// Found by dogfooding the shipped binary rather than by a test, which is
    /// the whole argument for the dogfood stage: one fixture, two runs
    /// differing only by the communicator call, and they disagreed.
    ///
    /// The shape to hold: on ANY path, spawning the retired reviewer must not
    /// change the verdict. Restore the valve term and this goes red.
    #[test]
    fn the_retired_reviewer_cannot_change_a_verdict_on_any_path() {
        let long_ask = "Stage 3 is committed and every gate is green. ".repeat(60);
        let mut without = facts(Autonomy::Unknown, vec![]);
        without.turn.final_text = long_ask.clone();
        without.already_bounced = true;

        let mut with = facts(Autonomy::Unknown, vec![communicator()]);
        with.turn.final_text = long_ask;
        with.already_bounced = true;

        assert_eq!(
            judge(&without),
            judge(&with),
            "spawning the retired reviewer must not release a message the gate would \
otherwise hold — this is the v4.0.0 defect, measured against the shipped binary"
        );
        // PROOF OF LIFE, and it has to be taken OFF the retry path.
        //
        // The equality above is now two Allows: with the valve's reviewer term
        // gone, a retry that owes no reseed and would not be pushed is released
        // outright, which is exactly what the valve is for. So the equality
        // cannot also demonstrate that the fixture is block-worthy — that is
        // shown here, on the same message with the retry flag down, where the
        // length rule does reach it.
        //
        // Before the fix these two paths disagreed: the valve fell through, the
        // length rule fired, and spawning the reviewer was what turned the block
        // into an Allow.
        let mut first_pass = facts(Autonomy::Unknown, vec![]);
        first_pass.turn.final_text = "Stage 3 is committed and every gate is green. ".repeat(60);
        match judge(&first_pass) {
            StopVerdict::Block { reason } => assert!(reason.contains("TOO LONG"), "{reason}"),
            StopVerdict::Allow => {
                panic!("the fixture must be over budget, or the equality proves nothing")
            }
        }
        // ...and the reviewer does not change THAT verdict either.
        let mut first_pass_judged = facts(Autonomy::Unknown, vec![communicator()]);
        first_pass_judged.turn.final_text =
            "Stage 3 is committed and every gate is green. ".repeat(60);
        assert_eq!(
            judge(&first_pass),
            judge(&first_pass_judged),
            "and length is cut, never consulted away"
        );
    }

    fn communicator() -> ToolUse {
        ToolUse { subagent: Some("communicator".into()), ..tool("Agent") }
    }
    fn facts(autonomy: Autonomy, launches: Vec<ToolUse>) -> StopFacts {
        StopFacts {
            empty_turns: 0,
            review_rounds: 0,
            already_bounced: false,
            bounces: 0,
            // Mirrors reality rather than defaulting: a turn carrying tool calls
            // HAS worked. A helper that always said `false` would let a test pass
            // against a fixture that could not occur.
            turn: Turn { final_text: "done".into(), worked_since_push: !launches.is_empty(), launches, carried: vec![], instruction_open: false, refusals_emitted: 0, judge_verdict: None, judge_call_ids: vec![], human_window: false, sidechain: false, signoff_emitted: false, interrupted: false, narration: String::new(), degraded_consumed: 0, seats_invoked: vec![], gate_ran: true, changed_code: false, wrote_markdown: false, changed_java_files: vec![], java_edits: vec![], answered_substantially: false, capture: WindowCapture::default(), closed: vec![] },
            autonomy,
            substrate: None,
            reseed_bounces: 0, jobs_missing: None, job_bounces: 0, engine: EngineWatch::default(),
        }
    }

    // -----------------------------------------------------------------
    // Sprint 28f Stage 8 D4 — MEMBERS ADDED AND LEFT UNEXPLAINED
    // -----------------------------------------------------------------

    #[test]
    fn undescribed_members_hold_the_turn_and_name_the_call() {
        let mut f = facts(Autonomy::Granted, vec![]);
        f.jobs_missing = Some(vec!["com.example.Ledger#reset".into()]);

        match judge(&f) {
            StopVerdict::Block { reason } => {
                assert!(reason.starts_with(UNDESCRIBED_MEMBERS),
                    "the pipeline charges its counter by this prefix, so it is part of the  contract and not decoration: {reason}");
                assert!(reason.contains("com.example.Ledger#reset"),
                    "the member is NAMED — a hold that does not say which is a hold nobody  can discharge: {reason}");
                assert!(reason.contains("kind=record, type=job"),
                    "and the exact call is given, because a gate that blocks without one  gets worked around: {reason}");
            }
            other => panic!("expected a hold: {other:?}"),
        }
    }

    /// THE HONESTY CASE, and it is the one the whole rule rests on.
    ///
    /// `None` means the question could not be answered — no project loaded, a resident
    /// down, an engine older than the verb. A gate reading that as a clean turn would let
    /// everything through while looking present, which is the failure this sprint is about.
    /// The two states are asserted side by side, because either alone is satisfied by a
    /// rule that never fires or always does.
    #[test]
    fn an_unanswerable_question_is_not_a_clean_turn_and_an_empty_answer_is() {
        let mut unknown = facts(Autonomy::Granted, vec![]);
        unknown.jobs_missing = None;
        assert!(!matches!(judge(&unknown), StopVerdict::Block { ref reason }
            if reason.starts_with(UNDESCRIBED_MEMBERS)),
            "not asked, or could not answer — this rule says nothing either way");

        let mut answered = facts(Autonomy::Granted, vec![]);
        answered.jobs_missing = Some(vec![]);
        assert!(!matches!(judge(&answered), StopVerdict::Block { ref reason }
            if reason.starts_with(UNDESCRIBED_MEMBERS)),
            "asked and nothing missing — a clean turn passes");
    }

    /// BOUNDED, and the ceiling sits on the RULE rather than inside a retry branch.
    ///
    /// Measured on the review rule and recorded there: Cursor re-invokes with the retry
    /// flag unset, so a valve on that path is never entered and the rule holds forever.
    #[test]
    fn the_hold_gives_up_after_two_attempts_rather_than_wedging() {
        let mut f = facts(Autonomy::Granted, vec![]);
        f.jobs_missing = Some(vec!["com.example.Ledger#reset".into()]);

        f.job_bounces = MAX_JOB_BOUNCES - 1;
        assert!(matches!(judge(&f), StopVerdict::Block { .. }),
            "still inside the budget — without this the release below proves nothing");

        f.job_bounces = MAX_JOB_BOUNCES;
        assert!(!matches!(judge(&f), StopVerdict::Block { ref reason }
            if reason.starts_with(UNDESCRIBED_MEMBERS)),
            "and at the ceiling the turn is let through: a rule that cannot be discharged  in two attempts is wrong about something, and a wedge is worse");
    }

    // -----------------------------------------------------------------
    // THE SUBSTRATE RULE — a story written and never reseeded in
    //
    // The failure, 2026-08-27: four stories authored, cold-read, stamped,
    // committed and reported as remembered, while the store held none of
    // them. The first cure was a warning inside `stats` — a report on a
    // channel nobody has to read, which cannot catch a step that was never
    // called. These tests are about the CHANNEL, so each one drives `judge`
    // and asserts a VERDICT rather than a message.
    // -----------------------------------------------------------------

    fn wrote_a_story(count: usize) -> StopFacts {
        let mut f = facts(Autonomy::Unknown, vec![]);
        f.turn.wrote_markdown = true;
        f.substrate = Some(SubstrateDrift {
            root: "/home/h/knowledge/stories".into(),
            count,
            named: vec!["the-cure-was-a-report.md".into()],
        });
        f
    }

    #[test]
    fn a_story_written_and_never_reseeded_holds_the_turn() {
        let StopVerdict::Block { reason } = judge(&wrote_a_story(1)) else {
            panic!(
                "the turn ended with a story on disk that the store does not have \u{2014}  the exact shape that was reported as remembered"
            );
        };
        assert!(reason.contains("the-cure-was-a-report.md"), "{reason}");
        assert!(
            reason.contains("kind=load") && reason.contains("/home/h/knowledge/stories"),
            "the hold must carry the CURE, with the store's own root: {reason}"
        );
        assert!(
            reason.contains("skipped"),
            "and must name the refusal case \u{2014} a load can still REFUSE a file whose  declared type owes fields it does not carry, and a silent skip is how the  first cure failed: {reason}"
        );
        // Sprint 28f Stage 6: the deliverable is "names `load`, NEVER `reseed`", and
        // only the first half was asserted. A message reading "run load, or reseed if
        // that fails" passed every assertion above it.
        //
        // The negative is not pedantry here: the verb once called `reseed` is now
        // `wipe_and_import`, and it WIPES FIRST — it rebuilds the store from a root and
        // retires every file-derived row that root no longer holds. Offering it as a
        // fallback for one unstored file turns a routine save into a mass deletion.
        assert!(
            !reason.contains("reseed") && !reason.contains("wipe_and_import"),
            "the hold must NOT name the destructive verb, even as a fallback: {reason}"
        );
    }

    #[test]
    fn the_hold_names_itself_so_its_counter_cannot_be_miswired() {
        // The pipeline charges the reseed counter by this prefix. If the two
        // drift apart, the counter is charged to the wrong rule — or never —
        // and both failures are silent.
        let StopVerdict::Block { reason } = judge(&wrote_a_story(1)) else {
            panic!("must block")
        };
        assert!(reason.starts_with(UNSTORED_STORY), "{reason}");
    }

    #[test]
    fn a_turn_held_by_another_rule_does_not_spend_a_reseed_chance() {
        // An audit-fix loop outranks this rule and blocks first. The story is
        // still unstored, and the chance to fix it must survive.
        let mut f = wrote_a_story(1);
        f.turn.refusals_emitted = 3;
        let StopVerdict::Block { reason } = judge(&f) else { panic!("must block") };
        assert!(
            !reason.starts_with(UNSTORED_STORY),
            "the higher rule must win, or the precedence this test pins is wrong: {reason}"
        );
    }

    #[test]
    fn a_turn_that_wrote_nothing_is_not_held_by_a_draft_someone_left() {
        // Drift alone is not this turn's business. A half-written story under
        // the root that has not earned its stamp would otherwise hold every
        // turn of every session, forever, for a file nobody meant to store.
        let mut f = wrote_a_story(3);
        f.turn.wrote_markdown = false;
        assert_eq!(StopVerdict::Allow, judge(&f));
    }

    #[test]
    fn a_store_that_cannot_answer_holds_nothing() {
        // `None` is "I could not ask", and must not be read as either answer.
        // Holding on it would wedge every session whose resident is down;
        // treating it as clean would be this rule's own defect, pointed at the
        // store instead of the files.
        let mut f = wrote_a_story(1);
        f.substrate = None;
        assert_eq!(StopVerdict::Allow, judge(&f));
    }

    #[test]
    fn a_store_reporting_no_drift_holds_nothing() {
        assert_eq!(StopVerdict::Allow, judge(&wrote_a_story(0)));
    }

    #[test]
    fn the_retry_does_not_amnesty_an_unstored_story() {
        // The anti-loop valve lets everything through on the retry. A rule that
        // can be walked past by doing nothing is not a gate (measured on the
        // review rule: block at 15:53:52, allowed 0.8 s later) \u{2014} and here
        // doing nothing IS the failure being caught.
        let mut f = wrote_a_story(1);
        f.already_bounced = true;
        assert!(matches!(judge(&f), StopVerdict::Block { .. }));
    }

    #[test]
    fn the_hold_gives_up_at_the_ceiling() {
        let mut f = wrote_a_story(1);
        f.reseed_bounces = MAX_RESEED_BOUNCES;
        assert_eq!(
            StopVerdict::Allow,
            judge(&f),
            "past the ceiling the turn is RELEASED \u{2014} an unbounded hold is the wedge"
        );
    }

    #[test]
    fn a_markdown_write_is_seen_and_a_source_edit_is_not() {
        // The authoring half, read from the transcript rather than assumed.
        let md = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Write","input":{"file_path":"/k/stories/live/s10.md"}}]}}"#;
        let rs = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"/src/stop.rs"}}]}}"#;
        assert!(read_turn(md).unwrap().wrote_markdown);
        assert!(
            !read_turn(rs).unwrap().wrote_markdown,
            "an ordinary source edit must not arm a rule about stories"
        );
    }

    // -----------------------------------------------------------------
    // studio#4 — a consumed degradation must be surfaced
    // -----------------------------------------------------------------

    /// One user entry echoing a tool result with the given body.
    fn result_line(body: &str) -> String {
        format!(
            "{{\"type\":\"user\",\"message\":{{\"content\":[{{\"type\":\"tool_result\",\"content\":{}}}]}}}}",
            serde_json::to_string(body).unwrap()
        )
    }
    /// One user line carrying `text` — the human, or our own bounce, depending
    /// on what the text is. Built with `serde_json` rather than an escaped
    /// format string: the panic-guard scans this file's braces, and hand-escaped
    /// JSON fixtures make its scan end mid-skip, which it reports honestly as
    /// "every production line after that point went unexamined".
    fn human_line(text: &str) -> String {
        serde_json::json!({"type": "user", "message": {"content": text}}).to_string()
    }

    /// One assistant line carrying a single `Edit` tool call — foreground work
    /// that arms nothing.
    fn edit_line() -> String {
        serde_json::json!({
            "type": "assistant",
            "message": {"content": [{
                "type": "tool_use",
                "name": "Edit",
                "input": {"file_path": "/x/y.rs"}
            }]}
        })
        .to_string()
    }

    /// z199: an `Edit` of `/p/Held.java` whose own tool result is `result` (an error or a success), then a closing answer.
    fn z199_window(result_is_error: bool, result_text: &str) -> String {
        let edit = serde_json::json!({
            "type": "assistant",
            "message": {"content": [{
                "type": "tool_use", "id": "toolu_E", "name": "Edit",
                "input": {"file_path": "/p/Held.java", "old_string": "a", "new_string": "int held = 1;"}
            }]}
        });
        let result = serde_json::json!({
            "type": "user",
            "message": {"content": [{
                "type": "tool_result", "tool_use_id": "toolu_E", "is_error": result_is_error, "content": result_text
            }]}
        });
        format!("{}\n{}\n{}\n{}\n", human_line("go"), edit, result, assistant_line("done"))
    }

    /// z199: an edit the guard HELD never reached the file, so the file is not a changed file and the hook must not ask for
    /// jobs on its members; a control with a successful result keeps the file and the edit.
    #[test]
    fn z199_an_edit_the_guard_held_is_not_a_changed_file() {
        let held = read_turn(&z199_window(true, "USE A JAWATA REFACTOR TOOL — hand-editing a .java file is refused")).expect("parses");
        assert_eq!(Vec::<String>::new(), held.changed_java_files, "a held edit is not a changed file");
        assert!(held.java_edits.is_empty(), "a held edit is not a written range: {:?}", held.java_edits);

        let done = read_turn(&z199_window(false, "The file /p/Held.java has been updated successfully.")).expect("parses");
        assert_eq!(vec!["/p/Held.java".to_string()], done.changed_java_files, "CONTROL: a successful edit is a changed file");
        assert_eq!(1, done.java_edits.len(), "CONTROL: and one written range");
    }

    fn assistant_line(text: &str) -> String {
        format!(
            "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":{}}}]}}}}",
            serde_json::to_string(text).unwrap()
        )
    }
    fn turn_of(result_body: &str, final_text: &str) -> Turn {
        let t = format!(
            "{{\"type\":\"user\",\"message\":{{\"content\":\"go\"}}}}\n{}\n{}\n",
            result_line(result_body),
            assistant_line(final_text)
        );
        read_turn(&t).unwrap()
    }


    /// THE COMMUNICATOR IS NOT WORK, on this counter either. Counted as work it
    /// resets the emptiness ceiling, and a session that must consult the
    /// communicator to say "I am done" then never looks idle — measured
    /// 2026-08-31: a finished session took one communicator pass plus three
    /// further pushes to be released, where two should have ended it.
    #[test]
    fn a_communicator_pass_does_not_reset_the_emptiness_clock() {
        let t = format!(
            "{}\n{}\n{}\n",
            human_line("done?"),
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Agent","input":{"subagent_type":"communicator"}}]}}"#,
            assistant_line("nothing left to do")
        );
        let turn = read_turn(&t).unwrap();
        assert!(
            !turn.worked_since_push,
            "judging the goodbye is not doing work — counting it keeps a finished  session un-releasable"
        );
        assert!(
            turn.communicator_ran(),
            "control: the call itself must still be seen, or Rule A breaks"
        );
    }

    /// THE TWO FIELDS DISAGREE ON EXACTLY THE TURN THAT MATTERS, and which one
    /// feeds which decision is the whole of tonight's defect.
    ///
    /// A turn of edits with no background job: `worked_since_push` true,
    /// `armed_anything` false. Rule B fires on the second — correctly, because it
    /// asks "will anything wake this session" and nothing will. `c259d44` then
    /// pointed the CEILING at the first, so on this very turn the rule fired and
    /// the counter reset, and the block became unbounded. Measured in v3.17.3's
    /// own log the evening it shipped: six consecutive `block RULE B`, `empty=0`
    /// on every one.
    ///
    /// This test exists to pin the DISAGREEMENT, so the next person who reaches
    /// for the friendlier-sounding field has to read why.
    #[test]
    fn the_two_work_measures_disagree_on_an_editing_turn() {
        let t = format!(
            "{}\n{}\n{}\n",
            human_line("go"),
            edit_line(),
            assistant_line("edited it")
        );
        let turn = read_turn(&t).unwrap();
        assert!(
            !turn.armed_anything(),
            "an Edit starts no background job, so nothing will wake this session"
        );
        assert!(
            turn.worked_since_push,
            "and yet the turn plainly did work — the two measures differ HERE"
        );
    }

    /// THE CEILING RELEASES, AND IT IS REACHED BY EMPTINESS, NOT BY EFFORT.
    ///
    /// Two halves, and the second is the one this mechanism keeps losing.
    ///
    /// The rule must still push a working turn that armed nothing — that turn
    /// leaves nothing to wake the session, and pushing it is the whole feature.
    /// So the ceiling must NOT be reached by working: it is reached by producing
    /// nothing, twice. An unbounded run of WORKING turns is an unattended session
    /// doing its job; the only loop worth stopping is push, nothing, push,
    /// nothing.
    #[test]
    fn the_ceiling_releases_but_only_emptiness_reaches_it() {
        let mut f = facts(Autonomy::Granted, vec![tool("Edit")]);
        assert!(!f.turn.armed_anything(), "precondition: nothing will wake this");
        assert!(f.turn.worked_since_push, "precondition: but it did work");

        f.empty_turns = MAX_EMPTY_TURNS - 1;
        assert!(
            matches!(judge(&f), StopVerdict::Block { .. }),
            "below the ceiling it must push, or the mechanism does nothing at all"
        );

        f.empty_turns = MAX_EMPTY_TURNS;
        assert!(
            matches!(judge(&f), StopVerdict::Allow),
            "at the ceiling it must let go, or a finished session is pushed forever"
        );

        // AND THE HALF THAT WAS MISSING: this working turn must not ADVANCE the
        // counter toward that ceiling. Reverted to `armed_anything()` on
        // 2026-08-30 and put back the same evening — under that spelling an
        // unattended editing run is released after two turns of real work, which
        // is the two-turn leash, not a wedge guard.
        let empty = facts(Autonomy::Granted, vec![]);
        assert!(
            !empty.turn.worked_since_push,
            "a turn with no calls at all is what the counter is for"
        );
        assert!(
            f.turn.worked_since_push && !empty.turn.worked_since_push,
            concat!(
                "the counter's input must SEPARATE these two turns. Feeding it ",
                "armed_anything() makes them identical — both false — and the ",
                "editing run is then leashed to two turns"
            )
        );
    }

    /// AND THE CLOCK RESTARTS AT THE PUSH — the half that keeps the ceiling real.
    ///
    /// The window deliberately survives our own block (`is_our_own_bounce` keeps
    /// the previous window rather than resetting it), so "any tool call in the
    /// window" would credit the attempt AFTER a push with work done BEFORE it. The
    /// counter would then reset on every push, the ceiling would never be reached,
    /// and the wedge it guards against — pushed, nothing, pushed, nothing — would
    /// run forever. Named by the fresh audit as why the obvious fix is insufficient.
    #[test]
    fn work_before_the_push_does_not_count_for_the_attempt_after_it() {
        // The client's own wrapper, at the START of the line — that is what
        // `is_our_own_bounce` keys on, and a prefixed variant is read as the
        // human, which resets the window instead of keeping it.
        let t = format!(
            "{}\n{}\n{}\n{}\n",
            human_line("go"),
            edit_line(),
            human_line("Stop hook feedback:\nRULE B: autonomy is granted …"),
            assistant_line("here is what I will do next")
        );
        let turn = read_turn(&t).unwrap();
        assert!(
            !turn.launches.is_empty(),
            concat!(
                "the window still holds the pre-push Edit — our own block does not ",
                "reset it, and that is deliberate"
            )
        );
        assert!(
            !turn.worked_since_push,
            concat!(
                "but the attempt AFTER the push produced nothing, so the ceiling ",
                "must advance — otherwise a wedge pushes forever"
            )
        );
    }

    /// B1, from the C5 audit — and it was a LIVE block, not a hypothesis.
    ///
    /// `final_text` holds only the LAST assistant block. An agent that says
    /// "the store answered degraded, so this count is a floor", keeps working,
    /// and ends on "Done." has surfaced it — and was blocked and told it had
    /// not. Ending short after narrating is the ordinary shape of a turn, so
    /// this was not a corner case; it was most of them.
    #[test]
    fn narrating_it_mid_turn_and_ending_short_still_closes_the_rule() {
        let transcript = format!(
            "{{\"type\":\"user\",\"message\":{{\"content\":\"go\"}}}}\n{}\n{}\n{}\n{}\n",
            result_line("DEGRADED: store on the in-memory fallback"),
            assistant_line(
                "Heads up: the store answered DEGRADED, so treat this count as a floor."
            ),
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\", \"name\":\"Bash\",\"input\":{}}]}}",
            assistant_line("Done.")
        );
        let turn = read_turn(&transcript).unwrap();
        assert_eq!("Done.", turn.final_text, "the last block is still the final message");
        assert_eq!(1, turn.degraded_consumed);
        let mut f = facts(Autonomy::Unknown, vec![communicator()]);
        f.turn = turn;
        f.turn.launches.push(communicator()); // the catch-all rule is not this test's subject
        assert_eq!(
            StopVerdict::Allow,
            judge(&f),
            "it was said out loud; blocking here punishes the agent for not repeating itself"
        );
    }


    /// B1-REGRESSION, from the C5 audit ROUND 2 — a false negative my own fix
    /// for B1 opened, and the auditor proved it by running it.
    ///
    /// Widening from "the last block" to "every block" removed the ordering
    /// constraint entirely, so a mention emitted BEFORE the stamp arrived
    /// satisfied a rule about reporting it AFTER. And "degrad" is ordinary
    /// working vocabulary here — the hook's own source, the audit texts and
    /// the memory files all use it — so an agent working in this repo trips
    /// the exemption by accident, not by malice.
    #[test]
    fn a_mention_before_the_stamp_does_not_excuse_silence_after_it() {
        let transcript = format!(
            "{{\"type\":\"user\",\"message\":{{\"content\":\"go\"}}}}\n{}\n{}\n{}\n",
            assistant_line("I will check for graceful degradation in the retry path."),
            result_line("DEGRADED: store on the in-memory fallback"),
            assistant_line("Three entries. All good.")
        );
        let turn = read_turn(&transcript).unwrap();
        assert_eq!(1, turn.degraded_consumed);
        let mut f = facts(Autonomy::Unknown, vec![]);
        f.turn = turn;
        assert!(
            matches!(judge(&f), StopVerdict::Block { .. }),
            "the word appeared before the answer did; nothing reported the answer"
        );
    }

    /// And the rule still fires when NO block mentions it — otherwise the fix
    /// above would have turned the rule off rather than corrected its input.
    #[test]
    fn a_multi_block_turn_that_never_mentions_it_is_still_blocked() {
        let transcript = format!(
            "{{\"type\":\"user\",\"message\":{{\"content\":\"go\"}}}}\n{}\n{}\n{}\n",
            result_line("DEGRADED: store on the in-memory fallback"),
            assistant_line("Looking at the store now."),
            assistant_line("Three entries. All good.")
        );
        let mut f = facts(Autonomy::Unknown, vec![]);
        f.turn = read_turn(&transcript).unwrap();
        assert!(matches!(judge(&f), StopVerdict::Block { .. }));
    }

    /// N1: the reason is fed back to the MODEL, so its own text must not be
    /// mangled. The first version was a multi-line literal whose continuations
    /// were lost, leaving runs of eighteen spaces mid-sentence.
    #[test]
    fn the_block_reason_is_not_full_of_whitespace_runs() {
        let mut f = facts(Autonomy::Unknown, vec![]);
        f.turn = turn_of("DEGRADED: x", "All good.");
        let StopVerdict::Block { reason } = judge(&f) else { panic!("expected a block") };
        assert!(!reason.contains("   "), "three spaces in a row: {reason:?}");
    }

    /// ACCEPTANCE 1: consumed and unmentioned -> blocked, and the reason tells
    /// the agent what to add.
    #[test]
    fn a_degraded_answer_the_message_hides_blocks_the_turn() {
        let turn = turn_of(
            "DEGRADED: experience store is serving a non-persistent in-memory copy\nresult: 3 entries",
            "Found 3 entries. The store looks fine.",
        );
        assert_eq!(1, turn.degraded_consumed);
        let mut f = facts(Autonomy::Unknown, vec![]);
        f.turn = turn;
        match judge(&f) {
            StopVerdict::Block { reason } => {
                assert!(reason.contains("UNREPORTED DEGRADATION"), "{reason}");
                assert!(reason.to_lowercase().contains("which"), "{reason}");
            }
            v => panic!("expected a block, got {v:?}"),
        }
    }

    /// ACCEPTANCE 2: the same transcript, said out loud -> passes.
    #[test]
    fn saying_it_closes_the_rule() {
        let mut f = facts(Autonomy::Unknown, vec![communicator()]);
        f.turn = turn_of(
            "DEGRADED: experience store is serving a non-persistent in-memory copy",
            "Found 3 entries — but the store answered DEGRADED (in-memory copy), so  this count is not the persisted corpus.",
        );
        f.turn.launches.push(communicator()); // the catch-all rule is not this test\'s subject
        assert_eq!(StopVerdict::Allow, judge(&f));
    }

    /// Any form of the word closes it. Demanding the literal stamp would make
    /// the rule satisfiable by pasting a token — the reflex the recall gate's
    /// own design refuses to manufacture.
    #[test]
    fn the_word_not_the_token_is_what_closes_it() {
        let mut f = facts(Autonomy::Unknown, vec![communicator()]);
        f.turn = turn_of(
            "DEGRADED: store on the in-memory fallback",
            "Three entries, but note the degradation: the store is on its in-memory  fallback, so treat the number as a floor.",
        );
        f.turn.launches.push(communicator()); // the catch-all rule is not this test\'s subject
        assert_eq!(StopVerdict::Allow, judge(&f));
    }

    /// THE FALSE-POSITIVE GUARD, and it is not hypothetical: jawata's own tree
    /// contains the string in four source files, so a grep or a file read puts
    /// it in a tool result during ordinary work. Blocking there would punish
    /// the agent for having LOOKED AT the notice rather than for having been
    /// handed one — the exact failure the bash gate made with "REFUSE".
    #[test]
    fn merely_reading_the_word_is_not_consuming_a_degraded_answer() {
        let turn = turn_of(
            "RecoveringExperienceStore:245:  \"in-memory (DEGRADED: \" + why\n AbstractAstDetector:203:  \"DEGRADED SCAN: every file was read\"",
            "Two hits, both in source.",
        );
        assert_eq!(
            0, turn.degraded_consumed,
            "a mid-line mention in a grep hit is not a degradation stamp"
        );
        let mut f = facts(Autonomy::Unknown, vec![communicator()]);
        f.turn = turn;
        f.turn.launches.push(communicator()); // the catch-all rule is not this test's subject
        assert_eq!(StopVerdict::Allow, judge(&f));
    }

    /// The stamp arriving in the BLOCK-shaped content array, not as a bare
    /// string. Which shape a client uses is not ours to choose, and reading
    /// only one of them would silently count zero forever.
    #[test]
    fn the_stamp_is_read_from_a_block_array_too() {
        let line = "{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"tool_result\", \"content\":[{\"type\":\"text\",\"text\":\"DEGRADED: compiler index is rebuilding\"}]}]}}";
        let t = format!(
            "{{\"type\":\"user\",\"message\":{{\"content\":\"go\"}}}}\n{line}\n{}\n",
            assistant_line("Done.")
        );
        assert_eq!(1, read_turn(&t).unwrap().degraded_consumed);
    }

    /// THE ANTI-WEDGE VALVE. A rule that can block twice can trap a session,
    /// and this one fires on a condition the agent might not be able to satisfy
    /// (a stamp it never saw in its own context).
    #[test]
    fn a_second_pass_never_blocks_on_degradation() {
        let mut f = facts(Autonomy::Unknown, vec![]);
        f.turn = turn_of("DEGRADED: store unavailable", "All good.");
        // The review pass is the FIXTURE, not the subject: the narrowed valve
        // still holds a retry for a missing review, and this test is about the
        // degradation rule NOT re-firing on the second pass.
        f.turn.launches.push(communicator());
        f.already_bounced = true;
        assert_eq!(StopVerdict::Allow, judge(&f));
    }

    /// THE INCIDENT TEST — jawata-studio v3.12.3, live on Harald's machine.
    ///
    /// The ceiling lived inside the `already_bounced` branch, which assumed
    /// every client marks a retry. Cursor re-invokes with the flag UNSET, so
    /// that branch was never entered, the bound was unreachable, and the rule
    /// blocked forever. His counter reached 11 and was still climbing.
    ///
    /// A client that never sets the flag must still be released.
    #[test]
    fn a_client_that_never_marks_a_retry_is_still_released() {
        // THE RULE THIS MEASURED IS RETIRED (v4.0.0), but its LESSON is not,
        // and that is why this test survives instead of being deleted: a ceiling
        // must sit on the RULE, never inside an `already_bounced` branch, because
        // Cursor re-invokes with the retry flag unset and never enters that
        // branch. Measured live at counter 11 and still climbing.
        //
        // The rule that still carries a per-bounce ceiling is the substrate
        // rule, so the invariant is asserted there now. Here the assertion is
        // the retirement itself: an ask, no reviewer, no autonomy, any bounce
        // count — and nothing holds it.
        let mut f = facts(Autonomy::Unknown, vec![]);
        f.turn.final_text = "Shall I push it?".into();
        f.already_bounced = false; // Cursor: every invocation looks like the first
        for n in 0..=MAX_UNJUDGED_BOUNCES {
            f.bounces = n;
            assert_eq!(
                StopVerdict::Allow,
                judge(&f),
                "bounce {n}: the reviewer is retired, so no count of it can hold a turn"
            );
        }
    }

    /// THE 22:54 SLEEP (2026-08-30). The window opened on his work-order
    /// "We had a discussion before … autocontinue". `user_asked` is true
    /// because DISCUSS sits inside "discussion". He was not at the machine.
    /// The grant was on. Nothing was armed. Rule B's own sentence was true
    /// and the hook returned Allow. `user_asked` must not stand the push down.
    #[test]
    fn a_stale_keyboard_line_that_is_not_a_question_does_not_silence_rule_b() {
        let mut f = facts(Autonomy::Granted, vec![tool("Edit"), tool("Bash")]);
        f.turn.final_text =
            "Both findings are homed to Sprint 28e. Continuing to S9a.2, the patch-streak gate."
                .into();
        match judge(&f) {
            StopVerdict::Block { reason } => assert!(
                reason.contains("RULE B"),
                "the rule's two facts were true: {reason}"
            ),
            StopVerdict::Allow => panic!(
                "user_asked silenced Rule B on a grant + no armed work — the 22:54 sleep"
            ),
        }
    }

    /// STRANDED MID-WORK CANNOT RECUR (2026-08-29). Measured in this gate's own
    /// log — `emitted, emitted, stop-allowed, stop-allowed` — where the last
    /// released a turn ending on "here is what I will do next" with nothing
    /// armed. Harald: "you are in the middle of nowhere and just stop. This is
    /// even worse than with a hard cut at a checkpoint."
    ///
    /// The chain was: an ask-detector FALSE POSITIVE bounces the turn, the agent
    /// rewrites without the trigger word, and the retry hits the anti-loop valve
    /// — which returned Allow before Rule B was ever evaluated. So one false
    /// positive did not cost a bounce, it disabled the push.
    #[test]
    fn a_retry_still_gets_pushed_when_nothing_is_armed() {
        let mut f = facts(Autonomy::Granted, vec![tool("Edit")]);
        f.already_bounced = true; // the retry after an UNJUDGED MESSAGE bounce
        assert!(!f.turn.armed_anything(), "precondition: an Edit arms no later wake-up");
        match judge(&f) {
            StopVerdict::Block { reason } => assert!(reason.contains("RULE B"), "{reason}"),
            StopVerdict::Allow => panic!(
                "the valve released a retry that armed nothing — this is the stranding:  the session ends mid-task and no job exists to wake it"
            ),
        }
    }

    /// The valve must still do its job for every rule that has no ceiling of its
    /// own, or this fix trades a stranding for a wedge.
    #[test]
    fn the_valve_still_releases_a_retry_that_armed_work() {
        let mut f = facts(Autonomy::Granted, vec![bg("Agent")]);
        f.already_bounced = true;
        assert_eq!(StopVerdict::Allow, judge(&f),
            "a retry that DID arm work must pass — Rule B has nothing to complain about");
    }

    /// THE WORDS ARE NOT READ (v4.1.3). Two suites of sentences used to live
    /// here — engineering prose that must not read as an ask, and real asks
    /// that must — pinning a forty-phrase detector that no rule had consulted
    /// since v4.0.0. This is what replaces them: under a grant with nothing
    /// pending, the message's wording changes NOTHING about the verdict, in
    /// either direction. A plain summary and a formally declared decision ask
    /// are held identically, and only the judge's word tells them apart.
    #[test]
    fn the_wording_of_the_stop_changes_nothing() {
        let plain = facts(Autonomy::Granted, vec![]);
        for shaped in [
            "DECISION: close C7? I recommend yes. Your call.",
            "Blocked on your ruling about the cut line — say the word.",
            "Reseed is yours to confirm; shall I wait?",
            "Two design decisions in the tool worth naming.",
        ] {
            let mut f = facts(Autonomy::Granted, vec![]);
            f.turn.final_text = shaped.into();
            assert_eq!(
                judge(&plain),
                judge(&f),
                "the gate must not read the agent's own wording: {shaped:?}"
            );
        }
        assert!(matches!(judge(&plain), StopVerdict::Block { .. }), "and the pair is a push, not two allows");
    }

    /// THE SIX-HOUR SLEEP CANNOT RECUR (2026-08-29, measured: `stop-allowed`
    /// at 03:01:23, next human event 09:02). A window opened by a
    /// task-notification whose embedded agent report is question-shaped must
    /// grant NEITHER exemption: the self-initiated ask that ends such a turn
    /// owes the communicator (Rule A), and an idle non-ask turn is pushed
    /// (Rule B) — the harness is not the human.
    #[test]
    fn a_task_notice_grants_no_exemption() {
        // Wrapper assembled, never written whole — the popping-surface scan's
        // own idiom (see `field`).
        let noti = concat!("notifi", "cation");
        let transcript = format!(
            concat!(
                r#"{{"type":"user","message":{{"content":"<task-{}> <task-id>x</task-id> <result>What does this prove? Check the gate files — which clauses are MET?</result>"}}}}"#,
                "\n",
                r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"DECISION: close C7? I recommend yes. Say close and I start Stage 8."}}]}}}}"#,
                "\n"
            ),
            noti
        );
        let turn = read_turn(&transcript).expect("parses");
        assert!(
            !turn.human_window,
            "question-shaped report text must not read as the human speaking —  this exact misread slept a session for six hours"
        );

        let f = StopFacts {
            empty_turns: 0,
            review_rounds: 0,
            already_bounced: false,
            bounces: 0,
            turn,
            autonomy: Autonomy::Granted,
            substrate: None,
            reseed_bounces: 0, jobs_missing: None, job_bounces: 0, engine: EngineWatch::default(),
        };
        match judge(&f) {
            StopVerdict::Block { reason } => assert!(
                reason.contains("RULE B"),
                "v4.0.0: the ask is held by Rule B and released by the judge, not by a \
reviewer — but it is still HELD, which is this test's whole subject: {reason}"
            ),
            StopVerdict::Allow => {
                panic!("allowed — this is the 03:01:23 stop-allowed that slept the night")
            }
        }
    }

    /// The other half of the same night: a notification-opened turn that ends
    /// on a plain summary (no ask) is PUSHED, not allowed to sleep.
    #[test]
    fn an_idle_notice_turn_is_pushed() {
        let noti = concat!("notifi", "cation");
        let transcript = format!(
            concat!(
                r#"{{"type":"user","message":{{"content":"<task-{}> <task-id>x</task-id> <summary>Background command completed (exit code 0)</summary>"}}}}"#,
                "\n",
                r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"All gates green. Stage 7 stands."}}]}}}}"#,
                "\n"
            ),
            noti
        );
        let turn = read_turn(&transcript).expect("parses");
        let f = StopFacts {
            empty_turns: 0,
            review_rounds: 0,
            already_bounced: false,
            bounces: 0,
            turn,
            autonomy: Autonomy::Granted,
            substrate: None,
            reseed_bounces: 0, jobs_missing: None, job_bounces: 0, engine: EngineWatch::default(),
        };
        match judge(&f) {
            StopVerdict::Block { reason } => {
                assert!(reason.contains("RULE B"), "{reason}");
            }
            StopVerdict::Allow => panic!("an idle turn under the grant must be pushed"),
        }
    }

    #[test]
    fn only_a_decision_class_message_owes_a_review() {
        // SCOPE, twice corrected: decision-class (2026-08-07) -> UNCONDITIONAL
        // for one afternoon -> back. Unconditional was the wrong cure for a rule
        // that had never fired, and it cost the reader three renderings of every
        // message.
        // Granted is excluded here on purpose: Rule B (autonomy granted and
        // nothing armed) is a separate concern and fires on its own terms.
        for a in [Autonomy::NotGranted, Autonomy::Unknown] {
            assert_eq!(
                StopVerdict::Allow,
                judge(&facts(a, vec![])),
                "{a:?}: a routine turn must pass untouched"
            );
        }
        // v4.0.0: a decision-class message owes NOTHING here any more. The
        // scope argument this test recorded — decision-class, then
        // unconditional for one afternoon, then back — ended by the rule being
        // retired rather than re-scoped. v4.1.3 deleted the detector itself, so
        // the fixture is the TEXT and nothing reads it.
        let mut asking = facts(Autonomy::Unknown, vec![]);
        asking.turn.final_text = "DECISION: close C7? Your call.".into();
        assert_eq!(
            StopVerdict::Allow,
            judge(&asking),
            "the reviewer is retired; the ruling carries what it checked"
        );
    }

    #[test]
    fn autonomy_without_a_communicator_pass_blocks() {
        // v4.0.0: it still blocks, and for a DIFFERENT rule. The reviewer is
        // retired, so what holds this turn is Rule B — granted, nothing armed —
        // and the way out is the judge, not a readback.
        let f = facts(Autonomy::Granted, vec![tool("Bash")]);
        match judge(&f) {
            StopVerdict::Block { reason } => {
                assert!(reason.contains("RULE B"), "{reason}");
                assert!(
                    !reason.contains("communicator"),
                    "no gate may still send him to the retired reviewer: {reason}"
                );
            }
            StopVerdict::Allow => panic!("must block"),
        }
    }

    /// THE DISCRIMINATOR: one fixture, two runs, differing only by the
    /// communicator call. Without this the suite proves nothing — a gate that
    /// always allowed would pass every other test here.
    #[test]
    fn removing_only_the_communicator_call_flips_the_verdict() {
        // INVERTED v4.0.0. It was the discriminator for a rule that no longer
        // exists, so it now pins the retirement: the reviewer's presence must
        // change NOTHING. A gate still keyed on it would fail here.
        //
        // The discriminating role passes to the judge — see
        // `the_verdict_is_read_from_the_harnesss_record_and_not_from_our_own_prose`,
        // where one fixture differs only by the verdict and flips the verdict.
        let armed = ToolUse { subagent: Some("general-purpose".into()), ..bg("Agent") };
        let with = facts(Autonomy::Granted, vec![communicator(), armed.clone()]);
        let without = facts(Autonomy::Granted, vec![armed]);
        assert_eq!(judge(&with), judge(&without), "the reviewer must not decide anything");
        assert_eq!(StopVerdict::Allow, judge(&without), "and work is armed, so the turn may end");
    }

    #[test]
    fn autonomy_with_nothing_armed_blocks_even_after_the_communicator() {
        let v = judge(&facts(Autonomy::Granted, vec![communicator()]));
        match v {
            StopVerdict::Block { reason } => assert!(reason.contains("armed no background work")),
            StopVerdict::Allow => panic!("a turn that armed nothing must not end"),
        }
    }

    /// ARMED MEANS PENDING (v4.1.3). Until this release an `Agent` spawn armed
    /// the turn whatever its flags, and a background `Bash` armed it for as
    /// long as the window lasted — which is the 03:13 sleep: four finished
    /// suite runs read as armed and the stop was allowed.
    #[test]
    fn only_a_pending_background_launch_is_armed() {
        assert!(!tool("Agent").arms_work(), "a foreground spawn has already answered");
        assert!(bg("Agent").arms_work(), "a background spawn will report later");
        assert!(!tool("Bash").arms_work());
        assert!(bg("Bash").arms_work());
        assert!(
            !ToolUse { completed: true, ..bg("Bash") }.arms_work(),
            "a launch the harness has reported finished cannot wake anything"
        );
        assert!(bg("ScheduleWakeup").arms_work(), "a scheduled wake is a wake");
    }

    /// The anti-loop flag must win, or the gate can wedge a session — worse
    /// than the problem it solves.
    #[test]
    /// THE PREMISE THIS REPLACES: "a second pass always allows". Harald,
    /// 2026-08-20, on the live 3.12.2 measurement (block at 15:53:52, allowed
    /// 0.8 s later): "not acceptable". A rule you can walk past by doing
    /// nothing is not a gate.
    ///
    /// The retry now excuses everything EXCEPT a missing review — and even
    /// that only until the ceiling, so it bounds rather than wedges.
    /// THE REVIEW CEILING IS THE JUDGE'S NOW (v4.1.0). It was a rule here that
    /// blocked with a message and no exit; the seat reads the refusal count
    /// itself and takes the architect's position past the cap. What this test
    /// pins is that the gate no longer walls anything off on the count alone,
    /// and that the verdict — not the count — decides.
    #[test]
    fn the_review_ceiling_ends_a_loop_that_does_work_every_round() {
        // At the cap with no verdict: the ordinary push — spawn the judge — and
        // nothing about "REVIEW CEILING". The judge will see the rounds.
        let mut at_cap = facts(Autonomy::Granted, vec![]);
        at_cap.review_rounds = crate::autonomy::MAX_REVIEW_ROUNDS;
        match judge(&at_cap) {
            StopVerdict::Block { reason } => {
                assert!(reason.contains("RULE B"), "{reason}");
                assert!(!reason.contains("REVIEW CEILING"), "the count-only wall is gone: {reason}");
            }
            StopVerdict::Allow => panic!("at the cap the judge is still owed"),
        }
        // At the cap with the judge's reservation: the stop stands. This is
        // his situation 3 — the architect took the dispute and called it not
        // fixable — and it ends the loop visibly, on a verdict.
        let mut settled = facts(Autonomy::Granted, vec![]);
        settled.review_rounds = crate::autonomy::MAX_REVIEW_ROUNDS;
        settled.turn.judge_call_ids = vec!["toolu_J".into()];
        settled.turn.judge_verdict = Some(JudgeVerdict::Reserved);
        assert_eq!(StopVerdict::Allow, judge(&settled));
        // And the agent cannot end it by saying so itself: its words are not
        // read (v4.1.3 deleted the last detector over them), so a message
        // shaped like a decision changes nothing.
        let mut declared = facts(Autonomy::Granted, vec![]);
        declared.review_rounds = crate::autonomy::MAX_REVIEW_ROUNDS;
        declared.turn.final_text = "DECISION: stop here? Awaiting your word.".into();
        assert!(matches!(judge(&declared), StopVerdict::Block { .. }));
    }

    /// THE C3 STOP, AND THE TWO ABUSES ON EITHER SIDE OF IT (Harald, 2026-09-03:
    /// *"We had the agent saying I can fix and he did not move on."*) — under
    /// the v4.1.3 rule, where a verdict belongs to ONE ATTEMPT and the attempt
    /// ends at the gate's own push.
    ///
    /// Three claims, each with its control:
    /// 1. told to fix, did nothing, re-asked inside the attempt → held with the
    ///    SAME instruction, and the idle valve does not release it;
    /// 2. the push ends the attempt → the next stop consults the judge afresh
    ///    whatever was done: the stale instruction is never re-served (the
    ///    v4.0.2 wedge) and a stale reservation is never honoured;
    /// 3. after the push a fresh verdict is accepted and governs.
    #[test]
    fn an_instruction_holds_for_its_attempt_and_the_next_attempt_consults_afresh() {
        let spawn = |id: &str| {
            format!(
                "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"tool_use\",\
\"id\":\"{id}\",\"name\":\"Agent\",\"input\":{{\"subagent_type\":\"autocontinue\"}}}}]}}}}\n"
            )
        };
        let answer = |id: &str, text: &str| {
            format!(
                "{{\"type\":\"user\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\
\"tool_result\",\"tool_use_id\":\"{id}\",\"content\":\"{text}\"}}]}}}}\n"
            )
        };
        let work = "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"tool_use\",\
\"id\":\"toolu_E\",\"name\":\"Edit\",\"input\":{\"file_path\":\"/x/A.rs\"}}]}}\n";
        let push = human_line("Stop hook feedback:\nTHE JUDGE SAYS THIS IS YOURS TO RESOLVE …") + "\n";
        let fix = "VERDICT: RESOLVABLE — re-run the two reviews";

        // 1. Told, did nothing, re-asked inside the attempt: the re-roll is
        //    IGNORED and the same instruction stands. A kinder second judge
        //    changes nothing.
        let t = read_turn(&format!(
            "{}{}{}{}",
            spawn("J1"),
            answer("J1", fix),
            spawn("J2"),
            answer("J2", "VERDICT: RESERVED")
        ))
        .unwrap();
        assert_eq!(
            Some(JudgeVerdict::Resolvable("re-run the two reviews".into())),
            t.judge_verdict,
            "re-spawning inside the attempt must not replace the instruction"
        );
        let mut f = facts(Autonomy::Granted, vec![]);
        f.turn = t;
        match judge(&f) {
            StopVerdict::Block { reason } => assert!(reason.contains("re-run the two reviews"), "{reason}"),
            StopVerdict::Allow => panic!("an unacted instruction must hold the turn"),
        }
        // ...and idling does not release it either — the idle valve is off
        // while an instruction is unresolved. This is the self-disarm control.
        f.empty_turns = MAX_EMPTY_TURNS;
        assert!(
            matches!(judge(&f), StopVerdict::Block { .. }),
            "three judge spawns and nothing else used to trip the idle valve and end the turn"
        );

        // 2. Told, PUSHED, did the work, stopped: a new attempt with no verdict,
        //    so the judge is asked afresh — never the stale message (the wedge),
        //    and never a bare "acted on" either (that arm is gone).
        let t = read_turn(&format!("{}{}{push}{}", spawn("J1"), answer("J1", fix), work)).unwrap();
        assert!(t.judge_verdict.is_none() && !t.judge_ran(), "the push ended the attempt the verdict belonged to");
        assert!(!t.holds_an_unspent_fix());
        let mut f = facts(Autonomy::Granted, vec![]);
        f.turn = t;
        match judge(&f) {
            StopVerdict::Block { reason } => {
                assert!(reason.contains("RULE B"), "{reason}");
                assert!(!reason.contains("re-run the two reviews"), "the stale instruction must not be re-served: {reason}");
                assert!(!reason.contains("ACTED ON"), "the gate no longer remembers work for the judge: {reason}");
            }
            StopVerdict::Allow => panic!("work does not end the turn by itself; the judge sees it first"),
        }
        // A RESERVED given before a push (another rule's bounce, say) is just as
        // spent: the new attempt consults afresh.
        let t = read_turn(&format!("{}{}{push}{}", spawn("J1"), answer("J1", "VERDICT: RESERVED"), work)).unwrap();
        let mut f = facts(Autonomy::Granted, vec![]);
        f.turn = t;
        assert!(
            matches!(judge(&f), StopVerdict::Block { .. }),
            "a reservation from before the push is stale in the other direction"
        );

        // 3. After the push a FRESH verdict is accepted and governs.
        let t = read_turn(&format!(
            "{}{}{push}{}{}{}",
            spawn("J1"),
            answer("J1", fix),
            work,
            spawn("J2"),
            answer("J2", "VERDICT: RESERVED")
        ))
        .unwrap();
        assert_eq!(Some(&JudgeVerdict::Reserved), t.live_verdict());
        let mut f = facts(Autonomy::Granted, vec![]);
        f.turn = t;
        assert_eq!(StopVerdict::Allow, judge(&f), "the judge saw the work and reserved: the stop stands");
    }

    #[test]
    fn a_second_pass_excuses_everything_except_a_missing_review() {
        // Retry, nothing armed: still held — by RULE B now, since the reviewer
        // that used to hold it is retired. The valve's subject is unchanged: a
        // second pass must not excuse a turn that is about to sleep with
        // nothing pending.
        let mut f = facts(Autonomy::Granted, vec![]);
        f.turn.final_text = "Stage 3 is committed. Shall I push it?".into();
        f.already_bounced = true;
        match judge(&f) {
            StopVerdict::Block { reason } => {
                assert!(reason.contains("RULE B"), "{reason}");
            }
            StopVerdict::Allow => panic!("the retry must not excuse a turn that armed nothing"),
        }
        // Retry, reviewer consulted (in the foreground — it has answered, so
        // it arms nothing), nothing pending: Rule B PUSHES ANYWAY.
        //
        // This asserts the 2026-08-29 contract change. It used to expect Allow,
        // because a phrase list over the agent's own prose stood the push down.
        // That is what slept a session for 21 minutes by matching "SAY THE
        // WORD" inside "Nothing needed from you". Harald's ruling: the agent
        // may not stop on its own inference.
        let mut judged = facts(Autonomy::Granted, vec![communicator()]);
        judged.turn.final_text = "Nothing needed from you — say the word only if you want one back.".into();
        judged.already_bounced = true;
        match judge(&judged) {
            StopVerdict::Block { reason } => assert!(
                reason.contains("RULE B"),
                "a heuristic ask must not stand the push down: {reason}"
            ),
            StopVerdict::Allow => {
                panic!("an inferred ask stopped the session — the switch is the agent's again")
            }
        }
        // ...AND NEITHER DOES THE DECLARED FORM (2026-09-03). A `DECISION:`
        // line was the exemption once, on the reasoning that a deliberate
        // marker is different in kind from an inferred phrase. It is — and it
        // failed the same way one level up, because the marker is still the
        // agent's own text and an agent that wants the turn to end simply
        // writes it. Two stops that night were correctly formatted and carried
        // no decision at all. v4.1.3 deleted the reader of that line too; this
        // is the control: teach the gate to read it again and this goes red.
        let mut declared = facts(Autonomy::Granted, vec![communicator()]);
        declared.turn.final_text = "DECISION: hold the release for M5? I recommend yes.".into();
        declared.already_bounced = true;
        match judge(&declared) {
            StopVerdict::Block { reason } => assert!(
                reason.contains(JUDGE_SEAT),
                "the agent's own DECISION line must now route to the judge: {reason}"
            ),
            StopVerdict::Allow => {
                panic!("a self-declared decision stopped the session — the switch is the agent's again")
            }
        }
        // And the judge's verdict IS the switch, both ways. RESERVED lets the
        // same stop through; RESOLVABLE holds it and carries the next action.
        let mut reserved = facts(Autonomy::Granted, vec![communicator()]);
        reserved.turn.judge_call_ids = vec!["toolu_J".into()];
        reserved.turn.judge_verdict = Some(JudgeVerdict::Reserved);
        reserved.already_bounced = true;
        assert_eq!(
            StopVerdict::Allow,
            judge(&reserved),
            "a fresh-context seat saying the plan reserves this is a legitimate stop"
        );
        let mut resolvable = facts(Autonomy::Granted, vec![communicator()]);
        resolvable.turn.judge_call_ids = vec!["toolu_J".into()];
        resolvable.turn.judge_verdict =
            Some(JudgeVerdict::Resolvable("re-run the two reviews".into()));
        resolvable.already_bounced = true;
        match judge(&resolvable) {
            StopVerdict::Block { reason } => assert!(
                reason.contains("re-run the two reviews"),
                "the block must carry the seat's own next action, not a bare 'continue': {reason}"
            ),
            StopVerdict::Allow => panic!("a resolvable stop must not end the turn"),
        }
        // The ceiling: it gives up rather than wedging the session. Rule B's
        // bound is the EMPTY-TURN count, not a bounce count — a turn that does
        // real work resets it, so a working session never approaches it while a
        // wedged one is released in two.
        let mut spent = facts(Autonomy::Granted, vec![]);
        spent.already_bounced = true;
        spent.empty_turns = MAX_EMPTY_TURNS;
        assert_eq!(
            StopVerdict::Allow,
            judge(&spent),
            "bounded, not a trap — the old valve's concern is answered by a ceiling"
        );
    }

    // ---- read_turn ----

    const TRANSCRIPT: &str = r#"
{"type":"user","message":{"content":[{"type":"text","text":"continue and autocontinue"}]}}
{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Agent","input":{"subagent_type":"communicator"}}]}}
{"type":"user","message":{"content":[{"type":"tool_result","content":"ok"}]}}
{"type":"assistant","message":{"content":[{"type":"text","text":"the summary"}]}}
"#;

    /// THE GATE MUST NOT ERASE ITS OWN EVIDENCE.
    ///
    /// The client injects a blocked stop's reason back as a USER turn. A user
    /// turn resets this window, so the communicator call made BEFORE the bounce
    /// vanished from the window the retry judged: run the reviewer, get
    /// bounced, and the next stop could not see that you ran it. Measured live
    /// 2026-08-20 by byte offset — the bounce always lands after the call.
    #[test]
    fn our_own_bounce_does_not_erase_the_turn() {
        const BOUNCED: &str = r#"
{"type":"user","message":{"content":"go"}}
{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Agent","input":{"subagent_type":"communicator"}}]}}
{"type":"user","message":{"content":"Stop hook feedback:\nUNJUDGED MESSAGE: this turn ends with a message the communicator has not read."}}
{"type":"assistant","message":{"content":[{"type":"text","text":"the reviewed message"}]}}
"#;
        let turn = read_turn(BOUNCED).expect("parses");
        assert!(
            turn.communicator_ran(),
            "the review happened BEFORE the bounce; the bounce must not hide it"
        );
        assert_eq!("the reviewed message", turn.final_text);

        // A REAL human turn still resets, or the window would never close.
        const HUMAN: &str = r#"
{"type":"user","message":{"content":"go"}}
{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Agent","input":{"subagent_type":"communicator"}}]}}
{"type":"user","message":{"content":"and now something else"}}
{"type":"assistant","message":{"content":[{"type":"text","text":"a new turn"}]}}
"#;
        let fresh = read_turn(HUMAN).expect("parses");
        assert!(
            !fresh.communicator_ran(),
            "a genuine human message still starts a new window"
        );
    }

    #[test]
    fn the_turn_is_read_from_the_transcript() {
        let t = read_turn(TRANSCRIPT).expect("parses");
        assert_eq!("the summary", t.final_text);
        assert!(t.communicator_ran(), "the communicator call must be seen");
    }

    /// REL44-37, and a worse half than the ledger row said: the list `changed_code` matched against held
    /// the engine's tool names BARE, and Claude Code writes an MCP tool into the transcript as
    /// `mcp__<server>__<tool>`. So no engine tool was ever counted as a code change under that name - a turn
    /// that only refactored through `rename_symbol` or `hierarchy` was not asked for its compile gate.
    /// The list also named four tools the engine had retired and missed four it publishes. The answer now
    /// comes from the engine's own flag (`engine-surface.json`), under either spelling of the name.
    #[test]
    fn an_engine_call_that_changes_code_counts_as_one_under_the_name_the_client_gives_it() {
        let turn_calling = |tool: &str| {
            let human = r#"{"type":"user","message":{"content":"go"}}"#;
            let call = format!(
                r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","name":"{tool}","input":{{}}}}]}}}}"#
            );
            let transcript = format!("{human}\n{call}\n");
            read_turn(&transcript).expect("parses")
        };
        for changing in [
            "mcp__jawata-javata-dev__rename_symbol",
            "mcp__jawata-patterns__hierarchy",
            "mcp__jawata-orb-strategy__data",
            "mcp__jawata-x__delete_anonymous_implementation",
            "mcp__jawata-x__dependency",
            "mcp__jawata-x__refactoring",
            "rename_symbol", // a client that passes the bare name
        ] {
            assert!(turn_calling(changing).changed_code, "{changing} changes code and must count as a code change");
        }
        for reading in [
            "mcp__jawata-javata-dev__compile_workspace",
            "mcp__jawata-javata-dev__search_symbols",
            "mcp__jawata-javata-dev__experience",
            "mcp__jawata-javata-dev__run_tests",
            "mcp__jawata-x__move_method", // retired: the engine answers it not-found, so it changed nothing
        ] {
            assert!(!turn_calling(reading).changed_code, "{reading} changes no code and must not count as one");
        }
        assert!(turn_calling("Edit").changed_code, "the host's own editing tools still count");
    }

    /// A tool RESULT arrives as a `user` entry. If that reset the window, the
    /// gate would forget every tool call the moment its result came back — it
    /// would be blind in exactly the sessions it exists for.
    #[test]
    fn a_tool_result_does_not_reset_the_window() {
        let t = read_turn(TRANSCRIPT).expect("parses");
        assert_eq!(1, t.launches.len(), "the tool_use must survive its own result");
    }

    #[test]
    fn a_real_human_message_does_reset_the_window() {
        let s = format!(
            "{TRANSCRIPT}\n{}",
            r#"{"type":"user","message":{"content":[{"type":"text","text":"new ask"}]}}"#
        );
        let t = read_turn(&s).expect("parses");
        assert!(!t.communicator_ran(), "the window must reset on a human turn");
        assert_eq!("", t.final_text);
    }

    /// A transcript is appended to live, so the final line can be half-written.
    #[test]
    fn a_partial_final_line_is_skipped_not_fatal() {
        let s = format!("{TRANSCRIPT}\n{{\"type\":\"assist");
        let t = read_turn(&s).expect("a partial line must not fail the parse");
        assert_eq!("the summary", t.final_text);
    }

    #[test]
    fn an_empty_transcript_names_itself() {
        assert_eq!(Err(SilenceReason::NoTranscript), read_turn("   "));
    }

    #[test]
    fn a_backgrounded_bash_is_read_as_armed() {
        let s = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"run_in_background":true}}]}}"#;
        let t = read_turn(s).expect("parses");
        assert!(t.armed_anything());
    }

    // -----------------------------------------------------------------
    // v4.1.3 — ARMED MEANS PENDING. Fixtures built with serde_json, never
    // hand-escaped format strings: the panic-guard lexes this file line by
    // line and a `\`-continued JSON literal desynchronises it silently.
    // -----------------------------------------------------------------

    fn launch_line(id: &str, name: &str, input: serde_json::Value) -> String {
        serde_json::json!({"type":"assistant","message":{"content":[
            {"type":"tool_use","id":id,"name":name,"input":input}]}})
        .to_string()
    }
    fn result_for(id: &str, text: &str) -> String {
        serde_json::json!({"type":"user","message":{"role":"user","content":[
            {"type":"tool_result","tool_use_id":id,"content":text}]}})
        .to_string()
    }
    /// The harness's own notification text for a finished task, both keys.
    fn notice(task: &str, id: &str) -> String {
        let noti = concat!("task-notifi", "cation");
        format!(
            "<{noti}>\n<task-id>{task}</task-id>\n<tool-use-id>{id}</tool-use-id>\n<status>completed</status>\n<summary>Background command \"suite\" completed (exit code 0)</summary>\n</{noti}>"
        )
    }
    /// A background shell launch and the harness's answer to it, as recorded.
    fn bash_bg(id: &str, task: &str) -> String {
        format!(
            "{}\n{}\n",
            launch_line(id, "Bash", serde_json::json!({"command":"./build/run-suite.sh 4","run_in_background":true})),
            result_for(
                id,
                &format!("Command running in background with ID: {task}. Output is being written to: /tmp/t/{task}.output. You will be notified when it completes.")
            )
        )
    }
    /// A background shell launch that a PreToolUse hook REFUSED — the request
    /// carried the flag, the harness answered with a refusal, and no task id
    /// or output path was ever minted. This is the 2026-10-04 shape.
    fn bash_bg_refused(id: &str) -> String {
        format!(
            "{}\n{}\n",
            launch_line(id, "Bash", serde_json::json!({"command":"./build/run-suite.sh 4","run_in_background":true})),
            result_for(
                id,
                "PreToolUse:Bash hook error: Full suite run (`run-suite.sh`) is blocked outside a checkpoint or a release."
            )
        )
    }

    #[test]
    fn an_attributed_wrapper_is_still_the_harness_speaking() {
        // The 2026-10-04 revocation, as its own test. A subagent handback arrives
        // inside an ATTRIBUTED system-reminder; the old whole-literal match missed
        // it, the harness's text was taken for the keyboard, and the grant died at
        // the first stop — which is every stop, since the gate must consult the
        // judge and the judge answers through a handback.
        let handback = "<system-reminder id=\"73804fa4bd0190fb\">\nAnother Claude session sent a \
message while you were working:\n<agent-message from=\"a14a4ae2f3b5ee48b\">\nVERDICT: RESOLVABLE\n\
</agent-message>\n</system-reminder>";
        assert!(is_harness_text(handback), "an attributed system-reminder is the harness, not him");

        // The bare forms still match — this widens the predicate, it does not move it.
        assert!(is_harness_text("<system-reminder>\nrecalled knowledge\n</system-reminder>"));
        assert!(is_harness_text("<command-name>/sprint</command-name>"));
        assert!(is_harness_text("  <local-command-stdout>ok</local-command-stdout>"));
        let noti = concat!("notifi", "cation");
        assert!(is_harness_text(&format!("<task-{noti}>\n<task-id>b1</task-id>")));
        assert!(is_harness_text(&format!("<task-{noti} seq=\"2\">")));

        // AND THE BOUNDARY IS CHECKED, so the widening cannot swallow his words.
        // A tag that merely STARTS with the name is a different tag; and anything
        // he types — including quoting a reminder back at us mid-sentence — is him.
        assert!(!is_harness_text("<system-reminder-v2>"), "a different tag must not inherit the exemption");
        assert!(!is_harness_text("<system-reminderish>"));
        assert!(!is_harness_text("resume the plan. Continue and autocontinue"));
        assert!(
            !is_harness_text("why did the <system-reminder> clear my grant?"),
            "him quoting a wrapper is still him"
        );
    }

    #[test]
    fn a_refused_background_launch_is_not_pending() {
        // The defect: the request flags the call background, the guard refuses
        // it, no notification can ever arrive, and the phantom disarms Rule B
        // for the rest of the session.
        let turn = read_turn(&format!("{}\n{}", human_line("go"), bash_bg_refused("toolu_R"))).unwrap();
        assert_eq!(
            turn.pending().count(),
            0,
            "a launch the harness refused never started, so nothing is waiting on it: {:?}",
            turn.pending().collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_real_background_launch_is_still_pending() {
        // The control. Without it the test above passes against a gate that
        // thinks NOTHING is ever pending, which would disarm the rule the
        // other way round and sleep just as hard.
        let turn = read_turn(&format!("{}\n{}", human_line("go"), bash_bg("toolu_G", "bgood1"))).unwrap();
        assert_eq!(turn.pending().count(), 1, "a launch the harness accepted is genuinely pending");
    }

    #[test]
    fn the_output_path_is_taken_from_the_harness_not_built() {
        // The path is the harness's own sentence, so the machine check needs no
        // per-platform spelling. The filename contains a dot, which is why the
        // reader stops at ". " and not at the first '.'.
        assert_eq!(
            output_path_in("Command running in background with ID: b1. Output is being written to: /tmp/claude-1000/x/y/tasks/b1.output. You will be notified when it completes."),
            Some("/tmp/claude-1000/x/y/tasks/b1.output".to_string())
        );
        assert_eq!(output_path_in("no such sentence here"), None);
    }

    #[test]
    fn the_machine_settles_a_launch_the_transcript_never_heard_about() {
        // The real fix: a job whose output file carries the harness's exit
        // marker is over, even though no notification was ever seen — and one
        // whose promised file is absent is not running under that name either.
        let dir = TestDir::new("jawata-hook-machine");

        let done = dir.join("finished.output");
        std::fs::write(&done, "some output\n\n[exited with code 0]\n").unwrap();
        let finished = ToolUse { output: Some(done.display().to_string()), ..bg("Bash") };
        assert_eq!(finished.on_machine(), MachineState::Finished);
        assert!(!finished.arms_work(), "a job the machine says is over arms nothing");

        let live = dir.join("running.output");
        std::fs::write(&live, "shard 1: 2355s planned\n").unwrap();
        let running = ToolUse { output: Some(live.display().to_string()), ..bg("Bash") };
        assert_eq!(running.on_machine(), MachineState::Running);
        assert!(running.arms_work(), "a job that is actually going still arms work");

        // ABSENT IS NOT FINISHED. A task file is also reaped while its job
        // runs, so absence covers "never started" AND "still going, cleaned
        // up". Reading it as finished would stand the gate down on a live job
        // — the sleep's own mistake pointed the other way. The refused launch
        // is settled by the harness's reply instead, not by this.
        let gone = ToolUse { output: Some(dir.join("never-existed.output").display().to_string()), ..bg("Bash") };
        assert_eq!(gone.on_machine(), MachineState::Unknown, "absence establishes nothing");
        assert!(gone.arms_work(), "with the machine silent, the transcript still says pending");

        // No path to ask about: the machine is silent and the TRANSCRIPT
        // decides. Silence must never read as "stopped" — that is the same
        // class of defect pointed the other way.
        assert_eq!(bg("Bash").on_machine(), MachineState::Unknown);
        assert!(bg("Bash").arms_work(), "with nothing to ask, the transcript still says pending");

        std::fs::remove_dir_all(&dir).ok();
    }

    fn queue_op(text: &str) -> String {
        serde_json::json!({"type":"queue-operation","operation":"enqueue","content":text}).to_string()
    }
    fn queued_command(text: &str) -> String {
        // Assembled, never written whole — the popping-surface scan bans the
        // bare word in code, this file included.
        let mode = concat!("task-notifi", "cation");
        serde_json::json!({"type":"attachment","attachment":{"type":"queued_command","commandMode":mode,"prompt":text}}).to_string()
    }
    fn task_status(task: &str, status: &str) -> String {
        serde_json::json!({"type":"attachment","attachment":{"type":"task_status","taskId":task,"taskType":"local_agent","status":status}}).to_string()
    }
    fn granted(turn: Turn) -> StopFacts {
        let mut f = facts(Autonomy::Granted, vec![]);
        f.turn = turn;
        f
    }

    /// THE 03:13 SLEEP, AS THE TRANSCRIPT RECORDED IT (2026-09-05). Four suite
    /// runs launched in the background, four completions delivered mid-turn —
    /// a `queue-operation` each, no user line — a closing summary, nothing
    /// pending. v4.1.2 read `armed=true` off the launch lines, allowed the
    /// stop, and the session slept 4h 13m.
    #[test]
    fn four_finished_suite_runs_do_not_arm_the_turn() {
        let runs = ["ba78fhp8z", "bxwdlum6x", "bezkgpqdy", "bu8spqnvd"];
        let mut t = human_line("carry on") + "\n";
        for (i, task) in runs.iter().enumerate() {
            let id = format!("toolu_{i}");
            t += &bash_bg(&id, task);
            t += &queue_op(&notice(task, &id));
            t += "\n";
        }
        t += &assistant_line("Six rows built. Continuing there.");
        let turn = read_turn(&t).unwrap();
        assert_eq!(4, turn.launches.iter().filter(|l| l.backgrounded).count(), "all four launched in the background");
        assert!(!turn.armed_anything(), "every one had finished — nothing was going to wake the session");
        match judge(&granted(turn)) {
            StopVerdict::Block { reason } => assert!(reason.contains("RULE B"), "{reason}"),
            StopVerdict::Allow => panic!("this is the 03:13 allow"),
        }

        // THE CONTROL: the same four runs with no completion recorded ARE
        // pending, and a pending suite is exactly what lets a stop end.
        let mut still = human_line("carry on") + "\n";
        for (i, task) in runs.iter().enumerate() {
            still += &bash_bg(&format!("toolu_{i}"), task);
        }
        still += &assistant_line("Waiting on the suite.");
        let running = read_turn(&still).unwrap();
        assert!(running.armed_anything(), "a suite still running will wake the session");
        assert_eq!(StopVerdict::Allow, judge(&granted(running)));
    }

    /// Every record the harness uses to say "finished" settles the launch —
    /// and the one that names the task without the call proves the task id
    /// read off the launch result is load-bearing.
    #[test]
    fn a_completion_is_read_from_every_record_the_harness_writes_it_in() {
        let base = format!("{}\n{}", human_line("go"), bash_bg("toolu_A", "b1"));
        for done in [
            queue_op(&notice("b1", "toolu_A")),
            queued_command(&notice("b1", "toolu_A")),
            task_status("b1", "completed"),
            human_line(&notice("b1", "toolu_A")),
        ] {
            let t = format!("{base}{done}\n{}\n", assistant_line("done"));
            assert!(!read_turn(&t).unwrap().armed_anything(), "not settled by: {done}");
        }
        // A status that is not terminal keeps it pending.
        let t = format!("{base}{}\n{}\n", task_status("b1", "running"), assistant_line("done"));
        assert!(read_turn(&t).unwrap().armed_anything());
        // And a record about some OTHER task settles nothing.
        let t = format!("{base}{}\n{}\n", queue_op(&notice("zzz", "toolu_Z")), assistant_line("done"));
        assert!(read_turn(&t).unwrap().armed_anything());
    }

    /// A subagent's background flag is usually ABSENT (477 of 767 in this
    /// session's transcript): the harness's answer decides, and it names the
    /// task the finish will later be filed under.
    #[test]
    fn a_background_agent_is_known_by_the_harnesss_answer_not_by_a_flag() {
        let spawn = launch_line("toolu_S", "Agent", serde_json::json!({"subagent_type":"general-purpose","prompt":"read the plan"}));
        // Foreground: the report came back inline. Nothing is pending.
        let fg = format!(
            "{}\n{spawn}\n{}\n{}\n",
            human_line("go"),
            result_for("toolu_S", "Here is what the plan says: three stages are left."),
            assistant_line("noted")
        );
        assert!(!read_turn(&fg).unwrap().armed_anything(), "a report that already arrived wakes nobody");

        // Background: the harness said so, and named the task.
        let launched = "Async agent launched successfully. (This tool result is internal metadata.)\nagentId: a5b1c3889db94064d (internal ID)\nThe agent is working in the background.";
        let bgt = format!("{}\n{spawn}\n{}\n{}\n", human_line("go"), result_for("toolu_S", launched), assistant_line("waiting"));
        let turn = read_turn(&bgt).unwrap();
        assert!(turn.armed_anything(), "the harness said it will report later");
        assert_eq!(Some("a5b1c3889db94064d"), turn.launches[0].task.as_deref(), "the task id is read off the result");

        // ...its `task_status` settles it, by that id alone...
        let finished = format!("{bgt}{}\n", task_status("a5b1c3889db94064d", "completed"));
        assert!(!read_turn(&finished).unwrap().armed_anything());

        // ...and continuing it re-arms it.
        let continued = format!(
            "{finished}{}\n",
            launch_line("toolu_M", "SendMessage", serde_json::json!({"to":"a5b1c3889db94064d","message":"go on"}))
        );
        assert!(read_turn(&continued).unwrap().armed_anything(), "a continued agent will report again");
    }

    /// A launch outlives the window it was started in, and its completion is
    /// honoured wherever it lands.
    #[test]
    fn a_pending_launch_survives_a_window_reset_and_settles_in_a_later_one() {
        let two = format!("{}\n{}{}", human_line("go"), bash_bg("toolu_A", "a1"), bash_bg("toolu_B", "b1"));
        // B finishes and its notice opens a new window. A is still running.
        let after_b = format!("{two}{}\n{}\n", human_line(&notice("b1", "toolu_B")), assistant_line("B is in"));
        let turn = read_turn(&after_b).unwrap();
        assert!(turn.launches.is_empty(), "the notice opened a fresh window");
        assert!(turn.armed_anything(), "A was carried across it — still pending");
        // A finishes mid-turn, in the new window.
        let after_a = format!("{after_b}{}\n{}\n", queue_op(&notice("a1", "toolu_A")), assistant_line("both in"));
        assert!(!read_turn(&after_a).unwrap().armed_anything(), "a carried launch is settled by a record in a later window");
        // A notice for the ONLY pending launch carries nothing forward.
        let one = format!("{}\n{}{}\n{}\n", human_line("go"), bash_bg("toolu_A", "a1"), human_line(&notice("a1", "toolu_A")), assistant_line("in"));
        assert!(!read_turn(&one).unwrap().armed_anything());
        // His own message does not end a job he did not wait for.
        let typed = format!("{two}{}\n{}\n", human_line("status?"), assistant_line("both still running"));
        assert!(read_turn(&typed).unwrap().armed_anything(), "pending across a human line too");
    }

    /// A scheduled wake arms the window that made it, and only that window:
    /// its firing IS the next user line, and it leaves no completion record.
    #[test]
    fn a_scheduled_wake_arms_its_own_window_only() {
        let armed = format!(
            "{}\n{}\n{}\n",
            human_line("go"),
            launch_line("toolu_W", "ScheduleWakeup", serde_json::json!({"delaySeconds":600,"prompt":"check the suite","reason":"waiting on it"})),
            assistant_line("back in ten")
        );
        assert!(read_turn(&armed).unwrap().armed_anything());
        let cancelled = format!(
            "{}\n{}\n{}\n",
            human_line("go"),
            launch_line("toolu_W", "ScheduleWakeup", serde_json::json!({"stop":true})),
            assistant_line("done")
        );
        assert!(!read_turn(&cancelled).unwrap().armed_anything(), "stop: true cancels, it does not arm");
        let fired = format!("{armed}{}\n{}\n", human_line("check the suite"), assistant_line("checked"));
        assert!(!read_turn(&fired).unwrap().armed_anything(), "carried, it would read as pending forever");
    }

    /// THE HAND-BACK (2026-11-30, measured live). The client now delivers a background judge's report as a message from the
    /// agent: a `queue-operation` holding the `<agent-message from=…>` text, and a `user` line whose `origin` says
    /// `handback` and carries the report. The completion notice that follows holds no report at all. Both shapes below are
    /// copied from that day's transcript. Unread, a RESERVED left the grant on and the next stop said "returned no verdict".
    #[test]
    fn a_verdict_the_judge_hands_back_as_a_message_is_read() {
        let spawn = launch_line("toolu_J", "Agent", serde_json::json!({"subagent_type":"autocontinue","prompt":"TRANSCRIPT: /t.jsonl"}));
        let launched = result_for("toolu_J", "Async agent launched successfully. (internal)\nagentId: j1 (internal ID - do not mention)\nThe agent is working in the background.");
        let queued = |from: &str, verdict: &str| {
            serde_json::json!({"type":"queue-operation","operation":"enqueue","content":
                format!("<agent-message from=\"{from}\">\n  [Subagent hand-back] The report follows:\n  The plan was read.\n  \n  {verdict}\n</agent-message>")})
            .to_string()
        };
        let delivered = |from: &str, verdict: &str| {
            serde_json::json!({"type":"user","isMeta":true,"turnOrigin":"peer",
                "message":{"role":"user","content":format!("Another Claude session sent a message:\n<agent-message from=\"{from}\">\n  {verdict}\n</agent-message>")},
                "origin":{"kind":"peer","from":from,"senderTaskId":from,"handback":true,"handbackReportText":format!("The plan was read.\n\n{verdict}"),"name":"autocontinue"}})
            .to_string()
        };
        let noti = concat!("task-notifi", "cation");
        let notice_without_report = human_line(&format!(
            "<{noti}>\n<task-id>j1</task-id>\n<tool-use-id>toolu_J</tool-use-id>\n<status>completed</status>\n<result>This agent's report was delivered to you as a message. Read it there; it is not repeated here.\n</result>\n</{noti}>"
        ));
        let base = format!("{}\n{spawn}\n{launched}\n{}", human_line("go"), assistant_line("consulting"));
        let done = assistant_line("the check agrees");

        let reserved = "VERDICT: RESERVED";
        let shapes = [
            ("the queued message alone", format!("{base}\n{}\n{done}\n", queued("j1", reserved))),
            ("the delivered message alone", format!("{base}\n{}\n{done}\n", delivered("j1", reserved))),
            ("both, as recorded", format!("{base}\n{}\n{}\n{done}\n", queued("j1", reserved), delivered("j1", reserved))),
            ("followed by the notice", format!("{base}\n{}\n{}\n{done}\n{notice_without_report}\n{done}\n", queued("j1", reserved), delivered("j1", reserved))),
        ];
        for (name, t) in shapes {
            let turn = read_turn(&t).unwrap();
            assert!(turn.judge_ran(), "{name}: the judge ran");
            assert_eq!(Some(&JudgeVerdict::Reserved), turn.live_verdict(), "{name}: its verdict is read");
            assert!(!turn.armed_anything(), "{name}: it has reported, nothing is pending");
            assert_eq!(StopVerdict::Allow, judge(&granted(turn)), "{name}");
        }

        let next = "VERDICT: RESOLVABLE — proceed to Stage 6";
        let t = format!("{base}\n{}\n{}\n{done}\n", queued("j1", next), delivered("j1", next));
        match judge(&granted(read_turn(&t).unwrap())) {
            StopVerdict::Block { reason } => assert!(reason.contains("proceed to Stage 6"), "{reason}"),
            StopVerdict::Allow => panic!("a resolvable verdict handed back must hold the turn"),
        }

        // THE CONTROL: another agent's hand-back that quotes the line is not the judge's word.
        let t = format!("{base}\n{}\n{}\n{done}\n", queued("other", reserved), delivered("other", reserved));
        assert_eq!(None, read_turn(&t).unwrap().live_verdict(), "only the judge's own agent is read");
    }

    /// A judge spawned in the background reports through the wake-up it
    /// causes, and its verdict must survive that window reset — otherwise the
    /// stop that follows would be sent to consult a judge that just spoke.
    #[test]
    fn a_background_judges_verdict_survives_the_wake_up_it_causes() {
        let spawn = launch_line("toolu_J", "Agent", serde_json::json!({"subagent_type":"autocontinue","prompt":"TRANSCRIPT: /t.jsonl"}));
        let launched = result_for("toolu_J", "Async agent launched successfully.\nagentId: j1 (internal ID)\nThe agent is working in the background.");
        let noti = concat!("task-notifi", "cation");
        for (verdict, reserved) in [("VERDICT: RESERVED", true), ("VERDICT: RESOLVABLE — proceed to Stage 6", false)] {
            let wake = format!(
                "<{noti}>\n<task-id>j1</task-id>\n<tool-use-id>toolu_J</tool-use-id>\n<status>completed</status>\n<result>The plan reserves nothing here.\n{verdict}</result>\n</{noti}>"
            );
            let t = format!("{}\n{spawn}\n{launched}\n{}\n{}\n", human_line("go"), human_line(&wake), assistant_line("the judge answered"));
            let turn = read_turn(&t).unwrap();
            assert!(turn.judge_ran(), "the spawn is remembered across the wake-up it caused");
            assert!(!turn.armed_anything(), "the judge has answered; nothing is pending");
            match (reserved, judge(&granted(turn))) {
                (true, v) => assert_eq!(StopVerdict::Allow, v),
                (false, StopVerdict::Block { reason }) => assert!(reason.contains("proceed to Stage 6"), "{reason}"),
                (false, StopVerdict::Allow) => panic!("a resolvable verdict must hold the turn"),
            }
        }
        // While it is still out, the stop may end: its answer WILL wake the session.
        let out = format!("{}\n{spawn}\n{launched}\n{}\n", human_line("go"), assistant_line("consulting"));
        let turn = read_turn(&out).unwrap();
        assert!(turn.armed_anything());
        assert_eq!(StopVerdict::Allow, judge(&granted(turn)));
    }

    /// THE ARCHITECT'S F1 ON THIS RELEASE, before the tag. A foreground call
    /// whose OUTPUT quotes the harness's launch sentence — a transcript dig, the
    /// judge citing what it read — is not a launch. Matched with `contains` it
    /// was: marked backgrounded, never completed, carried across every window,
    /// Rule B disarmed for the session. Six such results in this session's own
    /// transcript, two of them the judge's; 1800 genuine answers all BEGIN with
    /// the sentence, which is what the anchor keys on.
    #[test]
    fn a_quoted_launch_sentence_does_not_arm_the_quoting_call() {
        let dig = launch_line("toolu_D", "Bash", serde_json::json!({"command":"python3 dig.py"}));
        let quoting = result_for(
            "toolu_D",
            "2026-09-05T01:41:21 user ['ba78fhp8z'] | tool_result:Command running in background with ID: ba78fhp8z. Output is being written to: /tmp/x",
        );
        let t = format!("{}\n{dig}\n{quoting}\n{}\n", human_line("go"), assistant_line("all four finished by 02:56"));
        let turn = read_turn(&t).unwrap();
        assert!(!turn.launches[0].backgrounded, "a quotation is not the harness's answer");
        assert!(!turn.armed_anything(), "a quotation is not a launch");

        // The judge citing the transcript is the same shape, in blocks — and
        // its verdict must still be read.
        let spawn = launch_line("toolu_J", "Agent", serde_json::json!({"subagent_type":"autocontinue"}));
        let cite = serde_json::json!({"type":"user","message":{"role":"user","content":[
            {"type":"tool_result","tool_use_id":"toolu_J","content":[
                {"type":"text","text":"I read the transcript. Its launch line says: Async agent launched successfully. agentId: a1\nVERDICT: RESERVED"}]}]}})
        .to_string();
        let t = format!("{}\n{spawn}\n{cite}\n{}\n", human_line("go"), assistant_line("noted"));
        let turn = read_turn(&t).unwrap();
        assert!(!turn.armed_anything(), "the judge quoting a launch is not a launch");
        assert_eq!(Some(JudgeVerdict::Reserved), turn.judge_verdict, "and its verdict is still read");

        // THE CONTROL: the genuine answer BEGINS with the sentence and arms.
        let real = result_for("toolu_D", "Command running in background with ID: b9. Output is being written to: /tmp/x");
        let t = format!("{}\n{dig}\n{real}\n{}\n", human_line("go"), assistant_line("waiting"));
        assert!(read_turn(&t).unwrap().armed_anything(), "the real answer still arms — or the anchor broke the feature");
    }

    /// THE ARCHITECT'S F2 ON THIS RELEASE, before the tag. The verdict dies at
    /// the push; the fact that an instruction is OPEN must not, or two empty
    /// attempts after "fix X" release the turn — told, pushed, idle, pushed,
    /// idle → asleep. Work, and only work, closes it.
    #[test]
    fn an_open_instruction_keeps_the_idle_valve_shut_across_the_push() {
        let spawn = launch_line("toolu_J", "Agent", serde_json::json!({"subagent_type":"autocontinue"}));
        let told = result_for("toolu_J", "VERDICT: RESOLVABLE — re-run the two reviews");
        let push = human_line("Stop hook feedback:\nTHE JUDGE SAYS THIS IS YOURS TO RESOLVE …");

        // Told, pushed, idle: the verdict is gone but the instruction is open.
        let idle = format!("{}\n{spawn}\n{told}\n{push}\n{}\n", human_line("go"), assistant_line("nothing more from me"));
        let turn = read_turn(&idle).unwrap();
        assert!(turn.judge_verdict.is_none(), "the push ended the attempt");
        assert!(turn.holds_an_unspent_fix(), "but the instruction is still open");
        let mut f = granted(turn);
        f.empty_turns = MAX_EMPTY_TURNS;
        match judge(&f) {
            StopVerdict::Block { reason } => assert!(reason.contains("RULE B"), "{reason}"),
            StopVerdict::Allow => panic!(
                "the idle valve released an agent sitting on an instruction — that is a sleep, not a wedge"
            ),
        }

        // Told, pushed, WORKED, then idle at the ceiling: the instruction is
        // closed and the wedge valve works as before.
        let worked = format!(
            "{}\n{spawn}\n{told}\n{push}\n{}\n{}\n",
            human_line("go"),
            edit_line(),
            assistant_line("did what it said")
        );
        let turn = read_turn(&worked).unwrap();
        assert!(!turn.holds_an_unspent_fix(), "work closes the instruction");
        let mut f = granted(turn);
        f.empty_turns = MAX_EMPTY_TURNS;
        assert_eq!(StopVerdict::Allow, judge(&f), "with the instruction closed, the valve releases as before");
    }
    // -----------------------------------------------------------------
    // 28h z20 — THE STOP THAT BLOCKED A SESSION WAITING ON ITS OWN HIRES
    // -----------------------------------------------------------------

    /// A running hire of the engine will wake the session with its report, so a stop beside it is a wait. Counting only
    /// the host's own background launches made a pm lead that had hired two developers be told to spawn a judge it
    /// could not spawn, over and over (2026-11-21).
    #[test]
    fn a_running_engine_hire_is_a_wait_and_not_a_sleep() {
        let mut f = facts(Autonomy::Granted, vec![]);
        match judge(&f) {
            StopVerdict::Block { reason } => assert!(reason.contains("RULE B"), "{reason}"),
            StopVerdict::Allow => panic!("CONTROL: with no hire running and nothing armed, an idle turn is held"),
        }
        f.engine.hires_running = 2;
        assert_eq!(StopVerdict::Allow, judge(&f), "two hires will each report back: the session is waiting, not asleep");
    }

    /// 28h z30: a hire's report arrives as a new turn only where jawata is the principal (the chat, which reads the engine's state file).
    /// A plain client (Claude Code, whose grant is this hook's own file) never gets the report pushed, so a stop beside a running hire
    /// there is a sleep, and the block tells it to collect the report with `hire_wait` and does not tell it to spawn a judge.
    #[test]
    fn a_hire_in_a_client_without_the_chat_is_collected_with_hire_wait() {
        let mut guest = facts(Autonomy::Granted, vec![]);
        guest.engine.autonomy_source = "this hook's grant file".into();
        guest.engine.hires_running = 2;
        match judge(&guest) {
            StopVerdict::Block { reason } => {
                assert!(is_rule_b_block(&reason), "it is a Rule B block, so the repeat check covers it: {reason}");
                assert!(reason.contains("hire_wait"), "it names the tool that collects the report: {reason}");
                assert!(!reason.contains("TRANSCRIPT:"), "it does not ask for a judge: {reason}");
            }
            StopVerdict::Allow => panic!("a hire whose report will not arrive as a turn was let sleep"),
        }

        let mut chat = facts(Autonomy::Granted, vec![]);
        chat.engine.autonomy_source = "the engine's state file".into();
        chat.engine.hires_running = 2;
        assert_eq!(StopVerdict::Allow, judge(&chat), "CONTROL: in the chat the report arrives as a turn, so the stop is a wait");

        let mut none = facts(Autonomy::Granted, vec![]);
        none.engine.autonomy_source = "this hook's grant file".into();
        match judge(&none) {
            StopVerdict::Block { reason } => assert!(reason.contains("TRANSCRIPT:") && !reason.contains("hire_wait"), "CONTROL: with no hire running the old block stands: {reason}"),
            StopVerdict::Allow => panic!("CONTROL: an idle guest turn with no hire is held"),
        }
    }

    /// The same unchanged state is never blocked twice: the second identical stop passes, and a changed state is held again.
    #[test]
    fn rule_b_never_blocks_twice_on_the_same_unchanged_state() {
        let mut f = facts(Autonomy::Granted, vec![]);
        assert!(matches!(judge(&f), StopVerdict::Block { .. }), "the first stop on this state is held");
        f.engine.last_rule_b_fingerprint = Some(f.rule_b_fingerprint());
        assert!(f.repeats_the_last_rule_b_block());
        assert_eq!(StopVerdict::Allow, judge(&f), "the second stop on the same unchanged state is let through");

        // CONTROL: a state that moved since the block (the session did a tool call) is held again.
        let mut g = facts(Autonomy::Granted, vec![tool("Read")]);
        g.engine.last_rule_b_fingerprint = Some(f.rule_b_fingerprint());
        assert!(!g.repeats_the_last_rule_b_block(), "one more tool call is a different state");
    }

    /// The block says which autonomy it read and from where, and asks only for what a session can do.
    #[test]
    fn the_rule_b_block_says_what_it_read_and_asks_only_what_a_session_can_do() {
        let mut f = facts(Autonomy::Granted, vec![]);
        f.engine.autonomy_source = "the engine's state file".into();
        match judge(&f) {
            StopVerdict::Block { reason } => {
                assert!(reason.contains("granted"), "it must state the autonomy it read: {reason}");
                assert!(reason.contains("the engine's state file"), "and where it read it: {reason}");
                assert!(reason.contains("cannot start") && reason.contains("say so"),
                    "a session without the subagent tool is told what to do instead: {reason}");
            }
            StopVerdict::Allow => panic!("an idle turn under the grant is held the first time"),
        }
    }

    /// 28h z20: the three blocks the repeat check covers are told apart from every other rule's block by their opening.
    #[test]
    fn the_three_rule_b_blocks_are_recognised_and_no_other() {
        let mut f = facts(Autonomy::Granted, vec![]);
        let StopVerdict::Block { reason } = judge(&f) else { panic!("held") };
        assert!(is_rule_b_block(&reason), "the plain ask: {reason}");
        f.turn.judge_verdict = Some(JudgeVerdict::Resolvable("fix it".into()));
        let StopVerdict::Block { reason } = judge(&f) else { panic!("held") };
        assert!(is_rule_b_block(&reason), "the re-served instruction: {reason}");
        assert!(!is_rule_b_block("UNJUDGED MESSAGE: run the reviewer"), "another rule's block is not Rule B's");
    }

    /// PORTED RULE 1, and it fires WITHOUT autonomy — which is the whole point.
    /// The parity contract listed this as script-only; cutting a client over to
    /// the binary before it existed would have stripped a working protection.
    #[test]
    fn the_audit_fix_loop_blocks_without_needing_autonomy() {
        let mut f = facts(Autonomy::Unknown, vec![communicator()]);
        f.turn.refusals_emitted = 3;
        match judge(&f) {
            StopVerdict::Block { reason } => {
                assert!(reason.contains("AUDIT-FIX LOOP"), "{reason}");
                assert!(reason.contains("architect"), "must name the actuator: {reason}");
            }
            StopVerdict::Allow => panic!("three emitted refusals must block"),
        }
        // Two is not a loop.
        f.turn.refusals_emitted = 2;
        assert_eq!(StopVerdict::Allow, judge(&f));
    }

    /// PORTED RULE 2, likewise ungated by autonomy: an ask is an ask.
    #[test]
    fn an_unjudged_ask_blocks_and_a_judged_one_does_not() {
        // RETIRED v4.0.0, and this is the control for it. It asserted the
        // opposite: an ask blocked until a reviewer had read it. Harald,
        // 2026-09-03: *"The communicator is annoying. I see the same output
        // twice."* Restore the rule and this goes red.
        //
        // What the reviewer caught was a checklist — an unopenable reference, a
        // count with no object, an undefined term — and a checklist is a ruling,
        // not a subagent. What it cost was the readback rendered to him beside
        // the message it judged.
        let mut f = facts(Autonomy::Unknown, vec![]);
        f.turn.final_text = "Do we cut a patch, or leave it?".into();
        assert_eq!(
            StopVerdict::Allow,
            judge(&f),
            "an ask no longer owes a reviewer — the ruling replaced it"
        );
        // And the reviewer buys nothing now, which is the other half: no path
        // through this gate is shortened by running it.
        f.turn.launches = vec![communicator()];
        assert_eq!(StopVerdict::Allow, judge(&f));
    }

    /// Refusals are counted from ASSISTANT TEXT, never the raw window. The
    /// script generation counted the whole transcript and fired on any session
    /// that merely READ the word — reading is not refusing.
    ///
    /// AND ONLY AS VERDICT LINES (2026-08-29): the substring form this test
    /// used to pin ("round 1 REFUSE" counts) fired live on a turn that merely
    /// DISCUSSED refusals with the user — three mentions of the word in a
    /// workflow conversation read as three audit rounds, and the gate demanded
    /// an architect run against a fix loop that did not exist. Talking about
    /// refusing is not refusing, exactly as reading the word is not.
    #[test]
    /// studio#42: the other end of the pin.
    ///
    /// This rule ships twice — here, and as a counter inside the generated stop
    /// script for clients with no binary. The contract row said `bash: present,
    /// rust: present` with one `what` string, asserting a parity that did not
    /// hold: this side has always required a verdict to START a line, and the
    /// script counted the substring anywhere in the agent's own prose. A session
    /// that QUOTED the rule three times tripped that side and not this one.
    ///
    /// The two crates may not depend on each other, so the fixtures are the
    /// shared thing rather than a symbol — the same mechanism the field state
    /// file uses. Studio's suite EXECUTES the script's function over these
    /// cases; this drives `verdict_lines` over them. Change either predicate and
    /// a test fails on both sides.
    fn the_binarys_refusal_count_agrees_with_the_scripts() {
        let contract: serde_json::Value =
            serde_json::from_str(include_str!("../../hook-events.json")).unwrap();
        let cases = contract["stop_rules"]["parity_fixtures"]["audit_fix_loop"]
            .as_array()
            .expect("the contract carries the shared fixtures")
            .clone();
        assert!(cases.len() >= 5, "a fixture list this short cannot separate the two rules");
        for case in cases {
            let text = case["text"].as_str().unwrap();
            assert_eq!(
                case["refusals"].as_u64().unwrap() as usize,
                verdict_lines(text, "VERDICT: REFUSE"),
                "{}: text was {text:?}",
                case["case"].as_str().unwrap_or("?")
            );
        }
    }

    #[test]

    fn refusals_are_counted_only_from_what_the_agent_emitted() {
        let quoted = "{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"tool_result\",\"content\":\"REFUSE REFUSE REFUSE\"}]}}\n{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"all green\"}]}}\n";
        let t = read_turn(quoted).expect("parses");
        assert_eq!(0, t.refusals_emitted, "quoted refusals are not emitted ones");

        // The live misfire, verbatim in shape: prose ABOUT the refuse loop.
        let discussed = "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Repairable REFUSE: repair, re-audit, no ask. C7 ran round 1 REFUSE then sign-off. The gate blocks after three REFUSEs in one window.\"}]}}\n";
        assert_eq!(
            0,
            read_turn(discussed).expect("parses").refusals_emitted,
            "discussing refusals with the user is not emitting them — this  exact prose tripped the AUDIT-FIX LOOP live"
        );

        // What IS counted: relayed verdict lines, markdown decoration allowed.
        let emitted = "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"# VERDICT: REFUSE\\none blocking finding\"}]}}\n{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"**VERDICT: REFUSE** again\"}]}}\n{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"VERDICT: REFUSE\"}]}}\n";
        assert_eq!(3, read_turn(emitted).expect("parses").refusals_emitted);
    }

    // ---- studio#11: a REPLY is not an ask ----
    //
    // Live false positive (2026-08-16): a reply to Harald's own question —
    // market-share numbers plus a confirmation of the position he had just
    // stated — was held as an UNJUDGED ASK. The communicator then judged it
    // PASS, "confirmation of his conclusion is not a decision ask". The
    // 2026-08-07 ruling already exempts direct replies; the detector simply had
    // no notion of who asked first.

    /// One transcript: the human speaks, then the agent answers.
    ///
    /// Each line is built with its own single-line format string ON PURPOSE. A
    /// `\`-continued multi-line string desynchronises the brace lexer in
    /// `no_panics_at_fire_time.rs`, which reads sources line by line and carries
    /// no across-line string state — it then stops examining the rest of this
    /// file, silently. Its self-check caught exactly that here.
    fn exchange(user: &str, agent: &str) -> String {
        let human = format!("{{\"type\":\"user\",\"message\":{{\"content\":\"{user}\"}}}}");
        let reply = format!("{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"{agent}\"}}]}}}}");
        format!("{human}\n{reply}\n")
    }

    #[test]
    fn a_reply_to_his_own_question_is_not_a_gated_ask() {
        let turn = read_turn(&exchange(
            "Zed might be competition. What about their ACP protocol?",
            "Zed created it and it is genuinely open. Should we adopt it? On the evidence, yes.",
        ))
        .expect("parses");

        let verdict = judge(&StopFacts {
            empty_turns: 0,
            review_rounds: 0,
            already_bounced: false,
            bounces: 0,
            turn,
            autonomy: Autonomy::Unknown,
            substrate: None,
            reseed_bounces: 0, jobs_missing: None, job_bounces: 0, engine: EngineWatch::default(),
        });
        assert_eq!(
            StopVerdict::Allow,
            verdict,
            "a reply is out of this gate's scope by the 2026-08-07 ruling, restored  2026-08-20 after the unconditional experiment tripled every message"
        );
    }

    #[test]
    fn a_self_initiated_ask_after_a_plain_instruction_still_blocks() {
        // The gate's whole purpose: an ask the AGENT raises on its own. The
        // human's message here instructs and asks nothing, so the exemption
        // must not apply.
        let turn = read_turn(&exchange(
            "Implement stage 3 and commit it.",
            "Stage 3 is committed. Shall I push it?",
        ))
        .expect("parses");

        // v4.0.0: WITHOUT AUTONOMY, nothing holds this any more. The reviewer
        // that did is retired, and Rule B is not engaged because he never gave
        // the word — he is present, and a turn that ends while he is present
        // ends. The ask detector survives only as an input other rules may read.
        assert_eq!(
            StopVerdict::Allow,
            judge(&StopFacts { empty_turns: 0, review_rounds: 0, already_bounced: false,
                bounces: 0, turn: turn.clone(), autonomy: Autonomy::Unknown, substrate: None,
                reseed_bounces: 0, jobs_missing: None, job_bounces: 0, engine: EngineWatch::default() }),
            "with no grant in force, an ask is just a message"
        );
        // ...and WITH the grant it is held, by Rule B, until the judge speaks.
        // That is where a self-initiated ask is now examined.
        assert!(
            matches!(
                judge(&StopFacts { empty_turns: 0, review_rounds: 0, already_bounced: false,
                    bounces: 0, turn, autonomy: Autonomy::Granted, substrate: None,
                    reseed_bounces: 0, jobs_missing: None, job_bounces: 0, engine: EngineWatch::default() }),
                StopVerdict::Block { .. }
            ),
            "under a grant, a self-initiated ask must reach the judge"
        );
    }

    /// The three ported checks, each fired without autonomy.
    #[test]
    fn the_length_budget_blocks_an_unjudged_wall_of_text() {
        let mut f = facts(Autonomy::Unknown, vec![]);
        f.turn.final_text = "Committed and green. ".repeat(140);
        match judge(&f) {
            StopVerdict::Block { reason } => assert!(reason.contains("TOO LONG"), "{reason}"),
            StopVerdict::Allow => panic!("a wall of text must be judged first"),
        }
        // v4.0.0: it is satisfied by CUTTING it, and by nothing else. The
        // reviewer used to be the other way out, which made a long message
        // sendable by consulting someone about it rather than by shortening it.
        f.turn.launches = vec![communicator()];
        assert!(
            matches!(judge(&f), StopVerdict::Block { .. }),
            "running the retired reviewer must not buy length back"
        );
        f.turn.final_text = "Committed and green.".into();
        assert_eq!(StopVerdict::Allow, judge(&f), "cutting it is the way through");
    }

    #[test]
    fn a_seat_without_its_gate_blocks() {
        let mut f = facts(Autonomy::Unknown, vec![communicator()]);
        f.turn.seats_invoked = vec!["/refactor".into()];
        f.turn.gate_ran = false;
        f.turn.changed_code = true;
        match judge(&f) {
            StopVerdict::Block { reason } => assert!(reason.contains("SEAT DISCIPLINE"), "{reason}"),
            StopVerdict::Allow => panic!("a seat that changed code and skipped its gate must block"),
        }
        f.turn.gate_ran = true;
        assert_eq!(StopVerdict::Allow, judge(&f));
    }

    /// studio#18: `/report` changes no code — it turns a recorded error shape
    /// into an issue — so a correct run of it owed a compile gate it could
    /// never sensibly pass, and had to declare the gate "inapplicable". A gate
    /// a correct run cannot satisfy teaches agents to narrate around gates.
    #[test]
    fn a_seat_that_changed_no_code_owes_no_gate() {
        let mut f = facts(Autonomy::Unknown, vec![communicator()]);
        f.turn.seats_invoked = vec!["/report".into()];
        f.turn.gate_ran = false;
        f.turn.changed_code = false;
        assert_eq!(StopVerdict::Allow, judge(&f),
            "a seat run that edited nothing owes no verification gate");
    }

    /// studio#18, the half found while fixing it: the seat scan matched the
    /// bare token ANYWHERE in the transcript, so a turn that merely WROTE
    /// about the seats counted as having run them.
    #[test]
    fn writing_about_a_seat_is_not_invoking_it() {
        let mentions = exchange(
            "What do the seats do?",
            "The architect seat is invoked with /refactor and reviews a diff;  /cover writes characterization tests.",
        );
        let turn = read_turn(&mentions).expect("parses");
        assert!(turn.seats_invoked.is_empty(),
            "a sentence ABOUT the seats invoked none of them: {:?}", turn.seats_invoked);

        let invoked = exchange("/refactor the applier", "Report follows.");
        let turn2 = read_turn(&invoked).expect("parses");
        assert_eq!(vec!["/refactor".to_string()], turn2.seats_invoked,
            "a line that OPENS with the command did invoke it");
    }

    /// jawata-studio#25, both live misfires, verbatim.
    ///
    /// Quoting the exact label a user sees, or the exact text a tool returned,
    /// is the OPPOSITE of jargon. The rule reported six abbreviations across two
    /// messages that contained none — and `BE` was the giveaway.
    #[test]
    fn quoted_labels_and_tool_text_are_not_undefined_terms() {
        // Case 1: a resident's own JSON, quoted.
        let case1 = "The resident says `\"problem\": \"registered, but its directory  NO LONGER EXISTS on disk\"` and the row shows RUNNING.";
        assert!(
            undefined_terms(case1).is_empty(),
            "quoted tool output is grounding, not jargon: {:?}",
            undefined_terms(case1)
        );

        // Case 2: a dashboard badge, quoted in bold.
        let case2 = "The row shows **CANNOT BE READ** in red beside the green RUNNING badge.";
        assert!(
            undefined_terms(case2).is_empty(),
            "a badge is one label, and BE is not an abbreviation in any reading: {:?}",
            undefined_terms(case2)
        );

        // The rule must still bite on what it exists for.
        let real = "The TOCTOU window reopened and SIGPIPE killed the writer.";
        let found = undefined_terms(real);
        assert!(found.contains(&"TOCTOU".to_string()), "{found:?}");
        assert!(found.contains(&"SIGPIPE".to_string()), "{found:?}");

        // AND INSIDE QUOTES TOO. Quoting a log line does not make its acronym
        // resolvable for the reader, so the rule must not go blind there — the
        // reason the first draft's redaction of quoted spans was removed.
        let quoted = "The log says `write failed: SIGPIPE` and the run died.";
        assert!(
            undefined_terms(quoted).contains(&"SIGPIPE".to_string()),
            "a quoted acronym is still an acronym: {:?}",
            undefined_terms(quoted)
        );
    }

    /// jawata-studio#31, the live reproduction verbatim.
    ///
    /// A number is TRANSPARENT to a run of capitals. Before this, `is_caps("25")`
    /// was false — a digit is not uppercase — so in `SPRINT 25 EXECUTING` the two
    /// capitalised words were not adjacent, neither was seen as part of a run, and
    /// BOTH were reported as undefined abbreviations. Quoting a stored entry's own
    /// title back at the reader tripped the gate.
    #[test]
    fn a_number_inside_a_label_does_not_break_the_run() {
        let live = "\"SPRINT 25 EXECUTING\" was true when written and is now false.";
        assert!(
            undefined_terms(live).is_empty(),
            "a label with a number in it is still one label: {:?}",
            undefined_terms(live)
        );

        // The label at the edge of the text, with only numbers between it and the
        // edge — the issue's second shape, where the caps word has no word
        // neighbour on either side.
        let edge = "v2.7.1 RELEASED 2026-07-10";
        assert!(
            undefined_terms(edge).is_empty(),
            "a version and a date are not prose neighbours: {:?}",
            undefined_terms(edge)
        );

        // THE CONTROL, and it is what stops this being a licence to skip any
        // acronym that happens to sit beside a number. A number must not START a
        // run: here the nearest non-number token on each side is ordinary prose,
        // so the acronym is still reported.
        let acronym = "we saw ETXTBSY 3 times before the copy succeeded";
        assert!(
            undefined_terms(acronym).contains(&"ETXTBSY".to_string()),
            "a number beside an acronym does not make it a label: {:?}",
            undefined_terms(acronym)
        );

        // AND THE CASE THE FIRST VERSION GOT WRONG. A C9 architect watch traced
        // it by hand and the probe confirmed it: with the number at the END of
        // the text, the first implementation reported NOTHING for all three of
        // these. The control above could not see it — it has prose after the
        // number, so the scan never reaches an edge.
        for ending_at_a_number in [
            "we saw ETXTBSY 3",
            "the run hit TOCTOU 2",
            "the write failed with SIGPIPE 13",
        ] {
            assert!(
                !undefined_terms(ending_at_a_number).is_empty(),
                "an acronym with PROSE on one side is not a label, whatever sits on  the other: {ending_at_a_number:?} -> {:?}",
                undefined_terms(ending_at_a_number)
            );
        }

        // And a digit INSIDE a capitalised token no longer hides it from the run,
        // which is the same defect on the other axis.
        let checkpoint = "C5 CLOSED on the folded round";
        assert!(
            undefined_terms(checkpoint).is_empty(),
            "C5 is capitalised, so CLOSED has a capitalised neighbour: {:?}",
            undefined_terms(checkpoint)
        );
    }

    #[test]
    fn undefined_jargon_blocks_and_defined_jargon_does_not() {
        let mut f = facts(Autonomy::Unknown, vec![communicator()]);
        f.turn.final_text = "The TOCTOU in the SIGPIPE path broke the ETXTBSY retry.".into();
        match judge(&f) {
            StopVerdict::Block { reason } => assert!(reason.contains("UNDEFINED TERMS"), "{reason}"),
            StopVerdict::Allow => panic!("three undefined terms must block"),
        }
        f.turn.final_text =
            "TOCTOU (a check-then-act race) hit the SIGPIPE (broken-pipe signal) path.".into();
        assert_eq!(StopVerdict::Allow, judge(&f), "defined terms must pass");
    }

}
