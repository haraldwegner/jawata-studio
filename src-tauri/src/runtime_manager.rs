#[cfg(test)]
use crate::testdir::TestDir;

use crate::config::{display_path, AppPaths};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

/// Sprint 16.1 (bugs.md #16): suppress the console window Windows allocates
/// when a GUI app spawns `java.exe`. `CREATE_NO_WINDOW` (0x08000000) keeps
/// the child windowless while leaving stdio pipes intact. No-op off Windows.
pub(crate) fn spawn_without_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

// ---------------------------------------------------------------------------
// Sprint 27a Stage 10 (studio #1): adopt/probe/kill primitives. Studio persists
// intent but not OWNERSHIP, so after any restart in which residents survive the
// two disagree. These free functions let the manager recover ownership from the
// listening port + the running process, with no new persistence: a healthy
// jawata is identified by answering on its port with the expected token, and its
// PID is discoverable from the port.
// ---------------------------------------------------------------------------

/// Does a healthy jawata resident already answer on this port with this token?
/// Identifies OUR resident so we can adopt it (issue #1). Two guards, so a
/// foreign service or a wrong token can never be mistaken for ours:
///   - jawata's HTTP transport returns 401 on a missing/wrong Bearer token, so
///     a non-2xx status fails closed;
///   - a 2xx alone is not enough (any service could 200 a POST to /mcp), so the
///     body must be a JSON-RPC success — a `result`, no `error` — from
///     `health_check`.
/// Timeout is short: this is localhost, and a real resident answers in ms; the
/// probe runs on the dashboard poll, so it must not stall it.
pub(crate) fn resident_answers(port: u16, token: &str) -> bool {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(500))
        .build()
    {
        Ok(client) => client,
        Err(_) => return false,
    };
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "health_check", "arguments": {} }
    });
    let response = match client
        .post(format!("http://127.0.0.1:{port}/mcp"))
        .header("Authorization", format!("Bearer {token}"))
        .json(&body)
        .send()
    {
        Ok(response) => response,
        Err(_) => return false,
    };
    if !response.status().is_success() {
        return false; // 401 wrong/missing token, or anything non-2xx
    }
    match response.json::<serde_json::Value>() {
        Ok(value) => value.get("result").is_some() && value.get("error").is_none(),
        Err(_) => false,
    }
}

/// Is the process still alive? Unix: `kill -0` (signal 0 tests existence without
/// touching the process). Windows: a `tasklist` filter. A discovered orphan that
/// has since died must NOT be reported as a live-but-unmanaged runtime.
pub(crate) fn process_alive(pid: u32) -> bool {
    process_alive_via(pid, &run_signal_command)
}

/// `process_alive` with the command runner passed in, so that a test proves what would have been run without running it.
pub(crate) fn process_alive_via(pid: u32, run: &SignalRunner<'_>) -> bool {
    if pid < 1 || pid > pid_limit() {
        return false;
    }
    #[cfg(not(windows))]
    {
        run("kill", &["-0".to_string(), pid.to_string()])
            .map(|status| status.success())
            .unwrap_or(false)
    }
    #[cfg(windows)]
    {
        let _ = run;
        Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).contains(&pid.to_string()))
            .unwrap_or(false)
    }
}

/// Forcefully kill a process by PID — used to stop a resident this Studio does
/// not own a `Child` for (an adopted orphan). Never silently succeeds having
/// done nothing: a failure is reported (issue #1, step 2 — "Stop must act or
/// report honestly").
pub(crate) fn kill_pid(pid: u32) -> Result<(), String> {
    kill_pid_via(pid, &run_signal_command)
}

/// `kill_pid` with the command runner passed in, so that a test proves what would have been run without running it.
pub(crate) fn kill_pid_via(pid: u32, run: &SignalRunner<'_>) -> Result<(), String> {
    let limit = pid_limit();
    if pid < 1 || pid > limit {
        return Err(format!("refusing to signal process number {pid}: a process number is from 1 to {limit}"));
    }
    #[cfg(not(windows))]
    let result = run("kill", &["-9".to_string(), pid.to_string()]);
    #[cfg(windows)]
    let result = run("taskkill", &["/F".to_string(), "/PID".to_string(), pid.to_string()]);
    match result {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("kill of pid {pid} exited with {status}")),
        Err(error) => Err(format!("failed to kill pid {pid}: {error}")),
    }
}

/// The runner of a signal command: the program and its arguments in, how it ended out. The one real runner is `run_signal_command`; a test
/// passes a stub of this shape, so that no `kill` is ever started by it.
pub(crate) type SignalRunner<'a> = dyn Fn(&str, &[String]) -> std::io::Result<std::process::ExitStatus> + 'a;

/// The real runner: starts the program with its arguments and waits for it.
pub(crate) fn run_signal_command(program: &str, args: &[String]) -> std::io::Result<std::process::ExitStatus> {
    Command::new(program).args(args).status()
}

/// The highest process number a signal may name: the kernel's `pid_max` on Linux (4194304 when it cannot be read),
/// 99999 on macOS, and 4194304 elsewhere.
pub(crate) fn pid_limit() -> u32 {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/sys/kernel/pid_max")
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or(4_194_304)
    }
    #[cfg(target_os = "macos")]
    {
        99_999
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        4_194_304
    }
}

/// The PID listening on a local TCP port, discovered from the OS (Linux/macOS
/// `ss`/`lsof`). Best-effort — `None` when no tool is available or nothing
/// listens. Stored at adopt time so an adopted resident can later be stopped.
pub(crate) fn pid_listening_on(port: u16) -> Option<u32> {
    #[cfg(not(windows))]
    {
        // Prefer `ss` (Linux, always present); its `pid=<N>` field is stable.
        if let Ok(output) = Command::new("ss").args(["-ltnpH"]).output() {
            let text = String::from_utf8_lossy(&output.stdout);
            let needle = format!(":{port} ");
            for line in text.lines() {
                if line.contains(&needle) {
                    if let Some(pid) = parse_ss_pid(line) {
                        return Some(pid);
                    }
                }
            }
        }
        // Fall back to `lsof` (macOS default).
        if let Ok(output) = Command::new("lsof")
            .args(["-nP", "-sTCP:LISTEN", "-t", &format!("-iTCP:{port}")])
            .output()
        {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Some(first) = text.split_whitespace().next() {
                if let Ok(pid) = first.parse::<u32>() {
                    return Some(pid);
                }
            }
        }
        None
    }
    #[cfg(windows)]
    {
        // studio#13: this returned None UNCONDITIONALLY, and the consequence is
        // the issue. The doc above says the pid is "stored at adopt time so an
        // adopted resident can later be stopped" — so on Windows no resident's
        // pid was ever discovered, none could be stopped, and none could be
        // restarted onto a pulled runtime. The header then showed the version
        // that had been DOWNLOADED while the services kept serving the old one.
        //
        // `netstat -ano` is present on every Windows install and needs nothing
        // extra. The PARSING is a pure function so it is tested on every
        // platform; only the invocation is gated, which is what kept this hole
        // untested for as long as it existed.
        Command::new("netstat")
            .args(["-ano"])
            .output()
            .ok()
            .and_then(|out| {
                parse_netstat_pid(&String::from_utf8_lossy(&out.stdout), port)
            })
    }
}

/// The listening pid for `port` out of `netstat -ano` output.
///
/// studio#13. A line reads
/// `  TCP    0.0.0.0:8890    0.0.0.0:0    LISTENING    12345`, and the IPv6
/// form is `[::]:8890`. Both are matched by the local address ENDING in
/// `:<port>`, which is why the needle carries the colon: without it, port 889
/// would match `:8890`.
///
/// Only LISTENING rows count. An ESTABLISHED row names a client of that port,
/// not its owner, and killing it would stop somebody else's process.
// Called only from the `#[cfg(windows)]` branch above, so it is dead code on a
// Unix BUILD — but it is exercised by the tests on EVERY platform, which is the
// whole reason the parsing was split out of the gated block. A parser that can
// only run on the platform that has the bug is a parser nobody checks.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_netstat_pid(text: &str, port: u16) -> Option<u32> {
    let suffix = format!(":{port}");
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 5 || !fields[0].eq_ignore_ascii_case("TCP") {
            continue;
        }
        if !fields[1].ends_with(&suffix) || !fields[3].eq_ignore_ascii_case("LISTENING") {
            continue;
        }
        if let Ok(pid) = fields[4].parse::<u32>() {
            return Some(pid);
        }
    }
    None
}

/// Extract `pid=<N>` from an `ss -ltnpH` line
/// (`... users:(("java",pid=12345,fd=7))`).
fn parse_ss_pid(line: &str) -> Option<u32> {
    let start = line.find("pid=")? + "pid=".len();
    let rest = &line[start..];
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    rest[..end].parse::<u32>().ok()
}

#[cfg(test)]
mod netstat_tests {
    use super::parse_netstat_pid;

    /// Real `netstat -ano` output, including the rows that must NOT match.
    const SAMPLE: &str = "\r
Active Connections\r
\r
  Proto  Local Address          Foreign Address        State           PID\r
  TCP    0.0.0.0:135            0.0.0.0:0              LISTENING       1044\r
  TCP    0.0.0.0:8890           0.0.0.0:0              LISTENING       12345\r
  TCP    127.0.0.1:8890         127.0.0.1:51122        ESTABLISHED     9999\r
  TCP    [::]:8891              [::]:0                 LISTENING       6789\r
  UDP    0.0.0.0:5353           *:*                                    2222\r
";

    #[test]
    fn the_listening_owner_of_a_port_is_found_and_a_client_of_it_is_not() {
        assert_eq!(Some(12345), parse_netstat_pid(SAMPLE, 8890),
            "the LISTENING row owns the port");
        assert_eq!(Some(6789), parse_netstat_pid(SAMPLE, 8891),
            "the IPv6 form [::]:port is the same listener");

        // The control that matters: an ESTABLISHED row on 8890 names a CLIENT of
        // that port (pid 9999). Returning it would have us kill someone else's
        // process, so the row is skipped and the listener still wins.
        assert_ne!(Some(9999), parse_netstat_pid(SAMPLE, 8890),
            "an ESTABLISHED row is a client of the port, never its owner");

        // A port nothing listens on is an absence, not a wrong answer.
        assert_eq!(None, parse_netstat_pid(SAMPLE, 9999), "nothing listens on 9999");
        // UDP is not a TCP listener.
        assert_eq!(None, parse_netstat_pid(SAMPLE, 5353), "the UDP row is not matched");
    }

    #[test]
    fn a_shorter_port_does_not_match_a_longer_one() {
        // Without the leading colon in the needle, 889 would match ":8890".
        assert_eq!(None, parse_netstat_pid(SAMPLE, 889), "889 must not match :8890");
        assert_eq!(None, parse_netstat_pid("", 8890), "empty output is an absence");
    }
}

/// Whether a workspace's engine is up, still coming up, or has stopped or failed (C1.1-4 F1). The wait before the next workspace and
/// the editor both read it: an engine is `Ready` only with its READY line, never on the phase word alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineReadiness {
    Ready,
    Coming,
    Stopped,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuntimePhase {
    Stopped,
    Starting,
    Running,
    Failed,
    /// 28h-bugfixes 2b_0 S4: stopped, and waiting its turn in a fleet start, which brings the workspaces up one at a time. Only
    /// what the screens read carries it ([`RuntimeStatusRecord::read_with_the_queue_waits`]); the one place a status is stored
    /// (`persist_snapshot`) stores it as stopped, so no snapshot ever holds it; and it is not live, since nothing of the workspace runs yet.
    Queued,
}

impl RuntimePhase {
    /// Whether a service in this phase is live: running, or starting (a cold import can take minutes, and a starting workspace
    /// is as undeletable and as un-startable as a running one). THE one place the rule is written (S19-10b): the Rust callers
    /// ask this, and the screens read it as the `live` field of [`RuntimeStatusRecord`], which is written from this method.
    pub fn is_live(&self) -> bool {
        matches!(self, RuntimePhase::Running | RuntimePhase::Starting)
    }
}

/// Status record for a project's runtime. Sprint 10 v0.10.4: multiple
/// projects sharing a `workspace_name` reflect the same underlying jawata
/// process — same PID, same workspace_dir, same log file. They differ only
/// in `project_id`. The frontend continues to read these per-project for
/// rendering, but the underlying process is shared.
///
/// S19-10b: serialized with one more field than it holds, `live`, which is
/// `phase.is_live()` written beside `phase` at the moment of serializing (see
/// the `Serialize` impl below), so it cannot be staler than the phase and no
/// screen has to spell the rule out. It is not stored and not read back.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeStatusRecord {
    pub project_id: String,
    pub phase: RuntimePhase,
    /// Sprint 10 v0.10.4: the logical workspace this project belongs to.
    /// All projects sharing this name run as one MCP service.
    pub workspace_name: String,
    pub transport: String,
    pub pid: Option<u32>,
    pub workspace_dir: String,
    pub log_path: String,
    pub runtime_label: String,
    pub resolved_jar_path: String,
    pub service_mode: String,
    pub detail: String,
    /// Sprint 14 (v0.14.0, bugs.md #2): captured from the dead-process
    /// branch of `try_join_running_workspace*` when the child exited
    /// without the manager initiating the stop. None for healthy or
    /// cleanly-stopped runtimes. `#[serde(default)]` lets older
    /// runtime-state.json files (pre-v0.14.0) deserialize cleanly.
    #[serde(default)]
    pub exit_code: Option<i32>,
    /// Sprint 4 R-A7: the wait of a queued row as typed fields (the workspace waited for, the seconds left, the limit).
    /// None for a status that waits for nothing; never stored (`persist_snapshot` clears it).
    #[serde(default)]
    pub wait: Option<StatusWait>,
}

/// The wait a queued row reads, as typed fields: serialized as `waitingFor`, `secondsLeft` and `waitLimitSecs` (R-A7).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusWait {
    pub waiting_for: String,
    pub seconds_left: Option<u64>,
    pub limit_secs: u64,
}

impl Serialize for RuntimeStatusRecord {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut record = serializer.serialize_struct("RuntimeStatusRecord", 16)?;
        record.serialize_field("projectId", &self.project_id)?;
        record.serialize_field("phase", &self.phase)?;
        record.serialize_field("live", &self.phase.is_live())?;
        record.serialize_field("workspaceName", &self.workspace_name)?;
        record.serialize_field("transport", &self.transport)?;
        record.serialize_field("pid", &self.pid)?;
        record.serialize_field("workspaceDir", &self.workspace_dir)?;
        record.serialize_field("logPath", &self.log_path)?;
        record.serialize_field("runtimeLabel", &self.runtime_label)?;
        record.serialize_field("resolvedJarPath", &self.resolved_jar_path)?;
        record.serialize_field("serviceMode", &self.service_mode)?;
        record.serialize_field("detail", &self.detail)?;
        record.serialize_field("exitCode", &self.exit_code)?;
        record.serialize_field("waitingFor", &self.wait.as_ref().map(|wait| &wait.waiting_for))?;
        record.serialize_field("secondsLeft", &self.wait.as_ref().and_then(|wait| wait.seconds_left))?;
        record.serialize_field("waitLimitSecs", &self.wait.as_ref().map(|wait| wait.limit_secs))?;
        record.end()
    }
}

/// Sprint 12 (v0.12.0): one entry per workspace_name, with a phase
/// aggregated from the workspace's member projects. Used by the system-tray
/// menu to render per-workspace status icons and toggle entries.
///
/// Aggregation rules (applied in order):
///   any project Failed   → Failed
///   else any Starting    → Starting
///   else all Running     → Running
///   else (Stopped/empty) → Stopped
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceStatusSummary {
    pub workspace_name: String,
    pub phase: RuntimePhase,
    pub project_count: usize,
}

impl RuntimeStatusRecord {
    pub fn unresolved(
        project_id: String,
        workspace_name: String,
        workspace_dir: String,
        runtime_label: String,
        detail: String,
    ) -> Self {
        Self {
            phase: RuntimePhase::Failed,
            workspace_name,
            transport: "http".into(),
            pid: None,
            log_path: String::new(),
            resolved_jar_path: String::new(),
            service_mode: "manager-process".into(),
            project_id,
            workspace_dir,
            runtime_label,
            detail,
            exit_code: None,
            wait: None,
        }
    }

    /// This status as a screen reads it while a fleet start holds the waits in `waits` (B4): a stopped workspace that waits
    /// reads Queued with the wait's own detail (which names the workspace it waits for and the seconds left).
    pub fn read_with_the_queue_waits(mut self, waits: &[QueueWait]) -> Self {
        if self.phase == RuntimePhase::Stopped {
            if let Some(wait) = waits.iter().find(|wait| wait.workspace == self.workspace_name) {
                self.phase = RuntimePhase::Queued;
                self.detail = if wait.waiting_for.is_empty() {
                    crate::field_view::QUEUED_DETAIL.to_string()
                } else {
                    wait.row_text()
                };
                // R-A7: the same wait as typed fields, for the screen to read beside the detail text.
                self.wait = if wait.waiting_for.is_empty() {
                    None
                } else {
                    Some(StatusWait {
                        waiting_for: wait.waiting_for.clone(),
                        seconds_left: wait.left_secs,
                        limit_secs: wait.limit_secs,
                    })
                };
            }
        }
        self
    }
}

/// One wait of a fleet start: the workspace that waits, the workspace it waits for, and the seconds left of the limit (B4).
#[derive(Debug, Clone)]
pub struct QueueWait {
    pub workspace: String,
    pub waiting_for: String,
    /// Some(seconds left) for the active row; None for a row behind it, which names its predecessor only (R-A8).
    pub left_secs: Option<u64>,
    pub limit_secs: u64,
}

impl QueueWait {
    /// The status detail of a waiting row: the workspace it waits for, with the seconds LEFT of the limit on the active row only (B4, R-A8).
    pub fn row_text(&self) -> String {
        match self.left_secs {
            None => format!("waiting for {}", self.waiting_for),
            Some(left) => format!("waiting for {}, {} s of {}", self.waiting_for, left, self.limit_secs),
        }
    }
}

/// Reference to a project's runtime — identifies which workspace process
/// the project belongs to. Built by manager_service from a `ProjectRecord`
/// + the resolved jawata runtime location.
#[derive(Debug, Clone)]
pub struct RuntimeReference {
    pub project_id: String,
    pub workspace_name: String,
    /// Eclipse `-data` directory for the workspace's jawata process.
    /// Lives at `<data_root>/workspaces/<workspace_name>/`. Manager_service
    /// writes `workspace.json` into here before spawn.
    pub workspace_dir: String,
    pub runtime_label: String,
    pub resolved_jar_path: String,
    /// Sprint 21a (item F): `-D` system properties handed to the resident JVM
    /// (knowledge-store mode, memory roots, crawl caps). MUST precede `-jar`.
    pub jvm_properties: Vec<String>,
    /// studio#28: this resident's heap ceiling in megabytes, applied as
    /// `-Xmx<n>m`. Always a number — the workspace's own setting when it has
    /// one, otherwise `resident::DEFAULT_MAX_HEAP_MB`. Resolving the default at
    /// the call site rather than here keeps "unbounded" unrepresentable: there
    /// is no value of this field that launches a resident without a bound.
    pub max_heap_mb: u32,
    /// studio#29: the JDWP port for this resident, when the workspace has debug
    /// turned on. `None` — the default — launches with no debug agent, and no
    /// agent can be added to a JVM afterwards, which is exactly why the setting
    /// has to reach the LAUNCH LINE rather than a running process.
    pub debug_port: Option<u16>,
    /// Sprint 15 Stage 10: bind port for the resident-JVM HTTP transport.
    /// Allocated once per workspace via
    /// `ConfigStore::get_or_allocate_workspace_state` and stable across
    /// manager restarts.
    pub resident_port: u16,
    /// Sprint 15 Stage 10: Bearer token the resident JVM accepts and the
    /// manager-deployed MCP-config writes into client `Authorization`
    /// headers (Stage 11). Allocated alongside `resident_port`.
    pub resident_token: String,
    /// The engine's own version, when it is known — a managed runtime carries
    /// one, a hand-built local jar does not (studio#14).
    ///
    /// It decides HOW the token reaches the resident: an engine that reads a
    /// token file gets a 0600 file, an older one still gets `-token` on argv,
    /// because an engine that ignores the file would generate its own token and
    /// 401 every client the manager just configured.
    pub engine_version: Option<String>,
    /// 28h S15 (the carry from S12 slice 7): the folder of the deployed seat files, handed to the engine in
    /// its environment as [`SEATS_DIR_ENV`]. The engine reads it to give the seats that declare a `schedule:`
    /// to its seat scheduler; without it an engine this studio starts schedules nothing and the schedule the
    /// old runner had would never run on the new start path. `None` only for a reference built by hand
    /// (a test), never by `resolve_runtime_reference_with`.
    pub seats_dir: Option<String>,
    /// 28h S15: the brains the engine's own agent starts (`jawata.agent.brain`, `jawata.agent.hireBrains`),
    /// written from what is installed on this machine and put in the engine's
    /// environment beside [`SEATS_DIR_ENV`]. Empty when nothing is installed, and then the engine answers
    /// its no-brain sentence.
    pub agent_brain: crate::agent_brain_settings::AgentBrainSettings,
}

/// The engine's environment name for the seat-files folder (jawata-mcp `DefaultEngineSettings`:
/// `jawata.agent.seatsDir`). An engine that does not read it ignores it.
pub const SEATS_DIR_ENV: &str = "JAWATA_AGENT_SEATS_DIR";
/// The engine's environment name for the folder of the typed skills, beside the seats folder (D53 (d)).
pub const SKILLS_DIR_ENV: &str = "JAWATA_AGENT_SKILLS_DIR";
/// The single list of the earlier form, which held the last window's folders for the whole workspace. It is removed when a window's own
/// list is written, so nothing reads it as current.
pub const EDITOR_FOLDERS_FILE: &str = "editor-folders.txt";
/// The folder in a workspace's folder that holds one list per editor window, `<window>.txt`, one folder to a line.
pub const EDITOR_FOLDERS_DIR: &str = "editor-folders";
/// The engine's environment name for that folder (jawata-mcp `DefaultEngineSettings`: `jawata.editor.folders.dir`). The engine reads the
/// lists in it on every access question, so a window's change is seen without a restart (his word 2026-11-20).
pub const EDITOR_FOLDERS_DIR_ENV: &str = "JAWATA_EDITOR_FOLDERS_DIR";
/// The door's forwarder program and its routes file, told to the engine at its start (F2: the engine starts the agents' one server).
pub const DOOR_PROGRAM_ENV: &str = "JAWATA_DOOR_PROGRAM";
pub const DOOR_ROUTES_ENV: &str = "JAWATA_DOOR_ROUTES";

/// Keeps the VS Code workspace name a window gave in `<window>.name` beside its list, when that list exists and the name is not empty; otherwise removes that file.
pub fn remember_editor_window_name(workspace_dir: &std::path::Path, window: &str, name: &str) -> std::io::Result<()> {
    let folder = workspace_dir.join(EDITOR_FOLDERS_DIR);
    let list = window_file(window);
    let name_file = folder.join(format!("{}.name", list.trim_end_matches(".txt")));
    let first = name.lines().map(str::trim).find(|line| !line.is_empty());
    match first {
        Some(first) if folder.join(&list).exists() => {
            std::fs::create_dir_all(&folder)?;
            std::fs::write(&name_file, first)
        }
        _ => match std::fs::remove_file(&name_file) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        },
    }
}

