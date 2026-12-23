//! The `workspaces.json` the studio writes for VS Code: per jawata workspace its name, whether its engine runs, the windows
//! that hold it, and the number of agents its own engine reports. VS Code marks its own window by its own id.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// One jawata workspace as the file tells it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceRow {
    pub name: String,
    pub running: bool,
    pub windows: Vec<String>,
    pub agents: Option<u32>,
    /// The workspace's absolute folder paths: the union of its open windows' lists, else the folders registered for it.
    #[serde(default)]
    pub folders: Vec<String>,
    /// The workspace file (`vscode.workspace.workspaceFile`) of the first window of `windows` that sent one; absent when none did.
    #[serde(rename = "workspaceFile", default, skip_serializing_if = "Option::is_none")]
    pub workspace_file: Option<String>,
}

/// Sets each row's workspace file to the first file its windows (in their order) send; a row none of whose windows sent one has none.
pub fn with_workspace_files(rows: Vec<WorkspaceRow>, file_of_window: &dyn Fn(&str) -> Option<String>) -> Vec<WorkspaceRow> {
    rows.into_iter()
        .map(|row| {
            let workspace_file = row.windows.iter().find_map(|window| file_of_window(window));
            WorkspaceRow { workspace_file, ..row }
        })
        .collect()
}

/// Where a workspace stands for one VS Code window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceState {
    ThisWindow,
    OtherWindow,
    NotOpen,
}

/// The state of a workspace for the window with the id `own_window`.
pub fn state_for(row: &WorkspaceRow, own_window: &str) -> WorkspaceState {
    if row.windows.iter().any(|window| window == own_window) {
        WorkspaceState::ThisWindow
    } else if !row.windows.is_empty() {
        WorkspaceState::OtherWindow
    } else {
        WorkspaceState::NotOpen
    }
}

/// The window ids of one workspace: the stems of the `*.txt` files under `editor-folders` that hold a non-blank line, sorted.
fn windows_of(workspace: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(workspace.join("editor-folders")) else {
        return Vec::new();
    };
    let mut windows: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("txt"))
        .filter(|path| {
            std::fs::read_to_string(path)
                .map(|text| text.lines().any(|line| !line.trim().is_empty()))
                .unwrap_or(false)
        })
        .filter_map(|path| path.file_stem().map(|stem| stem.to_string_lossy().into_owned()))
        .collect();
    windows.sort();
    windows
}

/// The folder lines of the given windows' lists: trimmed, blank lines skipped, de-duplicated, first-seen order kept.
fn folders_of(workspace: &Path, windows: &[String]) -> Vec<String> {
    let mut folders: Vec<String> = Vec::new();
    for window in windows {
        let path = workspace.join("editor-folders").join(format!("{window}.txt"));
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for line in text.lines() {
            let line = line.trim();
            if !line.is_empty() && !folders.iter().any(|known| known == line) {
                folders.push(line.to_string());
            }
        }
    }
    folders
}

/// One row per sub-folder of `workspaces_root`, in name order.
pub fn read_rows(
    workspaces_root: &Path,
    running: &dyn Fn(&str) -> bool,
    agents: &dyn Fn(&str) -> Option<u32>,
    registered: &dyn Fn(&str) -> Vec<String>,
) -> Vec<WorkspaceRow> {
    let Ok(entries) = std::fs::read_dir(workspaces_root) else {
        return Vec::new();
    };
    let mut rows: Vec<WorkspaceRow> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_running = running(&name);
            let windows = windows_of(&entry.path());
            let count = agents(&name);
            let folders = if windows.is_empty() { registered(&name) } else { folders_of(&entry.path(), &windows) };
            WorkspaceRow { name, running: is_running, windows, agents: count, folders, workspace_file: None }
        })
        .collect();
    rows.sort_by(|a, b| a.name.cmp(&b.name));
    rows
}

