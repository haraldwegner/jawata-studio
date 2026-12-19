//! Which workspace's engine answers one tool call. The first rule that answers: a handle an engine issued, a path the call names, the
//! project key it names, the session's folder, the folder's window and the own engine, the only workspace there is, and last the tool's
//! class. Only adding or loading a project is refused when nothing names its workspace: the refusal lists the workspaces and their keys.
//! No tool is refused because of the session's folder (5.3, his ruling 2026-12-19).

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

/// One project as its engine reports it.
#[derive(Debug, Clone)]
pub struct Project {
    pub key: String,
    pub path: String,
}

/// One running workspace.
#[derive(Debug, Clone)]
pub struct Workspace {
    pub name: String,
    pub projects: Vec<Project>,
    /// Whether this is the studio's own engine for windows without a Java project, as the routes file marks it (`"own": true`).
    pub own: bool,
    /// The folders of the open editor windows whose lists the studio filed in this workspace's folder (the windows its launch gave this
    /// workspace; for the own engine, the windows without Java), as they stood when the call came. This engine serves those folders.
    pub windows: Vec<String>,
}

/// What a tool needs when nothing in the call or the session says which workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    /// Any engine answers the same: the knowledge store and the agent programs.
    Any,
    /// Every engine is asked and the answers are listed.
    All,
    /// Only the right workspace may answer.
    Located,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    One(usize),
    All,
    Refused(String),
}

/// The argument and answer names under which an engine's handles travel.
const HANDLE_NAMES: [&str; 9] =
    ["undoChangeId", "changeId", "planId", "hireId", "sessionId", "sweepId", "artifactId", "incidentId", "query_id"];

/// Arguments that name a file or folder.
const PATH_NAMES: [&str; 6] = ["filePath", "path", "folder", "workingDirectory", "projectPath", "boardFile"];

/// The handles engines have issued so far, each with the name of the workspace that issued it: a name stays when the list changes.
#[derive(Debug, Default)]
pub struct Handles {
    issued: HashMap<(String, String), String>,
}

impl Handles {
    /// Remembers every handle in an engine's answer, however deep it sits.
    pub fn record(&mut self, answer: &Value, workspace: &str) {
        match answer {
            Value::Object(fields) => {
                for (name, value) in fields {
                    match value.as_str() {
                        Some(id) if HANDLE_NAMES.contains(&name.as_str()) => {
                            self.issued.insert((name.clone(), id.to_string()), workspace.to_string());
                        }
                        _ => self.record(value, workspace),
                    }
                }
            }
            Value::Array(items) => items.iter().for_each(|item| self.record(item, workspace)),
            _ => {}
        }
    }

    fn issuer(&self, arguments: &Value) -> Option<&str> {
        HANDLE_NAMES.iter().find_map(|name| {
            let id = arguments.get(name)?.as_str()?;
            self.issued.get(&(name.to_string(), id.to_string())).map(String::as_str)
        })
    }
}

/// The class of a published tool, or `None` for a tool this build does not know.
pub fn class_of(tool: &str, arguments: &Value) -> Option<Class> {
    let class = match tool {
        "experience" | "brains" => Class::Any,
        "health_check" | "plan_steps" | "field" | "team" => Class::All,
        "project" if arguments.get("action").and_then(Value::as_str) == Some("list") => Class::All,
        "analyze" | "apply_cleanup" | "apply_null_annotations" | "change_method_signature" | "compile_workspace" | "data" | "debug"
        | "delete_anonymous_implementation" | "dependency" | "extract" | "files" | "find_duplicate_code" | "find_field_writes"
        | "find_modernization" | "find_pattern_usages" | "find_quality_issue" | "find_references" | "find_string_literals"
        | "find_tests" | "format" | "generate" | "get_at_position" | "get_call_hierarchy" | "get_diagnostics" | "git"
        | "go_to_definition" | "hierarchy" | "hire" | "hire_wait" | "inline" | "inspect" | "load_project" | "lookup" | "move"
        | "organize_imports" | "plan_board" | "profile" | "project" | "publish" | "quick_fix" | "refactor_to_pattern" | "refactoring"
        | "refresh_workspace" | "rename_symbol" | "run_tests" | "search_symbols" | "shell" | "shell_wait" | "validate_syntax" => Class::Located,
        _ => return None,
    };
    Some(class)
}

