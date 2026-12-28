//! The table of the calls the studio's door serves, over the manager alone: this module names no Tauri type. The host
//! side (`door_calls.rs`) gives it the application's manager and its one background call through [`ManagerAccess`].

use crate::manager_service::ManagerService;
use crate::studio_door::CallTable;
use serde_json::Value;

/// The port name of each call the door serves and the name of the command that serves the same call through `invoke`.
pub const DOOR_CALL_NAMES: [(&str, &str); 46] = [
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
    ("resolutionStatus", "resolution_status"),
    ("engineVersions", "engine_versions"),
    ("javaStatus", "java_status"),
    ("languageVerticals", "language_verticals"),
    ("clangdCheck", "clangd_check"),
    ("licenseStatus", "license_status"),
    ("startWorkspaces", "start_workspaces"),
    ("fleetStartRunning", "fleet_start_running"),
];

/// What the table needs of the application: the manager, and the one call that also needs the application handle.
pub(crate) trait ManagerAccess: Send + Sync + 'static {
    /// The manager the calls run on.
    fn manager(&self) -> &ManagerService;
    /// Answers an editor update in the background, as the command of the same name does.
    fn answer_editor_update(&self, id: &str, update: bool) -> Result<(), String>;
}

/// The table over the manager: serves [`DOOR_CALL_NAMES`] through a [`ManagerAccess`].
pub(crate) struct ManagerTable<A: ManagerAccess> {
    access: A,
}

impl<A: ManagerAccess> ManagerTable<A> {
    /// Builds the table over the access it reads the manager through.
    pub(crate) fn new(access: A) -> Self {
        Self { access }
    }
}

impl<A: ManagerAccess> CallTable for ManagerTable<A> {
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

impl<A: ManagerAccess> ManagerTable<A> {
    /// Runs the manager method the command of this name runs, on this thread, with the command's follow-up.
    fn run(&self, call: &str, args: &Value) -> Result<Value, String> {
        let manager = self.access.manager();
        match call {
            "updateSettings" => wire(manager.update_settings_and_resync(arg(args, "input", call)?)),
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
            "stopAllRuntimes" => wire(manager.stop_all_runtimes_and_ask_canary()),
            "reloadAllRuntimes" => wire(manager.reload_all_runtimes_and_ask_canary()),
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
                wire(manager.stop_runtime_and_check_for_newer_engine(&project_id))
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
            "deployToAgents" => wire(manager.deploy_to_agents_and_warm(arg(args, "input", call)?)),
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
                wire(self.access.answer_editor_update(&id, update))
            }
            "resolutionStatus" => wire(Ok(manager.resolution_status_view())),
            "engineVersions" => wire(Ok(manager.engine_versions_view())),
            "javaStatus" => wire(crate::wizard_owners::java_status(&crate::wizard_owners::RealMachine)),
            "languageVerticals" => wire(crate::wizard_owners::language_verticals(&crate::wizard_owners::RealMachine)),
            "clangdCheck" => wire(crate::wizard_owners::clangd_check(&crate::wizard_owners::RealMachine)),
            "licenseStatus" => wire(crate::wizard_owners::license_status()),
            "startWorkspaces" => {
                let workspace_names: Vec<String> = arg(args, "workspaceNames", call)?;
                wire(manager.start_workspaces_and_ask_canary(&workspace_names))
            }
            "fleetStartRunning" => wire(Ok(manager.fleet_start_running())),
            other => Err(format!("the door has no call `{other}`")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager_service::engine_switch_fixture::EngineSwitch;
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    /// A test access: the manager of a fixture, and a record of the calls of `answer_editor_update`.
    struct TestAccess {
        manager: ManagerService,
        recorded: Arc<Mutex<Vec<(String, bool)>>>,
        _fixture: EngineSwitch,
    }

    impl ManagerAccess for TestAccess {
        fn manager(&self) -> &ManagerService {
            &self.manager
        }

        fn answer_editor_update(&self, id: &str, update: bool) -> Result<(), String> {
            self.recorded.lock().unwrap().push((id.to_string(), update));
            Ok(())
        }
    }

    fn fresh_table() -> (ManagerTable<TestAccess>, Arc<Mutex<Vec<(String, bool)>>>) {
        let mut fixture = EngineSwitch::new("call-table");
        let manager = fixture.take_service();
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let access = TestAccess { manager, recorded: recorded.clone(), _fixture: fixture };
        (ManagerTable::new(access), recorded)
    }

    #[test]
    fn names_are_the_46_door_call_names() {
        assert_eq!(DOOR_CALL_NAMES.len(), 46);
        let (table, _) = fresh_table();
        let expected: Vec<String> = DOOR_CALL_NAMES.iter().map(|(port, _)| port.to_string()).collect();
        assert_eq!(table.names(), expected);
    }

    #[test]
    fn a_manager_call_is_answered_without_any_tauri_type() {
        let (table, _) = fresh_table();
        match table.call("getServicesInventory", json!({})) {
            Some(Ok(value)) => assert!(value.is_object(), "{value}"),
            other => panic!("expected Some(Ok(object)), got {other:?}"),
        }
    }

    #[test]
    fn an_unknown_name_is_not_served() {
        let (table, _) = fresh_table();
        assert!(table.call("knowledgeStatus", json!({})).is_none());
    }

    #[test]
    fn answer_editor_update_is_handed_to_the_access() {
        let (table, recorded) = fresh_table();
        let answer = table.call("answerEditorUpdate", json!({"id": "q-1", "update": true}));
        assert!(matches!(answer, Some(Ok(Value::Null))), "{answer:?}");
        assert_eq!(*recorded.lock().unwrap(), vec![("q-1".to_string(), true)]);
    }

    #[test]
    fn the_door_table_ends_with_the_two_fleet_start_calls() {
        assert_eq!(DOOR_CALL_NAMES.len(), 46);
        assert_eq!(DOOR_CALL_NAMES.get(44), Some(&("startWorkspaces", "start_workspaces")));
        assert_eq!(DOOR_CALL_NAMES.get(45), Some(&("fleetStartRunning", "fleet_start_running")));
    }

    #[test]
    fn fleet_start_running_is_answered_by_the_manager() {
        let (table, _) = fresh_table();
        assert!(matches!(table.call("fleetStartRunning", json!({})), Some(Ok(Value::Bool(false)))));
    }

    #[test]
    fn the_door_table_holds_the_four_wizard_calls() {
        assert_eq!(DOOR_CALL_NAMES.get(43), Some(&("licenseStatus", "license_status")));
        assert_eq!(DOOR_CALL_NAMES.get(40), Some(&("javaStatus", "java_status")));
        assert_eq!(DOOR_CALL_NAMES.get(41), Some(&("languageVerticals", "language_verticals")));
        assert_eq!(DOOR_CALL_NAMES.get(42), Some(&("clangdCheck", "clangd_check")));
    }

    #[test]
    fn clangd_check_answers_its_fields_through_the_table() {
        let (table, _) = fresh_table();
        match table.call("clangdCheck", json!({})) {
            Some(Ok(value)) => {
                for key in ["found", "version", "folder", "minimum", "met", "missing"] {
                    assert!(value.get(key).is_some(), "{key} in {value}");
                }
            }
            other => panic!("expected Some(Ok(object)), got {other:?}"),
        }
    }

    #[test]
    fn a_missing_argument_answers_an_err_naming_it() {
        let (table, _) = fresh_table();
        match table.call("addProject", json!({})) {
            Some(Err(text)) => assert!(text.contains("input"), "{text}"),
            other => panic!("expected Some(Err(text)), got {other:?}"),
        }
    }
}
