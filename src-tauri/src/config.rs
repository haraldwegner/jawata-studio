#[cfg(test)]
use crate::testdir::TestDir;

use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

const APP_NAME: &str = "jawata-studio";
const PROJECTS_FILE_NAME: &str = "projects.json";
const SETTINGS_FILE_NAME: &str = "settings.json";
const RUNTIME_STATE_FILE_NAME: &str = "runtime-state.json";

/// Initial configuration and state paths required for the application to start.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapStatus {
    pub config_dir: String,
    pub state_dir: String,
    pub cache_dir: String,
    pub projects_file: String,
    pub settings_file: String,
    pub runtime_state_file: String,
    pub default_data_root: String,
    pub log_dir: String,
    pub transport: String,
    pub health_strategy: String,
}

/// Policy determining how application updates should be handled.
#[derive(Copy, Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum UpdatePolicy {
    Always,
    Ask,
}

impl Default for UpdatePolicy {
    /// Sprint 28 (v3.6.1): `Always`, changed from `Ask`.
    ///
    /// With `Ask`, `ReleaseManager::sync_with_settings` records the newest
    /// upstream version in `last_seen_latest_version` and then installs
    /// nothing — the runtime stays pinned until someone presses the button.
    /// The macOS dogfood found exactly that state: Studio knew about 3.6.2 and
    /// was still running the older runtime, and the update had to be done by
    /// hand. Checking without installing buys nothing here; flipping the fleet
    /// onto a downloaded runtime is already a separate, deliberate step.
    ///
    /// An existing settings file keeps whatever it stored — this changes the
    /// default for a fresh install and for settings written before the field
    /// existed. Settings → update policy still switches it back to `Ask`.
    fn default() -> Self {
        Self::Always
    }
}

pub(crate) fn default_data_root() -> String {
    String::new()
}

fn default_global_runtime_source() -> RuntimeSource {
    RuntimeSource::Managed
}

fn default_use_system_tray() -> bool {
    true
}

/// Sprint 14 (v0.14.0): manager does NOT auto-launch at login by
/// default — the user opts in via Settings > "Autostart on boot" or
/// the tray checkable. Avoids surprising power users who don't want a
/// tray-resident process they didn't approve.
fn default_autostart_on_boot() -> bool {
    false
}

fn default_mcp_merge_mode() -> McpMergeMode {
    McpMergeMode::SafeMerge
}

fn default_mcp_backup_before_write() -> bool {
    true
}

fn default_deploy_targets() -> DeployTargetFlags {
    DeployTargetFlags::default()
}

/// Strategy for merging MCP configuration changes.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum McpMergeMode {
    SafeMerge,
    ReplaceManagedSection,
}

impl Default for McpMergeMode {
    fn default() -> Self {
        McpMergeMode::SafeMerge
    }
}

/// Configuration for a specific MCP client's configuration file path.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct McpClientPathEntry {
    #[serde(default)]
    pub auto_detected_path: Option<String>,
    #[serde(default)]
    pub manual_override_path: Option<String>,
    #[serde(default)]
    pub effective_path: Option<String>,
}

/// Collection of paths to various MCP client configuration files.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct McpClientPaths {
    #[serde(default)]
    pub cursor: McpClientPathEntry,
    /// Claude Code (CLI) — `~/.claude.json`.
    #[serde(default)]
    pub claude: McpClientPathEntry,
    /// Sprint 28a (D1): OpenAI Codex — `~/.codex/config.toml`. ONE file serves
    /// all four Codex surfaces (CLI, VS Code extension, Desktop, Cloud), which
    /// makes it the cheapest client on the roster. TOML, not JSON.
    #[serde(default)]
    pub codex: McpClientPathEntry,
    /// Sprint 28a (D1): GitHub Copilot CLI — `~/.copilot/mcp-config.json`.
    /// The path is the tool's own: `copilot mcp --help` names it as the User
    /// source.
    #[serde(default)]
    pub copilot_cli: McpClientPathEntry,
    /// Sprint 28a (D1): VS Code — `<config-dir>/Code/User/mcp.json`. Like
    /// Claude Desktop this lives under the OS config dir, not the home dir.
    /// Its server map hangs under `servers`, not `mcpServers`.
    #[serde(default)]
    pub vscode: McpClientPathEntry,
    /// 28h z54: Antigravity (`agy`) — `~/.gemini/config/mcp_config.json`, the global file its command-line tool reads for every project (its
    /// official MCP page). JSON like Cursor, under `mcpServers`, with `serverUrl` and no `type`. The file can hold the person's own servers,
    /// which the writer keeps.
    #[serde(default)]
    pub antigravity: McpClientPathEntry,
}

/// Flags indicating which MCP clients should receive deployments.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeployTargetFlags {
    #[serde(default = "default_enabled_flag")]
    pub cursor: bool,
    #[serde(default = "default_enabled_flag")]
    pub claude: bool,
    #[serde(default = "default_enabled_flag")]
    pub codex: bool,
    #[serde(default = "default_enabled_flag")]
    pub copilot_cli: bool,
    #[serde(default = "default_enabled_flag")]
    pub vscode: bool,
    #[serde(default = "default_enabled_flag")]
    pub antigravity: bool,
}

fn default_enabled_flag() -> bool {
    true
}

impl Default for DeployTargetFlags {
    fn default() -> Self {
        Self {
            cursor: true,
            claude: true,
            codex: true,
            copilot_cli: true,
            vscode: true,
            antigravity: true,
        }
    }
}

fn default_mcp_client_paths() -> McpClientPaths {
    detect_default_mcp_client_paths()
}

/// Global settings for the JAWATA manager application.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagerSettings {
    pub version: u32,
    pub update_policy: UpdatePolicy,
    pub auto_check_for_updates: bool,
    pub manual_fallback_jar_path: Option<String>,
    #[serde(default = "default_data_root")]
    pub data_root: String,
    #[serde(default = "default_global_runtime_source")]
    pub global_runtime_source: RuntimeSource,
    #[serde(default = "default_use_system_tray")]
    pub use_system_tray: bool,
    /// Sprint 14 (v0.14.0): if true, the manager registers itself with
    /// the OS so it auto-launches at session login (Linux:
    /// ~/.config/autostart/*.desktop, macOS: LaunchAgent, Windows:
    /// registry Run key). Surfaced in Settings AND as a tray checkable.
    #[serde(default = "default_autostart_on_boot")]
    pub autostart_on_boot: bool,
    #[serde(default = "default_mcp_client_paths")]
    pub mcp_client_paths: McpClientPaths,
    #[serde(default = "default_mcp_merge_mode")]
    pub mcp_merge_mode: McpMergeMode,
    #[serde(default = "default_mcp_backup_before_write")]
    pub mcp_backup_before_write: bool,
    #[serde(default = "default_deploy_targets")]
    pub deploy_targets: DeployTargetFlags,
    /// Sprint 15 Stage 11: how the MCP-config writer behaves when
    /// `autostart_on_boot` is OFF. `Remove` (default) strips the managed
    /// servers from `~/.cursor/mcp.json` / `~/.claude.json` entirely;
    /// `Disable` writes them with `disabled: true` for users who want
    /// visible-but-inert entries they can toggle on with one click.
    #[serde(default = "default_mcp_disabled_writer_mode")]
    pub mcp_disabled_writer_mode: WriterMode,
    #[serde(default = "default_release_repo")]
    pub release_repo: String,
    pub last_release_check: Option<String>,
    pub last_seen_latest_version: Option<String>,
    /// Sprint 21a (item D): after a successful deploy, call
    /// `experience(kind=load)` on each resident so the knowledge push channel
    /// (primer + recall) has content from day one. Default ON.
    #[serde(default = "default_auto_seed_on_deploy")]
    pub auto_seed_on_deploy: bool,
    /// studio#22: the go-silent switch, which is a fact about the MACHINE.
    ///
    /// Harald's ruling, 2026-08-18, on the live Reporting page: *"Silence per
    /// machine and not per workspace. I report tool failures for jawata. Why
    /// should I want to report for one workspace and not for the other?"*
    ///
    /// The per-workspace `state.json` the hook reads is a CACHE of this value,
    /// not the value itself. Recording the intent HERE is what makes it apply
    /// to a workspace that appears LATER: before this, the user's decision was
    /// written to every workspace that existed at the moment of the click and
    /// to nothing afterwards, so adding a third workspace silently brought the
    /// reminders back with nothing changed by the user.
    #[serde(default)]
    pub field_reminders_silenced: bool,
    /// Sprint 21a (item F/H): where the experience store lives — `shared` (the
    /// user-level store, DEFAULT), `workspace` (per-workspace at the stable root),
    /// `memory`, or an explicit directory path. Passed to the resident as
    /// `-Djawata.experience.store`.
    #[serde(default = "default_experience_store_mode")]
    pub experience_store_mode: String,
    /// Sprint 21a (item F): extra memory roots for `experience(kind=load|reseed)` —
    /// passed as `-Djawata.memory.roots` (platform path-separator list).
    #[serde(default)]
    pub memory_roots: Vec<String>,
    // Sprint 21b: memory_recursive + memory_max_* REMOVED — the crawl finds everything
    // (resident default), caps are resident-side runaway backstops with no UI. Stale keys
    // in existing config files are ignored by serde.
    /// Sprint 21a (item E): centralized-backup retention (versions kept per file).
    /// Sprint 21b: a config key only — no UI (backups are plumbing).
    #[serde(default = "default_backup_retention")]
    pub backup_retention: u32,
    /// Sprint 28f Stage 5: how many copies of the EXPERIENCE STORE the resident keeps,
    /// passed as `-Djawata.backups.depth`.
    ///
    /// NOT `backup_retention`, which is the number of versions studio keeps of each
    /// CONFIG FILE it writes. They are different artifacts with costs three orders of
    /// magnitude apart — a config file is kilobytes, the store was measured at 37 MB —
    /// so one number governing both would be wrong for whichever it was not chosen for.
    ///
    /// `None` means "whatever the resident's own default is", and that is deliberate:
    /// `StoreBackups.DEFAULT_DEPTH` is the one place the number lives, so studio holds no
    /// second copy of it to drift. The property is emitted ONLY when the user has set a
    /// value — an unset setting sends nothing rather than re-asserting a default studio
    /// would have to keep in step.
    #[serde(default)]
    pub experience_backup_depth: Option<u32>,
    /// Sprint 28f Stage 6: where the resident EXPORTS an accepted story, passed as
    /// `-Djawata.stories.dir`.
    ///
    /// `None` means the RESIDENT's default, and studio holds no copy of it. Corrected
    /// 2026-09-14: that default used to be "no export", which nobody ever changed, so no
    /// installation wrote the story file `/memorize` promises. The resident now writes into
    /// the store's own story folder when nothing is configured; `"off"` writes no files.
    ///
    /// The property is emitted ONLY when the user has set a value, the same discipline
    /// `experience_backup_depth` follows — an unset setting sends nothing rather than
    /// asserting a path studio would then have to keep in step.
    ///
    /// Studio does NOT check that the folder exists. The resident creates it on the way
    /// past, and refusing a not-yet-created folder here would reject a perfectly good
    /// answer; an I/O failure there is logged and swallowed by design, because the row is
    /// the truth and the file is its mirror.
    #[serde(default)]
    pub experience_stories_dir: Option<String>,
    /// 28k Stage 20: every Eclipse workspace studio has seen through the notes an Eclipse with the jawata plug-in
    /// leaves (path, name, last project list), so a closed one stays listed as "not running". Studio's own
    /// record: it is never written into the Eclipse workspace folder, and nothing here starts anything.
    #[serde(default)]
    pub eclipse_workspaces: Vec<crate::eclipse_notes::RememberedEclipseWorkspace>,
    /// The Eclipse workspaces the person told studio to forget. Studio never deletes an Eclipse note (a delete
    /// could race a restarting Eclipse), so a workspace whose stale note is still on disk would be listed again
    /// at the next poll; its path here keeps it off the list until Eclipse has it open again.
    #[serde(default)]
    pub forgotten_eclipse_workspaces: Vec<String>,
}

pub fn default_experience_store_mode() -> String {
    "shared".to_string()
}

pub fn default_backup_retention() -> u32 {
    10
}

/// Sprint 28f Stage 5 — what a requested experience-store backup depth is STORED as.
///
/// ZERO is how the UI says "back to the resident's default": the resident floors a real
/// depth at 1 and treats 0 as a misunderstanding, so 0 can never be a depth anyone meant.
/// It is stored as ABSENT rather than as 0, which keeps the convention out of the config
/// file — a later reader would otherwise have to know it to interpret the number.
///
/// A function rather than three lines inside `update_settings`, because that method takes
/// an input with a dozen required fields and nothing in this crate constructs one: the rule
/// would have been real and unreachable by any test. Put where it can be asked.
pub fn store_backup_depth(requested: u32) -> Option<u32> {
    if requested == 0 {
        None
    } else {
        Some(requested.clamp(1, 500))
    }
}

/// Sprint 28f Stage 6 — what a requested story-export folder is STORED as.
///
/// An EMPTY box is how the UI says "turn the export off", and it is stored as ABSENT
/// rather than as an empty string: the resident treats a blank property exactly as it
/// treats a missing one, so an empty string in the config file would be a second spelling
/// of a state that already has one, and a later reader would have to know both.
///
/// A function rather than three lines inside `update_settings`, for the reason
/// `store_backup_depth` gives: that method takes an input with a dozen required fields
/// and nothing in this crate constructs one, so the rule would have been real and
/// unreachable by any test. Put where it can be asked.
pub fn story_folder(requested: String) -> Option<String> {
    let trimmed = requested.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Sprint 21a (item D): auto-seed is ON by default — a store that starts empty keeps
/// the push channel silent until someone seeds by hand.
pub fn default_auto_seed_on_deploy() -> bool {
    true
}

/// Whether studio reloads a store from its story folder on its own — read from the settings
/// FILE, because the moment it is asked is a resident's stdout thread, which holds paths and no
/// config store. The field keeps its historical name; it now governs every automatic reload
/// (an engine coming up as well as a deploy). An unreadable file answers with the default.
pub(crate) fn auto_seed_enabled(paths: &AppPaths) -> bool {
    read_settings(&paths.settings_file, paths)
        .map(|settings| settings.auto_seed_on_deploy)
        .unwrap_or_else(|_| default_auto_seed_on_deploy())
}

/// Sprint 15 Stage 11: governs the MCP-config writer's behaviour when
/// `autostart_on_boot` is OFF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WriterMode {
    /// Strip managed jawata entries from `~/.cursor/mcp.json` etc.
    /// Clients see no entry at all — autostart=off ↔ no MCP server.
    Remove,
    /// Write the entries with `disabled: true`. Cursor + Claude both
    /// honour this flag; the entry stays visible in the client's MCP
    /// list but is inert until the user re-enables.
    Disable,
}

pub fn default_mcp_disabled_writer_mode() -> WriterMode {
    WriterMode::Remove
}

/// Default GitHub repo for the managed JAWATA runtime release stream.
///
/// Sprint 15 Stage 12: GitHub username rename hw1964 → haraldwegner
/// (2026-06-07). The redirect doesn't reliably follow at the
/// `releases/latest` API endpoint for anonymous polls, so an explicit
/// migration is necessary — see `OLD_DEFAULT_RELEASE_REPO` below.
///
/// Earlier history: hw1964/javalens-mcp was the fork that shipped the
/// source-resolution fixes (pom.xml <sourceDirectory>, Eclipse .classpath)
/// vs the original upstream `pzalutski-pixel/javalens-mcp`.
///
/// Override per-user by editing settings.json or via the
/// `JAWATA_RELEASE_REPO` env var. Format: "<owner>/<repo>".
pub fn default_release_repo() -> String {
    "haraldwegner/jawata-mcp".to_string()
}

/// Legacy values rewritten to the current default on read.
/// - `pzalutski-pixel/javalens-mcp` — the pre-v0.10.0 upstream default.
/// - `hw1964/javalens-mcp` — the pre-v0.15.0 fork default (before the
///   2026-06-07 GitHub username rename to haraldwegner). The GitHub
///   redirect on `releases/latest` is unreliable for anonymous polls, so
///   the manager rewrites stale config to the new URL on startup.
/// (The pre-jawata `*/goja-mcp` defaults were dropped 2026-07-19 — the
/// Sprint-22b rebrand is months old and no goja-era settings remain.)
const LEGACY_DEFAULT_RELEASE_REPOS: &[&str] = &[
    "pzalutski-pixel/javalens-mcp",
    "hw1964/javalens-mcp",
    "haraldwegner/javalens-mcp",
];

