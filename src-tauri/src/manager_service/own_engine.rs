//! The studio's own engine, for windows without a Java project (plan section 15): one runtime of the runtime manager that is no
//! project record. It starts, stops and reports by the same path as a workspace; it has its own folder, a port and a key under the
//! reserved name, and an empty workspace.json, which an engine needs to be Ready.

use super::*;
use crate::config::{ProjectRecord, SourceRoots};
use crate::door::OWN_ENGINE_NAME;
use crate::runtime_manager::RuntimePhase;
use serde_json::json;

impl ManagerService {
    /// The own engine's folder: the reserved name under the workspace root.
    fn own_engine_folder(&self) -> PathBuf {
        self.config_store.get_settings().workspace_root().join(OWN_ENGINE_NAME)
    }

    /// The own engine as a project record, never stored: the reserved name, the own folder, no source roots.
    pub(crate) fn own_engine_project(&self) -> ProjectRecord {
        ProjectRecord {
            id: OWN_ENGINE_NAME.into(),
            name: OWN_ENGINE_NAME.into(),
            project_path: self.own_engine_folder().display().to_string(),
            workspace_name: OWN_ENGINE_NAME.into(),
            assigned_port: 0,
            source_roots: SourceRoots::default(),
        }
    }

    /// The own engine's record when the workspace named is the own engine, else none.
    pub(crate) fn own_engine_project_named(&self, workspace: &str) -> Option<ProjectRecord> {
        (workspace == OWN_ENGINE_NAME).then(|| self.own_engine_project())
    }

    /// Creates the own folder and writes its empty workspace.json, written beside and renamed over, as the other writers do.
    pub(crate) fn prepare_own_engine(&self) -> Result<(), String> {
        let folder = self.own_engine_folder();
        fs::create_dir_all(&folder).map_err(|e| format!("could not make {}: {e}", folder.display()))?;
        let body = serde_json::to_string_pretty(&json!({"version": 1, "name": OWN_ENGINE_NAME, "projects": []}))
            .map_err(|e| e.to_string())?
            + "\n";
        let (file, tmp) = (folder.join("workspace.json"), folder.join("workspace.json.tmp"));
        fs::write(&tmp, body).map_err(|e| format!("could not write {}: {e}", tmp.display()))?;
        fs::rename(&tmp, &file).map_err(|e| format!("could not write {}: {e}", file.display()))
    }

    /// Starts the own engine through the workspace path, then lists it in the routes file.
    pub(crate) fn start_own_engine(&self) -> Result<(), String> {
        self.prepare_own_engine()?;
        let launch = self.resolve_launch_request(&self.own_engine_project())?;
        self.runtime_manager.start_runtime(&launch)?;
        self.write_forwarder_routes();
        Ok(())
    }

    /// The own engine's agent entry for the deploy: its address and key from its state. Stub: not written yet.
    pub(crate) fn own_engine_registration_entry(&self, jar_path: &str) -> Option<(String, crate::agent_registration::Launch)> {
        let state = self.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).ok()?;
        self.write_forwarder_routes();
        let url = format!("http://127.0.0.1:{}/mcp", state.resident_port);
        Some((
            crate::agent_registration::OWN_ENGINE_AGENT.to_string(),
            crate::agent_registration::Launch::for_resident(jar_path, &url, &state.resident_token),
        ))
    }

    /// The own engine's entry in the routes file, once it has a state (the engine was started at least once).
    pub(crate) fn own_engine_route(&self) -> Option<serde_json::Value> {
        let state = self.config_store.get_workspace_state(OWN_ENGINE_NAME)?;
        Some(json!({
            "name": OWN_ENGINE_NAME,
            "url": format!("http://127.0.0.1:{}/mcp", state.resident_port),
            "token": state.resident_token,
            "projects": [],
            // the forwarder finds the engine for windows without Java by this marker, not by its name
            "own": true,
            // where the lists of the open windows without Java are kept: the forwarder reads them to send a folder no window holds to the window's engine, or to this own engine, and refuses nothing (5.3)
            "windows": self.own_engine_folder().join(crate::runtime_manager::EDITOR_FOLDERS_DIR).display().to_string(),
        }))
    }
}

