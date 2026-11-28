//! The four per-seat settings — C11's clause, *"four settings changeable per seat (on/off,
//! clients, brain, reset-to-shipped), each surviving a redeploy"*.
//!
//! # Why they do not live in the seat file, which is the whole design
//!
//! A seat's own `seats/<name>.md` is BOTH the thing this app overwrites when it ships new
//! content AND the thing [`crate::conductor::materialize_seats`] hashes to decide whether the
//! user has edited it. Write a setting into its frontmatter and the hash changes, the seat is
//! reported `shadowed`, and the user's seat stops receiving stance updates FOREVER — silently,
//! because a shadowed seat looks exactly like a deliberately customised one.
//!
//! So the settings live beside the seats in a dot-named file this app's materialization pass
//! never writes. Surviving a redeploy is then a PROPERTY OF WHERE THEY LIVE rather than a rule
//! somebody has to remember, which is the difference between a design and a convention.
//!
//! # Two rules taken from the experience store before this was written, not after
//!
//! **OVERRIDES ONLY — never a copy of what the seat declares.** Every field here is an
//! `Option` and an absent one means *ask the seat file*. The store's lesson: *"every list
//! outside the implementation is a copy, and a copy of a changing surface is wrong from the
//! first unmirrored change — with no moment at which it announces it"* (a product's README
//! said 85 tools while it published 40, for three sprints). A settings file that recorded a
//! seat's model even when the user had not changed it would be exactly that copy: ship a new
//! default and the sidecar would quietly keep the old one.
//!
//! # The brain is the fourth, and it reaches the hire through the seat FILE
//!
//! C11 asks for on/off, clients, brain and reset-to-shipped. The brain was once built and removed
//! because nothing consumed it: the hire path in jawata-mcp reads the seat FILE, never this
//! sidecar. It is back (Harald, 2026-10-12: *"we do not want to deliver nonsense here"*), and the
//! consumer is that same file: the choice is stored HERE like every other setting, and
//! [`crate::conductor::materialize_seats`] writes it into the seat file as `brain:` / `model:`
//! lines — as part of what THIS APP wrote, so the file still hashes as unedited, still receives
//! stance updates, and a hire that reads it starts the chosen brain. Reset drops it with the rest.
//! A choice is only stored after a test run through that brain answered (`brains::probe`).

#[cfg(test)]
use crate::testdir::TestDir;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::seat_file::SeatDefinition;

/// Beside the seats, dot-named, never rendered — and, critically, NEVER written by
/// `materialize_seats`. That omission is what makes every setting survive a redeploy.
pub const SETTINGS_FILE: &str = ".settings.json";

/// The sizes at which a hire can be replaced, and the default (28h D58 (c); 256k is the smallest, his word).
pub const LIMITS: [&str; 4] = ["256k", "512k", "768k", "none"];
pub const DEFAULT_LIMIT: &str = "512k";

/// The seats that are a conversation of their own: nobody hires them, so none is replaced.
pub const CONVERSATION_SEATS: [&str; 2] = ["main", "btw"];

/// What the user changed about ONE seat. Every field optional: absent means "the seat file's
/// own value", so nothing here duplicates a shipped default.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SeatOverride {
    /// Setting 1 — on/off. `None` and `Some(true)` both mean deployed; only `Some(false)`
    /// turns a seat off, so a settings file that merely mentions a seat does not change it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Setting 3 — the brain a HIRE of this seat starts (`brains::HIRABLE`). `None` means the seat
    /// file's own, which the engine defaults to Claude Code.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brain: Option<String>,
    /// The model asked of that brain. `None` means the brain's own default. Only ever a name the
    /// brain answered a test run with — never one somebody typed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The context size at which a hire of this seat is replaced (28h D58 (c) and (d)); `None` means the default, 512k.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replace_at: Option<String>,
    /// Setting 5 — where the seat sits in the workflow (28h, D51). `None` means the signed tree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow: Option<Workflow>,
}

/// Where a seat sits in the workflow: the seat that hires it, what it is, and where a task it could
/// not do goes next. Written into the seat file as `parent:`, `role:` and `escalates_to:`, which the
/// engine reads when it loads the tree (`SeatTree`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Workflow {
    pub parent: String,
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalates_to: Option<String>,
}

impl SeatOverride {
    /// Whether this override says anything at all. An override that says nothing is removed
    /// rather than stored, so the file never accumulates empty entries that read as settings.
    fn is_empty(&self) -> bool {
        self.enabled.is_none() && self.brain.is_none() && self.workflow.is_none() && self.replace_at.is_none()
    }
}

/// Every seat's overrides, keyed by seat name. `BTreeMap` so the file is stable on disk and a
/// diff of it is readable.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SeatSettings {
    #[serde(default)]
    seats: BTreeMap<String, SeatOverride>,
}

impl SeatSettings {
    /// Read the settings beside `seats_dir`. An ABSENT file is the default state and answers
    /// empty settings; an UNREADABLE or corrupt one answers an error rather than empty,
    /// because silently treating a corrupt settings file as "no settings" would re-enable a
    /// seat the user turned off.
    pub fn load(seats_dir: &Path) -> Result<Self, String> {
        let path = seats_dir.join(SETTINGS_FILE);
        if !path.exists() {
            return Ok(Self::default());
        }
        let body = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if body.trim().is_empty() {
            return Ok(Self::default());
        }
        serde_json::from_str(&body)
            .map_err(|e| format!("{} is not readable settings: {e}", path.display()))
    }

    /// Write the settings beside `seats_dir`, pretty-printed because a human edits this file
    /// too. Entries that say nothing are dropped on the way out.
    pub fn save(&self, seats_dir: &Path) -> Result<(), String> {
        let mut trimmed = self.clone();
        trimmed.seats.retain(|_, o| !o.is_empty());
        fs::create_dir_all(seats_dir)
            .map_err(|e| format!("cannot create {}: {e}", seats_dir.display()))?;
        let path = seats_dir.join(SETTINGS_FILE);
        let body = serde_json::to_string_pretty(&trimmed)
            .map_err(|e| format!("cannot serialize settings: {e}"))?;
        fs::write(&path, body).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }

    /// Setting 1, read. Default TRUE: a seat nobody has an opinion about deploys.
    pub fn is_enabled(&self, seat_name: &str) -> bool {
        self.seats
            .get(seat_name)
            .and_then(|o| o.enabled)
            .unwrap_or(true)
    }

    /// Whether this seat's command is written for a client at all: only an off seat is not. Which agents get a seat command is not a
    /// choice (his ruling 2026-11-24, 28h z59): every agent that can carry one gets it, so there is no per-seat client list.
    pub fn deploys(&self, seat_name: &str) -> bool {
        self.is_enabled(seat_name)
    }

