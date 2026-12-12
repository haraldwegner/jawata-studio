//! Which brains this machine has, and a one-word test run through one, as the ENGINE answers them (28h, the architect's watch of C26).
//!
//! Harald, 2026-10-12: *"We cannot fake this. We need to know what is availabe"* · *"No fake model names!"* · *"The error should show
//! the reason and prompt the user to login through bash"*. The engine reads each answer off the program itself (`BrainRoster` in
//! jawata-mcp) and the studio asks it through its `brains` tool, so the rules about a brain (how it reports its login, which models it
//! names, what its command line takes for a model) are kept in one place. Until C26 this file asked every program itself, a second copy
//! of each rule, and a model fix had to be made twice.
//!
//! What stays here is what only the studio does: the brains a seat may be given (`HIRABLE`, `HELD_BY_AN_INSTRUCTION`,
//! pinned against the engine by a test on each side) and where on this machine a program is, for the settings a deploy writes.

use serde::{Deserialize, Serialize};

/// Whether the program says its account is logged in.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Login {
    LoggedIn,
    NotLoggedIn,
    /// The program has no way to say without starting a session, or said something unreadable.
    Unknown,
}

/// One agent program, as this machine has it right now.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BrainStatus {
    pub id: String,
    pub label: String,
    pub installed: bool,
    /// The first line the program printed for `--version`; the engine's answer does not carry it.
    #[serde(default)]
    pub version: Option<String>,
    pub login: Login,
    /// The program's own words when it is not logged in, or why the check could not answer.
    pub reason: Option<String>,
    /// What to type in a terminal to log in. Shown with every failed login.
    pub login_command: String,
    /// The models the program lists for the account (Grok, Cursor); `None` where it names none (Claude Code's
    /// come from its own session, through the engine's catalogue) — not the same as an empty list.
    pub models: Option<Vec<String>>,
    /// Whether a hire can start this brain at all (`HIRABLE`).
    pub hirable: bool,
    /// Whether a hire passes this brain a model; the others choose their own (the engine's answer).
    pub takes_model: bool,
    /// Whether a compaction size chosen for main or btw takes effect on it, from the engine's description of the program (28h-bugfixes D3);
    /// `None` from an engine that does not say, which the page answers with no warning rather than a guess.
    #[serde(default)]
    pub takes_compaction_size: Option<bool>,
    /// Whether this brain's writes are held only by an instruction to the model
    /// (`HELD_BY_AN_INSTRUCTION`), so a seat choosing it runs with that bound and no other.
    pub writes_held_by_instruction: bool,
}

struct Spec {
    id: &'static str,
    program: &'static str,
}

/// The program each brain is started as, for finding it on this machine; the engine's `BrainRoster` holds the same roster for its checks.
static SPECS: [Spec; 5] = [
    Spec { id: "claude-code", program: "claude" },
    Spec { id: "codex", program: "codex" },
    Spec { id: "cursor", program: "cursor-agent" },
    Spec { id: "copilot", program: "copilot" },
    Spec { id: "antigravity", program: "agy" },
];
/// The brains the engine's hire can start — jawata-mcp's `SeatHire.Brain`. Only these are offered
/// as a seat's brain: offering one the hire cannot start (Grok, which is merged with Cursor) would be
/// a choice that fails every hire.
pub const HIRABLE: [&str; 5] = ["claude-code", "codex", "cursor", "copilot", "antigravity"];

/// The hirable brains whose WRITES no mechanism refuses — Cursor's are held only by an instruction to
/// the model, Antigravity's by nothing usable (measured 2026-11-23); jawata-mcp's `WriteContainment`
/// answers INSTRUCTION or NONE for them. The engine does not refuse a hire on one (28h z56): the
/// stored choice is the person's word. The Seats page warns, on a seat that is not allowed to
/// change code, that the brain cannot be restricted from writing; nothing here prevents the choice.
pub const HELD_BY_AN_INSTRUCTION: [&str; 2] = ["cursor", "antigravity"];


