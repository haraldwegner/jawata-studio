//! The table of the calls the studio's door serves: the manager-owned calls of the page, each by its port name, over the
//! application handle. A call here runs the same manager method as the command of the same name, and its follow-up
//! (the release check, the model warm-up), so the answer through the door equals the answer through Tauri's `invoke`.
//!
//! Host side: this file may use Tauri and `studio_door`; the manager object knows neither.

use crate::studio_door::CallTable;
use serde_json::Value;
use tauri::{AppHandle, Runtime};

/// The port name of each call the door serves and the name of the command that serves the same call through `invoke`.
pub const DOOR_CALL_NAMES: [(&str, &str); 38] = [
    ("updateSettings", "update_settings"),
    ("workflowView", "workflow_view"),
    ("getDashboard", "get_dashboard"),
    ("addProject", "add_project"),
    ("setProjectWorkspace", "set_project_workspace"),
    ("renameWorkspace", "rename_workspace"),
    ("setWorkspaceMaxHeap", "set_workspace_max_heap"),
    ("setWorkspacePlansFolder", "set_workspace_plans_folder_command"),
    ("setWorkspaceDebuggable", "set_workspace_debuggable"),
    ("deleteWorkspace", "delete_workspace"),
    ("renameProject", "rename_project"),
    ("deleteProject", "delete_project"),
    ("startAllRuntimes", "start_all_runtimes"),
    ("stopAllRuntimes", "stop_all_runtimes"),
    ("reloadAllRuntimes", "reload_all_runtimes"),
    ("deleteAllProjects", "delete_all_projects"),
    ("discoverWorkspaceProjects", "discover_workspace_projects"),
    ("scanFolderForProjects", "scan_folder_for_projects"),
    ("importWorkspaceProjects", "import_workspace_projects"),
    ("permissionsView", "permissions_view"),
    ("savePermissions", "save_permissions"),
    ("redetectMcpClientPaths", "redetect_mcp_client_paths"),
    ("downloadOrUpdateJawata", "download_or_update_jawata"),
    ("startRuntime", "start_runtime"),
    ("stopRuntime", "stop_runtime"),
    ("getRuntimeStatus", "get_runtime_status"),
    ("getServicesInventory", "get_services_inventory"),
    ("cleanLogs", "clean_logs"),
    ("cleanWorkspaces", "clean_workspaces"),
    ("cleanGeneratedData", "clean_generated_data"),
    ("probeServices", "probe_services"),
    ("deployToAgents", "deploy_to_agents"),
    ("deploySeats", "deploy_seats"),
    ("workspaceReadability", "workspace_readability"),
    ("eclipseWorkspaces", "eclipse_workspaces"),
    ("forgetEclipseWorkspace", "forget_eclipse_workspace"),
    ("editorUpdatePrompts", "editor_update_prompts"),
    ("answerEditorUpdate", "answer_editor_update"),
];

/// The table over the application: serves [`DOOR_CALL_NAMES`].
pub struct AppTable<R: Runtime> {
    app: AppHandle<R>,
}

impl<R: Runtime> AppTable<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self { app }
    }
}

impl<R: Runtime> CallTable for AppTable<R> {
    fn names(&self) -> Vec<String> {
        DOOR_CALL_NAMES.iter().map(|(port, _)| port.to_string()).collect()
    }

    fn call(&self, name: &str, args: Value) -> Option<Result<Value, String>> {
        DOOR_CALL_NAMES.iter().any(|(port, _)| *port == name).then(|| self.run(name, &args))
    }
}

/// One argument of a call, decoded from its camelCase key as Tauri decodes a command's argument; a key that is absent
/// reads as `null`, which is `None` for an optional argument and a refusal for any other.
fn arg<T: serde::de::DeserializeOwned>(args: &Value, key: &str, call: &str) -> Result<T, String> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null))
        .map_err(|e| format!("invalid args `{key}` for call `{call}`: {e}"))
}

/// What a command's `Ok` becomes on the wire.
fn wire<T: serde::Serialize>(answer: Result<T, String>) -> Result<Value, String> {
    serde_json::to_value(answer?).map_err(|e| e.to_string())
}

