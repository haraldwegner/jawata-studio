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

/// The seats that are a conversation of their own: nobody hires them, so none is replaced. Their size is where the conversation compacts
/// (28h-bugfixes D3), none until the person chooses one; the engine gives it to that conversation's own process.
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
    /// The person's word that a hire of this seat may run on a brain whose writes only an instruction holds
    /// (`brains::HELD_BY_AN_INSTRUCTION`); it goes with choosing such a brain and leaves with it (S16-37). The engine lays it over
    /// the role text as `accepts_uncontained_writes: true` (28h-bugfixes D1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accepts_uncontained_writes: Option<bool>,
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
        self.enabled.is_none()
            && self.brain.is_none()
            && self.workflow.is_none()
            && self.replace_at.is_none()
            && self.accepts_uncontained_writes.is_none()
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

    /// Setting 3, read: the chosen brain and, if any, the model asked of it. Only tests read it: since 28h-bugfixes D1 the studio writes
    /// the choice into no role text, and the engine reads it from the settings file itself.
    #[cfg(test)]
    pub fn brain(&self, seat_name: &str) -> Option<(&str, Option<&str>)> {
        let o = self.seats.get(seat_name)?;
        o.brain.as_deref().map(|b| (b, o.model.as_deref()))
    }

    /// Set setting 3. The model goes with the brain it was tested on, so choosing a brain without
    /// a model clears any model chosen for a previous brain.
    pub fn set_brain(&mut self, seat_name: &str, brain: String, model: Option<String>) {
        let entry = self.entry(seat_name);
        // S16-37: choosing a brain only an instruction holds IS the person's word that it may write; any other brain drops it.
        entry.accepts_uncontained_writes = crate::brains::HELD_BY_AN_INSTRUCTION.contains(&brain.as_str()).then_some(true);
        entry.brain = Some(brain);
        entry.model = model;
    }

    /// Take the chosen brain and model back, leaving the seat's other settings alone.
    pub fn clear_brain(&mut self, seat_name: &str) {
        if let Some(entry) = self.seats.get_mut(seat_name) {
            entry.brain = None;
            entry.model = None;
            entry.accepts_uncontained_writes = None;
        }
    }

    /// 28h-bugfixes D1 and row C27-41: the settings an earlier build of this app wrote INTO a role text, moved into this file
    /// once. A line is taken only where the text's value differs from the shipped text's own and this file holds nothing for
    /// that setting yet, so a shipped line is never mistaken for a choice and a choice made since is never overwritten.
    /// Answers whether anything was taken.
    pub fn adopt_lines_of(&mut self, seat_name: &str, text: &str, shipped: &str) -> bool {
        let deployed = app_lines(text);
        let shipped_lines = app_lines(shipped);
        let chosen = |key: &str| deployed.get(key).filter(|value| shipped_lines.get(key) != Some(*value)).cloned();
        let mut taken = false;
        let current = self.seats.get(seat_name).cloned().unwrap_or_default();
        if current.brain.is_none() {
            if let Some(brain) = chosen("brain") {
                let model = deployed.get("model").cloned();
                self.set_brain(seat_name, brain, model);
                taken = true;
            }
        }
        if current.enabled.is_none() && chosen("enabled").as_deref() == Some("false") {
            self.set_enabled(seat_name, false);
            taken = true;
        }
        if current.replace_at.is_none() {
            if let Some(limit) = chosen("replace_at").filter(|limit| LIMITS.contains(&limit.as_str())) {
                self.set_limit(seat_name, Some(limit));
                taken = true;
            }
        }
        if current.workflow.is_none() && (chosen("parent").is_some() || chosen("role").is_some()) {
            if let (Some(parent), Some(role)) = (deployed.get("parent"), deployed.get("role")) {
                let escalates_to = deployed.get("escalates_to").cloned().filter(|e| !e.trim().is_empty());
                self.set_workflow(seat_name, Workflow { parent: parent.clone(), role: role.clone(), escalates_to });
                taken = true;
            }
        }
        taken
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

/// The frontmatter keys an earlier build of this app wrote into a role text itself (28h-bugfixes D1: no build writes them now; they
/// are read only to move them into the settings file, [`SeatSettings::adopt_lines_of`]): a chosen brain and model,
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
/// the release ships and the person may have edited. Only tests compare role files this way since 28h-bugfixes 1a M5, when
/// the app stopped writing role files on its own.
#[cfg(test)]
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

/// The settings lines a role text carries in its frontmatter ([`APP_LINE_KEYS`]), as key (without the colon) and value.
fn app_lines(content: &str) -> BTreeMap<String, String> {
    let mut lines = BTreeMap::new();
    let mut fences = 0;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "---" {
            fences += 1;
        } else if fences == 1 {
            if let Some(key) = APP_LINE_KEYS.iter().find(|key| trimmed.starts_with(*key)) {
                lines.insert(key.trim_end_matches(':').to_string(), trimmed[key.len()..].trim().to_string());
            }
        }
    }
    lines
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
/// the seat file's `command:`, from the settings sidecar — and nothing is carried as a copy, so a seat
/// whose model or purpose change makes the row change with it.
///
/// ONLY WHAT A PERSON DECIDES WITH. Harald, 2026-10-12, on the 4.4.0 view: *"What could be
/// interesting from human perspective in tools and gates? This is not at users discretion at
/// all."* — so a seat's gate classes and its schedule are not carried; its tool list is carried since 2026-12-10 (his words: *"I need the complete list what he needs that he can do his job"*). They stay
/// in the seat file, where the runner reads them; the view is for switching a seat on or off,
/// knowing what it does and how to call it, and (once jawata drives the brains) choosing its
/// brain.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SeatRow {
    pub name: String,
    /// The command a person types, with its slash (`/architect`), when the seat has one. His
    /// words: *"The seats' name is not architect but "/refactor" and this info is mandatory"*.
    pub command: Option<String>,
    /// True for the seats that run inside `/sprint` rather than on a command of their own.
    pub pipeline: bool,
    pub purpose: String,
    /// The short explanation a person reads of the seat, one line. Taken from the seat's file and, when the file has none, from the
    /// shipped seat of that name, as `purpose` is.
    pub about: String,
    /// The seat file's own `tools:` list exactly as written. A category entry such as `@editors` is kept as written; the engine expands it.
    pub tools: Vec<String>,
    pub fires: String,
    /// The agent program a HIRE of this seat starts — the engine's stored choice. Empty means nothing
    /// is stored. A seat file is not a choice, and a blank is not Claude.
    /// The view asks that program whether it is installed and logged in rather than trusting
    /// this string. Harald, 2026-10-12: *"No fake model names!"*
    pub brain: String,
    /// The model asked of that brain, when one was chosen — always a name a test run through the
    /// brain answered with. `None` = the brain's own default.
    pub model: Option<String>,
    /// One of [`LIMITS`]: for a hired seat the context size at which a hire of it is replaced, for main and btw the size at which the
    /// conversation compacts ("none" until one is chosen, 28h-bugfixes D3). Always present; kept optional for the page's older readers.
    pub limit: Option<String>,
    /// True for a seat a person calls by command or inside `/sprint`: typed, it runs on whichever
    /// agent it is called from, and `brain` applies only when another seat hires it.
    pub runs_in_agent: bool,
    pub enabled: bool,
    /// Whether this seat has a command a deploy writes. A driven seat has none, so turning it
    /// off would remove nothing; the view offers the toggle only where it does something.
    pub deployable: bool,
    pub customised: bool,
    /// Whether this seat may change files: true exactly when its tools list holds an own editor (Edit, Write, MultiEdit, NotebookEdit or @editors). The view warns that a brain cannot be restricted from writing
    /// only on a seat that may not (28h z56); on a seat that edits files, writing is its job and nothing is said.
    pub edits_files: bool,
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
    /// 28h-bugfixes D1: the roles that run on the person's own text, in `own/`.
    #[serde(rename = "ownTexts")]
    pub own_texts: Vec<OwnText>,
    /// True when the seats folder holds no role file and loading it found no error (28h-bugfixes 1a.4).
    #[serde(rename = "nothingDeployed")]
    pub nothing_deployed: bool,
}