/// A window's name as a file name: only letters, digits, `-` and `_` are kept, so no name can reach outside the folder.
fn window_file(window: &str) -> String {
    let kept: String = window.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    format!("{}.txt", if kept.is_empty() { "window" } else { &kept })
}

/// Records the folders one editor window holds for the workspace whose folder is `workspace_dir`, replacing what that window recorded
/// before, in this workspace and in every other one beside it (a window whose folders moved to another workspace keeps no list in the old
/// one, second audit 2026-11-20), and leaving every other window's list as it is: blanks and repeats are dropped, order is kept. A window
/// that holds no folder has no list. The shared list of the earlier form is removed.
pub fn remember_editor_folders(workspace_dir: &std::path::Path, window: &str, folders: &[String]) -> std::io::Result<()> {
    let mut kept: Vec<&str> = Vec::new();
    for folder in folders.iter().map(|f| f.trim()).filter(|f| !f.is_empty()) {
        if !kept.contains(&folder) {
            kept.push(folder);
        }
    }
    let lists = workspace_dir.join(EDITOR_FOLDERS_DIR);
    let _ = std::fs::remove_file(workspace_dir.join(EDITOR_FOLDERS_FILE));
    // a list another workspace keeps that cannot be cleared does not stop this one being written; it is reported after
    let cleared = match workspace_dir.parent() {
        Some(root) => forget_editor_window(root, window),
        None => match std::fs::remove_file(lists.join(window_file(window))) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    };
    if !kept.is_empty() {
        std::fs::create_dir_all(&lists)?;
        std::fs::write(lists.join(window_file(window)), kept.join("\n"))?;
    }
    cleared
}

/// The folders [`remember_editor_folders`] last recorded for `window` in the workspace whose folder is `workspace_dir`; `None` when nothing
/// is recorded or the window has no name.
pub fn editor_window_folders(workspace_dir: &std::path::Path, window: &str) -> Option<Vec<String>> {
    if window.is_empty() {
        return None;
    }
    let text = std::fs::read_to_string(workspace_dir.join(EDITOR_FOLDERS_DIR).join(window_file(window))).ok()?;
    Some(text.lines().map(str::trim).filter(|f| !f.is_empty()).map(str::to_string).collect())
}

/// The file in `windows_dir` that keeps the process of an editor window's extensions, `<window>.pid`.
fn window_process_file(windows_dir: &std::path::Path, window: &str) -> std::path::PathBuf {
    windows_dir.join(window_file(window).replace(".txt", ".pid"))
}

/// What tells one running process from another given the same number later, and that no clock step moves: on Linux the boot's own id and
/// the process's start count since boot; on macOS the start time `ps` reports; none elsewhere, where the process number alone decides. A start time computed from the wall clock
/// moved when the clock was stepped and dropped an open window (sign-off audit 2026-11-20, the repair of finding C).
pub(crate) fn process_identity(pid: u32) -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        let ticks = crate::eclipse_notes::proc_stat_start_ticks(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)?;
        let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
        return Some(format!("{}:{ticks}", boot.trim()));
    }
    // macOS: the start time `ps` reports, which the kernel fixed when the process began, so a later clock step does not move it and another
    // process given the number after a reboot shows another start (scoped audit 2026-11-20: dropping it on macOS brought back a reused number
    // keeping an ended window's folders). Not the BSDs, whose start time follows a stepped clock (sign-off audit, note 1).
    #[cfg(target_os = "macos")]
    {
        return crate::eclipse_notes::process_start_millis(pid).map(|started| format!("started:{started}"));
    }
    #[allow(unreachable_code)]
    {
        let _ = pid;
        None
    }
}

/// Whether the process `pid` still lives and, where an identity was kept for it, is the same process and not another given its number.
pub(crate) fn window_process_lives(pid: u32, noted: Option<&str>) -> bool {
    process_alive(pid) && noted.is_none_or(|noted| process_identity(pid).is_none_or(|now| now == noted))
}

/// Keeps the process of an editor window's extensions, which lives as long as the window, so a window that ends without saying so (a
/// crash, a kill, a shutdown) can be told from one that is open (second audit 2026-11-20, finding 2), with its identity where the system
/// gives one, so another process given the same number later (after a reboot) is not taken for the window (third audit, finding C).
pub fn note_editor_window_process(windows_dir: &std::path::Path, window: &str, pid: u32, identity: Option<&str>) -> std::io::Result<()> {
    std::fs::create_dir_all(windows_dir)?;
    let noted = match identity {
        Some(identity) => format!("{pid} {identity}"),
        None => pid.to_string(),
    };
    std::fs::write(window_process_file(windows_dir, window), noted)
}

/// The file in `windows_dir` that keeps the workspace file of an editor window, `<window>.workspace`.
fn window_workspace_path(windows_dir: &std::path::Path, window: &str) -> std::path::PathBuf {
    windows_dir.join(window_file(window).replace(".txt", ".workspace"))
}

/// Keeps the workspace file of an editor window in `windows_dir`, replacing what was kept; with None it removes what was kept.
pub fn note_editor_window_workspace_file(windows_dir: &std::path::Path, window: &str, file: Option<&str>) -> std::io::Result<()> {
    let path = window_workspace_path(windows_dir, window);
    match file {
        Some(file) => {
            std::fs::create_dir_all(windows_dir)?;
            std::fs::write(path, file)
        }
        None => match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// The workspace file kept for an editor window in `windows_dir`; none when nothing is kept, the file is blank, or the window has no name.
pub fn editor_window_workspace_file(windows_dir: &std::path::Path, window: &str) -> Option<String> {
    if window.is_empty() {
        return None;
    }
    let text = std::fs::read_to_string(window_workspace_path(windows_dir, window)).ok()?;
    let file = text.trim();
    (!file.is_empty()).then(|| file.to_string())
}

/// Removes the kept process of a window that said it closed.
pub fn forget_editor_window_process(windows_dir: &std::path::Path, window: &str) {
    let _ = std::fs::remove_file(window_process_file(windows_dir, window));
}

/// Forgets, in every workspace under `workspace_root`, the lists of the windows whose kept process `alive` says has ended (asked with the
/// process number and the identity kept with it), and the kept process with them; answers the windows forgotten. A window whose process
/// was never kept (an older extension) is left as it is, since nothing says it ended.
pub fn sweep_ended_editor_windows(windows_dir: &std::path::Path, workspace_root: &std::path::Path, alive: impl Fn(u32, Option<&str>) -> bool) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(windows_dir) else {
        return Vec::new();
    };
    let mut ended = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("pid") {
            continue;
        }
        let Some(window) = path.file_stem().and_then(|s| s.to_str()).map(str::to_string) else {
            continue;
        };
        let noted = std::fs::read_to_string(&path).unwrap_or_default();
        let mut parts = noted.split_whitespace();
        let pid = parts.next().and_then(|p| p.parse::<u32>().ok());
        let identity = parts.next();
        if pid.is_some_and(|pid| alive(pid, identity)) {
            continue;
        }
        if forget_editor_window(workspace_root, &window).is_ok() {
            let _ = std::fs::remove_file(&path);
            let _ = std::fs::remove_file(window_workspace_path(windows_dir, &window));
            ended.push(window);
        }
    }
    ended
}

/// Removes a closed window's list from every workspace under `workspace_root`, since a window does not say which workspace it used.
pub fn forget_editor_window(workspace_root: &std::path::Path, window: &str) -> std::io::Result<()> {
    let Ok(workspaces) = std::fs::read_dir(workspace_root) else {
        return Ok(());
    };
    let mut first_failure: Option<std::io::Error> = None;
    for workspace in workspaces.flatten() {
        // a file beside the workspaces' folders is no workspace and holds no list
        if !workspace.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let stem = window_file(window);
        let stem = stem.trim_end_matches(".txt");
        let list = workspace.path().join(EDITOR_FOLDERS_DIR).join(format!("{stem}.txt"));
        let name = workspace.path().join(EDITOR_FOLDERS_DIR).join(format!("{stem}.name"));
        for file in [list, name] {
            match std::fs::remove_file(&file) {
                // one file that cannot be removed does not keep the window's other files: each is tried, the first failure is reported
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    first_failure.get_or_insert(e);
                }
                _ => {}
            }
        }
    }
    first_failure.map_or(Ok(()), Err)
}

/// The environment entry that tells the engine where the windows' lists are kept.
fn editor_folders_environment(workspace_dir: &str) -> (String, String) {
    (EDITOR_FOLDERS_DIR_ENV.to_string(), std::path::Path::new(workspace_dir).join(EDITOR_FOLDERS_DIR).to_string_lossy().into_owned())
}

/// Launch request for one jawata spawn. Manager_service has already
/// written `<workspace_dir>/workspace.json` with the full project list of
/// the workspace before calling `start_runtime`.
#[derive(Debug, Clone)]
pub struct RuntimeLaunchRequest {
    pub project_path: String,
    pub reference: RuntimeReference,
}

#[derive(Debug, Clone)]
pub struct CommandSpec {
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub log_path: String,
}

/// One jawata process owned by the manager. Sprint 10 v0.10.4: shared
/// across every project whose `workspace_name` matches this entry's key.
/// Whether a managed runtime is still up, and if not, its exit code (Owned
/// only — an adopted orphan has no captured exit status, hence `None`).
enum Liveness {
    Alive,
    Dead { code: Option<i32> },
}

/// The process behind a managed runtime. Sprint 27a Stage 10 (studio #1):
/// Studio used to hold only a `Child`, so a resident that outlived Studio
/// could never be recovered. `Adopted` records a resident THIS Studio did not
/// spawn — reached by the port it answers on and killable by its discovered
/// PID — so ownership survives a Studio restart.
enum RuntimeProcess {
    Owned(Child),
    /// A resident this Studio did not spawn. `port`/`token` are kept so the
    /// identity can be RE-VERIFIED at kill time (a PID alone can be recycled to
    /// an unrelated process — killing it would be a `kill -9` on a stranger).
    Adopted { pid: u32, port: u16, token: String },
}

/// The status record's detail for a workspace runtime that exited without the manager stopping it.
///
/// Status 70 is the engine's own watchdog (REL44-32): its HTTP listener stopped answering while the
/// process lived, and it exits by design instead of staying deaf. That reason is worth saying,
/// because a bare "status 70" leaves it to be guessed. Every other status keeps the wording it has
/// always had. `respawning` is the join-and-start path's phrasing ("; respawning."); the read-only
/// status read reports the death without claiming a respawn.
fn unexpected_exit_detail(code: Option<i32>, respawning: bool) -> String {
    if code == Some(70) {
        return format!(
            "Workspace runtime exited because its HTTP listener stopped answering (status 70, by \
             design: a resident that cannot be reached exits instead of staying deaf){}",
            if respawning { "; respawning." } else { "." }
        );
    }
    let prefix = if respawning { "Previous workspace runtime" } else { "Workspace runtime" };
    let tail = if respawning { "; respawning." } else { "." };
    if code == Some(0) {
        format!("{prefix} exited unexpectedly (status 0){tail}")
    } else {
        format!(
            "{prefix} exited unexpectedly with status {}{tail}",
            code.map(|c| c.to_string()).unwrap_or_else(|| "unknown".into())
        )
    }
}

impl RuntimeProcess {
    fn id(&self) -> u32 {
        match self {
            RuntimeProcess::Owned(child) => child.id(),
            RuntimeProcess::Adopted { pid, .. } => *pid,
        }
    }

    /// Is the process still alive? Owned: reap via `try_wait`. Adopted: probe
    /// the PID (`kill -0`), since we hold no `Child` to wait on.
    fn liveness(&mut self) -> Result<Liveness, String> {
        match self {
            RuntimeProcess::Owned(child) => child
                .try_wait()
                .map(|opt| match opt {
                    Some(status) => Liveness::Dead { code: status.code() },
                    None => Liveness::Alive,
                })
                .map_err(|error| format!("failed to inspect JAWATA process state: {error}")),
            RuntimeProcess::Adopted { pid, .. } => Ok(if process_alive(*pid) {
                Liveness::Alive
            } else {
                Liveness::Dead { code: None }
            }),
        }
    }

    /// Kill the process and reap it. Owned: `Child::kill` + `wait`. Adopted:
    /// re-verify the resident still answers on its port with its token (so a
    /// recycled PID is never killed), then kill by PID — and REPORT a failure
    /// rather than silently succeeding (issue #1, "Stop must act or report
    /// honestly"). If it no longer answers it is already gone, so reporting
    /// stopped is honest and killing the (possibly reused) PID is refused.
    fn kill_and_reap(&mut self) -> Result<(), String> {
        match self {
            RuntimeProcess::Owned(child) => {
                child
                    .kill()
                    .map_err(|error| format!("failed to stop JAWATA process: {error}"))?;
                let _ = child.wait();
                Ok(())
            }
            RuntimeProcess::Adopted { pid, port, token } => {
                // Kill only if OUR pid is still the process listening on the port
                // AND it answers our token. This refuses two dangers: a recycled
                // pid (stored pid no longer the listener), and a resident that
                // relaunched on the same port with a NEW pid (the listener's pid
                // would differ from ours). If either holds, the thing we adopted
                // is gone — report stopped, never kill a stranger (F4).
                if pid_listening_on(*port) == Some(*pid) && resident_answers(*port, token) {
                    kill_pid(*pid)
                } else {
                    Ok(())
                }
            }
        }
    }
}

struct ManagedRuntime {
    process: RuntimeProcess,
    started_at: Instant,
    log_path: String,
    /// Project IDs whose `workspace_name` made them members of this
    /// process. The process is killed when the last member leaves.
    members: HashSet<String>,
    /// Snapshot of the reference used to start the process — re-applied
    /// to per-project status records when other members query status.
    workspace_dir: String,
    runtime_label: String,
    resolved_jar_path: String,
    /// Sprint 15 Stage 10: per-workspace HTTP port the fork is bound to
    /// (`-port <N>`). Carried so status records expose the URL the
    /// manager-deployed MCP clients connect to.
    resident_port: u16,
    /// mcp#27: the bearer token this resident accepts, carried so the sibling
    /// registry can be written as a PROJECTION of this map rather than by
    /// read-modify-writing a file. A resident refuses an unauthenticated
    /// caller, so a registry row without the token names a server no sibling
    /// can actually ask — the port alone is an address nobody can use.
    ///
    /// `Adopted` keeps its own copy inside the variant because it needs one to
    /// re-verify the process it did not spawn; this field is the one place
    /// BOTH kinds answer from, so the projection does not have to know which
    /// kind it is looking at.
    resident_token: String,
    /// Sprint 15 Stage 10: flipped to true by the stdout-capture thread
    /// the moment the fork emits its `READY url=... token=...` line.
    /// Phase transitions consult this to mark Running on a real readiness
    /// signal rather than the legacy 2s-elapsed heuristic.
    ready: Arc<AtomicBool>,
}

pub struct RuntimeManager {
    paths: AppPaths,
    /// Sprint 10 v0.10.4: keyed by `workspace_name`, not `project_id`.
    handles: Mutex<HashMap<String, ManagedRuntime>>,
    /// Per-project snapshot cache. Multiple snapshots may point at the
    /// same `workspace_name` and reflect the same workspace process.
    snapshots: Mutex<HashMap<String, RuntimeStatusRecord>>,
    /// Told once each time a resident becomes reachable — spawned and READY, or adopted.
    ready_listener: Mutex<Option<ReadyListener>>,
    /// The door's forwarder program and routes file, when the studio has laid them down; told to each engine it starts.
    door: Mutex<Option<(String, String)>>,
}

/// A resident that has just become reachable.
#[derive(Debug, Clone)]
pub struct ResidentUp {
    pub url: String,
    pub token: String,
    /// The engine jar it runs, so a listener can tell a new engine build from a restart.
    pub engine: String,
}

/// Called on studio's own threads; must not block for long.
pub type ReadyListener = Arc<dyn Fn(ResidentUp) + Send + Sync>;

impl ResidentUp {
    fn of(reference: &RuntimeReference) -> Self {
        Self {
            url: format!("http://127.0.0.1:{}/mcp", reference.resident_port),
            token: reference.resident_token.clone(),
            engine: reference.resolved_jar_path.clone(),
        }
    }
}

impl RuntimeManager {
    pub fn new(paths: AppPaths) -> Self {
        let snapshots = read_runtime_state(&paths.runtime_state_file).unwrap_or_default();
        Self {
            paths,
            handles: Mutex::new(HashMap::new()),
            snapshots: Mutex::new(snapshots),
            ready_listener: Mutex::new(None),
            door: Mutex::new(None),
        }
    }

    /// Tells each engine started from now on where the door's forwarder program and its routes file are.
    pub fn set_door(&self, program: String, routes: String) {
        *self.door.lock().unwrap() = Some((program, routes));
    }

    /// Be told whenever a resident becomes reachable, on EVERY path that brings one up:
    /// studio's start, start-all, reload-all, a single start, the restart after an engine
    /// update, and adopting a resident that outlived a studio restart. Hooked here, at the
    /// two places a resident is known to answer, rather than at each caller — a hook per
    /// start path is how a restart came to reload nothing.
    pub fn on_resident_ready(&self, listener: ReadyListener) {
        *self.ready_listener.lock().expect("ready listener mutex poisoned") = Some(listener);
    }

    pub(crate) fn ready_listener(&self) -> Option<ReadyListener> {
        self.ready_listener.lock().expect("ready listener mutex poisoned").clone()
    }

    /// Start (or join) the workspace's runtime for `launch_request.reference`.
    /// If the workspace's process is already running, this just adds the
    /// project as a member and returns the workspace's status. Otherwise
    /// spawns jawata. Caller (manager_service) must have written
    /// `workspace.json` into `workspace_dir` before calling.
    pub fn start_runtime(
        &self,
        launch_request: &RuntimeLaunchRequest,
    ) -> Result<RuntimeStatusRecord, String> {
        // 28h S2a: an engine installed before this start is the one that now runs, so its "takes effect when the
        // services restart" notice is spent.
        crate::engine_activity::services_started();
        let spec = self.command_spec_for(launch_request);
        let started = self.start_runtime_with_spec(&launch_request.reference, spec);
        // The tray repaints on the ACTION. Announced here rather than by the five service
        // methods above, because every start in this product arrives through this one.
        crate::notify_runtime_changed();
        started
    }

    /// Internal entry point that takes the already-built `CommandSpec`.
    /// Public-in-crate so unit tests can spawn a tiny stand-in command
    /// (e.g. `sleep`) instead of `java -jar jawata.jar` to verify the
    /// workspace-grouped membership lifecycle without depending on a real
    /// jawata runtime.
    pub(crate) fn start_runtime_with_spec(
        &self,
        reference: &RuntimeReference,
        spec: CommandSpec,
    ) -> Result<RuntimeStatusRecord, String> {
        // Fast path: workspace already running. Add membership, return
        // workspace's PID as this project's status.
        if let Some(status) = self.try_join_running_workspace(reference)? {
            return Ok(status);
        }

        // studio #1: before spawning, ADOPT a resident that outlived this
        // Studio. Spawning a second copy on a port an orphan still holds makes
        // the new resident exit 0 (jawata-mcp#2) → phase Failed → an autostart
        // retry loop. Probing the port first breaks that loop at its root.
        if let Some(status) = self.try_adopt(reference)? {
            return Ok(status);
        }

        self.paths.ensure_dirs()?;
        fs::create_dir_all(&reference.workspace_dir).map_err(|error| {
            format!(
                "failed to create workspace dir {}: {error}",
                reference.workspace_dir
            )
        })?;

        let log_path = spec.log_path.clone();
        let stderr_file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|error| format!("failed to open {log_path}: {error}"))?;

        let mut command = Command::new(&spec.command);
        command.args(&spec.args);
        spawn_without_console(&mut command);
        command.stdin(Stdio::piped());
        // Sprint 15 Stage 10: pipe stdout (was direct-to-file) so the
        // capture thread can both tee to the log AND watch for the
        // `READY url=... token=...` line the fork v1.8.5 emits when its
        // HTTP listener is bound. Stderr stays piped directly to the log.
        command.stdout(Stdio::piped());
        command.stderr(Stdio::from(stderr_file));

        for (key, value) in &spec.env {
            command.env(key, value);
        }

        let mut child = command.spawn().map_err(|error| {
            format!(
                "failed to launch JAWATA. Confirm Java and the resolved runtime path are valid: {error}"
            )
        })?;

        let pid = child.id();
        let ready = Arc::new(AtomicBool::new(false));

