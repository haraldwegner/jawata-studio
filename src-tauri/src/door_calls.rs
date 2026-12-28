//! The table of the calls the studio's door serves: the manager-owned calls of the page, each by its port name, over the
//! application handle. A call here runs the same manager method as the command of the same name, and its follow-up
//! (the release check, the model warm-up), so the answer through the door equals the answer through Tauri's `invoke`.
//!
//! Host side: this file may use Tauri and `studio_door`; the manager object knows neither.

use crate::manager_service::call_table::{ManagerAccess, ManagerTable};
use crate::manager_service::ManagerService;
use crate::studio_door::CallTable;
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};

#[cfg(test)]
pub use crate::manager_service::call_table::DOOR_CALL_NAMES;

/// The application's manager and its one background call, for the table over the manager.
pub(crate) struct AppAccess<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> ManagerAccess for AppAccess<R> {
    fn manager(&self) -> &ManagerService {
        &self.app.state::<crate::AppState>().inner().manager_service
    }

    fn answer_editor_update(&self, id: &str, update: bool) -> Result<(), String> {
        crate::editor_launch::answer_in_background(&self.app, id, update)
    }
}

/// The door's table of calls over the application: the manager of the application serves them.
pub(crate) fn app_table<R: Runtime>(app: AppHandle<R>) -> ManagerTable<AppAccess<R>> {
    ManagerTable::new(AppAccess { app })
}

/// Runs one call of the table off the caller's thread, so a slow manager call does not hold the thread that asked for it.
/// A call the table does not serve answers an error naming it; a failed background task answers its own error.
pub(crate) async fn call_off_the_caller(table: std::sync::Arc<dyn CallTable>, name: String, args: Value) -> Result<Value, String> {
    let named = name.clone();
    match tauri::async_runtime::spawn_blocking(move || table.call(&name, args)).await {
        Err(e) => Err(format!("port call task failed: {e}")),
        Ok(None) => Err(format!("no manager call named `{named}`")),
        Ok(Some(answer)) => answer,
    }
}

/// The port's call of the manager's table over the application: the same table the studio's door serves, run off the caller's thread.
#[tauri::command]
pub async fn port_call<R: tauri::Runtime>(app: AppHandle<R>, name: String, args: Value) -> Result<Value, String> {
    call_off_the_caller(std::sync::Arc::new(app_table(app)), name, args).await
}

#[cfg(all(test, not(windows)))]
pub(crate) mod contract_tests {
    use super::*;
    use crate::manager_service::engine_switch_fixture::EngineSwitch;
    use crate::studio_door::{Door, EventStream};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tauri::test::MockRuntime;

    /// Calls that no sandbox makes safe, so they are not run and are left out of the compared count: `downloadOrUpdateJawata`
    /// fetches the latest release over the network before anything else; `javaStatus` reads the network too (the engine's
    /// version file); `languageVerticals` runs the machine's own `clangd`.
    pub(crate) const UNSAFE: [&str; 3] = ["downloadOrUpdateJawata", "javaStatus", "languageVerticals"];
    /// Fleet calls: run over a manager that holds no project, so no engine process is started.
    const EMPTIED: [&str; 4] = ["startAllRuntimes", "stopAllRuntimes", "reloadAllRuntimes", "startWorkspaces"];
    /// Calls that would start a real JVM on the fixture's jar (not a jar): what such a JVM's death says depends on whether the OS
    /// reports the closed pipe on the write or on the read, so these run with no jar at all; the manager answers at once, with
    /// no process, the same words in both transports (C3 fix 3b).
    const NO_JAR: [&str; 1] = ["probeServices"];

    /// A mock app over a fresh sandboxed manager, with the 46 commands registered and one mock window to invoke them from.
    pub(crate) struct World {
        window: tauri::WebviewWindow<MockRuntime>,
        app: tauri::App<MockRuntime>,
        _fixture: EngineSwitch,
        pub(crate) dir: String,
        pub(crate) project_id: String,
        settings: Value,
    }

    /// Every absolute path in the settings lies inside the sandbox: a call then writes nowhere else.
    fn assert_sandboxed(value: &Value, dir: &str) {
        match value {
            Value::String(text) if text.starts_with('/') => assert!(text.starts_with(dir), "a path outside the sandbox: {text}"),
            Value::Array(items) => items.iter().for_each(|item| assert_sandboxed(item, dir)),
            Value::Object(fields) => fields.values().for_each(|item| assert_sandboxed(item, dir)),
            _ => {}
        }
    }