/// What one test run through a brain showed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub brain: String,
    /// The model asked for; the studio fills it in, as the engine's answer does not echo it.
    #[serde(default)]
    pub model: Option<String>,
    pub ok: bool,
    /// What the brain answered.
    pub answer: Option<String>,
    /// The models the run itself reported using, most expensive first. Empty where the brain
    /// does not report one (Codex) — never filled in from the request.
    pub models_used: Vec<String>,
    /// The cost the brain reported, where it reports one (Claude Code only).
    pub cost_usd: Option<f64>,
    pub seconds: f64,
    /// The brain's own words when the run failed.
    pub error: Option<String>,
    pub login_command: String,
}

/// Where on this machine the program of one brain can be started from, as an absolute path — the
/// answer a setting that names a command line needs. Read from the same [`SPECS`] roster, never a second list of
/// programs; the one extra name is Cursor's short alias `agent`, the form its ACP runs were made
/// with, tried first, then the roster's own `cursor-agent`.
///
/// `Ok(None)` is "not installed" (nothing on the path answers to the name), `Err` is "could not
/// look" (the path variable is missing). A relative path entry is not searched: the answer must
/// be absolute, and a relative one would name a different program from every other working folder.
pub fn installed_program_path(id: &str, path_var: Option<&std::ffi::OsStr>) -> Result<Option<std::path::PathBuf>, String> {
    let Some(spec) = SPECS.iter().find(|s| s.id == id) else {
        return Ok(None);
    };
    let Some(path_var) = path_var else {
        return Err(format!("PATH is not set, so `{}` could not be looked for", spec.program));
    };
    let names: Vec<&str> = if spec.id == "cursor" { vec!["agent", spec.program] } else { vec![spec.program] };
    for name in names {
        for dir in std::env::split_paths(path_var).filter(|d| d.is_absolute()) {
            for file in program_file_names(name) {
                let candidate = dir.join(file);
                if is_executable_file(&candidate) {
                    return Ok(Some(candidate));
                }
            }
        }
    }
    Ok(None)
}

