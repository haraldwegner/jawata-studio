use crate::{
    config::{AddProjectInput, ProjectRecord, UpdateSettingsInput},
    manager_service::{
        CleanupSummary, DeployToAgentsInput, DeployToAgentsResult, ManagerDashboard,
        RenameProjectInput, RenameWorkspaceInput, ServiceProbeResult, ServicesInventory,
        SetProjectWorkspaceInput, WorkspaceImportInput, WorkspaceImportResult,
        WorkspaceProjectCandidate,
    },
    runtime_manager::RuntimeStatusRecord,
    AppState,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuitPromptContext {
    pub running_services: usize,
    pub tray_enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuitAction {
    Cancel,
    HideToTray,
    StopAndQuit,
    Quit,
}

/// Runs `work` on a blocking worker with the manager object, so a command that waits on an engine never holds the
/// thread a person is looking at. A worker that panics is the page's `Err("<failure>: <why>")`, never a command that
/// does not settle.
async fn on_blocking_thread<R: tauri::Runtime, T: Send + 'static>(
    app: tauri::AppHandle<R>,
    failure: &'static str,
    work: impl FnOnce(&crate::manager_service::ManagerService) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || work(&app.state::<AppState>().manager_service))
        .await
        .map_err(|e| format!("{failure}: {e}"))?
}

// ===== Sprint 28h Stage 21 (j): the editor's partly matching workspace =====

/// The questions that wait for an answer: a jawata workspace holds only some of an editor workspace's projects.
#[tauri::command]
pub fn editor_update_prompts() -> Vec<crate::editor_launch::UpdatePrompt> {
    crate::editor_launch::book().list()
}

/// "Update workspace" (`update` true) or "Not now". Returns at once: the answer runs on a thread of its own, because
/// adding projects and waiting for the resident takes as long as the resident does.
#[tauri::command]
pub fn answer_editor_update(app: AppHandle, id: String, update: bool) -> Result<(), String> {
    crate::editor_launch::answer_in_background(&app, &id, update)
}

#[tauri::command]
pub fn get_dashboard(state: State<'_, AppState>) -> Result<ManagerDashboard, String> {
    state.manager_service.load_dashboard()
}

// ===== Sprint 21a (item F): Knowledge view =====

#[tauri::command]
pub async fn knowledge_status(
    app: tauri::AppHandle,
) -> Result<Vec<crate::manager_service::KnowledgeWorkspaceStatus>, String> {
    // Sprint 21b: a sync command runs ON THE MAIN THREAD and this one makes up to N×5 s of HTTP calls, so it runs off-thread.
    on_blocking_thread(app, "status task failed", move |manager| Ok(manager.knowledge_status_view())).await
}

/// The Permissions section (28h-bugfixes 1a, M1a): the three lists of the engine's permission file, read from the file each time.
#[tauri::command]
pub async fn permissions_view(app: tauri::AppHandle) -> Result<crate::permissions::Permissions, String> {
    on_blocking_thread(app, "permissions task failed", move |manager| manager.permissions_view()).await
}

/// Saves the three lists into the engine's permission file; the engine's next call follows them.
#[tauri::command]
pub async fn save_permissions(
    app: tauri::AppHandle,
    allow: Vec<String>,
    deny: Vec<String>,
    environment: Vec<String>,
    shell_without_hooks: String,
) -> Result<crate::permissions::Permissions, String> {
    on_blocking_thread(app, "permissions task failed", move |manager| {
        manager.permissions_save(&allow, &deny, &environment, &shell_without_hooks)
    })
    .await
}

#[tauri::command]
pub async fn resolution_status(
    app: tauri::AppHandle,
) -> Result<Vec<crate::manager_service::ResolutionStatus>, String> {
    // Sprint 21b: a sync command runs ON THE MAIN THREAD and this one makes up to N×5 s of HTTP calls, so it runs off-thread.
    on_blocking_thread(app, "status task failed", move |manager| Ok(manager.resolution_status_view())).await
}

#[tauri::command]
pub async fn experience_verb(
    app: tauri::AppHandle,
    workspace: String,
    kind: String,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    on_blocking_thread(app, "verb task failed", move |manager| manager.experience_verb_in(&workspace, &kind, args)).await
}