    /// The fixture of the contract tests: a sandboxed manager, as `world_with_releases` with its own release manager.
    pub(crate) fn world(label: &str, emptied: bool) -> World {
        world_with_releases(label, emptied, None)
    }

    /// The fixture of the contract tests: a sandboxed manager, with `release_manager` in place of its own when one is given.
    pub(crate) fn world_with_releases(label: &str, emptied: bool, release_manager: Option<crate::release_manager::ReleaseManager>) -> World {
        let mut fixture = EngineSwitch::new(label);
        let dir = fixture.dir().display().to_string();
        // The Eclipse workspaces the manager lists come from notes in a folder: an empty folder of the sandbox, so the
        // answer never depends on an Eclipse running on this machine (C3 fix 3).
        let notes = fixture.dir().join("eclipse-notes");
        std::fs::create_dir_all(&notes).expect("an empty notes folder");
        let service = fixture.take_service().with_eclipse_notes_dir(notes);
        let service = match release_manager {
            Some(manager) => service.with_release_manager_for_tests(manager),
            None => service,
        };
        let dashboard = service.load_dashboard().expect("a dashboard");
        let project_id = dashboard.projects[0].id.clone();
        let mut settings = serde_json::to_value(&dashboard.settings).expect("settings as JSON");
        assert!(settings["dataRoot"].as_str().is_some_and(|root| root.starts_with(&dir)), "the data root is inside the sandbox");
        assert_sandboxed(&settings, &dir);
        // no release check may reach the network from a follow-up
        settings["autoCheckForUpdates"] = json!(false);
        service.update_settings(serde_json::from_value(settings.clone()).expect("settings as input")).expect("settings saved");
        if emptied {
            service.delete_all_projects().expect("no project left");
        }
        let app = tauri::test::mock_builder()
            .manage(crate::AppState { manager_service: service })
            .invoke_handler(tauri::generate_handler![
                crate::wizard_commands::java_status,
                crate::wizard_commands::language_verticals,
                crate::wizard_commands::clangd_check,
                crate::wizard_commands::license_status,
                crate::commands::update_settings,
                crate::commands::workflow_view,
                crate::commands::get_dashboard,
                crate::commands::add_project,
                crate::commands::set_project_workspace,
                crate::commands::rename_workspace,
                crate::commands::set_workspace_max_heap,
                crate::commands::set_workspace_plans_folder_command,
                crate::commands::set_workspace_debuggable,
                crate::commands::delete_workspace,
                crate::commands::rename_project,
                crate::commands::delete_project,
                crate::commands::start_all_runtimes,
                crate::commands::stop_all_runtimes,
                crate::commands::reload_all_runtimes,
                crate::commands::start_workspaces,
                crate::commands::fleet_start_running,
                crate::commands::delete_all_projects,
                crate::commands::discover_workspace_projects,
                crate::commands::scan_folder_for_projects,
                crate::commands::import_workspace_projects,
                crate::commands::permissions_view,
                crate::commands::save_permissions,
                crate::commands::redetect_mcp_client_paths,
                crate::commands::download_or_update_jawata,
                crate::commands::start_runtime,
                crate::commands::stop_runtime,
                crate::commands::get_runtime_status,
                crate::commands::get_services_inventory,
                crate::commands::clean_logs,
                crate::commands::clean_workspaces,
                crate::commands::clean_generated_data,
                crate::commands::probe_services,
                crate::commands::deploy_to_agents,
                crate::commands::deploy_seats,
                crate::commands::workspace_readability,
                crate::commands::eclipse_workspaces,
                crate::commands::forget_eclipse_workspace,
                crate::commands::editor_update_prompts,
                crate::commands::answer_editor_update,
                crate::commands::resolution_status,
                crate::commands::engine_versions,
            ])
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("a mock app");
        let window = tauri::WebviewWindowBuilder::new(&app, "main", tauri::WebviewUrl::default()).build().expect("a mock window");
        World { window, app, _fixture: fixture, dir, project_id, settings }
    }