/// The workspace holding `path`: the one with the longest project path that equals it or is a folder above it, by whole folder names.
/// True for the `project` actions that go by the Java rule in agent mode: list, add and remove.
pub fn is_java_project_action(tool: &str, arguments: &Value) -> bool {
    tool == "project" && matches!(arguments.get("action").and_then(Value::as_str), Some("list" | "add" | "remove"))
}

fn holder(workspaces: &[Workspace], path: &str) -> Option<usize> {
    let path = Path::new(path);
    workspaces
        .iter()
        .enumerate()
        .filter_map(|(index, workspace)| {
            let depth = workspace.projects.iter().filter(|p| path.starts_with(&p.path)).map(|p| Path::new(&p.path).components().count()).max()?;
            Some((depth, index))
        })
        // the first listed wins a tie, so the answer does not change from call to call
        .max_by_key(|(depth, index)| (*depth, usize::MAX - *index))
        .map(|(_, index)| index)
}

/// The workspace of a session: the one holding its folder, or else the only one with projects below it, or else, for a folder no project
/// touches, the one workspace an open window holding the folder belongs to.
pub(crate) fn of_folder(workspaces: &[Workspace], folder: &str) -> Option<usize> {
    holder(workspaces, folder).or_else(|| {
        let below: Vec<usize> = workspaces
            .iter()
            .enumerate()
            .filter(|(_, w)| w.projects.iter().any(|p| Path::new(&p.path).starts_with(folder)))
            .map(|(index, _)| index)
            .collect();
        match (below.len(), &of_windows(workspaces, folder)[..]) {
            (1, _) => Some(below[0]),
            (0, [only]) => Some(*only),
            _ => None,
        }
    })
}

/// 28hb-304 section 7c, his rule (showstopper plan section 2): a session's folders are its window's and those of the workspaces sharing one.
/// The studio files the list of a window's folders in the folder of the workspace its launch chose for the window (the own engine's for a
/// window without Java), and that engine serves the window's folders; so a folder of a window, inside one or above one, belongs to every
/// engine whose folder holds such a list, the own engine included. Since 5.3 (restriction by role only) a folder several engines hold is
/// answered by the first of them that is not the own engine, else the first listed, and never refused: the caller is not asked which.
fn of_windows(workspaces: &[Workspace], folder: &str) -> Vec<usize> {
    (0..workspaces.len()).filter(|i| shares_a_folder(&workspaces[*i].windows, folder)).collect()
}

/// The engines between which a folder that no single workspace takes is undecided: the workspaces with projects below it when there are
/// several, else every engine whose window lists hold it.
pub(crate) fn undecided(workspaces: &[Workspace], folder: &str) -> Vec<usize> {
    let below: Vec<usize> =
        (0..workspaces.len()).filter(|i| workspaces[*i].projects.iter().any(|p| Path::new(&p.path).starts_with(folder))).collect();
    if below.len() > 1 {
        below
    } else {
        of_windows(workspaces, folder)
    }
}

/// Whether the folder is one of the window folders, lies inside one, or holds one.
fn shares_a_folder(windows: &[String], folder: &str) -> bool {
    windows.iter().any(|window| Path::new(folder).starts_with(window) || Path::new(window).starts_with(folder))
}

fn named_paths(arguments: &Value) -> Vec<&str> {
    let mut paths: Vec<&str> = PATH_NAMES.iter().filter_map(|name| arguments.get(name)?.as_str()).collect();
    paths.extend(arguments.get("filePaths").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str));
    paths.extend(arguments.get("scope").and_then(|scope| scope.get("filePath")).and_then(Value::as_str));
    paths
}

fn refusal(workspaces: &[Workspace], why: &str) -> Route {
    if workspaces.is_empty() {
        return Route::Refused("No jawata workspace is running. Start one in the jawata studio, then call again.".to_string());
    }
    let listed: Vec<String> = workspaces
        .iter()
        .map(|w| format!("{} (projectKey: {})", w.name, w.projects.iter().map(|p| p.key.as_str()).collect::<Vec<_>>().join(", ")))
        .collect();
    Route::Refused(format!(
        "{why} Call again with `projectKey`, or with `filePath` naming a file of the workspace you mean. Workspaces: {}.",
        listed.join("; ")
    ))
}