impl<R: Runtime> AppTable<R> {
    /// Runs the manager method the command of this name runs, on this thread, with the command's follow-up.
    fn run(&self, call: &str, args: &Value) -> Result<Value, String> {
        use crate::commands::in_background;
        use tauri::Manager;
        let state = self.app.state::<crate::AppState>();
        let manager = &state.manager_service;
        let app = self.app.clone();
        match call {
            "updateSettings" => {
                let (dashboard, release_repo_changed) = manager.update_settings(arg(args, "input", call)?)?;
                if release_repo_changed {
                    in_background(app, |manager| manager.resync_releases_now());
                }
                wire(Ok(dashboard))
            }
            "workflowView" => wire(Ok(manager.workflow_view())),
            "getDashboard" => wire(manager.load_dashboard()),
            "addProject" => wire(manager.add_project(arg(args, "input", call)?)),
            "setProjectWorkspace" => wire(manager.set_project_workspace(arg(args, "input", call)?)),
            "renameWorkspace" => wire(manager.rename_workspace(arg(args, "input", call)?)),
            "setWorkspaceMaxHeap" => {
                let workspace_name: String = arg(args, "workspaceName", call)?;
                let max_heap_mb: Option<u32> = arg(args, "maxHeapMb", call)?;
                wire(manager.set_workspace_max_heap(&workspace_name, max_heap_mb))
            }
            "setWorkspacePlansFolder" => {
                let workspace_name: String = arg(args, "workspaceName", call)?;
                let folder: Option<String> = arg(args, "folder", call)?;
                wire(manager.set_workspace_plans_folder(&workspace_name, folder))
            }
            "setWorkspaceDebuggable" => {
                let workspace_name: String = arg(args, "workspaceName", call)?;
                let debuggable: bool = arg(args, "debuggable", call)?;
                wire(manager.set_workspace_debuggable(&workspace_name, debuggable))
            }
            "deleteWorkspace" => {
                let workspace_name: String = arg(args, "workspaceName", call)?;
                wire(manager.delete_workspace(&workspace_name))
            }
            "renameProject" => wire(manager.rename_project(arg(args, "input", call)?)),
            "deleteProject" => {
                let project_id: String = arg(args, "projectId", call)?;
                wire(manager.delete_project(&project_id))
            }
            "startAllRuntimes" => wire(manager.start_all_runtimes_and_ask_canary()),
            "stopAllRuntimes" => {
                let dashboard = manager.stop_all_runtimes_and_ask_canary();
                in_background(app, |manager| manager.check_for_newer_engine_now());
                wire(dashboard)
            }
            "reloadAllRuntimes" => {
                let dashboard = manager.reload_all_runtimes_and_ask_canary();
                in_background(app, |manager| manager.check_for_newer_engine_now());
                wire(dashboard)
            }
            "deleteAllProjects" => wire(manager.delete_all_projects()),
            "discoverWorkspaceProjects" => {
                let workspace_file: String = arg(args, "workspaceFile", call)?;
                wire(manager.discover_workspace_projects(&workspace_file))
            }
            "scanFolderForProjects" => {
                let folder: String = arg(args, "folder", call)?;
                wire(manager.scan_folder_for_projects(&folder))
            }
            "importWorkspaceProjects" => wire(manager.import_workspace_projects(arg(args, "input", call)?)),
            "permissionsView" => wire(manager.permissions_view()),
            "savePermissions" => {
                let allow: Vec<String> = arg(args, "allow", call)?;
                let deny: Vec<String> = arg(args, "deny", call)?;
                let environment: Vec<String> = arg(args, "environment", call)?;
                let shell_without_hooks: String = arg(args, "shellWithoutHooks", call)?;
                wire(manager.permissions_save(&allow, &deny, &environment, &shell_without_hooks))
            }
            "redetectMcpClientPaths" => wire(manager.redetect_mcp_client_paths()),
            "downloadOrUpdateJawata" => wire(manager.download_or_update_jawata()),
            "startRuntime" => {
                let project_id: String = arg(args, "projectId", call)?;
                wire(manager.start_runtime_and_ask_canary(&project_id))
            }
            "stopRuntime" => {
                let project_id: String = arg(args, "projectId", call)?;
                let stopped = manager.stop_runtime(&project_id);
                in_background(app, |manager| manager.check_for_newer_engine_now());
                wire(stopped)
            }
            "getRuntimeStatus" => {
                let project_id: String = arg(args, "projectId", call)?;
                wire(manager.get_runtime_status(&project_id))
            }
            "getServicesInventory" => wire(Ok(manager.get_services_inventory())),
            "cleanLogs" => wire(manager.clean_logs()),
            "cleanWorkspaces" => wire(manager.clean_workspaces()),
            "cleanGeneratedData" => wire(manager.clean_generated_data()),
            "probeServices" => wire(manager.probe_services()),
            "deployToAgents" => {
                let result = manager.deploy_to_agents(arg(args, "input", call)?);
                if result.is_ok() {
                    in_background(app, |manager| manager.warm_conversation_models());
                }
                wire(result)
            }
            "deploySeats" => wire(manager.deploy_seats()),
            "workspaceReadability" => wire(Ok(manager.workspace_readability())),
            "eclipseWorkspaces" => wire(Ok(manager.eclipse_workspace_rows())),
            "forgetEclipseWorkspace" => {
                let path: String = arg(args, "path", call)?;
                wire(manager.forget_eclipse_workspace(&path))
            }
            "editorUpdatePrompts" => wire(Ok(manager.editor_update_prompts())),
            "answerEditorUpdate" => {
                let id: String = arg(args, "id", call)?;
                let update: bool = arg(args, "update", call)?;
                wire(crate::editor_launch::answer_in_background(&self.app, &id, update))
            }
            other => Err(format!("the door has no call `{other}`")),
        }
    }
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