#[tauri::command]
pub fn add_project(
    state: State<'_, AppState>,
    input: AddProjectInput,
) -> Result<ProjectRecord, String> {
    state.manager_service.add_project(input)
}

#[tauri::command]
pub fn set_project_workspace(
    state: State<'_, AppState>,
    input: SetProjectWorkspaceInput,
) -> Result<ManagerDashboard, String> {
    state.manager_service.set_project_workspace(input)
}

#[tauri::command]
pub fn rename_workspace(
    state: State<'_, AppState>,
    input: RenameWorkspaceInput,
) -> Result<ManagerDashboard, String> {
    state.manager_service.rename_workspace(input)
}

#[tauri::command]
pub fn rename_project(
    state: State<'_, AppState>,
    input: RenameProjectInput,
) -> Result<ManagerDashboard, String> {
    state.manager_service.rename_project(input)
}

/// studio#29: turn the debug agent on or off for one workspace's resident.
///
/// Applies at the workspace's next start, and unlike the heap ceiling that is
/// not a policy choice: a debug agent cannot be added to a running JVM.
#[tauri::command]
pub fn set_workspace_debuggable(
    state: State<'_, AppState>,
    workspace_name: String,
    debuggable: bool,
) -> Result<ManagerDashboard, String> {
    state
        .manager_service
        .set_workspace_debuggable(&workspace_name, debuggable)
}

/// studio#28: set (or clear, with `None`) a workspace's heap ceiling.
///
/// Applies at the workspace's next start — a JVM cannot be re-bounded while it
/// runs, and the UI says so rather than implying an immediate effect.
#[tauri::command]
pub fn set_workspace_max_heap(
    state: State<'_, AppState>,
    workspace_name: String,
    max_heap_mb: Option<u32>,
) -> Result<ManagerDashboard, String> {
    state
        .manager_service
        .set_workspace_max_heap(&workspace_name, max_heap_mb)
}

/// z35: set (or clear, with `None`) a workspace's plans folder.
///
/// Applies at the workspace's next start; nothing is restarted.
#[tauri::command]
pub fn set_workspace_plans_folder_command(
    state: State<'_, AppState>,
    workspace_name: String,
    folder: Option<String>,
) -> Result<ManagerDashboard, String> {
    state
        .manager_service
        .set_workspace_plans_folder(&workspace_name, folder)
}

#[tauri::command]
pub fn delete_workspace(
    state: State<'_, AppState>,
    workspace_name: String,
) -> Result<ManagerDashboard, String> {
    state.manager_service.delete_workspace(&workspace_name)
}

#[tauri::command]
pub fn delete_project(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<ManagerDashboard, String> {
    state.manager_service.delete_project(&project_id)
}

/// studio#27 again, and this time I caused it. `async` is load-bearing here.
///
/// Tauri runs a SYNCHRONOUS command on the main thread — the comment on
/// `discover_workspace_projects` above says so, and names the symptom in the
/// words it was reported in: "for that whole time the window cannot repaint or
/// respond". v3.18.0 added a stagger to `start_all_runtimes` so three residents
/// stop starting in the same second, and implemented it as a blocking sleep
/// between spawns. On a sync command that sleep lands on the repaint thread:
/// three workspaces, two gaps, twenty seconds of "jawata does not respond" on
/// every fleet start.
///
/// The stagger was right and the thread was wrong. Async moves the call to the
/// async runtime, so the window stays live while the spawns are spaced out —
/// which is the whole point of spacing them, since the thing being protected is
/// the machine feeling usable.
///
/// The rule was written down two lines above this function and I still walked
/// into it, because I was reasoning about CPU contention and never asked which
/// thread the sleep was on. `ui_thread_is_not_a_sleeping_place` now asks
/// mechanically what a comment could only ask of a reader.
#[tauri::command]
pub async fn start_all_runtimes(state: State<'_, AppState>) -> Result<ManagerDashboard, String> {
    let dashboard = state.manager_service.start_all_runtimes();
    // studio#21: residents just changed state — ask the canary now instead of
    // wearing a verdict from before they existed.
    crate::request_canary_round();
    dashboard
}

/// The page's Start workspace and Start selected (C1.1-4 F4): the workspaces named, through the one start path. It is async
/// for the reason `start_all_runtimes` is: the start may wait for each previous engine (REL44-12), so it runs off the main
/// thread. Asked while a start runs, it joins that start: its workspaces join the running queue and the call returns.
#[tauri::command]
pub async fn start_workspaces(state: State<'_, AppState>, workspace_names: Vec<String>) -> Result<ManagerDashboard, String> {
    let dashboard = state.manager_service.start_workspaces(&workspace_names);
    crate::request_canary_round();
    dashboard
}

/// Whether a fleet start runs now (C1.1-4 F4), for the page's busy state and its Start buttons.
#[tauri::command]
pub fn fleet_start_running(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.manager_service.fleet_start_running())
}

