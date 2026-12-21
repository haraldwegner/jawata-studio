//! The conductor delivery (Sprint 25a): generates every per-client seat
//! artifact from `seats/*.md` — the single source. Pure renderers, no I/O
//! except `materialize_seats`; the deploy layer in `manager_service.rs` is
//! the only writer into client trees. Architecture: ARCHITECTURE-conductor.md.

#[cfg(test)]
use crate::testdir::TestDir;

use crate::seat_file::{parse_seat_definition, GateClass, SeatDefinition};
use std::fs;
use std::path::{Path, PathBuf};

/// Every seat definition shipped in the binary — ONE row per `seats/*.md`,
/// with no row left to a human to remember (`every_seat_file_is_embedded…`
/// fails the build on a seat that exists on disk and is registered here).
/// Materialized into `<config>/seats/` where absent; the materialized copy
/// wins so a user-edited seat regenerates every channel on redeploy.
pub const EMBEDDED_SEATS: [(&str, &str); 23] = [
    ("architect.md", include_str!("../../seats/architect.md")),
    ("btw.md", include_str!("../../seats/btw.md")),
    ("cataloguer.md", include_str!("../../seats/cataloguer.md")),
    ("chief-engineer.md", include_str!("../../seats/chief-engineer.md")),
    ("consultant.md", include_str!("../../seats/consultant.md")),
    ("debugger.md", include_str!("../../seats/debugger.md")),
    ("javadoc-writer.md", include_str!("../../seats/javadoc-writer.md")),
    ("main.md", include_str!("../../seats/main.md")),
    ("observer.md", include_str!("../../seats/observer.md")),
    ("pm.md", include_str!("../../seats/pm.md")),
    ("profiler.md", include_str!("../../seats/profiler.md")),
    ("report.md", include_str!("../../seats/report.md")),
    ("review.md", include_str!("../../seats/review.md")),
    ("rottenmeier.md", include_str!("../../seats/rottenmeier.md")),
    ("spec-auditor.md", include_str!("../../seats/spec-auditor.md")),
    ("spec-editor.md", include_str!("../../seats/spec-editor.md")),
    ("test-manager.md", include_str!("../../seats/test-manager.md")),
    ("test-writer.md", include_str!("../../seats/test-writer.md")),
    ("tester.md", include_str!("../../seats/tester.md")),
    ("ux.md", include_str!("../../seats/ux.md")),
    ("developer.md", include_str!("../../seats/developer.md")),
    ("senior-developer.md", include_str!("../../seats/senior-developer.md")),
    ("release-manager.md", include_str!("../../seats/release-manager.md")),
];

/// Where the consultant's command names its seat file; the deploy puts the file's path there.
pub const CONSULTANT_FILE_PLACE: &str = "<the consultant's seat file>";

/// seat name → command name. The command-bearing seats; spec-editor/spec-auditor live in
/// /sprint and render NO command (pinned by test). Every row here must name a seat that is
/// embedded, and every row renders into the deployed command list — both pinned, so the counts
/// in the generated prose and in the deploy inventory are derived from this array rather than
/// typed beside it.
///
/// C11-7: there is no DESCRIPTION column any more. The picker description and the roster line
/// are the seat's own `purpose:` (see [`seat_description`]); a second copy here had drifted from
/// the seat file for every seat, because the purposes were rewritten in plain language and these
/// lines were not.
pub const COMMAND_MAP: [(&str, &str); 16] = [
    ("main", "main"),
    ("cataloguer", "catalogue"),
    ("javadoc-writer", "javadocs"),
    ("test-writer", "cover"),
    ("architect", "refactor"),
    ("debugger", "debug"),
    ("profiler", "profile"),
    ("report", "report"),
    ("review", "review"),
    ("rottenmeier", "rottenmeier"),
    ("ux", "ux"),
    // The hired seats (28h, his ruling 2026-11-05): a person may call the project manager or any helper directly, so each has a
    // typed word like the rest, and its card in the chat shows it.
    ("pm", "pm"),
    ("chief-engineer", "chief-engineer"),
    ("observer", "observer"),
    ("test-manager", "test-manager"),
    ("consultant", "consult"),
];

/// The two seats that live inside `/sprint` and render no command of their own.
pub const PIPELINE_SEATS: [&str; 2] = ["spec-editor", "spec-auditor"];

/// The seats the principal hires, which a person may also call by their word (his ruling of 2026-11-05: "Why shouldn't I
/// call the project manager directly?"). Each is a row of [`COMMAND_MAP`] like any typed seat; this list only says which rows
/// are helpers, so the roster block that sits in every session's context names them on ONE line instead of five — the block
/// has a recorded line budget, and a row each would have taken it over.
pub const HIRED_SEATS: [&str; 5] = ["pm", "chief-engineer", "observer", "test-manager", "consultant"];

/// Seats whose command is typed in the jawata CHAT only (the engine lists it from the seat file's `command:` key).
/// These are NOT rows of [`COMMAND_MAP`], so the deploy writes no skill or command file for them into any agent's folder.
pub const CHAT_ONLY_COMMANDS: [(&str, &str); 1] = [("release-manager", "release")];

/// The word a person types for a seat in the chat: the deployed [`COMMAND_MAP`] word, or else the chat-only word.
pub fn chat_command_for(seat_name: &str) -> Option<&'static str> {
    command_for(seat_name).or_else(|| {
        CHAT_ONLY_COMMANDS.iter().find(|(seat, _)| *seat == seat_name).map(|(_, command)| *command)
    })
}

pub fn command_for(seat_name: &str) -> Option<&'static str> {
    COMMAND_MAP
        .iter()
        .find(|(seat, _)| *seat == seat_name)
        .map(|(_, cmd)| *cmd)
}

/// A leading sentence shorter than this is a title ("The test lead.") and says nothing about what the role does.
const TITLE_SENTENCE: usize = 40;

/// What a seat is FOR, as one line for a command picker and the roster — the FIRST SENTENCE
/// of the seat file's own `purpose:`, read on past a bare title, plus which seat it is.
///
/// C11-7: one source. The purpose is what the Seats view shows a person deciding on the
/// switch; the picker and the roster now say the same thing because they read the same line.
/// The first sentence only, because the roster is in every session's context and the picker
/// is one line. Double quotes are escaped: the result sits inside a quoted YAML value.
pub fn seat_description(seat: &SeatDefinition) -> String {
    let purpose = seat.purpose.trim();
    let end = purpose
        .match_indices(". ")
        .map(|(at, _)| at + 1)
        .find(|&end| end >= TITLE_SENTENCE)
        .unwrap_or(purpose.len());
    let first = &purpose[..end];
    let lead = if first.is_empty() { String::new() } else { format!("{first} ") };
    format!("{lead}(jawata {} seat)", seat.name).replace('"', "\\\"")
}

/// What one materialization pass did, per seat — surfaced into the deploy
/// result so nothing about the user's instruments changes silently.
#[derive(Debug, Default)]
pub struct SeatMaterialization {
    /// Freshly seeded (file was absent).
    pub seeded: Vec<String>,
    /// A copy this app had written, refreshed to this build's text.
    pub refreshed: Vec<String>,
}

/// The manifest of content hashes THIS APP wrote, per seat file: since 28h-bugfixes D1 only ever the release's text,
/// because no setting is written into a role text any more. It decides one thing: whether a retired seat file is unedited and
/// may be removed. It never decides whether a copy is refreshed; every copy is.
const SEED_MANIFEST: &str = ".seeded.json";

/// Where the person's own text of a role lies, beside the release's (28h-bugfixes D1): the engine reads `own/<role>.md`
/// before `<role>.md`, and this app never writes there except on the person's "use as my own text".
pub const OWN_FOLDER: &str = "own";

/// Where a deployed role file this app cannot show it wrote is kept before the release's text replaces it.
pub const BACKUPS_FOLDER: &str = "backups";

