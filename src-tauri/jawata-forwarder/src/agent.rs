//! Agent mode of the forwarder: the one session an agent runs in, the engine it is hosted by, and the Java routing of its calls.

use serde_json::Value;

use crate::route::{by_name, of_folder, undecided, Handles, Route, Workspace};

/// What agent mode is started with: the agent's own session, the engine that hosts it and the chat window it runs in.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentConfig {
    pub session: String,
    pub host: String,
    pub chat_session: String,
    pub window: String,
    pub cwd: String,
    pub java_workspace: Option<String>,
}

impl AgentConfig {
    /// Reads the configuration from the environment the agent's server entry sets.
    pub fn from_env() -> Result<AgentConfig, String> {
        AgentConfig::from_lookup(|name| std::env::var(name).ok())
    }

    /// Reads the configuration through a lookup of variable names. The session and the host are required; an empty java workspace is none.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<AgentConfig, String> {
        let required = |name: &str| {
            get(name).filter(|value| !value.is_empty()).ok_or_else(|| format!("{name} is not set; agent mode needs it"))
        };
        let session = required("JAWATA_DOOR_SESSION")?;
        let host = required("JAWATA_DOOR_HOST")?;
        let optional = |name: &str| get(name).unwrap_or_default();
        Ok(AgentConfig {
            session,
            host,
            chat_session: optional("JAWATA_DOOR_CHAT_SESSION"),
            window: optional("JAWATA_DOOR_WINDOW"),
            cwd: optional("JAWATA_DOOR_CWD"),
            java_workspace: get("JAWATA_DOOR_JAVA_WORKSPACE").filter(|value| !value.is_empty()),
        })
    }

    /// The `_meta` the forwarder adds to every request: the chat session, the window and the folder, leaving out an empty one.
    pub fn meta(&self) -> Value {
        let mut meta = serde_json::Map::new();
        for (key, value) in [("jawata/root", &self.chat_session), ("jawata/window", &self.window), ("jawata/cwd", &self.cwd)] {
            if !value.is_empty() {
                meta.insert(key.to_string(), Value::from(value.as_str()));
            }
        }
        Value::Object(meta)
    }
}

/// The studio's name for the own engine (studio file src-tauri/src/door.rs, `OWN_ENGINE_NAME`). It is used ONLY to decide that an unlisted
/// host is the own engine; the engine itself is still found by its `own` marker in the routes file.
pub const OWN_ENGINE_HOST: &str = "windows-without-java";

/// The index of the agent's engine among the listed engines, given as (name, marked own): the engine named as the host; when none is, and
/// the host is `OWN_ENGINE_HOST`, the engine marked own; else none.
pub fn agent_engine_index<'a>(host: &str, engines: impl IntoIterator<Item = (&'a str, bool)>) -> Option<usize> {
    let listed: Vec<(&str, bool)> = engines.into_iter().collect();
    listed.iter().position(|(name, _)| *name == host).or_else(|| {
        if host == OWN_ENGINE_HOST {
            listed.iter().position(|(_, own)| *own)
        } else {
            None
        }
    })
}