/// The full path of a program called `name`, when one of the folders of `path_var` has it.
pub fn program_on_path(name: &str, path_var: Option<&std::ffi::OsStr>) -> Option<std::path::PathBuf> {
    let path_var = path_var?;
    for dir in std::env::split_paths(path_var).filter(|d| d.is_absolute()) {
        for file in program_file_names(name) {
            let candidate = dir.join(file);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// The file names a program called `name` can have in a folder on this system.
fn program_file_names(name: &str) -> Vec<String> {
    if cfg!(windows) {
        vec![format!("{name}.exe"), format!("{name}.cmd"), format!("{name}.bat")]
    } else {
        vec![name.to_string()]
    }
}

fn is_executable_file(path: &std::path::Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
/// Starts the program's OWN login — the command the engine names in `loginCommand` — and leaves it running on its own, so the program opens
/// the browser and waits for the person to sign in there. Harald, 2026-11-23: *"If an agent is disconnected your connect request opens the
/// browser and you have to do the login and permission of the cli again"*, the same for every agent. The studio does not do the browser
/// step: it starts the command, and the next brain check says whether the login worked. A login that ends in failure is told to `failed`
/// with its exit status and its last error lines.
pub fn connect(login_command: &str, failed: impl FnOnce(String) + Send + 'static) -> Result<(), String> {
    let mut words = login_command.split_whitespace();
    let Some(program) = words.next() else {
        return Err("the engine named no login command for this brain".to_string());
    };
    let mut command = std::process::Command::new(program);
    // The error output goes to a file and not to a pipe: a login must outlive the studio and print anything without being broken off.
    let (errors, errors_path) = login_output_file()?;
    let for_child = errors.try_clone().map_err(|error| format!("cannot hand `{login_command}` its error output: {error}"))?;
    command.args(words).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(for_child);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let spawned = command.spawn();
    // Unix lets the name go at once, so nothing is left behind however the studio ends; elsewhere it is removed after the login.
    #[cfg(unix)]
    let _ = std::fs::remove_file(&errors_path);
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            // Windows removes a file only once no handle is open on it, and the command holds one.
            drop(command);
            drop(errors);
            let _ = std::fs::remove_file(&errors_path);
            return Err(format!("`{login_command}` could not be started: {error}"));
        }
    };
    let named = login_command.to_string();
    std::thread::spawn(move || {
        let ended = child.wait();
        let said = last_lines(errors);
        #[cfg(not(unix))]
        let _ = std::fs::remove_file(&errors_path);
        match ended {
            Ok(status) if status.success() => {}
            Ok(status) => failed(format!("`{named}` ended with {status}{}{said}", if said.is_empty() { "" } else { ": " })),
            Err(error) => failed(format!("`{named}` could not be waited for: {error}")),
        }
    });
    Ok(())
}

/// A new file for one login's error output, readable by this user only.
fn login_output_file() -> Result<(std::fs::File, std::path::PathBuf), String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let path = std::env::temp_dir().join(format!(
        "jawata-login-{}-{nanos}-{}.log",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(&path).map_err(|error| format!("cannot keep a login's error output at {}: {error}", path.display()))?;
    Ok((file, path))
}

/// The last lines of what a login wrote, whatever bytes it wrote them in.
fn last_lines(mut errors: std::fs::File) -> String {
    use std::io::{Read, Seek};
    let mut bytes = Vec::new();
    let size = errors.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = errors.seek(std::io::SeekFrom::Start(size.saturating_sub(8192)));
    let _ = errors.read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(LOGIN_LINES_KEPT)..].join(" | ")
}

/// How many of a failed login's last error lines are shown.
const LOGIN_LINES_KEPT: usize = 5;

/// The studio's cell of the program x role table (decision 16): what a seat that may or may not change code is shown for one program.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum WriteCell {
    Run,
    Warned,
    Refused,
}

/// The sentence a seat that must not change code is shown on a brain whose writes are held only by an instruction. Its words live here and in
/// `src/lib/seatLayout.ts` (`WRITE_WARNING`); a test pins the two together.
pub const WRITE_WARNING: &str = "{label} cannot be restricted from writing.";

/// The cell of a program for a role, derived from `HIRABLE` and `HELD_BY_AN_INSTRUCTION`; `None` for a program that is not hirable. The studio
/// never answers `Refused` (decision 16): a role that must not write on a program whose writes are not held back is warned, not refused.
pub fn write_cell(program: &str, may_change_code: bool) -> Option<WriteCell> {
    if !HIRABLE.contains(&program) {
        return None;
    }
    if may_change_code || !HELD_BY_AN_INSTRUCTION.contains(&program) {
        Some(WriteCell::Run)
    } else {
        Some(WriteCell::Warned)
    }
}

/// The warning sentence with the label filled in.
pub fn write_warning(label: &str) -> String {
    WRITE_WARNING.replace("{label}", label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_brains_held_only_by_an_instruction_are_the_ones_the_engine_answers_for() {
        assert_eq!(
            HELD_BY_AN_INSTRUCTION,
            ["cursor", "antigravity"],
            "jawata-mcp's TheBrainsHeldOnlyByAnInstructionAreTheOnesStudioListsTest pins the engine's side"
        );
        for brain in HELD_BY_AN_INSTRUCTION {
            assert!(HIRABLE.contains(&brain), "{brain} is listed as held by an instruction but cannot be hired");
        }
        // The engine's side iterates exactly these five names; a sixth hirable brain, or a changed
        // one, must reach that test's list too, or its answer is never asked for.
        assert_eq!(
            HIRABLE,
            ["claude-code", "codex", "cursor", "copilot", "antigravity"],
            "jawata-mcp's TheBrainsHeldOnlyByAnInstructionAreTheOnesStudioListsTest asks the engine about these five"
        );
    }

    /// Decision 16: the ten cells are the ones the lists say. A role that may change code runs on every program; one that must not is warned on
    /// the programs whose writes are held only by an instruction, and runs on the others.
    #[test]
    fn every_cell_of_the_table_is_the_one_the_lists_say() {
        for program in ["claude-code", "cursor", "antigravity", "codex", "copilot"] {
            assert_eq!(write_cell(program, true), Some(WriteCell::Run), "{program} may change code");
        }
        assert_eq!(write_cell("cursor", false), Some(WriteCell::Warned));
        assert_eq!(write_cell("antigravity", false), Some(WriteCell::Warned));
        assert_eq!(write_cell("claude-code", false), Some(WriteCell::Run));
        assert_eq!(write_cell("codex", false), Some(WriteCell::Run));
        assert_eq!(write_cell("copilot", false), Some(WriteCell::Run));
    }

    #[test]
    fn a_program_that_is_not_hirable_has_no_cell() {
        assert_eq!(write_cell("grok", true), None);
        assert_eq!(write_cell("grok", false), None);
    }

    #[test]
    fn no_cell_is_refused_for_a_hirable_program_and_role() {
        for program in HIRABLE {
            for may_change_code in [true, false] {
                assert_ne!(write_cell(program, may_change_code), Some(WriteCell::Refused), "{program} may_change_code={may_change_code}");
            }
        }
    }

    #[test]
    fn a_role_that_must_not_write_is_warned_exactly_on_the_programs_held_by_an_instruction() {
        for program in HIRABLE {
            assert_eq!(
                write_cell(program, false) == Some(WriteCell::Warned),
                HELD_BY_AN_INSTRUCTION.contains(&program),
                "{program}"
            );
        }
    }

    #[test]
    fn the_warning_names_the_brain_in_the_one_sentence() {
        assert_eq!(write_warning("Cursor-Grok"), "Cursor-Grok cannot be restricted from writing.");
    }

    /// The page's warning (src/lib/seatLayout.ts) holds the same template as WRITE_WARNING, so the two places cannot drift apart.
    #[test]
    fn the_page_holds_the_same_warning_template_as_the_rust_constant() {
        let page = include_str!("../../src/lib/seatLayout.ts");
        assert!(page.contains("WRITE_WARNING"), "seatLayout.ts names WRITE_WARNING");
        assert!(page.contains(&format!("\"{WRITE_WARNING}\"")), "seatLayout.ts holds the template {WRITE_WARNING:?} in quotes");
    }

    /// The command the engine names is the one that is started, with its own arguments, and the call does not wait for it.
    #[cfg(unix)]
    #[test]
    fn the_command_the_engine_names_is_the_one_started_with_its_arguments() {
        // In a folder of its own, so the marker goes also when the assertion below fails.
        let marker = crate::testdir::TestDir::new("jw-connect").child("marker");
        connect(&format!("touch {}", marker.display()), |_| {}).unwrap();
        let mut started = false;
        for _ in 0..50 {
            if marker.exists() {
                started = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(started, "`touch` was not started with its argument");
    }

    /// 28h-C27-53: a login that ended in failure said nothing; the person is told its exit status and last error lines.
    #[cfg(unix)]
    #[test]
    fn a_login_that_ends_in_failure_is_told_with_its_exit_status_and_last_error_lines() {
        use std::os::unix::fs::PermissionsExt;
        let dir = crate::testdir::TestDir::new("jw-login");
        let script = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path.display().to_string()
        };
        let wait = std::time::Duration::from_secs(10);
        let (told, heard) = std::sync::mpsc::channel();
        let sender = told.clone();
        // a line that is not UTF-8 among them: it must not break the login off or hide what follows
        let fails = script("fails", "printf '\\377\\376 bad bytes\\n' >&2; for i in 1 2 3 4 5 6 7 8; do echo line$i >&2; done; exit 3");

        connect(&fails, move |why| sender.send(why).unwrap()).unwrap();

        let why = heard.recv_timeout(wait).expect("the failure is told");
        assert!(why.contains("exit status: 3") && why.contains("line8"), "{why}");
        assert!(!why.contains("line1"), "only the last lines: {why}");

        // CONTROL: a login that succeeds tells nothing
        let (quiet, nothing) = std::sync::mpsc::channel::<String>();
        connect(&script("works", "echo fine >&2; exit 0"), move |why| quiet.send(why).unwrap()).unwrap();
        assert_eq!(Err(std::sync::mpsc::RecvTimeoutError::Disconnected), nothing.recv_timeout(wait));
    }

    #[test]
    fn a_login_command_the_engine_did_not_name_is_refused_and_one_that_is_not_installed_says_so() {
        assert!(connect("   ", |_| {}).unwrap_err().contains("no login command"));
        let error = connect("jawata-no-such-program login", |_| {}).unwrap_err();
        assert!(error.contains("jawata-no-such-program login") && error.contains("could not be started"), "{error}");
    }
}

#[cfg(test)]
mod program_path_tests {
    use super::*;
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    /// A folder the test made and removes, panic or not.
    struct Scratch(PathBuf);

    impl std::ops::Deref for Scratch {
        type Target = PathBuf;
        fn deref(&self) -> &PathBuf {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dir_with(label: &str, programs: &[&str]) -> Scratch {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "jawata-studio-brainpath-{label}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for name in programs {
            make_program(&dir, name);
        }
        Scratch(dir)
    }

    fn file_name(name: &str) -> String {
        if cfg!(windows) { format!("{name}.exe") } else { name.to_string() }
    }

    fn make_program(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(file_name(name));
        std::fs::write(&path, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    fn path_of(dirs: &[&Scratch]) -> OsString {
        std::env::join_paths(dirs.iter().map(|d| &d.0)).unwrap()
    }

    #[test]
    fn the_short_cursor_name_is_found_on_the_path_as_an_absolute_path() {
        let dir = dir_with("agent", &["agent"]);
        let found = installed_program_path("cursor", Some(&path_of(&[&dir]))).unwrap();
        assert_eq!(found, Some(dir.join(file_name("agent"))));
        assert!(found.unwrap().is_absolute());
    }

    #[test]
    fn the_rosters_own_program_is_found_when_the_short_name_is_absent() {
        let dir = dir_with("cursor-agent", &["cursor-agent"]);
        let found = installed_program_path("cursor", Some(&path_of(&[&dir]))).unwrap();
        assert_eq!(found, Some(dir.join(file_name("cursor-agent"))));
    }

    #[test]
    fn the_short_name_wins_over_the_long_one_and_an_earlier_folder_over_a_later() {
        let first = dir_with("both-first", &["agent", "cursor-agent"]);
        let second = dir_with("both-second", &["agent"]);
        let found = installed_program_path("cursor", Some(&path_of(&[&first, &second]))).unwrap();
        assert_eq!(found, Some(first.join(file_name("agent"))));
    }

    #[test]
    fn a_machine_without_the_program_answers_not_installed() {
        let empty = dir_with("none", &[]);
        assert_eq!(installed_program_path("cursor", Some(&path_of(&[&empty]))), Ok(None));
        let other = dir_with("other", &["claude"]);
        assert_eq!(installed_program_path("cursor", Some(&path_of(&[&other]))), Ok(None));
    }

    #[test]
    fn a_brain_the_roster_does_not_know_names_no_program() {
        let dir = dir_with("unknown", &["agent"]);
        assert_eq!(installed_program_path("no-such-brain", Some(&path_of(&[&dir]))), Ok(None));
    }

    #[test]
    fn a_missing_path_variable_is_could_not_look_with_a_reason() {
        let reason = installed_program_path("cursor", None).expect_err("no PATH cannot be searched");
        assert!(reason.contains("PATH"), "{reason}");
    }

    #[test]
    fn a_relative_path_entry_is_not_searched() {
        // A folder that really holds an `agent`, reachable only by a path relative to the working folder.
        let name = format!("jawata-relpath-test-{}", std::process::id());
        let dir = std::env::current_dir().unwrap().join(&name);
        std::fs::create_dir_all(&dir).unwrap();
        make_program(&dir, "agent");
        let relative = std::env::join_paths([Path::new(&name)]).unwrap();
        let found = installed_program_path("cursor", Some(&relative));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found, Ok(None), "a relative folder would name a different program from every other working folder");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_executed_is_not_a_program() {
        let dir = dir_with("noexec", &[]);
        let path = dir.join("agent");
        std::fs::write(&path, "x").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(installed_program_path("cursor", Some(&path_of(&[&dir]))), Ok(None));
    }
}