fn content_hash(body: &str) -> String {
    // Not cryptographic — an identity check between bytes we wrote and bytes
    // on disk. FNV-1a over the content, hex-rendered.
    let mut h: u64 = 0xcbf29ce484222325;
    for b in body.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Keeps `content` of `file` in the backups folder: as `<file>` when no backup of that name exists or it holds the
/// same text, else under the next free `<stem>.<n>.md`, so no earlier backup is overwritten.
pub(crate) fn back_up(seats_dir: &Path, file: &str, content: &str) -> Result<(), String> {
    let folder = seats_dir.join(BACKUPS_FOLDER);
    fs::create_dir_all(&folder).map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
    let stem = file.trim_end_matches(".md");
    let mut target = folder.join(file);
    let mut n = 1;
    while target.exists() {
        if fs::read_to_string(&target).is_ok_and(|kept| kept == content) {
            return Ok(());
        }
        n += 1;
        target = folder.join(format!("{stem}.{n}.md"));
    }
    fs::write(&target, content).map_err(|e| format!("cannot write {}: {e}", target.display()))
}

/// The placeholder a shipped seat text carries where the guard program's absolute path goes (S4).
pub const GUARD_TOKEN: &str = "{{jawata-hook-guard}}";

/// The shipped text with every guard token replaced by the guard path, or unchanged when no path is known (S4).
pub fn seat_text_here(shipped: &str, guard: Option<&str>) -> String {
    match guard {
        Some(path) => shipped.replace(GUARD_TOKEN, path),
        None => shipped.to_string(),
    }
}

/// The guard program's path as the seat text writes it: the program is deployed to the hooks home of
/// [`crate::config::claude_hooks_home`] (`<state>/jawata-studio/hooks`; `os_base` None gives `<home>/.local/state/...`).
/// When it lies under the home folder, the text is `$HOME/` and the rest with `/` separators, because the seat text must not
/// carry the person's home folder. Otherwise (a state base outside the home, or Windows) it is the absolute path.
/// Not covered: windows (`$HOME` is not a Windows spelling); a base whose folder name holds a space (not covered: macos, where
/// the base is `~/Library/Application Support`, whose space an unquoted command line would split).
pub fn guard_path_under(home: &Path, os_base: Option<PathBuf>, windows: bool) -> String {
    let binary = if windows { "jawata-hook-guard.exe" } else { "jawata-hook-guard" };
    let program = crate::config::claude_hooks_home(home, os_base).join(binary);
    if !windows {
        if let Ok(rest) = program.strip_prefix(home) {
            let parts: Vec<String> = rest.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            return format!("$HOME/{}", parts.join("/"));
        }
    }
    program.display().to_string()
}

/// The guard program's absolute path on this machine, or None when there is no home folder (S4).
pub fn guard_path_here() -> Option<String> {
    dirs::home_dir().map(|home| guard_path_under(&home, crate::config::os_state_base(), cfg!(windows)))
}

/// Materialize the embedded seats into `seats_dir`: every role's release text, ALWAYS (28h-bugfixes D1).
///
/// The history this ends: the contract was materialize-if-absent ("config wins"), and every install's
/// roles froze at their first copy (ruled a major bug, 2026-08-09). Then a record of fingerprints told an
/// unedited copy, which was refreshed, from an edited one, which was left frozen. That record had to guess,
/// because this app wrote the person's settings INTO the role text, and every writer of a settings line that
/// did not re-record turned an unedited copy into "edited". It was repaired four times (3.7.7, the
/// pre-manifest migration, z196) and on 2026-11-29 four chief engineers still ran on a text from before
/// `hire`. So the guess no longer decides anything:
/// - settings live in the settings file beside the texts, and the engine lays them over the text it reads;
///   settings an earlier build wrote into a text are moved into that file once ([`SeatSettings::adopt_lines_of`]);
/// - the release's text is written for every role, every run;
/// - a copy that differs from this build is replaced, and no copy of it is kept (28h-bugfixes 1a.4);
/// - the person's own text of a role lives in [`OWN_FOLDER`], which this pass never touches and the engine reads first.
pub fn materialize_seats(seats_dir: &Path) -> Result<SeatMaterialization, String> {
    materialize_seats_from(seats_dir, &EMBEDDED_SEATS, guard_path_here().as_deref())
}

/// [`materialize_seats`] over any list of (file, shipped text) pairs, with the guard path the texts carry (S4).
pub fn materialize_seats_from(
    seats_dir: &Path,
    seats: &[(&str, &str)],
    guard: Option<&str>,
) -> Result<SeatMaterialization, String> {
    fs::create_dir_all(seats_dir)
        .map_err(|e| format!("cannot create seats dir {}: {e}", seats_dir.display()))?;
    let manifest_path = seats_dir.join(SEED_MANIFEST);
    let mut manifest: std::collections::BTreeMap<String, String> =
        fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();

    // An unreadable settings file stops the pass rather than moving settings into a file it would then overwrite.
    let mut settings = crate::seat_settings::SeatSettings::load(seats_dir)?;
    let mut settings_moved = false;

    let mut report = SeatMaterialization::default();
    for &(file, shipped_text) in seats {
        let shipped = seat_text_here(shipped_text, guard);
        let path = seats_dir.join(file);
        let name = file.trim_end_matches(".md");
        let text_key = format!("{file}.text");
        let Ok(existing) = fs::read_to_string(&path) else {
            fs::write(&path, &shipped).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            manifest.insert(file.to_string(), content_hash(&shipped));
            manifest.remove(&text_key);
            report.seeded.push(file.to_string());
            continue;
        };
        settings_moved |= settings.adopt_lines_of(name, &existing, &shipped);
        if existing != shipped {
            // 28h-bugfixes 1a.4: the release's text replaces the copy; no copy of the old text is kept.
            report.refreshed.push(file.to_string());
            fs::write(&path, &shipped).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        manifest.insert(file.to_string(), content_hash(&shipped));
        manifest.remove(&text_key);
    }
    if settings_moved {
        settings.save(seats_dir)?;
    }
    // D53 (l): a seat this build no longer ships goes, unless the person edited it.
    for file in RETIRED_SEATS {
        let path = seats_dir.join(file);
        let unedited = manifest.get(file).is_some_and(|hash| fs::read_to_string(&path).is_ok_and(|text| content_hash(&text) == *hash));
        if unedited {
            fs::remove_file(&path).map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
            manifest.remove(file);
            manifest.remove(&format!("{file}.text"));
        }
    }
    let rendered = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("cannot render the seed manifest: {e}"))?;
    fs::write(&manifest_path, rendered)
        .map_err(|e| format!("cannot write {}: {e}", manifest_path.display()))?;
    materialize_typed_skills(seats_dir)?;
    Ok(report)
}

/// Seat files an earlier build shipped and this one does not.
const RETIRED_SEATS: [&str; 1] = ["worker.md"];

/// The skills a person starts with a typed word in the chat's `/` list (D53 (d)). The rest of
/// [`UTILITY_MAP`] has a control of its own in the chat: Autocontinue is a button and `/btw` is the side panel.
pub const TYPED_SKILLS: [&str; 4] = ["brainstorm", "memorize", "setup", "sprint"];

/// The folder of the typed skills, beside the seats folder; the engine lists them under the same format as seats.
pub fn typed_skills_dir(seats_dir: &Path) -> std::path::PathBuf {
    seats_dir.parent().unwrap_or(seats_dir).join("skills")
}

fn materialize_typed_skills(seats_dir: &Path) -> Result<(), String> {
    let dir = typed_skills_dir(seats_dir);
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    for (command, description) in UTILITY_MAP.iter().filter(|(command, _)| TYPED_SKILLS.contains(command)) {
        let path = dir.join(format!("{command}.md"));
        let text = format!("---\nname: {command}\npurpose: {description}\n---\n{}\n", utility_body(command));
        fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(())
}

/// Step 0 of every generated loop, one text for all of them: read the project's own declaration, quote it, and name its absence.
fn read_declaration_step() -> String {
    format!(
        "0. READ WHAT THE PROJECT SAYS IT IS. Open `{decl}` at the project's\n\
            root and QUOTE its four facts — stack, build system, source roots,\n\
            what counts as green — in your output. They are the project's own\n\
            words: do not contradict them and do not improve on them.\n\
            **If there is no such file, SAY SO** and name every fact you then\n\
            had to assume. Do not infer a stack from the file extensions and\n\
            proceed as though you had been told; `/setup` writes one, and a\n\
            run on a project that has not declared itself is a run whose\n\
            reader needs to know that. If the file is present and does not\n\
            parse, that is a THIRD state — report it broken rather than\n\
            absent, because the two ask different things of whoever reads you.\n\
",
        decl = crate::seat_file::PROJECT_DECLARATION_FILE,
    )
}

/// 28h z140 (D48): the consultant is another vendor's agent, so the agent that typed the command hires it and passes its verdict on;
/// running the stance itself would be the same agent checking its own work.
fn consultant_contract(seat: &SeatDefinition, command: &str) -> String {
    format!(
        "## The loop (binding — you HIRE the consultant, you never review in its place)\n\n\
         {declaration}\
            What the project says about itself is for you; it does not go into the brief: the consultant is given the text under\n\
            review and the decision test only.\n\
         1. Take what the person named for review. If they named nothing, ask what, and stop.\n\
         2. Hire it, with the whole text under review in the brief, followed by the decision test, and nothing of your own\n\
            reasoning or of the discussion:\n\
            `hire(hirer=\"main\", seat=\"consultant\", seatFile=\"{CONSULTANT_FILE_PLACE}\", brief=<the text, then the\n\
            decision test>, steps=[], workingDirectory=<the project folder>)`\n\
         3. Collect its answer: with `hire_wait` where your client has no turn it comes back in; in the jawata chat, end your turn.\n\
         4. Give the person its verdict WORD FOR WORD, its first line included. Anything of your own comes below it, marked as\n\
            yours. Never shorten, soften or reorder it.\n\
         5. If the engine refuses the hire (for example because the consultant is set to the same company's agent as yours), say\n\
            what it answered; the consultant's model is set on the studio's Seats page.\n\
         6. RECORD, after the person has judged the verdict: `experience(kind=record, type=lesson|domain_fact,\n\
            operation=\"seat:{command}\", summary=<what was reviewed, the verdict, what the person did with it>)`. A `lesson`\n\
            owes two more fields or the store REFUSES it: `situation`, a condition that says when it applies, and `verdict`:\n\
            `worked`, `failed_avoid` or `unproven`.\n\n\
         {instruments}",
        declaration = read_declaration_step(),
        instruments = instrument_discipline(seat),
    )
}

/// The Lane-1 stance-handoff contract embedded in every generated command:
/// the front-door agent runs the seat's loop ITSELF, with real jawata calls
/// as the gates. Propose-mode is taught, not enforced (R3 — enforcement is
/// Sprint 26's injector).
fn lane1_contract(seat: &SeatDefinition, command: &str) -> String {
    if seat.name == "consultant" {
        return consultant_contract(seat, command);
    }
    let gates = gate_call_lines(seat);
    format!(
        "## The loop (binding — you run the seat yourself)\n\n\
         You are the front-door agent executing the jawata **{name}** seat by\n\
         stance handoff. Work the loop, in order, with REAL jawata MCP calls:\n\n\
         {declaration}\
         1. DETECT — find the work the way the Instrument discipline below\n\
            says this seat finds it, scoped to what the user named. Never\n\
            invent targets.\n\
         2. DO — produce the seat's output per the stance below.\n\
         3. VERIFY — the gates are jawata calls you MUST make and read:\n\
         {gates}\
         4. PROPOSE — present the result as a proposal (diff or files) and\n\
            WAIT for the human yes. Never auto-apply, never commit on your\n\
            own. A gate you could not run has NOT passed — say so.\n\
         5. RECORD — after the human verdict, record the outcome to the\n\
            experience store: `experience(kind=record, type=lesson|domain_fact,\n\
            operation=\"seat:{command}\", summary=<what was proposed, the gate\n\
            results, the verdict>)`.\n\
            A `lesson` is an EXPERIENCE and owes two more fields or the store\n\
            REFUSES it: `situation` — when it applies, phrased as a condition\n\
            (\"when a rename spans two bundles\"), never a path or a symbol —\n\
            and `verdict`: `worked`, `failed_avoid`, or `unproven` while it is\n\
            genuinely still open. A `domain_fact` owes neither; it never turned\n\
            out any way at all, and inventing an outcome for one makes\n\
            retrieval rank on fiction.\n\n\
         {instruments}\n\
         ## Execution context\n\n\
         Unlike the hosted runner, YOU perform detection and gates yourself.\n\
         Where the stance below assumes a hosted harness (e.g. \"you do not\n\
         use tools\"), the loop above wins on MECHANICS; the stance's content\n\
         rules bind unchanged.\n",
        name = seat.name,
        declaration = read_declaration_step(),
        gates = gates,
        instruments = instrument_discipline(seat),
    )
}

/// The seat's instrument discipline, DERIVED from its own `tools`.
///
/// D12: *"instrument discipline is a rule in each seat's text rather than something an agent is
/// expected to remember."* Derived rather than hand-written per seat, because a paragraph written
/// beside its own frontmatter is a chance to disagree with it — the defect this sprint spent five
/// audit rounds on. THE ARITHMETIC IS GONE FROM THIS SENTENCE deliberately: every count it carried
/// went stale the moment an eleventh seat registered, twice, and the second time the repair itself
/// wrote the false one. One renderer cannot drift from the fields it reads.
fn instrument_discipline(seat: &SeatDefinition) -> String {
    if !seat.tools.is_empty() {
        format!(
            "## Instrument discipline (binding)\n\n\
             This seat reads the CODEBASE, so every question it asks has a compiler-accurate\n\
             answer and reaching for one is not optional. Drive these, by name:\n\n\
             {tools}\n\n\
             A `grep`, `rg`, `sed` or hand-read of a source file is a DECLARED FALLBACK, never a\n\
             shortcut: it carries `jawata-fallback: <why jawata cannot answer THIS>` in the\n\
             command, and the declaration is logged. If an instrument refuses or is unreachable,\n\
             SAY SO and stop — a gate you could not run has not passed, and an absence inferred\n\
             from a failed lookup is not an absence.\n",
            tools = seat
                .tools
                .iter()
                .map(|t| format!("- `{t}`"))
                .collect::<Vec<_>>()
                .join("\n"),
        )
    } else {
        "## Instrument discipline (binding)\n\n\
             This seat's input is an ARTIFACT — a document, a diff, a report.\n\
             There is no compiler fact to fetch — that is why `tools` is empty — and your\n\
             judgement IS the product. The discipline runs the other way round: every claim is\n\
             the text in front of you, quoted rather than paraphrased, and a claim you cannot\n\
             ground in it does not go in the output. Where the artifact asserts something about\n\
             CODE, you may say the claim is unverified; you may not verify it and you may not\n\
             assume it.\n\n\
             An empty `tools` does NOT mean this seat drives nothing. Where the stance below\n\
             names a verb — a store call, a field read, a command — THAT is this seat's\n\
             instrument, and the same rule binds it: drive it, read the answer it actually\n\
             gave, and if it refuses or is unreachable SAY SO and stop. An absence inferred\n\
             from a failed lookup is not an absence, whichever kind of instrument failed.\n"
            .to_string()
    }
}

/// Renders the seat's gate classes as named jawata-call bullet lines
/// (indented under VERIFY).
fn gate_call_lines(seat: &SeatDefinition) -> String {
    if seat.gate_exempt {
        // The seat's own frontmatter says the gate rule does not apply to it. Telling it to run
        // `compile_workspace` anyway would contradict its stance, so it is told the truth: no
        // jawata call gates it, and what stands in for one is a discipline a human checks.
        return "   - none: this seat is EXEMPT from the gate rule, and its own stance says why.\n\
                 No jawata call gates it. What stands in for a gate is a discipline the human\n\
                 checks by reading the numbers the seat reports; a count that does not match is\n\
                 reported as a failure, never as a caveat.\n"
            .to_string();
    }
    let mut lines = vec![
        "   - always: `compile_workspace` clean on the touched scope, and the\n\
         change stays inside the named scope (purity — nothing else touched).\n"
            .to_string(),
    ];
    for gate in &seat.gate_classes {
        match gate {
            GateClass::Always => {}
            GateClass::Behavior => lines.push(
                "   - behavior: prove behavior preservation — `run_tests` green on\n\
                 the touched scope, with `fullRun=true` so the whole scope\n\
                 really runs (a package scope otherwise narrows itself to the\n\
                 tests your change is known to reach, and 'behavior preserved'\n\
                 proved by a narrowed run is the false green this gate exists\n\
                 to refuse); structural changes go through\n\
                 `refactoring(action=plan)` + `apply_plan` (parity-gated).\n"
                    .to_string(),
            ),
            GateClass::Tests => lines.push(
                "   - tests: the new tests compile and pass (`run_tests`, repeated\n\
                 — a flaky pass is a fail), coverage measurably improves\n\
                 (`run_tests coverage=true` before/after), and where mutation\n\
                 support exists at least one previously-surviving mutant dies\n\
                 (`run_tests action=coverage_mutation`).\n"
                    .to_string(),
            ),
            GateClass::Docs => lines.push(
                "   - docs: the documented files compile doclint-clean (javadoc\n\
                 `-Xdoclint:all` on touched files) and `get_diagnostics` reports\n\
                 no new warnings.\n"
                    .to_string(),
            ),
        }
    }
    lines.join("")
}

/// Claude Code skill: `.claude/skills/<command>/SKILL.md` — frontmatter
/// (name, description) + the Lane-1 contract + the seat stance verbatim.
/// `None` for seats without a command mapping.
pub fn render_claude_skill(seat: &SeatDefinition) -> Option<String> {
    let command = command_for(&seat.name)?;
    let description = seat_description(seat);
    Some(format!(
        "---\nname: {command}\ndescription: \"{description}\"\n---\n\n\
         # /{command} — the jawata {name} seat\n\n\
         > GENERATED by jawata-studio from `seats/{name}.md` — do not edit;\n\
         > edit the seat file and redeploy.\n\n\
         {contract}\n## Stance (the seat's own, verbatim)\n\n{stance}",
        command = command,
        description = description,
        name = seat.name,
        contract = lane1_contract(seat, command),
        stance = seat.stance,
    ))
}

/// Cursor skill: `.cursor/skills/<command>/SKILL.md`.
///
/// studio#44: it used to be a flat `.cursor/commands/<command>.md` with no
/// frontmatter. Cursor's current documentation names neither — it loads skills
/// from its own `.cursor/skills` and `.agents/skills` (and, for compatibility,
/// the Claude and Codex ones), and says existing slash commands are CONVERTED
/// to skills. So the flat file was a location the vendor is retiring, in a
/// format it no longer documents.
///
/// The frontmatter is Cursor's own requirement, read from
/// cursor.com/docs/context/skills on 2026-09-08: `name`, which must match the
/// parent folder, and `description`. `disable-model-invocation` mirrors what
/// Cursor's own converter does to a command — a seat is a thing a person
/// invokes deliberately, not one a model should reach for on a hunch.
///
/// The body is the same as the Claude skill's; only the frontmatter differs,
/// which is why both are generated from `lane1_contract` and the same stance.
pub fn render_cursor_command(seat: &SeatDefinition) -> Option<String> {
    let command = command_for(&seat.name)?;
    let description = seat_description(seat);
    Some(format!(
        "---\nname: {command}\ndescription: \"{description}\"\n\
         disable-model-invocation: true\n---\n\n\
         # /{command} — the jawata {name} seat\n\n\
         > GENERATED by jawata-studio from `seats/{name}.md` — do not edit;\n\
         > edit the seat file and redeploy.\n\n\
         {contract}\n## Stance (the seat's own, verbatim)\n\n{stance}",
        command = command,
        description = description,
        name = seat.name,
        contract = lane1_contract(seat, command),
        stance = seat.stance,
    ))
}

/// Antigravity skill: `<config>/skills/<command>/SKILL.md` — a SKILL with `name` and `description`, like Claude's (28h z61, measured against
/// agy 1.5.15 on 2026-11-24: its ACP session offers a skill of `~/.gemini/config/skills`, `~/.gemini/skills`, `~/.agents/skills` or a
/// workspace's `.agents/skills` as a slash command, and offers a workflow file of `.agent/workflows` as none; the studio wrote workflows
/// until then, so no seat command reached Antigravity).
pub fn render_antigravity_skill(seat: &SeatDefinition) -> Option<String> {
    let command = command_for(&seat.name)?;
    let description = seat_description(seat);
    Some(format!(
        "---\nname: {command}\ndescription: \"{description}\"\n---\n\n\
         # /{command} — the jawata {name} seat\n\n\
         > GENERATED by jawata-studio from `seats/{name}.md` — do not edit;\n\
         > edit the seat file and redeploy.\n\n\
         {contract}\n## Stance (the seat's own, verbatim)\n\n{stance}",
        command = command,
        description = description,
        name = seat.name,
        contract = lane1_contract(seat, command),
        stance = seat.stance,
    ))
}

/// The fixed phrase → seat mapping (the IntelliJ substitute and the natural-
/// language entry everywhere). One row per command-bearing seat — that is the
/// rule the table is built on, and `phrase_table_covers_every_command` fails
/// the build on a command that has no way in through plain words.
pub const PHRASE_MAP: [(&str, &str); 11] = [
    ("\"work this end to end\" / \"drive this task\"", "main"),
    ("\"document this class\" / \"add javadocs\"", "javadocs"),
    ("\"what is this package for\" / \"describe this code\"", "catalogue"),
    ("\"write tests for this\" / \"improve coverage\"", "cover"),
    ("\"clean this up\" / \"review the architecture\"", "refactor"),
    ("\"find this bug\" / \"why does this fail\"", "debug"),
    ("\"why is this slow\" / \"profile this\"", "profile"),
    ("\"report this to jawata\" / \"file a jawata bug\"", "report"),
    ("\"clean up my store\" / \"what is nobody using\"", "review"),
    ("\"make a rule from this\" / \"you did it again\"", "rottenmeier"),
    ("\"does the UI need this\" / \"review this view\"", "ux"),
];

/// The phrase table as markdown rows: phrase → the seat stance to adopt.
pub fn render_phrase_table(seats: &[SeatDefinition]) -> String {
    let mut out = String::from("| You say | Adopt the seat |\n|---|---|\n");
    for (phrase, command) in PHRASE_MAP {
        if let Some((seat_name, _)) = COMMAND_MAP.iter().find(|(_, c)| *c == command) {
            // Only rows whose seat actually exists in the loaded set.
            if let Some(seat) = seats.iter().find(|s| s.name == *seat_name) {
                let desc = seat_description(seat);
                out.push_str(&format!("| {phrase} | **{seat_name}** — {desc} |\n"));
            }
        }
    }
    out
}



/// Sprint 26 (D6/D7): the utility commands — generated per client like the
/// seats, but not seat-backed (no stance, no gate loop): /memorize writes
/// the shared store FIRST (cross-client by construction), /sprint runs the
/// two-seat spec + plan pipeline.
///
/// v3.3.1 — two changes, both about a command matching reality:
/// - `/train` REMOVED. Sprint 26a (D4) retired the edit-ML and deleted every
///   model class, so the command had nothing left to train: its entire output
///   was a "retired" tombstone. A command whose whole content is a tombstone is
///   noise in every client that ships it.
/// - `/sprint` ADDED. It was the ONE command jawata never shipped — hand-placed
///   in a single machine's `~/.claude/skills/`, so the pipeline the whole sprint
///   process depends on was simply absent everywhere else. Its body is now
///   single-sourced from `skills/sprint.md` and rides the same deploy as the rest.
pub const UTILITY_MAP: [(&str, &str); 7] = [
    // Sprint 28g D46 (2026-10-18): the TWO commands that switch autocontinue, and the only two
    // things that do. The prompt hook cannot see the chat window, so it cannot tell his typing
    // from an extension's injected text or another machine's message; a typed command is the one
    // line that can only be his. An agent's Skill call of either is refused by the guard.
    ("autocontinue", "Put this session into plan-execution mode: work the plan stage by stage and stop only at the checkpoints the plan numbers. Typed by the person; only /autocontinue-off ends it"),
    ("autocontinue-off", "End plan-execution mode for this session: answer what each message asks and stop there until the person types /autocontinue again. Typed by the person"),
    // Sprint 28f Stage 6: this line is the ONE every client displays — it is interpolated
    // into each generated artifact's frontmatter — and it said "the knowledge substrate the
    // store is rebuilt from" while the body 68 lines below said the opposite, in the same
    // commit whose subject was that the texts stop telling agents to write the store's
    // files. A description is a shipped claim, not a label.
    ("memorize", "Extract what this session actually learned, review it cold, and record it to the store — which stamps the review and writes the story file when a reader accepts it"),
    // Sprint 28g D16: TWO commands, not one, because they point in opposite
    // directions — /btw takes a thought IN mid-flight and its value is costing
    // nothing, /brainstorm produces options OUT and IS the activity. Merging
    // them would price a capture at the cost of a brainstorm, which is the one
    // thing a capture cannot afford. Neither is a seat: a seat has gates that
    // are real jawata calls, and writing down what you were told has nothing
    // to gate.
    ("brainstorm", "Produce options with their trade-offs for the person who asked — grounded in the store and the code first, read immediately, and never recorded as experience because a generated option is not an observation"),
    ("btw", "Capture a thought mid-task in one or two calls and triage it to where it belongs — a defect to an issue, durable knowledge to /memorize, an idea to the project's append-only capture file that the /sprint editor step must dispose of"),
    // Sprint 28g D14: the project declares what it IS before any seat runs,
    // because every seat's brief opens with these four facts quoted — and a
    // project that has not declared itself makes every brief say so out loud
    // rather than letting the seat infer and proceed.
    ("setup", "Establish what this project is — stack, build system, source roots, and the command that says it is green — prove the green command by running it, and write the declaration every seat's brief quotes"),
    ("sprint", "Run the two-seat EDITOR+AUDITOR pipeline for a sprint doc and/or its actionable plan — the RAW working doc stays the audit baseline, the CLEAN spec is written for the user, a fresh-context auditor can REFUSE and loops until sign-off, and the user signs off LAST"),
];

fn utility_body(command: &str) -> &'static str {
    match command {
        "memorize" => r#"Bare `/memorize`: find what this session learned that is durable and reusable, ROUTE it, and report. `/memorize <something>`: take exactly that as the candidate and start at step 1.

**EXPECT ZERO.** A session of a million tokens commonly yields nothing storable, and *no candidates* is the right answer far more often than it has been given. The store reached ~2,500 entries; routed against these criteria about fifty survive. Whatever this command was doing, it stored roughly fifty times too much. Never produce an entry because producing one feels like working.

A candidate is **durable** (still true next month), **reusable** (someone not in this session could hit it), and **not already known** — recall it first; if the store or a standing rule already has it, it is not a candidate.

## STEP 1 — the story list, and this is the cheap gate

Before writing anything, print ONE LINE per candidate saying what STORY it is:

    1. the amend quantity is the total, not the remainder — from the rejected order
    2. a superseded note does not know it was superseded
    — nothing else worth storing from this session

Then let him look. The expensive correction is the one that arrives after a full entry exists and turns out to be about the wrong thing: in one review session twenty of those landed, and almost every one was visible in a single line. Silence means proceed — this is a chance to redirect, not an approval loop.

## STEP 2 — route it. The store is NOT the default

Ask **when must this fire?** and take the cheapest rung that still fires:

- **hook** — decidable from the artifact, enforceable with no judgement. Propose the diff.
- **seat check** — fires at a known point (a design review, a spec audit, a checkpoint). Propose the wording, naming the FAILURE SHAPE to refuse rather than the outcome to want.
- **standing rule** — must hold always and cannot be mechanised. SCARCE: every rule is read on every task forever. Justify the cost or drop a rung.
- **store** — someone would ask for it, OR it is knowledge applied by judgement that nothing can enforce.

**That last clause matters.** Most knowledge cannot be enforced and that is not a defect in it. You cannot hook *use this pattern*; a reader searches for applicable ones and which to take, or none, is an architecture decision. The store is that knowledge's home, not its consolation prize.

A non-store destination produces a PROPOSAL with a diff and waits. Never a silent edit. Name the file.

## STEP 3 — write it, against `docs/story-template.md`

The rules that carry the most weight, so you do not have to open the file for an ordinary entry:

- **Tell it as a case is argued — the Minto triad: Situation → Complication → Solution, and whether it worked.** Each part has a FIELD, so it is queryable rather than buried: `situation:` (the setting and task), `cause:` (the COMPLICATION — the diagnosis the solution addresses; `complication:` is the same key), the claim + cure (the solution), `verdict:` (worked / failed_avoid / unproven). The cause is NOT the symptom: a symptom is the observable (a fast heartbeat), the cause is the problem behind it (running / a heart attack / a virus) — one symptom, many causes, and the solution binds to the cause. A story whose cause is missing cannot tell a reader whether it transfers to THEIR problem, and the review seat will list it as repair work.
- **Quote the claim from the source; do not restate it.** Every factual error in a fold came from paraphrase. Paraphrasing is confined to the situation.
- **Widen the claim until a reader can no longer answer *is that me?* by inspection, then step back.** *On Alpaca, read the status with a REST GET* is evaluable. *Where acknowledgements go over a websocket with no delivery guarantee, read the status with a GET* is wider and still evaluable — the right rung. *Confirm state before acting* is a tautology that matches everything and helps nobody.
- **Say the situation out loud.** Dictate it before typing it. If nobody would say the sentence, it is assembly.
- **Keep the domain's own nouns and its real word.** Point at each noun and name the thing it replaced. *Cleanup pass, in-flight job, the map* were orders, a broker and our record of them.
- **Keep the incident's numbers OUT of the situation.** 0.28 and forty minutes are evidence for the body.
- **A principle owes a boundary that NAMES a neighbour and does not TEACH it.** If a reader would act on the paragraph, it is a second entry at a different scope.
- **The why is a claim too.** It carries its provenance — the source, a document you can name, a measurement you ran, or the literal word *unsourced*. There is no fifth option, and a humbler invented why is still invented. Abstention means writing no why at all.
- One CLAIM = one entry. A note carrying several claims at several scopes becomes several entries.

## STEP 4 — review it

Call `experience(kind=review, type=…, summary=…, situation=…, verdict=…, details=…, symptoms=[…])`.

It returns what the deterministic gate says and a `prompt`. **Hand that prompt to an agent with NO session context and nothing else** — no background, no explanation, not your reasoning. Read its `VERDICT:` line.

The reader CANNOT check a fact. An entry can be fluent, correctly scoped and false, and it will pass; that is what the provenance rule bounds, not this step.

## STEP 5 — compare, and only one branch reaches him

| you | the reader | what happens |
|---|---|---|
| keep | keep | record it. One line reported. |
| drop | drop | drop it. One line reported. |
| keep | drop | **ASK HIM** — the one-line story, both verdicts, one question |
| drop | keep | **ASK HIM** — same |

Two agents agreeing is the common case and costs him nothing. A disagreement is exactly where a human should look, which is why this gate is conditional and therefore affordable.

## STEP 6 — RECORD IT. The store is the store, and it writes the file itself

**Record to the store. Do not write a markdown file by hand.** This instruction is the REVERSE of what stood here until Sprint 28f, and the reversal is the point: the store used to be rebuilt from a file substrate, so a direct record wrote a row nothing could ever put back, and every agent was told to author a file instead. The store now takes a backup before every destructive verb and writes durably, so the database is the truth and the folder is its export.

1. `experience(kind=record, type=…, summary=…, situation=…, verdict=…, details=…, symptoms=[…])`. It lands as a **candidate** — stored, findable, and vouching for nothing yet.
2. When the cold reader in STEP 4 PASSED it, accept it: `experience(kind=promote, id=<the id>, status=accepted)`. That transition is what moves the row into the lane that vouches for answers.
3. **The store writes the story file at that moment**, if a stories folder is configured, and stamps the row with the date the review happened. You never write that stamp, and that is deliberate — it is the one field `wipe_and_import`'s gate trusts, and a field a gate trusts must not be written by the thing it gates. Nothing you can do at step 6 can forge it.

**`experience(kind=load, path=…, recursive=true)` is for bringing files IN, never for saving.** It merges — it rewrites rows in place and removes nothing — so it is the right verb for a folder of notes somebody wrote by hand, or for a stories folder restored from git. It is not how you save what you just learned.

**NEVER `wipe_and_import` to add one entry.** That verb rebuilds the whole store from a root and retires every file-derived source the root no longer holds; reaching for it to add ONE file is how a routine save becomes a mass deletion, which is the accident the verb was renamed to make visible.

`lesson` and `failure_mode` are experiences: they owe a `situation` and a `verdict` (`worked` / `failed_avoid` / `unproven`), or the gate refuses them. A `domain_fact` owes NEITHER, and nor does an `api_contract`, a `naming_convention` or a `reference` — they never turned out any way at all, and inventing a verdict for one makes retrieval rank on fiction.

**Project state does not go in the store at all.** A sprint phase, a release announcement, "X is executing" — those are true on the day and false a month later, and nothing retires them. They go to the client's own file memory.

## When a compaction ran without a story list

A compaction is never held for a missing story list. When one ran without it, the hook says so in the new context and names a file. Write STEP 1's story list there: one line per candidate, or the single line `nothing worth storing`. The hook records the file to the discussion lane at the end of a turn and removes it. Nothing is stored in the store by this.

## What the run reports

    ── 2 candidates from this session ──
    1. the amend quantity is the total, not the remainder
    2. a superseded note does not know it was superseded

    stored   2  (the reader agreed on both)
    proposed 1  hook: refuse a commit authored by an agent → hooks/pre-commit
    asked    0

**Then echo the FULL TEXT of every story you stored — frontmatter and body, not a summary of it.** This command was pressed for months in the belief that it extracted a useful story, while it stored one compressed line; the only reason that could go unnoticed is that its report never showed what went in. A one-line confirmation of a one-line entry looks exactly like a one-line confirmation of a good one. Print each file's path beside its text, so the claim can be checked against the artifact rather than taken.

An empty run reports `no candidates — nothing in this session was durable and reusable`, and stores nothing. That is a good outcome, not a failed one."#,
        // Single-sourced: the pipeline is far too long to inline, and a second
        // copy would drift from the one the seats' own process runs.
        // Single-sourced for the same reason /sprint is: long enough that a
        // second copy would drift from the file a human reviews.
        "autocontinue" => include_str!("../../skills/autocontinue.md"),
        "autocontinue-off" => include_str!("../../skills/autocontinue-off.md"),
        "brainstorm" => include_str!("../../skills/brainstorm.md"),
        "btw" => include_str!("../../skills/btw.md"),
        "setup" => include_str!("../../skills/setup.md"),
        "sprint" => include_str!("../../skills/sprint.md"),
        _ => "",
    }
}

/// The command's own title. /sprint is a two-seat pipeline, not a one-liner
/// utility, and its rendered page should not claim otherwise.
fn utility_title(command: &str) -> &'static str {
    match command {
        "autocontinue" => "switch plan-execution mode on",
        "autocontinue-off" => "switch plan-execution mode off",
        "brainstorm" => "options, with their trade-offs",
        "btw" => "capture a thought, mid-task",
        "setup" => "the project declares what it is",
        "sprint" => "the two-seat artifact pipeline",
        _ => "jawata utility",
    }
}

