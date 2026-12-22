//! The routes file: where each workspace's engine listens, for the one server an agent session starts (28h D58 (a)). It is a projection
//! of what the config store holds (its projects, its workspace states, its settings), written by the store itself after each change of
//! that state, so no caller has to remember to write it (7d-arch-1).

use crate::config::ConfigStore;
use crate::door::OWN_ENGINE_NAME;
use crate::manager_service::{write_owner_only, FORWARDER_ROUTES_FILE};

/// Held by `write_routes` from before it reads the projects until after the file is written: the trigger fires from any thread that
/// changes the store, and the writer that holds this lock last has computed its projection from the newest state, so the file is never
/// left with an older one.
///
/// No deadlock: `write_routes` takes the projects mutex (`list_projects`, `allocate_workspace_state`, `get_workspace_state`) and the
/// settings mutex (`get_settings`) one at a time and never while another thread could hold one of them and wait for this lock, because
/// no function that holds either guard calls `write_routes`. Checked on the callers: `write_routes` is called by `routes_changed` (config.rs)
/// and by the constructor of the `ManagerService` (manager_service.rs); `routes_changed` is called in config.rs by
/// `add_project_with_source_roots`, `set_project_workspace`, `rename_workspace`, `delete_project`, `get_or_allocate_workspace_state` and
/// `release_workspace_state`, each after `drop(projects)`, and by nothing else (the settings writers do not call it).
static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl ConfigStore {
    /// Writes the routes file under the state folder from the store's projects and workspace states. A workspace with a project and no
    /// state is given one on the way (without writing again); one whose state cannot be allocated is left out. The studio's own engine is
    /// listed, last, once it has a state; this function never allocates that one. Writes are serialised (see `WRITING`).
    pub(crate) fn write_routes(&self) {
        let _writing = WRITING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let root = self.get_settings().workspace_root();
        // the projects and states as the projects file holds them now, so that a copy loaded earlier cannot drop what another process added
        let (projects, disk_states) = match self.projects_and_states_on_disk() {
            Some((projects, states)) => (projects, Some(states)),
            None => {
                eprintln!("[jawata-studio] routes: projects.json unreadable, using the in-memory copy: {}", self.paths().projects_file.display());
                (self.list_projects(), None)
            }
        };
        let state_of = |name: &str| -> Option<crate::resident::WorkspaceState> {
            match &disk_states {
                Some(states) => states.iter().find(|w| w.workspace_name == name).cloned(),
                None => self.get_workspace_state(name),
            }
        };
        let mut by_workspace: Vec<(String, Vec<String>)> = Vec::new();
        for project in projects {
            match by_workspace.iter_mut().find(|(name, _)| *name == project.workspace_name) {
                Some((_, members)) => members.push(project.project_path),
                None => by_workspace.push((project.workspace_name, vec![project.project_path])),
            }
        }
        let mut workspaces: Vec<serde_json::Value> = Vec::new();
        for (name, project_paths) in by_workspace {
            let state = match state_of(&name) {
                Some(state) => state,
                None => match self.allocate_workspace_state(&name) {
                    Ok((state, _)) => state,
                    Err(_) => continue,
                },
            };
            // the project folders too, so that a project added to a workspace changes the file and the forwarder asks its engine again; and
            // where the lists of the windows given to this workspace are filed (`editor_remember_folders`), so that the forwarder serves a
            // folder of such a window that is no Java project from this workspace (28hb-304 section 7c)
            let windows = root.join(&name).join(crate::runtime_manager::EDITOR_FOLDERS_DIR);
            workspaces.push(serde_json::json!({
                "name": name,
                "url": format!("http://127.0.0.1:{}/mcp", state.resident_port),
                "token": state.resident_token,
                "projects": project_paths,
                "windows": windows.display().to_string(),
            }));
        }
        // the studio's own engine, for windows without Java, once it has a state (the engine was started at least once)
        if let Some(state) = state_of(OWN_ENGINE_NAME) {
            workspaces.push(serde_json::json!({
                "name": OWN_ENGINE_NAME,
                "url": format!("http://127.0.0.1:{}/mcp", state.resident_port),
                "token": state.resident_token,
                "projects": [],
                // the forwarder finds the engine for windows without Java by this marker, not by its name
                "own": true,
                // where the lists of the open windows without Java are kept: the forwarder reads them to send a folder no window holds to
                // the window's engine, or to this own engine, and refuses nothing (5.3)
                "windows": root.join(OWN_ENGINE_NAME).join(crate::runtime_manager::EDITOR_FOLDERS_DIR).display().to_string(),
            }));
        }
        // listed last so that person mode's first engine stays a workspace's
        let workspaces = crate::door::own_engine_last(workspaces);
        let file = self.paths().state_dir.join(FORWARDER_ROUTES_FILE);
        if let Err(error) = write_owner_only(&file, &serde_json::json!({ "workspaces": workspaces }).to_string()) {
            eprintln!("[jawata-studio] could not write {}: {error}", file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::config::ConfigStore;
    use crate::door::OWN_ENGINE_NAME;
    use serde_json::Value;
    use std::path::Path;

    fn store(label: &str) -> (crate::testdir::TestDir, ConfigStore) {
        let dir = crate::testdir::TestDir::new(label);
        let store = ConfigStore::in_directory(&dir).expect("a store over a fresh folder");
        (dir, store)
    }

    fn routes_path(dir: &Path) -> std::path::PathBuf {
        dir.join("routes.json")
    }

    fn read_routes(dir: &Path) -> Vec<Value> {
        let text = std::fs::read_to_string(routes_path(dir)).expect("the routes file was written");
        let parsed: Value = serde_json::from_str(&text).expect("the routes file is JSON");
        parsed["workspaces"].as_array().expect("a workspaces list").clone()
    }

    fn windows_of(store: &ConfigStore, name: &str) -> String {
        store.get_settings().workspace_root().join(name).join(crate::runtime_manager::EDITOR_FOLDERS_DIR).display().to_string()
    }

    fn add(store: &ConfigStore, name: &str, path: &str, workspace: &str) -> crate::config::ProjectRecord {
        store
            .add_project(crate::config::AddProjectInput { name: name.to_string(), project_path: path.to_string(), workspace_name: workspace.to_string() })
            .expect("the project is saved")
    }

    #[test]
    fn routes_file_lists_a_workspace_once_its_project_is_saved() {
        let (dir, store) = store("routes-saved");
        store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        add(&store, "Orb One", "/tmp/routes-orb/one", "orb");
        let entries = read_routes(&dir);
        let names: Vec<&str> = entries.iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["orb", OWN_ENGINE_NAME], "the own engine is after the workspace");
        let orb = &entries[0];
        let state = store.get_workspace_state("orb").expect("orb has a state");
        assert_eq!(orb["projects"], serde_json::json!(["/tmp/routes-orb/one"]));
        assert_eq!(orb["windows"], serde_json::json!(windows_of(&store, "orb")));
        assert_eq!(orb["url"], format!("http://127.0.0.1:{}/mcp", state.resident_port));
        assert_eq!(orb["token"], state.resident_token);
        assert!(orb.get("own").is_none() || orb["own"] == serde_json::json!(false), "{orb}");
    }

    #[test]
    fn routes_file_gives_a_workspace_without_a_state_one_while_writing() {
        let (dir, store) = store("routes-state-made");
        add(&store, "Orb One", "/tmp/routes-orb2/one", "orb");
        let state = store.get_workspace_state("orb").expect("the write gave the workspace a state");
        let first = std::fs::read_to_string(routes_path(&dir)).expect("written");
        store.write_routes();
        assert_eq!(std::fs::read_to_string(routes_path(&dir)).expect("written again"), first);
        let again = store.get_workspace_state("orb").expect("still has its state");
        assert_eq!((again.resident_port, again.resident_token), (state.resident_port, state.resident_token));
        assert_eq!(read_routes(&dir).len(), 1);
    }

    #[test]
    fn routes_file_moves_a_project_to_its_new_workspace() {
        let (dir, store) = store("routes-moved");
        let project = add(&store, "Orb One", "/tmp/routes-orb4/one", "orb");
        store.set_project_workspace(&project.id, "zed".to_string()).expect("moved");
        let entries = read_routes(&dir);
        let names: Vec<&str> = entries.iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["zed"], "orb is still listed or zed is not");
        assert_eq!(entries[0]["projects"], serde_json::json!(["/tmp/routes-orb4/one"]));
    }

    #[test]
    fn routes_file_renames_a_workspace_with_its_state() {
        let (dir, store) = store("routes-renamed");
        add(&store, "Orb One", "/tmp/routes-orb5/one", "orb");
        let before = store.get_workspace_state("orb").expect("orb has a state");
        store.rename_workspace("orb", "zed".to_string()).expect("renamed");
        let entries = read_routes(&dir);
        let names: Vec<&str> = entries.iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["zed"], "orb is still listed or zed is not");
        assert_eq!(entries[0]["url"], format!("http://127.0.0.1:{}/mcp", before.resident_port));
        assert_eq!(entries[0]["token"], before.resident_token);
        assert_eq!(entries[0]["projects"], serde_json::json!(["/tmp/routes-orb5/one"]));
    }

    #[test]
    fn routes_file_lists_every_workspace_after_saves_from_many_threads() {
        let (dir, store) = store("routes-threads");
        let store = std::sync::Arc::new(store);
        let handles: Vec<_> = (1..=8)
            .map(|n| {
                let store = std::sync::Arc::clone(&store);
                std::thread::spawn(move || {
                    store
                        .add_project(crate::config::AddProjectInput {
                            name: format!("P{n}"),
                            project_path: format!("/tmp/routes-mt/w{n}/p"),
                            workspace_name: format!("ws{n}"),
                        })
                        .expect("the project is saved");
                })
            })
            .collect();
        for handle in handles {
            handle.join().expect("a thread ended");
        }
        let mut names: Vec<String> = read_routes(&dir).iter().map(|e| e["name"].as_str().unwrap().to_string()).collect();
        names.sort();
        assert_eq!(names, (1..=8).map(|n| format!("ws{n}")).collect::<Vec<_>>());
    }

    #[test]
    fn routes_file_drops_the_entry_of_a_released_state() {
        let (dir, store) = store("routes-released");
        store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        assert_eq!(read_routes(&dir).len(), 1);
        store.release_workspace_state(OWN_ENGINE_NAME).expect("released");
        assert!(read_routes(&dir).iter().all(|e| e["name"] != OWN_ENGINE_NAME), "the own entry is still listed");
    }

    #[test]
    fn routes_file_drops_the_workspace_of_a_deleted_project() {
        let (dir, store) = store("routes-deleted");
        let project = add(&store, "Orb One", "/tmp/routes-orb3/one", "orb");
        assert_eq!(read_routes(&dir).len(), 1);
        store.delete_project(&project.id).expect("deleted");
        assert!(read_routes(&dir).iter().all(|e| e["name"] != "orb"), "the workspace is still listed");
    }

    #[test]
    fn routes_file_is_not_written_again_when_the_state_already_exists() {
        let (dir, store) = store("routes-not-again");
        store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        std::fs::remove_file(routes_path(&dir)).expect("the file was there");
        store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the existing state");
        assert!(!routes_path(&dir).exists(), "the file was written for a state that already existed");
    }

    #[test]
    fn routes_file_lists_the_own_engine_last_once_the_store_allocated_its_state() {
        let (dir, store) = store("routes-own-last");
        let state = store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state");
        let entries = read_routes(&dir);
        let own = entries.last().expect("an entry").clone();
        assert_eq!(own["name"], OWN_ENGINE_NAME);
        assert_eq!(own["own"], serde_json::json!(true));
        assert_eq!(own["url"], format!("http://127.0.0.1:{}/mcp", state.resident_port));
        assert_eq!(own["token"], state.resident_token);
        assert_eq!(own["projects"], serde_json::json!([]));
        assert_eq!(own["windows"], serde_json::json!(windows_of(&store, OWN_ENGINE_NAME)));
    }

    #[test]
    fn routes_file_lists_the_own_engine_added_by_another_store_over_the_same_folder() {
        let (dir, a) = store("routes-other-store");
        add(&a, "Orb One", "/tmp/routes-orb6/one", "orb");
        let b = ConfigStore::in_directory(&dir).expect("a second store over the same folder");
        let state = b.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state, made by the other store");
        a.write_routes();
        let entries = read_routes(&dir);
        let names: Vec<&str> = entries.iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["orb", OWN_ENGINE_NAME], "the first store's routes lost the own engine another store added");
        let own = entries.last().expect("an entry").clone();
        assert_eq!(own["own"], serde_json::json!(true));
        assert_eq!(own["url"], format!("http://127.0.0.1:{}/mcp", state.resident_port));
        assert_eq!(own["token"], state.resident_token);
    }

    #[test]
    fn routes_file_falls_back_to_the_in_memory_copy_when_projects_json_cannot_be_read() {
        let (dir, store) = store("routes-unreadable");
        add(&store, "Orb One", "/tmp/routes-orb7/one", "orb");
        std::fs::write(store.paths().projects_file.clone(), "not json").expect("the projects file was overwritten");
        store.write_routes();
        let entries = read_routes(&dir);
        let names: Vec<&str> = entries.iter().map(|e| e["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["orb"], "the in-memory copy was not used when projects.json cannot be read");
        assert_eq!(entries[0]["projects"], serde_json::json!(["/tmp/routes-orb7/one"]));
    }

    #[test]
    fn reading_the_projects_file_for_the_routes_does_not_prune_or_write() {
        let (_dir, store) = store("routes-read-only");
        store.get_or_allocate_workspace_state(OWN_ENGINE_NAME).expect("the own state, with no project");
        let file = store.paths().projects_file.clone();
        let before = std::fs::read(&file).expect("projects.json was written");
        let (_projects, states) = store.projects_and_states_on_disk().expect("the file parses");
        assert_eq!(std::fs::read(&file).expect("still there"), before, "the read wrote projects.json");
        assert!(states.iter().any(|s| s.workspace_name == OWN_ENGINE_NAME), "the own state was pruned from the answer");
    }
}