/// A role that runs on the person's own text (28h-bugfixes D1): the page names it, its date, and the tools this release's text of
/// the role lists that the own text does not, so a text that predates a tool is seen before a hire is refused it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OwnText {
    pub seat: String,
    pub date: String,
    pub missing_tools: Vec<String>,
}

/// The day a file was last written, `YYYY-MM-DD` in UTC; empty when the file system does not say.
fn day_of(path: &Path) -> String {
    let Some(secs) = fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
    else {
        return String::new();
    };
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The tools a role text's frontmatter `tools:` line lists.
fn tools_of(text: &str) -> Vec<String> {
    let mut fences = 0;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "---" {
            fences += 1;
        } else if fences == 1 {
            if let Some(list) = trimmed.strip_prefix("tools:") {
                return list.trim().trim_start_matches('[').trim_end_matches(']').split(',')
                    .map(|tool| tool.trim().to_string()).filter(|tool| !tool.is_empty()).collect();
            }
        }
    }
    Vec::new()
}

fn own_texts(seats_dir: &Path) -> Vec<OwnText> {
    let Ok(entries) = fs::read_dir(seats_dir.join(crate::conductor::OWN_FOLDER)) else {
        return Vec::new();
    };
    let mut texts: Vec<OwnText> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
        .map(|path| {
            let seat = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let own_tools = tools_of(&fs::read_to_string(&path).unwrap_or_default());
            let missing_tools = crate::conductor::EMBEDDED_SEATS
                .iter()
                .find(|(f, _)| *f == format!("{seat}.md"))
                .map(|(_, shipped)| tools_of(shipped).into_iter().filter(|tool| !own_tools.contains(tool)).collect())
                .unwrap_or_default();
            OwnText { seat, date: day_of(&path), missing_tools }
        })
        .collect();
    texts.sort_by(|a, b| a.seat.cmp(&b.seat));
    texts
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
    fs::read_to_string(seats_dir.join(&file))
        .map(|text| is_edited(&text, shipped, crate::conductor::guard_path_here().as_deref()))
        .unwrap_or(false)
}