fn utility_render(command: &str, description: &str, title_prefix: &str) -> String {
    format!(
        "{title_prefix}# /{command} — {title}\n\n{description}.\n\n\
         > GENERATED by jawata-studio — do not edit; redeploy to regenerate.\n\n\
         {body}\n",
        title_prefix = title_prefix,
        command = command,
        title = utility_title(command),
        description = description,
        body = utility_body(command),
    )
}

pub fn render_claude_utility(command: &str, description: &str) -> String {
    format!("---\nname: {command}\ndescription: \"{description}\"\n---\n\n{rest}",
        command = command, description = description,
        rest = utility_render(command, description, ""))
}

/// studio#44: a Cursor SKILL, like its seats — the frontmatter Cursor requires
/// (`name` matching the folder, `description`) plus the explicit-invocation flag
/// its own command converter sets. `/memorize` and `/sprint` are typed by a
/// person for the same reason a seat is.
pub fn render_cursor_utility(command: &str, description: &str) -> String {
    format!(
        "---\nname: {command}\ndescription: \"{description}\"\n\
         disable-model-invocation: true\n---\n\n{rest}",
        command = command,
        description = description,
        rest = utility_render(command, description, "")
    )
}

pub fn render_antigravity_utility(command: &str, description: &str) -> String {
    format!("---\nname: {command}\ndescription: \"{description}\"\n---\n\n{rest}",
        command = command,
        description = description,
        rest = utility_render(command, description, ""))
}

/// Line budgets for the rule-block conductor section (the R2 guard — the
/// numbers are FIXED in dossier-25a C0; the build-failing test pins them).
///
/// Sprint 28 Stage 4 (D-UNWIRED): `#[cfg(test)]` because that is the truth.
/// Nothing in the shipped binary reads these — the render path does not
/// enforce a budget at runtime, the guard test does, by measuring what
/// `render_conductor_section` produced. They were public production constants
/// whose only consumers were assertions, which is the shape this sprint
/// exists to stop; scoping them to the test build says so in the type system
/// instead of in a comment.
///
/// 2026-10-11: 30 -> 32, by exactly the two rows the ux seat adds (its command row and its
/// firing row). The sentence that counted the seats wrongly (C7-3) was repaired without
/// adding a line: the hired seats ride on the /sprint row. The next seat past this budget
/// has to buy its lines by cutting some, or say why the number moves.
///
/// 2026-10-18: 32 -> 34, by exactly the two rows the rottenmeier seat adds (its command row and
/// its firing row), which he asked for as a typed command (D45): the number moves because the
/// seat is a direct role, and no row of the other ten was cut or lengthened.
#[cfg(test)]
pub const CONDUCTOR_SECTION_BUDGET_UNIVERSAL: usize = 34;
#[cfg(test)]
pub const CONDUCTOR_SECTION_BUDGET_INTELLIJ: usize = 60;

/// The rule-block conductor section (Sprint 25a D2): the universal tight
/// summary — seat catalog, when to involve the architect unprompted, the
/// seat discipline, the design-step line — plus a per-client tail: a
/// one-liner where commands are deployed, the FULL phrase table on IntelliJ
/// (its Prompt Library has no file channel). This is the ONE deliberate
/// per-client variation in the rule-block body (the invariant test asserts
/// every other section stays byte-identical across clients).
pub fn render_conductor_section(seats: &[SeatDefinition], client: &str) -> Vec<String> {
    // 28h z73: who hires each helper is read from the tree the engine enforces (`workflow::SIGNED`), main's first and a seat nobody
    // hires last, so the rules cannot name a hirer the engine refuses.
    fn by_hirer(hired: &[(String, String)]) -> String {
        let mut groups: std::collections::BTreeMap<(u8, &str), Vec<&str>> = std::collections::BTreeMap::new();
        for (name, shown) in hired {
            let parent = crate::workflow::SIGNED
                .iter()
                .find(|(seat, ..)| seat == name)
                .map(|(_, parent, ..)| *parent);
            let key = match parent {
                Some(crate::workflow::TOP) => (0, crate::workflow::TOP),
                Some(parent) => (1, parent),
                None => (2, "no seat"),
            };
            groups.entry(key).or_default().push(shown);
        }
        groups
            .iter()
            .map(|((_, parent), seats)| format!("hired by {parent}: {}", seats.join(" + ")))
            .collect::<Vec<_>>()
            .join("; ")
    }
    // DERIVED, never typed: the sentence used to carry the words "seven" and
    // "Five" while the arrays said something else was true — a seat could be
    // added and the prose would keep announcing the old roster. The counts
    // now come from the arrays themselves, and a test pins that they do.
    let total = EMBEDDED_SEATS.len();
    let direct = COMMAND_MAP.len() - HIRED_SEATS.len();
    let pipeline = PIPELINE_SEATS.len();
    // The helpers the principal hires, each with the word a person may also type for it. Derived
    // from the embedded files in their order, because the old sum (total minus direct) counted
    // them as /sprint's and announced five where two live there (C7-3).
    let hired: Vec<(String, String)> = EMBEDDED_SEATS
        .iter()
        .map(|(file, _)| file.trim_end_matches(".md").to_string())
        .filter(|name| HIRED_SEATS.contains(&name.as_str()))
        .map(|name| {
            let shown = match command_for(&name) {
                Some(command) => format!("{name} (`/{command}`)"),
                None => name.clone(),
            };
            (name, shown)
        })
        .collect();
    let mut lines = vec![
        "## The jawata seats — narrow engineering roles, gate-disciplined".to_string(),
        String::new(),
        format!(
            "jawata ships {total} SEATS. {direct} are direct roles; \
             {pipeline} live in /sprint; {} are hired helpers you can also call by their word:",
            hired.len()
        ),
        String::new(),
    ];
    for (seat_name, command) in &COMMAND_MAP {
        if HIRED_SEATS.contains(seat_name) {
            continue;
        }
        if let Some(seat) = seats.iter().find(|s| s.name == *seat_name) {
            let desc = seat_description(seat);
            lines.push(format!("- {seat_name} (`/{command}`) — {desc}"));
        }
    }
    lines.push(if hired.is_empty() {
        "- spec-editor + spec-auditor — the /sprint two-seat artifact pipeline".to_string()
    } else {
        format!(
            "- spec-editor + spec-auditor — the /sprint two-seat artifact pipeline; {}. Each also runs when you type its word",
            by_hirer(&hired)
        )
    });
    lines.extend([
        String::new(),
        "Involve the ARCHITECT seat unprompted when the ask is a vague \"clean \
         this up\" or you are reviewing a checkpoint diff — design fix or bandage \
         is its call. A sprint's design step: after spec sign-off, before the \
         plan, a design-mode run produces `ARCHITECTURE-<scope>.md`; the plan is \
         written against it."
            .to_string(),
        String::new(),
        "Seat discipline (binding whenever you run a seat):".to_string(),
        "- The gates are real jawata MCP calls you make and read — a gate you \
         could not run has NOT passed."
            .to_string(),
        "- PROPOSE, never auto-apply: present the diff/files, wait for the human \
         yes."
            .to_string(),
        "- Record every outcome: `experience(kind=record, operation=\"seat:<command>\", \
         …)`."
            .to_string(),
        String::new(),
        // Sprint 26a D3a: the seat WORKFLOW PLACEMENT — coded here and deployed to
        // every client so the seats fire at their dev-process points by RULE, not
        // because the agent remembers. Deterministic points (no heuristic
        // event-detection — that is the fuzzy, hollow mechanism 26a rejected).
        "When each seat fires in the dev process — run it at these points, do not wait to remember:"
            .to_string(),
        "- architect (`/refactor`) — at the sprint DESIGN step (produces \
         `ARCHITECTURE-<scope>.md`), AND at EVERY checkpoint (a watch-diff of the \
         checkpoint's changes against that architecture: design fix or bandage?)."
            .to_string(),
        "- test-writer (`/cover`) — at the COVERAGE gate: before a change is called \
         done, if it added behaviour, cover it (`run_tests coverage=true` before/after)."
            .to_string(),
        "- javadoc-writer (`/javadocs`) — at the DOC gate: undocumented public API a \
         change touched is documented before the change is done."
            .to_string(),
        "- debugger (`/debug`) — at the runtime reflex: a bug / bad value / NPE → \
         attach and probe; do NOT hand-add logging (the guard surfaces this)."
            .to_string(),
        "- profiler (`/profile`) — at the runtime reflex: performance / a hotspot → \
         sample the JVM; do NOT hand-roll a stopwatch (the guard surfaces this)."
            .to_string(),
        "- ux (`/ux`) — at any diff that changes a view or screen, before it is called \
         done: render it and check every part can be reached, then keep only what the person \
         decides or changes config with, explained enough to act on."
            .to_string(),
        String::new(),
    ]);
    match client {
        "intellij" => {
            lines.push(
                "No command channel in this client — adopt the seat by phrase:".to_string(),
            );
            lines.extend(render_phrase_table(seats).lines().map(String::from));
        }
        "claude_desktop" => {
            lines.push(
                "The `jawata-seats` skill (uploaded once) carries these seats — \
                 invoke it by role."
                    .to_string(),
            );
        }
        _ => {
            lines.push(
                "Seat commands are installed in this client — invoke them directly."
                    .to_string(),
            );
        }
    }
    lines
}

