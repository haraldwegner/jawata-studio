//! Agent mode of the forwarder: the one session an agent runs in, the engine it is hosted by, and the Java routing of its calls.

use serde_json::Value;

use crate::route::{by_name, Handles, Route, Workspace};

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

/// Where a Java call goes in agent mode: the workspace a call names by itself, else the java workspace, else the host.
pub fn route_java(config: &AgentConfig, workspaces: &[Workspace], arguments: &Value, handles: &Handles) -> Route {
    if let Some(named) = by_name(workspaces, arguments, None, handles) {
        return named;
    }
    if let Some(index) = config.java_workspace.as_deref().and_then(|name| workspaces.iter().position(|w| w.name == name)) {
        return Route::One(index);
    }
    match workspaces.iter().position(|w| w.name == config.host) {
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
        Workspace { name: name.into(), projects: vec![Project { key: key.into(), path: format!("/{name}") }], own: false }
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

    #[test]
    fn agent_route_java_refuses_a_host_that_is_not_in_the_routes() {
        let routed = route_java(&config("gone", None), &two(), &json!({}), &Handles::default());
        assert!(matches!(routed, Route::Refused(ref why) if why.contains("gone")), "{routed:?}");
    }
}