    /// Set setting 1.
    pub fn set_enabled(&mut self, seat_name: &str, enabled: bool) {
        self.entry(seat_name).enabled = Some(enabled);
    }

    /// Setting 3, read: the chosen brain and, if any, the model asked of it.
    pub fn brain(&self, seat_name: &str) -> Option<(&str, Option<&str>)> {
        let o = self.seats.get(seat_name)?;
        o.brain.as_deref().map(|b| (b, o.model.as_deref()))
    }

    /// Set setting 3. The model goes with the brain it was tested on, so choosing a brain without
    /// a model clears any model chosen for a previous brain.
    pub fn set_brain(&mut self, seat_name: &str, brain: String, model: Option<String>) {
        let entry = self.entry(seat_name);
        entry.brain = Some(brain);
        entry.model = model;
    }

    /// Take the chosen brain and model back, leaving the seat's other settings alone.
    pub fn clear_brain(&mut self, seat_name: &str) {
        if let Some(entry) = self.seats.get_mut(seat_name) {
            entry.brain = None;
            entry.model = None;
        }
    }

    /// The replacement size chosen for a hired seat, or none for the default.
    pub fn limit(&self, seat_name: &str) -> Option<&str> {
        self.seats.get(seat_name)?.replace_at.as_deref()
    }

    /// Set the replacement size; `None` goes back to the default.
    pub fn set_limit(&mut self, seat_name: &str, limit: Option<String>) {
        self.entry(seat_name).replace_at = limit;
    }

    /// Setting 5, read: where the user placed this seat in the workflow, or none for the signed place.
    pub fn workflow(&self, seat_name: &str) -> Option<&Workflow> {
        self.seats.get(seat_name)?.workflow.as_ref()
    }

    /// Set setting 5.
    pub fn set_workflow(&mut self, seat_name: &str, workflow: Workflow) {
        self.entry(seat_name).workflow = Some(workflow);
    }

    /// Take setting 5 back to the signed place, leaving the seat's other settings alone.
    pub fn clear_workflow(&mut self, seat_name: &str) {
        if let Some(entry) = self.seats.get_mut(seat_name) {
            entry.workflow = None;
        }
    }

    /// SETTING 4 — reset to shipped, the settings half. Drops every override for this seat, so
    /// the seat file's own values govern again.
    ///
    /// It is deliberately NOT the whole of setting 4: a seat whose STANCE the user edited is
    /// `shadowed` and resetting that means letting the materialization pass refresh the file,
    /// which is [`reset_to_shipped`]'s job. Splitting them keeps this type ignorant of the
    /// filesystem layout it does not own.
    pub fn clear(&mut self, seat_name: &str) -> bool {
        self.seats.remove(seat_name).is_some()
    }

    /// Whether this seat has any override at all — what a view needs to mark a row as
    /// "customised" without reading the values.
    pub fn is_customised(&self, seat_name: &str) -> bool {
        self.seats.get(seat_name).is_some_and(|o| !o.is_empty())
    }

    fn entry(&mut self, seat_name: &str) -> &mut SeatOverride {
        self.seats.entry(seat_name.to_string()).or_default()
    }
}

/// The size the seat file itself says a hire is replaced at: its `replace_at` line, else the default.
fn file_limit(seats_dir: &Path, seat_name: &str) -> String {
    let content = fs::read_to_string(seats_dir.join(format!("{seat_name}.md"))).unwrap_or_default();
    let mut fences = 0;
    for line in content.lines() {
        if line.trim() == "---" {
            fences += 1;
        } else if fences == 1 {
            if let Some(value) = line.strip_prefix("replace_at:") {
                return value.trim().to_string();
            }
        }
    }
    DEFAULT_LIMIT.to_string()
}

/// The seat file as this app writes it: the shipped content, with the chosen brain and model in
/// its frontmatter when the user chose one, and `enabled: false` when the user switched the seat
/// off. Any `brain:` / `model:` lines are replaced only when a brain was chosen, and a `replace_at:` line only when a size was chosen (28h
/// D58 (c)); otherwise they are the file's own. An `enabled:` line is ALWAYS this app's, so it is always replaced. Applying it
/// twice changes nothing.
///
/// C11-6: the off switch lived only in the settings sidecar, which the deploy reads and nothing
/// else does — the scheduler and the engine's hire read the seat FILE. Written here, the one file
/// every reader opens says the seat is off.
pub fn seat_file_content(
    content: &str,
    brain: Option<(&str, Option<&str>)>,
    enabled: bool,
    workflow: Option<&Workflow>,
    limit: Option<&str>,
) -> String {
    let mut out = String::with_capacity(content.len() + 64);
    let mut fences = 0;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed == "---" {
            fences += 1;
        }
        let in_frontmatter = fences == 1 && trimmed != "---";
        if in_frontmatter && (trimmed.starts_with("enabled:") || (limit.is_some() && trimmed.starts_with("replace_at:"))) {
            continue;
        }
        // Setting 5 is this app's too: when the user placed the seat, the three lines are replaced,
        // and when they did not, whatever the file says stays.
        if in_frontmatter
            && workflow.is_some()
            && (trimmed.starts_with("parent:")
                || trimmed.starts_with("role:")
                || trimmed.starts_with("escalates_to:"))
        {
            continue;
        }
        if in_frontmatter
            && brain.is_some()
            && (trimmed.starts_with("brain:")
                || trimmed.starts_with("model:")
                || trimmed.starts_with("accepts_uncontained_writes:"))
        {
            continue;
        }
        out.push_str(line);
        if in_frontmatter && trimmed.starts_with("name:") {
            if let Some((brain, model)) = brain {
                out.push_str(&format!("brain: {brain}\n"));
                // S16-37: choosing the brain here is the word that the seat accepts a brain held only by an instruction.
                // Since 28h z56 the engine takes the stored choice as that word on a hire; a brain picked per run in
                // Agent Control still reads this line from the seat file, so it stays.
                if crate::brains::HELD_BY_AN_INSTRUCTION.contains(&brain) {
                    out.push_str("accepts_uncontained_writes: true\n");
                }
                if let Some(model) = model {
                    out.push_str(&format!("model: {model}\n"));
                }
            }
            if !enabled {
                out.push_str("enabled: false\n");
            }
            if let Some(limit) = limit {
                out.push_str(&format!("replace_at: {limit}\n"));
            }
            if let Some(workflow) = workflow {
                out.push_str(&format!("parent: {}\nrole: {}\n", workflow.parent, workflow.role));
                // A blank value is how a seat file says "escalates nowhere" over the signed default.
                out.push_str(&format!(
                    "escalates_to: {}\n",
                    workflow.escalates_to.as_deref().unwrap_or("")
                ));
            }
        }
    }
    out
}