impl ManagerSettings {
    pub(crate) fn default_for_paths(paths: &AppPaths) -> Self {
        Self {
            version: SETTINGS_VERSION,
            // Sprint 28 (v3.6.1): see UpdatePolicy::default — a fresh install
            // keeps its runtime current instead of recording the new version
            // and waiting to be asked.
            update_policy: UpdatePolicy::Always,
            auto_check_for_updates: true,
            manual_fallback_jar_path: None,
            data_root: display_path(&paths.default_data_root),
            global_runtime_source: RuntimeSource::Managed,
            use_system_tray: default_use_system_tray(),
            autostart_on_boot: default_autostart_on_boot(),
            mcp_client_paths: detect_default_mcp_client_paths(),
            mcp_merge_mode: default_mcp_merge_mode(),
            mcp_backup_before_write: default_mcp_backup_before_write(),
            deploy_targets: default_deploy_targets(),
            mcp_disabled_writer_mode: default_mcp_disabled_writer_mode(),
            release_repo: default_release_repo(),
            last_release_check: None,
            last_seen_latest_version: None,
            auto_seed_on_deploy: default_auto_seed_on_deploy(),
            field_reminders_silenced: false,
            experience_store_mode: default_experience_store_mode(),
            memory_roots: Vec::new(),
            backup_retention: default_backup_retention(),
            // None = the resident's own StoreBackups.DEFAULT_DEPTH. Studio keeps no
            // second copy of that number, so the two cannot drift.
            experience_backup_depth: None,
            // None = the resident's own default for an absent -Djawata.stories.dir: the
            // store's own story folder. Studio keeps no second copy of that rule.
            experience_stories_dir: None,
            eclipse_workspaces: Vec::new(),
            forgotten_eclipse_workspaces: Vec::new(),
        }
    }

    pub fn tools_dir(&self) -> PathBuf {
        PathBuf::from(&self.data_root)
            .join("tools")
            .join("jawata")
    }

    pub fn workspace_root(&self) -> PathBuf {
        PathBuf::from(&self.data_root).join("workspaces")
    }
}

/// Source of the JAWATA runtime environment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum RuntimeSource {
    Managed,
    // `rename_all = "camelCase"` on the enum renames variant names but does NOT
    // cascade into a struct-variant's fields, so the field must be renamed
    // explicitly to match the frontend's `jarPath` (else `update_settings`
    // rejects the save with `missing field jar_path`).
    LocalJar {
        #[serde(rename = "jarPath")]
        jar_path: String,
    },
}

impl RuntimeSource {
    pub fn label(&self) -> String {
        match self {
            RuntimeSource::Managed => "Managed JAWATA (Latest)".into(),
            RuntimeSource::LocalJar { jar_path } => format!("Local JAR ({jar_path})"),
        }
    }
}

/// Information about a registered Java project.
///
/// Sprint 10 v0.10.4: `workspace_name` identifies the logical workspace this
/// project belongs to. Multiple projects sharing a `workspace_name` run as
/// one MCP service (one jawata process per workspace). The legacy
/// `assigned_port` field is preserved on disk for one release cycle to
/// support migration from v0.10.3-format projects.json — at runtime it is
/// ignored. To be removed in Sprint 11.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectRecord {
    pub id: String,
    pub name: String,
    pub project_path: String,
    /// Logical workspace this project belongs to. Required from v0.10.4 on.
    /// On v0.10.3 → v0.10.4 migration the manager derives this from
    /// `assigned_port` if missing (e.g. `"workspace-11100"`).
    #[serde(default)]
    pub workspace_name: String,
    /// Legacy v0.10.3 field. Kept on disk for one release cycle to support
    /// migration of existing projects.json files. Removed in Sprint 11.
    #[serde(default)]
    pub assigned_port: u16,
    /// Sprint 28k (contract S4): the source folders a project declares when no build file says where its code is (an IntelliJ
    /// module without one, from its `.iml`); empty for every other project, and then not written.
    #[serde(default, skip_serializing_if = "SourceRoots::is_empty")]
    pub source_roots: SourceRoots,
}

/// Where a project's code and its tests are, when the project says so itself rather than through a build file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRoots {
    #[serde(default)]
    pub main: Vec<String>,
    #[serde(default)]
    pub test: Vec<String>,
}

impl SourceRoots {
    /// No folder named: the project is found the usual way.
    pub fn is_empty(&self) -> bool {
        self.main.is_empty() && self.test.is_empty()
    }
}

/// Input data for registering a new project.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddProjectInput {
    pub name: String,
    pub project_path: String,
    /// The logical workspace to add this project to. If empty/missing,
    /// a default `"workspace-default"` is used.
    #[serde(default)]
    pub workspace_name: String,
}