        // Sprint 15 Stage 10: stdout-capture thread. Tees each line to the
        // log file AND watches for the READY contract. The thread exits on
        // EOF (when the child exits or closes its stdout). Errors writing
        // to the log are best-effort — they shouldn't tear down the
        // workspace just because the log file rotated.
        if let Some(stdout) = child.stdout.take() {
            let log_path_for_thread = log_path.clone();
            let ready_flag = Arc::clone(&ready);
            let announce = self
                .ready_listener()
                .map(|listener| (listener, ResidentUp::of(reference)));
            std::thread::Builder::new()
                .name(format!("runtime-stdout:{}", reference.workspace_name))
                .spawn(move || {
                    let mut log_file = match OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&log_path_for_thread)
                    {
                        Ok(f) => f,
                        Err(_) => return, // log open failed; nothing to tee to
                    };
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        // studio#14: the log file OUTLIVES the process, so a
                        // token echoed here is a credential at rest. An engine
                        // new enough to read a token file already prints
                        // `token-file=<path>`; an older one still prints the
                        // secret, and this is where that copy is stopped.
                        let _ = writeln!(log_file, "{}", redact_token(&line));
                        // The fork emits exactly one READY line of the form
                        // `READY url=http://<bind>:<port> <token field>`
                        // when its HTTP listener is bound. First occurrence
                        // wins; subsequent matches are no-ops.
                        if line.starts_with("READY url=")
                            && !ready_flag.swap(true, Ordering::AcqRel)
                        {
                            if let Some((listener, up)) = &announce {
                                listener(up.clone());
                            }
                        }
                    }
                })
                .map_err(|error| format!("failed to spawn stdout-capture thread: {error}"))?;
        }

        let status = RuntimeStatusRecord {
            project_id: reference.project_id.clone(),
            phase: RuntimePhase::Starting,
            workspace_name: reference.workspace_name.clone(),
            transport: "http".into(),
            pid: Some(pid),
            workspace_dir: reference.workspace_dir.clone(),
            log_path: log_path.clone(),
            runtime_label: reference.runtime_label.clone(),
            resolved_jar_path: reference.resolved_jar_path.clone(),
            service_mode: "manager-process".into(),
            detail: "Process launched. Waiting for fork READY line on stdout.".into(),
            exit_code: None,
            wait: None,
        };

        let mut members = HashSet::new();
        members.insert(reference.project_id.clone());
        self.handles.lock().expect("runtime mutex poisoned").insert(
            reference.workspace_name.clone(),
            ManagedRuntime {
                process: RuntimeProcess::Owned(child),
                started_at: Instant::now(),
                log_path,
                members,
                workspace_dir: reference.workspace_dir.clone(),
                runtime_label: reference.runtime_label.clone(),
                resolved_jar_path: reference.resolved_jar_path.clone(),
                resident_port: reference.resident_port,
                resident_token: reference.resident_token.clone(),
                ready,
            },
        );
        // mcp#27: after the insert, so the projection includes the resident we
        // just launched. Deliberately not `?` — see publish_sibling_registry.
        self.publish_sibling_registry();
        self.persist_snapshot(status.clone())?;

        Ok(status)
    }

    /// mcp#27 — publish the residents this manager believes are running, so a
    /// resident asked for a symbol it does not have can ask the others.
    ///
    /// A PROJECTION of `handles`, never a read-modify-write of the file: the
    /// map is what this process actually believes, and a file edited in place
    /// drifts from it the first time a write is lost. Rebuilding means the file
    /// cannot disagree with the manager for longer than one spawn.
    ///
    /// <b>It publishes on spawn and on adopt, and does NOT remove a row on
    /// stop.</b> A stopped resident therefore leaves its row behind until the
    /// next spawn re-projects the map. That is deliberate and the reading side
    /// is built for it: a row nothing answers on is reported as LISTED but not
    /// CONSULTED, so a sibling that is merely stopped stays distinguishable
    /// from a machine that never had one. Hooking every removal path would put
    /// the same invariant in seven places, which is the failure this file has
    /// already paid for elsewhere.
    ///
    /// Never fails a spawn. A resident that started is more valuable than a
    /// hint that did not get written, and the reading side treats an absent
    /// registry as "no siblings" — the ordinary case for a hand-launched
    /// resident with no Studio behind it.
    fn publish_sibling_registry(&self) {
        let rows: Vec<SiblingRow> = {
            let handles = self.handles.lock().expect("runtime mutex poisoned");
            let mut rows: Vec<SiblingRow> = handles
                .iter()
                .map(|(workspace_name, runtime)| SiblingRow {
                    workspace_name: workspace_name.clone(),
                    port: runtime.resident_port,
                    token: runtime.resident_token.clone(),
                })
                .collect();
            // A HashMap iterates in no particular order, so an unsorted
            // projection rewrites the file with the same facts in a new order
            // on every spawn. Sorted, an unchanged fleet produces an unchanged
            // file — which is what makes a diff of it mean something.
            rows.sort_by(|a, b| a.workspace_name.cmp(&b.workspace_name));
            rows
        };
        // Every workspace dir shares one parent — `<data_root>/workspaces` —
        // and that is the directory the resident walks up to. Taking it from a
        // handle rather than from settings means the file lands beside the
        // workspaces it describes by construction, whatever the data root is.
        let registry_dir = {
            let handles = self.handles.lock().expect("runtime mutex poisoned");
            handles
                .values()
                .find_map(|r| Path::new(&r.workspace_dir).parent().map(Path::to_path_buf))
        };
        let Some(registry_dir) = registry_dir else {
            // Nothing is running, so there is no workspace dir to derive the
            // location from — and nothing to publish either.
            return;
        };
        if let Err(error) = write_sibling_registry(&registry_dir, &rows) {
            eprintln!(
                "mcp#27: could not publish the sibling registry to {}: {error}. \
                 Residents will answer as if this machine has one workspace.",
                display_path(&registry_dir)
            );
        }
    }

    /// Test helper: returns the membership snapshot for a workspace, or
    /// None if no process is registered for that workspace. Used by unit
    /// tests to assert join/leave semantics without poking at private
    /// state. `pub(crate)` to keep it out of the public API.
    #[cfg(test)]
    pub(crate) fn workspace_members(&self, workspace_name: &str) -> Option<Vec<String>> {
        let handles = self.handles.lock().expect("runtime mutex poisoned");
        handles
            .get(workspace_name)
            .map(|h| h.members.iter().cloned().collect())
    }

    /// Test helper: returns the PID of the workspace's process, or None.
    #[cfg(test)]
    pub(crate) fn workspace_pid(&self, workspace_name: &str) -> Option<u32> {
        let handles = self.handles.lock().expect("runtime mutex poisoned");
        handles.get(workspace_name).map(|h| h.process.id())
    }

    /// Project leaves the workspace. If the workspace's process has no
    /// remaining members, it is killed. The caller (manager_service) is
    /// responsible for rewriting `workspace.json` so the still-running
    /// jawata (when there are remaining members) drops the leaving
    /// project from its in-memory state via the file watcher.
    pub fn stop_runtime(
        &self,
        reference: &RuntimeReference,
    ) -> Result<RuntimeStatusRecord, String> {
        let stopped = self.stop_runtime_inner(reference);
        // Announced whatever the outcome: a stop that failed part-way has still changed
        // what is running, and that is exactly when the tray must not keep saying the old
        // thing. Wrapped rather than placed at a return site, so no path can miss it.
        crate::notify_runtime_changed();
        stopped
    }

    fn stop_runtime_inner(
        &self,
        reference: &RuntimeReference,
    ) -> Result<RuntimeStatusRecord, String> {
        // studio #1 (F1): a stop must ACT even when the handle map is cold — the
        // tray "Stop all" can fire before any dashboard poll adopted the
        // orphans. Self-adopt first, so a resident that outlived Studio becomes
        // a handle this stop then kills, instead of returning Ok having killed
        // nothing. No-op when already managed or nothing answers.
        self.try_adopt(reference)?;

        // N2: take the handle to kill out UNDER the lock, then release the lock
        // BEFORE kill_and_reap — its adopted re-verify is a ≤500ms network probe,
        // and holding the handles mutex across it would freeze every other
        // status/start/stop for that long.
        let to_kill = {
            let mut handles = self.handles.lock().expect("runtime mutex poisoned");
            if let Some(handle) = handles.get_mut(&reference.workspace_name) {
                handle.members.remove(&reference.project_id);
                if handle.members.is_empty() {
                    handles.remove(&reference.workspace_name)
                } else {
                    None
                }
            } else {
                None
            }
        };
        let mut killed = false;
        if let Some(mut handle) = to_kill {
            handle.process.kill_and_reap()?;
            killed = true;
        }

        let detail = if killed {
            "Workspace runtime stopped (last project left).".into()
        } else {
            "Project left the workspace; runtime continues for remaining members.".into()
        };
        let status = RuntimeStatusRecord {
            project_id: reference.project_id.clone(),
            phase: RuntimePhase::Stopped,
            workspace_name: reference.workspace_name.clone(),
            transport: "http".into(),
            pid: None,
            workspace_dir: reference.workspace_dir.clone(),
            log_path: self.default_log_path(&reference.workspace_name),
            runtime_label: reference.runtime_label.clone(),
            resolved_jar_path: reference.resolved_jar_path.clone(),
            service_mode: "manager-process".into(),
            detail,
            exit_code: None,
            wait: None,
        };

        self.persist_snapshot(status.clone())?;
        Ok(status)
    }

    /// Test only: records a process the studio owns as the running resident of `workspace_name`, as a start would.
    #[cfg(test)]
    pub(crate) fn record_owned_for_test(&self, workspace_name: &str, child: std::process::Child) {
        self.handles.lock().expect("runtime mutex poisoned").insert(
            workspace_name.to_string(),
            ManagedRuntime {
                process: RuntimeProcess::Owned(child),
                started_at: std::time::Instant::now(),
                log_path: String::new(),
                members: std::collections::HashSet::new(),
                workspace_dir: String::new(),
                runtime_label: "test-runtime".into(),
                resolved_jar_path: "/dev/null".into(),
                resident_port: 2,
                resident_token: "test-token".into(),
                ready: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)),
            },
        );
    }

    /// Stops every process recorded in the handle map, by its recorded handle or pid only, and returns one error text per failed kill.
    pub(crate) fn stop_every_recorded_runtime(&self) -> Vec<String> {
        // Take the handles out under the lock, then release it before killing (kill_and_reap may probe the network).
        let taken: Vec<ManagedRuntime> = {
            let mut handles = self.handles.lock().expect("runtime mutex poisoned");
            handles.drain().map(|(_, handle)| handle).collect()
        };
        let mut errors = Vec::new();
        for mut handle in taken {
            if let Err(error) = handle.process.kill_and_reap() {
                errors.push(error);
            }
        }
        crate::notify_runtime_changed();
        errors
    }

    /// Sprint 10 v0.10.4: stop the entire workspace process unconditionally.
    /// All members' snapshots become Stopped. Used by the "Stop workspace"
    /// button in the grouped Dashboard view.
    /// Workspaces whose process is up but has NOT yet signalled that it is ready.
    ///
    /// The phase cannot answer this. It reports `Starting` for two seconds and then
    /// `Running` whether the process is ready or not — a fallback added for stub test
    /// commands that never print a ready line, which applies to real residents too. A
    /// real one takes five to ten seconds to signal, so for most of its start-up it is
    /// reported as running while it cannot yet answer anything.
    ///
    /// Harald, dogfooding v4.2.3: "there is nothing degraded, we are starting -> the
    /// appearance of amber does not make sense." He is right, and this is why it
    /// happened: "up but not answering" is exactly what a fault looks like, so the tray
    /// was reading a true signal about a false premise. The ready flag is the premise,
    /// and it is the only thing here that tells a resident on its way up from one that
    /// is broken.
    pub fn workspaces_not_yet_ready(&self) -> Vec<String> {
        let handles = match self.handles.lock() {
            Ok(handles) => handles,
            Err(_) => return Vec::new(),
        };
        handles
            .iter()
            .filter(|(_, handle)| !handle.ready.load(Ordering::Acquire))
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Whether the workspace's engine is up (C1.1-4 F1): `Ready` only when its phase is Running and its READY line came (the
    /// ready flag). The 2 s phase guess is not read as up here, so the wait before the next workspace and the editor cannot
    /// end on it.
    pub fn engine_readiness(&self, reference: &RuntimeReference) -> EngineReadiness {
        let status = match self.get_runtime_status(reference) {
            Ok(status) => status,
            Err(error) => return EngineReadiness::Failed(error),
        };
        match status.phase {
            RuntimePhase::Failed => EngineReadiness::Failed(status.detail),
            RuntimePhase::Running if !self.workspaces_not_yet_ready().iter().any(|w| w == &reference.workspace_name) => {
                EngineReadiness::Ready
            }
            RuntimePhase::Stopped | RuntimePhase::Queued => EngineReadiness::Stopped,
            _ => EngineReadiness::Coming,
        }
    }

    pub fn stop_workspace_runtime(&self, workspace_name: &str) -> Result<(), String> {
        let stopped = self.stop_workspace_runtime_inner(workspace_name);
        crate::notify_runtime_changed();
        stopped
    }

    fn stop_workspace_runtime_inner(&self, workspace_name: &str) -> Result<(), String> {
        let removed = {
            let mut handles = self.handles.lock().expect("runtime mutex poisoned");
            handles.remove(workspace_name)
        };
        if let Some(mut handle) = removed {
            let members = handle.members.clone();
            // kill_and_reap kills an Owned child OR an Adopted orphan by PID —
            // and REPORTS a failure. An orphan is in this map because adopt-on-
            // start / adopt-on-status put it here, so "Stop workspace" acts on
            // it instead of silently returning Ok having killed nothing.
            handle.process.kill_and_reap()?;

            // Mark every member's snapshot as Stopped.
            for project_id in members {
                let snapshot = {
                    let snapshots = self
                        .snapshots
                        .lock()
                        .expect("runtime snapshot mutex poisoned");
                    snapshots.get(&project_id).cloned()
                };
                if let Some(mut s) = snapshot {
                    s.phase = RuntimePhase::Stopped;
                    s.pid = None;
                    s.detail = "Workspace runtime stopped.".into();
                    self.persist_snapshot(s)?;
                }
            }
        }
        Ok(())
    }

    pub fn get_runtime_status(
        &self,
        reference: &RuntimeReference,
    ) -> Result<RuntimeStatusRecord, String> {
        if let Some(status) = self.try_join_running_workspace_readonly(reference)? {
            return Ok(status);
        }

        // studio #1: with no live handle, a stale snapshot may claim Running
        // (an orphan that outlived Studio) or Failed (the doomed-respawn loop).
        // When intent says this workspace should be up, probe the port and
        // adopt a resident that is genuinely serving — the dashboard then reads
        // "Running (adopted)" instead of a false Running 0 / Failed. Guarded by
        // the snapshot phase so a genuinely-stopped workspace is not probed on
        // every poll (each probe is a bounded HTTP call).
        let expected_up = matches!(
            self.snapshots
                .lock()
                .expect("runtime snapshot mutex poisoned")
                .get(&reference.project_id)
                .map(|s| s.phase.clone()),
            Some(RuntimePhase::Running | RuntimePhase::Starting | RuntimePhase::Failed)
        );
        if expected_up {
            if let Some(status) = self.try_adopt(reference)? {
                return Ok(status);
            }
        }

        Ok(self
            .snapshots
            .lock()
            .expect("runtime snapshot mutex poisoned")
            .get(&reference.project_id)
            .cloned()
            .unwrap_or_else(|| RuntimeStatusRecord {
                project_id: reference.project_id.clone(),
                phase: RuntimePhase::Stopped,
                workspace_name: reference.workspace_name.clone(),
                transport: "http".into(),
                pid: None,
                workspace_dir: reference.workspace_dir.clone(),
                log_path: self.default_log_path(&reference.workspace_name),
                runtime_label: reference.runtime_label.clone(),
                resolved_jar_path: reference.resolved_jar_path.clone(),
                service_mode: "manager-process".into(),
                detail: "Runtime has not been started yet.".into(),
                exit_code: None,
                wait: None,
            }))
    }

    /// Forcefully forget a project's runtime association. Removes from
    /// snapshots and from any workspace's member set. If the project was
    /// the last member, the workspace process is killed.
    pub fn remove_project_runtime(&self, project_id: &str) -> Result<(), String> {
        // Find which workspace (if any) hosts this project, and leave it.
        let host_workspace = {
            let handles = self.handles.lock().expect("runtime mutex poisoned");
            handles
                .iter()
                .find_map(|(ws, h)| {
                    if h.members.contains(project_id) {
                        Some(ws.clone())
                    } else {
                        None
                    }
                })
        };

        if let Some(ws) = host_workspace {
            // N2: take the handle out under the lock, kill outside it (the
            // adopted re-verify is a network probe).
            let to_kill = {
                let mut handles = self.handles.lock().expect("runtime mutex poisoned");
                if let Some(handle) = handles.get_mut(&ws) {
                    handle.members.remove(project_id);
                    if handle.members.is_empty() {
                        handles.remove(&ws)
                    } else {
                        None
                    }
                } else {
                    None
                }
            };
            if let Some(mut handle) = to_kill {
                let _ = handle.process.kill_and_reap();
            }
        }

        let snapshots = {
            let mut snapshots = self
                .snapshots
                .lock()
                .expect("runtime snapshot mutex poisoned");
            snapshots.remove(project_id);
            snapshots.clone()
        };
        write_runtime_state(&self.paths.runtime_state_file, &snapshots)
    }

    /// The engine release that made `-token-file` a READ channel (studio#14).
    ///
    /// Before it, the flag parsed and was ignored: an engine given only
    /// `-token-file` would generate its OWN token, and every client the manager
    /// deployed would get 401 with no explanation. So the argv token stays for
    /// anything older — the exposure is the lesser fault, and it is named in
    /// the issue rather than silently accepted.
    ///
    /// MUST match the engine version that ships `ResolvedToken`.
    const MIN_TOKEN_FILE_ENGINE: &'static str = "3.10.0";

    /// Whether this engine reads the token from a file.
    ///
    /// `None` (a hand-built local jar) answers NO deliberately: the version is
    /// unknowable, and guessing wrong breaks authentication for every client.
    fn engine_reads_token_file(engine_version: Option<&str>) -> bool {
        match engine_version {
            Some(version) => {
                // Strip a leading `v` before comparing. `normalize_version`
                // already does this where the record is written, and this is the
                // belt: a tag-shaped string falls out of semver parsing into a
                // STRING comparison, where "v3.9.0" sorts ABOVE "3.10.0" and an
                // old engine would silently be handed the token file — 401 on
                // every client, from a version string nobody looked at.
                let v = version.trim().trim_start_matches('v');
                !matches!(
                    crate::release_manager::compare_version_strings(v, Self::MIN_TOKEN_FILE_ENGINE),
                    std::cmp::Ordering::Less
                )
            }
            None => false,
        }
    }

    pub fn command_spec_for(&self, launch_request: &RuntimeLaunchRequest) -> CommandSpec {
        let log_path = self.default_log_path(&launch_request.reference.workspace_name);
        let reference = &launch_request.reference;

        // Sprint 10 v0.10.4: jawata reads its project list from
        // <workspace_dir>/workspace.json (written by manager_service).
        //
        // Sprint 15 Stage 10: against fork v1.8.5 the default transport is
        // HTTP, so the manager pins it explicitly (-port + -token). The
        // resident JVM emits its READY line on stdout which the spawn path
        // captures to flip the phase to Running.
        let mut args: Vec<String> = Vec::new();

        // Sprint 27 D1: the Vector API module, for the embedder's matrix
        // multiply. Like every JVM option this MUST precede `-jar`.
        //
        // GUARDED, and the guard is not caution — it is measured. A JVM given
        // `--add-modules` for a module it does not have REFUSES TO START
        // ("Error occurred during initialization of boot layer", exit 1); it
        // does not warn and continue. Adding this unconditionally would brick
        // every resident on any JDK without the module — including the JDK
        // where the Vector API finally graduates out of incubator and
        // `jdk.incubator.vector` ceases to exist.
        //
        // Without the flag the embedder still produces IDENTICAL vectors: the
        // scalar implementation answers instead, slower. So this is a speed
        // flag and never a correctness one, and `health_check` reports which
        // implementation actually won rather than leaving anyone to infer it
        // from the presence of this argument.
        if vector_module_available() {
            args.push("--add-modules".into());
            args.push("jdk.incubator.vector".into());
        }

        // Sprint 15 B5c: conditional Lombok comprehension agent. JVM options
        // (`-javaagent`) MUST precede `-jar`, so this goes first. Only added
        // when a project of the workspace uses Lombok AND the product ships
        // lombok.jar. S19 dogfood (2026-10-21): every project the resident will
        // load is asked, not only the one this launch was made for, and an
        // engine without the jar is SAID, because a resident started without the
        // agent reports every Lombok-generated member as a compile error.
        let project_roots = crate::lombok::workspace_project_roots(
            std::path::Path::new(&reference.workspace_dir),
            std::path::Path::new(&launch_request.project_path),
        );
        match crate::lombok::decide(
            &project_roots,
            std::path::Path::new(&reference.resolved_jar_path),
        ) {
            crate::lombok::AgentDecision::Add(agent) => args.push(agent),
            crate::lombok::AgentDecision::NoJar => eprintln!(
                "[jawata-studio] workspace '{}' uses Lombok, but this engine ships no lombok.jar beside {}: \
                 it starts WITHOUT the Lombok agent, so Lombok-generated members (getters, LOGGER, \
                 constructors) will read as compile errors. Update the engine to one that ships the jar.",
                reference.workspace_name, reference.resolved_jar_path
            ),
            crate::lombok::AgentDecision::NotUsed => {}
        }

        // studio#28: the heap ceiling. Like every JVM option it MUST precede
        // -jar.
        //
        // Before this, residents carried no -Xmx and inherited the ergonomic
        // default of a quarter of physical RAM — 16 GB each on the 62 GB dev
        // machine, with two long-running residents measured at ~8 GB RSS. The
        // bound is not a guess about a leak: forcing a full GC on those same
        // residents left 0.30 GB and 0.53 GB live, so what they were holding
        // was uncollected garbage that no one had ever asked them to return.
        // An unbounded heap simply never has to.
        args.push(format!("-Xmx{}m", reference.max_heap_mb));

        // studio#29: the debug agent, when this workspace asked for one. Like
        // every JVM option it MUST precede -jar.
        //
        // Measured 2026-08-21: `debug(action=discover)` listed all three
        // residents `debuggable: false`, so the product's own debug and profile
        // seats could not examine the fleet the studio itself launched — the
        // #28 heap measurement had to fall back to `jcmd`. An agent cannot be
        // added to a running JVM, so the only place this can be decided is here.
        //
        // THE HOST IS WRITTEN OUT, and that is the security decision rather than
        // a formatting one. An open JDWP port executes arbitrary code in the
        // resident's JVM. A bare `address=<port>` binds every interface on a
        // JDK 8 agent and loopback only from JDK 9 — so leaving it off would
        // make the blast radius depend on which JVM happened to launch it.
        // `suspend=n` for the obvious reason: a resident that halts before main
        // never comes up.
        if let Some(port) = reference.debug_port {
            args.push(format!(
                "-agentlib:jdwp=transport=dt_socket,server=y,suspend=n,address=127.0.0.1:{port}"
            ));
        }

        // Sprint 21a (item F): knowledge-store + memory-crawl configuration as system
        // properties — like -javaagent these MUST precede -jar.
        args.extend(reference.jvm_properties.iter().cloned());

        // studio 4.3.1: consent to upgrade the SHARED experience store, given only when this
        // resident starts with no other workspace running in this studio.
        //
        // jawata-mcp 4.2.0 (mcp#48) stopped a resident from upgrading the user-shared store as
        // a side effect of starting, because a resident still running an older engine refuses
        // the store afterwards. It asks the operator for two things: stop the other residents,
        // then launch with this property. Studio never sent it, so the first release to change
        // the store format (4.3.0, v15 -> v22) put every existing user's fleet on an empty
        // in-memory store — the data untouched on disk, and unreachable.
        //
        // Studio is the one party that can see the first condition, so it gives the consent
        // exactly when that holds: no OTHER workspace has a resident in the table. Giving it to
        // ONE resident rather than all of them has two consequences. The staggered start cannot
        // run two migrations of the same file at once. And the residents started after it need
        // no consent: the store is already current when their own background retry reopens it,
        // so they recover without a restart.
        //
        // An adopted orphan counts as running, deliberately — studio did not start it and
        // cannot vouch for its engine. What studio cannot see at all is a jawata process it does
        // not manage, such as a hand-launched dev build; the engine's own message names the same
        // residual.
        //
        // The name is the ENGINE's (`SchemaMigrations.ALLOW_UPGRADE` in jawata-mcp). No compiler
        // connects the two repositories, so a rename there would fail silently here; the tests
        // spell it out literally for that reason. It is harmless to an isolated store, which
        // migrates regardless, and to an older engine, which ignores a property it does not read.
        if self.no_other_workspace_running(&reference.workspace_name) {
            args.push(format!("-D{}=true", Self::ALLOW_SCHEMA_UPGRADE_PROPERTY));
        }

        args.extend([
            "-jar".into(),
            reference.resolved_jar_path.clone(),
            "-data".into(),
            reference.workspace_dir.clone(),
            "-port".into(),
            reference.resident_port.to_string(),
        ]);

        // studio#14: the credential leaves argv. `/proc/<pid>/cmdline` is
        // world-readable on Linux and `ps aux` shows the same on macOS — on
        // 2026-08-17 a foreign agent read both residents' tokens that way and
        // began calling the endpoints. The token now travels in a 0600 file
        // that only this user can read.
        //
        // The old flag survives for an older engine, which would otherwise
        // generate its own token and 401 every deployed client.
        let token_file = if Self::engine_reads_token_file(reference.engine_version.as_deref()) {
            // Only write the file an engine will actually read — a credential
            // at rest that nothing consumes is exposure without a purpose.
            write_resident_token_file(&reference.workspace_dir, &reference.resident_token)
        } else {
            None
        };
        match token_file {
            Some(token_file) => {
                args.push("-token-file".into());
                args.push(token_file);
            }
            None => {
                args.push("-token".into());
                args.push(reference.resident_token.clone());
            }
        }

        // 28h S15: the seat-files folder reaches the engine through its environment, so the seat
        // schedules the engine now runs (`ScheduledHires`) are on in the product.
        let seats: Vec<(String, String)> = reference
            .seats_dir
            .iter()
            .flat_map(|dir| {
                let skills = crate::conductor::typed_skills_dir(std::path::Path::new(dir));
                [
                    (SEATS_DIR_ENV.to_string(), dir.clone()),
                    (SKILLS_DIR_ENV.to_string(), skills.to_string_lossy().into_owned()),
                ]
            })
            .collect();
        // 28h S15: and the brains the engine's own agent starts, from what this machine has installed.
        let mut env = crate::agent_brain_settings::applied_to(seats, &reference.agent_brain);
        // His word 2026-11-20: and where the editor windows' folders are kept, read live (a list fixed here would outlive a closed folder).
        env.push(editor_folders_environment(&reference.workspace_dir));
        // F2: the door's program and routes file, when the studio has laid them down; nothing when it has not
        if let Some((program, routes)) = self.door.lock().unwrap().clone() {
            env.push((DOOR_PROGRAM_ENV.to_string(), program));
            env.push((DOOR_ROUTES_ENV.to_string(), routes));
        }

        CommandSpec {
            command: "java".into(),
            args,
            env,
            log_path,
        }
    }

    /// studio 4.3.1: the engine's name for the operator's consent to upgrade the shared
    /// experience store (jawata-mcp `SchemaMigrations.ALLOW_UPGRADE`). The launch line in
    /// [`Self::command_spec_for`] says when it is given and why.
    pub(crate) const ALLOW_SCHEMA_UPGRADE_PROPERTY: &str = "jawata.experience.allowSchemaUpgrade";

    /// Does any workspace OTHER than `workspace_name` have a resident in this studio's table?
    ///
    /// Answered from the table alone, so an adopted orphan and a crashed-but-unreaped resident
    /// both count as running. That is the conservative direction: either may be an older engine,
    /// and the cost of a wrong "no" is only a resident that waits for the store to be upgraded
    /// by someone else, where a wrong "yes" strands a running one.
    fn no_other_workspace_running(&self, workspace_name: &str) -> bool {
        self.handles
            .lock()
            .expect("runtime mutex poisoned")
            .keys()
            .all(|name| name == workspace_name)
    }

    /// If the workspace's process is already running, register the
    /// project as a member and return the workspace's PID as this
    /// project's status. Returns None if no process exists for the
    /// workspace yet (caller should spawn).
    /// studio #1: recover ownership of a resident that outlived this Studio.
    /// When we hold no handle for the workspace but a healthy jawata answers on
    /// its port with the workspace's own token, ADOPT it — record it as a
    /// running (adopted) handle so we neither spawn a doomed second copy nor
    /// render `Running 0`/`Failed` while it serves invisibly, and a later stop
    /// can act on it. Returns the Running status on adoption, else `None`.
    fn try_adopt(
        &self,
        reference: &RuntimeReference,
    ) -> Result<Option<RuntimeStatusRecord>, String> {
        if self
            .handles
            .lock()
            .expect("runtime mutex poisoned")
            .contains_key(&reference.workspace_name)
        {
            return Ok(None); // already managed — nothing to adopt
        }
        if !resident_answers(reference.resident_port, &reference.resident_token) {
            return Ok(None); // nothing (of ours) is listening
        }

        // It answers. Discover its PID so we can later stop it.
        let Some(pid) = pid_listening_on(reference.resident_port) else {
            // Answers but the PID is not discoverable (no ss/lsof): state the
            // truth without a handle — a stop honestly cannot act on what it
            // cannot find, and the render is "not managed", never "Failed".
            let status = self.adopted_status(
                reference,
                None,
                "Running, not managed by this Studio instance (PID not discoverable).",
            );
            self.persist_snapshot(status.clone())?;
            return Ok(Some(status));
        };

        // N1: an adopted handle must carry the FULL member set of the workspace,
        // not just the project that happened to adopt it. Otherwise stopping one
        // project of a multi-project workspace would find members={that project},
        // go empty, and kill the shared resident the OTHER projects still use.
        // Reconstruct membership from the persisted snapshots of projects that
        // share this workspace_name — but only the LIVE ones (Running/Starting).
        // N3: a project stopped via stop_runtime is marked Stopped WITHOUT being
        // removed from the snapshots, so an all-phases filter would count a
        // stopped sibling as a member and leave the resident running after the
        // last live member is stopped. Filtering to live intent matches exactly
        // the set start_runtime would have accumulated warm (which drops a
        // project on stop).
        let mut members: HashSet<String> = {
            let snapshots = self
                .snapshots
                .lock()
                .expect("runtime snapshot mutex poisoned");
            snapshots
                .values()
                .filter(|s| {
                    s.workspace_name == reference.workspace_name
                        && s.phase.is_live()
                })
                .map(|s| s.project_id.clone())
                .collect()
        };
        members.insert(reference.project_id.clone());
        {
            let mut handles = self.handles.lock().expect("runtime mutex poisoned");
            // Re-check under the final lock: a concurrent start may have spawned
            // and inserted an Owned handle in the probe window. If so, keep it —
            // do not overwrite an Owned process with an Adopted record and lose
            // the Child (F5).
            if handles.contains_key(&reference.workspace_name) {
                drop(handles);
                return self.try_join_running_workspace(reference);
            }
            handles.insert(
                reference.workspace_name.clone(),
                ManagedRuntime {
                    process: RuntimeProcess::Adopted {
                        pid,
                        port: reference.resident_port,
                        token: reference.resident_token.clone(),
                    },
                    started_at: Instant::now(),
                    log_path: self.default_log_path(&reference.workspace_name),
                    members,
                    workspace_dir: reference.workspace_dir.clone(),
                    runtime_label: reference.runtime_label.clone(),
                    resolved_jar_path: reference.resolved_jar_path.clone(),
                    resident_port: reference.resident_port,
                    resident_token: reference.resident_token.clone(),
                    // It answered a health_check, so it is READY by definition.
                    ready: Arc::new(AtomicBool::new(true)),
                },
            );
        }
        // mcp#27: outside the block above, because publishing takes the same
        // lock and Rust's mutex is not reentrant — inside it this deadlocks.
        self.publish_sibling_registry();
        let status = self.adopted_status(
            reference,
            Some(pid),
            "Running (adopted — recovered after a Studio restart).",
        );
        self.persist_snapshot(status.clone())?;
        // It answered with the workspace's token, so it is reachable: announce it exactly as
        // a spawned resident's READY line is announced.
        if let Some(listener) = self.ready_listener() {
            listener(ResidentUp::of(reference));
        }
        Ok(Some(status))
    }

    fn adopted_status(
        &self,
        reference: &RuntimeReference,
        pid: Option<u32>,
        detail: &str,
    ) -> RuntimeStatusRecord {
        RuntimeStatusRecord {
            project_id: reference.project_id.clone(),
            phase: RuntimePhase::Running,
            workspace_name: reference.workspace_name.clone(),
            transport: "http".into(),
            pid,
            workspace_dir: reference.workspace_dir.clone(),
            log_path: self.default_log_path(&reference.workspace_name),
            runtime_label: reference.runtime_label.clone(),
            resolved_jar_path: reference.resolved_jar_path.clone(),
            service_mode: "manager-process".into(),
            detail: detail.into(),
            exit_code: None,
            wait: None,
        }
    }

    fn try_join_running_workspace(
        &self,
        reference: &RuntimeReference,
    ) -> Result<Option<RuntimeStatusRecord>, String> {
        let mut handles = self.handles.lock().expect("runtime mutex poisoned");
        let Some(handle) = handles.get_mut(&reference.workspace_name) else {
            return Ok(None);
        };

        // Check if the process is still alive.
        if let Liveness::Dead { code } = handle.process.liveness()? {
            // Sprint 14 (v0.14.0, bugs.md #2): the process died without the
            // manager initiating the stop. All stop paths (stop_runtime /
            // stop_workspace_runtime / remove_project_runtime) hold the
            // handles mutex while they `handles.remove()` + kill + reap,
            // so by the time anyone re-locks the map a manager-initiated
            // stop is visible as handle-not-present. Reaching this branch
            // with the handle still in the map therefore IS the external-
            // death case (kill -9, crash, OOM) — persist Failed with the
            // captured exit code. Pre-v0.14.0 wrote Stopped here; the tray
            // glyph stayed gray on external kill instead of going red ✗.
            let exit_code = code;
            let detail = unexpected_exit_detail(code, true);
            handles.remove(&reference.workspace_name);
            drop(handles);

            let failed = RuntimeStatusRecord {
                project_id: reference.project_id.clone(),
                phase: RuntimePhase::Failed,
                workspace_name: reference.workspace_name.clone(),
                transport: "http".into(),
                pid: None,
                workspace_dir: reference.workspace_dir.clone(),
                log_path: self.default_log_path(&reference.workspace_name),
                runtime_label: reference.runtime_label.clone(),
                resolved_jar_path: reference.resolved_jar_path.clone(),
                service_mode: "manager-process".into(),
                detail,
                exit_code,
                wait: None,
            };
            self.persist_snapshot(failed)?;
            return Ok(None);
        }

        handle.members.insert(reference.project_id.clone());
        // Sprint 15 Stage 10: prefer the READY-line signal when present.
        // The 2s-elapsed fallback remains for back-compat with stub test
        // commands (`sleep`, etc.) that don't print READY; in production
        // fork v1.8.5 emits READY within ~5-10s of spawn, so the signal
        // path is dominant in the real flow.
        let phase = if handle.ready.load(Ordering::Acquire) {
            RuntimePhase::Running
        } else if handle.started_at.elapsed() < Duration::from_secs(2) {
            RuntimePhase::Starting
        } else {
            RuntimePhase::Running
        };
        let status = RuntimeStatusRecord {
            project_id: reference.project_id.clone(),
            phase,
            workspace_name: reference.workspace_name.clone(),
            transport: "http".into(),
            pid: Some(handle.process.id()),
            workspace_dir: handle.workspace_dir.clone(),
            log_path: handle.log_path.clone(),
            runtime_label: handle.runtime_label.clone(),
            resolved_jar_path: handle.resolved_jar_path.clone(),
            service_mode: "manager-process".into(),
            detail: "Joined live workspace runtime; tools/list reflects current workspace.json."
                .into(),
            exit_code: None,
            wait: None,
        };
        drop(handles);
        self.persist_snapshot(status.clone())?;
        Ok(Some(status))
    }

    /// Same as try_join_running_workspace but does not add the project to
    /// the member set. Used by get_runtime_status, which mustn't have
    /// side effects on membership.
    fn try_join_running_workspace_readonly(
        &self,
        reference: &RuntimeReference,
    ) -> Result<Option<RuntimeStatusRecord>, String> {
        let mut handles = self.handles.lock().expect("runtime mutex poisoned");
        let Some(handle) = handles.get_mut(&reference.workspace_name) else {
            return Ok(None);
        };

        if let Liveness::Dead { code } = handle.process.liveness()? {
            // Sprint 14 (v0.14.0, bugs.md #2): same external-death case as
            // `try_join_running_workspace`. The readonly variant previously
            // just removed the handle and returned None, leaving a stale
            // Running snapshot visible to the next get_runtime_status. Now
            // persist a Failed snapshot here too so the dashboard / tray
            // reflect the death without waiting for an explicit start.
            let exit_code = code;
            let detail = unexpected_exit_detail(code, false);
            let failed = RuntimeStatusRecord {
                project_id: reference.project_id.clone(),
                phase: RuntimePhase::Failed,
                workspace_name: reference.workspace_name.clone(),
                transport: "http".into(),
                pid: None,
                workspace_dir: reference.workspace_dir.clone(),
                log_path: self.default_log_path(&reference.workspace_name),
                runtime_label: reference.runtime_label.clone(),
                resolved_jar_path: reference.resolved_jar_path.clone(),
                service_mode: "manager-process".into(),
                detail,
                exit_code,
                wait: None,
            };
            handles.remove(&reference.workspace_name);
            drop(handles);
            self.persist_snapshot(failed)?;
            return Ok(None);
        }

        // Sprint 15 Stage 10: same precedence as try_join_running_workspace —
        // ready-signal first, then the 2s legacy heuristic for stub-command
        // test paths. The 2s guess serves stub commands and is never read as "up":
        // the wait and the editor ask `engine_readiness`, which needs the ready flag.
        let phase = if handle.ready.load(Ordering::Acquire) {
            RuntimePhase::Running
        } else if handle.started_at.elapsed() < Duration::from_secs(2) {
            RuntimePhase::Starting
        } else {
            RuntimePhase::Running
        };
        let status = RuntimeStatusRecord {
            project_id: reference.project_id.clone(),
            phase,
            workspace_name: reference.workspace_name.clone(),
            transport: "http".into(),
            pid: Some(handle.process.id()),
            workspace_dir: handle.workspace_dir.clone(),
            log_path: handle.log_path.clone(),
            runtime_label: handle.runtime_label.clone(),
            resolved_jar_path: handle.resolved_jar_path.clone(),
            service_mode: "manager-process".into(),
            detail: "Live workspace runtime.".into(),
            exit_code: None,
            wait: None,
        };
        Ok(Some(status))
    }

    fn persist_snapshot(&self, mut status: RuntimeStatusRecord) -> Result<(), String> {
        // 2b_0, the architect's C2b finding 6: `Queued` is a reading for the screens, never stored state; this is the one place a status is
        // stored, so a queued one is stored as what it is underneath, stopped.
        if status.phase == RuntimePhase::Queued {
            status.phase = RuntimePhase::Stopped;
        }
        // R-A7: a wait is a reading of the moment; nothing stored carries one.
        status.wait = None;
        let snapshots = {
            let mut snapshots = self
                .snapshots
                .lock()
                .expect("runtime snapshot mutex poisoned");
            snapshots.insert(status.project_id.clone(), status);
            snapshots.clone()
        };

        write_runtime_state(&self.paths.runtime_state_file, &snapshots)
    }

    fn default_log_path(&self, workspace_name: &str) -> String {
        // Sprint 10 v0.10.4: log path keyed by workspace_name (one log per
        // workspace process), not per project_id.
        display_path(&self.paths.log_dir.join(format!("{workspace_name}.log")))
    }
}