/// The workspace a call names by itself, ahead of any session folder or default: the issuer of a handle it carries, the holder of the paths it
/// names, or the workspace with the project key it names. `None` when the call names none of these.
pub fn by_name(workspaces: &[Workspace], arguments: &Value, by_folder: Option<usize>, handles: &Handles) -> Option<Route> {
    if let Some(issuer) = handles.issuer(arguments).and_then(|name| workspaces.iter().position(|w| w.name == name)) {
        return Some(Route::One(issuer));
    }
    let mut holders: Vec<usize> = named_paths(arguments).into_iter().filter_map(|path| holder(workspaces, path)).collect();
    holders.sort_unstable();
    holders.dedup();
    match holders[..] {
        [only] => return Some(Route::One(only)),
        [] => {}
        _ => {
            let names: Vec<&str> = holders.iter().map(|i| workspaces[*i].name.as_str()).collect();
            return Some(refusal(workspaces, &format!("The call names files of more than one workspace ({}).", names.join(", "))));
        }
    }
    if let Some(key) = arguments.get("projectKey").and_then(Value::as_str) {
        let with_key: Vec<usize> = (0..workspaces.len()).filter(|i| workspaces[*i].projects.iter().any(|p| p.key == key)).collect();
        return Some(match with_key[..] {
            [only] => Route::One(only),
            [] => refusal(workspaces, &format!("No running workspace has a project with the key `{key}`.")),
            // the same key in two workspaces: the session's folder says which, or nothing does
            _ => match by_folder.filter(|index| with_key.contains(index)) {
                Some(index) => Route::One(index),
                None => refusal(workspaces, &format!("More than one workspace has a project with the key `{key}`.")),
            },
        });
    }
    None
}