/// Input data for updating the manager settings.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettingsInput {
    pub update_policy: UpdatePolicy,
    pub auto_check_for_updates: bool,
    pub data_root: String,
    pub global_runtime_source: RuntimeSource,
    pub use_system_tray: bool,
    pub autostart_on_boot: bool,
    pub mcp_client_paths: McpClientPaths,
    pub mcp_merge_mode: McpMergeMode,
    pub mcp_backup_before_write: bool,
    pub deploy_targets: DeployTargetFlags,
    /// Optional: when omitted, current settings.release_repo is preserved.
    /// Lets older frontend builds save settings without resetting this field.
    #[serde(default)]
    pub release_repo: Option<String>,
    /// Sprint 21a (item D): optional — omitted by older frontends preserves the
    /// current value.
    #[serde(default)]
    pub auto_seed_on_deploy: Option<bool>,
    /// Sprint 21a (item F): Memory-view settings — all optional for older frontends.
    /// Sprint 21b: memory_recursive + memory_max_* dropped (crawl finds everything;
    /// caps are resident-side backstops); a frontend still sending them is ignored.
    #[serde(default)]
    pub experience_store_mode: Option<String>,
    #[serde(default)]
    pub memory_roots: Option<Vec<String>>,
    #[serde(default)]
    pub backup_retention: Option<u32>,
    /// Sprint 28f Stage 5: the resident's experience-store backup depth. A frontend that
    /// does not send it leaves the stored value alone; sending `Some(0)` is how the UI
    /// says "back to the resident's default", since the resident floors a real depth at 1.
    #[serde(default)]
    pub experience_backup_depth: Option<u32>,
    /// Sprint 28f Stage 6: the folder the resident exports accepted stories to. A frontend
    /// that does not send it leaves the stored value alone; sending an empty string is how
    /// the UI says "turn the export off", which is stored as an absent value.
    #[serde(default)]
    pub experience_stories_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct ProjectsFile {
    version: u32,
    projects: Vec<ProjectRecord>,
    /// Sprint 15 Stage 9: per-workspace resident-JVM bookkeeping
    /// (`(port, token)` pairs persisted across manager restarts).
    /// `#[serde(default)]` so v0.14.x-format projects.json files load
    /// without migration noise.
    #[serde(default)]
    workspaces: Vec<crate::resident::WorkspaceState>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyProjectRecord {
    id: String,
    name: String,
    project_path: String,
    javalens_jar_path: String,
    workspace_dir: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LegacyProjectsFile {
    version: Option<u32>,
    projects: Vec<LegacyProjectRecord>,
}

/// Core filesystem paths used by the application.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub state_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub projects_file: PathBuf,
    pub settings_file: PathBuf,
    pub runtime_state_file: PathBuf,
    pub default_data_root: PathBuf,
    pub log_dir: PathBuf,
}

/// The pre-rebrand application directory names, NEWEST FIRST. Sprint 16a
/// migrated `javalens-manager` -> `goja-studio`; Sprint 22b (the jawata
/// rebrand) adds the `goja-studio` -> `jawata-studio` hop. On first launch
/// the newest existing legacy dir is moved, so an existing user's
/// workspaces/settings survive every rebrand (a javalens-era install hops
/// straight to jawata-studio). These literals are migration code — they name
/// the old dirs they move (grep-contract exception class 3).
const LEGACY_APP_NAMES: &[&str] = &["goja-studio", "javalens-manager"];

/// Best-effort one-time move of the newest existing legacy app dir ->
/// `<base>/jawata-studio`. Logs on move/error; never blocks startup.
/// Never clobbers: if the new dir already exists, nothing moves.
fn migrate_legacy_app_dir(base: &Path, label: &str) {
    let new = base.join(APP_NAME);
    for legacy in LEGACY_APP_NAMES {
        let old = base.join(legacy);
        match migrate_dir_if_needed(&old, &new) {
            Ok(true) => {
                eprintln!(
                    "[jawata-studio] migrated {label} dir: {} -> {}",
                    old.display(),
                    new.display()
                );
                return;
            }
            Ok(false) => {}
            Err(e) => eprintln!(
                "[jawata-studio] WARN: could not migrate {label} dir {} -> {}: {e} (continuing with a fresh dir)",
                old.display(),
                new.display()
            ),
        }
    }
}

/// Sprint 17 (v1.2.1), extended by Sprint 22b: rewrite a persisted `data_root`
/// that still names a pre-rebrand app dir (`.../javalens-manager` or
/// `.../goja-studio`) to the jawata-studio equivalent. Only the dedicated
/// app-dir path segment is swapped (mid-path or trailing); any other value is
/// returned unchanged. Pairs with `migrate_legacy_app_dir`, which moved the
/// directory but left this persisted string untouched.
fn normalize_legacy_data_root(data_root: &str) -> String {
    let mut s = data_root.to_string();
    for legacy in LEGACY_APP_NAMES {
        let old_mid = format!("/{legacy}/");
        let new_mid = format!("/{APP_NAME}/");
        let old_end = format!("/{legacy}");
        let new_end = format!("/{APP_NAME}");
        s = s.replace(&old_mid, &new_mid);
        if s.ends_with(&old_end) {
            s.truncate(s.len() - old_end.len());
            s.push_str(&new_end);
        }
    }
    s
}

/// Rename `old` -> `new` iff `old` exists and `new` does not (never clobber).
/// Returns whether a move happened. Unit-tested with temp dirs.
fn migrate_dir_if_needed(old: &Path, new: &Path) -> std::io::Result<bool> {
    if old.exists() && !new.exists() {
        if let Some(parent) = new.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(old, new)?;
        Ok(true)
    } else {
        Ok(false)
    }
}

/// The operating system's state folder base (XDG, macOS, Windows), or None when it has none.
pub(crate) fn os_state_base() -> Option<PathBuf> {
    dirs::state_dir().or_else(dirs::data_local_dir)
}

/// The state folder base: the operating system's when it has one, else `home/.local/state`.
fn state_base_in(home: &Path, os_base: Option<PathBuf>) -> PathBuf {
    os_base.unwrap_or_else(|| home.join(".local").join("state"))
}

/// The studio's own state folder under the state base for a home and an operating-system base.
pub(crate) fn studio_state_dir(home: &Path, os_base: Option<PathBuf>) -> PathBuf {
    state_base_in(home, os_base).join(APP_NAME)
}

/// The folder under the studio's state folder that holds the hook programs.
pub(crate) fn claude_hooks_home(home: &Path, os_base: Option<PathBuf>) -> PathBuf {
    studio_state_dir(home, os_base).join("hooks")
}

impl AppPaths {
    pub fn detect() -> Result<Self, String> {
        let home_dir = dirs::home_dir().ok_or("Could not determine user home directory")?;
        let config_base = dirs::config_dir().unwrap_or_else(|| home_dir.join(".config"));
        let state_base = state_base_in(&home_dir, os_state_base());
        let cache_base = dirs::cache_dir().unwrap_or_else(|| home_dir.join(".cache"));

        // Sprint 16a rebrand: one-time dir migration BEFORE the new dirs are
        // created (ensure_dirs runs after detect), so existing data carries over.
        migrate_legacy_app_dir(&config_base, "config");
        migrate_legacy_app_dir(&state_base, "state");
        migrate_legacy_app_dir(&cache_base, "cache");

        let config_dir = config_base.join(APP_NAME);
        let state_dir = studio_state_dir(&home_dir, os_state_base());
        let cache_dir = cache_base.join(APP_NAME);

        Ok(Self {
            projects_file: config_dir.join(PROJECTS_FILE_NAME),
            settings_file: config_dir.join(SETTINGS_FILE_NAME),
            runtime_state_file: state_dir.join(RUNTIME_STATE_FILE_NAME),
            default_data_root: cache_dir.clone(),
            log_dir: state_dir.join("logs"),
            config_dir,
            state_dir,
            cache_dir,
        })
    }

    pub fn ensure_dirs(&self) -> Result<(), String> {
        for dir in [
            &self.config_dir,
            &self.state_dir,
            &self.cache_dir,
            &self.default_data_root,
            &self.log_dir,
        ] {
            fs::create_dir_all(dir)
                .map_err(|error| format!("failed to create {}: {error}", dir.display()))?;
        }

        Ok(())
    }

    pub fn bootstrap_status(&self) -> BootstrapStatus {
        BootstrapStatus {
            config_dir: display_path(&self.config_dir),
            state_dir: display_path(&self.state_dir),
            cache_dir: display_path(&self.cache_dir),
            projects_file: display_path(&self.projects_file),
            settings_file: display_path(&self.settings_file),
            runtime_state_file: display_path(&self.runtime_state_file),
            default_data_root: display_path(&self.default_data_root),
            log_dir: display_path(&self.log_dir),
            transport: "stdio".into(),
            health_strategy: "process-liveness-first".into(),
        }
    }
}

/// Thread-safe storage for application configuration and state.
pub struct ConfigStore {
    paths: AppPaths,
    projects: Mutex<ProjectsFile>,
    settings: Mutex<ManagerSettings>,
}

impl ConfigStore {
    pub fn new() -> Result<Self, String> {
        Self::from_paths(AppPaths::detect()?)
    }

    /// 28k Stage 20 (P20): the real store, loading and writing its files exactly as `new` does, over a folder the
    /// caller names instead of the user's own directories. It is how an end-to-end run reaches studio's settings
    /// without touching the real ones: every file lives under `dir`.
    pub fn in_directory(dir: &Path) -> Result<Self, String> {
        Self::from_paths(AppPaths {
            config_dir: dir.to_path_buf(),
            state_dir: dir.to_path_buf(),
            cache_dir: dir.to_path_buf(),
            projects_file: dir.join(PROJECTS_FILE_NAME),
            settings_file: dir.join(SETTINGS_FILE_NAME),
            runtime_state_file: dir.join(RUNTIME_STATE_FILE_NAME),
            default_data_root: dir.to_path_buf(),
            log_dir: dir.join("logs"),
        })
    }

    fn from_paths(paths: AppPaths) -> Result<Self, String> {
        paths.ensure_dirs()?;

        let projects = if paths.projects_file.exists() {
            read_projects(&paths.projects_file)?
        } else {
            let default = ProjectsFile {
                version: 1,
                projects: Vec::new(),
                workspaces: Vec::new(),
            };
            write_json(&paths.projects_file, &default)?;
            default
        };

        let settings = if paths.settings_file.exists() {
            read_settings(&paths.settings_file, &paths)?
        } else {
            let default = ManagerSettings::default_for_paths(&paths);
            write_json(&paths.settings_file, &default)?;
            default
        };
        // Sprint 21a (item E): the centralized backup area lives under the CONFIGURED
        // data root — publish it as soon as settings are known.
        crate::backups::set_backups_root(&settings.data_root);

        Ok(Self {
            paths,
            projects: Mutex::new(projects),
            settings: Mutex::new(settings),
        })
    }

    /// studio#45: a store over SUPPLIED paths, reachable from tests outside
    /// this module.
    ///
    /// `ConfigStore::new` detects the real user directories, so every test in
    /// the crate that needed one either lived in this module — where the
    /// private fields are in reach — or did without. Doing without is why a
    /// `ManagerService` could not be built in a test at all, and why a method
    /// whose job is to call two collaborators had nothing asserting it did:
    /// deleting the call that records the machine-level go-silent switch left
    /// 415 of 415 tests green.
    ///
    /// `#[cfg(test)]` because that is the truth about it — it exists so a test
    /// can assemble the real service over a temp directory, and shipping it
    /// would widen the crate's API for nobody.
    #[cfg(test)]
    pub(crate) fn over(dir: &Path) -> Self {
        let paths = AppPaths {
            config_dir: dir.to_path_buf(),
            state_dir: dir.to_path_buf(),
            cache_dir: dir.to_path_buf(),
            projects_file: dir.join("projects.json"),
            settings_file: dir.join("settings.json"),
            runtime_state_file: dir.join("runtime-state.json"),
            default_data_root: dir.to_path_buf(),
            log_dir: dir.join("logs"),
        };
        fs::create_dir_all(&paths.log_dir).expect("log dir");
        let mut settings = ManagerSettings::default_for_paths(&paths);
        // THE REAL CLIENT CONFIGS ARE UNREACHABLE FROM A TEST, and this is not
        // caution — it is a defect that happened.
        //
        // `default_for_paths` fills `mcp_client_paths` from
        // `detect_default_mcp_client_paths()`, which points at the USER'S OWN
        // files, and every deploy target defaults to enabled. So a service over
        // a temp directory that called `add_project` reached
        // `refresh_deployed_configs`, found the user's real configs carrying
        // managed entries, and DEPLOYED — rewriting six real client files with
        // servers derived from a temp workspace that ceases to exist when the
        // test ends.
        //
        // Measured on this machine before the fix: all six targets enabled,
        // all six real paths carrying managed entries. So the harness is
        // pointed inside `dir` AND every target is switched off — either alone
        // would do it today, and a future test that legitimately turns a target
        // on must not thereby acquire the user's home.
        let inside = |name: &str| McpClientPathEntry {
            auto_detected_path: None,
            manual_override_path: Some(display_path(&dir.join(name))),
            effective_path: Some(display_path(&dir.join(name))),
        };
        settings.mcp_client_paths = McpClientPaths {
            cursor: inside("client-cursor.json"),
            claude: inside("client-claude.json"),
            codex: inside("client-codex.toml"),
            copilot_cli: inside("client-copilot.json"),
            vscode: inside("client-vscode.json"),
            antigravity: inside("client-antigravity.json"),
        };
        settings.deploy_targets = DeployTargetFlags {
            cursor: false,
            claude: false,
            codex: false,
            copilot_cli: false,
            vscode: false,
            antigravity: false,
        };
        Self {
            settings: Mutex::new(settings),
            projects: Mutex::new(ProjectsFile {
                version: 1,
                projects: Vec::new(),
                workspaces: Vec::new(),
            }),
            paths,
        }
    }

    pub fn paths(&self) -> AppPaths {
        self.paths.clone()
    }

    pub fn bootstrap_status(&self) -> BootstrapStatus {
        self.paths.bootstrap_status()
    }

    pub fn list_projects(&self) -> Vec<ProjectRecord> {
        self.projects
            .lock()
            .expect("projects mutex poisoned")
            .projects
            .clone()
    }

    pub fn get_project(&self, project_id: &str) -> Option<ProjectRecord> {
        self.projects
            .lock()
            .expect("projects mutex poisoned")
            .projects
            .iter()
            .find(|project| project.id == project_id)
            .cloned()
    }

    pub fn add_project(&self, input: AddProjectInput) -> Result<ProjectRecord, String> {
        self.add_project_with_source_roots(input, SourceRoots::default())
    }

    /// Sprint 28k (contract S4): register a project together with the source folders it declares itself.
    pub fn add_project_with_source_roots(&self, input: AddProjectInput, source_roots: SourceRoots) -> Result<ProjectRecord, String> {
        validate_non_empty("name", &input.name)?;
        validate_non_empty("projectPath", &input.project_path)?;

        // Sprint 10 v0.10.4: workspace_name is the grouping identifier.
        // Empty input falls back to "workspace-default".
        let workspace_name = sanitize_workspace_name(&input.workspace_name);

        let project_slug = slugify(&input.name);
        let project_id = format!("{project_slug}-{}", current_timestamp_millis());

        let project = ProjectRecord {
            id: project_id,
            name: input.name.trim().to_string(),
            project_path: input.project_path.trim().to_string(),
            workspace_name,
            assigned_port: 0,
            source_roots,
        };

        let mut projects = self.projects.lock().expect("projects mutex poisoned");

        // 28hb-305 (his rule 2026-12-18): jawata workspaces are disjoint, a project belongs to one workspace. The places are compared as they
        // really are (a link, a `..` step, a trailing separator and the case a file system ignores do not make another place), and a project
        // inside or above a project of another workspace is refused; inside a project of its own workspace it is a module and allowed.
        let place = real_place(&project.project_path);
        for existing in &projects.projects {
            let held = real_place(&existing.project_path);
            if held == place {
                return Err(format!(
                    "A project with the same project path is already registered (in workspace {})",
                    existing.workspace_name
                ));
            }
            if existing.workspace_name != project.workspace_name && (place.starts_with(&held) || held.starts_with(&place)) {
                return Err(format!(
                    "The project path {} lies inside or above the project {} of workspace {}; jawata workspaces are disjoint, a project belongs to one workspace",
                    project.project_path, existing.project_path, existing.workspace_name
                ));
            }
        }

        projects.projects.push(project.clone());
        write_json(&self.paths.projects_file, &*projects)?;
        drop(projects);
        self.routes_changed();

        Ok(project)
    }

    /// Sprint 10 v0.10.4: move a project to a different workspace.
    /// Replaces the legacy `update_project_port` (port concept removed).
    pub fn set_project_workspace(
        &self,
        project_id: &str,
        workspace_name: String,
    ) -> Result<ProjectRecord, String> {
        let sanitized = sanitize_workspace_name(&workspace_name);
        let mut projects = self.projects.lock().expect("projects mutex poisoned");
        let project = projects
            .projects
            .iter_mut()
            .find(|project| project.id == project_id)
            .ok_or_else(|| format!("Unknown project id: {project_id}"))?;
        project.workspace_name = sanitized;
        let updated = project.clone();
        write_json(&self.paths.projects_file, &*projects)?;
        drop(projects);
        self.routes_changed();
        Ok(updated)
    }

    /// Sprint 10 v0.10.4: rename a project's human-readable name.
    /// Does NOT change `id`, `project_path`, or `workspace_name` —
    /// only the `name` field that the dashboard renders.
    pub fn rename_project(
        &self,
        project_id: &str,
        new_name: String,
    ) -> Result<ProjectRecord, String> {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return Err("Project name must not be empty".into());
        }
        let mut projects = self.projects.lock().expect("projects mutex poisoned");
        let project = projects
            .projects
            .iter_mut()
            .find(|p| p.id == project_id)
            .ok_or_else(|| format!("Unknown project id: {project_id}"))?;
        project.name = trimmed.to_string();
        let updated = project.clone();
        write_json(&self.paths.projects_file, &*projects)?;
        Ok(updated)
    }

    /// Sprint 10 v0.10.4: rename a workspace. Updates every ProjectRecord
    /// whose `workspace_name` matches `old_name` to `new_name`. The caller
    /// is responsible for moving the JDT data dir on disk and updating
    /// mcp.json (workspace name appears in the MCP service ID).
    pub fn rename_workspace(
        &self,
        old_name: &str,
        new_name: String,
    ) -> Result<usize, String> {
        let sanitized = sanitize_workspace_name(&new_name);
        if sanitized == old_name {
            return Ok(0);
        }
        let mut projects = self.projects.lock().expect("projects mutex poisoned");
        let mut count = 0usize;
        for project in projects.projects.iter_mut() {
            if project.workspace_name == old_name {
                project.workspace_name = sanitized.clone();
                count += 1;
            }
        }

        // Sprint 16 (bugs.md #11): migrate the resident (port, token) entry
        // in the same transaction so deployed endpoints stay valid across
        // the rename. If the target name already has allocated state, the
        // old name's entry is dropped instead — exactly one entry per
        // workspace, never a duplicate orphan.
        let target_has_state = projects
            .workspaces
            .iter()
            .any(|w| w.workspace_name == sanitized);
        let mut state_changed = false;
        if target_has_state {
            let before = projects.workspaces.len();
            projects.workspaces.retain(|w| w.workspace_name != old_name);
            state_changed = projects.workspaces.len() != before;
        } else if let Some(entry) = projects
            .workspaces
            .iter_mut()
            .find(|w| w.workspace_name == old_name)
        {
            entry.workspace_name = sanitized.clone();
            state_changed = true;
        }

        let changed = count > 0 || state_changed;
        if changed {
            write_json(&self.paths.projects_file, &*projects)?;
        }
        drop(projects);
        if changed {
            self.routes_changed();
        }
        Ok(count)
    }

    pub fn delete_project(&self, project_id: &str) -> Result<ProjectRecord, String> {
        let mut projects = self.projects.lock().expect("projects mutex poisoned");
        let index = projects
            .projects
            .iter()
            .position(|project| project.id == project_id)
            .ok_or_else(|| format!("Unknown project id: {project_id}"))?;
        let removed = projects.projects.remove(index);
        write_json(&self.paths.projects_file, &*projects)?;
        drop(projects);
        self.routes_changed();
        Ok(removed)
    }

    /// Sprint 10 v0.10.4: distinct workspace names currently in use across
    /// all loaded projects, sorted. Replaces the legacy `used_ports`.
    pub fn workspace_names_in_use(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .projects
            .lock()
            .expect("projects mutex poisoned")
            .projects
            .iter()
            .map(|project| project.workspace_name.clone())
            .filter(|name| !name.is_empty())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    // ===== Sprint 15 Stage 9: per-workspace resident-JVM state =====

    /// Returns the existing `(port, token)` for the workspace if one has
    /// been allocated, else `None`. Stage 10's `ResidentService::start`
    /// uses this to look up an already-assigned pair before deciding to
    /// allocate.
    pub fn get_workspace_state(
        &self,
        workspace_name: &str,
    ) -> Option<crate::resident::WorkspaceState> {
        self.projects
            .lock()
            .expect("projects mutex poisoned")
            .workspaces
            .iter()
            .find(|w| w.workspace_name == workspace_name)
            .cloned()
    }

    /// Returns every persisted workspace `(port, token)` pair. Used by the
    /// Stage 11 deploy writer to emit URL endpoints for ALL deployed
    /// workspaces and by the Stage 10 lifecycle to spawn residents on
    /// manager start.
    pub fn list_workspace_states(&self) -> Vec<crate::resident::WorkspaceState> {
        self.projects
            .lock()
            .expect("projects mutex poisoned")
            .workspaces
            .clone()
    }

    /// The projects and workspace states as the projects file holds them on disk at this moment (7d-arch-4b), for the routes file. It parses
    /// the file and nothing else: `read_projects` would migrate, prune and write the file back. None when the file is missing or does not parse.
    pub(crate) fn projects_and_states_on_disk(&self) -> Option<(Vec<ProjectRecord>, Vec<crate::resident::WorkspaceState>)> {
        let text = std::fs::read_to_string(&self.paths.projects_file).ok()?;
        let file: ProjectsFile = serde_json::from_str(&text).ok()?;
        Some((file.projects, file.workspaces))
    }

    /// Returns the existing state for `workspace_name`, allocating a
    /// fresh `(port, token)` and persisting if none exists yet. The
    /// allocator skips ports already taken by other workspaces AND
    /// probes that the candidate is currently bindable on `127.0.0.1`.
    pub fn get_or_allocate_workspace_state(
        &self,
        workspace_name: &str,
    ) -> Result<crate::resident::WorkspaceState, String> {
        let (state, allocated) = self.allocate_workspace_state(workspace_name)?;
        if allocated {
            self.routes_changed();
        }
        Ok(state)
    }

    /// The routes file is a projection of the projects and workspace states: written after each change of them (7d-arch-1). Called after
    /// the projects file was written and the projects mutex guard dropped, because the writer locks that mutex again.
    fn routes_changed(&self) {
        self.write_routes();
    }

    /// The body of `get_or_allocate_workspace_state`: the state, and whether this call allocated it. It does not write the routes file
    /// (the routes file's own writer allocates through it), and its mutex guard is dropped when it returns.
    pub(crate) fn allocate_workspace_state(
        &self,
        workspace_name: &str,
    ) -> Result<(crate::resident::WorkspaceState, bool), String> {
        let mut projects = self.projects.lock().expect("projects mutex poisoned");

        if let Some(existing) = projects
            .workspaces
            .iter()
            .find(|w| w.workspace_name == workspace_name)
        {
            return Ok((existing.clone(), false));
        }

        let taken: std::collections::HashSet<u16> = projects
            .workspaces
            .iter()
            .map(|w| w.resident_port)
            .collect();

        let allocator = crate::resident::PortAllocator::new();
        let port = allocator.allocate(&taken)?;
        let token = crate::resident::generate_token();
        let state =
            crate::resident::WorkspaceState::new(workspace_name.to_string(), port, token);

        projects.workspaces.push(state.clone());
        write_json(&self.paths.projects_file, &*projects)?;

        Ok((state, true))
    }

    /// Releases the persisted state for a workspace (e.g. after the last
    /// project in it is removed and the resident JVM is stopped). Frees
    /// the port for re-allocation. Returns the removed state, if any.
    pub fn release_workspace_state(
        &self,
        workspace_name: &str,
    ) -> Result<Option<crate::resident::WorkspaceState>, String> {
        let mut projects = self.projects.lock().expect("projects mutex poisoned");
        let index = projects
            .workspaces
            .iter()
            .position(|w| w.workspace_name == workspace_name);
        let Some(index) = index else {
            return Ok(None);
        };
        let removed = projects.workspaces.remove(index);
        write_json(&self.paths.projects_file, &*projects)?;
        drop(projects);
        self.routes_changed();
        Ok(Some(removed))
    }

    /// studio#29: turn the debug agent on or off for one workspace's resident.
    ///
    /// `debuggable: true` ALLOCATES a JDWP port from the debug range and stores
    /// it; `false` clears it. Storing the port is what makes the toggle
    /// meaningful — see `WorkspaceState::debug_port` — and allocating it here
    /// rather than at launch is what makes it STABLE, so a resident keeps the
    /// same port across restarts and a session attached to it survives one.
    ///
    /// The taken set is the other workspaces' DEBUG ports. Resident ports cannot
    /// collide with these because the two ranges are disjoint, which is why that
    /// is a fact about the constants rather than a check here.
    ///
    /// It takes effect at the workspace's NEXT start: a debug agent cannot be
    /// added to a running JVM — the very fact the issue measured — so nothing
    /// here restarts anything, and the caller is told which state it left.
    pub fn set_workspace_debuggable(
        &self,
        workspace_name: &str,
        debuggable: bool,
    ) -> Result<crate::resident::WorkspaceState, String> {
        let mut projects = self.projects.lock().expect("projects mutex poisoned");
        let taken: std::collections::HashSet<u16> = projects
            .workspaces
            .iter()
            .filter(|w| w.workspace_name != workspace_name)
            .filter_map(|w| w.debug_port)
            .collect();
        let Some(state) = projects
            .workspaces
            .iter_mut()
            .find(|w| w.workspace_name == workspace_name)
        else {
            return Err(format!("workspace '{workspace_name}' has no allocated state"));
        };
        match (debuggable, state.debug_port) {
            // Already in the asked-for state: keep the port it has rather than
            // allocating a second one, so turning the toggle on twice does not
            // move a port something may already be attached to.
            (true, Some(_)) | (false, None) => {}
            (true, None) => {
                let allocator = crate::resident::PortAllocator::with_range(
                    crate::resident::DEBUG_PORT_RANGE_START,
                    crate::resident::DEBUG_PORT_RANGE_END,
                );
                state.debug_port = Some(allocator.allocate(&taken)?);
            }
            (false, Some(_)) => state.debug_port = None,
        }
        let updated = state.clone();
        write_json(&self.paths.projects_file, &*projects)?;
        Ok(updated)
    }

    /// studio#28: set (or clear) a workspace's heap ceiling in megabytes.
    ///
    /// `None` clears the setting, which returns the workspace to
    /// [`crate::resident::DEFAULT_MAX_HEAP_MB`] rather than to unbounded —
    /// there is deliberately no way to ask for an unbounded resident from here,
    /// because that is the state this issue exists to remove.
    ///
    /// Takes effect on the workspace's NEXT start: a JVM's heap ceiling is
    /// fixed at launch and cannot be changed in a running process. The caller
    /// is responsible for telling the user that.
    pub fn set_workspace_max_heap(
        &self,
        workspace_name: &str,
        max_heap_mb: Option<u32>,
    ) -> Result<crate::resident::WorkspaceState, String> {
        if let Some(mb) = max_heap_mb {
            // A JVM refuses to start below roughly 2 MB, and anything under a
            // couple of hundred cannot hold a JDT workspace — failing here
            // beats a resident that dies at spawn with a stack trace.
            if mb < 256 {
                return Err(format!(
                    "A heap ceiling of {mb} MB is too small to load a Java workspace; \
                     use at least 256 MB, or clear the setting to take the \
                     {} MB default.",
                    crate::resident::DEFAULT_MAX_HEAP_MB
                ));
            }
        }

        let mut projects = self.projects.lock().expect("projects mutex poisoned");
        let Some(state) = projects
            .workspaces
            .iter_mut()
            .find(|w| w.workspace_name == workspace_name)
        else {
            return Err(format!("Unknown workspace '{workspace_name}'."));
        };
        state.max_heap_mb = max_heap_mb;
        let updated = state.clone();
        write_json(&self.paths.projects_file, &*projects)?;
        Ok(updated)
    }

    /// z35: set (or clear) a workspace's own plans folder. The text is trimmed;
    /// a blank text or `None` clears it, meaning no folder is declared.
    pub fn set_workspace_plans_folder(
        &self,
        workspace_name: &str,
        folder: Option<String>,
    ) -> Result<crate::resident::WorkspaceState, String> {
        let folder = folder
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());
        let mut projects = self.projects.lock().expect("projects mutex poisoned");
        let Some(state) = projects
            .workspaces
            .iter_mut()
            .find(|w| w.workspace_name == workspace_name)
        else {
            return Err(format!("Unknown workspace '{workspace_name}'."));
        };
        state.plans_folder = folder;
        let updated = state.clone();
        write_json(&self.paths.projects_file, &*projects)?;
        Ok(updated)
    }

    pub fn get_settings(&self) -> ManagerSettings {
        self.settings
            .lock()
            .expect("settings mutex poisoned")
            .clone()
    }

    pub fn update_settings(&self, input: UpdateSettingsInput) -> Result<ManagerSettings, String> {
        let mut settings = self.settings.lock().expect("settings mutex poisoned");
        settings.update_policy = input.update_policy;
        settings.auto_check_for_updates = input.auto_check_for_updates;

        if input.data_root.trim().is_empty() {
            return Err("Data root must not be empty".into());
        }
        settings.data_root = input.data_root.trim().to_string();
        crate::backups::set_backups_root(&settings.data_root);

        validate_runtime_source(&input.global_runtime_source)?;
        settings.global_runtime_source = input.global_runtime_source;
        settings.use_system_tray = input.use_system_tray;
        settings.autostart_on_boot = input.autostart_on_boot;
        settings.mcp_client_paths = sanitize_mcp_client_paths(input.mcp_client_paths);
        settings.mcp_merge_mode = input.mcp_merge_mode;
        settings.mcp_backup_before_write = input.mcp_backup_before_write;
        settings.deploy_targets = sanitize_deploy_target_flags(input.deploy_targets);
        if let Some(release_repo) = input.release_repo {
            settings.release_repo = sanitize_release_repo(release_repo)?;
        }
        if let Some(auto_seed) = input.auto_seed_on_deploy {
            settings.auto_seed_on_deploy = auto_seed;
        }
        if let Some(mode) = input.experience_store_mode {
            let trimmed = mode.trim();
            if !trimmed.is_empty() {
                settings.experience_store_mode = trimmed.to_string();
            }
        }
        if let Some(roots) = input.memory_roots {
            settings.memory_roots = roots
                .into_iter()
                .map(|root| root.trim().to_string())
                .filter(|root| !root.is_empty())
                .collect();
        }
        if let Some(depth) = input.experience_backup_depth {
            settings.experience_backup_depth = store_backup_depth(depth);
        }
        if let Some(dir) = input.experience_stories_dir {
            settings.experience_stories_dir = story_folder(dir);
        }
        if let Some(retention) = input.backup_retention {
            settings.backup_retention = retention.clamp(1, 500);
            crate::backups::set_backup_retention(settings.backup_retention as usize);
        }

        write_json(&self.paths.settings_file, &*settings)?;
        Ok(settings.clone())
    }

    /// Sprint 14 (v0.14.0): minimal setter for `autostart_on_boot`. The
    /// Tauri command also calls into tauri-plugin-autostart to
    /// reconcile OS-level state — this just persists the bool.
    pub fn set_autostart_on_boot(&self, enabled: bool) -> Result<ManagerSettings, String> {
        let mut settings = self.settings.lock().expect("settings mutex poisoned");
        settings.autostart_on_boot = enabled;
        write_json(&self.paths.settings_file, &*settings)?;
        Ok(settings.clone())
    }

    /// studio#22: record the go-silent switch. It is a fact about the MACHINE
    /// (Harald, 2026-08-18), so this file is where it LIVES; the per-workspace
    /// `state.json` the hook reads is a cache settled against this value, and a
    /// workspace that appears later reads it here rather than starting
    /// un-silenced.
    pub fn set_field_reminders_silenced(&self, silenced: bool) -> Result<ManagerSettings, String> {
        let mut settings = self.settings.lock().expect("settings mutex poisoned");
        settings.field_reminders_silenced = silenced;
        write_json(&self.paths.settings_file, &*settings)?;
        Ok(settings.clone())
    }

    pub fn redetect_mcp_client_paths(&self) -> Result<ManagerSettings, String> {
        let mut settings = self.settings.lock().expect("settings mutex poisoned");
        settings.mcp_client_paths = merge_detected_mcp_paths(settings.mcp_client_paths.clone());
        write_json(&self.paths.settings_file, &*settings)?;
        Ok(settings.clone())
    }

    /// 28k Stage 20: change the remembered Eclipse workspaces and nothing else, the whole read-merge-write under the
    /// settings lock. `merge` receives the list stored RIGHT NOW and returns the list to store; the file is written
    /// only when the list changed. The tray thread and the command thread both ask for the rows, so a merge made
    /// outside the lock would let one overwrite what the other just remembered.
    pub fn update_eclipse_workspaces<F>(&self, merge: F) -> Result<(), String>
    where
        F: FnOnce(&[crate::eclipse_notes::RememberedEclipseWorkspace]) -> Vec<crate::eclipse_notes::RememberedEclipseWorkspace>,
    {
        let mut guard = self.settings.lock().expect("settings mutex poisoned");
        let merged = merge(&guard.eclipse_workspaces);
        if merged == guard.eclipse_workspaces {
            return Ok(());
        }
        guard.eclipse_workspaces = merged;
        write_json(&self.paths.settings_file, &*guard)
    }

    /// The Eclipse workspaces the person asked studio to forget, by path.
    pub fn forgotten_eclipse_workspaces(&self) -> Vec<String> {
        self.settings.lock().expect("settings mutex poisoned").forgotten_eclipse_workspaces.clone()
    }

    /// Forget one Eclipse workspace: it leaves the remembered list and its path joins the forgotten ones, in one
    /// write under the settings lock.
    pub fn forget_eclipse_workspace(&self, path: &str) -> Result<(), String> {
        let mut guard = self.settings.lock().expect("settings mutex poisoned");
        guard.eclipse_workspaces.retain(|w| w.path != path);
        if !guard.forgotten_eclipse_workspaces.iter().any(|p| p == path) {
            guard.forgotten_eclipse_workspaces.push(path.to_string());
        }
        write_json(&self.paths.settings_file, &*guard)
    }

    pub fn write_settings(&self, settings: ManagerSettings) -> Result<ManagerSettings, String> {
        let mut guard = self.settings.lock().expect("settings mutex poisoned");
        *guard = settings.clone();
        write_json(&self.paths.settings_file, &settings)?;
        Ok(settings)
    }
}