impl ManagerService {
    /// The own engine's phase and the names of its windows without Java, each named by the first folder of its window list.
    /// None before the engine has a state; a window whose list names no folder is not named.
    pub(crate) fn own_engine_tray_windows(&self) -> Option<(RuntimePhase, Vec<String>)> {
        self.config_store.get_workspace_state(OWN_ENGINE_NAME)?;
        let phase = self
            .resolve_runtime_reference(&self.own_engine_project())
            .and_then(|reference| self.runtime_manager.get_runtime_status(&reference))
            .map(|status| status.phase)
            .unwrap_or(RuntimePhase::Failed);
        let folder = self.own_engine_folder().join(crate::runtime_manager::EDITOR_FOLDERS_DIR);
        let mut names: Vec<String> = match std::fs::read_dir(&folder) {
            Ok(entries) => entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
                .filter_map(|path| {
                    let stored = std::fs::read_to_string(path.with_extension("name"))
                        .ok()
                        .and_then(|text| text.lines().map(str::trim).find(|line| !line.is_empty()).map(str::to_string));
                    if stored.is_some() {
                        return stored;
                    }
                    let text = std::fs::read_to_string(&path).ok()?;
                    let first = text.lines().map(str::trim).find(|line| !line.is_empty())?;
                    let base = std::path::Path::new(first).file_name()?;
                    Some(base.to_string_lossy().into_owned())
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        names.sort();
        Some((phase, names))
    }
}

impl ManagerService {
    /// The projects Stop all walks: the stored projects, and the own engine once it has a state.
    pub(crate) fn workspaces_stop_all_walks(&self) -> Vec<ProjectRecord> {
        let mut projects = self.config_store.list_projects();
        if self.config_store.get_workspace_state(OWN_ENGINE_NAME).is_some() {
            projects.push(self.own_engine_project());
        }
        projects
    }

    /// Ends the leftovers of earlier runs and answers one text per failure. In a test build it does nothing unless the sandbox holds
    /// (`sandbox_ok`), so no ordinary test run lists or ends a process.
    pub(crate) fn end_earlier_runs(&self) -> Vec<String> {
        if cfg!(test) && !crate::leftover_processes::sandbox_ok(std::env::var("JAWATA_SANDBOX").ok().as_deref(), std::process::id()) {
            return Vec::new();
        }
        let studio_exe_name = match std::env::current_exe().ok().and_then(|path| path.file_name().map(|name| name.to_string_lossy().to_string())) {
            Some(name) => name,
            None => return vec!["could not name the studio program, so the processes of earlier runs were not looked for".to_string()],
        };
        let earlier = crate::leftover_processes::Earlier {
            workspace_root: self.config_store.get_settings().workspace_root(),
            studio_exe_name,
            own_pid: std::process::id(),
            protected_programs: crate::leftover_processes::protected_programs_from(&|name| std::env::var(name).ok()),
        };
        match crate::leftover_processes::end_leftovers(&earlier) {
            Ok(report) => {
                if !report.ended.is_empty() {
                    crate::studio_log::say(&format!("Stop all ended the processes of earlier runs: {:?}", report.ended));
                }
                sweep_errors(&report)
            }
            Err(error) => vec![format!("could not list the processes of earlier runs: {error}")],
        }
    }
}

/// One text per failed pid, naming the pid and the reason; nothing for a clean report.
pub(crate) fn sweep_errors(report: &crate::leftover_processes::LeftoverReport) -> Vec<String> {
    report
        .failed
        .iter()
        .map(|(pid, reason)| format!("process {pid} of an earlier run could not be ended: {reason}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::door::OWN_ENGINE_NAME;
    use crate::manager_service::tests::{service_over, unique_tempdir};
    use serde_json::{json, Value};
    use std::fs;
    use std::path::Path;

    /// Points the service at a jar that does not exist: no engine is started by these tests.
    fn own_jar(service: &ManagerService, dir: &Path) {
        let mut settings = service.config_store.get_settings();
        settings.global_runtime_source = crate::config::RuntimeSource::LocalJar { jar_path: dir.join("jawata.jar").display().to_string() };
        service.config_store.write_settings(settings).unwrap();
    }

    fn orb(service: &ManagerService, dir: &Path) {
        service
            .add_project(crate::config::AddProjectInput {
                name: "orb".into(),
                project_path: dir.join("orb").display().to_string(),
                workspace_name: "orb".into(),
            })
            .expect("a project");
    }

    #[test]
    fn own_engine_registration_entry_carries_the_own_engines_port_and_key() {
        let dir = unique_tempdir("own-entry");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        let (name, launch) = service.own_engine_registration_entry("j.jar").expect("an entry");
        assert_eq!(name, crate::agent_registration::OWN_ENGINE_AGENT);
        let state = service.config_store.get_workspace_state(OWN_ENGINE_NAME).expect("a state");
        let url = format!("http://127.0.0.1:{}", state.resident_port);
        assert!(launch.env.contains(&("JAWATA_URL".to_string(), url)), "{:?}", launch.env);
        assert!(launch.env.contains(&("JAWATA_KEY".to_string(), state.resident_token.clone())), "{:?}", launch.env);
    }

    #[test]
    fn registration_entries_end_with_the_own_engine_and_keep_the_workspaces_names() {
        let dir = unique_tempdir("own-entries");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        // an empty jar file: the entries read its path, nothing runs it
        std::fs::write(dir.join("jawata.jar"), b"").unwrap();
        orb(&service, &dir);
        let settings = service.config_store.get_settings();
        let projects = service.config_store.list_projects();
        let (servers, _) = service.build_deploy_servers(&settings, &projects);
        let entries = service.registration_entries(&settings, &servers).expect("entries");
        assert_eq!(entries.len(), 2, "{:?}", entries.iter().map(|e| &e.0).collect::<Vec<_>>());
        assert_eq!(entries[0].0, "jawata", "one workspace keeps the plain name");
        assert_eq!(entries[1].0, crate::agent_registration::OWN_ENGINE_AGENT);
    }

    fn route_names(file: &Path) -> Vec<String> {
        let parsed: Value = serde_json::from_str(&fs::read_to_string(file).unwrap()).unwrap();
        parsed["workspaces"].as_array().unwrap().iter().map(|w| w["name"].as_str().unwrap().to_string()).collect()
    }

    #[test]
    fn own_engine_the_reference_is_not_a_project_and_has_a_port_a_key_and_a_folder_of_its_own() {
        let dir = unique_tempdir("own-reference");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        let reference = service.resolve_runtime_reference(&service.own_engine_project()).expect("a reference");
        assert_eq!(reference.workspace_name, OWN_ENGINE_NAME);
        let own_dir = service.config_store.get_settings().workspace_root().join(OWN_ENGINE_NAME);
        assert_eq!(reference.workspace_dir, own_dir.display().to_string());
        let state = service.config_store.get_workspace_state(OWN_ENGINE_NAME).expect("a state");
        assert_eq!(reference.resident_port, state.resident_port);
        assert_eq!(reference.resident_token, state.resident_token);
        assert!(service.config_store.list_projects().is_empty(), "the own engine is no project record");
    }

    #[test]
    fn a_window_moved_from_the_own_engine_to_a_new_workspace_keeps_its_list_only_there() {
        let dir = unique_tempdir("own-move");
        let service = service_over(&dir);
        let app = dir.join("app");
        fs::create_dir_all(app.join("src/main/java")).unwrap();
        fs::write(app.join("pom.xml"), "<project/>").unwrap();
        fs::write(app.join("src/main/java/App.java"), "class App {}").unwrap();
        let app_path = app.display().to_string();
        let candidates = service.scan_folder_for_projects(&app_path).expect("a candidate");
        service.editor_add_projects("newws", &candidates).expect("the project is added");
        let root = service.config_store.get_settings().workspace_root();
        let workspace_file = fs::read_to_string(root.join("newws").join("workspace.json")).expect("the workspace file");
        assert!(workspace_file.contains(&app_path), "{workspace_file}");
        let folders = vec![app_path.clone()];
        service.editor_remember_folders(OWN_ENGINE_NAME, "w", &folders);
        let own_list = root.join(OWN_ENGINE_NAME).join(crate::runtime_manager::EDITOR_FOLDERS_DIR).join("w.txt");
        assert!(own_list.exists(), "the own engine keeps the list first");
        service.editor_remember_folders("newws", "w", &folders);
        assert!(!own_list.exists(), "the list is gone from the own engine");
        assert_eq!(service.editor_window_folders("newws", "w"), Some(folders.clone()));
        assert_eq!(service.editor_window_folders(OWN_ENGINE_NAME, "w"), None);
    }

    #[test]
    fn own_engine_prepare_writes_an_empty_workspace_json_in_its_own_folder() {
        let dir = unique_tempdir("own-prepare");
        let service = service_over(&dir);
        service.prepare_own_engine().expect("prepared");
        let file = service.config_store.get_settings().workspace_root().join(OWN_ENGINE_NAME).join("workspace.json");
        let parsed: Value = serde_json::from_str(&fs::read_to_string(&file).expect("the file")).unwrap();
        assert_eq!(parsed["projects"], json!([]));
        assert_eq!(parsed["name"], OWN_ENGINE_NAME);
        service.prepare_own_engine().expect("repeatable");
    }

    #[test]
    fn own_engine_the_launch_line_names_its_folder_and_the_folder_of_the_window_lists() {
        let dir = unique_tempdir("own-launch");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        let project = service.own_engine_project();
        let reference = service.resolve_runtime_reference(&project).expect("a reference");
        let own_dir = service.config_store.get_settings().workspace_root().join(OWN_ENGINE_NAME).display().to_string();
        let spec = service.runtime_manager.command_spec_for(&RuntimeLaunchRequest { project_path: project.project_path.clone(), reference });
        let after_data = spec.args.iter().position(|a| a == "-data").map(|i| spec.args[i + 1].clone());
        assert_eq!(after_data.as_deref(), Some(own_dir.as_str()));
        let folders = spec.env.iter().find(|(k, _)| k == crate::runtime_manager::EDITOR_FOLDERS_DIR_ENV).map(|(_, v)| v.clone());
        assert_eq!(folders, Some(Path::new(&own_dir).join(crate::runtime_manager::EDITOR_FOLDERS_DIR).display().to_string()));
    }

    #[test]
    fn own_engine_is_not_among_the_workspaces_the_tray_counts_nor_the_settings_rows() {
        let dir = unique_tempdir("own-tray");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        orb(&service, &dir);
        service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        let summary: Vec<String> = service.workspace_status_summary().into_iter().map(|s| s.workspace_name).collect();
        assert_eq!(summary, vec!["orb".to_string()]);
        let settings: Vec<String> = service.workspace_runtime_settings().into_iter().map(|s| s.workspace_name).collect();
        assert_eq!(settings, vec!["orb".to_string()]);
    }

    #[test]
    fn own_engine_is_listed_in_routes_json_last_once_it_has_a_state_and_not_before() {
        let dir = unique_tempdir("own-routes");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        orb(&service, &dir);
        service.write_forwarder_routes();
        let routes = service.config_store.paths().state_dir.join("routes.json");
        assert_eq!(route_names(&routes), vec!["orb".to_string()]);
        let state = service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        service.write_forwarder_routes();
        assert_eq!(route_names(&routes), vec!["orb".to_string(), OWN_ENGINE_NAME.to_string()]);
        let parsed: Value = serde_json::from_str(&fs::read_to_string(&routes).unwrap()).unwrap();
        let own = parsed["workspaces"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(own["url"], format!("http://127.0.0.1:{}/mcp", state.resident_port));
        assert_eq!(own["token"], state.resident_token);
        assert_eq!(own["projects"], json!([]));
        // 28hb-304: the forwarder finds the own engine by this marker and not by its name, so the two programs share no copy of the name
        assert_eq!(own["own"], json!(true), "the routes file does not mark the own engine");
        // 28hb-304: the folder of the open windows' lists is the one the studio records them in, so the forwarder reads what the studio wrote
        let lists = Path::new(&service.config_store.get_settings().workspace_root()).join(OWN_ENGINE_NAME).join(crate::runtime_manager::EDITOR_FOLDERS_DIR);
        assert_eq!(own["windows"], json!(lists.display().to_string()), "the routes file does not say where the window lists are");
        let first = parsed["workspaces"].as_array().unwrap().first().unwrap().clone();
        assert!(first.get("own").is_none() || first["own"] == json!(false), "a workspace was marked as the own engine: {first}");
    }

    /// 7d.2: the own engine's state made elsewhere (not by `write_forwarder_routes`), then a fleet action: the routes file lists the own engine last.
    #[test]
    fn routes_list_the_own_engine_after_start_all_runtimes_when_its_state_was_made_elsewhere() {
        let dir = unique_tempdir("own-start-elsewhere");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        orb(&service, &dir);
        service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        let routes = service.config_store.paths().state_dir.join("routes.json");
        let _ = fs::remove_file(&routes);
        // the jar does not exist: the start may fail, and its result is not asked
        let _ = service.start_all_runtimes();
        assert!(routes.exists(), "the routes file was not written by the fleet action");
        assert_eq!(route_names(&routes).last().map(String::as_str), Some(OWN_ENGINE_NAME), "{:?}", route_names(&routes));
    }

    /// 7d.2: as the test above, with the fleet action `reload_all_runtimes`.
    #[test]
    fn routes_list_the_own_engine_after_reload_all_runtimes_when_its_state_was_made_elsewhere() {
        let dir = unique_tempdir("own-reload-elsewhere");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        orb(&service, &dir);
        service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        let routes = service.config_store.paths().state_dir.join("routes.json");
        let _ = fs::remove_file(&routes);
        // the jar does not exist: the reload may fail, and its result is not asked
        let _ = service.reload_all_runtimes();
        assert!(routes.exists(), "the routes file was not written by the fleet action");
        assert_eq!(route_names(&routes).last().map(String::as_str), Some(OWN_ENGINE_NAME), "{:?}", route_names(&routes));
    }

    /// 7d.4b (b): the routes file lists the own engine once its registration entry has allocated its state.
    #[test]
    fn routes_list_the_own_engine_once_its_registration_entry_allocated_its_state() {
        let dir = unique_tempdir("own-entry-routes");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        let routes = service.config_store.paths().state_dir.join("routes.json");
        let _ = fs::remove_file(&routes);
        let _ = service.own_engine_registration_entry("j.jar");
        assert!(routes.exists(), "the routes file was not written when the own engine's state was allocated");
        assert_eq!(route_names(&routes).last().map(String::as_str), Some(OWN_ENGINE_NAME), "{:?}", route_names(&routes));
    }

    /// 7d.4b (b): a fleet spawn of a workspace writes the routes file, whatever its start answers.
    #[test]
    fn routes_are_written_when_the_fleet_start_spawns_a_workspace() {
        use crate::manager_service::fleet_start::StartPort;
        let dir = unique_tempdir("spawn-routes");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        orb(&service, &dir);
        let routes = service.config_store.paths().state_dir.join("routes.json");
        let _ = fs::remove_file(&routes);
        let project = service.config_store.list_projects().into_iter().find(|p| p.workspace_name == "orb").expect("the orb project");
        // the jar does not exist: the spawn may fail, and its result is not asked
        let _ = StartPort::spawn(&service, &project);
        assert!(routes.exists(), "the routes file was not written by the fleet spawn");
    }

    /// 28hb-304 section 7c.4: every workspace's routes entry says where the studio files the lists of the windows its launch gave that
    /// workspace (`editor_remember_folders`), so the forwarder serves a folder of such a window that is no Java project from that workspace.
    #[test]
    fn every_workspace_in_routes_json_names_the_folder_of_its_window_lists() {
        let dir = unique_tempdir("routes-windows");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        orb(&service, &dir);
        service.write_forwarder_routes();
        let routes = service.config_store.paths().state_dir.join("routes.json");
        let parsed: Value = serde_json::from_str(&fs::read_to_string(&routes).unwrap()).unwrap();
        let orb = parsed["workspaces"].as_array().unwrap().iter().find(|w| w["name"] == "orb").expect("orb is listed").clone();
        let lists = service.config_store.get_settings().workspace_root().join("orb").join(crate::runtime_manager::EDITOR_FOLDERS_DIR);
        assert_eq!(orb["windows"], json!(lists.display().to_string()), "the routes file does not say where orb's window lists are: {orb}");
        assert!(orb.get("own").is_none() || orb["own"] == json!(false), "{orb}");
    }

    #[test]
    fn own_engine_readiness_is_asked_by_the_same_function_as_a_workspaces() {
        let dir = unique_tempdir("own-readiness");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        assert!(matches!(service.editor_workspace_readiness(OWN_ENGINE_NAME), crate::editor_launch::Readiness::Waiting), "a stopped runtime");
        match service.editor_workspace_readiness("nobody") {
            crate::editor_launch::Readiness::Failed(why) => assert!(why.contains("has no project"), "{why}"),
            _ => panic!("nobody has no project"),
        }
    }

    #[test]
    fn own_engine_start_by_name_is_not_a_silent_no_op() {
        let dir = unique_tempdir("own-start");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        let why = service.editor_start_workspace(OWN_ENGINE_NAME).expect_err("the missing jar is named");
        assert!(why.contains("jawata.jar"), "{why}");
    }

    /// 7d.4c: the own engine's windows without Java, each named by the first folder of its window list.
    #[test]
    fn own_engine_tray_windows_are_named_by_the_first_folder_of_each_window_list_and_none_without_a_state() {
        let dir = unique_tempdir("own-tray-windows");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        assert_eq!(service.own_engine_tray_windows(), None, "no state yet, so no windows");
        service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        let (_, names) = service.own_engine_tray_windows().expect("a state");
        assert!(names.is_empty(), "no window filed: {names:?}");
        service.editor_remember_folders(OWN_ENGINE_NAME, "w1", &vec!["/tmp/x/quantefakt-web".to_string(), "/tmp/x/other".to_string()]);
        service.editor_remember_folders(OWN_ENGINE_NAME, "w2", &vec!["/tmp/y/notes".to_string()]);
        service.editor_remember_folders(OWN_ENGINE_NAME, "w3", &Vec::new());
        let windows = service.own_engine_tray_windows().expect("a state");
        assert_eq!(windows.1, vec!["notes".to_string(), "quantefakt-web".to_string()], "the first folder of each list, sorted, a list with no folder gives none");
        let glyph = crate::phase_glyph(&windows.0);
        let rows = crate::tray_with_windows_without_java(crate::tray_menu_rows(None, &[], &[], false, None), Some(&windows));
        let labels: Vec<&str> = rows.iter().filter_map(|r| match r {
            crate::TrayRow::Item { label, .. } => Some(label.as_str()),
            _ => None,
        }).collect();
        assert!(labels.contains(&format!("  {glyph}  quantefakt-web (no Java)").as_str()), "{labels:?}");
        assert!(labels.contains(&format!("  {glyph}  notes (no Java)").as_str()), "{labels:?}");
    }

    /// 7d.4c-name: a window with a stored name is shown by that name, not by the first folder of its list.
    #[test]
    fn own_engine_tray_window_with_an_editor_name_shows_that_name_not_the_first_folder() {
        let dir = unique_tempdir("own-tray-name");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        service.editor_remember_folders(OWN_ENGINE_NAME, "w-named-1", &vec!["/x/other".to_string()]);
        service.editor_remember_window_name(OWN_ENGINE_NAME, "w-named-1", "my-project");
        let (_, names) = service.own_engine_tray_windows().expect("a state");
        assert_eq!(names, vec!["my-project".to_string()], "the stored name, not the first folder");
    }

    /// 7d.4c-name control: a window with no stored name is still shown by the base name of its first folder.
    #[test]
    fn own_engine_tray_window_without_an_editor_name_shows_the_base_name_of_its_first_folder() {
        let dir = unique_tempdir("own-tray-noname");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        service.editor_remember_folders(OWN_ENGINE_NAME, "w-unnamed-1", &vec!["/x/other".to_string()]);
        let (_, names) = service.own_engine_tray_windows().expect("a state");
        assert_eq!(names, vec!["other".to_string()], "no name stored: the first folder's base name");
    }

    /// 7d.4c-name: the windows are sorted by the names they show, stored or from the folder.
    #[test]
    fn own_engine_tray_windows_with_and_without_a_name_are_sorted_by_the_shown_names() {
        let dir = unique_tempdir("own-tray-sort");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        service.editor_remember_folders(OWN_ENGINE_NAME, "w-zeta-3", &vec!["/x/zz-folder".to_string()]);
        service.editor_remember_window_name(OWN_ENGINE_NAME, "w-zeta-3", "zeta");
        service.editor_remember_folders(OWN_ENGINE_NAME, "w-alpha-3", &vec!["/x/alpha".to_string()]);
        let (_, names) = service.own_engine_tray_windows().expect("a state");
        assert_eq!(names, vec!["alpha".to_string(), "zeta".to_string()], "sorted by the shown names");
    }

    /// 7d.4c-name: a window that has ended loses its list and its name, so no row and no name file are left.
    #[test]
    fn own_engine_tray_window_whose_list_is_gone_shows_no_row_and_keeps_no_name() {
        let dir = unique_tempdir("own-tray-gone");
        let service = service_over(&dir);
        own_jar(&service, &dir);
        service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        service.editor_remember_folders(OWN_ENGINE_NAME, "w-gone-4", &vec!["/x/gone".to_string()]);
        service.editor_remember_window_name(OWN_ENGINE_NAME, "w-gone-4", "gone-name");
        service.editor_forget_window("w-gone-4");
        let (_, names) = service.own_engine_tray_windows().expect("a state");
        assert!(names.is_empty(), "a window that ended shows no row: {names:?}");
        let name_file = service.own_engine_folder().join(crate::runtime_manager::EDITOR_FOLDERS_DIR).join("w-gone-4.name");
        assert!(!name_file.exists(), "the name file of a window that ended is removed: {}", name_file.display());
    }

    #[test]
    fn stop_all_service_over_reads_no_eclipse_notes_outside_its_dir() {
        let dir = unique_tempdir("stop-all-isolation");
        let service = service_over(&dir);
        let notes = service.eclipse_notes_dir.clone();
        assert!(notes.as_ref().is_some_and(|path| path.starts_with(&dir)), "the eclipse notes folder is {notes:?}, not under {}", dir.display());
    }

    #[test]
    fn stop_all_walks_holds_the_own_engine_only_after_its_state_exists() {
        let dir = unique_tempdir("stop-all-walk");
        let service = service_over(&dir);
        orb(&service, &dir);
        let names = |s: &ManagerService| -> Vec<String> { s.workspaces_stop_all_walks().into_iter().map(|p| p.name).collect() };
        let before = names(&service);
        assert!(before.contains(&"orb".to_string()), "the stored project: {before:?}");
        assert!(!before.contains(&OWN_ENGINE_NAME.to_string()), "no own state yet: {before:?}");
        service.config_store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        let after = names(&service);
        assert!(after.contains(&"orb".to_string()), "the stored project: {after:?}");
        assert!(after.contains(&OWN_ENGINE_NAME.to_string()), "the own engine after its state: {after:?}");
    }

    #[test]
    fn stop_all_sweep_errors_names_each_failed_pid_and_nothing_for_a_clean_report() {
        let failed = crate::leftover_processes::LeftoverReport { ended: vec![5], skipped: vec![], failed: vec![(7, "no permission".to_string())] };
        let errors = sweep_errors(&failed);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains('7') && errors[0].contains("no permission"), "{errors:?}");
        let clean = crate::leftover_processes::LeftoverReport { ended: vec![5], skipped: vec![], failed: vec![] };
        assert!(sweep_errors(&clean).is_empty());
    }

    #[cfg(unix)]
    #[test]
    #[ignore]
    fn stop_all_sandbox_ends_the_three_earlier_runs_and_no_other() {
        use crate::leftover_processes::sandbox_ok;
        use crate::runtime_manager::{kill_pid, process_alive};
        use std::os::unix::process::CommandExt;
        use std::process::{Child, Command};

        // Ends the stand-ins by their recorded pids when the test ends, even when an assertion fails.
        struct Stands(Vec<Child>);
        impl Drop for Stands {
            fn drop(&mut self) {
                for child in self.0.iter_mut() {
                    if matches!(child.try_wait(), Ok(None)) {
                        let _ = kill_pid(child.id());
                        let _ = child.wait();
                    }
                }
            }
        }
        // Polls for the exit of a child for at most five seconds, without blocking the test.
        fn reaped_within(child: &mut Child) -> bool {
            for _ in 0..50 {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            false
        }

        assert!(sandbox_ok(std::env::var("JAWATA_SANDBOX").ok().as_deref(), std::process::id()));
        let dir = unique_tempdir("stop-all-sandbox");
        let service = service_over(&dir);
        let root = service.config_store.get_settings().workspace_root();
        let bin = root.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let studio = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().to_string();
        let with_arg0 = |arg0: String| Command::new("sleep").arg0(arg0).arg("600").spawn().unwrap();
        let mut stands = Stands(vec![
            with_arg0(format!("java -jar /x/engine.jar -data {}/old-engine -port 9", root.display())),
            with_arg0(format!("java -jar /x/engine.jar -data {}/windows-without-java -port 9", root.display())),
            with_arg0(format!("{}/{}", bin.display(), studio)),
            with_arg0("java -jar /x/engine.jar -data /elsewhere/workspaces/x -port 9".to_string()),
            Command::new("sleep").arg("600").spawn().unwrap(),
        ]);
        let pids: Vec<u32> = stands.0.iter().map(|child| child.id()).collect();

        let answer = service.stop_all_runtimes();
        assert!(answer.is_ok(), "stop_all_runtimes: {:?}", answer.as_ref().err());
        for index in 0..3 {
            assert!(reaped_within(&mut stands.0[index]), "stand-in {} is still running after Stop all", pids[index]);
            assert!(!process_alive(pids[index]), "pid {} is still alive", pids[index]);
        }
        for pid in &pids[3..] {
            assert!(process_alive(*pid), "pid {pid} was ended but must survive");
        }
    }
}