    /// The JSON body of one call: the page's camelCase keys, with the arguments of the safety rule (an unknown id where a
    /// call would otherwise start a process or delete a workspace; the sandbox's own folders everywhere else).
    pub(crate) fn body_of(call: &str, world: &World) -> Value {
        let dir = &world.dir;
        let id = &world.project_id;
        match call {
            "updateSettings" => json!({ "input": world.settings }),
            "addProject" => json!({ "input": { "name": "beta", "projectPath": format!("{dir}/beta"), "workspaceName": "beta-ws" } }),
            "setProjectWorkspace" => json!({ "input": { "projectId": id, "workspaceName": "alpha-ws-2" } }),
            "renameWorkspace" => json!({ "input": { "oldName": "alpha-ws", "newName": "alpha-renamed" } }),
            "setWorkspaceMaxHeap" => json!({ "workspaceName": "alpha-ws", "maxHeapMb": 2048 }),
            "setWorkspacePlansFolder" => json!({ "workspaceName": "alpha-ws", "folder": format!("{dir}/plans") }),
            "setWorkspaceDebuggable" => json!({ "workspaceName": "alpha-ws", "debuggable": true }),
            "deleteWorkspace" => json!({ "workspaceName": "no-such-workspace" }),
            "startWorkspaces" => json!({ "workspaceNames": [] }),
            "renameProject" => json!({ "input": { "projectId": id, "name": "alpha-2" } }),
            "deleteProject" => json!({ "projectId": "no-such-project" }),
            "discoverWorkspaceProjects" => json!({ "workspaceFile": format!("{dir}/none.code-workspace") }),
            "scanFolderForProjects" => json!({ "folder": format!("{dir}/no-such-folder") }),
            "importWorkspaceProjects" => json!({ "input": { "workspaceFile": format!("{dir}/none.code-workspace"), "scanFolder": "", "selectedPaths": [], "workspaceName": "imported-ws" } }),
            "savePermissions" => json!({ "allow": [], "deny": [], "environment": [], "shellWithoutHooks": "" }),
            "startRuntime" | "stopRuntime" => json!({ "projectId": "no-such-project" }),
            "getRuntimeStatus" => json!({ "projectId": id }),
            "deployToAgents" => json!({ "input": { "mode": "dryRun", "targetClients": ["claude"] } }),
            "forgetEclipseWorkspace" => json!({ "path": format!("{dir}/eclipse-workspace") }),
            "answerEditorUpdate" => json!({ "id": "no-such-prompt", "update": false }),
            _ => json!({}),
        }
    }