/// The place of a project path as it really is: its real path when the folder exists, else its text with `.` and `..` steps and any trailing
/// separator resolved, so two spellings of one place compare equal (28hb-305).
fn real_place(path: &str) -> PathBuf {
    let text = Path::new(path.trim());
    std::fs::canonicalize(text).unwrap_or_else(|_| {
        let mut place = PathBuf::new();
        for part in text.components() {
            match part {
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    place.pop();
                }
                other => place.push(other.as_os_str()),
            }
        }
        place
    })
}

fn validate_non_empty(field_name: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("{field_name} must not be empty"));
    }

    Ok(())
}

fn validate_runtime_source(runtime_source: &RuntimeSource) -> Result<(), String> {
    match runtime_source {
        RuntimeSource::Managed => Ok(()),
        RuntimeSource::LocalJar { jar_path } => {
            validate_non_empty("Local JAWATA JAR path", jar_path)
        }
    }
}

/// Sprint 10 v0.10.4: sanitize a workspace name. Empty/whitespace input
/// becomes the special-case `"workspace-default"`; otherwise the input is
/// trimmed (no other transformation — workspace names are user-visible
/// labels and may contain spaces, dashes, etc. — slug-quality enforcement
/// happens at MCP-service-ID derivation time, not here).
pub fn sanitize_workspace_name(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        "workspace-default".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Validate and normalize a "<owner>/<repo>" GitHub release source string.
/// Empty input falls back to the default upstream repo.
fn sanitize_release_repo(input: String) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(default_release_repo());
    }
    if trimmed.matches('/').count() != 1
        || trimmed.starts_with('/')
        || trimmed.ends_with('/')
    {
        return Err(format!(
            "Custom repo must be of the form '<owner>/<repo>'; got '{trimmed}'"
        ));
    }
    Ok(trimmed.to_string())
}

/// Effective GitHub repo for the managed runtime release stream.
/// JAWATA_RELEASE_REPO env var wins over the per-user setting.
pub fn effective_release_repo(settings: &ManagerSettings) -> String {
    std::env::var("JAWATA_RELEASE_REPO")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| settings.release_repo.clone())
}

fn read_projects(path: &Path) -> Result<ProjectsFile, String> {
    let contents = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;

    if let Ok(mut projects) = serde_json::from_str::<ProjectsFile>(&contents) {
        // Sprint 10 v0.10.4 migration: derive workspace_name from the
        // legacy assigned_port for v0.10.3-format projects.json files.
        // Existing v0.10.4 records keep their workspace_name.
        let mut migrated = false;
        for project in projects.projects.iter_mut() {
            if project.workspace_name.trim().is_empty() {
                project.workspace_name = if project.assigned_port > 0 {
                    format!("workspace-{}", project.assigned_port)
                } else {
                    "workspace-default".to_string()
                };
                migrated = true;
            }
        }
        // Sprint 10 v0.10.4 cleanup: dedupe by project.id. Earlier
        // versions could occasionally end up with two records sharing
        // the same id after manual edits or migration corner cases. The
        // grouped Dashboard view keys its {#each} blocks by id and
        // Svelte fails hard on duplicate keys; deduplicating on read
        // keeps both the UI and the stored file clean. First occurrence
        // of an id wins.
        let dropped = dedupe_projects_by_id(&mut projects.projects);
        if dropped > 0 {
            migrated = true;
        }
        // Sprint 16 (bugs.md #11 migration): prune `workspaces[]` entries
        // that name no current workspace — (port, token) damage left by
        // pre-v0.16.0 rename/delete leaks. The file is backed up before
        // the first pruning writeback; a clean file is left untouched.
        let live_names: std::collections::HashSet<String> = projects
            .projects
            .iter()
            .map(|p| p.workspace_name.clone())
            .collect();
        // The studio's own engine has a persisted state but no project
        // record ("never stored"), so it is exempt from the prune.
        let own_engine = crate::door::OWN_ENGINE_NAME;
        let is_orphan = |name: &str| name != own_engine && !live_names.contains(name);
        let orphans: Vec<crate::resident::WorkspaceState> = projects
            .workspaces
            .iter()
            .filter(|w| is_orphan(w.workspace_name.as_str()))
            .cloned()
            .collect();
        if !orphans.is_empty() {
            // Sprint 21a (item E): backup goes to the centralized managed area.
            match crate::backups::backup_before_write(path) {
                Ok(_) => {
                    for orphan in &orphans {
                        eprintln!(
                            "[jawata-studio] pruning orphaned workspace state \
                             '{}' (port {}) — names no current workspace",
                            orphan.workspace_name, orphan.resident_port
                        );
                    }
                    projects
                        .workspaces
                        .retain(|w| !is_orphan(w.workspace_name.as_str()));
                    migrated = true;
                }
                Err(error) => {
                    // No backup → no prune. Keep the data; retry next load.
                    eprintln!(
                        "[jawata-studio] skipping orphan prune — centralized backup \
                         failed: {error}"
                    );
                }
            }
        }
        if migrated {
            // Best-effort writeback so the next read sees clean data.
            let _ = write_json(path, &projects);
        }
        return Ok(projects);
    }

    let legacy = serde_json::from_str::<LegacyProjectsFile>(&contents)
        .map_err(|error| format!("failed to parse {}: {error}", path.display()))?;
    let mut projects = ProjectsFile {
        version: legacy.version.unwrap_or(1),
        projects: legacy
            .projects
            .into_iter()
            .map(|legacy_project| ProjectRecord {
                id: legacy_project.id,
                name: legacy_project.name,
                project_path: legacy_project.project_path,
                workspace_name: "workspace-default".to_string(),
                assigned_port: 0,
                source_roots: SourceRoots::default(),
            })
            .collect(),
        // Legacy projects.json files predate Stage 9; resident state is
        // allocated lazily the first time a workspace is started.
        workspaces: Vec::new(),
    };
    dedupe_projects_by_id(&mut projects.projects);
    let _ = write_json(path, &projects);
    Ok(projects)
}

/// Sprint 10 v0.10.4: drop ProjectRecord entries whose `id` has already
/// been seen earlier in the slice. First occurrence wins. Returns the
/// number of entries removed.
fn dedupe_projects_by_id(projects: &mut Vec<ProjectRecord>) -> usize {
    let original_len = projects.len();
    let mut seen = std::collections::HashSet::new();
    projects.retain(|p| seen.insert(p.id.clone()));
    original_len - projects.len()
}

/// The shape version of `settings.json`, bumped when a stored value has to be
/// MIGRATED rather than merely defaulted.
///
/// D4: this field existed from v0.1 and nothing had ever read it — every write
/// put `1` there and no code asked. It is what a one-shot migration needs and
/// could not otherwise have: a value's own content cannot say whether it was
/// stored by an old build's default or chosen by the user, and those two must
/// end up in different places.
pub const SETTINGS_VERSION: u32 = 2;

fn read_settings(path: &Path, paths: &AppPaths) -> Result<ManagerSettings, String> {
    let contents = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;

    let mut settings: ManagerSettings = serde_json::from_str(&contents)
        .map_err(|error| format!("failed to parse {}: {error}", path.display()))?;
    if settings.data_root.trim().is_empty() {
        settings.data_root = display_path(&paths.default_data_root);
    }
    // Sprint 17 (v1.2.1): the rebrand's dir migration renamed
    // `<base>/javalens-manager` -> `<base>/jawata-studio`, but a settings.json
    // persisted by the pre-rebrand build holds the legacy absolute data_root
    // explicitly — and the empty-check above never rewrites a non-empty value,
    // so the managed runtime + workspaces stayed pinned to `.cache/javalens-manager`.
    // Normalize the legacy app-dir segment so data_root follows the rebrand.
    settings.data_root = normalize_legacy_data_root(&settings.data_root);
    // One-shot migration: settings.json files written by v0.10.0 carry the
    // legacy upstream repo as the default value. Now that the fork is the
    // shipped default, transparently rewrite that legacy value to the new
    // default so users get our source-resolution fixes without needing to
    // edit settings.json by hand. Explicit user choices (anything other
    // than the legacy default) are preserved.
    if LEGACY_DEFAULT_RELEASE_REPOS
        .iter()
        .any(|legacy| settings.release_repo == *legacy)
    {
        settings.release_repo = default_release_repo();
    }
    settings.mcp_client_paths = merge_detected_mcp_paths(settings.mcp_client_paths);
    // D4: A MIGRATION THAT IS NOT WRITTEN IS NOT A MIGRATION. It would run
    // again on the next boot, and the second run would overrule a user who
    // chose `Ask` in between — so the whole "once" property lives in this
    // write, not in the decision above it.
    //
    // It happens HERE rather than in the caller for the reason the other
    // rewrites in this function are here: this is where the file and its
    // parsed form are both in hand. Best effort — a settings file that cannot
    // be written is not a reason to refuse to start, and the migration simply
    // runs again next time.
    if migrate_settings_shape(&mut settings) {
        if let Err(error) = write_json(path, &settings) {
            eprintln!("[jawata-studio] settings migration not persisted: {error}");
        }
    }
    Ok(settings)
}

/// D4: bring a settings file written by an older build up to the current shape.
///
/// **The `ask` -> `always` migration.** v3.6.1 made `Always` the DEFAULT and
/// deliberately left existing files alone — *"an existing settings file keeps
/// whatever it stored"* — so automatic update became the real behaviour only
/// where nothing had been stored. Every install that predates it is still
/// asking, and the macOS dogfood is what that looks like: the studio knew about
/// a newer runtime and went on running the old one until somebody pressed a
/// button.
///
/// **Once, and the version is what makes it once.** `Ask` is both the value an
/// old build stored by default and a value a user may legitimately choose, and
/// nothing in the value itself tells them apart — so re-deciding it on every
/// boot would silently overrule a user who chose `Ask` after the migration.
/// A file at the current version is never touched again, which is exactly the
/// difference between a migration and a policy.
/// Returns whether anything changed, which is what decides the write-back.
fn migrate_settings_shape(settings: &mut ManagerSettings) -> bool {
    if settings.version >= SETTINGS_VERSION {
        return false;
    }
    if settings.update_policy == UpdatePolicy::Ask {
        settings.update_policy = UpdatePolicy::Always;
    }
    settings.version = SETTINGS_VERSION;
    true
}