/// The seat file without its `parent:`, `role:` and `escalates_to:` frontmatter lines.
fn without_workflow_lines(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut fences = 0;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed == "---" {
            fences += 1;
        }
        let in_frontmatter = fences == 1 && trimmed != "---";
        if in_frontmatter
            && (trimmed.starts_with("parent:")
                || trimmed.starts_with("role:")
                || trimmed.starts_with("escalates_to:"))
        {
            continue;
        }
        out.push_str(line);
    }
    out
}

/// The frontmatter keys this app writes into a seat file itself (see [`seat_file_content`]): a chosen brain and model,
/// the opt-in that goes with a brain, the off switch, the replacement size, and the three workflow lines.
pub const APP_LINE_KEYS: [&str; 8] = [
    "brain:",
    "model:",
    "accepts_uncontained_writes:",
    "enabled:",
    "replace_at:",
    "parent:",
    "role:",
    "escalates_to:",
];

/// The seat file without the frontmatter lines this app writes itself ([`APP_LINE_KEYS`]): what is left is the role
/// the release ships and the person may have edited. Used to tell a settings-only difference from a real edit.
pub fn without_app_lines(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut fences = 0;
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed == "---" {
            fences += 1;
        }
        let in_frontmatter = fences == 1 && trimmed != "---";
        if in_frontmatter && APP_LINE_KEYS.iter().any(|key| trimmed.starts_with(key)) {
            continue;
        }
        out.push_str(line);
    }
    out
}

/// SETTING 4, in full — discard the user's customisation of one seat and take this build's.
///
/// Two halves, because the user can have customised two different things: the OVERRIDES here,
/// and the seat file's own stance if they edited it. Dropping the overrides is this function's
/// first act; the second is removing the seat file so the next
/// [`crate::conductor::materialize_seats`] re-seeds it from the embedded content.
///
/// The seat file is BACKED UP before removal, not deleted. `materialize_seats` already takes
/// that care for a copy it cannot prove unedited, and a reset is the one case where we KNOW it
/// was edited — so destroying it without a copy would be the one path that loses work on
/// purpose.
pub fn reset_to_shipped(seats_dir: &Path, seat_name: &str) -> Result<(), String> {
    // A reset is the remedy for a bad customisation, and a corrupt settings file is one. Failing
    // on it would refuse the very fix the view offers for the condition it reports. Keep the
    // unreadable content beside the file, then start from nothing.
    let mut settings = match SeatSettings::load(seats_dir) {
        Ok(settings) => settings,
        Err(_) => {
            let corrupt = seats_dir.join(SETTINGS_FILE);
            fs::copy(&corrupt, seats_dir.join(format!("{SETTINGS_FILE}.pre-reset")))
                .map_err(|e| format!("cannot keep the unreadable {}: {e}", corrupt.display()))?;
            SeatSettings::default()
        }
    };
    settings.clear(seat_name);
    settings.save(seats_dir)?;

    let seat_file = seats_dir.join(format!("{seat_name}.md"));
    if seat_file.exists() {
        let backup = seats_dir.join(format!("{seat_name}.md.pre-reset"));
        fs::copy(&seat_file, &backup)
            .map_err(|e| format!("cannot back up {} before reset: {e}", seat_file.display()))?;
        fs::remove_file(&seat_file)
            .map_err(|e| format!("cannot remove {} for reset: {e}", seat_file.display()))?;
    }
    Ok(())
}


// ===========================================================================
// The seats view's model, and the one door the view changes settings through.
// ===========================================================================

/// One row of the seats view. Everything here is READ — from the seat's own file, from
/// `COMMAND_MAP`, from the settings sidecar — and nothing is carried as a copy, so a seat
/// whose model or purpose change makes the row change with it.
///
/// ONLY WHAT A PERSON DECIDES WITH. Harald, 2026-10-12, on the 4.4.0 view: *"What could be
/// interesting from human perspective in tools and gates? This is not at users discretion at
/// all."* — so a seat's tool list, its gate classes and its schedule are not carried. They stay
/// in the seat file, where the runner reads them; the view is for switching a seat on or off,
/// knowing what it does and how to call it, and (once jawata drives the brains) choosing its
/// brain.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SeatRow {
    pub name: String,
    /// The command a person types, with its slash (`/refactor`), when the seat has one. His
    /// words: *"The seats' name is not architect but "/refactor" and this info is mandatory"*.
    pub command: Option<String>,
    /// True for the seats that run inside `/sprint` rather than on a command of their own.
    pub pipeline: bool,
    pub purpose: String,
    pub fires: String,
    /// The agent program a HIRE of this seat starts — the engine's stored choice. Empty means nothing
    /// is stored. A seat file is not a choice, and a blank is not Claude.
    /// The view asks that program whether it is installed and logged in rather than trusting
    /// this string. Harald, 2026-10-12: *"No fake model names!"*
    pub brain: String,
    /// The model asked of that brain, when one was chosen — always a name a test run through the
    /// brain answered with. `None` = the brain's own default.
    pub model: Option<String>,
    /// The context size at which a hire of this seat is replaced, one of [`LIMITS`]; `None` for the conversation seats, which have none.
    pub limit: Option<String>,
    /// True for a seat a person calls by command or inside `/sprint`: typed, it runs on whichever
    /// agent it is called from, and `brain` applies only when another seat hires it.
    pub runs_in_agent: bool,
    pub enabled: bool,
    /// Whether this seat has a command a deploy writes. A driven seat has none, so turning it
    /// off would remove nothing; the view offers the toggle only where it does something.
    pub deployable: bool,
    pub customised: bool,
    /// Whether this seat is allowed to change code (its file's `changes_code`). The view warns that a brain cannot be restricted from writing
    /// only on a seat that is NOT allowed to (28h z56); on a seat that changes code, writing is its job and nothing is said.
    pub changes_code: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SeatsView {
    pub seats: Vec<SeatRow>,
    /// Malformed seat files and an unreadable settings file, named. Never swallowed.
    pub errors: Vec<String>,
    /// The brains the principal and btw can run on: those the engine has a program for on this machine.
    #[serde(rename = "acpBrains")]
    pub acp_brains: Vec<String>,
    /// The brains the chat could run on if their adapter were installed, each with the command that installs it (D54 (g)).
    #[serde(rename = "missingAdapters")]
    pub missing_adapters: Vec<crate::agent_brain_settings::MissingAdapter>,
    /// The names of the saved seat configurations (28h D58 (d)).
    pub configurations: Vec<String>,
    /// The configuration last saved or picked, and whether the choices shown differ from it.
    pub current: Option<String>,
    pub changed: bool,
}