/// His word, 2026-10-27: "It should search for a new version if you stop or reload." The same release check as at
/// start, off the UI thread (a download once froze the window), skipped when one ran in the last ten minutes. A newer
/// engine is tried against what this studio expects before it replaces the working one, and it takes effect at the
/// next start.
fn check_for_newer_engine(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        match state.manager_service.sync_releases_throttled(std::time::Duration::from_secs(600)) {
            Ok(true) => {
                let _ = tauri::Emitter::emit(&app, "jawata://settings-changed", ());
            }
            Ok(false) => {}
            Err(error) => crate::studio_log::say(&format!("release check after stop or reload failed: {error}")),
        }
    });
}

#[tauri::command]
pub fn stop_all_runtimes(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<ManagerDashboard, String> {
    let dashboard = state.manager_service.stop_all_runtimes();
    crate::request_canary_round();   // studio#21
    check_for_newer_engine(app);
    dashboard
}

/// REL44-12: async for the same reason as `start_all_runtimes` — a reload stops every workspace,
/// polls until each has stopped, then runs the fleet start, which waits for each import. On the
/// command thread all of that froze the window.
#[tauri::command]
pub async fn reload_all_runtimes(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<ManagerDashboard, String> {
    let dashboard = state.manager_service.reload_all_runtimes();
    crate::request_canary_round();   // studio#21
    check_for_newer_engine(app);
    dashboard
}

#[tauri::command]
pub fn delete_all_projects(state: State<'_, AppState>) -> Result<ManagerDashboard, String> {
    state.manager_service.delete_all_projects()
}

/// Sprint 14 (v0.14.0): toggle autostart-on-boot in one round-trip.
/// Persists the new value AND reconciles OS-level autostart via
/// tauri-plugin-autostart so both ends agree before the dashboard
/// is rebuilt for the caller.
#[tauri::command]
pub fn set_autostart_on_boot(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<ManagerDashboard, String> {
    use tauri_plugin_autostart::ManagerExt;
    state.manager_service.set_autostart_on_boot(enabled)?;
    let autolaunch = app.autolaunch();
    if enabled {
        autolaunch.enable().map_err(|error| error.to_string())?;
    } else {
        autolaunch.disable().map_err(|error| error.to_string())?;
    }
    state.manager_service.load_dashboard()
}

/// studio#27: `async` is load-bearing, not decoration.
///
/// Tauri runs a SYNCHRONOUS command on the main thread. Walking a
/// `.code-workspace` that names ~200 modules takes 15-30 s, and for that whole
/// time the window cannot repaint or respond — which is exactly how it was
/// reported: "frozen for a couple of seconds (15-30)". An async command runs on
/// the async runtime instead, so the UI thread stays free to show the
/// progress the frontend now emits.
#[tauri::command]
pub async fn discover_workspace_projects(
    state: State<'_, AppState>,
    workspace_file: String,
) -> Result<Vec<WorkspaceProjectCandidate>, String> {
    state
        .manager_service
        .discover_workspace_projects(&workspace_file)
}

/// Sprint 16: autoscan — scan an arbitrary folder for Java projects
/// (no `.code-workspace` seed). Feeds the same candidate-list UX as
/// discover_workspace_projects.
/// studio#27: async for the same reason as `discover_workspace_projects` — a
/// recursive folder walk must not run on the thread that repaints the window.
#[tauri::command]
pub async fn scan_folder_for_projects(
    state: State<'_, AppState>,
    folder: String,
) -> Result<Vec<WorkspaceProjectCandidate>, String> {
    state.manager_service.scan_folder_for_projects(&folder)
}

/// studio#27: async — importing ~200 modules is the longest of these walks, and
/// it was the button the freeze was reported against.
#[tauri::command]
pub async fn import_workspace_projects(
    state: State<'_, AppState>,
    input: WorkspaceImportInput,
) -> Result<WorkspaceImportResult, String> {
    state.manager_service.import_workspace_projects(input)
}

#[tauri::command]
pub fn update_settings(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    input: UpdateSettingsInput,
) -> Result<ManagerDashboard, String> {
    let (dashboard, release_repo_changed) = state.manager_service.update_settings(input)?;
    // Sprint 28 (v3.6.2): a changed release repo still warrants a fresh check — but off
    // the main thread. Doing it inline meant Save could block on a 112 MB download.
    if release_repo_changed {
        let app_handle = app.clone();
        std::thread::spawn(move || {
            let state = app_handle.state::<AppState>();
            match state.manager_service.sync_releases_now() {
                Ok(true) => {
                    let _ = tauri::Emitter::emit(&app_handle, "jawata://settings-changed", ());
                }
                Ok(false) => {}
                Err(error) => crate::studio_log::say(&format!("release re-poll failed: {error}")),
            }
        });
    }
    Ok(dashboard)
}

#[tauri::command]
pub fn redetect_mcp_client_paths(state: State<'_, AppState>) -> Result<ManagerDashboard, String> {
    state.manager_service.redetect_mcp_client_paths()
}

#[tauri::command]
pub fn download_or_update_jawata(state: State<'_, AppState>) -> Result<ManagerDashboard, String> {
    state.manager_service.download_or_update_jawata()
}

#[tauri::command]
pub fn start_runtime(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<RuntimeStatusRecord, String> {
    let started = state.manager_service.start_runtime(&project_id);
    crate::request_canary_round();   // studio#21
    started
}

#[tauri::command]
pub fn stop_runtime(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    project_id: String,
) -> Result<RuntimeStatusRecord, String> {
    let stopped = state.manager_service.stop_runtime(&project_id);
    check_for_newer_engine(app);
    stopped
}

#[tauri::command]
pub fn get_runtime_status(
    state: State<'_, AppState>,
    project_id: String,
) -> Result<RuntimeStatusRecord, String> {
    state.manager_service.get_runtime_status(&project_id)
}

#[tauri::command]
pub fn get_services_inventory(state: State<'_, AppState>) -> Result<ServicesInventory, String> {
    Ok(state.manager_service.get_services_inventory())
}

#[tauri::command]
pub fn clean_logs(state: State<'_, AppState>) -> Result<CleanupSummary, String> {
    state.manager_service.clean_logs()
}

#[tauri::command]
pub fn clean_workspaces(state: State<'_, AppState>) -> Result<CleanupSummary, String> {
    state.manager_service.clean_workspaces()
}

#[tauri::command]
pub fn clean_generated_data(state: State<'_, AppState>) -> Result<CleanupSummary, String> {
    state.manager_service.clean_generated_data()
}

#[tauri::command]
pub fn probe_services(state: State<'_, AppState>) -> Result<ServiceProbeResult, String> {
    state.manager_service.probe_services()
}

/// 28h Stage 21 (h)3: off the main thread, and a panic inside it comes back as an error.
///
/// A synchronous command runs ON THE MAIN THREAD, so a long deploy (VS Code now downloads two extensions and
/// runs `code`) queued every other command behind it, `get_dashboard` included. And when the deploy panicked
/// the page's `invoke` promise never settled, which left "Deploy to agents" greyed for good in the installed
/// 4.4.17. Here the work runs on a blocking worker; a panic there is a `JoinError`, returned as the `Err` the
/// page already knows how to show.
#[tauri::command]
pub async fn deploy_to_agents(
    app: tauri::AppHandle,
    input: DeployToAgentsInput,
) -> Result<DeployToAgentsResult, String> {
    let result = tauri::async_runtime::spawn_blocking({
        let app = app.clone();
        move || {
            let state = app.state::<AppState>();
            state.manager_service.deploy_to_agents(input)
        }
    })
    .await
    .map_err(|e| format!("the deploy stopped unexpectedly: {e}"))?;
    if result.is_ok() {
        // 28h D57 (c): a deploy is where a brain's adapter arrives, so the engine is asked once for every chat brain's models; its catalogue
        // keeps them, and the Seats page then starts nothing. The answer is not shown: a brain that could not be opened is asked again there.
        let servers = app.state::<AppState>().manager_service.knowledge_servers();
        std::thread::spawn(move || {
            let _ = crate::manager_service::engine_models(&servers, None, 180);
        });
    }
    result
}

/// The seat part of a deploy only (C11-4) — what the Seats view runs after a change, so a toggle
/// does not rewrite every client's MCP configuration or start a store load.
#[tauri::command]
pub async fn deploy_seats(app: tauri::AppHandle) -> Result<DeployToAgentsResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        state.manager_service.deploy_seats()
    })
    .await
    .map_err(|e| format!("the seat deploy stopped unexpectedly: {e}"))?
}

#[tauri::command]
pub fn get_quit_prompt_context(state: State<'_, AppState>) -> Result<QuitPromptContext, String> {
    Ok(QuitPromptContext {
        running_services: state.manager_service.running_services_count(),
        tray_enabled: state.manager_service.is_system_tray_enabled(),
    })
}

#[tauri::command]
pub fn perform_quit_action(
    app: AppHandle,
    state: State<'_, AppState>,
    action: QuitAction,
) -> Result<(), String> {
    match action {
        QuitAction::Cancel => Ok(()),
        QuitAction::HideToTray => {
            let window = app
                .get_webview_window("main")
                .ok_or_else(|| "Main window not found".to_string())?;
            window.hide().map_err(|error| error.to_string())?;
            Ok(())
        }
        QuitAction::StopAndQuit => {
            if state.manager_service.has_running_services() {
                state.manager_service.stop_all_runtimes()?;
            }
            app.exit(0);
            Ok(())
        }
        QuitAction::Quit => {
            // Sprint 16 (bugs.md #13): residents are manager-owned — no
            // quit path may orphan them. Best-effort: a stop failure is
            // logged by the service layer and never blocks the exit.
            if state.manager_service.has_running_services() {
                let _ = state.manager_service.stop_all_runtimes();
            }
            app.exit(0);
            Ok(())
        }
    }
}

// ===== Sprint 28b (D2 / D6 / D10): the field view + the seat lane =====

/// jawata-studio#24: per-workspace readability for the dashboard rows.
///
/// A CACHED read of the canary board — no probe, and no canary round requested.
/// `field_status` below deliberately asks for a round; this one must not,
/// because the dashboard polls it every 2.5 seconds.
#[tauri::command]
pub fn workspace_readability(
    state: State<'_, AppState>,
) -> Result<Vec<crate::manager_service::WorkspaceReadability>, String> {
    Ok(state.manager_service.workspace_readability())
}

/// 28k Stage 20: the Eclipse workspaces, running or not, from the notes an Eclipse with the plug-in leaves. The
/// dashboard polls this beside the runtime statuses so a workspace opened or closed in Eclipse shows up without a
/// reload. It reads files and probes one pid per note, so it is cheap and safe on the main thread. The rows carry
/// no action: there is nothing here to start.
#[tauri::command]
pub fn eclipse_workspaces(
    state: State<'_, AppState>,
) -> Result<Vec<crate::eclipse_notes::EclipseWorkspaceRow>, String> {
    Ok(state.manager_service.eclipse_workspace_rows())
}

/// Stop listing one Eclipse workspace (a row that is not running). Nothing is stopped or deleted.
#[tauri::command]
pub fn forget_eclipse_workspace(state: State<'_, AppState>, path: String) -> Result<(), String> {
    state.manager_service.forget_eclipse_workspace(&path)
}

/// Everything the field view and the `/report` tile render: the per-workspace
/// piles, the machine's reach counters and utilization number (with its
/// caveat), the lane state, and the last canary reading.
///
/// Sync on purpose — it is FILE READS ONLY, so it is safe on the main thread
/// and cheap enough for an open view to poll. The canary's HTTP runs on the
/// studio's own timer thread and leaves its verdict behind for this to read.
///
/// studio#21: it also ASKS for a fresh round. Someone looking at the page is
/// the strongest signal that the verdict should be current, and this call was
/// already the moment we learn they are looking. The request is bounded to one
/// pending round, so the 5-second poll of an open view does not become a probe
/// every 5 seconds — it keeps at most one round queued behind the one running.
#[tauri::command]
pub fn field_status(state: State<'_, AppState>) -> Result<crate::field_view::FieldStatus, String> {
    crate::request_canary_round();
    Ok(state.manager_service.field_status())
}

/// Set one or both of the field switches for a workspace.
///
/// THEY ARE TWO SWITCHES, not one with two names. `silenced` is the go-silent
/// checkbox: it stops the periodic reminder the agent speaks. `nudges` is the
/// separate no-nudges switch: it stops the one-line pointer at `/report` that
/// appears in a running session when a shape recurs. Passing `None` for either
/// leaves it exactly as it was — the state file has three writers, and a
/// caller setting one switch must never move the other.
#[tauri::command]
pub fn field_set_silence(
    state: State<'_, AppState>,
    workspace: String,
    nudges: Option<bool>,
    silenced: Option<bool>,
) -> Result<crate::field_view::FieldStatus, String> {
    state
        .manager_service
        .field_set_silence(&workspace, nudges, silenced)
}

// ===== Sprint 28g (D19 / D20): the seats view =====

/// What a VS Code window left for the studio about its colours (D53 (t)); nothing when it left nothing or the file cannot be read.
#[tauri::command]
pub fn editor_theme(state: State<'_, AppState>) -> Option<serde_json::Value> {
    state.manager_service.editor_theme()
}

/// Everything the seats view renders. Sync on purpose — file reads only.
#[tauri::command]
pub fn seats_view(
    state: State<'_, AppState>,
) -> Result<crate::seat_settings::SeatsView, String> {
    Ok(state.manager_service.seats_view())
}

/// The Workflow view's data: who hires whom, what each seat is, and what the engine would refuse.
/// Sync on purpose, like the seats view: file reads only.
#[tauri::command]
pub fn workflow_view(state: State<'_, AppState>) -> Result<crate::workflow::WorkflowView, String> {
    Ok(state.manager_service.workflow_view())
}

/// Which of the named brains this machine has (installed, logged in, the models it lists), as the engine's check reads them (28h, the C26
/// review): the studio asks no program itself. Off the main thread: the engine starts a short program per brain.
#[tauri::command]
pub async fn brains_status(app: tauri::AppHandle, ids: Vec<String>) -> Result<Vec<crate::brains::BrainStatus>, String> {
    on_blocking_thread(app, "brain check failed", move |manager| manager.brains_status_view(&ids)).await
}

/// The version each workspace's engine REPORTS about itself (its own `health_check`), for the status bar: the installed version is a file on
/// disk, the running one is what the process says. Read from the latest reading the engine-reading thread kept: no engine is asked here.
#[tauri::command]
pub async fn engine_versions(app: tauri::AppHandle) -> Result<Vec<crate::manager_service::EngineVersionRow>, String> {
    Ok(app.state::<AppState>().manager_service.engine_versions_view())
}

/// What the page is told when a brain's login, started from it, ended in failure.
#[derive(Clone, serde::Serialize)]
struct BrainLoginFailed {
    brain: String,
    why: String,
}

/// Connects a brain that is not logged in: starts the login command the ENGINE names for it, which opens the browser. The studio does not
/// pick the command itself (the roster is the engine's), and a brain the engine does not know is refused by name.
#[tauri::command]
pub async fn brain_connect(app: tauri::AppHandle, brain: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let servers = app.state::<AppState>().manager_service.knowledge_servers();
        let status = crate::manager_service::engine_brain_status(&servers, std::slice::from_ref(&brain))?;
        let Some(found) = status.into_iter().next() else {
            return Err(format!("the engine does not know a brain called {brain}"));
        };
        let (told, label) = (app.clone(), brain.clone());
        crate::brains::connect(&found.login_command, move |why| {
            let _ = tauri::Emitter::emit(&told, "jawata://brain-login-failed", BrainLoginFailed { brain: label, why });
        })
    })
    .await
    .map_err(|e| format!("connect failed: {e}"))?
}