fn detect_default_mcp_client_paths() -> McpClientPaths {
    let home = dirs::home_dir();
    let detect = |candidates: &[PathBuf]| -> Option<String> {
        candidates
            .iter()
            .find(|path| path.exists())
            .map(|path| display_path(path))
            .or_else(|| candidates.first().map(|path| display_path(path)))
    };

    let build = |parts: &[&str]| -> Option<PathBuf> {
        home.as_ref()
            .map(|h| parts.iter().fold(h.clone(), |acc, part| acc.join(part)))
    };

    // Sprint 16.1 (bugs.md #17): Claude Desktop stores its config under the
    // OS config dir — `%APPDATA%` on Windows, `~/Library/Application Support`
    // on macOS, `~/.config` on Linux — so use config_dir, not home.
    let config_dir = dirs::config_dir();
    let build_config = |parts: &[&str]| -> Option<PathBuf> {
        config_dir
            .as_ref()
            .map(|c| parts.iter().fold(c.clone(), |acc, part| acc.join(part)))
    };

    let cursor_candidates: Vec<PathBuf> = [
        [".cursor", "mcp.json"].as_slice(),
        [".config", "Cursor", "mcp.json"].as_slice(),
    ]
    .iter()
    .filter_map(|parts| build(parts))
    .collect();

    // Sprint 16.1 (bugs.md #18): Claude Code reads its global MCP servers
    // from `~/.claude.json` (= `%USERPROFILE%\.claude.json` on Windows).
    // `~/.claude/mcp.json` is not a real Claude Code path — it was the
    // first candidate, so a fresh box where `.claude.json` didn't exist
    // yet fell back to it and the entry was written where Claude never
    // reads. `.claude.json` now leads.
    let claude_candidates: Vec<PathBuf> = [
        [".claude.json"].as_slice(),
        [".claude", "mcp.json"].as_slice(),
    ]
    .iter()
    .filter_map(|parts| build(parts))
    .collect();

    // Sprint 28a (D1, jawata-studio#9). MEASURED 2026-08-15 from IntelliJ's own
    // "New MCP Server" dialog, which states in the dialog itself:
    //
    //     Configuration will be saved in '~/.ai/mcp/mcp.json'
    //
    // That path is UNVERSIONED and PRODUCT-INDEPENDENT — one file for every
    // JetBrains IDE, which is why it does not need the newest-of-six version
    // resolution the per-product config dirs would have forced. It is ordinary
    // JSON under `mcpServers`, so it needs no new dialect either.
    //
    // What it replaces was never read by anything: `~/.config/JetBrains/
    // IntelliJIdea/mcp.json`, an unversioned directory studio created and then
    // wrote into alone, while the real product config dirs are versioned
    // (IntelliJIdea2026.2, …). The deploy reported success the whole time.
    //
    // This is the channel JetBrains' OWN assistants read — Junie and the one
    // branded "AI Assistant". Agents that IntelliJ merely hosts (Claude Code,
    // Cursor, Copilot) bring their own settings file and already had jawata
    // through those adapters; this is what they never covered.

    // Sprint 28a (D1). Each of the three paths below was MEASURED on
    // 2026-08-15 by making the client's own tooling write a config in a
    // sandboxed HOME, never recalled:
    //
    //   codex        `codex mcp add --url …`  -> ~/.codex/config.toml
    //   copilot_cli  `copilot mcp --help`     -> ~/.copilot/mcp-config.json
    //   vscode       `code --add-mcp …`       -> <user-data>/User/mcp.json
    //
    // Codex and Copilot key off the HOME dir on every platform. VS Code keys
    // off the OS CONFIG dir — `~/.config` on Linux, `~/Library/Application
    // Support` on macOS, `%APPDATA%` on Windows — which is exactly what
    // `dirs::config_dir()` returns, so `build_config` is right on all three
    // and a home-relative path would have been wrong on two of them.
    let codex_candidates: Vec<PathBuf> = [[".codex", "config.toml"].as_slice()]
        .iter()
        .filter_map(|parts| build(parts))
        .collect();

    let copilot_cli_candidates: Vec<PathBuf> = [[".copilot", "mcp-config.json"].as_slice()]
        .iter()
        .filter_map(|parts| build(parts))
        .collect();

    let vscode_candidates: Vec<PathBuf> = [["Code", "User", "mcp.json"].as_slice()]
        .iter()
        .filter_map(|parts| build_config(parts))
        .collect();

    // Antigravity's command-line tool loads MCP servers from this one global file for every project (its official MCP page, read 2026-11-23;
    // the global file itself was not exercised). Measured on agy 1.5.15 with the same entry format in a workspace's own `.agents/mcp_config.json`:
    // 51, 101 and 153 tools registered from stdio servers and calls past the 100th reached the server; and an HTTP `serverUrl` entry with an
    // `Authorization` header was reached, with the header on every request (initialize, tools/list and a tool call).
    let antigravity_candidates: Vec<PathBuf> = [[".gemini", "config", "mcp_config.json"].as_slice()]
        .iter()
        .filter_map(|parts| build(parts))
        .collect();

    let make_entry = |candidates: &[PathBuf]| McpClientPathEntry {
        auto_detected_path: detect(candidates),
        manual_override_path: None,
        effective_path: detect(candidates),
    };

    McpClientPaths {
        cursor: make_entry(&cursor_candidates),
        claude: make_entry(&claude_candidates),
        codex: make_entry(&codex_candidates),
        copilot_cli: make_entry(&copilot_cli_candidates),
        vscode: make_entry(&vscode_candidates),
        antigravity: make_entry(&antigravity_candidates),
    }
}

fn merge_detected_mcp_paths(paths: McpClientPaths) -> McpClientPaths {
    let defaults = detect_default_mcp_client_paths();
    McpClientPaths {
        cursor: merge_mcp_path_entry(paths.cursor, defaults.cursor),
        claude: merge_mcp_path_entry(paths.claude, defaults.claude),
        codex: merge_mcp_path_entry(paths.codex, defaults.codex),
        copilot_cli: merge_mcp_path_entry(paths.copilot_cli, defaults.copilot_cli),
        vscode: merge_mcp_path_entry(paths.vscode, defaults.vscode),
        antigravity: merge_mcp_path_entry(paths.antigravity, defaults.antigravity),
    }
}

fn merge_mcp_path_entry(
    mut current: McpClientPathEntry,
    detected: McpClientPathEntry,
) -> McpClientPathEntry {
    current.auto_detected_path = detected.auto_detected_path;
    let manual = current
        .manual_override_path
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned);
    current.manual_override_path = manual.clone();
    current.effective_path = manual.or_else(|| current.auto_detected_path.clone());
    current
}

fn sanitize_mcp_client_paths(paths: McpClientPaths) -> McpClientPaths {
    merge_detected_mcp_paths(paths)
}

fn sanitize_deploy_target_flags(flags: DeployTargetFlags) -> DeployTargetFlags {
    flags
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    // Sprint 21a (item E): centralized backup — no .json.bak.* beside the file.
    if let Err(error) = crate::backups::backup_before_write(path) {
        eprintln!(
            "Warning: failed to create backup of {}: {error}",
            path.display()
        );
    }

    let json = serde_json::to_string_pretty(value)
        .map_err(|error| format!("failed to serialize {}: {error}", path.display()))?;
    fs::write(path, format!("{json}\n"))
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

pub(crate) fn current_timestamp_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time went backwards")
        .as_millis()
}

/// Returns the current UNIX timestamp in milliseconds as a string.
pub fn current_timestamp_string() -> String {
    current_timestamp_millis().to_string()
}

/// Converts a path to a string, using lossy conversion if necessary.
pub fn display_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn slugify(value: &str) -> String {
    let mut slug = String::new();
    let mut last_was_dash = false;

    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
            last_was_dash = false;
        } else if !last_was_dash {
            slug.push('-');
            last_was_dash = true;
        }
    }

    let slug = slug.trim_matches('-');

    if slug.is_empty() {
        "project".into()
    } else {
        slug.into()
    }
}

/// Sprint 28a (D1, R13a) — **deploy-resolves-here.**
///
/// The four no-clobber tests each client ships take the settings-file path as
/// a PARAMETER. That makes them portable and it makes them blind: they prove
/// the merge and remove logic and say nothing about *which directory a deploy
/// resolves to*, which is the only part that varies by operating system and is
/// exactly where a clobber bug lives — a path that resolves somewhere wrong
/// writes a perfectly-merged file into a folder no client reads.
///
/// So these run the REAL resolver, [`detect_default_mcp_client_paths`], and
/// assert the shape it produces for the operating system the test is running
/// on. They are worth little on one machine and a great deal across five: the
/// filtered step in `release.yml` runs exactly this module on all five release
/// targets, which is the first time any of these paths is checked anywhere but
/// Linux.
#[cfg(test)]
mod deploy_resolves_here {
    use super::*;

    /// The resolved path for a client, as the deploy would use it.
    fn resolved(pick: fn(&McpClientPaths) -> &McpClientPathEntry) -> String {
        let paths = detect_default_mcp_client_paths();
        pick(&paths)
            .effective_path
            .clone()
            .unwrap_or_else(|| panic!("no path resolved — this assertion did not run"))
    }

    /// Assert a resolved path ends with the platform-correct segments, joined
    /// with THIS platform's separator. Comparing segment-wise rather than by
    /// substring is deliberate: a hardcoded `/` would pass on Linux and macOS
    /// and quietly never match on Windows, which is the platform the check
    /// exists for.
    fn assert_ends_with(actual: &str, segments: &[&str], client: &str) {
        let expected = segments.join(std::path::MAIN_SEPARATOR_STR);
        assert!(
            actual.ends_with(&expected),
            "{client}: deploy resolves to {actual:?}, which does not end with \
             {expected:?} on {}. A merge-perfect write into the wrong directory \
             is a deploy that reports success and changes nothing.",
            std::env::consts::OS
        );
    }

    /// Codex and Copilot key off the HOME dir on every platform, so their
    /// expectation is the same everywhere and the check is that they are
    /// ABSOLUTE and correctly suffixed.
    #[test]
    fn codex_resolves_to_the_codex_home_toml() {
        let path = resolved(|p| &p.codex);
        assert_ends_with(&path, &[".codex", "config.toml"], "codex");
        assert!(
            std::path::Path::new(&path).is_absolute(),
            "codex: {path:?} is not absolute — a relative deploy target lands \
             wherever the process happens to be running"
        );
    }

    #[test]
    fn copilot_cli_resolves_to_the_path_its_own_cli_names() {
        // `copilot mcp --help` names `~/.copilot/mcp-config.json` as the User
        // configuration source. Measured 2026-08-15.
        let path = resolved(|p| &p.copilot_cli);
        assert_ends_with(&path, &[".copilot", "mcp-config.json"], "copilot_cli");
        assert!(std::path::Path::new(&path).is_absolute(), "{path:?}");
    }

    /// VS Code is the one that genuinely differs by platform, so it gets a
    /// per-platform expectation rather than a shared suffix. `dirs::config_dir`
    /// returns `~/.config` on Linux, `~/Library/Application Support` on macOS
    /// and `%APPDATA%` on Windows — which is why this uses the config dir and
    /// not the home dir, and why getting it wrong would be invisible here.
    #[test]
    fn vscode_resolves_under_this_platforms_config_dir() {
        let path = resolved(|p| &p.vscode);
        assert_ends_with(&path, &["Code", "User", "mcp.json"], "vscode");

        let config_dir = dirs::config_dir().expect("no config dir on this platform");
        assert!(
            path.starts_with(&display_path(&config_dir)),
            "vscode: {path:?} is not under this platform's config dir \
             ({}). On macOS that is ~/Library/Application Support and on \
             Windows %APPDATA% — a home-relative path would be wrong on both.",
            display_path(&config_dir)
        );
    }

    // claude_desktop's row was here until 2026-08-16 — removed with the client
    // (the four-client ruling: "not antigravity nor claude for mac"). VS Code's
    // test now carries the config-dir-vs-home assertion this one pioneered.