/// The shipped seat of this name, parsed from the content embedded in this build.
fn shipped_seat(name: &str) -> Option<SeatDefinition> {
    let file = format!("{name}.md");
    let (_, body) = crate::conductor::EMBEDDED_SEATS.iter().find(|(f, _)| *f == file)?;
    crate::seat_file::parse_seat_definition(body).ok()
}

fn or_shipped(value: &str, name: &str, field: fn(&SeatDefinition) -> &String) -> String {
    if !value.trim().is_empty() {
        return value.to_string();
    }
    shipped_seat(name).map(|s| field(&s).clone()).unwrap_or_default()
}

/// Whether the seat file on disk differs from the content shipped in this build.
fn stance_edited(seats_dir: &Path, name: &str) -> bool {
    let file = format!("{name}.md");
    let Some((_, shipped)) = crate::conductor::EMBEDDED_SEATS.iter().find(|(f, _)| *f == file) else {
        return false;
    };
    fs::read_to_string(seats_dir.join(&file)).map(|text| text != *shipped).unwrap_or(false)
}

/// Build the view from the seats directory.
pub fn seats_view(seats_dir: &Path) -> SeatsView {
    let (seats, load_errors) = crate::seat_file::load_seat_definitions(seats_dir);
    let mut errors: Vec<String> = load_errors
        .iter()
        .map(|(path, error)| format!("{}: {error}", path.display()))
        .collect();
    // Read for the per-seat flags. An unreadable file is NAMED in the view's errors and the rows
    // show no overrides; treating it as "no settings" silently would show a seat the user turned
    // off as on.
    let settings = match SeatSettings::load(seats_dir) {
        Ok(settings) => settings,
        Err(error) => {
            errors.push(error);
            SeatSettings::default()
        }
    };
    let rows = seats
        .iter()
        .map(|seat| SeatRow {
            name: seat.name.clone(),
            command: crate::conductor::command_for(&seat.name).map(|command| format!("/{command}")),
            pipeline: crate::conductor::PIPELINE_SEATS.contains(&seat.name.as_str()),
            // A user-edited seat keeps its old file and may carry neither key. Fall back to the
            // SHIPPED seat's value rather than render a blank row.
            purpose: or_shipped(&seat.purpose, &seat.name, |s| &s.purpose),
            fires: or_shipped(&seat.fires, &seat.name, |s| &s.fires),
            // A seat file is not a choice, and a blank line is not Claude. The page fills this from the engine's store.
            brain: seat.brain.clone().unwrap_or_default(),
            model: (!seat.model.is_empty()).then(|| seat.model.clone()),
            limit: (!CONVERSATION_SEATS.contains(&seat.name.as_str()))
                .then(|| settings.limit(&seat.name).map(str::to_string).unwrap_or_else(|| file_limit(seats_dir, &seat.name))),
            runs_in_agent: crate::conductor::command_for(&seat.name).is_some()
                || crate::conductor::PIPELINE_SEATS.contains(&seat.name.as_str()),
            enabled: settings.is_enabled(&seat.name),
            deployable: crate::conductor::command_for(&seat.name).is_some(),
            // An override OR a hand-edited stance: Reset exists for both, and a row that only
            // counted overrides left the edited stance with no way to reach it.
            customised: settings.is_customised(&seat.name) || stance_edited(seats_dir, &seat.name),
            changes_code: seat.changes_code,
        })
        .collect();
    errors.sort();
    SeatsView {
        seats: rows,
        errors,
        acp_brains: Vec::new(),
        missing_adapters: Vec::new(),
        configurations: Vec::new(),
        current: None,
        changed: false,
    }
}

/// What the view asks for. One variant per setting, so a request cannot name two at once.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "setting", rename_all = "camelCase")]
pub enum SeatChange {
    Enabled { value: bool },
    /// Setting 3 — the brain a hire of this seat starts, and the model asked of it (`None` = the
    /// brain's own default). The view sends this only after a test run through it answered.
    Brain { brain: String, model: Option<String> },
    /// The context size at which a hire of this seat is replaced, one of [`LIMITS`].
    Limit { value: String },
    /// Setting 4 — drop the overrides and take this build's seat.
    Reset,
    /// Setting 5 — where the seat sits in the workflow (28h, D51). Checked as a whole tree before it
    /// is stored: a placement that would make the engine refuse the tree is refused here, with the
    /// engine's own reasons.
    Workflow {
        parent: String,
        role: String,
        #[serde(rename = "escalatesTo", default)]
        escalates_to: Option<String>,
    },
    /// Setting 5 taken back to the signed place.
    WorkflowDefault,
}