/// Which workspace answers this call. `_java` is unused since 5.3: a Java and a non-Java call are routed alike, because no tool is refused
/// for its folder, and the own engine is chosen for a folder only when no workspace has Java at that folder.
pub fn route(workspaces: &[Workspace], tool: &str, arguments: &Value, session_folder: Option<&str>, handles: &Handles, _java: bool) -> Route {
    if workspaces.is_empty() {
        return refusal(workspaces, "");
    }
    let by_folder = session_folder.and_then(|folder| of_folder(workspaces, folder));
    if let Some(named) = by_name(workspaces, arguments, by_folder, handles) {
        return named;
    }
    // a path outside every workspace that is being added or loaded says nothing about which one gets it
    let adds = tool == "load_project" || (tool == "project" && arguments.get("action").and_then(Value::as_str) == Some("add"));
    if let Some(index) = by_folder.filter(|_| !adds) {
        return Route::One(index);
    }
    // 5.3 (his ruling 2026-12-19: restriction is by role only, access is the union). A folder that rule R3 did not decide goes, in this
    // order: to a workspace whose window list shares the folder (the own engine preferred among them, since it serves the window); else to
    // the first workspace with a project at or below the folder; else to the own engine when one is listed. No tool is refused for its folder.
    if let (Some(folder), false) = (session_folder, adds) {
        let windows = of_windows(workspaces, folder);
        if let Some(index) = windows.iter().copied().find(|i| !workspaces[*i].own).or_else(|| windows.first().copied()) {
            return Route::One(index);
        }
        if let Some(index) = (0..workspaces.len()).find(|i| workspaces[*i].projects.iter().any(|p| Path::new(&p.path).starts_with(folder))) {
            return Route::One(index);
        }
        if let Some(index) = workspaces.iter().position(|w| w.own) {
            return Route::One(index);
        }
    }
    if workspaces.len() == 1 {
        return Route::One(0);
    }
    match class_of(tool, arguments) {
        Some(Class::Any) => Route::One(0),
        Some(Class::All) => Route::All,
        // R7: a project added or loaded names its workspace, or the call is refused and says so
        _ if adds => refusal(workspaces, &format!("Several jawata workspaces are running and nothing in this `{tool}` call says which one is meant.")),
        // R8: nothing else names one: the own engine, else the first workspace
        _ => Route::One(workspaces.iter().position(|w| w.own).unwrap_or(0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn workspace(name: &str, projects: &[(&str, &str)]) -> Workspace {
        Workspace {
            name: name.into(),
            projects: projects.iter().map(|(key, path)| Project { key: key.to_string(), path: path.to_string() }).collect(),
            own: false,
            windows: vec![],
        }
    }

    /// 0: beta, 1: beta-old, 2: jats (engine-reported keys that are not folder names).
    fn three() -> Vec<Workspace> {
        vec![
            workspace("beta", &[("beta", "/a/beta")]),
            workspace("old", &[("beta-old", "/a/beta-old")]),
            workspace("jats", &[("com-x-y", "/j/com.x.y"), ("com-x-z", "/j/com.x.z")]),
        ]
    }

    fn asked(tool: &str, arguments: Value, folder: Option<&str>) -> Route {
        route(&three(), tool, &arguments, folder, &Handles::default(), false)
    }

    #[test]
    fn project_actions_list_add_remove_are_the_java_ones() {
        assert!(is_java_project_action("project", &json!({"action": "list"})));
        assert!(is_java_project_action("project", &json!({"action": "add"})));
        assert!(is_java_project_action("project", &json!({"action": "remove"})));
        assert!(!is_java_project_action("project", &json!({"action": "order_done"})));
        assert!(!is_java_project_action("project", &json!({"action": "status"})));
        assert!(!is_java_project_action("project", &json!({})));
        assert!(!is_java_project_action("search_symbols", &json!({"action": "list"})));
    }

    #[test]
    fn a_path_goes_to_the_project_holding_it_by_whole_folder_names() {
        assert_eq!(asked("search_symbols", json!({"filePath": "/a/beta-old/src/A.java"}), None), Route::One(1));
        assert_eq!(asked("search_symbols", json!({"filePath": "/a/beta/src/A.java"}), Some("/j/com.x.y")), Route::One(0));
        assert_eq!(asked("organize_imports", json!({"scope": {"filePath": "/j/com.x.z/B.java"}}), None), Route::One(2));
        assert_eq!(asked("apply_cleanup", json!({"filePaths": ["/a/beta/A.java", "/a/beta/B.java"]}), None), Route::One(0));
    }

    #[test]
    fn paths_in_two_workspaces_are_refused() {
        let route = asked("apply_cleanup", json!({"filePaths": ["/a/beta/A.java", "/a/beta-old/B.java"]}), None);
        assert!(matches!(route, Route::Refused(ref why) if why.contains("beta") && why.contains("old")), "{route:?}");
    }

    #[test]
    fn the_key_the_engine_reports_names_the_workspace() {
        assert_eq!(asked("compile_workspace", json!({"projectKey": "com-x-y"}), Some("/a/beta")), Route::One(2));
        assert!(matches!(asked("compile_workspace", json!({"projectKey": "nobody"}), None), Route::Refused(_)));
    }

    #[test]
    fn the_session_folder_decides_when_the_call_names_nothing() {
        // inside a project, and above the projects of exactly one workspace
        assert_eq!(asked("compile_workspace", json!({}), Some("/a/beta/src")), Route::One(0));
        assert_eq!(asked("compile_workspace", json!({}), Some("/j")), Route::One(2));
        // above two workspaces: the first listed below answers, with no question
        assert_eq!(asked("compile_workspace", json!({}), Some("/a")), Route::One(0));
    }

    #[test]
    fn a_call_naming_nothing_from_a_folder_nothing_holds_goes_to_the_first_workspace() {
        assert_eq!(asked("rename_symbol", json!({"newName": "x"}), Some("/elsewhere")), Route::One(0));
        assert_eq!(asked("rename_symbol", json!({"newName": "x"}), None), Route::One(0));
    }

    /// `three()` and the studio's own engine for windows without Java, listed last and marked as the routes file marks it. Its name is not
    /// the studio's, on purpose: the forwarder finds it by the marker.
    fn three_and_the_own_engine() -> Vec<Workspace> {
        let mut all = three();
        all.push(Workspace { name: "any-name-at-all".into(), projects: vec![], own: true, windows: vec!["/q/website".into()] });
        all
    }

    /// 28hb-304, his ruling 2026-12-18: an agent started in a folder that no open editor window holds and no workspace touches is a
    /// command line in a stray folder; it is not refused, the studio's own engine serves it, for every tool (5.3). A window's folder, a folder inside it and a folder above it
    /// are the window's.
    #[test]
    fn a_folder_no_window_holds_and_no_workspace_touches_gets_the_own_engine_for_every_tool() {
        let all = three_and_the_own_engine();
        for tool in ["hire", "files", "shell", "experience", "health_check", "search_symbols", "rename_symbol"] {
            assert_eq!(route(&all, tool, &json!({}), Some("/q/elsewhere"), &Handles::default(), false), Route::One(3), "{tool}");
        }
        for folder in ["/q/website", "/q/website/docs", "/q"] {
            assert_eq!(route(&all, "hire", &json!({}), Some(folder), &Handles::default(), false), Route::One(3), "{folder}");
        }
    }

    /// 28hb-304, his ruling 2026-12-18: a folder no workspace holds has no Java, and nothing is held back for it. The session of such a
    /// folder (the Quantefakt website window) is served by the studio's own engine for every tool, `hire` and `files` included, where it
    /// was refused with "Several jawata workspaces are running and nothing ... says which one is meant".
    #[test]
    fn a_folder_no_workspace_touches_is_served_by_the_own_engine_for_every_tool() {
        let all = three_and_the_own_engine();
        for tool in ["hire", "hire_wait", "files", "shell", "git", "plan_board", "publish", "rename_symbol", "search_symbols"] {
            assert_eq!(route(&all, tool, &json!({}), Some("/q/website"), &Handles::default(), false), Route::One(3), "{tool}");
        }
        // a file of that folder named by the call goes to the same engine
        assert_eq!(route(&all, "files", &json!({"path": "/q/website/docs/a.md"}), Some("/q/website"), &Handles::default(), false), Route::One(3));
    }

    /// The controls of the same rule: a folder a workspace holds, or lies above, goes to that workspace as before, and so does a folder above
    /// several workspaces (nothing is guessed), and a session whose folder is unknown.
    #[test]
    fn the_own_engine_serves_no_folder_a_workspace_touches() {
        let all = three_and_the_own_engine();
        assert_eq!(route(&all, "files", &json!({}), Some("/a/beta/src"), &Handles::default(), false), Route::One(0));
        assert_eq!(route(&all, "hire", &json!({}), Some("/j"), &Handles::default(), false), Route::One(2));
        assert_eq!(route(&all, "rename_symbol", &json!({}), Some("/a"), &Handles::default(), false), Route::One(0));
        assert_eq!(route(&all, "rename_symbol", &json!({}), None, &Handles::default(), false), Route::One(3));
    }

    /// A folder above several workspaces (a command line started higher up, to the root at most) is answered by the first of them listed, with
    /// no question, since no call is refused for its folder (5.3).
    #[test]
    fn a_folder_above_several_workspaces_goes_to_the_first_listed_below_with_no_question() {
        assert_eq!(route(&three(), "rename_symbol", &json!({}), Some("/a"), &Handles::default(), false), Route::One(0));
        assert_eq!(route(&three(), "compile_workspace", &json!({}), Some("/a"), &Handles::default(), false), Route::One(0));
        assert_eq!(route(&three(), "rename_symbol", &json!({}), Some("/"), &Handles::default(), false), Route::One(0));
    }

    /// The forwarder finds the own engine by the routes file's marker and by nothing else, so the two programs share no copy of a name: an
    /// engine that carries the name but not the marker is a workspace like any other.
    #[test]
    fn the_own_engine_is_found_by_its_marker_and_not_by_its_name() {
        let mut named = three();
        named.push(workspace("windows-without-java", &[]));
        assert_eq!(route(&named, "hire", &json!({}), Some("/q/website"), &Handles::default(), false), Route::One(0));
        assert_eq!(route(&three_and_the_own_engine(), "hire", &json!({}), Some("/q/website"), &Handles::default(), false), Route::One(3));
    }

    /// His window "jawata-dev (Workspace)" as the studio records it: the list of its folders is filed in the folder of workspace jawata-dev,
    /// which holds the Java project /w/jawata-mcp; /w/jawata-plans is a folder of the window and no Java project. patterns holds a project
    /// that is also a folder of the window, orb shares nothing with the window, and the own engine holds the list of a window without Java.
    fn his_window() -> Vec<Workspace> {
        let folders = ["/w/jawata-studio", "/w/jawata-mcp", "/w/jawata-enterprise", "/w/java-design-patterns", "/w/jawata-chat", "/w/jawata-eclipse", "/w/jawata-plans"];
        let mut dev = workspace("jawata-dev", &[("jawata-mcp", "/w/jawata-mcp")]);
        dev.windows = folders.iter().map(|f| f.to_string()).collect();
        vec![
            dev,
            workspace("patterns", &[("java-design-patterns", "/w/java-design-patterns")]),
            workspace("orb", &[("orb", "/o/orb")]),
            Workspace { name: "any-name-at-all".into(), projects: vec![], own: true, windows: vec!["/q/website".into()] },
        ]
    }

    /// 28hb-304 section 7c, his words 2026-12-18: "the workspace should be the union of the VSCode workspace and javata-dev". A session in a
    /// folder of his window that is no Java project is served by the workspace whose folder holds the window's list, for every tool, while
    /// other workspaces and the own engine run; it was refused with "held by no open editor window and by no jawata workspace".
    #[test]
    fn a_folder_of_a_window_with_java_that_is_no_project_is_served_by_the_windows_workspace() {
        let all = his_window();
        for folder in ["/w/jawata-plans", "/w/jawata-plans/sprint-28"] {
            for tool in ["hire", "hire_wait", "files", "shell", "plan_board", "search_symbols", "compile_workspace", "rename_symbol"] {
                assert_eq!(route(&all, tool, &json!({}), Some(folder), &Handles::default(), false), Route::One(0), "{folder} {tool}");
            }
        }
        // a file of that folder named by the call goes the same way
        assert_eq!(route(&all, "files", &json!({"path": "/w/jawata-plans/a.md"}), Some("/w/jawata-plans"), &Handles::default(), false), Route::One(0));
        // the union: a project of another workspace that shares a folder with the window is still served by that workspace when named
        assert_eq!(route(&all, "search_symbols", &json!({"filePath": "/w/java-design-patterns/A.java"}), Some("/w/jawata-plans"), &Handles::default(), false), Route::One(1));
    }

    /// The controls of the window rule: a window without Java still goes to the own engine; a folder no window holds and no workspace touches
    /// is not refused, the call goes to the own engine (5.3); a workspace that shares nothing with the window (orb) is given nothing.
    #[test]
    fn the_window_rule_leaves_the_own_engine_the_stray_folder_and_unrelated_workspaces_as_they_were() {
        let all = his_window();
        assert_eq!(route(&all, "hire", &json!({}), Some("/q/website"), &Handles::default(), false), Route::One(3));
        let stray = route(&all, "hire", &json!({}), Some("/q/elsewhere"), &Handles::default(), false);
        assert_eq!(stray, Route::One(3), "{stray:?}");
        // orb shares nothing with the window: the window's folders and its projects go to jawata-dev, and orb's only by orb's own paths
        for folder in ["/w/jawata-plans", "/w/jawata-mcp/src"] {
            assert_eq!(route(&all, "compile_workspace", &json!({}), Some(folder), &Handles::default(), false), Route::One(0), "{folder}");
        }
        assert_eq!(route(&all, "compile_workspace", &json!({"filePath": "/o/orb/A.java"}), Some("/w/jawata-plans"), &Handles::default(), false), Route::One(2));
    }

    /// Audit F1: one folder in the list of his window (filed in jawata-dev) and in the list of a window without Java (filed in the own engine).
    /// A person's session names no window, so the folder's engine is not guessed for a Java call that names nothing: it is asked, and a call
    /// that names the project goes there. A call that is not about Java goes to the workspace, since both engines serve the folder.
    #[test]
    fn a_folder_of_a_window_with_java_and_of_a_window_without_goes_to_the_window_with_java() {
        let mut all = his_window();
        all[3].windows = vec!["/q/website".into(), "/w/jawata-plans".into()];
        let asked = route(&all, "search_symbols", &json!({"query": "X"}), Some("/w/jawata-plans"), &Handles::default(), true);
        assert_eq!(asked, Route::One(0), "{asked:?}");
        assert_eq!(route(&all, "search_symbols", &json!({"projectKey": "jawata-mcp"}), Some("/w/jawata-plans"), &Handles::default(), true), Route::One(0));
        for tool in ["hire", "files", "shell", "plan_board"] {
            assert_eq!(route(&all, tool, &json!({}), Some("/w/jawata-plans"), &Handles::default(), false), Route::One(0), "{tool}");
        }
        assert_eq!(route(&all, "files", &json!({"path": "/w/jawata-plans/a.md"}), Some("/w/jawata-plans"), &Handles::default(), false), Route::One(0));
    }

    /// 5.3 correction: a Java call in a folder held by a window with Java and by a window without Java goes to the workspace whose Java lies
    /// there; the own engine holds no Java, and a non-Java call goes to the same workspace.
    #[test]
    fn window_engine_a_java_call_in_a_folder_of_a_window_with_java_and_a_window_without_goes_to_the_workspace() {
        let mut all = his_window();
        all[3].windows = vec!["/q/website".into(), "/w/jawata-plans".into()];
        assert_eq!(route(&all, "search_symbols", &json!({}), Some("/w/jawata-plans"), &Handles::default(), true), Route::One(0));
        for tool in ["hire", "files", "shell", "plan_board"] {
            assert_eq!(route(&all, tool, &json!({}), Some("/w/jawata-plans"), &Handles::default(), false), Route::One(0), "{tool}");
        }
    }

    /// One folder in the windows of two workspaces: a tool that changes code is not guessed, and the sentence names those two and no other.
    #[test]
    fn a_folder_in_windows_of_two_workspaces_goes_to_the_first_listed() {
        let mut all = his_window();
        all[2].windows = vec!["/w/jawata-plans".into()];
        let routed = route(&all, "rename_symbol", &json!({}), Some("/w/jawata-plans"), &Handles::default(), false);
        assert_eq!(routed, Route::One(0), "{routed:?}");
        assert_eq!(route(&all, "experience", &json!({}), Some("/w/jawata-plans"), &Handles::default(), false), Route::One(0));
    }

    #[test]
    fn with_one_workspace_running_everything_goes_there() {
        let one = vec![workspace("solo", &[("solo", "/s")])];
        assert_eq!(route(&one, "rename_symbol", &json!({}), None, &Handles::default(), false), Route::One(0));
    }

    #[test]
    fn a_handle_goes_back_to_the_engine_that_issued_it() {
        let mut handles = Handles::default();
        handles.record(&json!({"success": true, "data": {"filesModified": [], "undoChangeId": "u-1"}}), "old");
        handles.record(&json!({"data": {"query_id": "q-1", "candidates": []}}), "jats");
        let ask = |tool: &str, arguments: Value| route(&three(), tool, &arguments, Some("/a/beta"), &handles, false);
        assert_eq!(ask("refactoring", json!({"action": "undo", "undoChangeId": "u-1"})), Route::One(1));
        assert_eq!(ask("experience", json!({"kind": "decide", "query_id": "q-1"})), Route::One(2));
        // an unknown handle falls through to the next rule
        assert_eq!(ask("refactoring", json!({"action": "undo", "undoChangeId": "u-9"})), Route::One(0));
    }

    #[test]
    fn store_and_status_tools_need_no_workspace() {
        assert_eq!(asked("experience", json!({"kind": "recall"}), None), Route::One(0));
        assert_eq!(asked("brains", json!({"action": "models"}), None), Route::One(0));
        assert_eq!(asked("health_check", json!({}), None), Route::All);
        assert_eq!(asked("project", json!({"action": "list"}), None), Route::All);
        assert_eq!(asked("plan_steps", json!({}), None), Route::All);
        assert!(matches!(asked("project", json!({"action": "remove", "projectKey": "nobody"}), None), Route::Refused(_)));
        assert!(matches!(asked("project", json!({"action": "add", "projectPath": "/new/place"}), None), Route::Refused(_)));
    }

    /// 5.3, his ruling 2026-12-19 (restriction by role only, access the union): a folder no window list holds and no workspace touches is
    /// served by the own engine for every tool.
    #[test]
    fn window_engine_unlisted_folder_gets_the_own_engine_for_every_tool() {
        let all = three_and_the_own_engine();
        for tool in ["hire", "files", "shell", "experience", "health_check", "search_symbols", "rename_symbol"] {
            assert_eq!(route(&all, tool, &json!({}), Some("/q/elsewhere"), &Handles::default(), false), Route::One(3), "{tool}");
        }
    }

    /// A non-Java call in a folder that two workspaces' projects lie below and the own engine's windows hold goes to the own engine, with no question.
    #[test]
    fn window_engine_non_java_call_in_a_folder_held_by_two_engines_goes_to_the_own_engine() {
        let own = Workspace { name: "own".into(), projects: vec![], own: true, windows: vec!["/shared".into()] };
        let all = vec![workspace("a", &[("a", "/shared/a")]), workspace("b", &[("b", "/shared/b")]), own];
        for tool in ["files", "hire", "shell", "rename_symbol"] {
            assert_eq!(route(&all, tool, &json!({}), Some("/shared"), &Handles::default(), false), Route::One(2), "{tool}");
        }
    }

    /// His three windows as workspaces: each session is served by its own workspace, in order, and a named file goes to the workspace it lies in.
    #[test]
    fn window_engine_each_of_his_sessions_is_served_by_its_own_workspace() {
        let all = vec![
            workspace("javata-dev", &[("jawata-dev", "/w/jawata-dev"), ("jawata-plans", "/w/jawata-plans"), ("enterprise", "/w/enterprise")]),
            workspace("orb-strategy", &[("orb-a", "/w/orb/a"), ("orb-b", "/w/orb/b")]),
            Workspace { name: "own".into(), projects: vec![], own: true, windows: vec!["/q/QuantefaktWeb".into()] },
        ];
        for tool in ["files", "hire", "search_symbols"] {
            for (folder, index) in [("/w/jawata-plans", 0), ("/w/orb/b", 1), ("/q/QuantefaktWeb/src", 2)] {
                assert_eq!(route(&all, tool, &json!({}), Some(folder), &Handles::default(), false), Route::One(index), "{tool} {folder}");
            }
        }
        assert_eq!(route(&all, "search_symbols", &json!({}), Some("/w/jawata-dev"), &Handles::default(), false), Route::One(0));
        assert_eq!(route(&all, "files", &json!({"filePath": "/w/orb/a/X.java"}), Some("/q/QuantefaktWeb/src"), &Handles::default(), false), Route::One(1));
    }

    /// A folder above two workspaces that no window holds: the first listed below answers, for `rename_symbol`, `compile_workspace` and `/`.
    #[test]
    fn window_engine_folder_above_two_workspaces_goes_to_the_first_listed_below() {
        assert_eq!(asked("compile_workspace", json!({}), Some("/a")), Route::One(0));
        assert_eq!(asked("rename_symbol", json!({}), Some("/a")), Route::One(0));
        assert_eq!(asked("rename_symbol", json!({}), Some("/")), Route::One(0));
    }

    /// A session with no folder: the own engine answers a tool that changes code when one is listed; with none listed, the first workspace.
    #[test]
    fn window_engine_a_session_without_a_folder_goes_to_the_own_engine_or_the_first() {
        assert_eq!(route(&three_and_the_own_engine(), "rename_symbol", &json!({}), None, &Handles::default(), false), Route::One(3));
        assert_eq!(asked("rename_symbol", json!({}), None), Route::One(0));
    }

    /// Adding a project that no workspace is named for is still refused, and the refusal says the call must name the workspace.
    #[test]
    fn window_engine_project_add_naming_no_workspace_is_refused_and_says_to_name_one() {
        let routed = asked("project", json!({"action": "add", "projectPath": "/new/place"}), None);
        let Route::Refused(why) = routed else { panic!("{routed:?}") };
        assert!(why.contains("nothing in this `project` call says which one is meant"), "{why}");
    }

    /// Red the day the engine adds a tool: somebody has to say which workspace answers it.
    #[test]
    fn every_published_tool_has_a_class() {
        let surface: Value = serde_json::from_str(include_str!("../../engine-surface.json")).unwrap();
        let unclassed: Vec<&str> = surface["live"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .filter(|tool| class_of(tool, &json!({})).is_none())
            .collect();
        assert!(unclassed.is_empty(), "no class: {unclassed:?}");
    }
}