    /// EVERY roster client's resolved path, pinned by expected suffix.
    ///
    /// This replaces an `is_absolute()`-only loop that called itself "the
    /// anti-vacuity clause" and was not one. The C2 audit proved it by
    /// mutation: it replaced IntelliJ's candidate list with
    /// `[".totally-wrong-dir", "nope.json"]`, re-ran the suite, and got **314
    /// passed, 0 failed** — the whole module stayed green while a shipped
    /// client pointed at a directory nothing will ever read. The named tests
    /// above covered the four clients already known to be right and none of
    /// the ones that might be wrong.
    ///
    /// A table pins BELIEF, which is the most a test can do here: it cannot
    /// know where a client truly reads, but it makes a change to our answer
    /// visible instead of silent. Where the belief is itself in doubt, the row
    /// says so and names the issue rather than pretending.
    #[test]
    fn every_roster_client_resolves_to_its_expected_shape() {
        let paths = detect_default_mcp_client_paths();
        let expected: [(&str, &McpClientPathEntry, &[&str]); 6] = [
            ("antigravity", &paths.antigravity, &[".gemini", "config", "mcp_config.json"]),
            ("cursor", &paths.cursor, &[".cursor", "mcp.json"]),
            ("claude", &paths.claude, &[".claude.json"]),
            ("codex", &paths.codex, &[".codex", "config.toml"]),
            (
                "copilot_cli",
                &paths.copilot_cli,
                &[".copilot", "mcp-config.json"],
            ),
            ("vscode", &paths.vscode, &["Code", "User", "mcp.json"]),
        ];
        assert_eq!(
            expected.len(),
            crate::client_dialect::CLIENTS.len(),
            "a client joined the deploy roster without a path expectation here — \
             which is how one ships pointing at a directory nothing reads"
        );
        for (client, entry, segments) in expected {
            let path = entry
                .effective_path
                .as_deref()
                .unwrap_or_else(|| panic!("{client}: resolves to nothing at all"));
            assert!(
                std::path::Path::new(path).is_absolute(),
                "{client}: {path:?} is not absolute"
            );
            assert_ends_with(path, segments, client);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_state_dir_for_a_stand_in_home_is_under_local_state() {
        let home = Path::new("/tmp/standin-home");
        assert_eq!(
            studio_state_dir(home, None),
            PathBuf::from("/tmp/standin-home/.local/state/jawata-studio")
        );
    }

    #[test]
    fn studio_state_dir_keeps_the_operating_system_base_when_given() {
        let home = Path::new("/tmp/standin-home");
        assert_eq!(
            studio_state_dir(home, Some(PathBuf::from("/tmp/xdg-state"))),
            PathBuf::from("/tmp/xdg-state/jawata-studio")
        );
    }

    #[test]
    fn claude_hooks_home_is_hooks_under_the_state_dir_and_names_no_claude() {
        let home = Path::new("/tmp/standin-home");
        let hooks = claude_hooks_home(home, None);
        assert_eq!(
            hooks,
            PathBuf::from("/tmp/standin-home/.local/state/jawata-studio/hooks")
        );
        assert!(!hooks.to_string_lossy().contains(".claude"));
    }

    #[test]
    fn settings_json_with_removed_sprint21a_keys_still_loads() {
        // Sprint 21b: memory_recursive + memory_max_* left ManagerSettings; config files
        // written by v2.1.0 still carry the keys — serde must ignore them, not fail.
        let paths = AppPaths {
            config_dir: PathBuf::from("/tmp/config"),
            state_dir: PathBuf::from("/tmp/state"),
            cache_dir: PathBuf::from("/tmp/cache"),
            projects_file: PathBuf::from("/tmp/config/projects.json"),
            settings_file: PathBuf::from("/tmp/config/settings.json"),
            runtime_state_file: PathBuf::from("/tmp/state/runtime-state.json"),
            default_data_root: PathBuf::from("/tmp/cache/jawata-studio"),
            log_dir: PathBuf::from("/tmp/state/logs"),
        };
        let mut v = serde_json::to_value(ManagerSettings::default_for_paths(&paths)).unwrap();
        v["memoryRecursive"] = serde_json::json!(true);
        v["memoryMaxDepth"] = serde_json::json!(5);
        v["memoryMaxFiles"] = serde_json::json!(200);
        v["memoryMaxBytes"] = serde_json::json!(2_000_000);
        let parsed: ManagerSettings =
            serde_json::from_value(v).expect("stale v2.1.0 keys are ignored");
        assert_eq!(parsed.backup_retention, default_backup_retention());
    }

    #[test]
    fn an_old_settings_file_with_plans_folder_still_loads() {
        // z35: the plans folder left ManagerSettings (it is declared per workspace now); a settings file written before that still carries
        // "plansFolder" — serde must ignore the key, not fail, and the value must not come back out.
        let dir = unique_tempdir("old-plans-folder");
        let paths = paths_in(&dir);
        let mut v = serde_json::to_value(ManagerSettings::default_for_paths(&paths)).unwrap();
        v["plansFolder"] = serde_json::json!("/home/x/jawata-plans");

        let parsed: ManagerSettings =
            serde_json::from_value(v.clone()).expect("the old plansFolder key is ignored");
        assert_eq!(parsed.backup_retention, default_backup_retention());

        write_json(&paths.settings_file, &v).expect("write the old-shaped settings file");
        let settings = read_settings(&paths.settings_file, &paths)
            .expect("an old settings file with plansFolder is read without error");
        let serialised = serde_json::to_string(&settings).unwrap();
        assert!(
            !serialised.contains("plansFolder"),
            "the old key does not come back on the read settings: {serialised}"
        );
        assert!(
            !serialised.contains("/home/x/jawata-plans"),
            "the old folder text does not come back on the read settings: {serialised}"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_jar_runtime_source_deserializes_frontend_camelcase_payload() {
        // Regression (jawata Stage-8 dogfood): the frontend saves the local-JAR
        // source as {"kind":"localJar","jarPath":"..."} (camelCase). Before the
        // explicit field rename, serde looked for snake_case `jar_path` and
        // `update_settings` failed with `missing field jar_path`, making the
        // local-JAR runtime unselectable.
        let json = serde_json::json!({ "kind": "localJar", "jarPath": "/tools/jawata/jawata.jar" });
        let parsed: RuntimeSource =
            serde_json::from_value(json).expect("frontend camelCase jarPath must deserialize");
        match parsed {
            RuntimeSource::LocalJar { jar_path } => {
                assert_eq!(jar_path, "/tools/jawata/jawata.jar")
            }
            other => panic!("expected LocalJar, got {other:?}"),
        }
    }

    #[test]
    fn local_jar_runtime_source_round_trips_as_camelcase() {
        // Serialize must emit the SAME wire name the frontend reads back.
        let src = RuntimeSource::LocalJar { jar_path: "/x/jawata.jar".into() };
        let v = serde_json::to_value(&src).unwrap();
        assert_eq!(v["jarPath"], serde_json::json!("/x/jawata.jar"));
        assert!(v.get("jar_path").is_none(), "must not emit snake_case jar_path");
    }

    #[test]
    fn slugify_normalizes_display_names() {
        assert_eq!(slugify("Example Service"), "example-service");
        assert_eq!(slugify("Repo::Manager"), "repo-manager");
        assert_eq!(slugify("###"), "project");
    }

    #[test]
    fn normalize_legacy_data_root_swaps_app_dir() {
        // trailing legacy segment -> jawata-studio (the live bug)
        assert_eq!(
            normalize_legacy_data_root("/home/harald/.cache/javalens-manager"),
            "/home/harald/.cache/jawata-studio"
        );
        // mid-path legacy segment
        assert_eq!(
            normalize_legacy_data_root("/home/harald/.cache/javalens-manager/tools"),
            "/home/harald/.cache/jawata-studio/tools"
        );
        // already migrated -> unchanged
        assert_eq!(
            normalize_legacy_data_root("/home/harald/.cache/jawata-studio"),
            "/home/harald/.cache/jawata-studio"
        );
        // unrelated path -> unchanged
        assert_eq!(normalize_legacy_data_root("/opt/custom/data"), "/opt/custom/data");
    }

    #[test]
    fn bootstrap_status_uses_stdio_transport() {
        let paths = AppPaths {
            config_dir: PathBuf::from("/tmp/config"),
            state_dir: PathBuf::from("/tmp/state"),
            cache_dir: PathBuf::from("/tmp/cache"),
            projects_file: PathBuf::from("/tmp/config/projects.json"),
            settings_file: PathBuf::from("/tmp/config/settings.json"),
            runtime_state_file: PathBuf::from("/tmp/state/runtime-state.json"),
            default_data_root: PathBuf::from("/tmp/cache/jawata-studio"),
            log_dir: PathBuf::from("/tmp/state/logs"),
        };

        let bootstrap = paths.bootstrap_status();
        assert_eq!(bootstrap.transport, "stdio");
        assert_eq!(bootstrap.health_strategy, "process-liveness-first");
        assert!(bootstrap.settings_file.ends_with("settings.json"));
        assert!(bootstrap.default_data_root.ends_with("jawata-studio"));
    }

    #[test]
    fn legacy_project_shape_is_upgraded_to_local_runtime_source() {
        let legacy = r#"{
          "version": 1,
          "projects": [
            {
              "id": "legacy-1",
              "name": "Legacy",
              "projectPath": "/tmp/project",
              "javalensJarPath": "/tmp/jawata.jar",
              "workspaceDir": "/tmp/workspace"
            }
          ]
        }"#;

        let path = PathBuf::from("/tmp/legacy-projects.json");
        fs::write(&path, legacy).expect("failed to write test file");
        let parsed = read_projects(&path).expect("failed to parse legacy projects");
        let _ = fs::remove_file(&path);

        assert_eq!(parsed.projects.len(), 1);
        assert_eq!(parsed.projects[0].id, "legacy-1");
    }

    #[test]
    fn settings_defaults_use_ask_policy_and_auto_checks() {
        let paths = AppPaths {
            config_dir: PathBuf::from("/tmp/config"),
            state_dir: PathBuf::from("/tmp/state"),
            cache_dir: PathBuf::from("/tmp/cache"),
            projects_file: PathBuf::from("/tmp/config/projects.json"),
            settings_file: PathBuf::from("/tmp/config/settings.json"),
            runtime_state_file: PathBuf::from("/tmp/state/runtime-state.json"),
            default_data_root: PathBuf::from("/tmp/cache/jawata-studio"),
            log_dir: PathBuf::from("/tmp/state/logs"),
        };

        let settings = ManagerSettings::default_for_paths(&paths);
        // Sprint 28 (v3.6.1): was Ask. A fresh install now installs the newest
        // runtime rather than recording its version and standing still — the
        // macOS dogfood found Studio holding "latest = 3.6.2" beside an older
        // running runtime.
        assert_eq!(settings.update_policy, UpdatePolicy::Always);
        assert!(settings.auto_check_for_updates);
        assert_eq!(settings.data_root, "/tmp/cache/jawata-studio");
    }

    // ============================================================
    // Sprint 10 v0.10.4: workspace_name + migration tests.
    // ============================================================


    /// Returns a unique tempdir path per call, so concurrent tests don't
    /// step on each other's projects.json / settings.json files.
    fn unique_tempdir(label: &str) -> TestDir {
        TestDir::new(&format!("jawata-studio-test-{label}"))
    }

    fn paths_in(dir: &Path) -> AppPaths {
        let p = AppPaths {
            config_dir: dir.to_path_buf(),
            state_dir: dir.to_path_buf(),
            cache_dir: dir.to_path_buf(),
            projects_file: dir.join("projects.json"),
            settings_file: dir.join("settings.json"),
            runtime_state_file: dir.join("runtime-state.json"),
            default_data_root: dir.to_path_buf(),
            log_dir: dir.join("logs"),
        };
        fs::create_dir_all(&p.log_dir).unwrap();
        p
    }

    #[test]
    fn migrate_dir_if_needed_moves_only_when_target_absent() {
        let root = unique_tempdir("rebrand-migrate");

        // Branch 1: old present, new absent -> move (data carries over).
        let old1 = root.join("c1").join(LEGACY_APP_NAMES[1]);
        let new1 = root.join("c1").join(APP_NAME);
        fs::create_dir_all(old1.join("workspaces")).unwrap();
        fs::write(old1.join("settings.json"), b"{}").unwrap();
        assert!(migrate_dir_if_needed(&old1, &new1).unwrap(), "should move");
        assert!(new1.join("settings.json").exists(), "settings carried over");
        assert!(new1.join("workspaces").is_dir(), "subdirs carried over");
        assert!(!old1.exists(), "old dir moved away");

        // Branch 2: new already present -> no clobber, no move.
        let old2 = root.join("c2").join(LEGACY_APP_NAMES[1]);
        let new2 = root.join("c2").join(APP_NAME);
        fs::create_dir_all(&old2).unwrap();
        fs::create_dir_all(&new2).unwrap();
        fs::write(new2.join("keep.txt"), b"new").unwrap();
        assert!(!migrate_dir_if_needed(&old2, &new2).unwrap(), "must not move");
        assert!(old2.exists(), "old left intact for manual review");
        assert_eq!(fs::read(new2.join("keep.txt")).unwrap(), b"new", "new untouched");

        // Branch 3: both absent -> noop, fresh start.
        let old3 = root.join("c3").join(LEGACY_APP_NAMES[1]);
        let new3 = root.join("c3").join(APP_NAME);
        assert!(!migrate_dir_if_needed(&old3, &new3).unwrap(), "nothing to move");
        assert!(!new3.exists(), "no dir conjured");
    }

    /// Sprint 22b: the legacy chain — a goja-studio dir (the newest legacy
    /// generation) is preferred over a javalens-manager one; a javalens-era
    /// install with no goja hop still lands on jawata-studio directly.
    #[test]
    fn migrate_legacy_app_dir_prefers_newest_generation() {
        let root = unique_tempdir("rebrand-chain");

        // goja-studio + javalens-manager both present -> goja-studio moves,
        // javalens left in place (never clobber, one move only).
        let base1 = root.join("b1");
        fs::create_dir_all(base1.join("goja-studio")).unwrap();
        fs::write(base1.join("goja-studio").join("settings.json"), b"{\"g\":1}").unwrap();
        fs::create_dir_all(base1.join("javalens-manager")).unwrap();
        migrate_legacy_app_dir(&base1, "test");
        assert_eq!(
            fs::read(base1.join(APP_NAME).join("settings.json")).unwrap(),
            b"{\"g\":1}",
            "goja-studio generation carried over"
        );
        assert!(base1.join("javalens-manager").exists(), "older generation untouched");
        assert!(!base1.join("goja-studio").exists(), "goja dir moved away");

        // Only javalens-manager present -> hops straight to jawata-studio.
        let base2 = root.join("b2");
        fs::create_dir_all(base2.join("javalens-manager")).unwrap();
        fs::write(base2.join("javalens-manager").join("settings.json"), b"{\"j\":1}").unwrap();
        migrate_legacy_app_dir(&base2, "test");
        assert_eq!(
            fs::read(base2.join(APP_NAME).join("settings.json")).unwrap(),
            b"{\"j\":1}",
            "javalens-era install migrates directly"
        );

        // jawata-studio already present -> nothing moves (never clobber).
        let base3 = root.join("b3");
        fs::create_dir_all(base3.join(APP_NAME)).unwrap();
        fs::write(base3.join(APP_NAME).join("keep.txt"), b"new").unwrap();
        fs::create_dir_all(base3.join("goja-studio")).unwrap();
        migrate_legacy_app_dir(&base3, "test");
        assert!(base3.join("goja-studio").exists(), "legacy left for manual review");
        assert_eq!(fs::read(base3.join(APP_NAME).join("keep.txt")).unwrap(), b"new");
    }

    /// Sprint 22b: persisted data_root strings naming EITHER legacy generation
    /// normalize to the jawata-studio path.
    #[test]
    fn normalize_legacy_data_root_handles_both_generations() {
        assert_eq!(
            normalize_legacy_data_root("/home/x/.cache/goja-studio/workspaces"),
            "/home/x/.cache/jawata-studio/workspaces"
        );
        assert_eq!(
            normalize_legacy_data_root("/home/x/.cache/goja-studio"),
            "/home/x/.cache/jawata-studio"
        );
        assert_eq!(
            normalize_legacy_data_root("/home/x/.cache/javalens-manager/workspaces"),
            "/home/x/.cache/jawata-studio/workspaces"
        );
        assert_eq!(
            normalize_legacy_data_root("/home/x/elsewhere/data"),
            "/home/x/elsewhere/data",
            "unrelated paths untouched"
        );
    }

    #[test]
    fn sanitize_workspace_name_empty_returns_default() {
        assert_eq!(sanitize_workspace_name(""), "workspace-default");
        assert_eq!(sanitize_workspace_name("   "), "workspace-default");
        assert_eq!(sanitize_workspace_name("\t\n"), "workspace-default");
    }

    #[test]
    fn sanitize_workspace_name_trims_but_preserves_inner_chars() {
        // Workspace names are user-visible labels; we only trim outer
        // whitespace. Spaces, dashes, mixed case all survive — slug
        // hygiene happens at MCP-service-ID derivation time, not here.
        assert_eq!(sanitize_workspace_name("  alpha  "), "alpha");
        assert_eq!(sanitize_workspace_name("My Workspace"), "My Workspace");
        assert_eq!(sanitize_workspace_name("workspace-11100"), "workspace-11100");
    }

    #[test]
    fn read_projects_migrates_assigned_port_to_workspace_name() {
        let dir = unique_tempdir("migrate-port");
        let path = dir.join("projects.json");

        // v0.10.3-shape projects.json: assignedPort set, workspaceName missing.
        let v0_10_3 = r#"{
          "version": 1,
          "projects": [
            {
              "id": "p1",
              "name": "Service A",
              "projectPath": "/projects/a",
              "assignedPort": 11100
            },
            {
              "id": "p2",
              "name": "Service B",
              "projectPath": "/projects/b",
              "assignedPort": 11102
            }
          ]
        }"#;
        fs::write(&path, v0_10_3).unwrap();

        let parsed = read_projects(&path).expect("migration must succeed");
        assert_eq!(parsed.projects.len(), 2);
        assert_eq!(parsed.projects[0].workspace_name, "workspace-11100");
        assert_eq!(parsed.projects[1].workspace_name, "workspace-11102");

        // Migrated data is written back so the next read is clean.
        let reread = read_projects(&path).unwrap();
        assert_eq!(reread.projects[0].workspace_name, "workspace-11100");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_projects_zero_port_falls_back_to_workspace_default() {
        let dir = unique_tempdir("zero-port");
        let path = dir.join("projects.json");

        // No assignedPort, no workspaceName — pre-port-allocation legacy.
        let raw = r#"{
          "version": 1,
          "projects": [
            { "id": "p1", "name": "Foo", "projectPath": "/projects/foo" }
          ]
        }"#;
        fs::write(&path, raw).unwrap();

        let parsed = read_projects(&path).unwrap();
        assert_eq!(parsed.projects[0].workspace_name, "workspace-default");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_projects_dedupes_records_with_duplicate_ids() {
        // Two records with the same id (corruption from manual edits,
        // imports, etc.). read_projects must drop the second occurrence
        // — Svelte's keyed {#each} block would otherwise crash with
        // each_key_duplicate. First occurrence wins.
        let dir = unique_tempdir("dedupe");
        let path = dir.join("projects.json");

        let raw = r#"{
          "version": 1,
          "projects": [
            { "id": "p1", "name": "First",  "projectPath": "/p/a", "workspaceName": "ws" },
            { "id": "p1", "name": "Dup",    "projectPath": "/p/b", "workspaceName": "ws" },
            { "id": "p2", "name": "Second", "projectPath": "/p/c", "workspaceName": "ws" }
          ]
        }"#;
        fs::write(&path, raw).unwrap();

        let parsed = read_projects(&path).unwrap();
        assert_eq!(parsed.projects.len(), 2, "duplicate id must be dropped");
        // First occurrence wins: the "First" record stays, "Dup" is gone.
        assert_eq!(parsed.projects[0].name, "First");
        assert_eq!(parsed.projects[1].name, "Second");

        // Cleaned data is written back so the next read is fully clean.
        let reread = read_projects(&path).unwrap();
        assert_eq!(reread.projects.len(), 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_projects_keeps_existing_workspace_name() {
        let dir = unique_tempdir("keep-ws");
        let path = dir.join("projects.json");

        // Already-migrated v0.10.4 record. Migration must not overwrite.
        let raw = r#"{
          "version": 1,
          "projects": [
            {
              "id": "p1",
              "name": "X",
              "projectPath": "/projects/x",
              "workspaceName": "alpha",
              "assignedPort": 11100
            }
          ]
        }"#;
        fs::write(&path, raw).unwrap();

        let parsed = read_projects(&path).unwrap();
        assert_eq!(parsed.projects[0].workspace_name, "alpha");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_store_add_project_uses_workspace_name() {
        let dir = unique_tempdir("add");
        let paths = paths_in(&dir);
        // Write empty projects.json + settings.json so ConfigStore::new path works
        // — but we'll bypass that and build the store directly to avoid the
        // detect()-based AppPaths the public constructor uses.
        let store = ConfigStore {
            paths: paths.clone(),
            projects: Mutex::new(ProjectsFile { version: 1, projects: Vec::new(), workspaces: Vec::new() }),
            settings: Mutex::new(ManagerSettings::default_for_paths(&paths)),
        };

        let project = store
            .add_project(AddProjectInput {
                name: "Alpha".into(),
                project_path: "/projects/alpha".into(),
                workspace_name: "alpha".into(),
            })
            .expect("add_project should succeed");

        assert_eq!(project.workspace_name, "alpha");
        assert_eq!(project.assigned_port, 0);

        // Empty workspace_name → "workspace-default".
        let p2 = store
            .add_project(AddProjectInput {
                name: "Beta".into(),
                project_path: "/projects/beta".into(),
                workspace_name: String::new(),
            })
            .unwrap();
        assert_eq!(p2.workspace_name, "workspace-default");

        let _ = fs::remove_dir_all(&dir);
    }

    /// 28hb-305, his rule 2026-12-18: jawata workspaces are disjoint and a project belongs to one workspace. The check that keeps it compares
    /// the real place of a path, not its text, and refuses a project that lies inside or above a project of another workspace.
    fn store_of(dir: &Path) -> ConfigStore {
        let paths = paths_in(dir);
        ConfigStore {
            paths: paths.clone(),
            projects: Mutex::new(ProjectsFile { version: 1, projects: Vec::new(), workspaces: Vec::new() }),
            settings: Mutex::new(ManagerSettings::default_for_paths(&paths)),
        }
    }

    fn add_to(store: &ConfigStore, workspace: &str, path: &Path) -> Result<ProjectRecord, String> {
        store.add_project(AddProjectInput { name: "p".into(), project_path: path.display().to_string(), workspace_name: workspace.into() })
    }

    #[test]
    fn a_project_path_by_another_spelling_of_a_registered_place_is_refused_in_any_workspace() {
        let dir = unique_tempdir("disjoint-spelling");
        let store = store_of(&dir);
        let place = dir.join("proj");
        fs::create_dir_all(&place).unwrap();
        add_to(&store, "one", &place).expect("the first registration");
        // a trailing separator, a `..` step and the same place from another workspace are the same place
        for spelling in [format!("{}/", place.display()), format!("{}/../proj", place.display())] {
            let refused = store
                .add_project(AddProjectInput { name: "q".into(), project_path: spelling.clone(), workspace_name: "two".into() })
                .expect_err(&spelling);
            assert!(refused.contains("already registered") && refused.contains("one"), "{spelling}: {refused}");
        }
        #[cfg(unix)]
        {
            let link = dir.join("link");
            std::os::unix::fs::symlink(&place, &link).unwrap();
            let refused = add_to(&store, "two", &link).expect_err("a link to a registered place");
            assert!(refused.contains("already registered") && refused.contains("one"), "{refused}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_project_inside_or_above_a_project_of_another_workspace_is_refused_and_inside_its_own_workspace_is_not() {
        let dir = unique_tempdir("disjoint-nested");
        let store = store_of(&dir);
        let (outer, inner, aside) = (dir.join("outer"), dir.join("outer").join("inner"), dir.join("aside"));
        for folder in [&inner, &aside] {
            fs::create_dir_all(folder).unwrap();
        }
        add_to(&store, "one", &outer).expect("the outer project");
        let inside = add_to(&store, "two", &inner).expect_err("a project inside another workspace's project");
        assert!(inside.contains("one") && inside.contains("disjoint"), "{inside}");
        add_to(&store, "one", &inner).expect("a module of the same workspace's project is allowed");
        let above = add_to(&store, "three", &dir).expect_err("a project above another workspace's project");
        assert!(above.contains("one") && above.contains("disjoint"), "{above}");
        add_to(&store, "two", &aside).expect("a sibling is a different place");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_store_set_project_workspace_moves_record() {
        let dir = unique_tempdir("set-ws");
        let paths = paths_in(&dir);
        let store = ConfigStore {
            paths: paths.clone(),
            projects: Mutex::new(ProjectsFile { version: 1, projects: Vec::new(), workspaces: Vec::new() }),
            settings: Mutex::new(ManagerSettings::default_for_paths(&paths)),
        };

        let project = store
            .add_project(AddProjectInput {
                name: "Alpha".into(),
                project_path: "/projects/alpha".into(),
                workspace_name: "alpha".into(),
            })
            .unwrap();

        let updated = store
            .set_project_workspace(&project.id, "beta".into())
            .expect("rename should succeed");

        assert_eq!(updated.workspace_name, "beta");
        // Persisted to disk.
        let reread = read_projects(&paths.projects_file).unwrap();
        assert_eq!(reread.projects[0].workspace_name, "beta");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_store_rename_workspace_bulk_updates_matching_records() {
        let dir = unique_tempdir("rename-ws");
        let paths = paths_in(&dir);
        let store = ConfigStore {
            paths: paths.clone(),
            projects: Mutex::new(ProjectsFile { version: 1, projects: Vec::new(), workspaces: Vec::new() }),
            settings: Mutex::new(ManagerSettings::default_for_paths(&paths)),
        };

        store.add_project(AddProjectInput {
            name: "A".into(),
            project_path: "/p/a".into(),
            workspace_name: "alpha".into(),
        }).unwrap();
        store.add_project(AddProjectInput {
            name: "B".into(),
            project_path: "/p/b".into(),
            workspace_name: "alpha".into(),
        }).unwrap();
        store.add_project(AddProjectInput {
            name: "C".into(),
            project_path: "/p/c".into(),
            workspace_name: "beta".into(),
        }).unwrap();

        let count = store
            .rename_workspace("alpha", "alpha-2".into())
            .expect("rename should succeed");
        assert_eq!(count, 2);

        let projects = store.list_projects();
        let by_name: std::collections::HashMap<String, String> = projects
            .iter()
            .map(|p| (p.name.clone(), p.workspace_name.clone()))
            .collect();
        assert_eq!(by_name.get("A").unwrap(), "alpha-2");
        assert_eq!(by_name.get("B").unwrap(), "alpha-2");
        assert_eq!(by_name.get("C").unwrap(), "beta");

        // Renaming to the same name is a no-op (returns 0 changes).
        let count2 = store.rename_workspace("beta", "beta".into()).unwrap();
        assert_eq!(count2, 0);

        let _ = fs::remove_dir_all(&dir);
    }

    /// Sprint 14 (v0.14.0): the new ConfigStore::set_autostart_on_boot
    /// setter persists to disk and round-trips through read_settings.
    #[test]
    fn config_store_set_autostart_on_boot_persists_to_disk() {
        let dir = unique_tempdir("autostart");
        let paths = paths_in(&dir);
        let store = ConfigStore {
            paths: paths.clone(),
            projects: Mutex::new(ProjectsFile { version: 1, projects: Vec::new(), workspaces: Vec::new() }),
            settings: Mutex::new(ManagerSettings::default_for_paths(&paths)),
        };

        // Default is opt-in (false).
        assert!(!store.get_settings().autostart_on_boot);

        let updated = store
            .set_autostart_on_boot(true)
            .expect("set must succeed");
        assert!(updated.autostart_on_boot);

        // Reload from disk to confirm persistence survived the round-trip.
        let reread = read_settings(&paths.settings_file, &paths).unwrap();
        assert!(reread.autostart_on_boot);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_store_workspace_names_in_use_returns_distinct_sorted() {
        let dir = unique_tempdir("names-in-use");
        let paths = paths_in(&dir);
        let store = ConfigStore {
            paths: paths.clone(),
            projects: Mutex::new(ProjectsFile { version: 1, projects: Vec::new(), workspaces: Vec::new() }),
            settings: Mutex::new(ManagerSettings::default_for_paths(&paths)),
        };

        // Three projects across two workspaces; alphabetical "alpha" before "beta".
        store.add_project(AddProjectInput {
            name: "X".into(),
            project_path: "/p/x".into(),
            workspace_name: "beta".into(),
        }).unwrap();
        store.add_project(AddProjectInput {
            name: "Y".into(),
            project_path: "/p/y".into(),
            workspace_name: "alpha".into(),
        }).unwrap();
        store.add_project(AddProjectInput {
            name: "Z".into(),
            project_path: "/p/z".into(),
            workspace_name: "alpha".into(),
        }).unwrap();

        let names = store.workspace_names_in_use();
        assert_eq!(names, vec!["alpha".to_string(), "beta".to_string()]);

        let _ = fs::remove_dir_all(&dir);
    }

    // ===== Sprint 15 Stage 9: workspace state allocation =====

    fn store_with_empty_state(dir: &Path) -> ConfigStore {
        // studio#45: one construction, shared with the tests outside this
        // module that can now build a service.
        ConfigStore::over(dir)
    }

    // ---- D4: automatic update becomes the real behaviour EVERYWHERE ----

    /// v3.6.1 made `Always` the default and deliberately left existing files
    /// alone, so automatic update became real only where nothing had been
    /// stored. Every install older than that is still asking — which is what
    /// the macOS dogfood found: the studio knew about a newer runtime and went
    /// on running the old one until somebody pressed a button.
    #[test]
    fn a_stored_ask_migrates_to_always_exactly_once() {
        let dir = unique_tempdir("update-policy-migration");
        let paths = paths_in(&dir);
        std::fs::create_dir_all(paths.settings_file.parent().unwrap()).unwrap();

        // A settings file as an older build wrote it: version 1, policy `ask`.
        let mut old_shape = ManagerSettings::default_for_paths(&paths);
        old_shape.version = 1;
        old_shape.update_policy = UpdatePolicy::Ask;
        write_json(&paths.settings_file, &old_shape).unwrap();

        let migrated = read_settings(&paths.settings_file, &paths).expect("read");
        assert_eq!(UpdatePolicy::Always, migrated.update_policy);
        assert_eq!(SETTINGS_VERSION, migrated.version);

        // AND IT IS ON DISK. A migration that is not written runs again next
        // boot, and the second run would overrule the user below.
        let raw = std::fs::read_to_string(&paths.settings_file).expect("settings");
        assert!(raw.contains("\"always\""), "the file must carry the new policy: {raw}");

        // ONCE. The user now chooses `ask` deliberately, on a file already at
        // the current version — and it must survive, because `ask` as a stored
        // value cannot tell an old build's default from a person's choice, and
        // re-deciding it every boot is a policy rather than a migration.
        let mut chosen = migrated.clone();
        chosen.update_policy = UpdatePolicy::Ask;
        write_json(&paths.settings_file, &chosen).unwrap();

        let reread = read_settings(&paths.settings_file, &paths).expect("reread");
        assert_eq!(
            UpdatePolicy::Ask,
            reread.update_policy,
            "a deliberate choice made AFTER the migration must not be overruled"
        );
    }

    // ---- studio#29: the debug agent is opt-in, per workspace ----

    #[test]
    fn debugging_is_off_until_asked_and_the_port_is_the_toggle() {
        let dir = unique_tempdir("debuggable");
        let store = store_with_empty_state(&dir);
        store.get_or_allocate_workspace_state("alpha").expect("alpha");
        store.get_or_allocate_workspace_state("beta").expect("beta");

        // OFF is the default, and it is an ABSENT port rather than a flag
        // beside one — there is no state that says "on" without saying where.
        let alpha = store
            .list_workspace_states()
            .into_iter()
            .find(|w| w.workspace_name == "alpha")
            .expect("alpha");
        assert_eq!(None, alpha.debug_port);
        assert!(!alpha.is_debuggable());

        let on = store.set_workspace_debuggable("alpha", true).expect("on");
        let port = on.debug_port.expect("turning it on allocates a port");
        assert!(on.is_debuggable());
        assert!(
            (crate::resident::DEBUG_PORT_RANGE_START..=crate::resident::DEBUG_PORT_RANGE_END)
                .contains(&port),
            "a debug port must come from the debug range, which is disjoint from the \
             resident range so the two can never be handed the same number: got {port}"
        );
        assert!(
            port < crate::resident::DEFAULT_PORT_RANGE_START
                || port > crate::resident::DEFAULT_PORT_RANGE_END,
            "the ranges must not overlap"
        );

        // A second workspace gets a different one.
        let beta = store.set_workspace_debuggable("beta", true).expect("beta on");
        let beta_port = beta.debug_port.expect("beta port");
        assert_ne!(beta_port, port, "two residents cannot share a JDWP port");

        // TURNING IT ON AGAIN KEEPS THE SAME PORT — reallocating would move one
        // a debugger may already be attached to.
        //
        // THE OBVIOUS FORM OF THIS ASSERTION CANNOT FAIL, and a mutation is what
        // said so: the allocator is deterministic and excludes only OTHER
        // workspaces, so re-allocating hands back the very port it handed back
        // last time and "kept" is indistinguishable from "recomputed". It
        // discriminates only where the workspace's own port is NOT the lowest
        // free one — so a hole is opened BELOW it first.
        store.get_or_allocate_workspace_state("gamma").expect("gamma");
        let gamma_port = store
            .set_workspace_debuggable("gamma", true)
            .expect("gamma on")
            .debug_port
            .expect("gamma port");
        store.set_workspace_debuggable("beta", false).expect("beta off");

        let again = store.set_workspace_debuggable("gamma", true).expect("again");
        assert_eq!(
            Some(gamma_port),
            again.debug_port,
            "an already-debuggable workspace must keep its port even when a lower one \
             has just been freed ({beta_port} is free now)"
        );

        // And OFF clears it, so nothing reserves a port for a resident that
        // will not listen on it.
        let off = store.set_workspace_debuggable("alpha", false).expect("off");
        assert_eq!(None, off.debug_port);
        assert!(!off.is_debuggable());

        // It is on DISK: the launcher reads this after a manager restart.
        let raw = std::fs::read_to_string(&paths_in(&dir).projects_file).expect("projects.json");
        assert!(raw.contains("debugPort"), "the field must persist: {raw}");
    }

    // ---- studio#22: the go-silent switch lives on the machine ----

    /// It must be on DISK rather than in the lock: the whole defect is that the
    /// user's intent was not there to be found when a NEW workspace appeared,
    /// and a value that lives only in memory is not there after a restart
    /// either. Read the file back rather than the store's own cache, or this
    /// asserts nothing about persistence.
    #[test]
    fn the_go_silent_switch_is_recorded_on_the_machine_and_survives_a_reload() {
        let dir = unique_tempdir("field-silence");
        let store = store_with_empty_state(&dir);
        assert!(
            !store.get_settings().field_reminders_silenced,
            "reminders are ON until the user says otherwise"
        );

        store.set_field_reminders_silenced(true).expect("silence");
        let raw = std::fs::read_to_string(&paths_in(&dir).settings_file).expect("settings on disk");
        // The settings file is camelCase — the key a restart reads is
        // `fieldRemindersSilenced`, and reading the FILE rather than the struct
        // is what said so.
        assert!(
            raw.contains("\"fieldRemindersSilenced\": true")
                || raw.contains("\"fieldRemindersSilenced\":true"),
            "the switch must be in the file a restart reads: {raw}"
        );

        // And it comes back OFF the same way, so this is a switch rather than a
        // one-way latch.
        store.set_field_reminders_silenced(false).expect("unsilence");
        assert!(!store.get_settings().field_reminders_silenced);
    }

    // ---- studio#28: the per-workspace heap ceiling ----

    #[test]
    fn a_heap_bound_is_set_cleared_and_survives_a_reload() {
        let dir = unique_tempdir("heap-set");
        let store = store_with_empty_state(&dir);
        store
            .get_or_allocate_workspace_state("alpha")
            .expect("alpha");

        let set = store
            .set_workspace_max_heap("alpha", Some(4096))
            .expect("set");
        assert_eq!(set.max_heap_mb, Some(4096));
        assert_eq!(set.effective_max_heap_mb(), 4096);

        // It must be on DISK, not just in the lock — the launcher reads this
        // after a manager restart, and a bound that lives only in memory is a
        // bound that quietly disappears. Read the file back rather than the
        // store's own cache, or this asserts nothing about persistence.
        // Read the FILE, deliberately not `read_projects`: that reader prunes
        // workspace states naming no current project (Sprint 16, bugs.md #11),
        // and this fixture workspace holds none — it would be discarded as an
        // orphan and the assertion would be about the pruner, not the bound.
        let raw = fs::read_to_string(paths_in(&dir).projects_file).expect("read projects.json");
        let on_disk: serde_json::Value = serde_json::from_str(&raw).expect("parse projects.json");
        let alpha = on_disk["workspaces"]
            .as_array()
            .expect("workspaces array")
            .iter()
            .find(|w| w["workspaceName"] == "alpha")
            .expect("alpha is written to disk");
        assert_eq!(
            alpha["maxHeapMb"], 4096,
            "the bound must be persisted, not just held in memory"
        );

        let cleared = store.set_workspace_max_heap("alpha", None).expect("clear");
        assert_eq!(cleared.max_heap_mb, None);
        assert_eq!(
            cleared.effective_max_heap_mb(),
            crate::resident::DEFAULT_MAX_HEAP_MB,
            "clearing returns to the default, never to unbounded"
        );
    }

    #[test]
    fn a_bound_too_small_to_hold_a_workspace_is_refused_with_a_reason() {
        let dir = unique_tempdir("heap-tiny");
        let store = store_with_empty_state(&dir);
        store
            .get_or_allocate_workspace_state("alpha")
            .expect("alpha");

        let err = store
            .set_workspace_max_heap("alpha", Some(64))
            .expect_err("64 MB cannot hold a JDT workspace");
        assert!(
            err.contains("256"),
            "the refusal must say what would work, not just say no; got: {err}"
        );

        assert_eq!(
            store
                .get_workspace_state("alpha")
                .expect("alpha")
                .max_heap_mb,
            None,
            "a refused value must not be half-written"
        );
    }

    #[test]
    fn setting_a_bound_on_an_unknown_workspace_is_an_error_not_a_silent_no_op() {
        let dir = unique_tempdir("heap-unknown");
        let store = store_with_empty_state(&dir);

        let err = store
            .set_workspace_max_heap("does-not-exist", Some(2048))
            .expect_err("an unknown workspace must not be silently accepted");
        assert!(err.contains("does-not-exist"), "got: {err}");
    }

    // ---- z35: the per-workspace plans folder ----

    #[test]
    fn set_workspace_plans_folder_is_kept_per_workspace() {
        let dir = unique_tempdir("plans-per-ws");
        let store = store_with_empty_state(&dir);
        store.get_or_allocate_workspace_state("alpha").expect("alpha");
        store.get_or_allocate_workspace_state("beta").expect("beta");

        let set = store
            .set_workspace_plans_folder("alpha", Some("/plans/alpha".to_string()))
            .expect("set");
        assert_eq!(set.plans_folder.as_deref(), Some("/plans/alpha"));
        assert_eq!(
            store.get_workspace_state("alpha").expect("alpha").plans_folder.as_deref(),
            Some("/plans/alpha")
        );
        assert_eq!(
            store.get_workspace_state("beta").expect("beta").plans_folder,
            None,
            "a folder declared for one workspace must not reach another"
        );
    }

    #[test]
    fn set_workspace_plans_folder_blank_clears_it() {
        let dir = unique_tempdir("plans-blank");
        let store = store_with_empty_state(&dir);
        store.get_or_allocate_workspace_state("alpha").expect("alpha");
        store
            .set_workspace_plans_folder("alpha", Some("/plans/alpha".to_string()))
            .expect("set");

        let cleared = store
            .set_workspace_plans_folder("alpha", Some("  ".to_string()))
            .expect("clear");
        assert_eq!(cleared.plans_folder, None);
        assert_eq!(
            store.get_workspace_state("alpha").expect("alpha").plans_folder,
            None
        );
    }

    #[test]
    fn set_workspace_plans_folder_refuses_an_unknown_workspace() {
        let dir = unique_tempdir("plans-unknown");
        let store = store_with_empty_state(&dir);

        let err = store
            .set_workspace_plans_folder("does-not-exist", Some("/plans/x".to_string()))
            .expect_err("an unknown workspace must not be silently accepted");
        assert!(err.contains("does-not-exist"), "got: {err}");
    }

    #[test]
    fn set_workspace_plans_folder_survives_a_reopen() {
        let dir = unique_tempdir("plans-reopen");
        {
            let store = store_with_empty_state(&dir);
            // The reader prunes workspace states that name no current project,
            // so the fixture registers one in `alpha`.
            store
                .add_project(AddProjectInput {
                    name: "Alpha Project".to_string(),
                    project_path: "/projects/alpha".to_string(),
                    workspace_name: "alpha".to_string(),
                })
                .expect("project in alpha");
            store.get_or_allocate_workspace_state("alpha").expect("alpha");
            store
                .set_workspace_plans_folder("alpha", Some("/plans/alpha".to_string()))
                .expect("set");
        }

        // `ConfigStore::over` starts empty and never reads the file, and `new()`
        // reads the user's real config, so the reopen goes through the reader
        // `new()` itself calls: `read_projects` on the same file.
        let reopened = read_projects(&paths_in(&dir).projects_file).expect("reopen projects.json");
        let alpha = reopened
            .workspaces
            .iter()
            .find(|w| w.workspace_name == "alpha")
            .expect("alpha is listed after a reopen");
        assert_eq!(alpha.plans_folder.as_deref(), Some("/plans/alpha"));
    }

    #[test]
    fn get_or_allocate_assigns_distinct_ports_per_workspace() {
        let dir = unique_tempdir("alloc-distinct");
        let store = store_with_empty_state(&dir);

        let a = store
            .get_or_allocate_workspace_state("alpha")
            .expect("alpha");
        let b = store
            .get_or_allocate_workspace_state("beta")
            .expect("beta");

        assert_ne!(a.resident_port, b.resident_port, "ports must differ");
        assert_ne!(a.resident_token, b.resident_token, "tokens must differ");
        assert_eq!(a.workspace_name, "alpha");
        assert_eq!(b.workspace_name, "beta");
        assert!(
            (crate::resident::DEFAULT_PORT_RANGE_START
                ..=crate::resident::DEFAULT_PORT_RANGE_END)
                .contains(&a.resident_port)
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn get_or_allocate_returns_existing_state_on_repeat_call() {
        let dir = unique_tempdir("alloc-repeat");
        let store = store_with_empty_state(&dir);

        let first = store
            .get_or_allocate_workspace_state("alpha")
            .expect("first");
        let second = store
            .get_or_allocate_workspace_state("alpha")
            .expect("second");

        assert_eq!(first, second, "subsequent call must return the same state");
        assert_eq!(store.list_workspace_states().len(), 1, "no duplicate");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspace_state_persists_across_restart() {
        // Persistence smoke: allocate via one store, build a fresh store
        // pointing at the same projects.json, and verify the allocated
        // (port, token) survives.
        let dir = unique_tempdir("alloc-persist");
        let paths = paths_in(&dir);
        // Seed projects.json so ConfigStore::new succeeds.
        write_json(
            &paths.projects_file,
            &ProjectsFile { version: 1, projects: Vec::new(), workspaces: Vec::new() },
        )
        .expect("seed projects.json");
        write_json(
            &paths.settings_file,
            &ManagerSettings::default_for_paths(&paths),
        )
        .expect("seed settings.json");

        let allocated = {
            let store = ConfigStore {
                paths: paths.clone(),
                projects: Mutex::new(
                    read_projects(&paths.projects_file).expect("read"),
                ),
                settings: Mutex::new(read_settings(&paths.settings_file, &paths).expect("settings")),
            };
            // Sprint 16: workspace state only persists while a project
            // names the workspace — the orphan prune on load enforces it.
            store
                .add_project(AddProjectInput {
                    name: "Alpha".into(),
                    project_path: "/projects/alpha".into(),
                    workspace_name: "alpha".into(),
                })
                .expect("seed project");
            store
                .get_or_allocate_workspace_state("alpha")
                .expect("alloc")
        };

        // Fresh store reading the same files.
        let restarted = ConfigStore {
            paths: paths.clone(),
            projects: Mutex::new(read_projects(&paths.projects_file).expect("re-read")),
            settings: Mutex::new(
                read_settings(&paths.settings_file, &paths).expect("settings"),
            ),
        };
        let after_restart = restarted
            .get_workspace_state("alpha")
            .expect("state should survive restart");
        assert_eq!(after_restart, allocated);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn release_frees_port_for_reuse() {
        let dir = unique_tempdir("alloc-release");
        let store = store_with_empty_state(&dir);

        // Pre-fill the range with only 3 ports to force collisions.
        // (We can't easily inject a custom PortAllocator into ConfigStore
        // without further plumbing, so we just check the release semantic.)
        let first = store
            .get_or_allocate_workspace_state("alpha")
            .expect("alpha");
        let released = store
            .release_workspace_state("alpha")
            .expect("release ok");
        assert_eq!(released.as_ref(), Some(&first));

        assert!(
            store.get_workspace_state("alpha").is_none(),
            "alpha must be gone after release"
        );

        // Re-allocating alpha must succeed; the port MAY be the same
        // (lowest-free-port allocator) since the previous one is now free.
        let realloc = store
            .get_or_allocate_workspace_state("alpha")
            .expect("realloc");
        assert_eq!(realloc.workspace_name, "alpha");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn release_returns_none_for_unknown_workspace() {
        let dir = unique_tempdir("alloc-release-none");
        let store = store_with_empty_state(&dir);
        assert!(store
            .release_workspace_state("nonexistent")
            .expect("release ok")
            .is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    // ===== Sprint 16 (bugs.md #11): rename migrates resident state =====

    #[test]
    fn rename_workspace_migrates_resident_state() {
        let dir = unique_tempdir("rename-migrate");
        let store = store_with_empty_state(&dir);
        store
            .add_project(AddProjectInput {
                name: "Alpha".into(),
                project_path: "/projects/alpha".into(),
                workspace_name: "old-ws".into(),
            })
            .unwrap();
        let allocated = store.get_or_allocate_workspace_state("old-ws").unwrap();

        store.rename_workspace("old-ws", "new-ws".into()).unwrap();

        let migrated = store
            .get_workspace_state("new-ws")
            .expect("state must follow the rename");
        assert_eq!(migrated.resident_port, allocated.resident_port, "same port");
        assert_eq!(migrated.resident_token, allocated.resident_token, "same token");
        assert!(
            store.get_workspace_state("old-ws").is_none(),
            "no orphan under the old name"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_workspace_into_existing_state_drops_stale_entry() {
        // If the target name somehow already has allocated state, the old
        // name's entry is released rather than left as a duplicate orphan.
        let dir = unique_tempdir("rename-collide");
        let store = store_with_empty_state(&dir);
        store
            .add_project(AddProjectInput {
                name: "Alpha".into(),
                project_path: "/projects/alpha".into(),
                workspace_name: "old-ws".into(),
            })
            .unwrap();
        let _old = store.get_or_allocate_workspace_state("old-ws").unwrap();
        let existing_new = store.get_or_allocate_workspace_state("new-ws").unwrap();

        store.rename_workspace("old-ws", "new-ws".into()).unwrap();

        let states = store.list_workspace_states();
        assert_eq!(states.len(), 1, "exactly one entry survives: {states:?}");
        assert_eq!(states[0].workspace_name, "new-ws");
        assert_eq!(states[0].resident_port, existing_new.resident_port,
            "the pre-existing target allocation wins");
        let _ = fs::remove_dir_all(&dir);
    }

    // ===== Sprint 16 (bugs.md #11 migration): orphan prune on load =====

    fn projects_json_with_orphans(dir: &Path) -> PathBuf {
        let path = dir.join("projects.json");
        let raw = r#"{
          "version": 1,
          "projects": [
            {
              "id": "p1",
              "name": "Alpha",
              "projectPath": "/projects/alpha",
              "workspaceName": "live-ws",
              "assignedPort": 0
            }
          ],
          "workspaces": [
            { "workspaceName": "live-ws", "residentPort": 8805, "residentToken": "tok-live" },
            { "workspaceName": "ghost-a", "residentPort": 8800, "residentToken": "tok-a" },
            { "workspaceName": "ghost-b", "residentPort": 8801, "residentToken": "tok-b" }
          ]
        }"#;
        fs::write(&path, raw).unwrap();
        path
    }

    /// Sprint 21a (item E): siblings are gone — backups land in the managed area.
    fn sibling_backup_count(dir: &Path) -> usize {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".bak"))
            .count()
    }

    #[test]
    fn read_projects_prunes_orphaned_workspace_states() {
        let dir = unique_tempdir("prune-orphans");
        crate::backups::set_backups_root(dir.to_string_lossy().as_ref());
        let path = projects_json_with_orphans(&dir);

        let parsed = read_projects(&path).unwrap();

        assert_eq!(parsed.workspaces.len(), 1, "only the live entry survives");
        assert_eq!(parsed.workspaces[0].workspace_name, "live-ws");
        assert_eq!(parsed.workspaces[0].resident_port, 8805);
        assert_eq!(sibling_backup_count(&dir), 0, "no .bak sibling beside the file (item E)");
        assert!(
            crate::backups::latest_backup_path(&path).is_some(),
            "pruning write backed up into the CENTRALIZED area first"
        );

        // The pruned file persists — a second read finds nothing to prune (idempotent).
        let reread = read_projects(&path).unwrap();
        assert_eq!(reread.workspaces.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_projects_keeps_the_own_engines_state_and_prunes_other_orphans() {
        let dir = unique_tempdir("prune-keeps-own");
        crate::backups::set_backups_root(dir.to_string_lossy().as_ref());
        let path = dir.join("projects.json");
        let raw = r#"{
          "version": 1,
          "projects": [],
          "workspaces": [
            { "workspaceName": "windows-without-java", "residentPort": 8806, "residentToken": "tok-own" },
            { "workspaceName": "orphan-x", "residentPort": 8807, "residentToken": "tok-x" }
          ]
        }"#;
        fs::write(&path, raw).unwrap();

        let store = ConfigStore::in_directory(&dir).unwrap();

        assert!(
            store.get_workspace_state("windows-without-java").is_some(),
            "the own engine's persisted state must survive the prune"
        );
        assert!(
            store.get_workspace_state("orphan-x").is_none(),
            "a state naming no project is still pruned"
        );
        let on_disk = fs::read_to_string(&path).unwrap();
        assert!(on_disk.contains("windows-without-java"), "own state kept on disk: {on_disk}");
        assert!(!on_disk.contains("orphan-x"), "orphan pruned on disk: {on_disk}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_projects_prune_keeps_all_when_no_orphans() {
        let dir = unique_tempdir("prune-noop");
        let path = dir.join("projects.json");
        let raw = r#"{
          "version": 1,
          "projects": [
            {
              "id": "p1",
              "name": "Alpha",
              "projectPath": "/projects/alpha",
              "workspaceName": "live-ws",
              "assignedPort": 0
            }
          ],
          "workspaces": [
            { "workspaceName": "live-ws", "residentPort": 8805, "residentToken": "tok-live" }
          ]
        }"#;
        fs::write(&path, raw).unwrap();

        let parsed = read_projects(&path).unwrap();
        assert_eq!(parsed.workspaces.len(), 1);
        assert_eq!(sibling_backup_count(&dir), 0, "no orphans → no backup, no rewrite");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_settings_ux_5_an_empty_data_root_is_refused_in_the_labels_words() {
        let dir = unique_tempdir("save-settings-ux-5");
        let store = ConfigStore::from_paths(paths_in(&dir)).unwrap();
        let s = store.get_settings();
        let input = UpdateSettingsInput {
            update_policy: s.update_policy.clone(),
            auto_check_for_updates: s.auto_check_for_updates,
            data_root: "   ".to_string(),
            global_runtime_source: s.global_runtime_source.clone(),
            use_system_tray: s.use_system_tray,
            autostart_on_boot: s.autostart_on_boot,
            mcp_client_paths: s.mcp_client_paths.clone(),
            mcp_merge_mode: s.mcp_merge_mode.clone(),
            mcp_backup_before_write: s.mcp_backup_before_write,
            deploy_targets: s.deploy_targets.clone(),
            release_repo: None,
            auto_seed_on_deploy: None,
            experience_store_mode: None,
            memory_roots: None,
            backup_retention: None,
            experience_backup_depth: None,
            experience_stories_dir: None,
        };
        assert_eq!(
            store.update_settings(input).err(),
            Some("Data root must not be empty".to_string())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_settings_last_1_an_empty_jar_path_is_refused_in_the_labels_words() {
        let dir = unique_tempdir("save-settings-last-1");
        let store = ConfigStore::from_paths(paths_in(&dir)).unwrap();
        let s = store.get_settings();
        let input = UpdateSettingsInput {
            update_policy: s.update_policy.clone(),
            auto_check_for_updates: s.auto_check_for_updates,
            data_root: s.data_root.clone(),
            global_runtime_source: RuntimeSource::LocalJar {
                jar_path: "   ".to_string(),
            },
            use_system_tray: s.use_system_tray,
            autostart_on_boot: s.autostart_on_boot,
            mcp_client_paths: s.mcp_client_paths.clone(),
            mcp_merge_mode: s.mcp_merge_mode.clone(),
            mcp_backup_before_write: s.mcp_backup_before_write,
            deploy_targets: s.deploy_targets.clone(),
            release_repo: None,
            auto_seed_on_deploy: None,
            experience_store_mode: None,
            memory_roots: None,
            backup_retention: None,
            experience_backup_depth: None,
            experience_stories_dir: None,
        };
        assert_eq!(
            store.update_settings(input).err(),
            Some("Local JAWATA JAR path must not be empty".to_string())
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_settings_last_2_a_malformed_custom_repo_is_refused_in_the_labels_words() {
        let dir = unique_tempdir("save-settings-last-2");
        let store = ConfigStore::from_paths(paths_in(&dir)).unwrap();
        let s = store.get_settings();
        let input = UpdateSettingsInput {
            update_policy: s.update_policy.clone(),
            auto_check_for_updates: s.auto_check_for_updates,
            data_root: s.data_root.clone(),
            global_runtime_source: s.global_runtime_source.clone(),
            use_system_tray: s.use_system_tray,
            autostart_on_boot: s.autostart_on_boot,
            mcp_client_paths: s.mcp_client_paths.clone(),
            mcp_merge_mode: s.mcp_merge_mode.clone(),
            mcp_backup_before_write: s.mcp_backup_before_write,
            deploy_targets: s.deploy_targets.clone(),
            release_repo: Some("nonsense".to_string()),
            auto_seed_on_deploy: None,
            experience_store_mode: None,
            memory_roots: None,
            backup_retention: None,
            experience_backup_depth: None,
            experience_stories_dir: None,
        };
        assert_eq!(
            store.update_settings(input).err(),
            Some("Custom repo must be of the form '<owner>/<repo>'; got 'nonsense'".to_string())
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