/// Where a Java call goes in agent mode: the workspace a call names by itself, else the java workspace, else the workspace that holds the
/// chat's folder, else the own engine for windows without Java, else the host.
pub fn route_java(config: &AgentConfig, workspaces: &[Workspace], arguments: &Value, handles: &Handles) -> Route {
    if let Some(named) = by_name(workspaces, arguments, None, handles) {
        return named;
    }
    if let Some(index) = config.java_workspace.as_deref().and_then(|name| workspaces.iter().position(|w| w.name == name)) {
        return Route::One(index);
    }
    // 28hb-304 (row 28hb-309): with no Java workspace named, the workspace that holds the chat's folder answers, or the workspace of the open
    // window that holds it (section 7c: the engine names no Java workspace when the window's Java is the host's own), else the own engine for
    // windows without Java does; the host answers only when it is neither, so the host's projects are never given to a chat whose folder
    // shares nothing with them
    // audit F1, F2: a folder several engines hold (windows of a workspace and of the own engine, or projects of several workspaces below it) is
    // decided by the host, which is the engine of the chat's window, when it is one of them; else (5.3, restriction by role only, access the
    // union) by the first of them that is not the own engine, else the first listed. The call is never refused and never asked which one.
    if !config.cwd.is_empty() {
        if let Some(index) = of_folder(workspaces, &config.cwd) {
            return Route::One(index);
        }
        let undecided = undecided(workspaces, &config.cwd);
        let candidates = undecided.iter().map(|i| (workspaces[*i].name.as_str(), workspaces[*i].own));
        if let Some(host) = agent_engine_index(&config.host, candidates) {
            return Route::One(undecided[host]);
        }
        if let Some(index) = undecided.iter().copied().find(|i| !workspaces[*i].own).or_else(|| undecided.first().copied()) {
            return Route::One(index);
        }
        if let Some(own) = workspaces.iter().position(|w| w.own) {
            return Route::One(own);
        }
    }
    match agent_engine_index(&config.host, workspaces.iter().map(|w| (w.name.as_str(), w.own))) {
        Some(index) => Route::One(index),
        None => Route::Refused(format!(
            "This agent's engine `{}` is not in the routes file, so the call has no engine to go to.",
            config.host
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::route::{Handles, Project, Route, Workspace};
    use serde_json::json;

    fn workspace(name: &str, key: &str) -> Workspace {
        Workspace { name: name.into(), projects: vec![Project { key: key.into(), path: format!("/{name}") }], own: false, windows: vec![] }
    }

    fn config(host: &str, java: Option<&str>) -> AgentConfig {
        AgentConfig {
            session: "agent-session".into(),
            host: host.into(),
            chat_session: "chat-1".into(),
            window: "win-1".into(),
            cwd: "/w/one".into(),
            java_workspace: java.map(str::to_string),
        }
    }

    fn two() -> Vec<Workspace> {
        vec![workspace("one", "key-one"), workspace("two", "key-two")]
    }

    #[test]
    fn agent_from_env_refuses_a_missing_session_or_host() {
        let without = |gone: &'static str| {
            AgentConfig::from_lookup(move |name| if name == gone { None } else { Some("x".to_string()) })
        };
        let no_session = without("JAWATA_DOOR_SESSION").unwrap_err();
        assert!(no_session.contains("JAWATA_DOOR_SESSION"), "{no_session}");
        let no_host = without("JAWATA_DOOR_HOST").unwrap_err();
        assert!(no_host.contains("JAWATA_DOOR_HOST"), "{no_host}");
    }

    #[test]
    fn agent_an_empty_java_workspace_is_none() {
        let read = AgentConfig::from_lookup(|name| match name {
            "JAWATA_DOOR_JAVA_WORKSPACE" => Some(String::new()),
            _ => Some("x".to_string()),
        })
        .unwrap();
        assert_eq!(read.java_workspace, None);
    }

    #[test]
    fn agent_meta_leaves_out_an_empty_value() {
        let mut bare = config("one", None);
        bare.window = String::new();
        let meta = bare.meta();
        assert_eq!(meta, json!({"jawata/root": "chat-1", "jawata/cwd": "/w/one"}));
    }

    #[test]
    fn agent_route_java_answers_by_the_name_a_call_carries_first() {
        let by_key = route_java(&config("one", Some("one")), &two(), &json!({"projectKey": "key-two"}), &Handles::default());
        assert_eq!(by_key, Route::One(1));
    }

    #[test]
    fn agent_route_java_goes_to_the_java_workspace_when_nothing_names_one() {
        let routed = route_java(&config("two", Some("one")), &two(), &json!({}), &Handles::default());
        assert_eq!(routed, Route::One(0));
    }

    #[test]
    fn agent_route_java_goes_to_the_host_when_there_is_no_java_workspace() {
        let routed = route_java(&config("two", None), &two(), &json!({}), &Handles::default());
        assert_eq!(routed, Route::One(1));
    }

    /// 28hb-304, the architect's residual (ledger row 28hb-309): a chat with no Java workspace named, hosted by an engine whose
    /// projects its folder shares nothing with, was answered a Java call that names nothing from that host's projects.
    fn chat_in(cwd: &str, host: &str) -> AgentConfig {
        AgentConfig { cwd: cwd.into(), ..config(host, None) }
    }

    fn two_and_the_own_engine() -> Vec<Workspace> {
        let mut all = two();
        all.push(Workspace { name: "the-own-engine".into(), projects: vec![], own: true, windows: vec![] });
        all
    }

    #[test]
    fn agent_route_java_with_no_java_workspace_goes_to_the_workspace_that_holds_the_chats_folder() {
        let routed = route_java(&chat_in("/one/src", "two"), &two_and_the_own_engine(), &json!({}), &Handles::default());
        assert_eq!(routed, Route::One(0), "the host's projects answered a chat whose folder lies in another workspace");
    }

    #[test]
    fn agent_route_java_with_no_java_workspace_and_a_folder_no_workspace_holds_goes_to_the_own_engine() {
        let routed = route_java(&chat_in("/q/website", "two"), &two_and_the_own_engine(), &json!({}), &Handles::default());
        assert_eq!(routed, Route::One(2), "the host's projects answered a chat whose folder holds no Java");
    }

    /// 28hb-304 section 7c: a hire of a chat in his window. The engine gives it no Java workspace when the Java is the host's own (`DoorSource`),
    /// and its folder /w/plans is a folder of the window and no Java project; the studio filed the window's list in workspace one's folder. Its
    /// Java call that names nothing goes to one; it went to the own engine, which holds no project, and was answered PROJECT_NOT_LOADED.
    #[test]
    fn agent_route_java_with_no_java_workspace_and_a_folder_of_a_window_with_java_goes_to_the_windows_workspace() {
        let mut all = two_and_the_own_engine();
        all[0].windows = vec!["/one".into(), "/w/plans".into()];
        all[2].windows = vec!["/q/website".into()];
        // hosted by two, so that the window decides and not the host
        let routed = route_java(&chat_in("/w/plans", "two"), &all, &json!({}), &Handles::default());
        assert_eq!(routed, Route::One(0), "a folder of a window with Java went to the own engine, which holds no project");
        // control: a folder of a window without Java still goes to the own engine
        assert_eq!(route_java(&chat_in("/q/website", "two"), &all, &json!({}), &Handles::default()), Route::One(2));
    }

    /// Audit F1: a folder in the list of a window of workspace one and in the list of a window without Java. The host is the engine of the
    /// chat's window, so it decides: a hire of the window with Java gets one's Java, a hire of the window without Java gets the own engine,
    /// and a host that is neither gets the first of the engines sharing the folder that is not the own engine.
    #[test]
    fn agent_route_java_a_folder_of_two_engines_windows_goes_to_the_host_when_it_is_one_of_them() {
        let mut all = two_and_the_own_engine();
        all[0].windows = vec!["/one".into(), "/w/plans".into()];
        all[2].windows = vec!["/w/plans".into()];
        assert_eq!(route_java(&chat_in("/w/plans", "one"), &all, &json!({}), &Handles::default()), Route::One(0));
        assert_eq!(route_java(&chat_in("/w/plans", "the-own-engine"), &all, &json!({}), &Handles::default()), Route::One(2));
        let asked = route_java(&chat_in("/w/plans", "two"), &all, &json!({}), &Handles::default());
        assert_eq!(asked, Route::One(0), "{asked:?}");
    }

    /// Audit F2: a folder above the projects of two workspaces went to the own engine, which holds no project (PROJECT_NOT_LOADED); the host
    /// decides when it is one of the two, else the first listed of them answers, and the call is never asked which one.
    #[test]
    fn agent_route_java_a_folder_above_two_workspaces_goes_to_the_host_or_the_first_listed() {
        let all = two_and_the_own_engine();
        assert_eq!(route_java(&chat_in("/", "two"), &all, &json!({}), &Handles::default()), Route::One(1));
        let asked = route_java(&chat_in("/", "the-own-engine"), &all, &json!({}), &Handles::default());
        assert_eq!(asked, Route::One(0), "{asked:?}");
    }

    #[test]
    fn agent_route_java_with_no_own_engine_listed_or_no_folder_goes_to_the_host_as_before() {
        assert_eq!(route_java(&chat_in("/q/website", "two"), &two(), &json!({}), &Handles::default()), Route::One(1));
        assert_eq!(route_java(&chat_in("", "two"), &two_and_the_own_engine(), &json!({}), &Handles::default()), Route::One(1));
    }

    #[test]
    fn agent_route_java_refuses_a_host_that_is_not_in_the_routes() {
        let routed = route_java(&config("gone", None), &two(), &json!({}), &Handles::default());
        assert!(matches!(routed, Route::Refused(ref why) if why.contains("gone")), "{routed:?}");
    }

    /// 28hb-304 step 7d.4b (a): a host the routes file does not list, named `windows-without-java`, goes to the workspace marked own, in a
    /// folder no workspace holds and with no folder at all.
    #[test]
    fn agent_route_java_unlisted_own_engine_host_goes_to_the_marked_entry() {
        let own_host = |cwd: &str| AgentConfig { cwd: cwd.into(), ..config("windows-without-java", None) };
        assert_eq!(route_java(&own_host("/q/website"), &two_and_the_own_engine(), &json!({}), &Handles::default()), Route::One(2));
        let routed = route_java(&own_host(""), &two_and_the_own_engine(), &json!({}), &Handles::default());
        assert_eq!(routed, Route::One(2), "{routed:?}");
    }

    /// Control: the unlisted `windows-without-java` host with no workspace marked own is refused, as before.
    #[test]
    fn agent_route_java_own_engine_host_with_no_own_entry_is_refused() {
        let routed = route_java(&AgentConfig { cwd: String::new(), ..config("windows-without-java", None) }, &two(), &json!({}), &Handles::default());
        assert!(matches!(routed, Route::Refused(ref why) if why.contains("windows-without-java")), "{routed:?}");
    }
}