/// Whether the disk text differs from the shipped text once the guard path is substituted (S4).
pub(crate) fn is_edited(on_disk: &str, shipped: &str, guard: Option<&str>) -> bool {
    crate::conductor::seat_text_here(shipped, guard) != on_disk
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
            command: crate::conductor::chat_command_for(&seat.name).map(|command| format!("/{command}")),
            pipeline: crate::conductor::PIPELINE_SEATS.contains(&seat.name.as_str()),
            // A user-edited seat keeps its old file and may carry neither key. Fall back to the
            // SHIPPED seat's value rather than render a blank row.
            purpose: or_shipped(&seat.purpose, &seat.name, |s| &s.purpose),
            about: or_shipped(&seat.about, &seat.name, |s| &s.about),
            tools: seat.tools.clone(),
            fires: or_shipped(&seat.fires, &seat.name, |s| &s.fires),
            // A seat file is not a choice, and a blank line is not Claude. The page fills this from the engine's store.
            brain: seat.brain.clone().unwrap_or_default(),
            model: (!seat.model.is_empty()).then(|| seat.model.clone()),
            limit: Some(settings.limit(&seat.name).map(str::to_string).unwrap_or_else(|| {
                if CONVERSATION_SEATS.contains(&seat.name.as_str()) { "none".to_string() } else { file_limit(seats_dir, &seat.name) }
            })),
            runs_in_agent: crate::conductor::command_for(&seat.name).is_some()
                || crate::conductor::PIPELINE_SEATS.contains(&seat.name.as_str()),
            enabled: settings.is_enabled(&seat.name),
            deployable: crate::conductor::command_for(&seat.name).is_some(),
            // An override OR a hand-edited stance: Reset exists for both, and a row that only
            // counted overrides left the edited stance with no way to reach it.
            customised: settings.is_customised(&seat.name) || stance_edited(seats_dir, &seat.name),
            edits_files: seat.edits_files(),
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
        own_texts: own_texts(seats_dir),
        nothing_deployed: seats.is_empty() && load_errors.is_empty(),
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
    /// 28h-bugfixes D1: the role leaves the person's own text, which is kept as a copy, and runs on this release's text.
    TakeRelease,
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
        SeatChange::TakeRelease => {
            let own = seats_dir.join(crate::conductor::OWN_FOLDER).join(format!("{seat_name}.md"));
            let text = fs::read_to_string(&own).map_err(|e| format!("'{seat_name}' runs on no own text ({e})"))?;
            crate::conductor::back_up(seats_dir, &format!("{seat_name}.md"), &text)?;
            fs::remove_file(&own).map_err(|e| format!("cannot remove {}: {e}", own.display()))
        }
        SeatChange::WorkflowDefault => {
            let mut settings = SeatSettings::load(seats_dir)?;
            settings.clear_workflow(seat_name);
            settings.save(seats_dir)?;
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

    /// 28h D58 (c) and 28h-bugfixes D1: the size a hire is replaced at is kept in the settings file, which the engine lays over the
    /// role text; the role text stays the release's. An auditor has none unless one is chosen.
    #[test]
    fn the_chosen_replacement_size_is_kept_in_the_settings_file_and_not_in_the_role_text() {
        let dir = TestDir::new("jw-seat-settings-replace-at");
        crate::conductor::materialize_seats(&dir).unwrap();
        let read = |seat: &str| fs::read_to_string(dir.join(format!("{seat}.md"))).unwrap();
        // The deploy writes the shipped text with the guard token replaced, so that is the text the file is compared with.
        let shipped = |seat: &str| {
            let raw = crate::conductor::EMBEDDED_SEATS.iter().find(|(f, _)| *f == format!("{seat}.md")).unwrap().1;
            crate::conductor::seat_text_here(raw, crate::conductor::guard_path_here().as_deref())
        };
        let limit_of = |seat: &str| seats_view(&dir).seats.iter().find(|row| row.name == seat).unwrap().limit.clone();
        assert_eq!(limit_of("spec-auditor").as_deref(), Some("none"));
        assert_eq!(limit_of("developer").as_deref(), Some("256k"));
        assert_eq!(limit_of("tester").as_deref(), Some("512k"));

        change_seat(&dir, "tester", SeatChange::Limit { value: "256k".into() }).unwrap();
        assert_eq!(SeatSettings::load(&dir).unwrap().limit("tester"), Some("256k"));
        assert_eq!(read("tester"), shipped("tester"), "the role text is the release's");
        assert_eq!(limit_of("tester").as_deref(), Some("256k"), "and the page shows the chosen size");

        change_seat(&dir, "spec-auditor", SeatChange::Limit { value: "768k".into() }).unwrap();
        assert_eq!(read("spec-auditor"), shipped("spec-auditor"));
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

    /// C11-6 and 28h-bugfixes D1: switching a seat off is kept in the settings file, which the engine lays over the role text
    /// every reader opens (its own test, `RoleDoorTest`); the role text stays the release's, and on again clears the setting.
    #[test]
    fn switching_a_seat_off_is_kept_in_the_settings_file_and_the_role_text_stays_the_releases() {
        let dir = seeded("off-into-settings");
        let shipped = |seat: &str| crate::conductor::EMBEDDED_SEATS.iter().find(|(f, _)| *f == format!("{seat}.md")).unwrap().1;
        change_seat(&dir, "pm", SeatChange::Enabled { value: false }).unwrap();
        assert!(!SeatSettings::load(&dir).unwrap().is_enabled("pm"), "the off switch is stored");
        assert_eq!(fs::read_to_string(dir.join("pm.md")).unwrap(), shipped("pm"), "the role text is the release's");
        assert!(!seats_view(&dir).seats.iter().find(|s| s.name == "pm").unwrap().enabled, "and the page shows it off");

        change_seat(&dir, "pm", SeatChange::Enabled { value: true }).unwrap();
        assert!(SeatSettings::load(&dir).unwrap().is_enabled("pm"));
    }

    /// Sprint 28h S12: a seat file carrying the engine's optional `schedule_gate:` is a seat the view shows with no error.
    /// Switching it off keeps no copy of the role file (28h-bugfixes 1a.4).
    #[test]
    fn a_seat_carrying_a_schedule_gate_shows_in_the_view_with_no_error() {
        let dir = seeded("gate-in-view");
        let path = dir.join("pm.md");
        let shipped = fs::read_to_string(&path).unwrap();
        let with_gate = shipped.replacen("\nname: pm\n", "\nname: pm\nschedule_gate: get_diagnostics {\"severity\": \"error\"}\n", 1);
        assert_ne!(with_gate, shipped, "the fixture line went in");
        fs::write(&path, &with_gate).unwrap();

        let view = seats_view(&dir);
        assert!(view.errors.is_empty(), "the key is not an unknown key to the view: {:?}", view.errors);
        assert!(view.seats.iter().any(|s| s.name == "pm"), "and the seat is listed");

        change_seat(&dir, "pm", SeatChange::Enabled { value: false }).unwrap();
        assert!(!dir.join("backups").exists(), "switching a seat off keeps no copy");
        assert!(seats_view(&dir).errors.is_empty());
    }

    /// 28h-bugfixes 1a.4: the page says nothing is deployed when the seats folder holds no role file and loading it found no error.
    #[test]
    fn an_empty_seats_folder_says_nothing_is_deployed() {
        let dir = tempdir("nothing-deployed").child("seats");
        fs::create_dir_all(&dir).unwrap();
        let empty = seats_view(&dir);
        assert!(empty.nothing_deployed, "an empty folder says nothing is deployed");
        assert!(empty.seats.is_empty() && empty.errors.is_empty(), "control: no seat and no load error: {:?}", empty.errors);

        crate::conductor::materialize_seats(&dir).unwrap();
        assert!(!seats_view(&dir).nothing_deployed, "a folder with role files does not say nothing is deployed");
    }

    /// The brain choice is kept in the settings file the engine lays over the role text (28h-bugfixes D1); the role text stays the
    /// release's; Reset takes the choice back out.
    #[test]
    fn a_chosen_brain_is_kept_in_the_settings_file_and_reset_removes_it() {
        let dir = seeded("brain-into-settings");
        let shipped = |seat: &str| crate::conductor::EMBEDDED_SEATS.iter().find(|(f, _)| *f == format!("{seat}.md")).unwrap().1;
        change_seat(&dir, "pm", SeatChange::Brain { brain: "codex".into(), model: None }).unwrap();
        assert_eq!(SeatSettings::load(&dir).unwrap().brain("pm"), Some(("codex", None)));
        assert_eq!(fs::read_to_string(dir.join("pm.md")).unwrap(), shipped("pm"), "the role text is the release's");
        let row = seats_view(&dir).seats.into_iter().find(|s| s.name == "pm").unwrap();
        assert!(row.customised, "a chosen brain is a customisation Reset can undo");

        change_seat(&dir, "pm", SeatChange::Brain { brain: "claude-code".into(), model: Some("sonnet".into()) }).unwrap();
        assert_eq!(SeatSettings::load(&dir).unwrap().brain("pm"), Some(("claude-code", Some("sonnet"))));

        change_seat(&dir, "pm", SeatChange::Reset).unwrap();
        assert_eq!(SeatSettings::load(&dir).unwrap().brain("pm"), None, "reset takes the choice back");
        assert_eq!(fs::read_to_string(dir.join("pm.md")).unwrap(), shipped("pm"));
    }

    /// S16-37. The engine refuses a hire on a brain whose writes are held only by an instruction (cursor) unless the role says
    /// `accepts_uncontained_writes: true`. Choosing that brain in this view IS the person's word, so it is stored with the choice,
    /// and only with it, and the engine lays it over the role text (28h-bugfixes D1).
    #[test]
    fn choosing_a_brain_held_only_by_an_instruction_stores_the_opt_in_the_hire_checks() {
        let dir = seeded("brain-opt-in");
        let opt_in = |dir: &Path| SeatSettings::load(dir).unwrap().seats.get("pm").and_then(|o| o.accepts_uncontained_writes);
        change_seat(&dir, "pm", SeatChange::Brain { brain: "cursor".into(), model: None }).unwrap();
        assert_eq!(opt_in(&dir), Some(true), "the word goes with the brain only an instruction holds");
        change_seat(&dir, "pm", SeatChange::Brain { brain: "codex".into(), model: None }).unwrap();
        assert_eq!(opt_in(&dir), None, "no stale opt-in for a brain a mechanism contains");
    }

    /// 28h-bugfixes 1a.4: the Seats page names every role that runs on the person's own text, and the tools this
    /// release's text lists that it lacks. Taking the release's text removes that own file and keeps the copy on disk.
    #[test]
    fn the_view_names_own_texts_and_take_the_releases_text_moves_one_back() {
        let dir = seeded("own-and-kept");
        fs::create_dir_all(dir.join("own")).unwrap();
        let own_pm = format!("{}\nmy own rule\n", fs::read_to_string(dir.join("pm.md")).unwrap());
        fs::write(dir.join("own").join("pm.md"), &own_pm).unwrap();
        fs::write(dir.join("own").join("chief-engineer.md"), "---\nname: chief-engineer\ntools: [lookup]\n---\nold\n").unwrap();

        let view = seats_view(&dir);
        let pm = view.own_texts.iter().find(|o| o.seat == "pm").expect("named as an own text");
        assert!(pm.missing_tools.is_empty(), "the pm's own text lists what the release's does: {:?}", pm.missing_tools);
        let older = view.own_texts.iter().find(|o| o.seat == "chief-engineer").expect("named");
        assert!(older.missing_tools.contains(&"hire".to_string()), "it lacks hire, which the release's text lists: {:?}", older.missing_tools);

        change_seat(&dir, "pm", SeatChange::TakeRelease).unwrap();
        assert!(!dir.join("own").join("pm.md").exists(), "the role runs on the release's text again");
        assert_eq!(fs::read_to_string(dir.join("backups").join("pm.md")).unwrap(), own_pm, "the copy TakeRelease keeps is the file on disk");
    }

    /// 28h-bugfixes 1a.4: kept copies are no longer part of the Seats view.
    #[test]
    fn the_seats_view_carries_no_kept_copies() {
        let dir = seeded("no-kept-copies");
        let backups = dir.join("backups");
        fs::create_dir_all(&backups).unwrap();
        fs::write(backups.join("pm.md"), "---\nname: pm\n---\na kept copy\n").unwrap();

        let value = serde_json::to_value(seats_view(&dir)).unwrap();
        assert!(value.get("backups").is_none(), "the view still carries kept copies");
    }

    /// 28h-bugfixes D1, row C27-41: settings an earlier build wrote into a role text move into the settings file once, and a
    /// line the shipped text carries itself is not mistaken for a choice.
    #[test]
    fn settings_an_earlier_build_wrote_into_a_role_text_move_into_the_settings_file() {
        let shipped = "---\nname: pm\nreplace_at: 256k\n---\nbody\n";
        let deployed = "---\nname: pm\nbrain: cursor\nmodel: fast\nenabled: false\nreplace_at: 256k\nparent: main\nrole: lead\n---\nbody\n";
        let mut settings = SeatSettings::default();

        assert!(settings.adopt_lines_of("pm", deployed, shipped), "something was taken");
        assert_eq!(settings.brain("pm"), Some(("cursor", Some("fast"))));
        assert!(!settings.is_enabled("pm"));
        assert_eq!(settings.limit("pm"), None, "the shipped text's own size is not a choice");
        assert_eq!(settings.workflow("pm").map(|w| (w.parent.as_str(), w.role.as_str())), Some(("main", "lead")));
        assert!(!settings.adopt_lines_of("pm", deployed, shipped), "a second pass takes nothing");

        let mut chosen_since = SeatSettings::default();
        chosen_since.set_brain("pm", "codex".into(), None);
        chosen_since.adopt_lines_of("pm", deployed, shipped);
        assert_eq!(chosen_since.brain("pm"), Some(("codex", None)), "a choice made since is not overwritten");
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

        // The command a person types is carried with its slash, read from the seat file's `command:` — the
        // seat's NAME is not what anyone types.
        assert_eq!(architect.command.as_deref(), Some("/architect"));
        assert!(!architect.pipeline);
        // A /sprint seat has no command and says where it runs instead; a hired helper may have a word of its own (the
        // consultant's `/consult`, his ruling of 2026-11-05), and the project manager has none since stage 2f.
        let auditor = view.seats.iter().find(|s| s.name == "spec-auditor").unwrap();
        assert!(auditor.command.is_none() && auditor.pipeline);
        let pm = view.seats.iter().find(|s| s.name == "pm").unwrap();
        assert!(pm.command.is_none() && !pm.pipeline);
        let consultant = view.seats.iter().find(|s| s.name == "consultant").unwrap();
        assert_eq!(consultant.command.as_deref(), Some("/consult"));

        // A typed seat and a /sprint seat run on the caller's agent when called, a hired helper with a word included.
        // Old assertion: architect.brain and pm.brain were "claude-code", filled in because the
        // file named none. A blank is not a choice, so the row says nothing until the engine's store has one.
        assert!(architect.runs_in_agent && auditor.runs_in_agent && consultant.runs_in_agent && !pm.runs_in_agent);
        assert_eq!(architect.brain, "");
        assert_eq!(pm.brain, "");
        assert!(architect.model.is_none() && pm.model.is_none());
    }

    /// Stage 2f W3: the release manager has a word of its own like any seat, `/release-manager`, and it is deployed; the typed
    /// `/release` is a command file of the chat that opens its order and is no seat's word. The pm has no word and no
    /// deployed page. (Before W3 this test pinned the opposite: `/release` shown and not deployable.)
    #[test]
    fn the_view_shows_the_release_managers_own_word_and_it_is_deployed() {
        let dir = seeded("view-chat-only");
        let view = seats_view(&dir);
        let release = view.seats.iter().find(|s| s.name == "release-manager").unwrap();
        assert_eq!(release.command.as_deref(), Some("/release-manager"));
        assert!(release.deployable, "the release manager's word is deployed like any seat's");
        assert!(release.runs_in_agent);
        let pm = view.seats.iter().find(|s| s.name == "pm").unwrap();
        assert!(pm.command.is_none());
        assert!(!pm.deployable);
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
            "enabled", "customised", "deployable", "about", "tools",
        ] {
            assert!(row.get(key).is_some(), "the view reads `{key}` and the row does not carry it");
        }
        // And what the view must NOT be handed, because no person decides anything with it.
        for gone in ["gates", "schedule", "clients"] {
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

    /// S3: the seats row carries the seat file's `about` line and its `tools` list as written.
    #[test]
    fn the_seat_row_carries_the_about_line_and_the_tools_as_written() {
        let dir = tempdir("row-about-tools").child("seats");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("probe.md"),
            "---\nname: probe\nmodel: m\ntools: [rename_symbol, Edit, @editors]\nabout: A dev writes code.\ngates: []\nttl_secs: 60\nmax_iterations: 1\ncost_budget_usd: 0.1\n---\nbody\n",
        )
        .unwrap();

        let view = seats_view(&dir);
        let row = serde_json::to_value(view.seats.iter().find(|s| s.name == "probe").expect("the probe row")).unwrap();
        assert_eq!(row["about"], "A dev writes code.", "{row}");
        assert_eq!(row["tools"], serde_json::json!(["rename_symbol", "Edit", "@editors"]), "{row}");
        assert!(row.get("editsFiles").is_some(), "{row}");
    }

    #[test]
    fn a_seat_row_says_edits_files_exactly_when_its_tools_list_holds_an_own_editor() {
        let dir = tempdir("row-edits-files").child("seats");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("probe.md"),
            "---\nname: probe\nmodel: m\ntools: [rename_symbol, @editors]\nabout: A dev writes code.\ngates: []\nttl_secs: 60\nmax_iterations: 1\ncost_budget_usd: 0.1\n---\nbody\n",
        )
        .unwrap();
        fs::write(
            dir.join("reader.md"),
            "---\nname: reader\nmodel: m\ntools: [compile_workspace]\nabout: A reader checks.\ngates: []\nttl_secs: 60\nmax_iterations: 1\ncost_budget_usd: 0.1\n---\nbody\n",
        )
        .unwrap();

        let view = seats_view(&dir);
        let row_of = |name: &str| serde_json::to_value(view.seats.iter().find(|s| s.name == name).expect("the seat row")).unwrap();

        let editing = row_of("probe");
        assert_eq!(editing["editsFiles"], serde_json::json!(true), "{editing}");
        assert!(editing.get("changesCode").is_none(), "the old key is gone: {editing}");

        let reading = row_of("reader");
        assert_eq!(reading["editsFiles"], serde_json::json!(false), "{reading}");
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

#[cfg(test)]
mod edited_tests {
    use super::*;

    const GUARD: &str = "/home/x/.claude/jawata-studio/jawata-hook-guard";

    #[test]
    fn is_edited_is_false_for_an_unedited_substituted_copy_and_true_after_one_character() {
        let shipped = format!("guard: {}\nline\n", crate::conductor::GUARD_TOKEN);
        let on_disk = format!("guard: {GUARD}\nline\n");
        assert!(!is_edited(&on_disk, &shipped, Some(GUARD)), "an unedited copy is not edited");
        let edited = on_disk.replacen("line", "lines", 1);
        assert!(is_edited(&edited, &shipped, Some(GUARD)), "one character of the person's edit is an edit");
    }
}