    /// Calls that no sandbox makes safe: `downloadOrUpdateJawata` fetches the latest release over the network before
    /// anything else. They are not run, and are left out of the compared count.
    pub(crate) const UNSAFE: [&str; 1] = ["downloadOrUpdateJawata"];
    /// Fleet calls: run over a manager that holds no project, so no engine process is started.
    const EMPTIED: [&str; 3] = ["startAllRuntimes", "stopAllRuntimes", "reloadAllRuntimes"];
    /// Calls that would start a real JVM on the fixture's jar (not a jar): what such a JVM's death says depends on whether the OS
    /// reports the closed pipe on the write or on the read, so these run with no jar at all; the manager answers at once, with
    /// no process, the same words in both transports (C3 fix 3b).
    const NO_JAR: [&str; 1] = ["probeServices"];

    /// A mock app over a fresh sandboxed manager, with the 38 commands registered and one mock window to invoke them from.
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

    pub(crate) fn world(label: &str, emptied: bool) -> World {
        let mut fixture = EngineSwitch::new(label);
        let dir = fixture.dir().display().to_string();
        // The Eclipse workspaces the manager lists come from notes in a folder: an empty folder of the sandbox, so the
        // answer never depends on an Eclipse running on this machine (C3 fix 3).
        let notes = fixture.dir().join("eclipse-notes");
        std::fs::create_dir_all(&notes).expect("an empty notes folder");
        let service = fixture.take_service().with_eclipse_notes_dir(notes);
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

    fn without_durations(value: Value) -> Value {
        match value {
            Value::Array(items) => Value::Array(items.into_iter().map(without_durations).collect()),
            Value::Object(fields) => Value::Object(fields.into_iter().filter(|(key, _)| key != "durationMs").map(|(key, item)| (key, without_durations(item))).collect()),
            other => other,
        }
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
            Arc::new(AppTable::new(world.app.handle().clone())),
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
        let served_names = AppTable::new(names_world.app.handle().clone()).names();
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
        assert_eq!(served, 38, "the table serves the 38 names");
        assert_eq!(compared, 38 - UNSAFE.len(), "every call that is safe to run was compared");
    }

    #[test]
    fn door_contract_refuses_every_served_call_without_the_key() {
        let world = world("contract-nokey", false);
        let names = AppTable::new(world.app.handle().clone()).names();
        assert_eq!(names.len(), 38, "the table serves 38 names");
        let door = door_over(&world);
        let mut posted = 0;
        for name in &names {
            let without = client().post(format!("{}/call/{name}", door.url)).body("{}").send().expect("an answer");
            assert_eq!(without.status().as_u16(), 401, "{name} without the key");
            let wrong = client().post(format!("{}/call/{name}", door.url)).bearer_auth(format!("{}0", &door.key[..63])).body("{}").send().expect("an answer");
            assert_eq!(wrong.status().as_u16(), 401, "{name} with a wrong key");
            posted += 1;
        }
        assert_eq!(posted, 38);
    }

    #[test]
    fn door_contract_serves_exactly_the_manager_owned_names() {
        let world = world("contract-names-exact", false);
        let mut served = AppTable::new(world.app.handle().clone()).names();
        served.sort();
        let mut expected: Vec<String> = DOOR_CALL_NAMES.iter().map(|(port, _)| port.to_string()).collect();
        expected.sort();
        assert_eq!(served, expected, "exactly the 38 names of DOOR_CALL_NAMES");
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