/// One test run through a brain, as the engine runs it (it answers one word, in an empty folder), so a brain or model is chosen only once it
/// answered. The model is named as a Brain list shows it; the engine gives the program's command line what it takes. Off the main thread: a
/// run takes seconds.
#[tauri::command]
pub async fn brain_probe(app: tauri::AppHandle, brain: String, model: Option<String>) -> Result<crate::brains::ProbeResult, String> {
    on_blocking_thread(app, "test run failed", move |manager| manager.brain_probe_view(&brain, model.as_deref())).await
}

/// D56 (f), 28h D57 (c): the model names a conversation brain's own session offers, less its own default, read from the engine's one
/// catalogue, so every seat is offered the names main is and the engine accepts. Off the main thread: the engine's first ask of a brain
/// opens one session of it, which takes seconds.
#[tauri::command]
pub async fn conversation_models(app: tauri::AppHandle, brain: String) -> Result<Vec<String>, String> {
    on_blocking_thread(app, "model list failed", move |manager| manager.conversation_models_view(&brain)).await
}

/// Save the seats' shown choices as a named configuration. Off the main thread: it asks the engine.
#[tauri::command]
pub async fn seat_config_save(app: tauri::AppHandle, name: String) -> Result<crate::seat_settings::SeatsView, String> {
    on_blocking_thread(app, "saving the configuration failed", move |manager| manager.seat_config_save(&name)).await
}