/// Sprint 27 D1: does the `java` on PATH actually have `jdk.incubator.vector`?
///
/// Asked by RUNNING it, once per process, because the only reliable answer is
/// the JVM's own: a JVM given `--add-modules` for a module it lacks refuses to
/// start (exit 1, "Error occurred during initialization of boot layer"), so a
/// wrong guess here does not degrade the resident — it prevents it.
///
/// A probe that cannot run at all answers FALSE: launching without the flag
/// costs speed, launching with a flag the JVM rejects costs the resident.
fn vector_module_available() -> bool {
    static PROBE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PROBE.get_or_init(|| {
        std::process::Command::new("java")
            .args(["--add-modules", "jdk.incubator.vector", "-version"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    })
}

/// The file inside a workspace directory that holds the resident's token.
pub(crate) const RESIDENT_TOKEN_FILE: &str = "resident.token";

/// Write the resident's Bearer token into its workspace, readable only by this
/// user, and return the path for `-token-file` (studio#14).
///
/// Returns `None` when the file cannot be written: the caller then falls back
/// to `-token` on argv, which is the exposure this exists to remove but is
/// strictly better than a resident that cannot start. The failure is not
/// silent — it is the caller's fallback branch, and the argv form is visible in
/// `ps` for anyone who looks.
/// mcp#27 — the published file name. A CONTRACT with the resident, which reads
/// it by this name; Studio's own `projects.json` holds the same facts and is
/// deliberately not what the resident reads, because pointing a Java process at
/// a Rust application's private settings layout is a join that breaks silently
/// the first time Studio reorganises itself.
pub(crate) const SIBLING_REGISTRY_FILE: &str = "residents.json";

/// One row of the registry. `camelCase` on the wire because the reader spells
/// it that way — the names here are half of the contract, not a local style.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SiblingRow {
    pub workspace_name: String,
    pub port: u16,
    pub token: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct SiblingRegistryFile {
    residents: Vec<SiblingRow>,
}

/// Write `<registry_dir>/residents.json` atomically and owner-only.
///
/// Atomic because a resident may read it at any moment: a reader that catches a
/// half-written file sees a parse error, and the reading side treats an
/// unreadable registry as "no siblings" — so a torn write silently costs the
/// very answer this exists to give. Writing a temp file and renaming means a
/// reader sees either the old file or the new one, never a partial one.
///
/// Owner-only because every row carries a bearer token. The file is created
/// with its mode BEFORE the tokens go in, for the reason the sibling function
/// below gives: a write-then-chmod leaves a window in which anyone can read it.
pub(crate) fn write_sibling_registry(
    registry_dir: &Path,
    rows: &[SiblingRow],
) -> Result<(), String> {
    fs::create_dir_all(registry_dir)
        .map_err(|error| format!("could not create {}: {error}", registry_dir.display()))?;
    let body = serde_json::to_string_pretty(&SiblingRegistryFile {
        residents: rows.to_vec(),
    })
    .map_err(|error| format!("could not serialize the registry: {error}"))?;

    // Same directory as the target: a rename is only atomic within one
    // filesystem, and a temp dir may be on another.
    let temp = registry_dir.join(format!("{SIBLING_REGISTRY_FILE}.tmp"));
    let _ = fs::remove_file(&temp);
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temp)
        .map_err(|error| format!("could not open {}: {error}", temp.display()))?;
    file.write_all(body.as_bytes())
        .map_err(|error| format!("could not write {}: {error}", temp.display()))?;
    file.write_all(b"\n")
        .map_err(|error| format!("could not write {}: {error}", temp.display()))?;
    drop(file);

    fs::rename(&temp, registry_dir.join(SIBLING_REGISTRY_FILE)).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("could not publish the registry: {error}")
    })
}

fn write_resident_token_file(workspace_dir: &str, token: &str) -> Option<String> {
    let path = Path::new(workspace_dir).join(RESIDENT_TOKEN_FILE);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).ok()?;
    }
    // Create the file BEFORE the secret goes in, with owner-only permissions:
    // a write-then-chmod leaves a window in which anyone can read it.
    let _ = fs::remove_file(&path);
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&path).ok()?;
    file.write_all(token.as_bytes()).ok()?;
    file.write_all(b"\n").ok()?;
    #[cfg(not(unix))]
    {
        // Windows has no mode bits; the ACL a user's own AppData carries is the
        // boundary here. Recorded rather than pretended: this is a weaker
        // guarantee than 0600, and it is still strictly better than argv,
        // which every process on the machine can read.
        let _ = &file;
    }
    Some(path.to_string_lossy().to_string())
}

/// Strip a Bearer token out of one captured stdout line (studio#14).
///
/// The workspace log file outlives the process, so a token teed into it is a
/// credential at rest. An engine new enough to read a token file prints
/// `token-file=<path>` and this leaves the line untouched; an older one prints
/// the secret and this is where that copy stops.
fn redact_token(line: &str) -> String {
    match line.find("token=") {
        None => line.to_string(),
        Some(at) => {
            let value_start = at + "token=".len();
            let rest = &line[value_start..];
            let value_end = rest
                .find(char::is_whitespace)
                .map(|i| value_start + i)
                .unwrap_or(line.len());
            format!("{}<redacted>{}", &line[..value_start], &line[value_end..])
        }
    }
}

fn read_runtime_state(path: &Path) -> Result<HashMap<String, RuntimeStatusRecord>, String> {
    if !path.exists() {
        return Ok(HashMap::new());
    }

    let contents = fs::read_to_string(path)
        .map_err(|error| format!("failed to read runtime state {}: {error}", path.display()))?;
    serde_json::from_str(&contents)
        .map_err(|error| format!("failed to parse runtime state {}: {error}", path.display()))
}