/// Writes `workspaces.json` into `handoff_dir`.
pub fn write_file(handoff_dir: &Path, rows: &[WorkspaceRow]) -> std::io::Result<()> {
    std::fs::create_dir_all(handoff_dir)?;
    let body = serde_json::json!({ "version": 1, "workspaces": rows });
    let text = serde_json::to_string_pretty(&body).map_err(std::io::Error::other)?;
    let tmp = handoff_dir.join(format!("workspaces.json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, handoff_dir.join("workspaces.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    /// A scratch folder under the temporary folder, emptied first, named after the test.
    fn scratch(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("workspaces-file-{}-{}", test, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A workspace folder with one `<window>.txt` per (window, content) pair under `editor-folders`; no pairs, no such folder.
    fn add_workspace(root: &Path, name: &str, windows: &[(&str, &str)]) {
        let folder = root.join(name);
        fs::create_dir_all(&folder).unwrap();
        if !windows.is_empty() {
            let lists = folder.join("editor-folders");
            fs::create_dir_all(&lists).unwrap();
            for (window, content) in windows {
                fs::write(lists.join(format!("{window}.txt")), content).unwrap();
            }
        }
    }

    fn row<'a>(rows: &'a [WorkspaceRow], name: &str) -> &'a WorkspaceRow {
        rows.iter().find(|row| row.name == name).expect("a row for the workspace")
    }

    fn nothing_running(_: &str) -> bool {
        false
    }

    fn no_agents(_: &str) -> Option<u32> {
        None
    }

    fn nothing_registered(_: &str) -> Vec<String> {
        Vec::new()
    }

    #[test]
    fn a_window_list_marks_its_workspace_as_this_window_for_that_window_and_as_other_for_the_rest() {
        let root = scratch("states");
        add_workspace(&root, "alpha", &[("w1", "C:/alpha")]);
        add_workspace(&root, "beta", &[("w2", "C:/beta")]);
        add_workspace(&root, "gamma", &[]);

        let rows = read_rows(&root, &nothing_running, &no_agents, &nothing_registered);

        assert_eq!(rows.len(), 3);
        assert_eq!(state_for(row(&rows, "alpha"), "w1"), WorkspaceState::ThisWindow);
        assert_eq!(state_for(row(&rows, "beta"), "w1"), WorkspaceState::OtherWindow);
        assert_eq!(state_for(row(&rows, "gamma"), "w1"), WorkspaceState::NotOpen);
    }

    #[test]
    fn written_rows_read_back_equal_and_a_second_write_replaces_the_first_without_a_temporary_file() {
        let handoff = scratch("write").join("handoff");
        let first = vec![
            WorkspaceRow { name: "alpha".into(), running: true, windows: vec!["w1".into()], agents: Some(3), folders: vec![], workspace_file: None },
            WorkspaceRow { name: "beta".into(), running: false, windows: vec![], agents: None, folders: vec![], workspace_file: None },
        ];
        write_file(&handoff, &first).unwrap();

        let text = fs::read_to_string(handoff.join("workspaces.json")).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["version"], 1);
        let read_back: Vec<WorkspaceRow> = serde_json::from_value(value["workspaces"].clone()).unwrap();
        assert_eq!(read_back, first);

        let second = vec![WorkspaceRow { name: "gamma".into(), running: false, windows: vec![], agents: None, folders: vec![], workspace_file: None }];
        write_file(&handoff, &second).unwrap();
        let text = fs::read_to_string(handoff.join("workspaces.json")).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        let replaced: Vec<WorkspaceRow> = serde_json::from_value(value["workspaces"].clone()).unwrap();
        assert_eq!(replaced, second);
        let entries: Vec<String> = fs::read_dir(&handoff)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["workspaces.json".to_string()]);
    }

    #[test]
    fn an_empty_window_file_and_a_workspace_without_a_lists_folder_count_as_no_window() {
        let root = scratch("empty");
        add_workspace(&root, "alpha", &[("w1", "")]);
        add_workspace(&root, "beta", &[]);

        let rows = read_rows(&root, &nothing_running, &no_agents, &nothing_registered);

        assert!(row(&rows, "alpha").windows.is_empty());
        assert!(row(&rows, "beta").windows.is_empty());
        assert_eq!(state_for(row(&rows, "alpha"), "w1"), WorkspaceState::NotOpen);
    }

    #[test]
    fn a_plain_file_in_the_workspaces_root_gives_no_row() {
        let root = scratch("plainfile");
        fs::write(root.join("notes.txt"), "not a workspace").unwrap();
        add_workspace(&root, "alpha", &[]);

        let rows = read_rows(&root, &nothing_running, &no_agents, &nothing_registered);

        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "alpha");
    }

    #[test]
    fn two_open_workspaces_show_the_agent_counts_their_own_engines_report() {
        let root = scratch("agents");
        add_workspace(&root, "alpha", &[("w1", "C:/alpha")]);
        add_workspace(&root, "beta", &[("w2", "C:/beta")]);
        let agents = |name: &str| match name {
            "alpha" => Some(3),
            "beta" => Some(5),
            _ => None,
        };

        let rows = read_rows(&root, &|_| true, &agents, &nothing_registered);

        assert_eq!(row(&rows, "alpha").agents, Some(3));
        assert_eq!(row(&rows, "beta").agents, Some(5));
        assert_ne!(row(&rows, "alpha").agents, row(&rows, "beta").agents);
    }

    #[test]
    fn a_workspace_without_an_agent_answer_is_written_as_null_and_read_back_as_none() {
        let handoff = scratch("nulls").join("handoff");
        let rows = vec![WorkspaceRow { name: "gamma".into(), running: false, windows: vec![], agents: None, folders: vec![], workspace_file: None }];
        write_file(&handoff, &rows).unwrap();

        let text = fs::read_to_string(handoff.join("workspaces.json")).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert!(value["workspaces"][0]["agents"].is_null());
        let read_back: Vec<WorkspaceRow> = serde_json::from_value(value["workspaces"].clone()).unwrap();
        assert_eq!(read_back[0].agents, None);
    }

    #[test]
    fn an_open_workspace_lists_the_folders_of_its_windows_and_a_closed_one_its_registered_folders() {
        let root = scratch("folders");
        add_workspace(&root, "alpha", &[("w1", "/a/one\n/a/two"), ("w2", "/a/two\n/a/three")]);
        add_workspace(&root, "beta", &[]);
        let registered = |name: &str| match name {
            "beta" => vec!["/b/proj".to_string()],
            _ => vec!["/must/not/be/used".to_string()],
        };

        let rows = read_rows(&root, &nothing_running, &no_agents, &registered);

        assert_eq!(row(&rows, "alpha").folders, vec!["/a/one", "/a/two", "/a/three"]);
        assert_eq!(row(&rows, "beta").folders, vec!["/b/proj"]);

        let handoff = scratch("folders-write").join("handoff");
        write_file(&handoff, &rows).unwrap();
        let text = fs::read_to_string(handoff.join("workspaces.json")).unwrap();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["version"], 1);
        let read_back: Vec<WorkspaceRow> = serde_json::from_value(value["workspaces"].clone()).unwrap();
        assert_eq!(row(&read_back, "alpha").folders, row(&rows, "alpha").folders);
    }
}