/// Store a named configuration's choices. Off the main thread: one engine call per role.
#[tauri::command]
pub async fn seat_config_apply(app: tauri::AppHandle, name: String) -> Result<crate::seat_settings::SeatsView, String> {
    on_blocking_thread(app, "picking the configuration failed", move |manager| manager.seat_config_apply(&name)).await
}

/// Change ONE setting of ONE seat (on/off, clients, brain, or reset to shipped) and return the
/// refreshed view. A seat that does not exist, a client the deploy does not write seat commands
/// for, and an empty brain are refused with a message; nothing is written on a refusal.
#[tauri::command]
pub fn seat_change(
    state: State<'_, AppState>,
    seat: String,
    change: crate::seat_settings::SeatChange,
) -> Result<crate::seat_settings::SeatsView, String> {
    state.manager_service.seat_change(&seat, change)
}

#[cfg(all(test, not(windows)))]
mod on_blocking_thread_tests {
    use super::*;
    use crate::manager_service::engine_switch_fixture::EngineSwitch;

    fn app_over(fixture: &mut EngineSwitch) -> tauri::App<tauri::test::MockRuntime> {
        let app = tauri::test::mock_app();
        app.manage(AppState { manager_service: fixture.take_service() });
        app
    }

    #[test]
    fn on_blocking_thread_hands_the_worker_the_manager_of_the_app_state() {
        let mut fixture = EngineSwitch::new("on-blocking-manager");
        let app = app_over(&mut fixture);

        let got = tauri::async_runtime::block_on(on_blocking_thread(
            app.handle().clone(),
            "status task failed",
            |manager| Ok(manager.knowledge_status_view().len()),
        ));

        assert_eq!(got, Ok(1), "the worker asked the manager of the app state, which knows one workspace");
    }

    #[test]
    fn on_blocking_thread_answers_a_panicking_worker_with_the_failure_text() {
        let mut fixture = EngineSwitch::new("on-blocking-panic");
        let app = app_over(&mut fixture);

        let got = tauri::async_runtime::block_on(on_blocking_thread(
            app.handle().clone(),
            "status task failed",
            |_manager| -> Result<usize, String> { panic!("boom") },
        ));

        let text = got.expect_err("a worker that panics is an error");
        assert!(text.starts_with("status task failed: "), "the failure text, a colon and a space, then the reason: {text}");
    }

    #[test]
    fn on_blocking_thread_passes_a_worker_error_through_unwrapped() {
        let mut fixture = EngineSwitch::new("on-blocking-error");
        let app = app_over(&mut fixture);

        let got = tauri::async_runtime::block_on(on_blocking_thread(
            app.handle().clone(),
            "status task failed",
            |_manager| Err::<usize, String>("x".to_string()),
        ));

        assert_eq!(got, Err("x".to_string()), "the worker's own error is not wrapped in the failure text");
    }
}