/// Parses every embedded seat (compile-time sources). Panics are
/// impossible in practice — the seat files are tested in-repo; a parse
/// error here is a build defect surfaced loudly at the call site.
pub fn embedded_seat_definitions() -> Result<Vec<SeatDefinition>, String> {
    EMBEDDED_SEATS
        .iter()
        .map(|(file, body)| {
            parse_seat_definition(body).map_err(|e| format!("embedded seat {file}: {e}"))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The instrument discipline is derived from the seat's own `tools` list, not from its `kind`:
    /// a seat with a non-empty list gets the variant that names its tools, and a seat with an empty
    /// list gets the variant that names none, whatever its old kind says.
    #[test]
    fn a_seat_is_told_its_instrument_discipline_by_its_list_alone() {
        let with_tools = crate::seat_file::parse_seat_definition(
            "---\nname: s\nmodel: m\ntools: [search_symbols]\ngates: []\nttl_secs: 60\nmax_iterations: 1\ncost_budget_usd: 0.1\n---\nbody\n",
        )
        .expect("seat with tools parses");
        let text = instrument_discipline(&with_tools);
        assert!(text.contains("`search_symbols`"), "a seat with a list names its tools in backticks");
        assert!(text.contains("jawata-fallback:"), "a seat with a list gets the instrument-discipline variant");

        let without_tools = crate::seat_file::parse_seat_definition(
            "---\nname: s\nmodel: m\ntools: []\ngates: []\nttl_secs: 60\nmax_iterations: 1\ncost_budget_usd: 0.1\n---\nbody\n",
        )
        .expect("seat without tools parses");
        let text = instrument_discipline(&without_tools);
        assert!(text.contains("that is why `tools` is empty"), "a seat with an empty list gets the artifact variant");
        assert!(!text.contains("jawata-fallback:"), "a seat with an empty list names no instrument");
    }

    /// The `command:` line of a seat file's frontmatter, when it has one.
    fn command_key(seat_file: &str) -> Option<String> {
        let mut lines = seat_file.lines();
        if lines.next()? != "---" {
            return None;
        }
        lines
            .take_while(|line| *line != "---")
            .find_map(|line| line.strip_prefix("command:").map(|value| value.trim().to_string()))
    }

    /// 28h S9 (`seatCommand`): the engine shows the command a person types for a hired seat, and it reads it from the
    /// seat file's `command:` key. The studio's table of commands must be that same word, or the panel and the
    /// command picker would name one seat two ways: every row of the table is a key in its seat file, and every seat
    /// file that names a command is a row of the table.
    #[test]
    fn the_command_table_is_the_seat_files_own_command_key() {
        for (seat, command) in COMMAND_MAP {
            let file = EMBEDDED_SEATS
                .iter()
                .find(|(name, _)| *name == format!("{seat}.md"))
                .map(|(_, body)| *body)
                .unwrap_or_else(|| panic!("no embedded seat file for {seat}"));
            assert_eq!(command_key(file).as_deref(), Some(command), "{seat}.md does not carry `command: {command}`");
        }
        for (name, body) in EMBEDDED_SEATS {
            if let Some(command) = command_key(body) {
                let seat = name.trim_end_matches(".md");
                assert_eq!(chat_command_for(seat), Some(command.as_str()), "{name} names a command the table does not have");
            }
        }
        for (seat, command) in CHAT_ONLY_COMMANDS {
            let file = EMBEDDED_SEATS
                .iter()
                .find(|(name, _)| *name == format!("{seat}.md"))
                .map(|(_, body)| *body)
                .unwrap_or_else(|| panic!("no embedded seat file for {seat}"));
            assert_eq!(command_key(file).as_deref(), Some(command), "{seat}.md does not carry `command: {command}`");
        }
    }

    /// The chat word of a seat with no deployed command is the chat-only word; a seat with a deployed command keeps it.
    #[test]
    fn chat_command_for_answers_the_chat_only_word_and_the_deployed_word() {
        assert_eq!(chat_command_for("release-manager"), Some("release"));
        assert_eq!(command_for("release-manager"), None);
        assert_eq!(chat_command_for("pm"), command_for("pm"));
        assert_eq!(chat_command_for("pm"), Some("pm"));
    }

    /// The chat-only word is in no deployed row, so the deploy's loops over COMMAND_MAP never write or retire it.
    #[test]
    fn the_chat_only_word_is_in_no_deployed_row() {
        assert!(CHAT_ONLY_COMMANDS.iter().any(|(seat, word)| *seat == "release-manager" && *word == "release"));
        for (seat, word) in CHAT_ONLY_COMMANDS {
            assert!(COMMAND_MAP.iter().all(|(_, command)| *command != word), "{word} is a deployed row");
            assert!(COMMAND_MAP.iter().all(|(name, _)| *name != seat), "{seat} is a deployed seat");
        }
    }

    /// 28g D23: the plan auditor checks the wire, not the part. The clause lives in two
    /// texts — the hosted seat and the /sprint skill the front-door agent reads — and a
    /// clause in one of them is a clause the other auditor never applies.
    #[test]
    fn both_auditor_texts_refuse_a_gate_that_only_exercises_the_fresh_function() {
        let seat = EMBEDDED_SEATS
            .iter()
            .find(|(name, _)| *name == "spec-auditor.md")
            .map(|(_, body)| *body)
            .expect("the spec-auditor seat is embedded");
        let skill = include_str!("../../skills/sprint.md");
        for (what, text) in [("seat", seat), ("skill", skill)] {
            for needle in [
                "STAGE GATES CHECK THE WIRE, NOT THE PART",
                "PRODUCTION caller through the incoming call hierarchy",
                "called only\n   by tests is a BLOCKING finding",
                "final\n   consumer in the live process",
                "WHOLE cumulative set",
            ] {
                // The two texts wrap differently, so compare with whitespace folded.
                let fold = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
                assert!(
                    fold(text).contains(&fold(needle)),
                    "the {what} lost D23's clause: {needle:?}"
                );
            }
        }
    }

    /// 28h-bugfixes D4a (row 28hb-32). His words, 2026-11-29: *"The raw should not been
    /// deleted! … It contains the buglist"*. The sprint rule told the editor to delete the raw
    /// at sign-off in five places; a plan written from it then has nothing left to compare
    /// against. Every sentence of the deployed /sprint command, and of the two seats that
    /// live inside it, that speaks of deleting a raw, a spec or a plan must say it is NOT done;
    /// and the command must state the rule.
    #[test]
    fn the_sprint_rule_never_tells_anyone_to_delete_a_raw_a_spec_or_a_plan() {
        let rendered = utility_render("sprint", "the pipeline", "");
        let seat = |file: &str| {
            EMBEDDED_SEATS
                .iter()
                .find(|(name, _)| *name == file)
                .map(|(_, body)| *body)
                .unwrap_or_else(|| panic!("the {file} seat is embedded"))
        };
        let texts = [
            ("/sprint as deployed", rendered.as_str()),
            ("spec-editor seat", seat("spec-editor.md")),
            ("spec-auditor seat", seat("spec-auditor.md")),
        ];
        let documents = ["raw", "spec", "plan", "sign-off", "clean"];
        let negations = ["never", "not", "nothing", "no"];
        for (what, text) in texts {
            let folded = text.split_whitespace().collect::<Vec<_>>().join(" ");
            for sentence in folded.split(|c| c == '.' || c == ';' || c == '|') {
                let lower = sentence.to_lowercase();
                if !lower.contains("delet") {
                    continue;
                }
                let words: Vec<&str> = lower
                    .split(|c: char| !c.is_alphanumeric() && c != '-')
                    .filter(|w| !w.is_empty())
                    .collect();
                let names_a_document = documents.iter().any(|d| words.iter().any(|w| w.contains(d)));
                let is_negated = negations.iter().any(|n| words.contains(n));
                assert!(
                    !names_a_document || is_negated,
                    "the {what} tells someone to delete a sprint document: {sentence:?}"
                );
            }
        }
        let fold = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            fold(&rendered).contains("raws, specs and plans are never deleted"),
            "the deployed /sprint command does not state that raws, specs and plans are kept"
        );
    }

    fn unique_tempdir(label: &str) -> TestDir {
        TestDir::new(&format!("jawata-conductor-test-{label}"))
    }

    fn seats() -> Vec<SeatDefinition> {
        embedded_seat_definitions().expect("embedded seats parse")
    }

    /// The registration CONSISTENCY gate — replaces a test that pinned the
    /// roster by hand (`command_map_is_exactly_the_five_pairs`).
    ///
    /// That test asserted the five pairs it already knew, so it pinned the
    /// ABSENCE of every later seat and had to be hand-edited to accept one.
    /// It therefore could not fail on the defect it should have caught:
    /// `seats/report.md` existed for a whole stage, was registered in no
    /// array, and so `/report` was deployed to NO client — the file was
    /// written, shipped in no binary, and nothing said a word.
    ///
    /// This asserts the RELATIONSHIPS instead, so a new seat needs no edit
    /// here and a seat that is only half-registered fails the build:
    ///  - every `seats/*.md` on disk is embedded (by NAME, not by count);
    ///  - every COMMAND_MAP row names an embedded seat and renders into the
    ///    deployed command list;
    ///  - the generated prose's counts are the arrays', not typed beside them.
    /// NO SHIPPED TEXT TELLS AN AGENT TO REBUILD THE STORE FROM FILES.
    ///
    /// Sprint 28f Stage 6 reversed the model: the database is the truth and the story
    /// folder is its export. `load` merges — it rewrites rows in place and removes
    /// nothing — while `wipe_and_import` (once `reseed`) rebuilds a whole store from a
    /// root and retires every file-derived source the root no longer holds. A text that
    /// sends an agent to the second one to save a single entry turns a routine save into
    /// a mass deletion.
    ///
    /// THE SWEEP EXISTS BECAUSE THE SEAT TEXTS WERE OTHERWISE UNGATED. The sibling test
    /// below asserts every `seats/*.md` is EMBEDDED; it never reads a word of their
    /// content. So `seats/review.md` could say — and did say, for three paragraphs —
    /// that a store write "becomes durable only when they say reseed", with nothing able
    /// to notice. The C6 audit found the gap by looking for this test and not finding it.
    ///
    /// It reads the SHIPPED bytes: the embedded seats and the rendered utility bodies,
    /// which is what a client actually receives.
    #[test]
    fn shipped_texts_name_no_reseed() {
        let mut offenders: Vec<String> = Vec::new();
        for (name, body) in EMBEDDED_SEATS {
            if body.contains("reseed") {
                offenders.push(format!("seats/{name}"));
            }
        }
        for (command, _) in UTILITY_MAP {
            let body = utility_body(command);
            if body.contains("reseed") {
                offenders.push(format!("/{command}"));
            }
        }
        assert!(
            offenders.is_empty(),
            "these shipped texts still name `reseed`, which rebuilds a whole store from a \
             root and retires every source that root no longer holds — a text that names \
             it as the way to SAVE turns a routine save into a mass deletion: {offenders:?}"
        );
    }

    /// AND THE INSTRUCTION THAT REPLACED IT IS NAMED, not merely absent.
    ///
    /// The sweep above is a negative, and a negative alone is satisfied by a text that
    /// says nothing at all about how knowledge is brought in. This asserts the positive
    /// half the plan asks for: the substrate rule instructs `load`.
    #[test]
    fn the_substrate_rule_instructs_load() {
        let memorize = utility_body("memorize");
        assert!(
            memorize.contains("kind=load"),
            "/memorize must name `load` as the way files are brought IN — without it the \
             no-reseed sweep is satisfied by a text that explains nothing"
        );
        let review = EMBEDDED_SEATS
            .iter()
            .find(|(n, _)| *n == "review.md")
            .map(|(_, b)| *b)
            .expect("review.md is embedded");
        assert!(
            review.contains("merge") || review.contains("merges"),
            "the review seat must say that bringing files in MERGES — its repair advice \
             is what a reader follows when a stored row and its source file disagree"
        );
    }

    /// D12: *"instrument discipline is a rule in each seat's text rather than something an
    /// agent is expected to remember."*
    ///
    /// DERIVED FROM `tools`, not hand-written per seat. A paragraph written beside its
    /// own frontmatter is a chance to disagree with it, which is the defect this sprint has been
    /// paying for all week — a claim in prose that the code next to it falsifies. **This sentence
    /// WAS one until round 4**: it read "eleven paragraphs would be ten chances", repaired on the
    /// line above by the fold that was closing exactly this class and left false on the line below.
    /// That is why no count survives here. One renderer cannot drift from the fields it reads.
    #[test]
    fn every_seat_is_told_its_instrument_discipline_and_it_matches_its_list() {
        for seat in seats() {
            // THE RULE IS ASSERTED ON THE SEAT, not only on a channel. Two seats — spec-editor
            // and spec-auditor — live inside `/sprint` and render NO command of their own, so a
            // test that only read `render_claude_skill` would skip them silently and D12's
            // "each seat's text" would hold for nine of eleven. Their copy reaches a reader
            // through the `/sprint` skill.
            let rule = instrument_discipline(&seat);
            assert!(
                rule.contains("## Instrument discipline"),
                "{}: no instrument-discipline rule — the agent is left to remember it",
                seat.name
            );
            // For the nine that DO render a command, the rule must actually be in the rendered
            // text — a derived paragraph nothing emits is the hollow shape this repo keeps
            // finding.
            // THE UNMAPPED SEATS ARE NOT ASSERTED OVER THE RENDERER'S OWN OUTPUT.
            // Until 2026-10-05 the None arm read `rendered = rule`, so every
            // assertion below it compared `instrument_discipline`'s literal against
            // substrings of itself — a tautology, about a value production never
            // produces for those two seats. It passed, and it made the gap look
            // covered. Worse, the comment above claimed their copy "reaches a reader
            // through the `/sprint` skill": measured, `skills/sprint.md` contains ZERO
            // occurrences of "Instrument discipline", and no seat FILE contains one
            // either — the paragraph exists only at render time.
            //
            // So this seat's discipline reaches NO reader today, and that is recorded
            // rather than asserted away: where it should live is a design question
            // (hand-write it into two seat files and accept two copies that can drift
            // from the frontmatter beside them, or have the materializer inject the
            // derived paragraph), and it is open.
            let rendered = match render_claude_skill(&seat) {
                Some(r) => {
                    assert!(
                        r.contains("## Instrument discipline"),
                        "{}: the rule exists and the rendered skill does not carry it",
                        seat.name
                    );
                    r
                }
                None => {
                    assert!(
                        command_for(&seat.name).is_none(),
                        "{}: renders no skill yet IS command-mapped — one of the two is wrong",
                        seat.name
                    );
                    assert_eq!(
                        EMBEDDED_SEATS
                            .iter()
                            .filter_map(|(_, b)| crate::seat_file::parse_seat_definition(b).ok())
                            .filter(|s| command_for(&s.name).is_none())
                            .count(),
                        EMBEDDED_SEATS.len() - COMMAND_MAP.len(),
                        "the seats that live inside /sprint and render no command of their \
                         own. DERIVED, and NOT a tautology: the left side parses every seat \
                         body and asks command_for, the right side reads two array lengths, \
                         so a seat added without a command still fails here. It was the \
                         literal 2 until round 4 — invisible to the audit query, and one of \
                         the sites a twelfth seat would have staled"
                    );
                    continue;
                }
            };
            if !seat.tools.is_empty() {
                    // It must name the seat's OWN tools, so the rule is actionable rather than
                    // an exhortation to "use jawata".
                    for tool in &seat.tools {
                        assert!(
                            rendered.contains(tool.as_str()),
                            "{}: declares tool '{tool}' and the rendered rule never names it",
                            seat.name
                        );
                    }
                    assert!(
                        rendered.contains("jawata-fallback:"),
                        "{}: a code seat must be told the declaration a text search costs",
                        seat.name
                    );
                } else {
                    // AND THE TEXT SEATS MUST NOT BE TOLD TO FETCH FACTS. Before this, step 1
                    // of the shared loop told every seat to "find the work with the seat's own
                    // detectors (jawata tools)" — false for a seat whose input is an artifact,
                    // and the kind of instruction that sends an auditor looking for a tool.
                    assert!(
                        rendered.contains("no compiler fact to fetch")
                            && rendered.contains("judgement IS the product"),
                        "{}: a text seat must be told its judgement IS the product",
                        seat.name
                    );
                    // AND AN EMPTY `tools` MUST NOT READ AS "drives nothing", which is
                    // FALSE for two of the four text seats — review drives six store
                    // verbs and report drives `field` and `gh`, while spec-auditor and
                    // spec-editor genuinely drive none. Found by READING a rendered
                    // skill rather than by any gate: the first version of this
                    // paragraph told all four there was "no instrument to reach for".
                    assert!(
                        rendered.contains("does NOT mean this seat drives nothing"),
                        "{}: the empty-tools clause does not say what it does NOT mean, so a \
                         seat whose stance names store verbs is told it has no instruments",
                        seat.name
                    );
                    assert!(
                        !rendered.contains("jawata-fallback:"),
                        "{}: a text seat has nothing to fall back FROM",
                        seat.name
                    );
                }
        }
    }

    /// A text seat that names tools is not told its tools are empty; one that names none still is.
    #[test]
    fn a_text_seat_that_names_tools_is_not_told_its_tools_are_empty() {
        let with = |tools: &str| {
            format!(
                "---\nname: report\nmodel: m\ntools: {tools}\ngates: []\n\
                 ttl_secs: 60\nmax_iterations: 1\ncost_budget_usd: 0.1\n---\nbody\n"
            )
        };
        let empty_clause = "that is why `tools` is empty";

        // (a) A text seat that names `experience` is rendered with its tool named, and without
        // the clause that says its tools are empty.
        let named = crate::seat_file::parse_seat_definition(&with("[experience]"))
            .expect("a text seat that names a tool loads");
        let rendered = super::render_claude_skill(&named).expect("the seat renders");
        assert!(
            !rendered.contains(empty_clause),
            "a text seat that names tools is still told its tools are empty"
        );
        assert!(
            rendered.contains("`experience`"),
            "the rendered text does not name the seat's tool `experience` in backticks"
        );

        // (b) A text seat that names no tools keeps the old clause and the three phrases.
        let bare = crate::seat_file::parse_seat_definition(&with("[]"))
            .expect("a text seat with no tools loads");
        let rendered = super::render_claude_skill(&bare).expect("the seat renders");
        assert!(rendered.contains(empty_clause), "a text seat with no tools lost the old clause");
        assert!(rendered.contains("no compiler fact to fetch"), "the no-compiler-fact sentence is gone");
        assert!(rendered.contains("judgement IS the product"), "the judgement sentence is gone");
        assert!(
            rendered.contains("does NOT mean this seat drives nothing"),
            "the does-not-mean sentence is gone"
        );
    }

    /// D12's MEASURE, over the SHIPPED seats rather than a fixture: *"each seat file carries the
    /// task kind and the tools field."*
    ///
    /// The parser's own test proves the pairing refuses the two impossible shapes. It proves
    /// nothing about the eleven files that ship — a fixture passing is what this repository means
    /// by a gate that cannot fail. This drives every embedded seat through the real parser and
    /// asserts the population, so a seat added without a kind cannot reach a release.
    #[test]
    fn every_shipped_seat_that_names_no_tools_is_one_of_the_four_that_need_none() {
        let mut text = Vec::new();
        let mut code = Vec::new();
        for (file, body) in EMBEDDED_SEATS {
            let seat = crate::seat_file::parse_seat_definition(body)
                .unwrap_or_else(|e| panic!("{file} does not parse: {e}"));
            // A seat that names tools is not text-only (28h-bugfixes 2b_2, row 28hb-202): the list decides.
            if seat.tools.is_empty() {
                text.push(seat.name);
            } else {
                code.push(seat.name);
            }
        }

        // THE POPULATION, by his own ruling rather than by whatever the files happen to say:
        // *"the auditor and the communicator read text and use none; the architect must use
        // them; the production seats already do."* The architect is named in that sentence, so
        // its membership is asserted by name — if it ever drifts to `text` this fails loudly
        // rather than reporting a tidy count.
        //
        // AMENDED BY HIM 2026-12-07 (28h-bugfixes, z108), for the auditor: *"Sure an autitor can read java. How can it else compare
        // sprecs/requirements vs implementation?"* The spec-auditor audits built work against its spec, so it reads the codebase
        // and is a code seat; it is asserted by name, like the architect, so a drift back to `text` fails here.
        text.sort();
        code.sort();
        assert_eq!(
            text,
            vec!["btw", "consultant", "observer", "spec-editor"],
            "the seats that name no tools are the four whose input needs no instrument (the observer's is the window it is shown; btw's is the question)"
        );
        assert!(
            code.contains(&"architect".to_string()),
            "his ruling names the architect as a seat that MUST use the tools; it is {code:?}"
        );
        assert!(
            code.contains(&"spec-auditor".to_string()),
            "his word of 2026-12-07 makes the auditor a seat that reads the code; it is {code:?}"
        );
        assert_eq!(text.len() + code.len(), EMBEDDED_SEATS.len(), "every seat classified");
    }

    /// 28h z13': the plans repository is one private folder every sprint gets a folder in, and the seats that write into it need the engine's
    /// document tool (`files`, which writes text documents and never code). His words: "the main/principal needs to write there, the pm, the
    /// architect and maybe the test manager for a test concept as well." The architect did not carry it, so it could not write the
    /// ARCHITECTURE-<scope>.md its own seat file says it produces.
    #[test]
    fn the_seats_that_write_into_the_plans_repository_carry_the_document_tool() {
        let mut without = Vec::new();
        for wanted in ["main", "pm", "architect", "test-manager"] {
            let seat = EMBEDDED_SEATS
                .iter()
                .filter_map(|(_, body)| crate::seat_file::parse_seat_definition(body).ok())
                .find(|seat| seat.name == wanted)
                .unwrap_or_else(|| panic!("no shipped seat is named {wanted}"));
            if !seat.tools.iter().any(|tool| tool == "files") {
                without.push(wanted);
            }
        }
        assert!(without.is_empty(), "these seats write into the plans repository and do not list files: {without:?}");
    }

    /// D54 (h): `/setup` can start a project, and it starts one only in an empty folder, with no new seat.
    /// His words: "How is starting a new project, some setup seat?". Each clause below is one a later edit
    /// could drop without any other test noticing: the empty-folder guard (a new-project mode that may
    /// run in a folder with files in it overwrites them), the proof by running (a project started green on
    /// nobody's word), and the way back into the ordinary steps (a second declaration format).
    #[test]
    fn setup_can_start_a_project_but_only_in_an_empty_folder_and_proves_it_green() {
        let setup = utility_body("setup");
        assert!(setup.contains("NEW PROJECT mode"), "/setup has no new-project mode");
        for clause in [
            "Only an empty folder",
            "Never overwrite a file",
            "never turn an existing project into a new one",
            "Ask once, with a recommendation",
            "STEP 2 still\n  runs the green command",
            "`jawata-project.md` comes\n  out of the same confirmation",
            "No new seat",
        ] {
            assert!(setup.contains(clause), "the new-project mode lost the clause {clause:?}");
        }
        let new_project = setup.find("NEW PROJECT mode").unwrap();
        let first_step = setup.find("## STEP 1").unwrap();
        assert!(new_project < first_step, "the new-project mode must come before STEP 1, which it hands over to");
    }

    /// D16: `/btw` and `/brainstorm` ship as TWO commands, and what `/btw`
    /// writes has a reader with a moment that fires.
    ///
    /// The second half is the one this product has failed three times — a
    /// capability employed by nothing — so it is asserted in BOTH places the
    /// rule lives: the `/sprint` skill's editor step (which the front-door
    /// agent follows) and the spec-auditor seat's own disposition check (which
    /// runs as the auditor). One without the other is a reader that fires in
    /// the orchestrator and an auditor that never asks, or the reverse.
    #[test]
    fn btw_ships_beside_brainstorm_and_its_capture_file_has_a_reader() {
        let commands: Vec<&str> = UTILITY_MAP.iter().map(|(c, _)| *c).collect();
        for needed in ["btw", "brainstorm"] {
            assert!(
                commands.contains(&needed),
                "/{needed} does not ship; UTILITY_MAP holds {commands:?}"
            );
            assert!(
                !utility_body(needed).is_empty(),
                "/{needed} ships with an empty body"
            );
        }

        // TWO, not one: each must say what the other is for, or a later reader
        // merges them and the capture inherits the brainstorm's cost.
        let btw = utility_body("btw");
        let brainstorm = utility_body("brainstorm");
        assert!(
            btw.contains("INTERJECTION") && brainstorm.contains("opposite way from `/btw`"),
            "the two commands do not distinguish themselves from each other"
        );

        // The capture must NEVER reach the store directly — the one hard rule of
        // the triage, because the store refuses by gate what a capture carries.
        assert!(
            btw.contains("NEVER write to the experience store directly"),
            "/btw does not forbid the direct store write"
        );
        assert!(
            btw.contains("/memorize"),
            "/btw names no forwarding path for durable knowledge"
        );

        // THE READER, AND THE MOMENT IT FIRES — in both copies of the rule.
        let sprint = utility_body("sprint");
        assert!(
            sprint.contains("<plans folder>/btw/<project>.md"),
            "the /sprint editor step does not read the capture file, so nothing consumes \
             a capture and /btw writes to a file with no reader"
        );
        assert!(
            sprint.contains("consumed:"),
            "the /sprint step names no consumed marker, so every pass re-offers every \
             capture and the disposition cannot be checked"
        );
        // D54 (k), as 28h Stage 27 (z9) amended it: one folder per sprint in the workspace's planning folder, the plan in it, never in a
        // code repository or under ~/.claude/plans, and the raw committed and kept (28h-bugfixes D4a: never deleted).
        for clause in [
            "One folder per sprint",
            "`<planning folder>/<sprint>/`",
            "never a code repository",
            "never under `~/.claude/plans/`",
            "The raw is COMMITTED and\nkept, never deleted",
        ] {
            assert!(sprint.contains(clause), "the /sprint skill lost the folder rule clause {clause:?}");
        }
        let auditor = EMBEDDED_SEATS
            .iter()
            .find(|(f, _)| *f == "spec-auditor.md")
            .map(|(_, b)| *b)
            .expect("spec-auditor.md is embedded");
        assert!(
            auditor.contains("THE BASELINE INCLUDES THE CAPTURE FILE"),
            "the auditor's disposition check does not cover captures, so the editor's \
             reading of them is enforced by nobody"
        );
    }

    /// D17: the review seat's housekeeping runs unattended on a declared
    /// cadence, reports what it DID, and asks the user to rule on no list.
    ///
    /// The clause carrying the risk is the SPLIT, so that is what this asserts
    /// from both sides: a scheduled run must not reach the deletion screen, and
    /// a hand run must still have it. Asserting only the first would pass a
    /// seat that had quietly lost the user's say over their own store; only the
    /// second, a seat that still stops a timer run to ask.
    #[test]
    fn the_review_seat_runs_unattended_and_rules_on_no_list() {
        let (_, body) = EMBEDDED_SEATS
            .iter()
            .find(|(f, _)| *f == "review.md")
            .expect("review.md is embedded");
        let seat = crate::seat_file::parse_seat_definition(body).expect("review.md parses");

        // A declared cadence, parsed — not merely a line in the file.
        let schedule = seat
            .schedule
            .as_deref()
            .expect("the review seat declares no schedule, so its housekeeping is hand-run only");
        crate::seat_file::Schedule::parse(schedule)
            .unwrap_or_else(|e| panic!("review.md's schedule '{schedule}' does not parse: {e}"));

        // The scheduled half: no list goes up, and steps 4 and 5 are named as
        // not running — a scheduled run that reached them would be a timer
        // blocking on a human who is not there.
        assert!(
            body.contains("Nothing you produce asks him to rule on a list of entries"),
            "the scheduled mode does not forbid the list, which is D17's own clause"
        );
        assert!(
            body.contains("Steps 4 and 5 do not run"),
            "the scheduled mode does not say which steps it skips"
        );

        // The hand half: the user keeps the disposal of their own knowledge.
        assert!(
            body.contains("**BY HAND.** Every step, unchanged"),
            "the hand mode no longer keeps step 4's screen — a scheduled seat must not \
             cost the user their say over their own store"
        );

        // The bound an unattended run needs, and the number that bounds the
        // deletion list's meaning.
        assert!(
            body.contains("At most 25\n   repairs per run") || body.contains("At most 25 repairs per run"),
            "the unattended run declares no repair bound"
        );
        assert!(
            body.contains("conformance") && body.contains("2.3%"),
            "the seat does not carry the measured reason a scheduled run declines to delete"
        );

        // D17's third clause: kept as data, not rendered.
        assert!(
            body.contains("PER-TRIGGER SPLIT IS DATA, AND YOU DO NOT RENDER IT"),
            "the per-trigger ruling is not in the seat's text"
        );

        // And the firing is named rather than assumed — nothing in studio runs
        // a timer, which this seat must not let a reader take on trust.
        assert!(
            body.contains("the client's own cron"),
            "the seat does not say what fires its schedule, so a declared cadence reads \
             as a running timer"
        );
    }

    /// D14: every seat is told to read the project's own declaration before it
    /// starts, and to NAME its absence rather than infer the facts.
    ///
    /// THE RENDERED SKILL IS THE BRIEF THAT ACTUALLY SHIPS, which is why this
    /// gate reads it rather than the hosted runner's prompt. Measured while
    /// building D14: `run_seat`, `run_javadoc_writer` and `run_test_writer` have
    /// no caller outside runner.rs and all three sit in the hollow-wiring
    /// baseline, so the hosted brief is carried by nothing today. Every seat
    /// that runs, runs by stance handoff from one of these texts.
    #[test]
    fn every_rendered_seat_is_told_to_read_the_projects_declaration() {
        let decl = crate::seat_file::PROJECT_DECLARATION_FILE;
        for (file, body) in EMBEDDED_SEATS {
            let seat = crate::seat_file::parse_seat_definition(body)
                .unwrap_or_else(|e| panic!("{file} does not parse: {e}"));
            // All eleven, including the two that render no command of their own —
            // asserting only the rendered channel would skip them silently, and
            // D14 is about the brief EVERY seat gets.
            let contract = lane1_contract(&seat, &seat.name);
            assert!(
                contract.contains(decl),
                "{file}: the loop does not name the declaration file"
            );
            assert!(
                contract.contains("QUOTE its four facts"),
                "{file}: the loop does not say to QUOTE it — a seat told to 'consider' \
                 the project's facts summarises them, and a summary is where a guess hides"
            );
            assert!(
                contract.contains("If there is no such file, SAY SO"),
                "{file}: the loop does not require the ABSENCE to be named, which is \
                 the half D14 measures — an unnamed absence is indistinguishable from \
                 a project whose facts the seat quietly invented"
            );
            assert!(
                contract.contains("/setup"),
                "{file}: the loop names no way to create one"
            );
        }

        // And it reaches the rendered artifact, not only the contract that
        // builds it — the nine seats that render a command of their own, on
        // ALL THREE CHANNELS. The three renderers share one `lane1_contract`
        // call today, so asserting one channel is nearly a tautology over the
        // other two — nearly, and that gap is the point: a renderer that
        // stopped calling it and hand-built its own preamble would be caught
        // by the Claude gate alone and by nothing on the client the user
        // actually runs.
        for (channel, render) in [
            ("claude", render_claude_skill as fn(&crate::seat_file::SeatDefinition) -> Option<String>),
            ("cursor", render_cursor_command),
            ("antigravity", render_antigravity_skill),
        ] {
            let rendered: Vec<String> = EMBEDDED_SEATS
                .iter()
                .filter_map(|(_, body)| {
                    let seat = crate::seat_file::parse_seat_definition(body).ok()?;
                    render(&seat)
                })
                .collect();
            assert_eq!(
                rendered.len(),
                COMMAND_MAP.len(),
                "{channel}: every seat that declares a command must render one \
                 (spec-editor and spec-auditor live inside /sprint and declare none). \
                 DERIVED, and NOT a tautology: the left side is what the RENDERER \
                 actually produced, so a renderer that silently skipped a seat fails \
                 here. It was the literal 9 until round 4"
            );
            for skill in &rendered {
                assert!(
                    skill.contains(decl),
                    "{channel}: a rendered artifact omits the declaration file"
                );
            }
        }
    }

    /// D12's three remaining clauses, each a claim about a NAMED seat's own
    /// text: the audit round cap is a STOP in the spec-auditor's text, the
    /// architect's watch mode says a "no" is his decision rather than a logged
    /// finding, and the cataloguer carries its two burned steps.
    ///
    /// A text claim is checked as text — but not as a bare `contains`, which
    /// passes on a phrase and says nothing about whether the rule bites. Each
    /// clause is therefore checked at the point where it would be useless if
    /// absent: the cap at its stop-is-not-sign-off distinction, the "no" at
    /// its slot in the report structure, and the cataloguer's ask-step at its
    /// POSITION — a step that asks the lane AFTER the write is no step at all.
    #[test]
    fn three_named_seats_carry_the_clauses_d12_assigns_them() {
        let seat = |name: &str| -> &str {
            EMBEDDED_SEATS
                .iter()
                .find(|(f, _)| *f == format!("{name}.md"))
                .map(|(_, body)| *body)
                .unwrap_or_else(|| panic!("{name}.md is not embedded"))
        };

        // --- the spec-auditor: the cap is a STOP in its own text ---
        let auditor = seat("spec-auditor");
        assert!(
            auditor.contains("ROUND CAP IS YOURS TO STOP AT"),
            "the spec-auditor does not carry the round cap; it would live only in \
             the orchestrator's text, which is where it was forgotten"
        );
        assert!(
            auditor.contains("STOPPING IS NOT SIGNING OFF"),
            "the cap without that distinction is its dangerous half — an auditor \
             that stops by blessing an artifact it still has findings against"
        );

        // --- the architect: a "no" is a decision, and it has somewhere to go ---
        let architect = seat("architect");
        assert!(
            architect.contains("A \"NO\" IS HIS DECISION, NOT A FINDING YOU LOG"),
            "the architect does not carry the no-is-a-decision rule"
        );
        assert!(
            architect.contains("Decisions for you"),
            "the rule exists and the report structure gives its output no section \
             — a rule whose output has nowhere to go is dropped at the first run"
        );

        // --- the cataloguer: the ask comes BEFORE the write ---
        let cataloguer = seat("cataloguer");
        let ask = cataloguer
            .find("ASK THE LANE BEFORE YOU WRITE")
            .expect("the cataloguer does not carry the ask-the-lane step");
        let write = cataloguer
            .find("RECORD A JOB PER MEMBER")
            .expect("the cataloguer's write step moved or was renamed");
        assert!(
            ask < write,
            "the cataloguer asks the lane at byte {ask} and writes at {write} — an \
             ask after the write spends the budget it exists to protect"
        );
        assert!(
            cataloguer.contains("THE SECOND BURNED STEP"),
            "the cataloguer does not name its close-time record as the burned step \
             it is"
        );
    }

    /// The instruction block as the engine's `InstructionBlocks` test words it, three lines; `pm.md` no longer carries it (z40), and `chief-engineer.md` words the third line more fully. THE OTHER SIDE of this coupling is
    /// `PM_BLOCK` in jawata-mcp's `org.jawata.mcp.tests/.../execution/InstructionBlocksTest.java`, which holds
    /// the same three lines and parses them to a number, a tool and arguments. Change a word of the block in a
    /// seat file and this test goes red; change it here and the Java literal no longer matches what the seat
    /// teaches, which that file's comment tells whoever edits it to repeat.
    const PM_BLOCK: &str = "INSTRUCTION <n>\nTOOL: <engine tool name>\nARGUMENTS: <one JSON object, every argument the tool needs>";

    /// The same block as `chief-engineer.md` words it: two lines identical, the third saying more.
    const CHIEF_ENGINEER_ARGUMENTS: &str =
        "ARGUMENTS: <one JSON object, every argument the tool needs, none left to the worker>";

    /// The three lines of the block that starts at `INSTRUCTION <n>` in a seat file, trimmed, one per line.
    fn lead_block_in(seat: &str) -> String {
        let lines: Vec<&str> = seat.lines().map(str::trim).collect();
        let at = lines.iter().position(|l| *l == "INSTRUCTION <n>").expect("the seat prescribes an INSTRUCTION <n> block");
        lines[at..at + 3].join("\n")
    }

    /// D8 (28h S14): the block the pm and the chief engineer are told to write is the block the engine reads.
    /// This test holds the seat-file side to the literal above (equality with the text in the file, not an
    /// order of substrings). What it does NOT show is the engine reading the block: that is
    /// `InstructionBlocksTest` over the same literal.
    #[test]
    fn the_leads_instruction_block_in_the_seat_files_is_the_literal_the_engine_test_parses() {
        let seat = |name: &str| -> &str {
            EMBEDDED_SEATS
                .iter()
                .find(|(f, _)| *f == format!("{name}.md"))
                .map(|(_, body)| *body)
                .unwrap_or_else(|| panic!("{name}.md is not embedded"))
        };
        // z40: pm.md no longer carries the block (his ruling 2026-11-22: the pm does not slice a code change or hire the
        // developer; the chief engineer does), so the literal is held against chief-engineer.md only and the pm is pinned
        // to NOT prescribe one.
        assert!(
            !seat("pm").lines().any(|l| l.trim() == "INSTRUCTION <n>"),
            "pm.md prescribes an INSTRUCTION <n> block again: the pm does not slice a code change, the chief engineer does"
        );
        let chief = lead_block_in(seat("chief-engineer"));
        let expected = format!("{}\n{}", PM_BLOCK.rsplit_once('\n').expect("three lines").0, CHIEF_ENGINEER_ARGUMENTS);
        assert_eq!(expected, chief, "chief-engineer.md words the instruction block differently from the literal");
    }

    /// One sentence of a D17 measure, and the seat that must carry it. Sentences are compared with their
    /// whitespace collapsed, because the seat files wrap their lines.
    struct SpeedClause {
        id: &'static str,
        seat: &'static str,
        text: String,
    }

    /// Every sentence of D17's S1 to S7 as the pm and the worker carry them. The test-manager's half of S5
    /// and its S2 wording wait for his ruling on the two points recorded against that seat (R5, R6), so
    /// that file is not touched here. S6's number is typed: no seat file carries a limit line (28h z132).
    fn speed_clauses() -> Vec<SpeedClause> {
        let own = |id: &'static str, seat: &'static str, text: &str| SpeedClause { id, seat, text: text.to_string() };
        vec![
            own("S1", "pm", "THE PER-STEP GATE IS THE CHANGE-REACHABLE TEST SELECTION, NEVER THE FULL SUITE (D17 S1)."),
            own("S1", "pm", "Every step's gate line in a brief names the impacted selection it runs."),
            own("S1", "pm", "A full-suite run between checkpoints carries a written reason in the brief, or it is not issued."),
            own("S2", "pm", "THE FULL SUITE RUNS ONCE PER CHECKPOINT AND ALWAYS WHEN THE SHARED FIXTURE PROJECT CHANGED (D17 S2)."),
            own("S2", "pm", "The checkpoint gate is the full run, and a diff touching the fixture project forces the full run whatever the selection says."),
            own("S3", "pm", "THE AUDIT-ROUND CAP IS A STOP: THREE ROUNDS, FOUR AT THE OUTSIDE (D17 S3, his ruling of 2026-08-11)."),
            own("S3", "pm", "A round whose findings are all wording ends the audit."),
            own("S3", "pm", "A checkpoint record never carries a fifth round without his word beside it."),
            own("S4", "pm", "THE RECORD IS WRITTEN FROM GATE RESULTS, NEVER FROM THE ENGINEER'S NARRATIVE (D17 S4)."),
            own("S4", "pm", "Every number in a record sits beside the command that produced it, in the same action."),
            own("S5", "developer", "READ THE GATE'S OWN SUMMARY LINE, NEVER A WRAPPER'S STATUS (D17 S5)."),
            own("S5", "developer", "Whatever a gate prints goes to a file, and the summary line you read is the one in that file."),
            own("S5", "developer", "A call refused twice for the same reason changes shape or you stop and say so, and a repeat made only to read output you dropped is a defect of this seat."),
            own("S6", "developer", "YOUR CONTEXT ENDS WITH YOUR UNIT (D17 S6)."),
            own("S6", "developer", "You carry nothing from one instruction to the next."),
            own("S6", "developer", "Your reset budget is 80 tool steps: at 80 you stop and report where you are."),
            own("S7", "pm", "EVERY INSTRUCTION DECLARES THE SIZE OF WHAT IT PRODUCES, AND YOU DROP THE CONTEXT YOU DO NOT READ (D17 S7)."),
            own("S7", "pm", "The brief states the expected output size of each instruction (files changed, lines of answer); a run whose cost is an order off that size stops and reports, and what the next step does not read is dropped from the brief, not carried."),
            own("S7", "developer", "NAME THE SIZE OF WHAT YOU PRODUCE (D17 S7)."),
            own("S7", "developer", "Your report states the expected size of the output the instruction asks for, in files changed, before you call."),
            own("S7", "developer", "A run whose cost is an order of magnitude off that size stops and reports."),
        ]
    }

    /// The sentences, as `(requirement, sentence)`, that `texts(seat)` does not carry. `texts` gives the
    /// whitespace-collapsed text of a seat file, so the same check runs over the real files and over a copy
    /// with one sentence taken out.
    fn speed_clauses_missing(texts: &dyn Fn(&str) -> String) -> Vec<(&'static str, String)> {
        speed_clauses()
            .into_iter()
            .filter(|c| !texts(c.seat).contains(&c.text))
            .map(|c| (c.id, c.text))
            .collect()
    }

    fn collapsed_seat(name: &str) -> String {
        let body = EMBEDDED_SEATS
            .iter()
            .find(|(f, _)| *f == format!("{name}.md"))
            .map(|(_, body)| *body)
            .unwrap_or_else(|| panic!("{name}.md is not embedded"));
        body.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// The engine's `upward_message` answer gate reads any line of the pm's answer that carries the word
    /// "upward" near its start as an upward message, and then demands a Fact, a Cause and a Cost of it
    /// (`UpwardMessageGate` in jawata-mcp: no such line means none is owed). A real pm hire wrote
    /// "Upward message: none owed", which the gate refused as a message with all three missing (S12's
    /// real-brain run). So the stance must tell the pm that when nothing is owed it writes no line naming
    /// an upward message at all, and what to do instead of announcing it. Each sentence is compared with
    /// its whitespace collapsed, like the speed clauses.
    const NONE_OWED_SENTENCES: [&str; 3] = [
        "WHEN NO UPWARD MESSAGE IS OWED, THE ANSWER CARRIES NO LINE THAT NAMES ONE.",
        "The `upward_message` gate reads any line that has the word \"upward\" near its start as an upward message and demands a Fact, a Cause and a Cost of it, so \"Upward message: none owed\" is refused as a message with all three missing.",
        "THE FAILURE SHAPE TO REFUSE: announcing that nothing is owed; write no such line, and the absence of the message is the answer.",
    ];

    #[test]
    fn the_pm_is_told_that_a_message_not_owed_is_not_announced() {
        let pm = collapsed_seat("pm");
        let missing: Vec<&str> = NONE_OWED_SENTENCES.iter().copied().filter(|s| !pm.contains(s)).collect();
        assert!(missing.is_empty(), "pm.md no longer carries these sentences about a message that is not owed: {missing:?}");
    }

    /// D17 (28h S14): each of the seven seat-speed requirements is written in the seat that carries it. The
    /// pm carries S1 to S4 and the manager half of S7; the worker carries S5, S6 and the other half of S7.
    #[test]
    fn the_seat_files_carry_each_speed_requirement_d17() {
        let missing = speed_clauses_missing(&collapsed_seat);
        assert!(missing.is_empty(), "a seat no longer carries these D17 sentences: {missing:?}");
    }

    /// The proof that the check above can fail, for EVERY sentence: the same check, run over the seat texts
    /// with that one sentence taken out of an in-memory copy, names exactly that sentence and no other. No
    /// file is touched. And the cap is held to its number: the same text with TEN ROUNDS in place of THREE
    /// ROUNDS, FOUR AT THE OUTSIDE is caught as S3.
    #[test]
    fn taking_any_one_speed_sentence_out_of_its_seat_is_caught_by_name() {
        for clause in speed_clauses() {
            let missing = speed_clauses_missing(&|seat: &str| {
                let text = collapsed_seat(seat);
                if seat == clause.seat { text.replacen(&clause.text, "", 1) } else { text }
            });
            assert_eq!(
                vec![(clause.id, clause.text.clone())],
                missing,
                "removing D17 {} ({:?}) from {}.md was not caught by exactly that sentence",
                clause.id, clause.text, clause.seat
            );
        }
        let ten = speed_clauses_missing(&|seat: &str| {
            collapsed_seat(seat).replacen("THREE ROUNDS, FOUR AT THE OUTSIDE", "TEN ROUNDS, FOUR AT THE OUTSIDE", 1)
        });
        assert!(ten.iter().any(|(id, _)| *id == "S3"), "a cap changed to TEN ROUNDS must be caught as S3: {ten:?}");
    }

    /// R5 (the 28h spec's D15 row; the plan's item g, "Proposed default, 2026-11-05"): the test-manager may
    /// WIDEN beyond the engine's selection and may NOT narrow past an answer the engine calls unsafe. The
    /// spec's own recommendation is "widen yes, narrow-past no"; R6 (who decides what is compiled) is not
    /// adopted and is not held here. The sentences are written in the seat's own file, where the seat that
    /// has to refuse the shape reads them, and this holds them there.
    const R5_SENTENCES: [&str; 3] = [
        "THE SECOND FAILURE SHAPE TO REFUSE: NARROWING PAST AN ANSWER THE ENGINE CALLS UNSAFE (R5).",
        "You MAY widen: you may name more than the engine's selection names, up to the whole scope, because a longer run only strengthens the checks.",
        "You may NOT narrow past it: where `selectionVerdict.mayNarrow` is false, or the engine ran the whole scope and said why, you report that the whole scope runs and you never name a shorter set, whatever the time costs.",
    ];

    #[test]
    fn the_test_manager_widens_but_never_narrows_past_an_unsafe_answer_r5() {
        let seat = collapsed_seat("test-manager");
        let missing: Vec<&str> = R5_SENTENCES.iter().copied().filter(|sentence| !seat.contains(sentence)).collect();
        assert!(missing.is_empty(), "test-manager.md no longer carries these R5 sentences: {missing:?}");
    }

    /// 28f S19, "boundaries reachable at instruction time", read (his word 2026-11-06: the agent decides)
    /// as the package edges a slice must not cross, resolved live with `find_quality_issue
    /// kind=forbidden_edge` and listed in the lead's lead-in. The reading is recorded in the plan's S14
    /// row; the sentences sit in the chief engineer's own file, where the seat that writes the
    /// instruction reads them, and this holds them there.
    const BOUNDARIES_SENTENCES: [&str; 3] = [
        "WHEN YOU WRITE THE INSTRUCTIONS FOR A SLICE, YOU LIST THE EDGES THE SLICE MUST NOT CREATE, TAKEN FROM THE PLAN OR THE ARCHITECTURE YOU WERE GIVEN, never from your own guess.",
        "answers whether that edge exists today, and you write its answer beside the pair as one line `BOUNDARIES: <from> must not depend on <forbidden> (today: <n> violations)`",
        "THE FAILURE SHAPE TO REFUSE: an instruction for a move or an extraction that names its target and says nothing of the edges it must not cross",
    ];

    /// The pm's half: the lines reach the worker through its brief and are checked by a gate step, which is what makes them more than a request.
    const PM_BOUNDARIES_SENTENCES: [&str; 2] = [
        "WHO HIRES THE WORKER, AND THE BOUNDARIES LINES THAT GO INTO ITS BRIEF (28f S19; his ruling of 2026-11-22: the pm does not hire the developer).",
        "and adds one gate step `find_quality_issue(kind=forbidden_edge, from=…, forbidden=…)` per line, so the edge is checked after the worker has acted and not only asked for beforehand.",
    ];

    /// 28h Stage 27 (z2), his words 2026-11-19: *"The best would be just to inject the sentence 'Do not edit code, but hire a PM; only md file
    /// edits allow'"*. The main seat and every lead carries it, with the seat it hires named, so a brain that has an editor of its own (Cursor's
    /// agent, which runs in its normal mode so that it keeps `hire`) is told in its prompt what the engine can only flag afterwards.
    const NO_CODE_SENTENCES: [(&str, &str); 3] = [
        // main's no-code rule holds with autocontinue on only (his ruling of 2026-12-01); off, it makes an ordered change itself
        ("main", "Only documents, data and pictures (.md, .csv, .png and the like) are written by you in this state, with `files`."),
        ("pm", "Do not edit code, but hire the chief engineer; only documents, data and pictures (.md, .csv, .png and the like) may be written."),
        ("chief-engineer", "Do not edit code, but hire a developer; only documents, data and pictures (.md, .csv, .png and the like) may be written."),
    ];

    /// Finding 28h-C27-17: the chief engineer's call to `lookup` (read-only git status, log, diff) was refused TOOL_NOT_ALLOWED, because the tool
    /// was not on its list. A chief engineer reading what changed needs it, and reading changes nothing.
    #[test]
    fn the_chief_engineer_may_read_what_changed_with_lookup() {
        let seat = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "chief-engineer.md").map(|(_, body)| *body).expect("chief-engineer.md is embedded");
        let tools = seat.lines().find_map(|l| l.strip_prefix("tools:")).expect("the chief engineer lists its tools");
        assert!(tools.split(|c: char| c == ',' || c == '[' || c == ']').any(|t| t.trim() == "lookup"), "the chief engineer cannot call lookup: {tools}");
    }

    #[test]
    fn the_main_seat_and_every_lead_tell_the_brain_not_to_edit_code_but_to_hire() {
        let missing: Vec<&str> = NO_CODE_SENTENCES
            .iter()
            .filter(|(seat, sentence)| !collapsed_seat(seat).contains(sentence))
            .map(|(seat, _)| *seat)
            .collect();
        assert!(missing.is_empty(), "these seats do not carry their no-code sentence: {missing:?}");
    }

    #[test]
    fn the_chief_engineer_lists_the_edges_a_slice_must_not_cross() {
        let seat = collapsed_seat("chief-engineer");
        let missing: Vec<&str> = BOUNDARIES_SENTENCES.iter().copied().filter(|s| !seat.contains(s)).collect();
        assert!(missing.is_empty(), "chief-engineer.md no longer carries these boundaries sentences: {missing:?}");
    }

    #[test]
    fn the_pm_carries_the_boundaries_to_the_worker_and_gates_each_one() {
        let seat = collapsed_seat("pm");
        let missing: Vec<&str> = PM_BOUNDARIES_SENTENCES.iter().copied().filter(|s| !seat.contains(s)).collect();
        assert!(missing.is_empty(), "pm.md no longer carries these boundaries sentences: {missing:?}");
    }

    /// The proof that the check above can fail, for every sentence: the same text with that one sentence
    /// taken out of an in-memory copy is missing exactly that sentence.
    #[test]
    fn taking_a_boundaries_sentence_out_of_the_chief_engineer_is_caught_by_name() {
        let whole = collapsed_seat("chief-engineer");
        for sentence in BOUNDARIES_SENTENCES {
            let without = whole.replacen(sentence, "", 1);
            let missing: Vec<&str> = BOUNDARIES_SENTENCES.iter().copied().filter(|s| !without.contains(s)).collect();
            assert_eq!(vec![sentence], missing, "removing {sentence:?} was not caught as exactly that sentence");
        }
    }

    /// 28hb-192: a hired developer writes only into a folder whose name ends in `-evidence`; the engine
    /// refuses any other folder with OUTSIDE_EVIDENCE_FOLDER. The pm and the chief engineer each say so once.
    const EVIDENCE_FOLDER_SENTENCE: &str = "A developer writes only into a folder whose name ends in -evidence; name the evidence file's folder so.";

    #[test]
    fn a_developer_writes_only_into_an_evidence_folder_and_both_leads_say_so() {
        let mut problems: Vec<String> = Vec::new();
        for seat in ["pm", "chief-engineer"] {
            let text = collapsed_seat(seat);
            let count = text.matches(EVIDENCE_FOLDER_SENTENCE).count();
            if count != 1 {
                problems.push(format!("{seat}.md carries the evidence-folder sentence {count} times, expected exactly once"));
            }
        }
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Phase 2b_1 item 4 (c): a lead reads the tool shapes of a seat it hires before it writes a call into that
    /// seat's instruction. The sentence is the same in pm, chief-engineer and test-manager.
    const TOOL_SHAPES_SENTENCE_OPENING: &str = "read that seat's tool shapes with `lookup(kind=\"seat_tools\"";

    #[test]
    fn a_lead_reads_its_hires_tool_shapes_before_it_writes_a_call() {
        let mut problems: Vec<String> = Vec::new();
        for seat in ["pm", "chief-engineer", "test-manager"] {
            let text = collapsed_seat(seat);
            let count = text.matches(TOOL_SHAPES_SENTENCE_OPENING).count();
            if count != 1 {
                problems.push(format!("{seat}.md carries the tool-shapes sentence {count} times, expected exactly once"));
            }
        }
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Phase 2b_1 item 6: ask and widen moved from `hire` to `team`, so no seat text may tell a lead to call
    /// `hire` with either action.
    #[test]
    fn no_seat_text_tells_a_lead_to_ask_or_widen_through_hire() {
        let retired = [r#"hire(action="ask""#, r#"hire(action="widen""#, "hire(action=ask", "hire(action=widen"];
        let mut problems: Vec<String> = Vec::new();
        for (file, body) in EMBEDDED_SEATS {
            let text = body.split_whitespace().collect::<Vec<_>>().join(" ");
            for needle in retired {
                if text.contains(needle) {
                    problems.push(format!("{file} tells a lead to call {needle}"));
                }
            }
        }
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// Phase 2b_1 item 7: a plan that ends in a release is carried out with autocontinue on; the version is
    /// bumped through the engine's git tool, and the seat texts say so.
    #[test]
    fn a_release_plan_runs_with_autocontinue_on_and_bumps_through_the_engine() {
        let mut problems: Vec<String> = Vec::new();
        for seat in ["main", "pm"] {
            let text = collapsed_seat(seat);
            let count = text.matches(r#"git(action="bump"#).count();
            if count != 1 {
                problems.push(format!("{seat}.md names git(action=\"bump\" {count} times, expected exactly once"));
            }
        }
        let manager = collapsed_seat("test-manager");
        for needle in ["build/release-gate.sh", "as a background job"] {
            if !manager.contains(needle) {
                problems.push(format!("test-manager.md does not contain {needle:?}"));
            }
        }
        if !collapsed_seat("tester").contains("A full suite is started as a background shell job") {
            problems.push("tester.md does not say A full suite is started as a background shell job".to_string());
        }
        let main = collapsed_seat("main");
        if !main.contains("the release of a plan runs with autocontinue ON") {
            problems.push("main.md does not say the release of a plan runs with autocontinue ON".to_string());
        }
        if main.contains("so a release is yours with that shell") {
            problems.push("main.md still says so a release is yours with that shell".to_string());
        }
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// 28i step 1.9 (d) B3: main hires the release manager on his release word; main names no git release action.
    #[test]
    fn main_hires_the_release_manager_and_names_no_git_release_action() {
        let mut problems: Vec<String> = Vec::new();
        let main = collapsed_seat("main");
        if main.contains(r#"git(action="release""#) {
            problems.push("main.md still names git(action=\"release\"".to_string());
        }
        for needle in [r#"hire(seat="release-manager""#, "build/release-gate.sh"] {
            if !main.contains(needle) {
                problems.push(format!("main.md does not contain {needle:?}"));
            }
        }
        if main.contains("publish(") {
            problems.push("main.md names publish( , which its tool list lacks".to_string());
        }
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// 28i step 1.9 (d) B4: the release gate on a release commit is the release manager's, not a tester's hire.
    #[test]
    fn test_manager_leaves_the_release_gate_to_the_release_manager() {
        let mut problems: Vec<String> = Vec::new();
        let manager = collapsed_seat("test-manager");
        let wanted = "the release manager starts `build/release-gate.sh` once on that commit as a background job";
        if !manager.contains(wanted) {
            problems.push(format!("test-manager.md does not contain {wanted:?}"));
        }
        if manager.contains("you hire one tester that starts `build/release-gate.sh`") {
            problems.push("test-manager.md still says you hire one tester that starts build/release-gate.sh".to_string());
        }
        if !manager.contains("A FULL SUITE IS STARTED BY A TESTER YOU HIRE") {
            problems.push("test-manager.md lost A FULL SUITE IS STARTED BY A TESTER YOU HIRE".to_string());
        }
        if manager.contains("publish(") {
            problems.push("test-manager.md names publish( , which its tool list lacks".to_string());
        }
        assert!(problems.is_empty(), "{problems:?}");
    }

    /// 28h S24 (D55), M15: a lead that hires is told that `hire` answers at once with the hire's name and
    /// that the result arrives later as a new turn. The three sentences below sit, word for word, in every
    /// seat that leads (main, the pm and the chief engineer), where the brain that has to stop waiting reads them.
    const HIRE_PROTOCOL_SENTENCES: [&str; 4] = [
        "A HIRE RETURNS AT ONCE WITH ITS NAME, AND ITS RESULT ARRIVES LATER AS A NEW TURN (28h S24, D55).",
        "THE FAILURE SHAPE TO REFUSE: reading the at-once answer of a hire as its result, or holding your turn open to wait for it.",
        // claims are by file (28h Stage 28 item 10): each lead words what to name, and all three say what a refused claim means
        "a running hire's is refused naming the holder, and you then wait for that hire's report or choose a different slice.",
        // D56 (a): the review before sending is gone; each lead puts its hires' results into its reader's terms itself.
        "PASS A HIRE'S RESULT UP IN YOUR READER'S TERMS (28h D56): say what was done or decided, what it means for whoever reads you, and what is still open; code detail goes below that or stays out, because nothing between you and your reader rewrites your text.",
    ];

    #[test]
    fn every_lead_is_told_that_a_hire_answers_at_once_and_its_result_comes_as_a_turn() {
        for seat in ["main", "pm", "chief-engineer"] {
            let text = collapsed_seat(seat);
            let missing: Vec<&str> = HIRE_PROTOCOL_SENTENCES.iter().copied().filter(|s| !text.contains(s)).collect();
            assert!(missing.is_empty(), "{seat}.md no longer carries these hire-protocol sentences: {missing:?}");
        }
    }

    /// The proof that the check above can fail, for every sentence in every lead: the same text with that
    /// one sentence taken out of an in-memory copy is missing exactly that sentence.
    #[test]
    fn taking_a_hire_protocol_sentence_out_of_a_lead_is_caught_by_name() {
        for seat in ["main", "pm", "chief-engineer"] {
            let whole = collapsed_seat(seat);
            for sentence in HIRE_PROTOCOL_SENTENCES {
                let without = whole.replacen(sentence, "", 1);
                let missing: Vec<&str> = HIRE_PROTOCOL_SENTENCES.iter().copied().filter(|s| !without.contains(s)).collect();
                assert_eq!(vec![sentence], missing, "removing {sentence:?} from {seat}.md was not caught as exactly that sentence");
            }
        }
    }

    /// A REGRESSION LOCK, labelled as one: it holds the rules that justify the `ux` seat's
    /// existence, so that deleting one no longer passes the whole suite (the C7 audit found it
    /// would). It does not prove the seat WORKS - a stance cannot be tested for that - only that
    /// the clauses C7 depends on are still written down.
    ///
    /// It counts OCCURRENCES rather than testing presence. A first version asked only whether a
    /// phrase appeared, and deleting the U-FOUR heading left it green because the body says the
    /// same words again: a mutation that stays green had found that the lock was decoration.
    /// Each minimum is the number of times the phrase is written today, so removing any one
    /// occurrence fails; adding more is free.
    #[test]
    fn the_ux_seat_keeps_the_rules_that_justify_it() {
        let (_, body) = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "ux.md").expect("ux.md is embedded");
        let text = body.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
        for (needle, minimum, why) in [
            ("asked for by nothing", 1, "U-THREE's finding phrase"),
            ("approved itself", 2, "U-FOUR: a plan-declared deviation reaches the human as a decision"),
            ("owed to him as a decision", 1, "U-FOUR's consequence, not only its heading"),
            ("the one seat exempt", 1, "C7's clause 4: the exemption is declared in writing"),
            ("never edit a component", 1, "the seat proposes and never builds"),
            ("census", 7, "U-ONE: the count that can fail"),
        ] {
            let found = text.matches(needle).count();
            assert!(found >= minimum, "ux.md says {needle:?} {found} time(s), needs {minimum} - {why}");
        }
    }

    /// The seats view READS `purpose` and `fires` from the seat's own file. A shipped seat that
    /// declares neither would render as a blank row, which looks like a seat with nothing to
    /// say rather than a missing field — so the requirement is held here, on the shipped set.
    #[test]
    fn every_shipped_seat_declares_what_it_is_for_and_when_it_fires() {
        for (file, body) in EMBEDDED_SEATS {
            let seat = crate::seat_file::parse_seat_definition(body)
                .unwrap_or_else(|e| panic!("{file} does not parse: {e}"));
            assert!(!seat.purpose.trim().is_empty(), "{file} declares no 'purpose:'");
            assert!(!seat.fires.trim().is_empty(), "{file} declares no 'fires:'");
        }
    }

    /// R1.1 pre-J P9 (row 28i-R11main-15): the pin is on the text because the text is the enforcement for a hired seat.
    #[test]
    fn the_seat_texts_leave_the_step_tests_and_their_reach_to_the_test_manager() {
        let (_, pm) = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "pm.md").expect("pm.md is embedded");
        let (_, chief) = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "chief-engineer.md").expect("chief-engineer.md is embedded");
        let (_, manager) = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "test-manager.md").expect("test-manager.md is embedded");
        for literal in ["ARE THE TEST MANAGER'S", "word for word", "add no test of your own"] {
            assert!(pm.contains(literal), "pm.md lacks the literal '{literal}'");
            assert!(chief.contains(literal), "chief-engineer.md lacks the literal '{literal}'");
        }
        assert!(
            manager.contains("you weigh the reach against the effort"),
            "test-manager.md lacks the literal 'you weigh the reach against the effort'"
        );
    }

    /// 28h z132, his ruling of 2026-11-26: a hire has no limit of time, cost or number of tool calls, so no shipped seat declares one.
    #[test]
    fn no_shipped_seat_declares_a_limit_line() {
        for (file, body) in EMBEDDED_SEATS {
            let frontmatter = body
                .split("\n---")
                .next()
                .unwrap_or_else(|| panic!("{file} has no frontmatter"));
            for line in frontmatter.lines() {
                assert!(
                    !["ttl_secs:", "cost_budget_usd:", "max_tool_steps:"].iter().any(|k| line.starts_with(k)),
                    "{file} declares a limit no hire has: {line}"
                );
            }
        }
    }

    #[test]
    fn every_seat_file_is_embedded_and_the_prose_counts_match() {
        let seats_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../seats");
        let mut on_disk: Vec<String> = fs::read_dir(&seats_dir)
            .expect("seats/ is readable from the crate root")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".md"))
            .collect();
        on_disk.sort();
        let mut embedded: Vec<String> =
            EMBEDDED_SEATS.iter().map(|(f, _)| (*f).to_string()).collect();
        embedded.sort();
        assert_eq!(
            embedded, on_disk,
            "every seats/*.md must be embedded — a seat definition registered \
             nowhere is shipped in no binary and reaches no client, however \
             finished the file itself looks"
        );

        // A command may only name a seat that actually exists…
        let definitions = seats();
        for (seat_name, command) in COMMAND_MAP {
            assert!(
                definitions.iter().any(|s| s.name == seat_name),
                "/{command} maps to seat '{seat_name}', which is not an embedded seat"
            );
        }
        // …and every command actually renders into the deployed list.
        let rendered = render_conductor_section(&definitions, "claude").join("\n");
        for (seat_name, command) in COMMAND_MAP {
            // A direct role has a line of its own; a hired helper is named with its word on the one shared line.
            let shown = if HIRED_SEATS.contains(&seat_name) {
                format!("{seat_name} (`/{command}`)")
            } else {
                format!("- {seat_name} (`/{command}`)")
            };
            assert!(
                rendered.contains(&shown),
                "/{command} is registered but renders into no client's command list:\n{rendered}"
            );
        }

        // The prose counts are DERIVED. A hand-typed "seven" is how the
        // deployed rule block kept announcing a roster that had changed.
        assert!(
            rendered.contains(&format!("jawata ships {} SEATS.", EMBEDDED_SEATS.len())),
            "the generated prose must count the seats it actually ships:\n{rendered}"
        );
        assert!(
            rendered.contains(&format!("{} are direct roles", COMMAND_MAP.len() - HIRED_SEATS.len())),
            "the generated prose must count the direct roles it actually renders:\n{rendered}"
        );

        // The /sprint pair renders NO command — a rule, not a roster entry.
        assert_eq!(command_for("spec-editor"), None);
        assert_eq!(command_for("spec-auditor"), None);
    }

    /// C11-7: ONE source for what a seat is for. The command picker, the roster in the rule
    /// block and the phrase table all carry the first sentence of the seat file's own `purpose:`
    /// — the line the Seats view shows a person deciding on the switch.
    #[test]
    fn every_description_is_read_off_the_seats_own_purpose() {
        let definitions = seats();
        let roster = render_conductor_section(&definitions, "claude").join("\n");
        let phrases = render_phrase_table(&definitions);
        for (seat_name, command) in COMMAND_MAP {
            let seat = definitions.iter().find(|s| s.name == seat_name).expect("embedded");
            let purpose = seat.purpose.trim();
            let first = purpose.split(". ").next().unwrap();
            assert!(!first.is_empty(), "{seat_name} declares a purpose");
            let skill = render_claude_skill(seat).unwrap();
            let line = skill.lines().find(|l| l.starts_with("description:")).unwrap();
            assert!(line.contains(first), "{seat_name}: the picker reads its purpose: {line}");
            if HIRED_SEATS.contains(&seat_name) {
                // The helpers share one line, which names each with its word and carries no purposes: the block sits in every
                // session's context under a line budget. Their purpose is in the picker line checked above.
                assert!(roster.contains(&format!("{seat_name} (`/{command}`)")), "{seat_name}: named with its word:\n{roster}");
            } else {
                assert!(
                    roster.contains(&format!("- {seat_name} (`/{command}`) — {first}")),
                    "{seat_name}: the roster line is its purpose:\n{roster}"
                );
            }
            if PHRASE_MAP.iter().any(|(_, c)| *c == command) {
                assert!(phrases.contains(first), "{seat_name}: and so is its phrase row");
            }
        }
    }

    /// 28h D58 (g): a description that opens with the role's title says nothing by itself, so the picker and the roster read on.
    #[test]
    fn a_description_that_opens_with_the_roles_title_shows_what_the_role_does() {
        let shown = |purpose: &str| {
            let mut seat = seats().into_iter().find(|s| s.name == "pm").expect("embedded");
            seat.purpose = purpose.to_string();
            seat_description(&seat)
        };
        assert_eq!(
            shown("The test lead. Runs only the tests a change needs. Hired by the PM."),
            "The test lead. Runs only the tests a change needs. (jawata pm seat)"
        );
        assert_eq!(
            shown("Writes down what each class is for, so later questions are answered from that. Hired by main."),
            "Writes down what each class is for, so later questions are answered from that. (jawata pm seat)"
        );
        assert_eq!(shown("The observer."), "The observer. (jawata pm seat)");
    }

    /// 28h z140 (D48): the consultant is another vendor's agent, so its typed command hires it instead of running it in the agent that
    /// typed the command, and its verdict reaches the person word for word.
    #[test]
    fn the_consultants_command_hires_it_and_never_runs_it_in_the_typing_agent() {
        let consultant = seats().into_iter().find(|s| s.name == "consultant").expect("the consultant ships");
        assert_eq!(command_for("consultant"), Some("consult"));
        assert!(!consultant.edits_files(), "it changes nothing");
        assert!(consultant.tools.is_empty(), "it sees the text it is given and nothing else");
        for render in [render_claude_skill, render_cursor_command, render_antigravity_skill] {
            let body = render(&consultant).expect("a command");
            assert!(body.contains("hire(hirer=\"main\", seat=\"consultant\""), "{body}");
            assert!(body.contains(CONSULTANT_FILE_PLACE), "{body}");
            assert!(!body.contains("you run the seat yourself"), "{body}");
            assert!(body.contains("WORD FOR WORD"), "{body}");
        }
    }

    /// 28h D58 (g): a description is what the person reads on the Seats page and in the command picker, so it is written in plain words,
    /// with no word in capitals standing for a verdict or a term.
    #[test]
    fn a_roles_description_holds_no_word_written_in_capitals() {
        for seat in seats() {
            let shouted: Vec<&str> = seat
                .purpose
                .split(|c: char| !c.is_alphabetic())
                .filter(|word| word.len() >= 3 && word.chars().all(char::is_uppercase))
                .collect();
            assert!(shouted.is_empty(), "{}: {shouted:?} in: {}", seat.name, seat.purpose);
        }
    }

    #[test]
    fn the_ux_seat_is_typed_phrased_and_given_a_firing_point() {
        // C7-1: the seat existed and nothing could employ it. Three ways in, each asserted
        // where a person or an agent would meet it, not where it is declared.
        let definitions = seats();
        let ux = definitions.iter().find(|s| s.name == "ux").expect("the ux seat ships");
        assert_eq!(command_for("ux"), Some("ux"), "a person can type it");
        let skill = render_claude_skill(ux).expect("it renders a command like /refactor does");
        assert!(skill.starts_with("---\nname: ux\n"), "{skill}");
        let rendered = render_conductor_section(&definitions, "claude").join("\n");
        assert!(rendered.contains("- ux (`/ux`)"), "the roster names it:\n{rendered}");
        assert!(
            rendered.contains("- ux (`/ux`) — at any diff that changes a view"),
            "and the firing rule sends the agent to it at the moment a view changes:\n{rendered}"
        );
        assert!(
            render_phrase_table(&definitions).contains("review this view"),
            "and plain words reach it where there is no command channel"
        );
    }

    #[test]
    fn a_seat_that_declares_itself_exempt_is_not_told_to_run_the_compile_gate() {
        // C7-2: the generated command handed EVERY seat `compile_workspace` as its always-gate,
        // so the one seat whose file says it is exempt would have been contradicted by its own
        // command the day it got one.
        let definitions = seats();
        let ux = definitions.iter().find(|s| s.name == "ux").unwrap();
        let arch = definitions.iter().find(|s| s.name == "architect").unwrap();
        assert!(ux.gate_exempt, "ux.md declares gate_exempt in its own frontmatter");
        assert!(!arch.gate_exempt, "and the exemption is not the default");
        let ux_skill = render_claude_skill(ux).unwrap();
        assert!(ux_skill.contains("EXEMPT from the gate rule"), "{ux_skill}");
        assert!(
            !ux_skill.contains("always: `compile_workspace`"),
            "an exempt seat is not told to run the Java gate:\n{ux_skill}"
        );
        assert!(
            render_claude_skill(arch).unwrap().contains("always: `compile_workspace`"),
            "every other seat still is"
        );
    }

    #[test]
    fn the_roster_sentence_counts_the_pipeline_pair_and_names_the_hired_seats() {
        // C7-3: the sentence computed "total minus direct" and announced five seats living in
        // /sprint while only two do; pm and test-manager are neither typed nor in the pipeline.
        let definitions = seats();
        let rendered = render_conductor_section(&definitions, "claude").join("\n");
        assert!(
            rendered.contains(&format!("{} live in /sprint", PIPELINE_SEATS.len())),
            "{rendered}"
        );
        assert!(
            rendered.contains("11 are direct roles; 2 live in /sprint; 5 are hired helpers you can also call by their word"),
            "{rendered}"
        );
        // 28h z73: who hires whom is the engine's tree, never "the principal" for all four; the old sentence told a principal to hire the
        // test manager, which the engine refuses.
        assert!(
            rendered.contains(
                "hired by main: consultant (`/consult`) + pm (`/pm`); hired by pm: chief-engineer (`/chief-engineer`) + test-manager (`/test-manager`); \
                 hired by no seat: observer (`/observer`). Each also runs when you type its word"
            ),
            "{rendered}"
        );
        assert!(!rendered.contains("hired by the principal"), "{rendered}");
        assert_eq!(
            COMMAND_MAP.len() + PIPELINE_SEATS.len() + ["developer", "senior-developer", "btw", "tester", "release-manager"].len(),
            EMBEDDED_SEATS.len(),
            "every embedded seat is typed, in the pipeline, or one of the five no person types (release-manager has no mapped command: the pm decided it ships without one while the person's own `release` command exists) — none uncounted; the hired helpers are typed too"
        );
        assert!(
            HIRED_SEATS.iter().all(|seat| command_for(seat).is_some()),
            "a hired helper without a word of its own could not be called, which is the ruling this list carries out"
        );
        assert_eq!(
            rendered.lines().filter(|line| line.starts_with("- pm") || line.starts_with("- chief-engineer")).count(),
            0,
            "the hired helpers share the one line; a row each would take the block over its line budget"
        );
    }

    #[test]
    fn unmapped_seats_render_no_command() {
        for seat in seats() {
            if command_for(&seat.name).is_none() {
                assert!(render_claude_skill(&seat).is_none(), "{}", seat.name);
                assert!(render_cursor_command(&seat).is_none(), "{}", seat.name);
            }
        }
    }

    #[test]
    fn claude_skill_embeds_contract_and_stance() {
        let seat = seats()
            .into_iter()
            .find(|s| s.name == "javadoc-writer")
            .unwrap();
        let skill = render_claude_skill(&seat).expect("mapped");
        assert!(skill.starts_with("---\nname: javadocs\n"), "frontmatter name");
        assert!(skill.contains("description: \""), "frontmatter description");
        assert!(skill.contains("GENERATED by jawata-studio"), "provenance marker");
        assert!(skill.contains("1. DETECT"), "loop contract");
        assert!(skill.contains("4. PROPOSE"), "propose-mode taught");
        assert!(skill.contains("experience(kind=record"), "store record taught");
        assert!(skill.contains("compile_workspace"), "always gate named");
        assert!(
            skill.contains("-Xdoclint:all"),
            "docs gate named for the docs-gated seat"
        );
        // The stance itself, verbatim.
        assert!(skill.contains("GROUNDED PROSE ONLY"), "stance embedded");
    }

    /// Every seat's RECORD step must teach what an experience owes, because the
    /// engine's form gate REFUSES a `lesson` that carries no situation and no
    /// verdict.
    ///
    /// This is the producer side of a contract the engine tightened. A seat
    /// whose instructions still say "record a lesson with a summary" sends a
    /// payload the store rejects, and the seat run ends with its outcome
    /// unrecorded — silently, because a seat has no reason to re-read the
    /// response it discards. The engine-side gate cannot see this, and neither
    /// can any engine test: the producer lives in another repository.
    /// The architect is the FIRST PRODUCTION CONSUMER of the anchorless lane, and
    /// a consumer that exists only in a plan is not a consumer.
    ///
    /// A design question carries no symbol, package or operation, so ordinary
    /// recall cannot serve it — the two-step nominate/decide path is the only way
    /// the store can answer one. If the seat's own text does not tell it to make
    /// both calls, the engine ships a lane nothing walks down, which is the
    /// wired-not-built failure this codebase has now recorded five times.
    ///
    /// The abstention half is asserted separately and deliberately: a seat told to
    /// nominate but not told that selecting NOTHING is a real answer will pick the
    /// closest candidate, and a design built on a past experience that does not
    /// transfer is worse than one built on none.
    #[test]
    fn the_architect_seat_consults_the_store_and_is_told_it_may_choose_nothing() {
        let architect = seats()
            .into_iter()
            .find(|s| s.name == "architect")
            .expect("the architect seat ships, under its own name (the /refactor command \
                     is how it is invoked, not what it is called)");
        let skill = render_claude_skill(&architect).expect("it renders as a skill");

        assert!(
            skill.contains("kind=nominate") && skill.contains("kind=decide"),
            "the architect must call BOTH operations: ranking is not an answer, and a \
             nomination nobody decides on leaves the question unanswered"
        );
        assert!(
            skill.contains("SELECTING NOTHING"),
            "and it must be told that choosing none is a real answer — otherwise it \
             takes the closest candidate, and closest is not applicable"
        );
    }

    #[test]
    fn every_seat_teaches_what_an_experience_owes() {
        for seat in seats() {
            let Some(skill) = render_claude_skill(&seat) else {
                continue;
            };
            assert!(
                skill.contains("`situation`") && skill.contains("`verdict`"),
                "seat '{}' tells agents to record a lesson without naming the two \
                 fields the store requires — every outcome it records is refused",
                seat.name
            );
            assert!(
                skill.contains("failed_avoid"),
                "seat '{}' names no verdict vocabulary, so an agent must guess one \
                 and the store refuses whatever it guesses",
                seat.name
            );
        }
    }

    /// studio#44: a Cursor SKILL now, so it opens with the frontmatter Cursor
    /// requires rather than with the heading. `name` MUST match the folder the
    /// deploy writes it into — assert that here, because the folder is chosen
    /// in a different module and a mismatch is a skill Cursor silently ignores.
    #[test]
    fn cursor_command_embeds_contract_and_stance() {
        let seat = seats().into_iter().find(|s| s.name == "test-writer").unwrap();
        let cmd = render_cursor_command(&seat).expect("mapped");
        assert!(cmd.starts_with("---\nname: cover\n"), "{cmd}");
        assert!(cmd.contains("description: \""), "Cursor requires a description");
        assert!(
            cmd.contains("disable-model-invocation: true"),
            "a seat is invoked deliberately, which is what Cursor's own converter              records for a command"
        );
        assert!(cmd.contains("# /cover — the jawata test-writer seat"));
        assert!(cmd.contains("1. DETECT") && cmd.contains("4. PROPOSE"));
        assert!(
            cmd.contains("coverage_mutation"),
            "tests gate named for the tests-gated seat"
        );
        assert!(cmd.contains(&seat.stance), "stance embedded verbatim");
    }

    #[test]
    fn commands_never_leak_runner_only_fields() {
        // Audit observation 1 (25a KEEP round): model/tier/ceilings are the
        // hosted runner's concern — the front-door agent runs as itself. Pin
        // it so a future renderer edit cannot reintroduce a leak silently.
        for seat in seats() {
            for rendered in [
                render_claude_skill(&seat),
                render_cursor_command(&seat),
                render_antigravity_skill(&seat),
            ]
            .into_iter()
            .flatten()
            {
                for forbidden in ["model:", "effort:", "ttl_secs", "cost_budget_usd"] {
                    assert!(
                        !rendered.contains(forbidden),
                        "{}: runner-only field '{forbidden}' leaked into a command",
                        seat.name
                    );
                }
            }
        }
    }

    #[test]
    fn rendering_is_byte_stable() {
        let all = seats();
        for seat in &all {
            assert_eq!(render_claude_skill(seat), render_claude_skill(seat));
            assert_eq!(render_cursor_command(seat), render_cursor_command(seat));
            assert_eq!(
                render_antigravity_skill(seat),
                render_antigravity_skill(seat)
            );
        }
        assert_eq!(render_phrase_table(&all), render_phrase_table(&all));
    }

    #[test]
    fn antigravity_skill_has_frontmatter_contract_and_stance() {
        let seat = seats().into_iter().find(|s| s.name == "architect").unwrap();
        let wf = render_antigravity_skill(&seat).expect("mapped");
        assert!(wf.starts_with("---\nname: refactor\ndescription: \""), "frontmatter name and description first");
        assert!(wf.contains("# /refactor"), "slash name in title");
        assert!(wf.contains("1. DETECT") && wf.contains("4. PROPOSE"));
        assert!(wf.contains(&seat.stance), "stance embedded verbatim");
    }

    
    /// Sprint 28f Stage 7 deliverable 4 — the /catalogue command RENDERS FROM the seat
    /// file, rather than from prose typed beside it.
    ///
    /// The seat's binding half is its FAILURE SHAPE — the three bad summaries it tells the
    /// agent to refuse in its own draft. A command that carried the loop and dropped that
    /// text would look complete and would let through exactly the output the store's form
    /// gate then rejects, which is how a whole batch's budget gets spent on refusals. So the
    /// assertion is on the stance reaching the command verbatim, not on the command merely
    /// existing.
    /// EVERY RECALL A SEAT INSTRUCTS MUST NAME A CUE — the guard whose absence let a
    /// dead detection call ship.
    ///
    /// The architect seat's D-SIX told the agent to run
    /// `experience(kind="recall", lane="code", population=true)`. Neither of those two
    /// selects anything: `population` is not a parameter at all, and `lane` is a FILTER
    /// that narrows what the cues found. So the call named no CUE, and the store's whole
    /// answer to it was the sentence "No cue — provide symbol / package / operation /
    /// symptom." Half of D-SIX's detection had never run, and nothing could say so,
    /// because a seat's text is prose and prose compiles.
    ///
    /// This reads the EMBEDDED seat text — the same bytes the deployed skill carries —
    /// and asks one structural question of every recall in it. It cannot check that the
    /// engine answers well; it checks that the call can select anything at all, which is
    /// the half that was false.
    #[test]
    fn every_recall_a_seat_instructs_names_a_cue() {
        // The cues recall dispatches on. `lane` is deliberately absent: it is a filter
        // over what the cues found, so a call carrying only `lane` still selects nothing.
        const CUES: [&str; 5] = ["symbol=", "package=", "operation=", "symptom=",
                                 "external_system="];
        // BOTH SPELLINGS, because these files use both: architect writes
        // `kind="recall"` and `kind=nominate` in the same document. A matcher on one of
        // them is blind exactly where the corpus varies, which is how a guard reads green
        // over the case it was written for.
        let calls: Vec<(String, String)> = seats()
            .into_iter()
            .flat_map(|seat| {
                let stance = seat.stance.clone();
                let name = seat.name.clone();
                ["kind=\"recall\"", "kind=recall"]
                    .iter()
                    .flat_map(|spelling| {
                        stance
                            .match_indices(spelling)
                            .map(|(at, _)| {
                                let tail = &stance[at..];
                                let end =
                                    tail.find(')').map(|e| e + 1).unwrap_or(tail.len().min(240));
                                (name.clone(), tail[..end].to_string())
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect::<Vec<_>>()
            })
            .collect();

        for (seat_name, call) in &calls {
            assert!(
                CUES.iter().any(|c| call.contains(c)),
                "seat `{seat_name}` instructs a recall naming no cue, so the store answers \
                 \"No cue — provide symbol / package / operation / symptom.\" and the step \
                 is one round-trip to a refusal that reads like detection:\n{call}"
            );
        }
        assert!(
            !calls.is_empty(),
            "PROOF OF LIFE: no seat instructs a recall at all, so the loop above asserted \
             nothing. If a seat's call was reworded out of this shape the guard went blind \
             rather than green."
        );
    }

    #[test]
    fn the_catalogue_command_renders_from_the_cataloguer_seat() {
        let seat = seats()
            .into_iter()
            .find(|s| s.name == "cataloguer")
            .expect("the cataloguer seat must be embedded");
        let cmd = render_claude_skill(&seat).expect("cataloguer maps to a command");

        assert!(cmd.contains("name: catalogue"), "the slash name is catalogue:\n{cmd}");
        assert!(
            cmd.contains(&seat.stance),
            "the seat's stance is embedded VERBATIM — a paraphrase is a second copy that \
             drifts from the file it came from"
        );
        assert!(
            seat.stance.contains("Parses a compilation unit."),
            "the stance must carry the FAILURE SHAPE by example; without it the seat \
             describes the wanted output and leaves the wrong one unnamed, which is this \
             project's recorded reason a seat drifts"
        );
        assert!(
            seat.stance.contains("action=done") && seat.stance.contains("contentHash"),
            "and the loop must name the verb that closes a unit, with the hash it needs — \
             a run that never closes a unit re-describes it next time"
        );
    }

    #[test]
    fn phrase_table_covers_every_command() {
        let table = render_phrase_table(&seats());
        for (seat_name, command) in COMMAND_MAP {
            if HIRED_SEATS.contains(&seat_name) {
                // A helper the principal hires has no plain-words way in: nobody says "adopt the worker"; its word is typed.
                continue;
            }
            assert!(
                table.contains(&format!("**{seat_name}**")),
                "/{command}'s seat in the table:\n{table}"
            );
        }
        assert_eq!(
            table.lines().count(),
            2 + PHRASE_MAP.len(),
            "header + one row per phrase, nothing more"
        );
    }

    /// 28h-bugfixes 1a.4: every differing copy is replaced by the release's text and named in refreshed; no copy is kept.
    #[test]
    fn materialize_seeds_and_refreshes_every_differing_copy_and_keeps_no_copy() {
        let seats_dir = unique_tempdir("materialize").child("seats");
        let first = materialize_seats(&seats_dir).unwrap();
        assert_eq!(first.seeded.len(), EMBEDDED_SEATS.len(), "every embedded seat materialized on first run");

        let edited = seats_dir.join("javadoc-writer.md");
        let embedded_doc = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "javadoc-writer.md").unwrap().1;
        let custom = fs::read_to_string(&edited).unwrap() + "\nCUSTOM RULE.\n";
        fs::write(&edited, &custom).unwrap();
        let second = materialize_seats(&seats_dir).unwrap();
        assert!(second.refreshed.contains(&"javadoc-writer.md".to_string()), "an edited copy is refreshed: {second:?}");
        assert_eq!(fs::read_to_string(&edited).unwrap(), embedded_doc, "the role runs on the release's text");
        assert!(!seats_dir.join("backups").exists(), "no copy of the old text is kept");
        let converged = materialize_seats(&seats_dir).unwrap();
        assert!(converged.seeded.is_empty() && converged.refreshed.is_empty(),
            "nothing rewritten on a converged run: {converged:?}");

        let stale = seats_dir.join("architect.md");
        let old_body = "OLD SEAT BODY from a previous release\n";
        fs::write(&stale, old_body).unwrap();
        record_in_manifest(&seats_dir, "architect.md", old_body, None);
        let third = materialize_seats(&seats_dir).unwrap();
        assert!(third.refreshed.contains(&"architect.md".to_string()), "a differing copy is refreshed: {third:?}");
        assert!(!seats_dir.join("backups").exists(), "and no copy is kept");
        let embedded = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "architect.md").unwrap().1;
        assert_eq!(fs::read_to_string(&stale).unwrap(), embedded, "the file now carries this build's content");
    }

    /// The embedded `chief-engineer.md`, and the same text with its whole `tools:` line replaced by an older, shorter
    /// list: what an older release deployed. The controls say the embedded text is the one the tests assume.
    fn chief_engineer_embedded_and_older() -> (String, String) {
        let embedded = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "chief-engineer.md").unwrap().1;
        let tools_line = embedded.lines().find(|l| l.starts_with("tools:")).expect("a tools line");
        let listed: Vec<&str> = tools_line.split(['[', ']', ',']).map(str::trim).collect();
        assert!(listed.contains(&"hire"), "control: the embedded tools line lists hire: {tools_line}");
        assert!(
            !embedded.lines().any(|l| l.trim().starts_with("replace_at:")),
            "control: the embedded chief engineer has a replace_at line"
        );
        let mut replaced = false;
        let older: String = embedded
            .split_inclusive('\n')
            .map(|line| {
                if !replaced && line.starts_with("tools:") {
                    replaced = true;
                    "tools: [files, lookup]\n"
                } else {
                    line
                }
            })
            .collect();
        (embedded.to_string(), older)
    }

    /// `text` with `line` as its own line directly after its `name:` line.
    fn after_the_name_line(text: &str, line: &str) -> String {
        let mut out = String::new();
        let mut done = false;
        for l in text.split_inclusive('\n') {
            out.push_str(l);
            if !done && l.starts_with("name:") {
                out.push_str(line);
                out.push('\n');
                done = true;
            }
        }
        assert!(done, "the text has a name line");
        out
    }

    /// Writes into the seed manifest what a run of a build would have recorded: `file` holds `recorded`'s hash and, when
    /// given, `file.text` holds `text_recorded`'s hash.
    fn record_in_manifest(seats_dir: &Path, file: &str, recorded: &str, text_recorded: Option<&str>) {
        let manifest_path = seats_dir.join(".seeded.json");
        let mut manifest: std::collections::BTreeMap<String, String> =
            serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        manifest.insert(file.into(), content_hash(recorded));
        manifest.remove(&format!("{file}.text"));
        if let Some(text) = text_recorded {
            manifest.insert(format!("{file}.text"), content_hash(text));
        }
        fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();
    }

    /// z196 and 28h-bugfixes D1: a copy whose only difference from the recorded seed is a settings line follows the release,
    /// and the setting moves into the settings file instead of staying in the text.
    #[test]
    fn materialize_follows_the_release_for_a_settings_only_difference_and_moves_the_setting() {
        let seats_dir = unique_tempdir("materialize-settings-only").child("seats");
        materialize_seats(&seats_dir).unwrap();
        let (embedded, older) = chief_engineer_embedded_and_older();
        let deployed = seats_dir.join("chief-engineer.md");
        record_in_manifest(&seats_dir, "chief-engineer.md", &older, Some(&crate::seat_settings::without_app_lines(&older)));
        fs::write(&deployed, after_the_name_line(&older, "replace_at: 768k")).unwrap();

        let second = materialize_seats(&seats_dir).unwrap();
        let name = "chief-engineer.md".to_string();
        assert!(second.refreshed.contains(&name), "must follow the release: {second:?}");
        assert_eq!(fs::read_to_string(&deployed).unwrap(), embedded, "the role text is the release's, with no settings line");
        let settings = crate::seat_settings::SeatSettings::load(&seats_dir).unwrap();
        assert_eq!(settings.limit("chief-engineer"), Some("768k"), "the setting moved into the settings file");

        let third = materialize_seats(&seats_dir).unwrap();
        assert!(!third.refreshed.contains(&name) && !third.seeded.contains(&name),
            "a converged run reports nothing for the seat: {third:?}");
    }

    /// 28h-bugfixes 1a.4: an edited role text is replaced by the release's text and named in refreshed; no copy is kept.
    #[test]
    fn materialize_replaces_an_edited_role_text_with_the_releases_and_keeps_no_copy() {
        let seats_dir = unique_tempdir("materialize-edited-role").child("seats");
        materialize_seats(&seats_dir).unwrap();
        let (embedded, older) = chief_engineer_embedded_and_older();
        let deployed = seats_dir.join("chief-engineer.md");
        record_in_manifest(&seats_dir, "chief-engineer.md", &older, Some(&crate::seat_settings::without_app_lines(&older)));
        let edited_body = older.replacen("You are the chief engineer seat.", "You are the chief engineer seat, as the person wrote it.", 1);
        assert_ne!(edited_body, older, "control: the role text was edited");
        let written = after_the_name_line(&edited_body, "replace_at: 768k");
        fs::write(&deployed, &written).unwrap();

        let second = materialize_seats(&seats_dir).unwrap();
        let name = "chief-engineer.md".to_string();
        assert!(second.refreshed.contains(&name), "an edited role text is refreshed: {second:?}");
        assert_eq!(fs::read_to_string(&deployed).unwrap(), embedded, "the role runs on the release's text");
        assert!(!seats_dir.join("backups").exists(), "no copy of the old text is kept");
    }

    /// A manifest written before z196 has no `.text` key; a copy differing by a settings line alone still follows the release.
    #[test]
    fn materialize_recognises_a_settings_only_difference_in_a_manifest_without_text_records() {
        let seats_dir = unique_tempdir("materialize-no-text-record").child("seats");
        materialize_seats(&seats_dir).unwrap();
        let (embedded, older) = chief_engineer_embedded_and_older();
        let deployed = seats_dir.join("chief-engineer.md");
        record_in_manifest(&seats_dir, "chief-engineer.md", &crate::seat_settings::without_app_lines(&older), None);
        fs::write(&deployed, after_the_name_line(&older, "replace_at: 768k")).unwrap();

        let second = materialize_seats(&seats_dir).unwrap();
        let name = "chief-engineer.md".to_string();
        assert!(second.refreshed.contains(&name), "must follow the release: {second:?}");
        assert_eq!(fs::read_to_string(&deployed).unwrap(), embedded, "the release's text, with no settings line");
    }

    /// 28h-bugfixes D1, step 1.2: the four chief engineers of 2026-11-29 ran on a text without `hire`. An earlier
    /// studio recorded the file AS IT WROTE IT, settings lines included (here the person's chosen program); a later
    /// settings change reached the file through a writer that does not re-record (here the replacement size). The
    /// person edited nothing, so the file must follow the release. Red on 4.6.21 ("shadowed: [chief-engineer.md]").
    #[test]
    fn materialize_follows_the_release_when_the_old_record_was_taken_of_a_file_with_settings_lines() {
        let seats_dir = unique_tempdir("materialize-record-with-settings").child("seats");
        materialize_seats(&seats_dir).unwrap();
        let (embedded, older) = chief_engineer_embedded_and_older();
        let deployed = seats_dir.join("chief-engineer.md");
        let as_written_then = after_the_name_line(&older, "brain: claude-code");
        record_in_manifest(&seats_dir, "chief-engineer.md", &as_written_then, None);
        let now = after_the_name_line(&as_written_then, "replace_at: 768k");
        fs::write(&deployed, &now).unwrap();
        assert_eq!(crate::seat_settings::without_app_lines(&now), older, "control: the file differs from the older text by settings lines alone");

        materialize_seats(&seats_dir).unwrap();
        let after = fs::read_to_string(&deployed).unwrap();
        assert_eq!(
            after.lines().find(|l| l.starts_with("tools:")),
            embedded.lines().find(|l| l.starts_with("tools:")),
            "the role text a hire reads is the release's, with hire on its tools line"
        );
        assert_eq!(after, embedded, "and carries no settings line");
        let settings = crate::seat_settings::SeatSettings::load(&seats_dir).unwrap();
        assert_eq!(settings.limit("chief-engineer"), Some("768k"), "the size moved into the settings file");
        assert_eq!(settings.brain("chief-engineer").map(|(brain, _)| brain), Some("claude-code"), "and the program with it");
    }

    /// 28h-bugfixes D1: a chosen brain, a size and an off switch are kept in the settings file; the role text the deploy writes
    /// is the release's and carries none of them, so nothing has to guess whether it was edited.
    #[test]
    fn no_deploy_writes_a_setting_into_a_role_text() {
        let seats_dir = unique_tempdir("materialize-no-settings-line").child("seats");
        materialize_seats(&seats_dir).unwrap();
        let mut settings = crate::seat_settings::SeatSettings::load(&seats_dir).unwrap();
        settings.set_brain("architect", "cursor".into(), Some("fast".into()));
        settings.set_limit("architect", Some("256k".into()));
        settings.set_enabled("architect", false);
        settings.save(&seats_dir).unwrap();

        let report = materialize_seats(&seats_dir).unwrap();

        let embedded = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "architect.md").unwrap().1;
        assert_eq!(fs::read_to_string(seats_dir.join("architect.md")).unwrap(), embedded, "the release's text, nothing added");
        assert!(report.refreshed.is_empty(), "nothing to refresh: {report:?}");
    }

    /// 28h-bugfixes D1: the person's own text of a role lies in `own/`, which the engine reads first; the deploy never touches it,
    /// and the release's text beside it still follows the release.
    #[test]
    fn an_own_text_is_never_touched_and_the_release_text_beside_it_follows_the_release() {
        let seats_dir = unique_tempdir("materialize-own-text").child("seats");
        materialize_seats(&seats_dir).unwrap();
        let own = seats_dir.join(OWN_FOLDER).join("pm.md");
        fs::create_dir_all(own.parent().unwrap()).unwrap();
        fs::write(&own, "---\nname: pm\n---\nmy own pm\n").unwrap();
        fs::write(seats_dir.join("pm.md"), "an older release's pm\n").unwrap();
        record_in_manifest(&seats_dir, "pm.md", "an older release's pm\n", None);

        materialize_seats(&seats_dir).unwrap();

        assert_eq!(fs::read_to_string(&own).unwrap(), "---\nname: pm\n---\nmy own pm\n", "the own text is untouched");
        let embedded = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "pm.md").unwrap().1;
        assert_eq!(fs::read_to_string(seats_dir.join("pm.md")).unwrap(), embedded, "the release's text follows the release");
    }

    /// Seats seeded by a pre-manifest build, no record of what was written: identical files are adopted silently, a differing
    /// one is replaced by the release's text and named in refreshed, and no copy of it is kept.
    #[test]
    fn pre_manifest_installs_replace_a_differing_copy_and_keep_no_copy() {
        let seats_dir = unique_tempdir("premanifest").child("seats");
        materialize_seats(&seats_dir).unwrap();
        fs::remove_file(seats_dir.join(".seeded.json")).unwrap();
        let stale = seats_dir.join("architect.md");
        let old_body = "SEAT BODY as an older release shipped it\n";
        fs::write(&stale, old_body).unwrap();

        let report = materialize_seats(&seats_dir).unwrap();
        assert!(report.refreshed.contains(&"architect.md".to_string()), "a differing copy is refreshed: {report:?}");
        assert!(report.seeded.is_empty(), "the other identical files are adopted silently: {report:?}");
        let embedded = EMBEDDED_SEATS.iter().find(|(f, _)| *f == "architect.md").unwrap().1;
        assert_eq!(fs::read_to_string(&stale).unwrap(), embedded, "refreshed to this build");
        assert!(!seats_dir.join("backups").exists(), "no copy of the old text is kept");
    }

    #[test]
    fn corrupted_config_seat_is_a_loud_error_via_the_runner_loader() {
        let seats_dir = unique_tempdir("corrupt").child("seats");
        materialize_seats(&seats_dir).unwrap();
        fs::write(seats_dir.join("broken.md"), "not a seat").unwrap();
        let (ok, errors) = crate::seat_file::load_seat_definitions(&seats_dir);
        assert_eq!(
            ok.len(),
            EMBEDDED_SEATS.len(),
            "every good seat still loads beside the broken file"
        );
        assert_eq!(errors.len(), 1, "the broken file is a loud per-file error");
        assert!(errors[0].0.ends_with("broken.md"));
    }
}

#[cfg(test)]
mod guard_path_tests {
    use super::*;
    use crate::testdir::TestDir;

    const GUARD: &str = "$HOME/.local/state/jawata-studio/hooks/jawata-hook-guard";

    #[test]
    fn seat_text_here_replaces_every_occurrence_of_the_token() {
        let text = format!("first {GUARD_TOKEN} and again {GUARD_TOKEN}.");
        assert_eq!(seat_text_here(&text, Some(GUARD)), format!("first {GUARD} and again {GUARD}."));
    }

    #[test]
    fn seat_text_here_leaves_a_text_without_the_token_unchanged() {
        let text = "no token in this text\n";
        assert_eq!(seat_text_here(text, Some(GUARD)), text);
    }

    #[test]
    fn seat_text_here_leaves_the_token_in_place_when_no_guard_is_given() {
        let text = format!("run {GUARD_TOKEN} now");
        assert_eq!(seat_text_here(&text, None), text);
    }

    #[test]
    fn guard_path_under_names_the_deployed_binary_with_and_without_exe() {
        let home = Path::new("/home/x");
        assert_eq!(guard_path_under(home, None, false), "$HOME/.local/state/jawata-studio/hooks/jawata-hook-guard");
        assert_eq!(guard_path_under(home, None, true), "/home/x/.local/state/jawata-studio/hooks/jawata-hook-guard.exe");
    }

    #[test]
    fn guard_path_under_keeps_an_absolute_path_when_the_state_folder_is_outside_the_home() {
        let home = Path::new("/home/x");
        assert_eq!(guard_path_under(home, Some(PathBuf::from("/var/xdg-state")), false),
            "/var/xdg-state/jawata-studio/hooks/jawata-hook-guard");
    }

    #[test]
    fn guard_path_under_follows_the_one_hooks_home_function() {
        let home = Path::new("/home/x");
        let hooks = crate::config::claude_hooks_home(home, Some(PathBuf::from("/home/x/state-elsewhere")));
        let rest = hooks.strip_prefix("/home/x").unwrap().display().to_string().replace('\\', "/");
        assert_eq!(guard_path_under(home, Some(PathBuf::from("/home/x/state-elsewhere")), false),
            format!("$HOME/{}/jawata-hook-guard", rest.trim_start_matches('/')));
    }

    #[test]
    fn materialize_seats_from_writes_the_guard_path_and_a_second_pass_reports_nothing() {
        let dir = TestDir::new("jawata-conductor-test-s4-guard");
        let seats_dir = dir.child("seats");
        let text = format!("run {GUARD_TOKEN} now\n");
        let seats = [("guarded.md", text.as_str())];
        let first = materialize_seats_from(&seats_dir, &seats, Some(GUARD)).unwrap();
        assert!(first.seeded.contains(&"guarded.md".to_string()), "the seat is seeded: {first:?}");
        let written = fs::read_to_string(seats_dir.join("guarded.md")).unwrap();
        assert_eq!(written, format!("run {GUARD} now\n"), "the guard path is written");
        assert!(!written.contains(GUARD_TOKEN), "the token is not written");
        let second = materialize_seats_from(&seats_dir, &seats, Some(GUARD)).unwrap();
        assert!(second.seeded.is_empty() && second.refreshed.is_empty(),
            "nothing seeded or refreshed on a second pass: {second:?}");
    }

    #[test]
    fn a_materialized_release_flow_names_no_agent_folder_and_no_home_path() {
        let dir = TestDir::new("jawata-conductor-test-g5-materialized");
        let seats_dir = dir.child("seats");
        let guard = guard_path_under(Path::new("/tmp/standin-home-g5"), None, false);
        materialize_seats_from(&seats_dir, &EMBEDDED_SEATS, Some(&guard)).unwrap();
        let forbidden = [".claude", "release.md", "/home/", "/Users/", "C:\\Users", "/tmp/standin-home-g5"];
        let guarded = ["developer.md", "senior-developer.md", "tester.md", "test-manager.md"];
        let plain = ["main.md", "pm.md", "release-manager.md"];
        let guard_text = "$HOME/.local/state/jawata-studio/hooks/jawata-hook-guard";
        for file in guarded.iter().chain(plain.iter()) {
            let text = fs::read_to_string(seats_dir.join(file)).unwrap();
            let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
            for word in forbidden {
                assert!(!collapsed.contains(word), "{file} names {word}");
            }
            assert!(!text.contains("{{jawata-hook-guard}}"), "{file} still carries the guard token");
        }
        for file in guarded {
            let text = fs::read_to_string(seats_dir.join(file)).unwrap();
            assert!(text.contains(guard_text), "{file} carries the guard path as $HOME");
        }
    }

    #[test]
    fn the_guard_folder_in_manager_service_is_the_one_this_module_names() {
        let manager = include_str!("manager_service.rs");
        assert!(manager.contains("crate::config::claude_hooks_home("), "manager_service.rs names the one hooks home function");
        assert!(manager.contains("jawata-hook-guard"), "manager_service.rs still names the guard binary");
        assert!(guard_path_under(Path::new("/home/x"), None, false).ends_with("/hooks/jawata-hook-guard"),
            "the guard path ends in the hooks folder and the binary");
    }
}