    // engineActivity is the studio-wide line of what the manager is doing to the engine (engine_activity.rs, a process-wide static): any test that installs an engine sets it between the two calls, so it is not part of a call's answer.
    fn without_durations(value: Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.into_iter().map(without_durations).collect()),
            Value::Object(fields) => Value::Object(fields.into_iter().filter(|(key, _)| key != "durationMs" && key != "engineActivity").map(|(key, item)| (key, without_durations(item))).collect()),
            other => other,
        }
    }

    #[test]
    fn door_contract_drops_the_process_wide_engine_activity_line_and_keeps_the_rest() {
        let input: Value = serde_json::from_str(r#"{"engineActivity":"x","durationMs":5,"kept":{"engineActivity":"y","durationMs":1,"name":"a"},"rows":[{"engineActivity":"z","id":1}]}"#).unwrap();
        let expected: Value = serde_json::from_str(r#"{"kept":{"name":"a"},"rows":[{"id":1}]}"#).unwrap();
        assert_eq!(without_durations(input), expected);
    }

    /// What two fixtures differ in by construction: the sandbox folder, the fixture project's id, the probe's own run time
    /// (`durationMs`, dropped from every answer), and the id of the project `addProject` creates, which is its name and the
    /// millisecond it was made in (`beta-<ms>` is read as `beta-<ms>`). Nothing else is changed.
    pub(crate) fn normalised(call: &str, answer: Result<Value, String>, world: &World) -> Result<Value, String> {
        let clean = |text: String| text.replace(&world.dir, "<fixture>").replace(&world.project_id, "<project-id>");
        match answer {
            Ok(mut value) => {
                if call == "addProject" {
                    if let Some(id) = value["id"].as_str().and_then(|id| id.rsplit_once('-')).map(|(name, _)| format!("{name}-<ms>")) {
                        value["id"] = Value::String(id);
                    }
                }
                Ok(serde_json::from_str(&clean(without_durations(value).to_string())).expect("JSON again"))
            }
            Err(text) => Err(clean(text)),
        }
    }

    pub(crate) fn through_invoke(world: &World, call: &str, body: Value) -> Result<Value, String> {
        let command = DOOR_CALL_NAMES.iter().find(|(port, _)| *port == call).expect("a served name").1;
        let request = tauri::webview::InvokeRequest {
            cmd: command.to_string(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "http://tauri.localhost".parse().expect("a url"),
            body: tauri::ipc::InvokeBody::Json(body),
            headers: Default::default(),
            invoke_key: tauri::test::INVOKE_KEY.to_string(),
        };
        match tauri::test::get_ipc_response(&world.window, request) {
            Ok(answer) => Ok(answer.deserialize::<Value>().expect("a JSON answer")),
            Err(Value::String(text)) => Err(text),
            Err(other) => Err(other.to_string()),
        }
    }

    struct RunningDoor {
        _door: Door,
        folder: std::path::PathBuf,
        url: String,
        key: String,
    }

    impl Drop for RunningDoor {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn door_over(world: &World) -> RunningDoor {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("jawata-door-{}-contract-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&folder);
        let door = Door::start(
            "127.0.0.1:0".parse().expect("an address"),
            &folder,
            Arc::new(app_table(world.app.handle().clone())),
            Arc::new(EventStream::new()),
        )
        .expect("the door starts on the loopback");
        let written: Value = serde_json::from_str(&std::fs::read_to_string(folder.join(crate::studio_door::KEY_FILE)).expect("the key file")).expect("JSON");
        let url = written["url"].as_str().expect("a url").to_string();
        let key = written["key"].as_str().expect("a key").to_string();
        RunningDoor { _door: door, folder, url, key }
    }

    fn client() -> reqwest::blocking::Client {
        reqwest::blocking::Client::builder().no_proxy().timeout(std::time::Duration::from_secs(120)).build().expect("a client")
    }

    pub(crate) fn through_door(world: &World, call: &str, body: &Value) -> Result<Value, String> {
        let door = door_over(world);
        let answer = client().post(format!("{}/call/{call}", door.url)).bearer_auth(&door.key).body(body.to_string()).send().expect("an answer");
        let status = answer.status().as_u16();
        let text = answer.text().expect("a body");
        if status != 200 {
            return Err(format!("the door answered {status}: {text}"));
        }
        let parsed: Value = serde_json::from_str(&text).expect("a JSON body");
        match parsed.get("err") {
            Some(Value::String(error)) => Err(error.clone()),
            _ => Ok(parsed["ok"].clone()),
        }
    }

    #[test]
    fn door_contract_each_manager_call_answers_equal_through_invoke_and_the_door() {
        let names_world = world("contract-names", false);
        let served_names = app_table(names_world.app.handle().clone()).names();
        let served = DOOR_CALL_NAMES.iter().filter(|(port, _)| served_names.iter().any(|name| name == port)).count();
        drop(names_world);

        let mut compared = 0;
        let mut differing = Vec::new();
        for (port, _) in DOOR_CALL_NAMES {
            if UNSAFE.contains(&port) {
                continue;
            }
            let emptied = EMPTIED.contains(&port);
            let first = world(&format!("contract-invoke-{port}"), emptied);
            if NO_JAR.contains(&port) {
                std::fs::remove_file(format!("{}/jawata.jar", first.dir)).expect("the fixture's jar to remove");
            }
            let by_invoke = normalised(port, through_invoke(&first, port, body_of(port, &first)), &first);
            let second = world(&format!("contract-door-{port}"), emptied);
            if NO_JAR.contains(&port) {
                std::fs::remove_file(format!("{}/jawata.jar", second.dir)).expect("the fixture's jar to remove");
            }
            let by_door = normalised(port, through_door(&second, port, &body_of(port, &second)), &second);
            compared += 1;
            if by_invoke != by_door {
                differing.push(format!("{port}: invoke {by_invoke:?} / door {by_door:?}"));
            }
        }
        assert!(differing.is_empty(), "{} call(s) answer differently: {}", differing.len(), differing.join("\n"));
        assert_eq!(served, 46, "the table serves the 46 names");
        assert_eq!(compared, 46 - UNSAFE.len(), "every call that is safe to run was compared");
    }

    #[test]
    fn door_contract_refuses_every_served_call_without_the_key() {
        let world = world("contract-nokey", false);
        let names = app_table(world.app.handle().clone()).names();
        assert_eq!(names.len(), 46, "the table serves 46 names");
        let door = door_over(&world);
        let mut posted = 0;
        for name in &names {
            let without = client().post(format!("{}/call/{name}", door.url)).body("{}").send().expect("an answer");
            assert_eq!(without.status().as_u16(), 401, "{name} without the key");
            let wrong = client().post(format!("{}/call/{name}", door.url)).bearer_auth(crate::studio_door::wrong_key_of(&door.key)).body("{}").send().expect("an answer");
            assert_eq!(wrong.status().as_u16(), 401, "{name} with a wrong key");
            posted += 1;
        }
        assert_eq!(posted, 46);
    }

    #[test]
    fn door_contract_serves_exactly_the_manager_owned_names() {
        let world = world("contract-names-exact", false);
        let mut served = app_table(world.app.handle().clone()).names();
        served.sort();
        let mut expected: Vec<String> = DOOR_CALL_NAMES.iter().map(|(port, _)| port.to_string()).collect();
        expected.sort();
        assert_eq!(served, expected, "exactly the 46 names of DOOR_CALL_NAMES");
        let door = door_over(&world);
        for foreign in ["knowledgeStatus", "setAutostartOnBoot", "getQuitPromptContext"] {
            let answer = client().post(format!("{}/call/{foreign}", door.url)).bearer_auth(&door.key).body("{}").send().expect("an answer");
            assert_eq!(answer.status().as_u16(), 404, "{foreign} is not the manager's");
        }
    }

    #[test]
    fn door_contract_a_missing_argument_answers_an_err_naming_it() {
        let world = world("contract-missing-arg", false);
        let door = door_over(&world);
        let answer = client().post(format!("{}/call/addProject", door.url)).bearer_auth(&door.key).body("").send().expect("an answer");
        assert_eq!(answer.status().as_u16(), 200);
        let body: Value = answer.json().expect("JSON");
        let error = body["err"].as_str().unwrap_or_else(|| panic!("an err answer: {body}"));
        assert!(error.contains("input"), "the err names the missing key: {error}");
    }
}

#[cfg(test)]
mod port_call_tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;
    use std::thread::ThreadId;

    /// A table of the tests' own: it records the thread each call runs on, and answers two names and no others.
    struct RecordingTable {
        seen_on: Mutex<Option<ThreadId>>,
    }

    impl CallTable for RecordingTable {
        fn names(&self) -> Vec<String> {
            Vec::new()
        }

        fn call(&self, name: &str, _args: Value) -> Option<Result<Value, String>> {
            *self.seen_on.lock().expect("the lock") = Some(std::thread::current().id());
            match name {
                "probe" => Some(Ok(json!({"seen": true}))),
                "bad" => Some(Err("boom".to_string())),
                _ => None,
            }
        }
    }

    #[test]
    fn port_call_runs_the_table_off_the_callers_thread() {
        let table = std::sync::Arc::new(RecordingTable { seen_on: Mutex::new(None) });
        let caller = std::thread::current().id();
        let answer = tauri::async_runtime::block_on(call_off_the_caller(table.clone(), "probe".to_string(), json!({})));
        assert_eq!(answer, Ok(json!({"seen": true})));
        let ran_on = table.seen_on.lock().expect("the lock").expect("the table ran");
        assert_ne!(ran_on, caller, "the table ran on the caller's thread");
    }

    #[test]
    fn port_call_answers_the_tables_value_and_error_unchanged() {
        let table = std::sync::Arc::new(RecordingTable { seen_on: Mutex::new(None) });
        let value = tauri::async_runtime::block_on(call_off_the_caller(table.clone(), "probe".to_string(), json!({})));
        assert_eq!(value, Ok(json!({"seen": true})));
        let error = tauri::async_runtime::block_on(call_off_the_caller(table.clone(), "bad".to_string(), json!({})));
        assert_eq!(error, Err("boom".to_string()));
    }

    #[test]
    fn port_call_names_a_call_the_table_does_not_serve() {
        let table = std::sync::Arc::new(RecordingTable { seen_on: Mutex::new(None) });
        let answer = tauri::async_runtime::block_on(call_off_the_caller(table.clone(), "nothing".to_string(), json!({})));
        let text = answer.expect_err("an unknown name is an error");
        assert!(text.contains("nothing"), "the error names the call: {text}");
    }
}