fn write_runtime_state(
    path: &Path,
    snapshots: &HashMap<String, RuntimeStatusRecord>,
) -> Result<(), String> {
    let json = serde_json::to_string_pretty(snapshots).map_err(|error| {
        format!(
            "failed to serialize runtime state {}: {error}",
            path.display()
        )
    })?;
    fs::write(path, format!("{json}\n"))
        .map_err(|error| format!("failed to write runtime state {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stub runner for the signal tests: it records each program and its arguments, and answers with an exit code
    /// given by the test. It never starts a process.
    #[cfg(unix)]
    fn a_signal_runner_exiting_with(code: i32) -> impl Fn(&str, &[String]) -> std::io::Result<std::process::ExitStatus> {
        move |_program: &str, _args: &[String]| {
            Ok(std::os::unix::process::ExitStatusExt::from_raw(code << 8))
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_kill_refuses_numbers_outside_the_range() {
        for pid in [0u32, 4_294_967_295, 2_147_483_648, pid_limit() + 1] {
            let calls = std::cell::RefCell::new(Vec::<(String, Vec<String>)>::new());
            let runner = |program: &str, args: &[String]| {
                calls.borrow_mut().push((program.to_string(), args.to_vec()));
                a_signal_runner_exiting_with(0)(program, args)
            };
            let result = kill_pid_via(pid, &runner);
            assert!(result.is_err(), "kill of pid {pid} was not refused");
            assert!(result.unwrap_err().contains(&pid.to_string()), "the refusal does not name pid {pid}");
            assert_eq!(calls.borrow().len(), 0, "the stub runner was called for pid {pid}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_alive_refuses_numbers_outside_the_range() {
        for pid in [0u32, 4_294_967_295, 2_147_483_648, pid_limit() + 1] {
            let calls = std::cell::RefCell::new(Vec::<(String, Vec<String>)>::new());
            let runner = |program: &str, args: &[String]| {
                calls.borrow_mut().push((program.to_string(), args.to_vec()));
                a_signal_runner_exiting_with(0)(program, args)
            };
            assert!(!process_alive_via(pid, &runner), "pid {pid} was taken for alive");
            assert_eq!(calls.borrow().len(), 0, "the stub runner was called for pid {pid}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_kill_sends_kill_9_for_an_in_range_number() {
        for pid in [4242u32, pid_limit()] {
            let calls = std::cell::RefCell::new(Vec::<(String, Vec<String>)>::new());
            let runner = |program: &str, args: &[String]| {
                calls.borrow_mut().push((program.to_string(), args.to_vec()));
                a_signal_runner_exiting_with(0)(program, args)
            };
            assert!(kill_pid_via(pid, &runner).is_ok(), "kill of in-range pid {pid} was refused");
            assert_eq!(
                *calls.borrow(),
                vec![("kill".to_string(), vec!["-9".to_string(), pid.to_string()])],
                "the stub did not get exactly kill -9 {pid}"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_alive_asks_kill_0_once_per_in_range_number() {
        for pid in [4242u32, pid_limit()] {
            let calls = std::cell::RefCell::new(Vec::<(String, Vec<String>)>::new());
            let runner_ok = |program: &str, args: &[String]| {
                calls.borrow_mut().push((program.to_string(), args.to_vec()));
                a_signal_runner_exiting_with(0)(program, args)
            };
            assert!(process_alive_via(pid, &runner_ok), "exit code 0 was not taken for alive (pid {pid})");
            assert_eq!(
                *calls.borrow(),
                vec![("kill".to_string(), vec!["-0".to_string(), pid.to_string()])],
                "the stub did not get exactly kill -0 {pid} once"
            );

            calls.borrow_mut().clear();
            let runner_gone = |program: &str, args: &[String]| {
                calls.borrow_mut().push((program.to_string(), args.to_vec()));
                a_signal_runner_exiting_with(1)(program, args)
            };
            assert!(!process_alive_via(pid, &runner_gone), "exit code 1 was taken for alive (pid {pid})");
            assert_eq!(calls.borrow().len(), 1, "the stub was not called once for pid {pid}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_signal_pid_limit_is_the_linux_pid_max() {
        let text = std::fs::read_to_string("/proc/sys/kernel/pid_max").expect("pid_max is readable on Linux");
        let pid_max: u32 = text.trim().parse().expect("pid_max is a number");
        assert_eq!(pid_limit(), pid_max, "pid_limit is not the pid_max of this kernel");
        assert!(pid_limit() >= 32768, "pid_limit is below 32768");
    }
    use crate::config::AppPaths;
    use std::path::PathBuf;

    // ---- S19-10b: "is this service live" is written once, in RuntimePhase::is_live ----

    fn record_in(phase: RuntimePhase) -> RuntimeStatusRecord {
        RuntimeStatusRecord {
            project_id: "p-1".into(),
            phase,
            workspace_name: "ws".into(),
            transport: "http".into(),
            pid: Some(4242),
            workspace_dir: "/w".into(),
            log_path: "/l".into(),
            runtime_label: "label".into(),
            resolved_jar_path: "/j".into(),
            service_mode: "manager-process".into(),
            detail: "d".into(),
            exit_code: Some(3),
            wait: None,
        }
    }

    /// 2b_0, the architect's C2b finding 6: `Queued` is what a screen reads while a fleet start holds a workspace, never a stored phase.
    /// Until now only a comment kept it out of the snapshots; the one place that stores a status now stores it as what it is, stopped.
    #[test]
    fn a_queued_status_is_never_stored_as_queued() {
        let manager = RuntimeManager::new(fake_paths());
        let _ = manager.persist_snapshot(record_in(RuntimePhase::Queued));
        let stored = manager.snapshots.lock().unwrap().get("p-1").map(|s| s.phase.clone());
        assert_eq!(Some(RuntimePhase::Stopped), stored, "a queued status was stored as it is: a later reader would take it for stored state");
    }

    /// R-A8: a row behind the active wait names its predecessor and carries no seconds.
    #[test]
    fn a_row_behind_the_active_wait_reads_waiting_for_its_predecessor_without_seconds() {
        let row = QueueWait { workspace: "second-ws".into(), waiting_for: "first-ws".into(), left_secs: None, limit_secs: 60 };
        assert_eq!(row.row_text(), "waiting for first-ws", "a row behind the active wait has no seconds");
    }

    /// R-A8: the active row reads its workspace and its seconds left.
    #[test]
    fn the_active_row_reads_waiting_for_with_the_seconds_left() {
        let row = QueueWait { workspace: "patterns".into(), waiting_for: "orb-strategy".into(), left_secs: Some(40), limit_secs: 60 };
        assert_eq!(row.row_text(), "waiting for orb-strategy, 40 s of 60", "the active row names its seconds left of the limit");
    }

    /// R-A7: the wait of a queued row is typed fields in its serialized status, not a text prefix.
    #[test]
    fn a_waiting_status_serializes_the_wait_as_typed_fields() {
        let stopped = record_in(RuntimePhase::Stopped);
        let wait = QueueWait {
            workspace: stopped.workspace_name.clone(),
            waiting_for: "orb-strategy".into(),
            left_secs: Some(40),
            limit_secs: 60,
        };
        let json = serde_json::to_value(stopped.read_with_the_queue_waits(&[wait])).unwrap();
        assert_eq!(json["phase"], "queued", "{json}");
        assert_eq!(json["waitingFor"], "orb-strategy", "{json}");
        assert_eq!(json["secondsLeft"], 40, "{json}");
        assert_eq!(json["waitLimitSecs"], 60, "{json}");
    }

    #[test]
    fn a_status_that_waits_for_nothing_serializes_null_wait_fields() {
        let json = serde_json::to_value(record_in(RuntimePhase::Stopped)).unwrap();
        assert!(json["waitingFor"].is_null(), "{json}");
        assert!(json["secondsLeft"].is_null(), "{json}");
        assert!(json["waitLimitSecs"].is_null(), "{json}");
    }

    #[test]
    fn a_status_stored_without_the_wait_fields_still_reads() {
        let mut value = serde_json::to_value(record_in(RuntimePhase::Stopped)).unwrap();
        let object = value.as_object_mut().unwrap();
        for key in ["waitingFor", "secondsLeft", "waitLimitSecs"] {
            object.remove(key);
        }
        let read: RuntimeStatusRecord = serde_json::from_value(value).expect("an older status reads");
        assert!(read.wait.is_none(), "an older status reads with no wait");
    }

    /// R-A7: a wait is a reading of the moment, so the snapshot the manager stores never holds one.
    #[test]
    fn a_queued_status_is_never_stored_with_its_wait() {
        let manager = RuntimeManager::new(fake_paths());
        let mut queued = record_in(RuntimePhase::Queued);
        queued.wait = Some(StatusWait {
            waiting_for: "orb-strategy".into(),
            seconds_left: Some(40),
            limit_secs: 60,
        });
        let _ = manager.persist_snapshot(queued);
        let stored = manager.snapshots.lock().unwrap().get("p-1").map(|s| (s.phase.clone(), s.wait.is_none()));
        assert_eq!(Some((RuntimePhase::Stopped, true)), stored, "a stored snapshot holds a wait");
    }

    #[test]
    fn only_a_running_or_a_starting_service_is_live() {
        assert!(RuntimePhase::Running.is_live());
        assert!(RuntimePhase::Starting.is_live());
        assert!(!RuntimePhase::Stopped.is_live());
        assert!(!RuntimePhase::Failed.is_live());
    }

    #[test]
    fn the_record_the_screens_read_carries_live_beside_phase() {
        for (phase, name, live) in [
            (RuntimePhase::Running, "running", true),
            (RuntimePhase::Starting, "starting", true),
            (RuntimePhase::Stopped, "stopped", false),
            (RuntimePhase::Failed, "failed", false),
        ] {
            let json = serde_json::to_value(record_in(phase)).unwrap();
            assert_eq!(json["phase"], name);
            assert_eq!(json["live"], live, "a {name} service: {json}");
        }
    }

    #[test]
    fn serializing_the_record_loses_no_field() {
        // The record is written out by hand so that it can carry `live`. A field added to the struct and forgotten there would
        // vanish from every screen without a compile error; every field here has a value of its own, so one that goes missing
        // fails to read back, or reads back different.
        let sent = serde_json::to_value(record_in(RuntimePhase::Starting)).unwrap();
        let back: RuntimeStatusRecord = serde_json::from_value(sent.clone()).expect("the serialized record reads back");
        assert_eq!(serde_json::to_value(&back).unwrap(), sent);
        assert_eq!(back.project_id, "p-1");
        assert_eq!(back.pid, Some(4242));
        assert_eq!(back.workspace_dir, "/w");
        assert_eq!(back.log_path, "/l");
        assert_eq!(back.runtime_label, "label");
        assert_eq!(back.resolved_jar_path, "/j");
        assert_eq!(back.service_mode, "manager-process");
        assert_eq!(back.detail, "d");
        assert_eq!(back.exit_code, Some(3));
    }

    #[test]
    fn the_rule_is_not_written_a_second_time_in_the_backend() {
        // The two phases named side by side are the rule. It lives in `is_live`; the one other place that names them together
        // adds Failed (a service the manager expects to find up, which is a different question). The needles are built from
        // pieces so that this test does not contain the thing it looks for.
        let running = "RuntimePhase::Running";
        let starting = "RuntimePhase::Starting";
        let pair = format!("{running} | {starting}");
        let reversed = format!("{starting} | {running}");
        let separate = format!("Some({running}) | Some({starting})");
        let in_is_live = format!("matches!(self, {pair})");
        let with_failed = format!("{pair} | RuntimePhase::Failed");
        for (file, text) in [
            ("runtime_manager.rs", include_str!("runtime_manager.rs")),
            ("manager_service.rs", include_str!("manager_service.rs")),
            ("lib.rs", include_str!("lib.rs")),
        ] {
            let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let rest = flat.replace(&in_is_live, "").replace(&with_failed, "");
            for needle in [&pair, &reversed, &separate] {
                assert!(!rest.contains(needle.as_str()), "{file} writes the live rule again ({needle}); ask RuntimePhase::is_live");
            }
        }
    }

    // ---- Sprint 27a Stage 10 (studio #1): adopt/kill primitives ----

    #[test]
    fn parse_ss_pid_extracts_the_pid_field() {
        let line = "LISTEN 0 4096 127.0.0.1:8890 0.0.0.0:* \
                    users:((\"java\",pid=12345,fd=7))";
        assert_eq!(parse_ss_pid(line), Some(12345));
        assert_eq!(parse_ss_pid("LISTEN 0 4096 127.0.0.1:8890 0.0.0.0:*"), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_live_processs_identity_is_the_same_on_two_readings_and_says_nothing_of_the_wall_clock() {
        // Sign-off audit 2026-11-20: the identity of a process must not move while the process runs, as a start time computed from the wall
        // clock did when the clock was stepped; on Linux it is the boot's id and the start count, read twice from the running process.
        let me = std::process::id();
        let first = process_identity(me);
        let second = process_identity(me);
        assert_eq!(first, second, "the identity of one running process changed between two readings");
        if cfg!(target_os = "linux") {
            let identity = first.clone().expect("Linux gives a process identity");
            let boot = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
            assert!(identity.starts_with(boot.trim()), "the identity does not carry the boot's id: {identity}");
            assert!(window_process_lives(me, Some(&identity)), "a live process was not taken for itself");
            assert!(!window_process_lives(me, Some("another-boot:1")), "a process of another boot was taken for this one");
        }
        if cfg!(target_os = "macos") {
            // scoped audit 2026-11-20: macOS keeps its start time, so a number another process holds after a reboot is not taken for the window
            let identity = first.clone().expect("macOS gives a process identity from its start time");
            assert!(identity.starts_with("started:"), "the identity is not the process's start time: {identity}");
            assert!(!window_process_lives(me, Some("started:1")), "a process that started at another time was taken for this one");
        }
    }

    #[test]
    fn process_alive_then_kill_pid_reaps_it() {
        // A real short-lived child so the liveness+kill path is exercised end
        // to end (the mechanism honest-stop uses on an adopted orphan).
        let mut child = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("spawn sleep");
        let pid = child.id();
        assert!(process_alive(pid), "the just-spawned process is alive");

        kill_pid(pid).expect("kill_pid succeeds on a live process");
        let _ = child.wait();
        // Give the OS a moment to reap, then confirm it is gone.
        std::thread::sleep(Duration::from_millis(200));
        assert!(!process_alive(pid), "after kill_pid the process is gone");
    }

    #[test]
    fn resident_answers_is_false_when_nothing_listens() {
        // Port 1 needs privilege to bind and nothing of ours listens there, so
        // the probe must fail closed (never adopt a phantom). Bounded by the
        // 500ms client timeout.
        assert!(!resident_answers(1, "any-token"));
    }

    fn fake_paths() -> AppPaths {
        AppPaths {
            config_dir: PathBuf::from("/tmp/jawata-studio/config"),
            state_dir: PathBuf::from("/tmp/jawata-studio/state"),
            cache_dir: PathBuf::from("/tmp/jawata-studio/cache"),
            projects_file: PathBuf::from("/tmp/jawata-studio/config/projects.json"),
            settings_file: PathBuf::from("/tmp/jawata-studio/config/settings.json"),
            runtime_state_file: PathBuf::from("/tmp/jawata-studio/state/runtime-state.json"),
            default_data_root: PathBuf::from("/tmp/jawata-studio/cache"),
            log_dir: PathBuf::from("/tmp/jawata-studio/state/logs"),
        }
    }

    fn fake_launch_request() -> RuntimeLaunchRequest {
        RuntimeLaunchRequest {
            project_path: "/projects/example-service".into(),
            reference: RuntimeReference {
                project_id: "example-service-1".into(),
                workspace_name: "test-ws".into(),
                workspace_dir: "/cache/jawata/test-ws".into(),
                runtime_label: "Managed JAWATA 1.4.0".into(),
                resolved_jar_path: "/tools/jawata/jawata.jar".into(),
                jvm_properties: vec!["-Djawata.experience.store=shared".into()],
                // An explicit, non-default number so a test asserting the bound
                // cannot pass by coincidence if the default were substituted.
                max_heap_mb: 3072,
                debug_port: None,
                resident_port: 8800,
                resident_token: "test-token".into(),
                // Deliberately an OLD engine: this request drives the
                // argv-token path, which stays supported (studio#14).
                engine_version: Some("1.4.0".into()),
                seats_dir: None,
                agent_brain: Default::default(),
            },
        }
    }

    /// A launch request whose engine reads the token from a file, in a real
    /// temp workspace so the file can actually be written (studio#14).
    fn token_file_launch_request(workspace_dir: &Path) -> RuntimeLaunchRequest {
        let mut request = fake_launch_request();
        request.reference.workspace_dir = workspace_dir.to_string_lossy().to_string();
        request.reference.engine_version = Some(RuntimeManager::MIN_TOKEN_FILE_ENGINE.to_string());
        request
    }

    /// Sprint 28k Stage 9 (D1): the BUILT engine, started by studio's own start path, not by a script.
    ///
    /// Studio builds the command line (`command_spec_for`), writes the token file, spawns the process and watches for the start
    /// line; this drives exactly that against `build/dist/target/dist/jawata.jar` of jawata-mcp, then asks the endpoint over MCP what
    /// it publishes. It needs the built jar, so it is ignored by default:
    /// `JAWATA_DIST_JAR=<jawata-mcp>/build/dist/target/dist/jawata.jar JAWATA_DIST_TOOLS=44 cargo test -- --ignored studio_starts_the_built_dist`
    #[test]
    #[ignore = "needs the built dist: set JAWATA_DIST_JAR to its jawata.jar"]
    fn studio_starts_the_built_dist_and_it_publishes_its_tools() {
        let jar = std::env::var("JAWATA_DIST_JAR").expect("JAWATA_DIST_JAR names the built jawata.jar");
        let expected: usize = std::env::var("JAWATA_DIST_TOOLS")
            .ok()
            .and_then(|n| n.parse().ok())
            .unwrap_or(44);
        let dir = unique_tempdir("dist-start");
        let workspace = dir.join("ws");
        fs::create_dir_all(&workspace).unwrap();
        fs::write(
            workspace.join("workspace.json"),
            r#"{"version":1,"name":"dist-start","projects":[]}"#,
        )
        .unwrap();
        let paths = AppPaths {
            config_dir: dir.join("config"),
            state_dir: dir.join("state"),
            cache_dir: dir.join("cache"),
            projects_file: dir.join("config/projects.json"),
            settings_file: dir.join("config/settings.json"),
            runtime_state_file: dir.join("state/runtime-state.json"),
            default_data_root: dir.join("cache"),
            log_dir: dir.join("state/logs"),
        };
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let mut request = token_file_launch_request(&workspace);
        request.reference.workspace_name = "dist-start".into();
        request.reference.resolved_jar_path = jar;
        request.reference.resident_port = port;
        request.reference.resident_token = "dist-start-token".into();
        request.reference.jvm_properties = vec![
            format!("-Djawata.experience.shared.dir={}", dir.join("store").display()),
            "-Djawata.embed.disabled=true".into(),
        ];
        request.reference.engine_version = Some("99.0.0".into());
        let manager = RuntimeManager::new(paths);

        manager.start_runtime(&request).expect("studio starts the built dist");
        let mut up = false;
        for _ in 0..120 {
            if resident_answers(port, "dist-start-token") {
                up = true;
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        let names: Vec<String> = if up {
            let body = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} });
            let listed: serde_json::Value = reqwest::blocking::Client::new()
                .post(format!("http://127.0.0.1:{port}/mcp"))
                .header("Authorization", "Bearer dist-start-token")
                .json(&body)
                .send()
                .expect("the endpoint answers tools/list")
                .json()
                .expect("tools/list is JSON");
            listed["result"]["tools"]
                .as_array()
                .map(|tools| tools.iter().filter_map(|t| t["name"].as_str().map(String::from)).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let token_file_mode_ok = {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::metadata(workspace.join(RESIDENT_TOKEN_FILE))
                    .map(|m| m.permissions().mode() & 0o777 == 0o600)
                    .unwrap_or(false)
            }
            #[cfg(not(unix))]
            {
                true
            }
        };
        let _ = manager.stop_workspace_runtime("dist-start");

        assert!(up, "the dist never answered on port {port}");
        assert_eq!(names.len(), expected, "tools published: {names:?}");
        assert!(names.iter().any(|n| n == "health_check"));
        assert!(names.iter().any(|n| n == "search_symbols"));
        assert!(token_file_mode_ok, "the token file is owner-only");
    }

    /// 28h S15 (the carry from S12 slice 7): the engine's seat scheduler is switched on by the setting
    /// `jawata.agent.seatsDir`, and a studio that never writes it starts engines that schedule nothing. The
    /// reference names the folder of the deployed seat files, and the launch line puts it in the engine's
    /// environment under the name the engine maps (`JAWATA_AGENT_SEATS_DIR`, spelled out here on purpose:
    /// a rename on either side would otherwise fail silently).
    #[test]
    fn an_engine_is_started_with_the_folder_of_the_deployed_seat_files() {
        let manager = RuntimeManager::new(fake_paths());
        let mut request = fake_launch_request();
        request.reference.seats_dir = Some("/cfg/jawata/seats".into());

        let spec = manager.command_spec_for(&request);

        assert_eq!(
            spec.env,
            vec![
                ("JAWATA_AGENT_SEATS_DIR".to_string(), "/cfg/jawata/seats".to_string()),
                ("JAWATA_AGENT_SKILLS_DIR".to_string(), "/cfg/jawata/skills".to_string()),
                ("JAWATA_EDITOR_FOLDERS_DIR".to_string(), "/cache/jawata/test-ws/editor-folders".to_string()),
            ],
            "the engine gets the seats folder and the skills folder beside it in its environment"
        );
        assert_eq!(SEATS_DIR_ENV, "JAWATA_AGENT_SEATS_DIR");

        // Control: a reference that names no folder adds no seats or skills folder to the environment.
        let spec = manager.command_spec_for(&fake_launch_request());
        assert!(spec.env.iter().all(|(k, _)| k != SEATS_DIR_ENV && k != SKILLS_DIR_ENV), "no folder named, nothing written: {:?}", spec.env);
    }

    /// His word 2026-11-20 (the workspace of VS Code is included) and the audit of the same day: the engine reads the editor windows'
    /// folders LIVE from one folder the studio names to it (`JAWATA_EDITOR_FOLDERS_DIR`), and is no longer given a list fixed at its start,
    /// which kept a folder a window had closed reachable until the engine restarted.
    #[test]
    fn an_engine_is_told_where_the_editor_windows_folders_are_kept_and_given_no_fixed_list() {
        let manager = RuntimeManager::new(fake_paths());
        let mut request = fake_launch_request();
        let root = TestDir::new("jawata-editor-folders");
        let dir = root.join("ws");
        std::fs::create_dir_all(&dir).unwrap();
        request.reference.workspace_dir = dir.to_string_lossy().into_owned();
        remember_editor_folders(&dir, "window-a", &["/work/studio".to_string()]).unwrap();

        let spec = manager.command_spec_for(&request);

        let named = spec.env.iter().find(|(k, _)| k == EDITOR_FOLDERS_DIR_ENV).map(|(_, v)| v.clone());
        assert_eq!(named, Some(dir.join(EDITOR_FOLDERS_DIR).to_string_lossy().into_owned()), "the engine is not told where the windows' folders are kept");
        assert_eq!(EDITOR_FOLDERS_DIR_ENV, "JAWATA_EDITOR_FOLDERS_DIR");
        assert!(spec.env.iter().all(|(k, _)| k != "JAWATA_WORKSPACE_FOLDERS"), "the engine was given a folder list fixed at its start: {:?}", spec.env);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Audit 2026-11-20: one list per editor window, so two windows on one workspace do not overwrite each other; a window that hands no
    /// folder (it closed, or holds none) has no list; a list is written once per folder; the one shared file of the earlier form goes.
    #[test]
    fn each_editor_window_keeps_a_list_of_its_own_and_a_window_that_holds_none_keeps_none() {
        let root = TestDir::new("jawata-editor-windows");
        let dir = root.join("javata-dev");
        let other = root.join("orb");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(dir.join("editor-folders.txt"), "/stale").unwrap();
        let list = |workspace: &std::path::Path, window: &str| std::fs::read_to_string(workspace.join(EDITOR_FOLDERS_DIR).join(format!("{window}.txt"))).ok();

        remember_editor_folders(&dir, "window-a", &["/work/studio".to_string(), "/work/chat".to_string(), "/work/studio".to_string(), " ".to_string()]).unwrap();
        remember_editor_folders(&dir, "window-b", &["/work/enterprise".to_string()]).unwrap();
        remember_editor_folders(&other, "window-c", &["/home/h/Projects".to_string()]).unwrap();

        assert_eq!(list(&dir, "window-a").as_deref(), Some("/work/studio\n/work/chat"), "a window's folders, once each, in order");
        assert_eq!(list(&dir, "window-b").as_deref(), Some("/work/enterprise"), "a second window overwrote the first, or was not kept");
        assert!(!dir.join("editor-folders.txt").exists(), "the shared list of the earlier form was left, and would be read as current");

        remember_editor_folders(&dir, "window-a", &[]).unwrap();
        assert_eq!(list(&dir, "window-a"), None, "a window that holds no folder still has a list");
        assert_eq!(list(&dir, "window-b").as_deref(), Some("/work/enterprise"), "CONTROL: another window's list went with it");

        forget_editor_window(&root, "window-c").unwrap();
        assert_eq!(list(&other, "window-c"), None, "a closed window's list is kept in a workspace it was not looked for in");
        assert_eq!(list(&dir, "window-b").as_deref(), Some("/work/enterprise"), "CONTROL: forgetting one window removed another");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Characterization: `forget_editor_window` removes both `<window>.txt` and `<window>.name` of the window it is given, and leaves both
    /// files of another window of the same workspace with their content.
    #[test]
    fn forgetting_an_editor_window_removes_its_list_and_its_name_file_and_keeps_another_windows_both() {
        let root = TestDir::new("jawata-editor-forget-both");
        let ws = root.join("wa");
        std::fs::create_dir_all(&ws).unwrap();
        let file = |name: &str| ws.join(EDITOR_FOLDERS_DIR).join(name);

        remember_editor_folders(&ws, "w-a", &["/work/a".to_string()]).unwrap();
        remember_editor_folders(&ws, "w-b", &["/work/b".to_string()]).unwrap();
        remember_editor_window_name(&ws, "w-a", "Name A").unwrap();
        remember_editor_window_name(&ws, "w-b", "Name B").unwrap();
        assert_eq!(std::fs::read_to_string(file("w-a.name")).ok().as_deref(), Some("Name A"), "CONTROL: the first name was not written");
        assert_eq!(std::fs::read_to_string(file("w-b.name")).ok().as_deref(), Some("Name B"), "CONTROL: the second name was not written");

        forget_editor_window(&root, "w-a").unwrap();

        assert!(!file("w-a.txt").exists(), "the forgotten window's list was left");
        assert!(!file("w-a.name").exists(), "the forgotten window's name file was left");
        assert_eq!(std::fs::read_to_string(file("w-b.txt")).ok().as_deref(), Some("/work/b"), "the other window's list went or changed");
        assert_eq!(std::fs::read_to_string(file("w-b.name")).ok().as_deref(), Some("Name B"), "the other window's name file went or changed");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Characterization of what THIS repository writes only: which files `remember_editor_folders` and `remember_editor_window_name` leave in
    /// the editor-folders folder. How the engine reads that folder is Java code in another repository and is not pinned here.
    #[test]
    fn a_window_name_file_beside_the_lists_is_never_a_list_file() {
        let root = TestDir::new("jawata-editor-name-not-list");
        let ws = root.join("wa");
        std::fs::create_dir_all(&ws).unwrap();
        let files = |extension: Option<&str>| -> Vec<String> {
            let mut found: Vec<String> = std::fs::read_dir(ws.join(EDITOR_FOLDERS_DIR))
                .map(|entries| entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
                .unwrap_or_default();
            found.retain(|name| extension.is_none_or(|x| name.ends_with(x)));
            found.sort();
            found
        };

        remember_editor_folders(&ws, "w-a", &["/work/a".to_string()]).unwrap();
        remember_editor_window_name(&ws, "w-a", "Name A").unwrap();
        // a window with no list: its name is not kept
        remember_editor_window_name(&ws, "w-none", "Name N").unwrap();

        assert_eq!(files(None), vec!["w-a.name".to_string(), "w-a.txt".to_string()], "the folder holds other files than the list and the name of the window with a list");
        assert_eq!(files(Some(".txt")), vec!["w-a.txt".to_string()], "a `.txt` file in the folder is not a list the studio wrote");

        // FLAGGED: intent unverified — emptying a window's list also removes its `.name` file here (remember_editor_folders first forgets the
        // window, which removes both files), so the name does not stay until the window is forgotten; a human must confirm that is meant.
        remember_editor_folders(&ws, "w-a", &[]).unwrap();
        assert!(files(Some(".txt")).is_empty(), "a window whose list was emptied keeps a `.txt` file");
        assert!(!ws.join(EDITOR_FOLDERS_DIR).join("w-a.name").exists(), "the name file stayed after the list was emptied");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Second audit 2026-11-20, finding 3: a window keeps its list in one workspace only, so a window whose folders moved to another
    /// workspace leaves none behind in the old one; another window's list there stays.
    #[test]
    fn a_window_whose_folders_move_to_another_workspace_keeps_no_list_in_the_old_one() {
        let root = TestDir::new("jawata-editor-move");
        let (old, new) = (root.join("wa"), root.join("wb"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let list = |workspace: &std::path::Path, window: &str| std::fs::read_to_string(workspace.join(EDITOR_FOLDERS_DIR).join(format!("{window}.txt"))).ok();

        remember_editor_folders(&old, "w", &["/a".to_string()]).unwrap();
        remember_editor_folders(&old, "other", &["/c".to_string()]).unwrap();
        remember_editor_folders(&new, "w", &["/b".to_string()]).unwrap();

        assert_eq!(list(&new, "w").as_deref(), Some("/b"), "CONTROL: the window's new folders were not written");
        assert_eq!(list(&old, "w"), None, "the window's list stayed in the workspace its folders left");
        assert_eq!(list(&old, "other").as_deref(), Some("/c"), "CONTROL: another window's list in the old workspace went too");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Second audit 2026-11-20, finding 2: a window that ended without saying so (a crash, a kill, a reboot) has its lists dropped in every
    /// workspace once its process is gone; an open window's lists stay, and so does the list of a window whose process was never kept.
    #[test]
    fn the_lists_of_a_window_whose_process_ended_are_dropped_and_an_open_one_is_kept() {
        let root = TestDir::new("jawata-editor-sweep");
        let (workspaces, windows) = (root.join("workspaces"), root.join("windows"));
        let (wa, wb) = (workspaces.join("wa"), workspaces.join("wb"));
        std::fs::create_dir_all(&wa).unwrap();
        std::fs::create_dir_all(&wb).unwrap();
        let list = |workspace: &std::path::Path, window: &str| std::fs::read_to_string(workspace.join(EDITOR_FOLDERS_DIR).join(format!("{window}.txt"))).ok();
        remember_editor_folders(&wa, "crashed", &["/secret".to_string()]).unwrap();
        remember_editor_folders(&wb, "open", &["/work".to_string()]).unwrap();
        remember_editor_folders(&wb, "older-extension", &["/kept".to_string()]).unwrap();
        note_editor_window_process(&windows, "crashed", 7, None).unwrap();
        note_editor_window_process(&windows, "open", 8, None).unwrap();

        let ended = sweep_ended_editor_windows(&windows, &workspaces, |pid, _: Option<&str>| pid == 8);

        assert_eq!(ended, vec!["crashed".to_string()]);
        assert_eq!(list(&wa, "crashed"), None, "the list of a window whose process ended is still read");
        assert!(!windows.join("crashed.pid").exists(), "the ended window's process is still kept");
        assert_eq!(list(&wb, "open").as_deref(), Some("/work"), "CONTROL: an open window's list was dropped");
        assert_eq!(list(&wb, "older-extension").as_deref(), Some("/kept"), "CONTROL: a window whose process was never kept was dropped");
        assert!(sweep_ended_editor_windows(&windows, &workspaces, |pid, _: Option<&str>| pid == 8).is_empty(), "a second sweep found the same window again");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Instruction 1 of 28i-C2-arch-6 (studio): a window's workspace file is kept, replaced, removed on None, and dropped with the window's ended process.
    #[test]
    fn a_window_workspace_file_is_kept_replaced_removed_and_dropped_with_an_ended_window() {
        let root = TestDir::new("jawata-editor-workspace-file");
        let (workspaces, windows) = (root.join("workspaces"), root.join("windows"));
        std::fs::create_dir_all(&workspaces).unwrap();

        note_editor_window_workspace_file(&windows, "w1", Some("/a.code-workspace")).unwrap();
        assert_eq!(editor_window_workspace_file(&windows, "w1").as_deref(), Some("/a.code-workspace"), "the kept file is read back");

        note_editor_window_workspace_file(&windows, "w1", Some("/b.code-workspace")).unwrap();
        assert_eq!(editor_window_workspace_file(&windows, "w1").as_deref(), Some("/b.code-workspace"), "a second file replaces the first");

        note_editor_window_workspace_file(&windows, "w1", None).unwrap();
        assert_eq!(editor_window_workspace_file(&windows, "w1"), None, "no file removes the kept one");

        note_editor_window_workspace_file(&windows, "w1", Some("/c.code-workspace")).unwrap();
        note_editor_window_process(&windows, "w1", 7, None).unwrap();
        let ended = sweep_ended_editor_windows(&windows, &workspaces, |_, _: Option<&str>| false);
        assert_eq!(ended, vec!["w1".to_string()], "the window's process ended");
        assert_eq!(editor_window_workspace_file(&windows, "w1"), None, "an ended window's workspace file is dropped");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Third audit 2026-11-20, finding C: after a reboot another process can be given an ended window's number; the identity kept with it
    /// tells them apart, so the window's lists are dropped, while an open window whose identity matches is kept.
    #[test]
    fn a_window_whose_process_number_was_given_to_another_process_is_dropped() {
        let root = TestDir::new("jawata-editor-reused");
        let (workspaces, windows) = (root.join("workspaces"), root.join("windows"));
        let wa = workspaces.join("wa");
        std::fs::create_dir_all(&wa).unwrap();
        let list = |window: &str| std::fs::read_to_string(wa.join(EDITOR_FOLDERS_DIR).join(format!("{window}.txt"))).ok();
        remember_editor_folders(&wa, "before-reboot", &["/secret".to_string()]).unwrap();
        remember_editor_folders(&wa, "open", &["/work".to_string()]).unwrap();
        note_editor_window_process(&windows, "before-reboot", 7, Some("boot-a:1000")).unwrap();
        note_editor_window_process(&windows, "open", 8, Some("boot-b:2000")).unwrap();
        // the system now says process 7 is another process (it was given the number in this boot) and process 8 is still the same one
        let now = |pid: u32| if pid == 7 { "boot-b:5000" } else { "boot-b:2000" };

        let ended = sweep_ended_editor_windows(&windows, &workspaces, |pid, noted| noted.is_none_or(|n| n == now(pid)));

        assert_eq!(ended, vec!["before-reboot".to_string()], "a window whose number another process now holds was taken for open");
        assert_eq!(list("before-reboot"), None);
        assert_eq!(list("open").as_deref(), Some("/work"), "CONTROL: an open window whose start time matches was dropped");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 28h S15: the brains the studio found installed reach the engine's environment under the names the
    /// engine maps, beside the seats folder; a changed program is a rewritten value, never a second one.
    #[test]
    fn an_engine_is_started_with_the_brains_this_machine_has_each_once() {
        let manager = RuntimeManager::new(fake_paths());
        let mut request = fake_launch_request();
        request.reference.seats_dir = Some("/cfg/jawata/seats".into());
        let (old_path, old_program, _old_dir) = fake_agent_path("old");
        request.reference.agent_brain = crate::agent_brain_settings::detect(Some(&old_path));

        let spec = manager.command_spec_for(&request);
        let names: Vec<&str> = spec.env.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            names,
            vec!["JAWATA_AGENT_SEATS_DIR", "JAWATA_AGENT_SKILLS_DIR", "JAWATA_AGENT_BRAIN", "JAWATA_AGENT_HIRE_BRAINS", "JAWATA_EDITOR_FOLDERS_DIR"]
        );
        let old_text = old_program.to_string_lossy().replace('\\', "\\\\");
        assert!(spec.env[2].1.contains(&old_text), "{} in {}", old_text, spec.env[2].1);

        // The program moved: the next start carries the new path, each name still once.
        let (new_path, new_program, _new_dir) = fake_agent_path("new");
        request.reference.agent_brain = crate::agent_brain_settings::detect(Some(&new_path));
        let spec = manager.command_spec_for(&request);
        assert_eq!(spec.env.len(), 5, "{:?}", spec.env);
        let new_text = new_program.to_string_lossy().replace('\\', "\\\\");
        assert!(spec.env[2].1.contains(&new_text) && !spec.env[2].1.contains(&old_text), "{}", spec.env[2].1);
        for program in [old_program, new_program] {
            let _ = std::fs::remove_dir_all(program.parent().unwrap());
        }
    }

    /// A `PATH` value whose one folder holds an executable `agent`, built in a real temp folder so the
    /// detector the studio uses finds it.
    /// The third value is the folder: it is removed when the test that holds it ends.
    fn fake_agent_path(label: &str) -> (std::ffi::OsString, PathBuf, TestDir) {
        let dir = unique_tempdir(&format!("agentpath-{label}"));
        let program = dir.join(if cfg!(windows) { "agent.exe" } else { "agent" });
        std::fs::write(&program, "#!/bin/sh\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        (std::env::join_paths([&*dir]).unwrap(), program, dir)
    }

    #[test]
    fn command_spec_uses_workspace_dir_and_no_env_var() {
        let manager = RuntimeManager::new(fake_paths());
        let launch_request = fake_launch_request();

        let spec = manager.command_spec_for(&launch_request);

        assert_eq!(spec.command, "java");

        // Sprint 27 D1: the Vector API flag is PROBED, so whether it is present
        // depends on the JVM this test runs under. Assert the rule rather than
        // one machine's answer: present exactly when the module is available,
        // and always as the leading pair (JVM options must precede -jar).
        let mut args = spec.args.clone();
        if vector_module_available() {
            assert_eq!(
                &args[0..2],
                &["--add-modules".to_string(), "jdk.incubator.vector".to_string()],
                "the module is available here, so the flag must lead the args"
            );
            args.drain(0..2);
        } else {
            assert!(
                !args.contains(&"jdk.incubator.vector".to_string()),
                "the module is NOT available here — passing the flag anyway would \
                 stop the JVM from starting at all"
            );
        }

        // Sprint 15 Stage 10: -port + -token added so the fork v1.8.5
        // HTTP listener binds where the URL-emitting MCP writer expects.
        // Sprint 21a (item F): knowledge-store system properties precede -jar.
        // studio#14: this reference names an OLD engine, so the token still
        // travels on argv — see the token-file tests below for the current path.
        // studio#28: the heap bound, also before -jar. This fixture names 3072
        // explicitly, so a regression that dropped the workspace's setting and
        // substituted the 2048 default would fail here rather than pass.
        // studio 4.3.1: the store-upgrade consent, also before -jar — this manager runs no
        // other resident, so it is given.
        assert_eq!(
            args,
            vec![
                "-Xmx3072m",
                "-Djawata.experience.store=shared",
                "-Djawata.experience.allowSchemaUpgrade=true",
                "-jar",
                "/tools/jawata/jawata.jar",
                "-data",
                "/cache/jawata/test-ws",
                "-port",
                "8800",
                "-token",
                "test-token"
            ]
        );
        // Sprint 10 v0.10.4: no JAVA_PROJECT_PATH — workspace.json drives
        // project loading inside jawata. The one entry is where the editor windows' folders are kept (his word 2026-11-20).
        assert_eq!(spec.env.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), vec![EDITOR_FOLDERS_DIR_ENV]);
        assert!(spec.log_path.ends_with("test-ws.log"));
    }

    #[test]
    fn door_an_engine_is_told_the_door_program_and_the_routes_file() {
        let manager = RuntimeManager::new(fake_paths());
        manager.set_door("/s/bin/jawata-forwarder".into(), "/s/routes.json".into());
        let spec = manager.command_spec_for(&fake_launch_request());
        let named = |key: &str| spec.env.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
        assert_eq!(named(DOOR_PROGRAM_ENV).as_deref(), Some("/s/bin/jawata-forwarder"));
        assert_eq!(named(DOOR_ROUTES_ENV).as_deref(), Some("/s/routes.json"));
        assert!(named(EDITOR_FOLDERS_DIR_ENV).is_some(), "beside the editor folders");
        assert_eq!(DOOR_PROGRAM_ENV, "JAWATA_DOOR_PROGRAM");
        assert_eq!(DOOR_ROUTES_ENV, "JAWATA_DOOR_ROUTES");
    }

    #[test]
    fn door_an_engine_without_a_door_is_told_nothing_of_it() {
        let manager = RuntimeManager::new(fake_paths());
        let spec = manager.command_spec_for(&fake_launch_request());
        assert_eq!(spec.env.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(), vec![EDITOR_FOLDERS_DIR_ENV]);
    }

    // ---- studio#28: no resident launches unbounded ----
    //
    // Measured 2026-08-21: with no -Xmx the JVM takes a quarter of physical RAM,
    // which on the 62 GB dev machine is a 16 GB ceiling per resident. Three
    // residents were entitled to 48 GB; two sat at ~8 GB RSS while holding only
    // 0.30 and 0.53 GB live after a forced GC. Unbounded heaps are never asked
    // to give anything back.

    #[test]
    fn a_workspace_with_no_setting_still_launches_bounded() {
        let manager = RuntimeManager::new(fake_paths());
        let mut launch_request = fake_launch_request();
        launch_request.reference.max_heap_mb = crate::resident::DEFAULT_MAX_HEAP_MB;

        let spec = manager.command_spec_for(&launch_request);

        assert!(
            spec.args.contains(&"-Xmx2048m".to_string()),
            "a workspace that never set a bound must still get the default one; got {:?}",
            spec.args
        );
    }

    #[test]
    fn a_workspace_bound_reaches_the_launch_line_verbatim() {
        let manager = RuntimeManager::new(fake_paths());
        let mut launch_request = fake_launch_request();
        launch_request.reference.max_heap_mb = 6144;

        let spec = manager.command_spec_for(&launch_request);

        assert!(
            spec.args.contains(&"-Xmx6144m".to_string()),
            "the workspace's own number must reach the JVM, not a default; got {:?}",
            spec.args
        );
        assert!(
            !spec.args.iter().any(|a| a == "-Xmx2048m"),
            "the default must not be passed alongside the explicit bound"
        );
    }

    // ---- studio 4.3.1: consent to upgrade the shared store, only with no other resident ----
    //
    // jawata-mcp 4.3.0 was the first release to change the store format since the engine began
    // refusing to upgrade the shared store on its own (4.2.0, mcp#48). Studio never sent the
    // consent, so every existing user's residents started on an empty in-memory store.
    //
    // The property name belongs to the ENGINE and is spelled out literally in these tests, not
    // read from the constant: no compiler connects the two repositories, so a misspelling in the
    // constant must fail here rather than pass by agreeing with itself.

    const CONSENT: &str = "-Djawata.experience.allowSchemaUpgrade=true";

    fn position_of(args: &[String], needle: &str) -> Option<usize> {
        args.iter().position(|a| a == needle)
    }

    #[test]
    fn a_launch_with_no_other_resident_consents_to_the_store_upgrade() {
        let manager = RuntimeManager::new(fake_paths());

        let spec = manager.command_spec_for(&fake_launch_request());

        let consent = position_of(&spec.args, CONSENT).unwrap_or_else(|| {
            panic!(
                "nothing else is running, so this resident is the one that may upgrade the shared \
                 store — without the consent it starts on an empty in-memory store; got {:?}",
                spec.args
            )
        });
        let jar = position_of(&spec.args, "-jar").expect("the launch line names a jar");
        assert!(
            consent < jar,
            "a system property after -jar is an argument to the program, not to the JVM, and the \
             engine would never see it; got {:?}",
            spec.args
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_launch_beside_another_running_resident_does_not_consent() {
        let dir = unique_tempdir("consent-beside-peer");
        let manager = RuntimeManager::new(paths_in(&dir));
        let peer_dir = dir.join("ws").join("peer").to_string_lossy().to_string();
        let peer = make_reference("p-peer", "peer", &peer_dir);
        let log = dir.join("logs").join("peer.log").to_string_lossy().to_string();
        manager.start_runtime_with_spec(&peer, sleep_spec(&peer_dir, log)).unwrap();

        let spec = manager.command_spec_for(&fake_launch_request());

        manager.stop_workspace_runtime("peer").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            position_of(&spec.args, CONSENT).is_none(),
            "another workspace's resident is running and may be an older engine — upgrading the \
             store under it strands it at its next start; got {:?}",
            spec.args
        );
    }

    #[cfg(unix)]
    #[test]
    fn its_own_workspace_does_not_withhold_the_consent() {
        // A crashed-but-unreaped resident of the SAME workspace is still in the table while its
        // restart builds the launch line. It is being replaced, not run beside, so it must not
        // count as a peer — or a crashed sole resident comes back without the consent.
        let dir = unique_tempdir("consent-own-workspace");
        let manager = RuntimeManager::new(paths_in(&dir));
        let request = fake_launch_request();
        let own_dir = dir.join("ws").join("own").to_string_lossy().to_string();
        let own = make_reference("p-own", &request.reference.workspace_name, &own_dir);
        let log = dir.join("logs").join("own.log").to_string_lossy().to_string();
        manager.start_runtime_with_spec(&own, sleep_spec(&own_dir, log)).unwrap();

        let spec = manager.command_spec_for(&request);

        manager.stop_workspace_runtime(&request.reference.workspace_name).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            position_of(&spec.args, CONSENT).is_some(),
            "only OTHER workspaces are peers; got {:?}",
            spec.args
        );
    }

    #[test]
    fn the_heap_bound_precedes_jar_or_the_jvm_never_sees_it() {
        // Position is not cosmetic: everything after -jar is the PROGRAM's
        // argv, so an -Xmx placed there is silently handed to jawata as a
        // nonsense argument and the JVM stays unbounded — the exact bug this
        // stage exists to fix, wearing the costume of a fix.
        let manager = RuntimeManager::new(fake_paths());
        let spec = manager.command_spec_for(&fake_launch_request());

        let xmx = spec
            .args
            .iter()
            .position(|a| a.starts_with("-Xmx"))
            .expect("a heap bound must be present at all");
        let jar = spec
            .args
            .iter()
            .position(|a| a == "-jar")
            .expect("-jar must be present");

        assert!(
            xmx < jar,
            "-Xmx must precede -jar; args were {:?}",
            spec.args
        );
    }

    // ---- studio#29: the debug agent reaches the launch line, or nowhere ----
    //
    // Measured 2026-08-21: `debug(action=discover)` listed all three residents
    // `debuggable: false`, so jawata's own debug and profile seats could not
    // examine the fleet the studio itself launched. An agent CANNOT be added to
    // a running JVM, so the launch line is the only place this can be decided —
    // which is why these tests read the argv rather than a setting.

    #[test]
    fn a_workspace_that_never_asked_launches_with_no_debug_agent() {
        let manager = RuntimeManager::new(fake_paths());
        let launch_request = fake_launch_request();
        assert_eq!(None, launch_request.reference.debug_port, "the default is OFF");

        let spec = manager.command_spec_for(&launch_request);

        assert!(
            !spec.args.iter().any(|a| a.starts_with("-agentlib:jdwp")),
            "an open JDWP port runs arbitrary code in the resident; it is not a default. Got {:?}",
            spec.args
        );
    }

    #[test]
    fn a_debuggable_workspace_gets_a_loopback_agent_before_the_jar() {
        let manager = RuntimeManager::new(fake_paths());
        let mut launch_request = fake_launch_request();
        launch_request.reference.debug_port = Some(9801);

        let spec = manager.command_spec_for(&launch_request);

        // The HOST is asserted, not just the port. A bare `address=<port>` binds
        // every interface on a JDK 8 agent and loopback only from JDK 9, so
        // leaving it off would make the blast radius depend on which JVM
        // happened to launch — which is not a thing to leave to chance for a
        // port that executes arbitrary code.
        assert!(
            spec.args.contains(
                &"-agentlib:jdwp=transport=dt_socket,server=y,suspend=n,address=127.0.0.1:9801"
                    .to_string()
            ),
            "the agent must be bound to loopback on the workspace's own port; got {:?}",
            spec.args
        );

        // Position is not cosmetic, for the same reason the heap bound's is:
        // everything after -jar is the PROGRAM's argv, so an agent placed there
        // is handed to jawata as a nonsense argument and the JVM starts with no
        // debug agent at all — the defect wearing the costume of a fix.
        let agent = spec
            .args
            .iter()
            .position(|a| a.starts_with("-agentlib:jdwp"))
            .expect("the agent must be present at all");
        let jar = spec.args.iter().position(|a| a == "-jar").expect("-jar");
        assert!(agent < jar, "-agentlib must precede -jar; args were {:?}", spec.args);

        // And it does not suspend: a resident that halts before main never
        // comes up, and the studio would report it as a failed start.
        assert!(
            spec.args.iter().any(|a| a.contains("suspend=n")),
            "a suspended resident never finishes starting"
        );
    }

    // ---- studio#14: the token leaves argv ----
    //
    // Found in anger on 2026-08-17: a foreign agent on the same machine ran
    // `ps aux`, read both residents' urls and bearer tokens out of their
    // command lines, and started calling the endpoints. Any local process can
    // read another same-user process's arguments — on Linux
    // /proc/<pid>/cmdline is world-readable — so argv is not a place for a
    // credential.

    #[test]
    fn a_current_engine_gets_the_token_in_a_file_never_on_argv() {
        let dir = unique_tempdir("token-file");
        let workspace = dir.join("ws");
        let manager = RuntimeManager::new(fake_paths());

        let spec = manager.command_spec_for(&token_file_launch_request(&workspace));

        let joined = spec.args.join(" ");
        // A token is always a whole argv element, so compare per argument —
        // a substring check over the joined line also matches the temp
        // directory's own name and fails for the wrong reason.
        assert!(
            !spec.args.iter().any(|a| a == "test-token"),
            "the token must not appear anywhere in argv — `ps aux` shows all of it: {joined}"
        );
        assert!(
            !spec.args.iter().any(|a| a == "-token"),
            "the argv flag must be gone for an engine that reads the file: {joined}"
        );
        let token_file = workspace.join(RESIDENT_TOKEN_FILE);
        assert!(
            spec.args
                .windows(2)
                .any(|pair| pair[0] == "-token-file"
                    && pair[1] == token_file.to_string_lossy()),
            "the spawn must point the engine at the token's file: {joined}"
        );
        assert_eq!(
            "test-token",
            std::fs::read_to_string(&token_file).unwrap().trim(),
            "the file must hold exactly the token the deployed clients were given — \
             a mismatch here is a 401 on every client with no explanation"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&token_file).unwrap().permissions().mode() & 0o777;
            assert_eq!(
                0o600, mode,
                "a credential file other users can read is the argv defect in a new place"
            );
        }
    }

    #[test]
    fn an_older_engine_keeps_the_argv_token_because_it_would_ignore_the_file() {
        // An engine before MIN_TOKEN_FILE_ENGINE parses -token-file and does
        // nothing with it: given only the file it would generate its OWN token
        // and every client the manager configured would get 401. The exposure
        // is the lesser fault, and it is named in the issue.
        assert!(!RuntimeManager::engine_reads_token_file(Some("3.9.0")));
        assert!(!RuntimeManager::engine_reads_token_file(Some("1.4.0")));
        assert!(RuntimeManager::engine_reads_token_file(Some(
            RuntimeManager::MIN_TOKEN_FILE_ENGINE
        )));
        assert!(RuntimeManager::engine_reads_token_file(Some("4.0.0")));
        // 3.10.0 vs 3.9.0 is the comparison that decides this, and it is only
        // right under SEMVER — lexically "3.10.0" sorts BELOW "3.9.0".
        assert_eq!(
            std::cmp::Ordering::Greater,
            crate::release_manager::compare_version_strings("3.10.0", "3.9.0"),
            "a string comparison here would make the released engine look older than its \
             predecessor and leave the token on argv forever"
        );
    }

    #[test]
    fn a_tag_shaped_version_does_not_slip_past_the_gate() {
        // The record is normalized where it is written, so this is the belt: a
        // `v`-prefixed string falls out of semver parsing into a STRING
        // comparison, where "v3.9.0" sorts above "3.10.0" — an old engine would
        // then be handed a token file it ignores, and every client the manager
        // just configured would get 401 from a version string nobody read.
        assert!(!RuntimeManager::engine_reads_token_file(Some("v3.9.0")));
        assert!(RuntimeManager::engine_reads_token_file(Some("v3.10.0")));
        assert!(RuntimeManager::engine_reads_token_file(Some(" 3.10.0 ")));
    }

    #[test]
    fn an_unknown_engine_version_keeps_the_argv_token() {
        // A hand-built local jar: guessing "new" would break authentication
        // outright, so the known-working path wins.
        assert!(!RuntimeManager::engine_reads_token_file(None));
    }

    #[test]
    fn the_ready_line_is_redacted_before_it_reaches_the_log_file() {
        // The workspace log OUTLIVES the process, so a token teed into it is a
        // credential at rest. An old engine still prints the secret; this is
        // where that copy stops.
        assert_eq!(
            "READY url=http://127.0.0.1:8800 token=<redacted>",
            redact_token("READY url=http://127.0.0.1:8800 token=deadbeefcafe")
        );
        assert_eq!(
            "READY url=http://127.0.0.1:8800 token=<redacted> extra=1",
            redact_token("READY url=http://127.0.0.1:8800 token=deadbeefcafe extra=1")
        );
        // A current engine names the FILE — nothing to redact, and the line
        // must survive intact so it stays readable as diagnostics.
        let with_file = "READY url=http://127.0.0.1:8800 token-file=/ws/resident.token";
        assert_eq!(with_file, redact_token(with_file));
        let ordinary = "loading project foo";
        assert_eq!(ordinary, redact_token(ordinary));
    }

    #[test]
    fn unresolved_runtime_status_carries_runtime_label() {
        let status = RuntimeStatusRecord::unresolved(
            "project-1".into(),
            "test-ws".into(),
            "/tmp/workspace".into(),
            "Managed JAWATA 1.4.0".into(),
            "Missing runtime".into(),
        );

        assert!(matches!(status.phase, RuntimePhase::Failed));
        assert_eq!(status.workspace_name, "test-ws");
        assert_eq!(status.runtime_label, "Managed JAWATA 1.4.0");
        assert_eq!(status.detail, "Missing runtime");
    }

    // ============================================================
    // Sprint 10 v0.10.4: workspace-grouped spawn lifecycle tests.
    //
    // These spawn real processes (a tiny `sleep` command stand-in for
    // jawata) so the membership / kill / join lifecycle is exercised
    // end-to-end without depending on a real jawata runtime.
    // Skipped on non-Unix platforms because `sleep` isn't on Windows.
    // ============================================================


    fn unique_tempdir(label: &str) -> TestDir {
        let dir = TestDir::new(&format!("jawata-studio-rmtest-{label}"));
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        std::fs::create_dir_all(dir.join("ws")).unwrap();
        dir
    }

    fn paths_in(dir: &std::path::Path) -> AppPaths {
        AppPaths {
            config_dir: dir.to_path_buf(),
            state_dir: dir.to_path_buf(),
            cache_dir: dir.to_path_buf(),
            projects_file: dir.join("projects.json"),
            settings_file: dir.join("settings.json"),
            runtime_state_file: dir.join("runtime-state.json"),
            default_data_root: dir.to_path_buf(),
            log_dir: dir.join("logs"),
        }
    }

    /// Build a CommandSpec that runs `sleep 60` — long enough to outlast
    /// the test's lifecycle assertions but quick to clean up via kill.
    fn sleep_spec(workspace_dir: &str, log_path: String) -> CommandSpec {
        CommandSpec {
            command: "sleep".into(),
            args: vec!["60".into()],
            env: vec![],
            log_path,
        }
    }

    fn make_reference(project_id: &str, workspace_name: &str, workspace_dir: &str) -> RuntimeReference {
        // Sprint 15 Stage 10: tests pass dummy (port, token) values; the
        // real allocator is exercised in src/resident.rs tests and the
        // config-store integration tests.
        RuntimeReference {
            project_id: project_id.into(),
            workspace_name: workspace_name.into(),
            workspace_dir: workspace_dir.into(),
            runtime_label: "test-runtime".into(),
            resolved_jar_path: "/dev/null".into(),
            jvm_properties: vec![],
            max_heap_mb: crate::resident::DEFAULT_MAX_HEAP_MB,
            debug_port: None,
            resident_port: 8800,
            resident_token: "test-token".into(),
            // These lifecycle tests never spawn a real engine, so the token
            // channel is irrelevant to them; None keeps them off the file path.
            engine_version: None,
            seats_dir: None,
            agent_brain: Default::default(),
        }
    }

    /// A minimal HTTP/1.1 stand-in for a jawata resident: it answers a bounded
    /// number of probes with a JSON-RPC `result` (or `error` when `ok=false`),
    /// on an ephemeral localhost port. Lets the adopt/probe/kill paths run
    /// against a real socket without a real jawata.
    fn spawn_stub_resident(ok: bool) -> (u16, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            use std::io::{Read, Write};
            for _ in 0..40 {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut buf = [0u8; 4096];
                        let _ = stream.read(&mut buf); // drain the request (best-effort)
                        let body = if ok {
                            r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#
                        } else {
                            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32000,"message":"no"}}"#
                        };
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                             Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(response.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(_) => break,
                }
            }
        });
        (port, handle)
    }

    #[test]
    fn resident_answers_true_on_a_result_false_on_an_error() {
        // F2: a 2xx is not enough — the body must be a JSON-RPC success.
        let (ok_port, _a) = spawn_stub_resident(true);
        assert!(resident_answers(ok_port, "test-token"), "a result means it is ours");
        let (err_port, _b) = spawn_stub_resident(false);
        assert!(
            !resident_answers(err_port, "test-token"),
            "a JSON-RPC error (e.g. a foreign 200) is NOT adoption"
        );
    }

    /// A jawata resident stand-in as a REAL subprocess that binds an ephemeral
    /// port and answers `POST /mcp` with a JSON-RPC `result`. Unlike the thread
    /// stub, it has its own PID that `pid_listening_on(port)` resolves — so the
    /// adopt (PID discovery) and kill (identity re-verify) paths run faithfully.
    /// Returns (port, child); the caller owns the child.
    #[cfg(unix)]
    fn spawn_http_resident() -> (u16, Child) {
        let script = "import http.server, sys\n\
            class H(http.server.BaseHTTPRequestHandler):\n\
            \x20   def do_POST(self):\n\
            \x20       n=int(self.headers.get('Content-Length', 0) or 0)\n\
            \x20       self.rfile.read(n)\n\
            \x20       b=b'{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}'\n\
            \x20       self.send_response(200)\n\
            \x20       self.send_header('Content-Type','application/json')\n\
            \x20       self.send_header('Content-Length',str(len(b)))\n\
            \x20       self.end_headers()\n\
            \x20       self.wfile.write(b)\n\
            \x20   def log_message(self,*a):\n\
            \x20       pass\n\
            srv=http.server.HTTPServer(('127.0.0.1',0),H)\n\
            print(srv.server_address[1]); sys.stdout.flush()\n\
            srv.serve_forever()\n";
        let mut child = crate::login_env::without_python_env(Command::new("python3"))
            .arg("-c")
            .arg(script)
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn python http resident");
        let stdout = child.stdout.take().expect("stdout");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .expect("read port line");
        let port: u16 = line.trim().parse().expect("parse port");
        (port, child)
    }

    /// Reap a killed child and report whether it exited within the timeout.
    /// The test is the resident's PARENT, so a SIGKILLed child lingers as a
    /// zombie (still "alive" to `kill -0`) until we `wait` it — unlike a real
    /// adopted resident, whose parent is init. Poll `try_wait` to reap.
    #[cfg(unix)]
    fn wait_gone(child: &mut Child, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait() {
                Ok(Some(_)) => return true,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => return false,
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn try_adopt_records_a_running_adopted_handle() {
        // studio #1 point 1/3: a resident answering on its port is adopted as a
        // Running handle (not spawned again, not rendered Failed).
        let dir = unique_tempdir("try-adopt");
        let manager = RuntimeManager::new(paths_in(&dir));
        let (port, mut resident) = spawn_http_resident();

        let mut reference = make_reference("p-a", "test", "");
        reference.resident_port = port;
        reference.resident_token = "test-token".into();

        let status = manager
            .try_adopt(&reference)
            .expect("adopt ok")
            .expect("a live resident is adopted");
        assert_eq!(status.phase, RuntimePhase::Running);
        assert!(
            status.detail.to_lowercase().contains("adopt")
                || status.detail.to_lowercase().contains("not managed"),
            "the render distinguishes adopted/unmanaged, not Failed: {}",
            status.detail
        );
        assert!(
            manager.workspace_members("test").is_some(),
            "the adopted resident is now a managed handle a stop can act on"
        );
        let _ = resident.kill();
        let _ = resident.wait();
    }

    // ---- mcp#27: the sibling registry Studio publishes for the residents ----

    /// THE CONTRACT TEST. The resident reads these key names; serde would spell
    /// them `workspace_name` by default, and the reader drops a row whose name
    /// is blank or whose port is 0 — so the wrong spelling costs every row and
    /// costs it SILENTLY, as an empty registry that looks exactly like a
    /// machine with one resident. Asserting the raw JSON is what makes the
    /// contract visible from this side.
    #[test]
    fn the_registry_is_written_in_the_keys_the_resident_reads() {
        let dir = unique_tempdir("registry-keys");
        let rows = vec![SiblingRow {
            workspace_name: "orb-strategy".into(),
            port: 51234,
            token: "tok-abc".into(),
        }];

        write_sibling_registry(&dir, &rows).expect("registry written");

        let raw = fs::read_to_string(dir.join(SIBLING_REGISTRY_FILE)).expect("readable");
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid JSON");
        let row = &parsed["residents"][0];
        assert_eq!(row["workspaceName"], "orb-strategy", "raw: {raw}");
        assert_eq!(row["port"], 51234, "raw: {raw}");
        assert_eq!(row["token"], "tok-abc", "raw: {raw}");
        // The control: the snake_case spelling serde would produce by default
        // must NOT be there. Without this the assertions above pass on a file
        // that carries both spellings, which is the shape a careless fix makes.
        assert!(
            row.get("workspace_name").is_none(),
            "the default spelling would be read as a blank name and dropped: {raw}"
        );
    }

    /// Every row carries a bearer token, so the file is owner-only — and it is
    /// created that way BEFORE the tokens go in, because a write-then-chmod
    /// leaves a window in which anyone can read it.
    #[cfg(unix)]
    #[test]
    fn the_registry_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = unique_tempdir("registry-perms");
        write_sibling_registry(
            &dir,
            &[SiblingRow {
                workspace_name: "w".into(),
                port: 1,
                token: "secret".into(),
            }],
        )
        .expect("registry written");

        let mode = fs::metadata(dir.join(SIBLING_REGISTRY_FILE))
            .expect("readable")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(0o600, mode, "the file carries bearer tokens");
    }

    /// A reader may arrive mid-write, and it treats an unparseable registry as
    /// "no siblings" — so a torn file silently costs the answer this exists to
    /// give. The temp file must not survive, or the next write finds it there.
    #[test]
    fn the_registry_leaves_no_temp_file_behind() {
        let dir = unique_tempdir("registry-temp");
        for _ in 0..2 {
            write_sibling_registry(
                &dir,
                &[SiblingRow {
                    workspace_name: "w".into(),
                    port: 1,
                    token: "t".into(),
                }],
            )
            .expect("a second write must not trip over the first");
        }
        assert!(
            !dir.join(format!("{SIBLING_REGISTRY_FILE}.tmp")).exists(),
            "a surviving temp file is a half-written registry waiting to be read"
        );
    }

    /// The registry is a PROJECTION of what this manager believes is running,
    /// and it lands in the workspace dirs' shared parent — which is the
    /// directory the resident walks up to find it.
    #[test]
    fn publishing_projects_the_handles_into_the_workspaces_parent() {
        let dir = unique_tempdir("registry-project");
        let manager = RuntimeManager::new(paths_in(&dir));
        let workspaces = dir.join("workspaces");

        // SIX workspaces, not two, and the number is the control rather than
        // decoration. A HashMap iterates in no particular order and Rust seeds
        // its hasher per process, so an unsorted projection would come out
        // already sorted by chance one run in two with two entries — a control
        // that fails half the time is not a control. With six, one arrangement
        // of 720 is sorted, so a run that passes says the code sorted rather
        // than that the map happened to.
        for (name, port) in [
            ("zulu", 9006u16),
            ("mike", 9005u16),
            ("delta", 9004u16),
            ("bravo", 9003u16),
            ("kilo", 9002u16),
            ("alpha", 9001u16),
        ] {
            let mut members = HashSet::new();
            members.insert(format!("p-{name}"));
            manager.handles.lock().unwrap().insert(
                name.to_string(),
                ManagedRuntime {
                    process: RuntimeProcess::Adopted {
                        pid: 1,
                        port,
                        token: format!("tok-{name}"),
                    },
                    started_at: Instant::now(),
                    log_path: String::new(),
                    members,
                    workspace_dir: workspaces.join(name).to_string_lossy().to_string(),
                    runtime_label: "test-runtime".into(),
                    resolved_jar_path: "/dev/null".into(),
                    resident_port: port,
                    resident_token: format!("tok-{name}"),
                    ready: Arc::new(AtomicBool::new(true)),
                },
            );
        }

        manager.publish_sibling_registry();

        let raw = fs::read_to_string(workspaces.join(SIBLING_REGISTRY_FILE))
            .expect("the registry lands beside the workspaces it describes");
        let parsed: serde_json::Value = serde_json::from_str(&raw).expect("valid JSON");
        let residents = parsed["residents"].as_array().expect("an array");
        assert_eq!(6, residents.len(), "every handle is projected: {raw}");
        let order: Vec<&str> = residents
            .iter()
            .map(|r| r["workspaceName"].as_str().expect("a name"))
            .collect();
        assert_eq!(
            vec!["alpha", "bravo", "delta", "kilo", "mike", "zulu"],
            order,
            "an unchanged fleet must produce an unchanged file: {raw}"
        );
        // The token is the half the port cannot substitute for: a resident
        // refuses an unauthenticated caller, so a row without it is an address
        // nobody can use.
        assert_eq!(residents[0]["token"], "tok-alpha", "raw: {raw}");
        assert_eq!(residents[0]["port"], 9001, "raw: {raw}");
    }

    /// THE CONTROL — with nothing running there is no workspace dir to derive
    /// the location from, and nothing to publish. It must not panic, and it
    /// must not write a registry somewhere invented.
    #[test]
    fn publishing_with_nothing_running_writes_nothing() {
        let dir = unique_tempdir("registry-empty");
        let manager = RuntimeManager::new(paths_in(&dir));

        manager.publish_sibling_registry();

        assert!(
            !dir.join("workspaces").join(SIBLING_REGISTRY_FILE).exists(),
            "an empty fleet has no registry rather than an empty one in a guessed place"
        );
    }

    #[cfg(unix)]
    #[test]
    fn stop_workspace_kills_an_adopted_orphan_by_pid() {
        // studio #1 point 2: an orphan adopted as a handle with NO Child is
        // still killed by its discovered PID. The resident is a real listening
        // process, so the identity re-verify (pid == port's listener) holds.
        let dir = unique_tempdir("adopt-stop");
        let manager = RuntimeManager::new(paths_in(&dir));
        let (port, mut resident) = spawn_http_resident();
        let pid = resident.id();

        let mut members = HashSet::new();
        members.insert("p-a".to_string());
        manager.handles.lock().unwrap().insert(
            "test".to_string(),
            ManagedRuntime {
                process: RuntimeProcess::Adopted {
                    pid,
                    port,
                    token: "test-token".into(),
                },
                started_at: Instant::now(),
                log_path: String::new(),
                members,
                workspace_dir: String::new(),
                runtime_label: "test-runtime".into(),
                resolved_jar_path: "/dev/null".into(),
                resident_port: port,
                resident_token: "test-token".into(),
                ready: Arc::new(AtomicBool::new(true)),
            },
        );

        // The identity gate needs ss to resolve OUR pid as the port's listener.
        assert_eq!(
            pid_listening_on(port),
            Some(pid),
            "ss must resolve the resident's pid as the port's listener"
        );
        manager
            .stop_workspace_runtime("test")
            .expect("stop must act on an adopted orphan, not lie");
        assert!(
            wait_gone(&mut resident, Duration::from_secs(2)),
            "stop killed the adopted resident by PID"
        );
    }

    #[cfg(unix)]
    #[test]
    fn stop_refuses_when_a_different_pid_holds_the_port() {
        // F4 identity: the resident answers on the port, but our STORED pid is
        // not the one listening (it died / relaunched on a new pid). We must NOT
        // kill the stored pid — it may have been recycled to an innocent.
        let dir = unique_tempdir("adopt-identity");
        let manager = RuntimeManager::new(paths_in(&dir));
        let (port, mut resident) = spawn_http_resident(); // pid P listens here

        let mut innocent = Command::new("sleep").arg("30").spawn().expect("spawn sleep");
        let stored_pid = innocent.id(); // NOT the listener

        let mut members = HashSet::new();
        members.insert("p-a".to_string());
        manager.handles.lock().unwrap().insert(
            "test".to_string(),
            ManagedRuntime {
                process: RuntimeProcess::Adopted {
                    pid: stored_pid,
                    port,
                    token: "test-token".into(),
                },
                started_at: Instant::now(),
                log_path: String::new(),
                members,
                workspace_dir: String::new(),
                runtime_label: "test-runtime".into(),
                resolved_jar_path: "/dev/null".into(),
                resident_port: port,
                resident_token: "test-token".into(),
                ready: Arc::new(AtomicBool::new(true)),
            },
        );

        manager.stop_workspace_runtime("test").expect("stop reports honestly");
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            process_alive(stored_pid),
            "a stored pid that is NOT the port's listener must not be killed"
        );
        let _ = innocent.kill();
        let _ = innocent.wait();
        let _ = resident.kill();
        let _ = resident.wait();
    }

    #[cfg(unix)]
    #[test]
    fn stop_one_of_two_projects_keeps_the_shared_resident_alive() {
        // N1: a multi-project workspace adopted after a restart must NOT be killed
        // by stopping ONE of its projects. try_adopt seeds membership from the
        // snapshots (both projects), so the shared resident survives until the
        // last member leaves.
        let dir = unique_tempdir("adopt-multi");
        let manager = RuntimeManager::new(paths_in(&dir));
        let (port, mut resident) = spawn_http_resident();
        let pid = resident.id();

        // Two projects share workspace "test" (their persisted snapshots).
        for project in ["p-a", "p-b"] {
            let mut reference = make_reference(project, "test", "");
            reference.resident_port = port;
            reference.resident_token = "test-token".into();
            let mut snap = manager.adopted_status(&reference, Some(pid), "restored");
            snap.phase = RuntimePhase::Running;
            manager
                .snapshots
                .lock()
                .unwrap()
                .insert(project.to_string(), snap);
        }

        let mut ref_a = make_reference("p-a", "test", "");
        ref_a.resident_port = port;
        ref_a.resident_token = "test-token".into();
        // Cold handle map: stopping p-a self-adopts (members from snapshots =
        // {p-a, p-b}), removes p-a, leaves p-b → the resident LIVES.
        manager.stop_runtime(&ref_a).expect("stop p-a");
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            process_alive(pid),
            "stopping one project of a shared workspace must NOT kill the resident"
        );

        // Stopping the last project kills it.
        let mut ref_b = make_reference("p-b", "test", "");
        ref_b.resident_port = port;
        ref_b.resident_token = "test-token".into();
        manager.stop_runtime(&ref_b).expect("stop p-b");
        assert!(
            wait_gone(&mut resident, Duration::from_secs(2)),
            "stopping the last member kills the resident"
        );
    }

    #[cfg(unix)]
    #[test]
    fn stop_the_last_live_project_kills_despite_a_stopped_sibling() {
        // N3: a sibling marked Stopped (but not removed from snapshots) must NOT
        // count as a live member — otherwise stopping the last LIVE project would
        // leave the resident running and lie "runtime continues for remaining
        // members".
        let dir = unique_tempdir("adopt-stopped-sibling");
        let manager = RuntimeManager::new(paths_in(&dir));
        let (port, mut resident) = spawn_http_resident();
        let pid = resident.id();

        // p-a is the only LIVE member; p-b lingers as a Stopped snapshot.
        for (project, phase) in [
            ("p-a", RuntimePhase::Running),
            ("p-b", RuntimePhase::Stopped),
        ] {
            let mut reference = make_reference(project, "test", "");
            reference.resident_port = port;
            reference.resident_token = "test-token".into();
            let mut snap = manager.adopted_status(&reference, Some(pid), "restored");
            snap.phase = phase;
            manager
                .snapshots
                .lock()
                .unwrap()
                .insert(project.to_string(), snap);
        }

        let mut ref_a = make_reference("p-a", "test", "");
        ref_a.resident_port = port;
        ref_a.resident_token = "test-token".into();
        manager.stop_runtime(&ref_a).expect("stop p-a");
        assert!(
            wait_gone(&mut resident, Duration::from_secs(2)),
            "the last LIVE member's stop kills the resident; a Stopped sibling is not a member"
        );
    }

    #[cfg(unix)]
    #[test]
    fn quit_stops_every_recorded_runtime() {
        let dir = unique_tempdir("quit-stops");
        let manager = RuntimeManager::new(paths_in(&dir));

        // A process the studio did not record: it must be left alone.
        let mut unrecorded = Command::new("sleep").arg("30").spawn().expect("spawn sleep");
        let unrecorded_pid = unrecorded.id();

        let mut recorded_pids = Vec::new();
        for name in ["quit-a", "quit-b"] {
            let child = Command::new("sleep").arg("30").spawn().expect("spawn sleep");
            recorded_pids.push(child.id());
            let mut members = HashSet::new();
            members.insert(format!("p-{name}"));
            manager.handles.lock().unwrap().insert(
                name.to_string(),
                ManagedRuntime {
                    process: RuntimeProcess::Owned(child),
                    started_at: Instant::now(),
                    log_path: String::new(),
                    members,
                    workspace_dir: String::new(),
                    runtime_label: "test-runtime".into(),
                    resolved_jar_path: "/dev/null".into(),
                    resident_port: 2,
                    resident_token: "test-token".into(),
                    ready: Arc::new(AtomicBool::new(true)),
                },
            );
        }

        let errors = manager.stop_every_recorded_runtime();
        assert!(errors.is_empty(), "no recorded runtime may fail to stop: {errors:?}");
        for pid in recorded_pids {
            assert!(!process_alive(pid), "recorded pid {pid} must be stopped on quit");
        }
        assert!(
            process_alive(unrecorded_pid),
            "a process that is not recorded must be left alone"
        );
        let _ = unrecorded.kill();
        let _ = unrecorded.wait();
    }

    #[cfg(unix)]
    #[test]
    fn stop_refuses_to_kill_a_pid_whose_resident_no_longer_answers() {
        // F4: if the adopted resident no longer answers (died; its PID may have
        // been recycled), a stop must NOT kill whatever now holds that PID.
        let dir = unique_tempdir("adopt-refuse");
        let manager = RuntimeManager::new(paths_in(&dir));

        // A live process standing in for a recycled PID — nothing of ours
        // answers on this port, so it must be left alone.
        let mut innocent = Command::new("sleep").arg("30").spawn().expect("spawn sleep");
        let pid = innocent.id();

        let mut members = HashSet::new();
        members.insert("p-a".to_string());
        manager.handles.lock().unwrap().insert(
            "test".to_string(),
            ManagedRuntime {
                process: RuntimeProcess::Adopted {
                    pid,
                    port: 2, // nothing of ours listens here
                    token: "test-token".into(),
                },
                started_at: Instant::now(),
                log_path: String::new(),
                members,
                workspace_dir: String::new(),
                runtime_label: "test-runtime".into(),
                resolved_jar_path: "/dev/null".into(),
                resident_port: 2,
                resident_token: "test-token".into(),
                ready: Arc::new(AtomicBool::new(true)),
            },
        );

        manager
            .stop_workspace_runtime("test")
            .expect("stop reports honestly");
        std::thread::sleep(Duration::from_millis(200));
        assert!(
            process_alive(pid),
            "a PID whose resident does not answer must NOT be killed (recycle safety)"
        );
        let _ = innocent.kill();
        let _ = innocent.wait();
    }

    #[cfg(unix)]
    #[test]
    fn workspace_grouped_spawn_two_projects_share_one_process() {
        // Two projects sharing a workspace_name → start_runtime spawns
        // ONCE for the first project and the second project JOINS the
        // same process (no second spawn). Both members are tracked.
        let dir = unique_tempdir("two-share");
        let paths = paths_in(&dir);
        let manager = RuntimeManager::new(paths);

        let ws_dir = dir.join("ws").join("test").to_string_lossy().to_string();
        let ref_a = make_reference("p-a", "test", &ws_dir);
        let ref_b = make_reference("p-b", "test", &ws_dir);

        let log_a = dir.join("logs").join("test.log").to_string_lossy().to_string();
        let status_a = manager
            .start_runtime_with_spec(&ref_a, sleep_spec(&ws_dir, log_a.clone()))
            .expect("first spawn must succeed");
        let pid_a = status_a.pid.expect("first spawn produces a PID");

        let status_b = manager
            .start_runtime_with_spec(&ref_b, sleep_spec(&ws_dir, log_a.clone()))
            .expect("second start must JOIN the running workspace");
        let pid_b = status_b.pid.expect("joining returns a PID too");

        // Same process for both projects — no second spawn.
        assert_eq!(pid_a, pid_b, "joining must reuse the running PID");

        let members = manager.workspace_members("test").unwrap();
        assert_eq!(members.len(), 2, "both projects in members set");
        assert!(members.contains(&"p-a".to_string()));
        assert!(members.contains(&"p-b".to_string()));

        // Cleanup.
        manager.stop_workspace_runtime("test").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn workspace_stop_runtime_keeps_process_alive_for_remaining_members() {
        // Two members → stop one → workspace process keeps running for
        // the other; only the leaving project's snapshot is "stopped".
        let dir = unique_tempdir("keeps-alive");
        let paths = paths_in(&dir);
        let manager = RuntimeManager::new(paths);

        let ws_dir = dir.join("ws").join("test").to_string_lossy().to_string();
        let ref_a = make_reference("p-a", "test", &ws_dir);
        let ref_b = make_reference("p-b", "test", &ws_dir);
        let log = dir.join("logs").join("test.log").to_string_lossy().to_string();

        manager.start_runtime_with_spec(&ref_a, sleep_spec(&ws_dir, log.clone())).unwrap();
        manager.start_runtime_with_spec(&ref_b, sleep_spec(&ws_dir, log.clone())).unwrap();
        let pid_before = manager.workspace_pid("test").unwrap();

        // p-a leaves. Workspace must still be alive for p-b.
        manager.stop_runtime(&ref_a).unwrap();
        let members_after = manager.workspace_members("test").unwrap();
        assert_eq!(members_after, vec!["p-b".to_string()]);
        let pid_after = manager.workspace_pid("test").unwrap();
        assert_eq!(pid_before, pid_after, "process must NOT have been killed");

        // Cleanup.
        manager.stop_workspace_runtime("test").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn workspace_stop_runtime_kills_process_when_last_member_leaves() {
        // Single member → stop_runtime → kills the process and removes
        // the handle (workspace_pid returns None).
        let dir = unique_tempdir("kill-last");
        let paths = paths_in(&dir);
        let manager = RuntimeManager::new(paths);

        let ws_dir = dir.join("ws").join("test").to_string_lossy().to_string();
        let ref_only = make_reference("p-only", "test", &ws_dir);
        let log = dir.join("logs").join("test.log").to_string_lossy().to_string();

        manager.start_runtime_with_spec(&ref_only, sleep_spec(&ws_dir, log)).unwrap();
        assert!(manager.workspace_pid("test").is_some());

        // Last member leaves → process killed.
        manager.stop_runtime(&ref_only).unwrap();
        assert!(
            manager.workspace_pid("test").is_none(),
            "workspace handle removed when last member leaves"
        );
        assert!(
            manager.workspace_members("test").is_none(),
            "no members map for a dead workspace"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn workspace_stop_workspace_runtime_kills_unconditionally() {
        // stop_workspace_runtime is the "Stop workspace" button — it
        // kills regardless of how many members are still attached.
        let dir = unique_tempdir("force-stop-ws");
        let paths = paths_in(&dir);
        let manager = RuntimeManager::new(paths);

        let ws_dir = dir.join("ws").join("test").to_string_lossy().to_string();
        let ref_a = make_reference("p-a", "test", &ws_dir);
        let ref_b = make_reference("p-b", "test", &ws_dir);
        let log = dir.join("logs").join("test.log").to_string_lossy().to_string();

        manager.start_runtime_with_spec(&ref_a, sleep_spec(&ws_dir, log.clone())).unwrap();
        manager.start_runtime_with_spec(&ref_b, sleep_spec(&ws_dir, log)).unwrap();
        assert_eq!(manager.workspace_members("test").unwrap().len(), 2);

        manager.stop_workspace_runtime("test").unwrap();
        assert!(
            manager.workspace_pid("test").is_none(),
            "workspace handle removed by force-stop"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn workspace_remove_project_runtime_decrements_membership() {
        // remove_project_runtime is called by manager_service.delete_project.
        // It scans handles for the project and removes its membership
        // (killing the process iff this was the last member).
        let dir = unique_tempdir("remove-project");
        let paths = paths_in(&dir);
        let manager = RuntimeManager::new(paths);

        let ws_dir = dir.join("ws").join("test").to_string_lossy().to_string();
        let ref_a = make_reference("p-a", "test", &ws_dir);
        let ref_b = make_reference("p-b", "test", &ws_dir);
        let log = dir.join("logs").join("test.log").to_string_lossy().to_string();

        manager.start_runtime_with_spec(&ref_a, sleep_spec(&ws_dir, log.clone())).unwrap();
        manager.start_runtime_with_spec(&ref_b, sleep_spec(&ws_dir, log)).unwrap();

        manager.remove_project_runtime("p-a").unwrap();
        // p-a gone, p-b still a member, process still alive.
        let members = manager.workspace_members("test").unwrap();
        assert_eq!(members, vec!["p-b".to_string()]);
        assert!(manager.workspace_pid("test").is_some());

        // Now remove the last member → process dies.
        manager.remove_project_runtime("p-b").unwrap();
        assert!(manager.workspace_pid("test").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn workspace_two_distinct_workspaces_have_independent_processes() {
        // Two workspace_names → two processes. Stopping one does NOT
        // affect the other.
        let dir = unique_tempdir("two-ws-independent");
        let paths = paths_in(&dir);
        let manager = RuntimeManager::new(paths);

        let ws_a_dir = dir.join("ws").join("a").to_string_lossy().to_string();
        let ws_b_dir = dir.join("ws").join("b").to_string_lossy().to_string();
        let ref_a = make_reference("p-a", "ws-a", &ws_a_dir);
        let ref_b = make_reference("p-b", "ws-b", &ws_b_dir);
        let log_a = dir.join("logs").join("a.log").to_string_lossy().to_string();
        let log_b = dir.join("logs").join("b.log").to_string_lossy().to_string();

        manager.start_runtime_with_spec(&ref_a, sleep_spec(&ws_a_dir, log_a)).unwrap();
        manager.start_runtime_with_spec(&ref_b, sleep_spec(&ws_b_dir, log_b)).unwrap();

        let pid_a = manager.workspace_pid("ws-a").unwrap();
        let pid_b = manager.workspace_pid("ws-b").unwrap();
        assert_ne!(pid_a, pid_b, "distinct workspaces → distinct processes");

        // Stop ws-a only.
        manager.stop_workspace_runtime("ws-a").unwrap();
        assert!(manager.workspace_pid("ws-a").is_none());
        assert_eq!(manager.workspace_pid("ws-b"), Some(pid_b), "ws-b unaffected");

        // Cleanup.
        manager.stop_workspace_runtime("ws-b").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ============================================================
    // Sprint 14 (v0.14.0, bugs.md #2): process-death → Failed (was Stopped)
    // ============================================================

    /// REL44-32. The engine's watchdog exits with status 70 when its HTTP listener stops answering
    /// (a resident measured alive for ten hours and deaf). Reading "exited unexpectedly with
    /// status 70" off the tray would leave the reason to be guessed, so status 70 says what it
    /// means. Every OTHER status keeps the exact wording it always had.
    #[test]
    fn a_resident_that_exited_deaf_says_so_and_every_other_exit_keeps_its_wording() {
        let deaf = unexpected_exit_detail(Some(70), true);
        assert!(deaf.contains("listener stopped answering"), "{deaf}");
        assert!(deaf.contains("status 70"), "{deaf}");
        assert!(deaf.ends_with("respawning."), "{deaf}");
        assert!(unexpected_exit_detail(Some(70), false).contains("listener stopped answering"));

        assert_eq!(
            unexpected_exit_detail(Some(0), true),
            "Previous workspace runtime exited unexpectedly (status 0); respawning."
        );
        assert_eq!(
            unexpected_exit_detail(Some(1), true),
            "Previous workspace runtime exited unexpectedly with status 1; respawning."
        );
        assert_eq!(
            unexpected_exit_detail(None, false),
            "Workspace runtime exited unexpectedly with status unknown."
        );
        assert_eq!(
            unexpected_exit_detail(Some(0), false),
            "Workspace runtime exited unexpectedly (status 0)."
        );
    }

    /// Spawn a command that exits immediately with code 1. The next
    /// status read must observe Failed with exit_code Some(1) — not
    /// Stopped (the pre-v0.14.0 behavior that this bug fix corrects).
    #[cfg(unix)]
    #[test]
    fn unexpected_exit_transitions_to_failed_with_code() {
        let dir = unique_tempdir("unexpected-exit");
        let paths = paths_in(&dir);
        let manager = RuntimeManager::new(paths);

        let ws_dir = dir.join("ws").join("test").to_string_lossy().to_string();
        let reference = make_reference("p-1", "test", &ws_dir);
        let log = dir
            .join("logs")
            .join("test.log")
            .to_string_lossy()
            .to_string();

        let spec = CommandSpec {
            command: "sh".into(),
            args: vec!["-c".into(), "exit 1".into()],
            env: vec![],
            log_path: log,
        };
        manager
            .start_runtime_with_spec(&reference, spec)
            .expect("start must succeed before the child exits");

        // Give the child time to exit and be reaped by try_wait on the
        // next status read.
        std::thread::sleep(Duration::from_millis(200));

        let status = manager
            .get_runtime_status(&reference)
            .expect("status read must succeed after death");
        assert!(
            matches!(status.phase, RuntimePhase::Failed),
            "phase should be Failed after unexpected exit, was {:?}",
            status.phase
        );
        assert_eq!(
            status.exit_code,
            Some(1),
            "exit_code should reflect the child's exit status"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// User-initiated stop (single-member workspace) → handle removed +
    /// kill + wait, all synchronous under the handles mutex. The
    /// resulting status must be Stopped with no exit_code attribution.
    #[cfg(unix)]
    #[test]
    fn user_stop_transitions_to_stopped() {
        let dir = unique_tempdir("user-stop");
        let paths = paths_in(&dir);
        let manager = RuntimeManager::new(paths);

        let ws_dir = dir.join("ws").join("test").to_string_lossy().to_string();
        let reference = make_reference("p-1", "test", &ws_dir);
        let log = dir
            .join("logs")
            .join("test.log")
            .to_string_lossy()
            .to_string();

        manager
            .start_runtime_with_spec(&reference, sleep_spec(&ws_dir, log))
            .unwrap();
        let status = manager.stop_runtime(&reference).unwrap();

        assert!(
            matches!(status.phase, RuntimePhase::Stopped),
            "user stop should produce Stopped, was {:?}",
            status.phase
        );
        assert_eq!(status.exit_code, None);
        assert!(manager.workspace_pid("test").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ===== Sprint 15 Stage 10: READY-line capture =====

    /// Stub `CommandSpec` that emits a READY line (matching the fork's
    /// v1.8.5 contract) then sleeps long enough that the test can observe
    /// the captured signal.
    #[cfg(unix)]
    fn ready_emitting_spec(workspace_name: &str, log_path: String) -> CommandSpec {
        CommandSpec {
            command: "sh".into(),
            args: vec![
                "-c".into(),
                format!(
                    "printf 'READY url=http://127.0.0.1:8800 token=stub-token\\n'; sleep 20; echo done {}",
                    workspace_name
                ),
            ],
            env: vec![],
            log_path,
        }
    }

    /// Stub `CommandSpec` that prints nothing on stdout for ~3 s, then a
    /// distinct marker. Used to verify the legacy heuristic still flips
    /// the phase to Running even when READY never arrives (back-compat).
    #[cfg(unix)]
    fn silent_then_marker_spec(log_path: String) -> CommandSpec {
        CommandSpec {
            command: "sh".into(),
            args: vec![
                "-c".into(),
                "sleep 20; printf 'late marker (not READY)\\n'".into(),
            ],
            env: vec![],
            log_path,
        }
    }

    #[cfg(unix)]
    #[test]
    fn spawns_and_captures_ready_line_flips_phase_to_running() {
        // The fork's READY contract — `READY url=... token=...` on the
        // first line of stdout — must flip the workspace from Starting to
        // Running well within the legacy 2 s heuristic, so the dashboard
        // / tray reflect "ready to use" as soon as the JVM is bound.
        let dir = unique_test_dir("ready-flips-running");
        let ws_dir = dir.to_string_lossy().to_string();
        let log = dir.join("ready.log").to_string_lossy().to_string();
        let manager = RuntimeManager::new(fake_paths_in(&dir));
        let reference = make_reference("ready-1", "ready-ws", &ws_dir);

        let initial = manager
            .start_runtime_with_spec(&reference, ready_emitting_spec("ready-ws", log))
            .unwrap();
        assert!(
            matches!(initial.phase, RuntimePhase::Starting),
            "spawn returns Starting immediately, was {:?}",
            initial.phase
        );

        // Give the stdout-capture thread time to read the READY line.
        // The shell prints it before sleep, so a few hundred ms is ample.
        std::thread::sleep(Duration::from_millis(500));

        // Re-querying the workspace now returns Running because the ready
        // flag is set — within the 2 s elapsed window, the ready signal
        // takes precedence over the legacy heuristic.
        let again = manager
            .start_runtime_with_spec(&reference, ready_emitting_spec("ready-ws", String::new()))
            .unwrap();
        assert!(
            matches!(again.phase, RuntimePhase::Running),
            "after READY, phase must be Running (got {:?})",
            again.phase
        );

        let _ = manager.stop_workspace_runtime("ready-ws");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn stdout_capture_tees_lines_to_log_file() {
        // Sanity: the capture thread MUST still tee stdout to the per-
        // workspace log file (regression guard for the change from
        // direct-to-file stdout in pre-Stage-10 to piped+capture).
        let dir = unique_test_dir("ready-tee");
        let ws_dir = dir.to_string_lossy().to_string();
        let log = dir.join("tee.log").to_string_lossy().to_string();
        let manager = RuntimeManager::new(fake_paths_in(&dir));
        let reference = make_reference("tee-1", "tee-ws", &ws_dir);

        manager
            .start_runtime_with_spec(&reference, ready_emitting_spec("tee-ws", log.clone()))
            .unwrap();
        std::thread::sleep(Duration::from_millis(500));

        let contents = std::fs::read_to_string(&log).expect("read log file");
        assert!(
            contents.contains("READY url="),
            "log file must contain the READY line teed from stdout: {:?}",
            contents
        );

        let _ = manager.stop_workspace_runtime("tee-ws");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 28h S15 slice 2 (the last hop of the seats folder): the pair a launch line names reaches the child's
    /// environment. A stand-in child prints what it was given; the line is teed to the log.
    #[cfg(unix)]
    #[test]
    fn a_child_is_started_with_the_environment_its_launch_line_names() {
        let dir = unique_test_dir("env-reaches-child");
        let ws_dir = dir.to_string_lossy().to_string();
        let log = dir.join("env.log").to_string_lossy().to_string();
        let manager = RuntimeManager::new(fake_paths_in(&dir));
        let reference = make_reference("env-1", "env-ws", &ws_dir);
        let spec = CommandSpec {
            command: "sh".into(),
            args: vec![
                "-c".into(),
                "printf 'SEATS=%s\\n' \"$JAWATA_AGENT_SEATS_DIR\"; sleep 20".into(),
            ],
            env: vec![(SEATS_DIR_ENV.to_string(), "/cfg/jawata/seats".to_string())],
            log_path: log.clone(),
        };

        manager.start_runtime_with_spec(&reference, spec).unwrap();
        std::thread::sleep(Duration::from_millis(500));

        let contents = std::fs::read_to_string(&log).expect("read log file");
        assert!(
            contents.contains("SEATS=/cfg/jawata/seats"),
            "the child must see JAWATA_AGENT_SEATS_DIR: {contents:?}"
        );
        let _ = manager.stop_workspace_runtime("env-ws");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 2026-09-13: the store reload hangs off this announcement, so it must fire for a
    /// spawned resident — once, however many READY lines it prints — carrying the address,
    /// token and engine the reload needs.
    #[cfg(unix)]
    #[test]
    fn a_resident_that_prints_ready_is_announced_once_with_its_address() {
        let dir = unique_test_dir("ready-announced");
        let ws_dir = dir.to_string_lossy().to_string();
        let log = dir.join("announce.log").to_string_lossy().to_string();
        let manager = RuntimeManager::new(fake_paths_in(&dir));
        let reference = make_reference("announce-1", "announce-ws", &ws_dir);
        let heard: Arc<Mutex<Vec<ResidentUp>>> = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&heard);
        manager.on_resident_ready(Arc::new(move |up| sink.lock().unwrap().push(up)));
        let twice = CommandSpec {
            command: "sh".into(),
            args: vec![
                "-c".into(),
                "printf 'READY url=http://127.0.0.1:8800 token=a\\nREADY url=http://127.0.0.1:8800 token=a\\n'; sleep 20".into(),
            ],
            env: vec![],
            log_path: log,
        };

        manager.start_runtime_with_spec(&reference, twice).unwrap();
        std::thread::sleep(Duration::from_millis(500));

        let heard = heard.lock().unwrap().clone();
        assert_eq!(heard.len(), 1, "announced exactly once, however many READY lines: {heard:?}");
        assert_eq!(heard[0].url, "http://127.0.0.1:8800/mcp");
        assert_eq!(heard[0].token, "test-token");
        assert_eq!(heard[0].engine, "/dev/null", "the engine jar, so a new build reloads");

        let _ = manager.stop_workspace_runtime("announce-ws");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn missing_ready_falls_back_to_heuristic_running() {
        // Back-compat: stub commands that don't emit READY still flip to
        // Running once the legacy 2 s window elapses. Without this fallback
        // the existing sleep-based membership tests would stay Starting
        // forever.
        let dir = unique_test_dir("ready-fallback");
        let ws_dir = dir.to_string_lossy().to_string();
        let log = dir.join("fb.log").to_string_lossy().to_string();
        let manager = RuntimeManager::new(fake_paths_in(&dir));
        let reference = make_reference("fb-1", "fb-ws", &ws_dir);

        manager
            .start_runtime_with_spec(&reference, silent_then_marker_spec(log))
            .unwrap();

        // Past the 2 s heuristic window, phase is Running even though
        // ready never flipped.
        std::thread::sleep(Duration::from_millis(2_200));
        let again = manager
            .start_runtime_with_spec(
                &reference,
                silent_then_marker_spec(String::new()),
            )
            .unwrap();
        assert!(
            matches!(again.phase, RuntimePhase::Running),
            "post-2s without READY must fall back to Running (got {:?})",
            again.phase
        );

        let _ = manager.stop_workspace_runtime("fb-ws");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    fn fake_paths_in(dir: &Path) -> AppPaths {
        AppPaths {
            config_dir: dir.to_path_buf(),
            state_dir: dir.to_path_buf(),
            cache_dir: dir.to_path_buf(),
            projects_file: dir.join("projects.json"),
            settings_file: dir.join("settings.json"),
            runtime_state_file: dir.join("runtime-state.json"),
            default_data_root: dir.to_path_buf(),
            log_dir: dir.to_path_buf(),
        }
    }

    #[cfg(unix)]
    fn unique_test_dir(label: &str) -> TestDir {
        // One level down inside the guarded folder: the engine writes its sibling registry into the workspace
        // folder's parent, which would otherwise be the temporary folder itself.
        let dir = TestDir::new(&format!("jawata-stage10-{label}")).child("ws");
        std::fs::create_dir_all(&*dir).expect("create test dir");
        dir
    }
}