/// The one door settings change through. Validates before it writes: a seat name that matches
/// no seat file is REFUSED rather than stored, because a typo would otherwise create an entry
/// that governs nothing and reads as a setting.
pub fn change_seat(
    seats_dir: &Path,
    seat_name: &str,
    change: SeatChange,
) -> Result<(), String> {
    let (seats, _) = crate::seat_file::load_seat_definitions(seats_dir);
    if !seats.iter().any(|s| s.name == seat_name) {
        return Err(format!("no seat named '{seat_name}'"));
    }
    match change {
        SeatChange::Reset => {
            reset_to_shipped(seats_dir, seat_name)?;
            // `reset_to_shipped` removes the seat file so the materialization pass can re-seed
            // it. Run that pass now: otherwise the seat is absent from the view, and from the
            // next deploy's input, until something else happens to run it.
            crate::conductor::materialize_seats(seats_dir).map(|_| ())
        }
        SeatChange::Limit { value } => {
            if CONVERSATION_SEATS.contains(&seat_name) {
                return Err(format!("'{seat_name}' is a conversation; it is not replaced"));
            }
            if !LIMITS.contains(&value.as_str()) {
                return Err(format!("'{value}' is not a size (known: {})", LIMITS.join(", ")));
            }
            let mut settings = SeatSettings::load(seats_dir)?;
            // Kept as chosen, the default included, so the line in the seat file follows the choice.
            settings.set_limit(seat_name, Some(value));
            settings.save(seats_dir)
        }
        SeatChange::Enabled { value } => {
            let mut settings = SeatSettings::load(seats_dir)?;
            settings.set_enabled(seat_name, value);
            settings.save(seats_dir)?;
            // C11-6: into the seat file NOW, for the same reason as the brain below — the file is
            // what the scheduler and a hire read, and an off switch that waited for the next
            // deploy would show the seat as off while a hire could still start it.
            crate::conductor::materialize_seats(seats_dir).map(|_| ())
        }
        SeatChange::Brain { brain, model } => {
            if !crate::brains::HIRABLE.contains(&brain.as_str()) {
                return Err(format!(
                    "'{brain}' is not a brain a hire can start (known: {})",
                    crate::brains::HIRABLE.join(", ")
                ));
            }
            if model.as_deref().is_some_and(|m| m.trim().is_empty()) {
                return Err("an empty model name is not a model; leave it out for the default".into());
            }
            let mut settings = SeatSettings::load(seats_dir)?;
            settings.set_brain(seat_name, brain, model);
            settings.save(seats_dir)?;
            // The opt-in a cursor hire still checks lives in the seat file. The brain and model a hire
            // starts on are the engine's stored choice, which the studio writes through the brains tool.
            crate::conductor::materialize_seats(seats_dir).map(|_| ())
        }
        SeatChange::Workflow { parent, role, escalates_to } => {
            let mut settings = SeatSettings::load(seats_dir)?;
            settings.set_workflow(
                seat_name,
                Workflow { parent, role, escalates_to: escalates_to.filter(|e| !e.trim().is_empty()) },
            );
            let refusals = crate::workflow::refusals(seats_dir, &settings);
            if !refusals.is_empty() {
                return Err(format!("the engine would refuse this tree: {}", refusals.join("; ")));
            }
            settings.save(seats_dir)?;
            crate::conductor::materialize_seats(seats_dir).map(|_| ())
        }
        SeatChange::WorkflowDefault => {
            let mut settings = SeatSettings::load(seats_dir)?;
            settings.clear_workflow(seat_name);
            settings.save(seats_dir)?;
            // The three lines leave the file too, whoever wrote it: a seat file the person edited is
            // kept by the deploy as it is, and would otherwise go on moving the seat after the
            // setting says it is back in its signed place.
            let file = seats_dir.join(format!("{seat_name}.md"));
            if let Ok(text) = fs::read_to_string(&file) {
                let stripped = without_workflow_lines(&text);
                if stripped != text {
                    fs::write(&file, stripped)
                        .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
                }
            }
            crate::conductor::materialize_seats(seats_dir).map(|_| ())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir(tag: &str) -> TestDir {
        TestDir::new(&format!("jw-seat-settings-{tag}"))
    }

    #[test]
    fn an_absent_file_is_the_default_and_not_an_error() {
        let dir = tempdir("absent");
        let settings = SeatSettings::load(&dir).unwrap();
        assert_eq!(settings, SeatSettings::default());
        // and the defaults are the SHIPPED behaviour, not "off"
        assert!(settings.is_enabled("architect"));
        assert!(!settings.is_customised("architect"));
    }

    #[test]
    fn a_corrupt_file_is_an_error_rather_than_empty_settings() {
        // Treating it as empty would silently RE-ENABLE a seat the user turned off, which is
        // the failure this branch exists to prevent.
        let dir = tempdir("corrupt");
        fs::write(dir.join(SETTINGS_FILE), "{ not json").unwrap();
        let err = SeatSettings::load(&dir).unwrap_err();
        assert!(err.contains("not readable settings"), "{err}");
    }

    #[test]
    fn the_settings_survive_a_redeploy() {
        // C11's clause, and the thing the whole design is for. A redeploy is
        // `materialize_seats`, which rewrites the seat FILES; the settings must be untouched
        // by it because it never writes their file.
        let dir = tempdir("survive");
        let seats = dir.join("seats");
        crate::conductor::materialize_seats(&seats).unwrap();

        let mut settings = SeatSettings::load(&seats).unwrap();
        settings.set_enabled("profiler", false);
        settings.save(&seats).unwrap();

        // THE REDEPLOY.
        crate::conductor::materialize_seats(&seats).unwrap();

        let after = SeatSettings::load(&seats).unwrap();
        assert!(!after.is_enabled("profiler"), "setting 1 must survive");
        // setting 4 is the inverse and is tested below; what survives here is that a reset
        // has something to clear.
        assert!(after.is_customised("profiler"));
    }

    #[test]
    fn a_settings_file_that_merely_mentions_a_seat_changes_nothing() {
        let dir = tempdir("mention");
        fs::write(
            dir.join(SETTINGS_FILE),
            r#"{"seats":{"architect":{}}}"#,
        )
        .unwrap();
        let settings = SeatSettings::load(&dir).unwrap();
        assert!(settings.is_enabled("architect"));
        assert!(!settings.is_customised("architect"));
    }

    #[test]
    fn an_empty_override_is_not_written_back() {
        let dir = tempdir("empty");
        let mut settings = SeatSettings::default();
        settings.set_enabled("architect", false);
        settings.clear("architect");
        settings.save(&dir).unwrap();
        let body = fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap();
        assert!(!body.contains("architect"), "{body}");
    }

    #[test]
    fn reset_drops_the_overrides_and_backs_the_stance_up_before_removing_it() {
        let dir = tempdir("reset");
        let seats = dir.join("seats");
        crate::conductor::materialize_seats(&seats).unwrap();

        let mut settings = SeatSettings::load(&seats).unwrap();
        settings.set_enabled("profiler", false);
        settings.save(&seats).unwrap();
        let edited = seats.join("profiler.md");
        fs::write(&edited, "---\nname: profiler\n---\nmy own words\n").unwrap();

        reset_to_shipped(&seats, "profiler").unwrap();

        assert!(
            !SeatSettings::load(&seats).unwrap().is_customised("profiler"),
            "the overrides are gone"
        );
        assert!(!edited.exists(), "the edited stance is removed so a redeploy re-seeds it");
        assert_eq!(
            fs::read_to_string(seats.join("profiler.md.pre-reset")).unwrap(),
            "---\nname: profiler\n---\nmy own words\n",
            "and it is BACKED UP first — a reset is the one path that knowingly discards work"
        );

        // The redeploy that completes the reset.
        crate::conductor::materialize_seats(&seats).unwrap();
        assert!(edited.exists(), "the shipped stance is back");
        assert!(fs::read_to_string(&edited).unwrap().contains("profiler"));
    }

    /// 28h D58 (c): the size a hire is replaced at is in the seat file the hire reads; an auditor has none unless one is chosen.
    #[test]
    fn the_chosen_replacement_size_is_written_into_the_seat_file() {
        let dir = TestDir::new("jw-seat-settings-replace-at");
        crate::conductor::materialize_seats(&dir).unwrap();
        let read = |seat: &str| fs::read_to_string(dir.join(format!("{seat}.md"))).unwrap();
        let limit_of = |seat: &str| seats_view(&dir).seats.iter().find(|row| row.name == seat).unwrap().limit.clone();
        assert!(read("spec-auditor").contains("\nreplace_at: none\n"));
        assert_eq!(limit_of("spec-auditor").as_deref(), Some("none"));
        assert_eq!(limit_of("developer").as_deref(), Some("256k"));
        assert_eq!(limit_of("tester").as_deref(), Some("512k"));

        change_seat(&dir, "tester", SeatChange::Limit { value: "256k".into() }).unwrap();
        crate::conductor::materialize_seats(&dir).unwrap();
        assert!(read("tester").contains("\nreplace_at: 256k\n"), "{}", read("tester"));
        fs::write(dir.join("tester.md"), format!("{}\nmy own note\n", read("tester"))).unwrap();

        change_seat(&dir, "tester", SeatChange::Limit { value: "512k".into() }).unwrap();
        crate::conductor::materialize_seats(&dir).unwrap();

        assert_eq!(read("tester").matches("replace_at:").count(), 1, "replaced, not appended");
        assert!(read("tester").contains("\nreplace_at: 512k\n") && read("tester").contains("my own note"));
        change_seat(&dir, "spec-auditor", SeatChange::Limit { value: "768k".into() }).unwrap();
        crate::conductor::materialize_seats(&dir).unwrap();
        assert!(read("spec-auditor").contains("\nreplace_at: 768k\n") && !read("spec-auditor").contains("replace_at: none"));
        assert_eq!(limit_of("spec-auditor").as_deref(), Some("768k"));
    }

    #[test]
    fn reset_is_safe_on_a_seat_that_was_never_customised() {
        let dir = tempdir("reset-clean");
        let seats = dir.join("seats");
        crate::conductor::materialize_seats(&seats).unwrap();
        reset_to_shipped(&seats, "report").unwrap();
        crate::conductor::materialize_seats(&seats).unwrap();
        assert!(seats.join("report.md").exists());
    }

    #[test]
    fn a_seat_deploys_unless_it_is_off() {
        let mut settings = SeatSettings::default();
        assert!(settings.deploys("architect"), "a seat nobody has an opinion about is written for every client");
        settings.set_enabled("architect", false);
        assert!(!settings.deploys("architect"));
        assert!(settings.deploys("debugger"), "and one seat's setting never reaches another's");
    }

    /// 28h z59: a settings file an earlier version wrote, with a `clients` list in it, still loads, and the list decides nothing.
    #[test]
    fn a_stored_clients_list_from_an_earlier_version_is_ignored() {
        let dir = tempdir("old-clients");
        fs::write(dir.join(SETTINGS_FILE), r#"{"seats":{"architect":{"clients":["cursor"]}}}"#).unwrap();
        let settings = SeatSettings::load(&dir).unwrap();
        assert!(settings.deploys("architect"));
        assert!(!settings.is_customised("architect"), "a list that decides nothing is not a customisation");
    }

    fn seeded(tag: &str) -> TestDir {
        let dir = tempdir(tag).child("seats");
        crate::conductor::materialize_seats(&dir).unwrap();
        dir
    }

    /// C11-6: switching a seat OFF reaches the seat FILE at once — the file the scheduler and the
    /// engine's hire read — as this app's own writing, so the seat still receives shipped updates;
    /// switching it back on takes the line out.
    #[test]
    fn switching_a_seat_off_writes_it_into_the_seat_file_every_reader_opens() {
        let dir = seeded("off-into-file");
        change_seat(&dir, "pm", SeatChange::Enabled { value: false }).unwrap();
        let file = fs::read_to_string(dir.join("pm.md")).unwrap();
        assert!(file.contains("\nenabled: false\n"), "the off switch is in the file: {file}");
        let (seats, errors) = crate::seat_file::load_seat_definitions(&dir);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!seats.iter().find(|s| s.name == "pm").unwrap().enabled, "and a reader sees it");

        let again = crate::conductor::materialize_seats(&dir).unwrap();
        assert!(!again.shadowed.contains(&"pm.md".to_string()), "still this app's writing: {again:?}");

        change_seat(&dir, "pm", SeatChange::Enabled { value: true }).unwrap();
        let file = fs::read_to_string(dir.join("pm.md")).unwrap();
        assert!(!file.contains("enabled:"), "on again: the line is gone, not flipped: {file}");
    }

    /// Sprint 28h S12: a seat file carrying the engine's optional `schedule_gate:` is a seat the
    /// view shows with no error, and the app's own rewrite of the file (the off switch) keeps the line.
    #[test]
    fn a_seat_carrying_a_schedule_gate_shows_in_the_view_with_no_error_and_keeps_the_line() {
        let dir = seeded("gate-in-view");
        let path = dir.join("pm.md");
        let shipped = fs::read_to_string(&path).unwrap();
        let with_gate = shipped.replacen(
            "\nname: pm\n",
            "\nname: pm\nschedule_gate: get_diagnostics {\"severity\": \"error\"}\n",
            1,
        );
        assert_ne!(with_gate, shipped, "the fixture line went in");
        fs::write(&path, &with_gate).unwrap();

        let view = seats_view(&dir);
        assert!(view.errors.is_empty(), "the key is not an unknown key to the view: {:?}", view.errors);
        assert!(view.seats.iter().any(|s| s.name == "pm"), "and the seat is listed");

        change_seat(&dir, "pm", SeatChange::Enabled { value: false }).unwrap();
        let file = fs::read_to_string(&path).unwrap();
        assert!(file.contains("\nschedule_gate: get_diagnostics {\"severity\": \"error\"}\n"), "{file}");
        assert!(seats_view(&dir).errors.is_empty());
    }

    /// The brain choice reaches the one place a hire reads — the seat FILE — and does so as this
    /// app's own writing, so the seat keeps receiving shipped updates; Reset takes it back out.
    #[test]
    fn a_chosen_brain_is_written_into_the_seat_file_the_hire_reads_and_reset_removes_it() {
        let dir = seeded("brain-into-file");
        change_seat(&dir, "pm", SeatChange::Brain {
            brain: "codex".into(),
            model: None,
        })
        .unwrap();
        let file = fs::read_to_string(dir.join("pm.md")).unwrap();
        assert!(file.contains("\nbrain: codex\n"), "the hire reads this line: {file}");
        assert!(!file.contains("\nmodel:"), "no model was chosen, so none is written");

        let row = seats_view(&dir).seats.into_iter().find(|s| s.name == "pm").unwrap();
        assert_eq!((row.brain.as_str(), row.model.as_deref()), ("codex", None));
        assert!(row.customised, "a chosen brain is a customisation Reset can undo");

        // A redeploy keeps it, and does NOT report the seat as edited by the user: the choice is
        // part of what this app wrote, so shipped stance updates keep reaching the seat.
        let again = crate::conductor::materialize_seats(&dir).unwrap();
        assert!(!again.shadowed.contains(&"pm.md".to_string()), "{again:?}");
        assert!(fs::read_to_string(dir.join("pm.md")).unwrap().contains("\nbrain: codex\n"));

        // A model goes with the brain it was tested on.
        change_seat(&dir, "pm", SeatChange::Brain {
            brain: "claude-code".into(),
            model: Some("sonnet".into()),
        })
        .unwrap();
        let file = fs::read_to_string(dir.join("pm.md")).unwrap();
        assert!(file.contains("\nbrain: claude-code\nmodel: sonnet\n"), "{file}");
        assert_eq!(file.matches("brain:").count(), 1, "replaced, not appended");

        change_seat(&dir, "pm", SeatChange::Reset).unwrap();
        let file = fs::read_to_string(dir.join("pm.md")).unwrap();
        assert!(!file.contains("brain:") && !file.contains("\nmodel:"), "reset takes this build's seat: {file}");
    }

    /// S16-37. The engine refuses a hire on a brain whose writes are held only by an instruction
    /// (cursor) unless the seat's file says `accepts_uncontained_writes: true`. Choosing that brain
    /// in this view IS the user's word, so the line is written with it — and only with it: a stale
    /// opt-in must not outlive the choice that gave it.
    #[test]
    fn choosing_a_brain_held_only_by_an_instruction_writes_the_opt_in_the_hire_checks() {
        let dir = seeded("brain-opt-in");
        change_seat(&dir, "pm", SeatChange::Brain { brain: "cursor".into(), model: None })
            .unwrap();
        let file = fs::read_to_string(dir.join("pm.md")).unwrap();
        assert!(
            file.contains("\nbrain: cursor\naccepts_uncontained_writes: true\n"),
            "the hire reads this line, beside the brain it belongs to: {file}"
        );

        // A redeploy keeps it exactly once.
        crate::conductor::materialize_seats(&dir).unwrap();
        let file = fs::read_to_string(dir.join("pm.md")).unwrap();
        assert_eq!(file.matches("accepts_uncontained_writes:").count(), 1, "{file}");

        // Switching to a brain a mechanism contains removes it again.
        change_seat(&dir, "pm", SeatChange::Brain { brain: "codex".into(), model: None })
            .unwrap();
        let file = fs::read_to_string(dir.join("pm.md")).unwrap();
        assert!(file.contains("\nbrain: codex\n"), "{file}");
        assert!(!file.contains("accepts_uncontained_writes"), "no stale opt-in: {file}");
    }

    /// The strip matters on the path that starts from an EXISTING file (an edited seat whose
    /// brain is being changed), where a line left by an earlier choice is really there.
    #[test]
    fn choosing_a_brain_replaces_an_existing_opt_in_instead_of_keeping_or_doubling_it() {
        let existing = "---\nname: pm\nbrain: cursor\naccepts_uncontained_writes: true\ntools: []\n---\nbody\n";

        let to_codex = seat_file_content(existing, Some(("codex", None)), true, None, None);
        assert!(!to_codex.contains("accepts_uncontained_writes"), "stale opt-in kept: {to_codex}");
        assert!(to_codex.contains("\nbrain: codex\n"), "{to_codex}");

        let to_cursor = seat_file_content(existing, Some(("cursor", None)), true, None, None);
        assert_eq!(to_cursor.matches("accepts_uncontained_writes:").count(), 1, "doubled: {to_cursor}");
        assert_eq!(seat_file_content(&to_cursor, Some(("cursor", None)), true, None, None), to_cursor,
            "applying it twice changes nothing");
    }

    #[test]
    fn a_brain_no_hire_can_start_is_refused_and_nothing_is_written() {
        let dir = seeded("brain-refused");
        let before = fs::read_to_string(dir.join("pm.md")).unwrap();
        let refused = change_seat(&dir, "pm", SeatChange::Brain { brain: "grok".into(), model: None });
        assert!(refused.unwrap_err().contains("not a brain a hire can start"));
        assert_eq!(fs::read_to_string(dir.join("pm.md")).unwrap(), before);
    }

    #[test]
    fn the_view_has_one_row_per_shipped_seat_read_from_the_files() {
        let dir = seeded("view-rows");
        let view = seats_view(&dir);
        assert!(view.errors.is_empty(), "{:?}", view.errors);
        assert_eq!(view.seats.len(), crate::conductor::EMBEDDED_SEATS.len());

        let architect = view.seats.iter().find(|s| s.name == "architect").unwrap();
        assert!(!architect.purpose.is_empty() && !architect.fires.is_empty());
        assert!(architect.enabled && !architect.customised);

        // The command a person types is carried with its slash, read from COMMAND_MAP — the
        // seat's NAME is not what anyone types.
        assert_eq!(architect.command.as_deref(), Some("/refactor"));
        assert!(!architect.pipeline);
        // A /sprint seat has no command and says where it runs instead; a hired helper has a word of its own, since a
        // person may call the project manager directly (his ruling of 2026-11-05).
        let auditor = view.seats.iter().find(|s| s.name == "spec-auditor").unwrap();
        assert!(auditor.command.is_none() && auditor.pipeline);
        let pm = view.seats.iter().find(|s| s.name == "pm").unwrap();
        assert_eq!(pm.command.as_deref(), Some("/pm"));
        assert!(!pm.pipeline);

        // A typed seat and a /sprint seat run on the caller's agent when called, a hired helper included now that
        // it has a word. Old assertion: architect.brain and pm.brain were "claude-code", filled in because the
        // file named none. A blank is not a choice, so the row says nothing until the engine's store has one.
        assert!(architect.runs_in_agent && auditor.runs_in_agent && pm.runs_in_agent);
        assert_eq!(architect.brain, "");
        assert_eq!(pm.brain, "");
        assert!(architect.model.is_none() && pm.model.is_none());
    }

    #[test]
    fn a_change_shows_in_the_view_and_a_reset_takes_it_back() {
        let dir = seeded("view-change");
        let shipped = seats_view(&dir)
            .seats.into_iter().find(|s| s.name == "debugger").unwrap();

        change_seat(&dir, "debugger", SeatChange::Enabled { value: false }).unwrap();

        let changed = seats_view(&dir)
            .seats.into_iter().find(|s| s.name == "debugger").unwrap();
        assert!(!changed.enabled);
        assert!(changed.customised);

        // Reset: back to the shipped row, the seat is still THERE (the file was re-seeded),
        // and no other seat was touched.
        change_seat(&dir, "debugger", SeatChange::Reset).unwrap();
        let reset = seats_view(&dir);
        let after = reset.seats.iter().find(|s| s.name == "debugger").expect("seat survives a reset");
        assert_eq!(*after, shipped);
        assert_eq!(reset.seats.len(), crate::conductor::EMBEDDED_SEATS.len());
    }

    #[test]
    fn a_reset_restores_a_stance_the_user_edited() {
        let dir = seeded("view-reset-stance");
        let file = dir.join("debugger.md");
        let shipped = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("{shipped}\nMY OWN EDIT\n")).unwrap();

        change_seat(&dir, "debugger", SeatChange::Reset).unwrap();

        assert_eq!(fs::read_to_string(&file).unwrap(), shipped, "the shipped stance is back");
        assert!(
            fs::read_to_string(dir.join("debugger.md.pre-reset")).unwrap().contains("MY OWN EDIT"),
            "and the edit was backed up rather than destroyed"
        );
    }

    #[test]
    fn an_unknown_seat_is_refused_and_writes_nothing() {
        let dir = seeded("view-refuse");
        let settings_file = dir.join(SETTINGS_FILE);
        assert!(!settings_file.exists(), "control: nothing written yet");

        let ghost = change_seat(&dir, "nonesuch", SeatChange::Enabled { value: false });
        assert!(ghost.unwrap_err().contains("no seat named"));

        assert!(!settings_file.exists(), "the refusal left no trace");
    }

    #[test]
    fn a_corrupt_settings_file_is_named_in_the_view() {
        let dir = seeded("view-corrupt");
        fs::write(dir.join(SETTINGS_FILE), "{ not json").unwrap();
        let view = seats_view(&dir);
        assert!(view.errors.iter().any(|e| e.contains(SETTINGS_FILE)), "{:?}", view.errors);
        assert_eq!(view.seats.len(), crate::conductor::EMBEDDED_SEATS.len(), "the seats still list");
    }

    /// The seats view is a Rust model read by TypeScript, and no test takes that path: the
    /// suite calls `change_seat` with enum values and never through JSON. A renamed tag or a
    /// snake_case key would pass every other test and fail only in a running window. This pins
    /// the exact payloads `tauri.ts` sends and the exact keys `SeatsView.svelte` reads.
    #[test]
    fn the_wire_shape_is_what_the_front_end_sends_and_reads() {
        let sent = |json: &str| serde_json::from_str::<SeatChange>(json).unwrap();
        assert_eq!(sent(r#"{"setting":"enabled","value":false}"#), SeatChange::Enabled { value: false });
        assert_eq!(sent(r#"{"setting":"reset"}"#), SeatChange::Reset);

        let dir = seeded("view-wire");
        let value = serde_json::to_value(seats_view(&dir)).unwrap();
        assert!(value["errors"].is_array() && value.get("clients").is_none(), "the view offers no client choice");
        let row = &value["seats"][0];
        for key in [
            "name", "command", "pipeline", "purpose", "fires", "brain", "model", "runsInAgent",
            "enabled", "customised", "deployable",
        ] {
            assert!(row.get(key).is_some(), "the view reads `{key}` and the row does not carry it");
        }
        // And what the view must NOT be handed, because no person decides anything with it.
        for gone in ["tools", "gates", "schedule", "clients"] {
            assert!(row.get(gone).is_none(), "the row still carries `{gone}`, which no one acts on");
        }
    }

    #[test]
    fn a_stance_the_user_edited_counts_as_customised_so_reset_is_reachable_for_it() {
        // The Reset button is shown only for a customised row. Customisation used to mean
        // "has a settings override", which left the case reset was DESIGNED for - a hand-edited
        // stance - with no way to reach it.
        let dir = seeded("view-edited-stance");
        let file = dir.join("debugger.md");
        let shipped = fs::read_to_string(&file).unwrap();
        let untouched = seats_view(&dir);
        assert!(
            !untouched.seats.iter().find(|s| s.name == "debugger").unwrap().customised,
            "control: a seat nobody touched is not customised"
        );

        fs::write(&file, format!("{shipped}\nMY OWN EDIT\n")).unwrap();
        let edited = seats_view(&dir);
        assert!(edited.seats.iter().find(|s| s.name == "debugger").unwrap().customised);
    }

    #[test]
    fn reset_recovers_from_a_corrupt_settings_file_instead_of_failing_on_it() {
        // A view that reports a corrupt settings file must also be able to FIX it. Reset used to
        // load the file first and fail on it, so the one remedy the view offers was refused by
        // exactly the condition it was shown for.
        let dir = seeded("view-reset-corrupt");
        fs::write(dir.join(SETTINGS_FILE), "{ not json").unwrap();

        change_seat(&dir, "debugger", SeatChange::Reset).unwrap();

        assert!(SeatSettings::load(&dir).is_ok(), "the settings file is readable again");
        assert!(
            fs::read_to_string(dir.join(format!("{SETTINGS_FILE}.pre-reset"))).unwrap().contains("not json"),
            "and the corrupt content was kept, not destroyed"
        );
    }

    #[test]
    fn a_seat_file_without_the_new_keys_still_shows_what_the_seat_is_for() {
        // A user-edited (shadowed) seat keeps its old file and loads with empty purpose/fires.
        // The row falls back to the SHIPPED seat's values rather than rendering blank.
        let dir = seeded("view-fallback");
        let file = dir.join("debugger.md");
        let stripped: String = fs::read_to_string(&file)
            .unwrap()
            .lines()
            .filter(|l| !l.starts_with("purpose:") && !l.starts_with("fires:"))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&file, stripped + "\n").unwrap();

        let row = seats_view(&dir)
            .seats.into_iter().find(|s| s.name == "debugger").unwrap();
        assert!(!row.purpose.is_empty() && !row.fires.is_empty(), "{row:?}");
    }

    #[test]
    fn only_a_seat_with_a_command_can_be_turned_off() {
        // A driven seat writes no command file, so "off" would remove nothing. The row says so
        // and the view offers the toggle only where it does something.
        let dir = seeded("view-deployable");
        let view = seats_view(&dir);
        assert!(view.seats.iter().find(|s| s.name == "architect").unwrap().deployable);
        assert!(!view.seats.iter().find(|s| s.name == "spec-auditor").unwrap().deployable);
    }
}
