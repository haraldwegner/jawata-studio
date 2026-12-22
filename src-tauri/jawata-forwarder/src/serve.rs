//! The forwarder as a server: one tool list for all workspaces, and each call passed to the engine the routing rules name. It never
//! ends because an engine failed; it says which workspace did not answer and goes on.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::agent::{route_java, AgentConfig};
use crate::route::{is_java_project_action, of_folder, route, Handles, Project, Route, Workspace};

/// Clients cut server instructions here (Claude Code, measured on tool explanations).
const INSTRUCTIONS_LIMIT: usize = 4_096;
/// The id of the question about the client's folders; its answer is not passed anywhere.
const ROOTS_QUESTION: &str = "jawata-roots";
/// An engine that was updated lists other tools without the routes changing; this is how often that is looked for.
const LIST_RECHECK: Duration = Duration::from_secs(60);
/// How long a question the forwarder asks for itself may take. A person's call has no limit of ours.
const OWN_QUESTION: Duration = Duration::from_secs(5);
/// The pause before an engine that gave no tool list is asked for it again.
const LIST_RETRY_PAUSE: Duration = Duration::from_millis(250);
const ADDED_KEY: &str = "The key of a project of the workspace this call is for; needed only when no file path in the call and not the session's folder says which.";

/// One running engine, as the routes file names it.
struct Engine {
    name: String,
    url: String,
    token: String,
    /// Whether the routes file marks it as the studio's own engine for windows without Java (`"own": true`).
    own: bool,
    /// The folder the studio keeps the lists of the open windows it gave this engine in (`"windows"` of its routes entry).
    windows: Option<String>,
    /// `None` until opened; then the session id the engine gave, if it gave one.
    session: Mutex<Option<Option<String>>>,
}

#[derive(Default)]
struct Known {
    /// The routes file's text the engines were read from.
    routes: String,
    engines: Vec<Arc<Engine>>,
    /// By workspace name; kept when an engine stops answering, so its calls still go to it and it can be named.
    projects: HashMap<String, Vec<Project>>,
    tools: Vec<Value>,
    /// The tools that declare `projectKey` themselves; from any other it is taken out before the call is passed on.
    declare_key: HashSet<String>,
    /// The first reachable engine's own guidance, without its sentence about being one of several servers.
    guidance: String,
    /// The tools an engine marks `_meta["jawata/code"] == "java"`; in agent mode only these are routed by the engines' projects.
    java: HashSet<String>,
}

/// The folders the open editor windows hold, read from the studio's lists (one `<window>.txt` per window, one folder a line) each time
/// a call is routed, so a window that opened a moment ago is known and one that closed is not. A list that cannot be read holds nothing.
fn window_folders(dir: &str) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.path().extension().and_then(|e| e.to_str()) == Some("txt"))
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .flat_map(|text| text.lines().map(|line| line.trim().to_string()).filter(|line| !line.is_empty()).collect::<Vec<_>>())
        .collect()
}

/// One agent session's forwarder.
pub struct Forwarder {
    routes_file: PathBuf,
    /// The session's folder as the client's environment names it.
    session_folder: Option<String>,
    /// The folder the program was started in, which decides only when nothing names the session's folder.
    started_in: Option<String>,
    client_has_roots: AtomicBool,
    roots: Mutex<Vec<String>>,
    outgoing: Mutex<Vec<Value>>,
    /// The tool list the client was last given, with the routes it was read under and when.
    served: Mutex<Option<(Vec<Value>, String, Instant)>>,
    http: reqwest::blocking::Client,
    known: Mutex<Known>,
    handles: Mutex<Handles>,
    in_flight: Mutex<HashMap<String, Arc<Engine>>>,
    /// Agent mode's configuration; `None` in person mode.
    agent: Option<AgentConfig>,
}

fn answer(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn told(text: String) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": true})
}

impl Forwarder {
    pub fn new(routes_file: PathBuf, session_folder: Option<String>) -> Self {
        let http = reqwest::blocking::Client::builder()
            .timeout(None::<Duration>)
            .connect_timeout(Duration::from_secs(3))
            // a connection kept from before an engine restarted would be written to and never answered
            .pool_max_idle_per_host(0)
            .build()
            .unwrap_or_default();
        Forwarder {
            routes_file,
            session_folder,
            started_in: None,
            client_has_roots: AtomicBool::new(false),
            roots: Mutex::new(Vec::new()),
            outgoing: Mutex::new(Vec::new()),
            served: Mutex::new(None),
            http,
            known: Mutex::new(Known::default()),
            handles: Mutex::new(Handles::default()),
            in_flight: Mutex::new(HashMap::new()),
            agent: None,
        }
    }

    /// The folder the client started this program in: decides only when nothing names the session's folder.
    pub fn started_in(mut self, folder: Option<String>) -> Self {
        self.started_in = folder;
        self
    }

    /// Agent mode: this forwarder is one agent's session, hosted by the engine the configuration names.
    pub fn agent(mut self, config: AgentConfig) -> Self {
        self.agent = Some(config);
        self
    }

    /// What the forwarder sends the client of its own accord, since the last time this was asked.
    pub fn take_outgoing(&self) -> Vec<Value> {
        std::mem::take(&mut *self.outgoing.lock().unwrap())
    }

    /// Tells the client when the tool list it was given is no longer the engines' list.
    pub fn check_list(&self) {
        let Some((served, routes, at)) = self.served.lock().unwrap().clone() else { return };
        self.engines();
        let now = self.known.lock().unwrap().routes.clone();
        if !served.is_empty() && routes == now && at.elapsed() < LIST_RECHECK {
            return;
        }
        let Some(listed) = self.engine_tools().ok() else { return };
        if listed != served {
            self.outgoing.lock().unwrap().push(json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}));
        }
        *self.served.lock().unwrap() = Some((listed, now, Instant::now()));
    }

    /// The session's folder: as the environment names it, else the client's first folder a workspace holds, else where this started.
    fn folder(&self, workspaces: &[Workspace]) -> Option<String> {
        self.session_folder
            .clone()
            .or_else(|| self.roots.lock().unwrap().iter().find(|root| of_folder(workspaces, root).is_some()).cloned())
            .or_else(|| self.started_in.clone())
    }

    fn ask_for_roots(&self) {
        if self.client_has_roots.load(Ordering::SeqCst) {
            self.outgoing.lock().unwrap().push(json!({"jsonrpc": "2.0", "id": ROOTS_QUESTION, "method": "roots/list"}));
        }
    }

    /// Answers one message of the client; a notification has no answer.
    pub fn handle(&self, message: &Value) -> Option<Value> {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
        let Some(id) = message.get("id").filter(|id| !id.is_null()) else {
            match method {
                "notifications/cancelled" => self.cancel(&params),
                "notifications/initialized" | "notifications/roots/list_changed" => self.ask_for_roots(),
                _ => {}
            }
            return None;
        };
        // an answer of the client to a question of ours
        if method.is_empty() {
            if id.as_str() == Some(ROOTS_QUESTION) {
                let folders = message["result"]["roots"].as_array().into_iter().flatten();
                *self.roots.lock().unwrap() = folders.filter_map(|root| folder_of_uri(root["uri"].as_str()?)).collect();
            }
            return None;
        }
        Some(match method {
            "initialize" => answer(id, self.hello(&params)),
            "ping" => answer(id, json!({})),
            "tools/list" => {
                let tools = self.tools();
                let routes = self.known.lock().unwrap().routes.clone();
                // an empty list is served when there is none, so that the client is told when one appears
                let served_list = tools.as_ref().cloned().unwrap_or_default();
                *self.served.lock().unwrap() = Some((served_list, routes, Instant::now()));
                match tools {
                    Ok(tools) => answer(id, json!({ "tools": tools })),
                    Err(reason) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": reason}}),
                }
            }
            "tools/call" => answer(id, self.call(id, &params)),
            _ => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("jawata has no method {method}")}}),
        })
    }

    /// The engines the routes file names now; read again only when the file changed.
    fn engines(&self) -> Vec<Arc<Engine>> {
        let text = std::fs::read_to_string(&self.routes_file).unwrap_or_default();
        let mut known = self.known.lock().unwrap();
        if known.routes != text {
            let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            known.engines = parsed["workspaces"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|w| {
                    let engine = Engine {
                        name: w["name"].as_str()?.to_string(),
                        url: w["url"].as_str()?.to_string(),
                        token: w["token"].as_str().unwrap_or("").to_string(),
                        own: w["own"].as_bool().unwrap_or(false),
                        windows: w["windows"].as_str().map(str::to_string),
                        session: Mutex::new(None),
                    };
                    Some(Arc::new(engine))
                })
                .collect();
            known.projects.clear();
            known.routes = text;
        }
        known.engines.clone()
    }

    fn post(&self, engine: &Engine, session: Option<&str>, message: &Value, limit: Option<Duration>) -> Result<reqwest::blocking::Response, String> {
        // agent mode: every request is the agent's own session, sent in the header and in the engine's url as `session=`
        let agent = self.agent.as_ref().map(|config| config.session.as_str());
        let session = agent.or(session);
        let target = match agent {
            Some(id) => {
                let mut url = reqwest::Url::parse(&engine.url).map_err(|e| e.to_string())?;
                url.query_pairs_mut().append_pair("session", id);
                url.to_string()
            }
            None => engine.url.clone(),
        };
        let mut request = self
            .http
            .post(target)
            .header("Authorization", format!("Bearer {}", engine.token))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .body(message.to_string());
        if let Some(session) = session {
            request = request.header("Mcp-Session-Id", session);
        }
        if let Some(limit) = limit {
            request = request.timeout(limit);
        }
        request.send().map_err(|e| e.to_string())
    }

    /// The engine's session, opening it first when there is none, with what the engine said of itself when it was just opened.
    fn open(&self, engine: &Engine) -> Result<(Option<String>, Option<String>), String> {
        let mut session = engine.session.lock().unwrap();
        if let Some(open) = session.as_ref() {
            return Ok((open.clone(), None));
        }
        // agent mode: the engine is not opened; the agent's own session stands for it, and no guidance is read
        if let Some(config) = &self.agent {
            *session = Some(Some(config.session.clone()));
            return Ok((Some(config.session.clone()), None));
        }
        let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params":
            {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "jawata-forwarder", "version": env!("CARGO_PKG_VERSION")}}});
        let response = self.post(engine, None, &hello, Some(OWN_QUESTION))?;
        if !response.status().is_success() {
            return Err(format!("it answered {}", response.status()));
        }
        let given = response.headers().get("Mcp-Session-Id").and_then(|v| v.to_str().ok()).map(str::to_string);
        let body: Value = response.json().map_err(|e| e.to_string())?;
        *session = Some(given.clone());
        Ok((given, body["result"]["instructions"].as_str().map(str::to_string)))
    }

    /// One request to one engine, answering its whole JSON-RPC reply. An engine that no longer knows the session is opened again once.
    fn ask(&self, engine: &Engine, method: &str, params: Value, limit: Option<Duration>) -> Result<Value, String> {
        // agent mode: the agent's `_meta` is merged into the request's own, keeping the keys the client sent
        let mut params = params;
        if let Some(config) = &self.agent {
            if !params.is_object() {
                params = json!({});
            }
            let meta = params.as_object_mut().unwrap().entry("_meta").or_insert_with(|| json!({}));
            if let (Some(meta), Value::Object(ours)) = (meta.as_object_mut(), config.meta()) {
                meta.extend(ours);
            }
        }
        let message = json!({"jsonrpc": "2.0", "id": 2, "method": method, "params": params});
        let mut again = true;
        loop {
            let (session, guidance) = self.open(engine)?;
            if let Some(guidance) = guidance {
                let own = guidance.split("THIS SERVER'S WORKSPACE").next().unwrap_or("").trim().to_string();
                self.known.lock().unwrap().guidance = own;
            }
            let forget = || *engine.session.lock().unwrap() = None;
            let response = self.post(engine, session.as_deref(), &message, limit).inspect_err(|_| forget())?;
            let status = response.status();
            if status.as_u16() == 404 && again {
                forget();
                again = false;
                continue;
            }
            if !status.is_success() {
                return Err(format!("it answered {status}"));
            }
            return response.json().map_err(|e| e.to_string());
        }
    }

    /// Every running workspace with the projects its engine reports; an engine is asked once, and again only after the routes changed.
    fn workspaces(&self, engines: &[Arc<Engine>]) -> Vec<Workspace> {
        engines
            .iter()
            .map(|engine| {
                let held = self.known.lock().unwrap().projects.get(&engine.name).cloned();
                let projects = held.unwrap_or_else(|| {
                    let asked = self.ask(engine, "tools/call", json!({"name": "project", "arguments": {"action": "list"}}), Some(OWN_QUESTION));
                    let Some(projects) = asked.ok().and_then(|reply| projects_of(&reply)) else {
                        return Vec::new();
                    };
                    self.known.lock().unwrap().projects.insert(engine.name.clone(), projects.clone());
                    projects
                });
                let windows = engine.windows.as_deref().map(window_folders).unwrap_or_default();
                Workspace { name: engine.name.clone(), projects, own: engine.own, windows }
            })
            .collect()
    }

    /// The one tool list: the first engine's that answers, else the last one held, else (person mode) the one kept on disk. When none
    /// of these is there, the reason: why each engine asked did not answer, or that no engine is named to ask.
    fn tools(&self) -> Result<Vec<Value>, String> {
        let reasons = match self.engine_tools() {
            Ok(tools) => return Ok(tools),
            Err(reasons) => reasons,
        };
        let held = self.known.lock().unwrap().tools.clone();
        if !held.is_empty() {
            return Ok(held);
        }
        if let Some(config) = &self.agent {
            // agent mode keeps no list on disk: its list is narrowed per session and must not reach person mode's fallback
            if reasons.is_empty() {
                return Err(format!(
                    "This agent's engine `{}` is not in the routes file, so there is no tool list to give.",
                    config.host
                ));
            }
            return Err(reasons.join(" "));
        }
        let kept: Option<Vec<Value>> =
            std::fs::read_to_string(self.kept_list()).ok().and_then(|text| serde_json::from_str(&text).ok());
        if let Some(listed) = kept.filter(|listed| !listed.is_empty()) {
            return Ok(self.hold(&listed));
        }
        if reasons.is_empty() {
            return Err("No jawata workspace is running. Start one in the jawata studio, then call again.".to_string());
        }
        Err(reasons.join(" "))
    }

    fn kept_list(&self) -> PathBuf {
        self.routes_file.with_file_name("forwarder-tools.json")
    }

    /// The list of the first engine that answers, kept on disk too. An engine that gives no list is asked once more after a pause; when
    /// none answers, one sentence per engine asked, saying why it did not.
    fn engine_tools(&self) -> Result<Vec<Value>, Vec<String>> {
        // agent mode asks its host engine only
        let engines: Vec<Arc<Engine>> = match &self.agent {
            Some(config) => {
                let all = self.engines();
                let index = crate::agent::agent_engine_index(&config.host, all.iter().map(|e| (e.name.as_str(), e.own)));
                index.map(|i| vec![all[i].clone()]).unwrap_or_default()
            }
            None => self.engines(),
        };
        let mut reasons = Vec::new();
        for engine in engines {
            let mut asked = self.list_of(&engine);
            if asked.is_err() {
                std::thread::sleep(LIST_RETRY_PAUSE);
                asked = self.list_of(&engine);
            }
            match asked {
                Ok(listed) => {
                    if self.agent.is_none() {
                        // written beside and renamed over: several sessions keep the same file
                        let next = self.kept_list().with_extension(format!("{}.next", std::process::id()));
                        if std::fs::write(&next, Value::from(listed.clone()).to_string()).is_ok() {
                            let _ = std::fs::rename(&next, self.kept_list());
                        }
                    }
                    return Ok(self.hold(&listed));
                }
                Err(why) => {
                    reasons.push(format!("The engine of workspace `{}` did not answer the tool list ({why}).", engine.name))
                }
            }
        }
        Err(reasons)
    }

    /// One `tools/list` ask of an engine: its list, or why it gave none (the failure, or the error the engine answered with).
    fn list_of(&self, engine: &Engine) -> Result<Vec<Value>, String> {
        let reply = self.ask(engine, "tools/list", json!({}), Some(OWN_QUESTION))?;
        if let Some(message) = reply["error"]["message"].as_str() {
            return Err(message.to_string());
        }
        reply["result"]["tools"].as_array().cloned().ok_or_else(|| "it answered no tool list".to_string())
    }

    /// Takes an engine's list as the client is given it: each tool able to name a project.
    fn hold(&self, listed: &[Value]) -> Vec<Value> {
        let mut declare_key = HashSet::new();
        let mut java = HashSet::new();
        let tools: Vec<Value> = listed
            .iter()
            .map(|tool| {
                let mut tool = tool.clone();
                if tool["_meta"]["jawata/code"] == "java" {
                    java.insert(tool["name"].as_str().unwrap_or("").to_string());
                }
                if tool["inputSchema"]["properties"]["projectKey"].is_object() {
                    declare_key.insert(tool["name"].as_str().unwrap_or("").to_string());
                } else {
                    tool["inputSchema"]["properties"]["projectKey"] = json!({"type": "string", "description": ADDED_KEY});
                }
                tool
            })
            .collect();
        let mut known = self.known.lock().unwrap();
        (known.tools, known.declare_key, known.java) = (tools.clone(), declare_key, java);
        tools
    }

    fn hello(&self, params: &Value) -> Value {
        self.client_has_roots.store(params["capabilities"]["roots"].is_object(), Ordering::SeqCst);
        // agent mode asks no engine and gives no instructions
        if self.agent.is_some() {
            return json!({
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": {"tools": {"listChanged": true}},
                "serverInfo": {"name": "jawata", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "",
            });
        }
        let engines = self.engines();
        let workspaces = self.workspaces(&engines);
        let mut listing = String::from(
            "ONE SERVER FOR ALL WORKSPACES: a call goes to the workspace its file path or projectKey names, otherwise to the one of the folder this session runs in. Workspaces:",
        );
        for workspace in &workspaces {
            let keys: Vec<&str> = workspace.projects.iter().map(|p| p.key.as_str()).collect();
            let shown = keys.iter().take(8).copied().collect::<Vec<_>>().join(", ");
            let more = if keys.len() > 8 { format!(" and {} more", keys.len() - 8) } else { String::new() };
            listing.push_str(&format!("\n- {}: {shown}{more}", workspace.name));
        }
        if workspaces.is_empty() {
            listing.push_str("\n(none is running; start one in the jawata studio)");
        }
        let room = INSTRUCTIONS_LIMIT.saturating_sub(listing.chars().count() + 2);
        let guidance: String = self.known.lock().unwrap().guidance.chars().take(room).collect();
        let instructions: String = format!("{guidance}\n\n{listing}").trim().chars().take(INSTRUCTIONS_LIMIT).collect();
        json!({
            "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {"listChanged": true}},
            "serverInfo": {"name": "jawata", "version": env!("CARGO_PKG_VERSION")},
            "instructions": instructions,
        })
    }

    fn call(&self, id: &Value, params: &Value) -> Value {
        let tool = params["name"].as_str().unwrap_or("").to_string();
        let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
        let engines = self.engines();
        if self.known.lock().unwrap().tools.is_empty() {
            // the answer is not needed here: a call goes on whether or not a list was given, and the reason is for the client's list only
            let _ = self.tools();
        }
        let mut passed = params.clone();
        if !self.known.lock().unwrap().declare_key.contains(&tool) {
            if let Some(arguments) = passed.get_mut("arguments").and_then(Value::as_object_mut) {
                arguments.remove("projectKey");
            }
        }
        let chosen = match &self.agent {
            // agent mode: a tool the engine does not mark as Java goes to the host at once, asking no engine for its projects
            Some(config) if !self.known.lock().unwrap().java.contains(&tool) && !is_java_project_action(&tool, &arguments) => {
                match crate::agent::agent_engine_index(&config.host, engines.iter().map(|e| (e.name.as_str(), e.own))) {
                    Some(index) => Route::One(index),
                    None => Route::Refused(format!(
                        "This agent's engine `{}` is not in the routes file; the call was not passed on.",
                        config.host
                    )),
                }
            }
            Some(config) => {
                let workspaces = self.workspaces(&engines);
                route_java(config, &workspaces, &arguments, &self.handles.lock().unwrap())
            }
            None => {
                let workspaces = self.workspaces(&engines);
                let folder = self.folder(&workspaces);
                let java = self.known.lock().unwrap().java.contains(&tool);
                route(&workspaces, &tool, &arguments, folder.as_deref(), &self.handles.lock().unwrap(), java)
            }
        };
        match chosen {
            Route::Refused(why) => told(why),
            Route::One(index) => self.pass(id, &engines[index], passed).unwrap_or_else(|why| {
                told(format!(
                    "The engine of workspace `{}` did not answer ({why}). Start it in the jawata studio, then call again.",
                    engines[index].name
                ))
            }),
            Route::All => {
                let mut content = Vec::new();
                for engine in &engines {
                    content.push(json!({"type": "text", "text": format!("Workspace {}:", engine.name)}));
                    match self.pass(id, engine, passed.clone()) {
                        Ok(result) => content.extend(result["content"].as_array().into_iter().flatten().cloned()),
                        Err(why) => content.push(json!({"type": "text", "text": format!("did not answer ({why})")})),
                    }
                }
                json!({ "content": content })
            }
        }
    }

    /// The call as the engine answers it: its result, or its JSON-RPC error told as a failed call. Handles in the answer are remembered.
    fn pass(&self, id: &Value, engine: &Arc<Engine>, params: Value) -> Result<Value, String> {
        let tool = params["name"].as_str().unwrap_or("").to_string();
        // after these the engine holds other projects than it reported
        let changes_projects = tool == "load_project" || (tool == "project" && params["arguments"]["action"].as_str() != Some("list"));
        let request = id.to_string();
        self.in_flight.lock().unwrap().insert(request.clone(), Arc::clone(engine));
        let reply = self.ask(engine, "tools/call", params, None);
        self.in_flight.lock().unwrap().remove(&request);
        let reply = reply?;
        if changes_projects {
            self.known.lock().unwrap().projects.remove(&engine.name);
        }
        if let Some(error) = reply.get("error") {
            return Ok(told(error["message"].as_str().map(str::to_string).unwrap_or_else(|| error.to_string())));
        }
        let result = reply["result"].clone();
        for text in result["content"].as_array().into_iter().flatten().filter_map(|c| c["text"].as_str()) {
            if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                self.handles.lock().unwrap().record(&parsed, &engine.name);
            }
        }
        Ok(result)
    }

    /// The engines are asked under the request id 2, so a cancel carries that id to the engine holding the client's request.
    fn cancel(&self, params: &Value) {
        let Some(engine) = self.in_flight.lock().unwrap().get(&params["requestId"].to_string()).cloned() else { return };
        let session = engine.session.lock().unwrap().clone().flatten();
        let message = json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 2}});
        let _ = self.post(&engine, session.as_deref(), &message, Some(OWN_QUESTION));
    }
}

/// The folder a `file://` address names, or none for any other address.
fn folder_of_uri(uri: &str) -> Option<String> {
    let path = uri.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.as_bytes();
    while let Some((&byte, after)) = rest.split_first() {
        let escaped = (byte == b'%' && after.len() >= 2)
            .then(|| std::str::from_utf8(&after[..2]).ok().and_then(|hex| u8::from_str_radix(hex, 16).ok()))
            .flatten();
        match escaped {
            Some(decoded) => {
                bytes.push(decoded);
                rest = &after[2..];
            }
            None => {
                bytes.push(byte);
                rest = after;
            }
        }
    }
    let folder = String::from_utf8(bytes).ok()?;
    // `file:///C:/x` names `C:/x`
    let drive = folder.len() > 2 && folder.as_bytes()[0] == b'/' && folder.as_bytes()[2] == b':';
    Some(if drive { folder[1..].to_string() } else { folder })
}

fn projects_of(reply: &Value) -> Option<Vec<Project>> {
    let text = reply["result"]["content"][0]["text"].as_str()?;
    let body: Value = serde_json::from_str(text).ok()?;
    let projects = body["data"]["projects"].as_array()?;
    Some(
        projects
            .iter()
            .filter_map(|p| Some(Project { key: p["projectKey"].as_str()?.to_string(), path: p["projectPath"].as_str()?.to_string() }))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// A stand-in engine: it lists two tools, reports one project, and answers each call with its own name, the arguments it got and the
    /// session id sent with it.
    /// One request a stand-in got: its method and tool, the session id of its header, the path and query it was sent to, and its `_meta`.
    #[derive(Clone)]
    struct Detail {
        method: String,
        tool: String,
        session: String,
        url: String,
        meta: Value,
    }

    /// How a stand-in answers `tools/list`.
    #[derive(Clone, Copy)]
    enum ListMode {
        /// its list, as usual
        Lists,
        /// HTTP status 500 every time
        Status500,
        /// HTTP status 500 the first time, its list after that
        Status500Once,
        /// the JSON-RPC error with this message, and no result
        Error(&'static str),
        /// its list is exactly these tools, each with its `_meta` code (`""` for none)
        Named(&'static [(&'static str, &'static str)]),
    }

    struct Engine {
        name: &'static str,
        url: String,
        server: Option<Arc<tiny_http::Server>>,
        listening: Option<std::thread::JoinHandle<()>>,
        seen: Arc<Mutex<Vec<String>>>,
        detail: Arc<Mutex<Vec<Detail>>>,
    }

    impl Engine {
        fn start(name: &'static str, key: &'static str, path: String) -> Engine {
            Engine::start_marked(name, key, path, false)
        }

        /// A stand-in whose list also carries a Java tool, `search_symbols`, marked as Java in its `_meta`.
        fn start_marked(name: &'static str, key: &'static str, path: String, marked: bool) -> Engine {
            Engine::start_with(name, key, path, marked, ListMode::Lists)
        }

        /// A stand-in whose `tools/list` answers exactly these tools, each with its `_meta` code (`""` for none).
        fn start_listing(name: &'static str, key: &'static str, path: String, tools: &'static [(&'static str, &'static str)]) -> Engine {
            Engine::start_with(name, key, path, false, ListMode::Named(tools))
        }

        /// A stand-in whose `tools/list` answers as `list` says.
        fn start_with(name: &'static str, key: &'static str, path: String, marked: bool, list: ListMode) -> Engine {
            let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
            let url = format!("http://{}/mcp", server.server_addr().to_ip().unwrap());
            let seen = Arc::new(Mutex::new(Vec::new()));
            let detail = Arc::new(Mutex::new(Vec::new()));
            let (listening, log, record) = (Arc::clone(&server), Arc::clone(&seen), Arc::clone(&detail));
            let list_asks = Arc::new(Mutex::new(0usize));
            let listening = std::thread::spawn(move || {
                for mut request in listening.incoming_requests() {
                    let session = request
                        .headers()
                        .iter()
                        .find(|h| h.field.equiv("Mcp-Session-Id"))
                        .map(|h| h.value.as_str().to_string())
                        .unwrap_or_default();
                    let url = request.url().to_string();
                    let mut body = String::new();
                    request.as_reader().read_to_string(&mut body).unwrap();
                    let message: Value = serde_json::from_str(&body).unwrap();
                    // the number of this `tools/list` request, counted in arrival order; 0 for any other method
                    let list_ask = if message["method"] == "tools/list" {
                        let mut count = list_asks.lock().unwrap();
                        *count += 1;
                        *count
                    } else {
                        0
                    };
                    let log = Arc::clone(&log);
                    let record = Arc::clone(&record);
                    let key = key.to_string();
                    let path = path.clone();
                    std::thread::spawn(move || {
                        let method = message["method"].as_str().unwrap_or("");
                        let tool = message["params"]["name"].as_str().unwrap_or("");
                        let arguments = &message["params"]["arguments"];
                        log.lock().unwrap().push(format!("{method} {tool} session={session}"));
                        record.lock().unwrap().push(Detail {
                            method: method.to_string(),
                            tool: tool.to_string(),
                            session: session.clone(),
                            url,
                            meta: message["params"]["_meta"].clone(),
                        });
                        if arguments["slow"] == true {
                            std::thread::sleep(Duration::from_millis(600));
                        }
                        let text = |value: Value| json!({"content": [{"type": "text", "text": value.to_string()}]});
                        let result = match (method, tool) {
                            ("initialize", _) => json!({"protocolVersion": "2025-06-18", "capabilities": {}}),
                            ("tools/list", _) => if let ListMode::Named(tools) = list {
                                json!({"tools": tools.iter().map(|(name, code)| {
                                    let mut tool = json!({"name": name, "inputSchema": {"type": "object", "properties": {}}});
                                    if !code.is_empty() {
                                        tool["_meta"] = json!({"jawata/code": code});
                                    }
                                    tool
                                }).collect::<Vec<Value>>()})
                            } else {
                                let mut listed = vec![
                                    json!({"name": "compile_workspace", "inputSchema": {"type": "object", "properties": {"projectKey": {"type": "string"}}}}),
                                    json!({"name": "health_check", "inputSchema": {"type": "object", "properties": {}}}),
                                ];
                                if marked {
                                    listed.push(json!({"name": "search_symbols", "_meta": {"jawata/code": "java"},
                                        "inputSchema": {"type": "object", "properties": {"projectKey": {"type": "string"}}}}));
                                }
                                json!({"tools": listed})
                            }
                            // an engine started with no project (the studio's own engine for windows without Java) lists none
                            ("tools/call", "project") if path.is_empty() => text(json!({"success": true, "data": {"projects": []}})),
                            ("tools/call", "project") => text(json!({"success": true, "data": {"projects": [{"projectKey": key, "projectPath": path}]}})),
                            _ => text(json!({"success": true, "data": {"engine": name, "arguments": arguments, "session": session, "undoChangeId": format!("undo-{name}")}})),
                        };
                        let fault = match (method, list, list_ask) {
                            ("tools/list", ListMode::Status500, _) | ("tools/list", ListMode::Status500Once, 1) => Some(500),
                            _ => None,
                        };
                        let body = match (method, list) {
                            ("tools/list", ListMode::Error(text)) => {
                                json!({"jsonrpc": "2.0", "id": message["id"], "error": {"code": -32000, "message": text}})
                            }
                            _ => json!({"jsonrpc": "2.0", "id": message["id"], "result": result}),
                        };
                        let mut response = tiny_http::Response::from_string(body.to_string());
                        if let Some(code) = fault {
                            response = response.with_status_code(code);
                        }
                        if method == "initialize" {
                            response.add_header(tiny_http::Header::from_bytes("Mcp-Session-Id", format!("session-of-{name}")).unwrap());
                        }
                        let _ = request.respond(response);
                    });
                }
            });
            Engine { name, url, server: Some(server), listening: Some(listening), seen, detail }
        }
    }

    impl Drop for Engine {
        /// Returns only once the stand-in is closed. Told to stop, it stays open for a moment, and a call arriving then is taken and
        /// never answered; a person's call has no time limit, so a test would wait for ever.
        fn drop(&mut self) {
            let Some(server) = self.server.take() else { return };
            let address = server.server_addr().to_ip().unwrap();
            server.unblock();
            if let Some(listening) = self.listening.take() {
                let _ = listening.join();
            }
            drop(server);
            let asked = Instant::now();
            while std::net::TcpStream::connect(address).is_ok() && asked.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    /// The own engine's name in these tests: not the studio's name, because the forwarder finds the own engine by the routes file's marker.
    const OWN: &str = "the-own-engine";

    struct Setup {
        dir: PathBuf,
        engines: Vec<Engine>,
    }

    impl Setup {
        /// Two workspaces, `one` at /w/one and `two` at /w/two.
        fn new(tag: &str) -> Setup {
            let dir = std::env::temp_dir().join(format!("jw-forwarder-{tag}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let engines = vec![Engine::start("one", "key-one", "/w/one".into()), Engine::start("two", "key-two", "/w/two".into())];
            let setup = Setup { dir, engines };
            setup.write_routes();
            setup
        }

        /// As `new`, but each engine's list also carries a Java tool.
        fn marked(tag: &str) -> Setup {
            let dir = std::env::temp_dir().join(format!("jw-forwarder-{tag}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let engines = vec![
                Engine::start_marked("one", "key-one", "/w/one".into(), true),
                Engine::start_marked("two", "key-two", "/w/two".into(), true),
            ];
            let setup = Setup { dir, engines };
            setup.write_routes();
            setup
        }

        /// As `new`, and the studio's own engine for windows without Java, listed last with no project, as the studio's routes file lists it.
        fn with_the_own_engine(tag: &str) -> Setup {
            let dir = std::env::temp_dir().join(format!("jw-forwarder-{tag}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let engines = vec![
                Engine::start("one", "key-one", "/w/one".into()),
                Engine::start("two", "key-two", "/w/two".into()),
                Engine::start(OWN, "key-own", String::new()),
            ];
            // the studio's list of the one open window without Java, as the extension's handoff records it
            std::fs::create_dir_all(dir.join("windows")).unwrap();
            std::fs::write(dir.join("windows").join("window-a.txt"), "/q/website\n").unwrap();
            let setup = Setup { dir, engines };
            setup.write_routes();
            setup
        }

        /// As `with_the_own_engine`, and his window (28hb-304 section 7c): workspace one's folder holds the list of a window whose folders are
        /// the Java project /w/one and /w/plans, which is no Java project. Each engine is a Java-marked stand-in.
        fn with_his_window(tag: &str) -> Setup {
            let dir = std::env::temp_dir().join(format!("jw-forwarder-{tag}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let engines = vec![
                Engine::start_marked("one", "key-one", "/w/one".into(), true),
                Engine::start_marked("two", "key-two", "/w/two".into(), true),
                Engine::start_marked(OWN, "key-own", String::new(), true),
            ];
            std::fs::create_dir_all(dir.join("windows")).unwrap();
            std::fs::write(dir.join("windows").join("window-a.txt"), "/q/website\n").unwrap();
            std::fs::create_dir_all(dir.join("windows-one")).unwrap();
            std::fs::write(dir.join("windows-one").join("jawata-dev.txt"), "/w/one\n/w/plans\n").unwrap();
            let setup = Setup { dir, engines };
            setup.write_routes();
            setup
        }

        /// The routes file as the studio writes it: the own engine's lists in `windows`, a workspace's in `windows-<name>` when that exists.
        fn write_routes(&self) {
            let windows = self.dir.join("windows").display().to_string();
            let workspaces: Vec<Value> = self
                .engines
                .iter()
                .map(|e| {
                    let mut entry = json!({"name": e.name, "url": e.url, "token": "t", "own": e.name == OWN});
                    let own_lists = self.dir.join(format!("windows-{}", e.name));
                    if e.name == OWN {
                        entry["windows"] = json!(windows);
                    } else if own_lists.is_dir() {
                        entry["windows"] = json!(own_lists.display().to_string());
                    }
                    entry
                })
                .collect();
            std::fs::write(self.dir.join("routes.json"), json!({ "workspaces": workspaces }).to_string()).unwrap();
        }

        fn forwarder(&self, folder: Option<&str>) -> Forwarder {
            Forwarder::new(self.dir.join("routes.json"), folder.map(str::to_string))
        }
    }

    impl Drop for Setup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn request(method: &str, params: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params})
    }

    fn call(forwarder: &Forwarder, tool: &str, arguments: Value) -> Value {
        forwarder.handle(&request("tools/call", json!({"name": tool, "arguments": arguments}))).expect("a call is answered")
    }

    /// The `data` of a tool answer.
    fn data(answer: &Value) -> Value {
        let text = answer["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{answer}"));
        serde_json::from_str::<Value>(text).unwrap_or_else(|_| panic!("{text}"))["data"].clone()
    }

    #[test]
    fn one_tool_list_names_the_workspaces_and_lets_every_tool_name_one() {
        let setup = Setup::new("list");
        let forwarder = setup.forwarder(None);
        let hello = forwarder.handle(&request("initialize", json!({"protocolVersion": "2025-06-18"}))).unwrap();
        let instructions = hello["result"]["instructions"].as_str().unwrap();
        for needed in ["one", "key-one", "two", "key-two"] {
            assert!(instructions.contains(needed), "{needed}: {instructions}");
        }
        let listed = forwarder.handle(&request("tools/list", json!({}))).unwrap();
        let tools = listed["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 2, "one list, not one per workspace: {listed}");
        assert!(tools.iter().all(|t| t["inputSchema"]["properties"]["projectKey"].is_object()), "{listed}");
        assert!(forwarder.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).is_none());
    }

    #[test]
    fn each_call_is_answered_by_its_workspace_on_that_engines_own_session() {
        let setup = Setup::new("route");
        let forwarder = setup.forwarder(Some("/w/two/src"));
        let by_folder = data(&call(&forwarder, "compile_workspace", json!({})));
        assert_eq!((by_folder["engine"].as_str(), by_folder["session"].as_str()), (Some("two"), Some("session-of-two")));
        let by_path = data(&call(&forwarder, "compile_workspace", json!({"filePath": "/w/one/A.java"})));
        assert_eq!((by_path["engine"].as_str(), by_path["session"].as_str()), (Some("one"), Some("session-of-one")));
        // the key stays for a tool that declares it and is taken out for one the forwarder added it to
        assert_eq!(data(&call(&forwarder, "compile_workspace", json!({"projectKey": "key-one"})))["arguments"]["projectKey"], "key-one");
        let stripped = data(&call(&forwarder, "health_check", json!({"projectKey": "key-one"})));
        assert_eq!(stripped["engine"], "one");
        assert!(stripped["arguments"].get("projectKey").is_none(), "{stripped}");
    }

    /// 28hb-304, the end-to-end proof of his showstopper: a person's own session of a folder no workspace holds (the Quantefakt website
    /// window) calls the tools that were refused with "Several jawata workspaces are running and nothing ... says which one is meant", over
    /// real HTTP to three stand-in engines, the studio's own engine among them, and every one is answered by that engine.
    #[test]
    fn a_session_of_a_folder_no_workspace_holds_is_served_by_the_own_engine_for_hire_and_files() {
        let setup = Setup::with_the_own_engine("own-engine");
        let forwarder = setup.forwarder(Some("/q/website"));
        for tool in ["hire", "hire_wait", "files", "shell", "git", "plan_board", "publish"] {
            let answered = data(&call(&forwarder, tool, json!({})));
            assert_eq!(answered["engine"], OWN, "{tool}: {answered}");
        }
        // a file of that folder named by the call goes the same way
        let by_path = data(&call(&forwarder, "files", json!({"path": "/q/website/docs/a.md"})));
        assert_eq!(by_path["engine"], OWN, "{by_path}");
    }

    /// 5.3 correction (his ruling 2026-12-19: restriction by role only, access the union): a session of a folder no window holds and no
    /// workspace touches is answered by the own engine from its first call.
    #[test]
    fn a_session_of_a_folder_no_window_holds_is_served_by_the_own_engine_for_every_tool() {
        let setup = Setup::with_the_own_engine("own-engine-stray");
        let stray = setup.forwarder(Some("/q/elsewhere"));
        for tool in ["hire", "files", "experience"] {
            assert_eq!(data(&call(&stray, tool, json!({})))["engine"], OWN, "{tool}");
        }
        assert_eq!(data(&call(&setup.forwarder(Some("/q/website/docs")), "files", json!({})))["engine"], OWN);
    }

    /// 5.3 correction, over real HTTP: a session of a folder no window holds is answered by the own engine for each tool it asks, and no
    /// answer says that no engine serves the folder.
    #[test]
    fn window_engine_a_session_of_a_folder_no_window_holds_is_served_by_the_own_engine_for_every_tool() {
        let setup = Setup::with_the_own_engine("own-engine-every");
        let stray = setup.forwarder(Some("/q/elsewhere"));
        for tool in ["hire", "files", "shell", "experience", "health_check"] {
            let answered = call(&stray, tool, json!({}));
            assert_eq!(data(&answered)["engine"], OWN, "{tool}: {answered}");
            assert!(!answered.to_string().contains("no jawata engine serves it"), "{tool}: {answered}");
        }
    }

    /// 28hb-304 section 7c, the end-to-end proof over real HTTP, his window: a person's session and a hire's session in /w/plans, a folder of
    /// a window with Java that is no Java project, are served by workspace one, whose folder holds the window's list, while two and the own
    /// engine run. The person's calls were refused with "held by no open editor window"; the hire's Java call went to the own engine, which
    /// holds no project (PROJECT_NOT_LOADED). Controls: a window without Java still goes to the own engine.
    #[test]
    fn a_session_in_a_folder_of_his_window_is_served_by_the_windows_workspace_in_person_and_agent_mode() {
        let setup = Setup::with_his_window("his-window");
        let person = setup.forwarder(Some("/w/plans"));
        for tool in ["hire", "files", "shell", "plan_board", "compile_workspace", "search_symbols"] {
            let answered = call(&person, tool, json!({}));
            let engine = answered["result"]["content"][0]["text"].as_str().and_then(|t| serde_json::from_str::<Value>(t).ok()).map(|v| v["data"]["engine"].clone());
            assert_eq!(engine, Some(json!("one")), "person {tool}: {answered}");
        }
        // hosted by two, given no Java workspace, as the engine's door gives a hire whose window's Java is the host's own
        let mut config = agent_config("two", None);
        config.cwd = "/w/plans".into();
        let hire = setup.forwarder(None).agent(config);
        hire.handle(&request("tools/list", json!({}))).unwrap();
        let answered = call(&hire, "search_symbols", json!({"query": "X"}));
        assert_eq!(data(&answered)["engine"], "one", "agent search_symbols: {answered}");
        assert_eq!(data(&call(&setup.forwarder(Some("/q/website")), "hire", json!({})))["engine"], OWN, "control: a window without Java");
    }

    /// The control of the proof: with the own engine listed, a session of a folder a workspace holds is still answered by that workspace.
    #[test]
    fn with_the_own_engine_listed_a_workspace_folder_is_still_served_by_its_workspace() {
        let setup = Setup::with_the_own_engine("own-engine-control");
        let forwarder = setup.forwarder(Some("/w/two/src"));
        for tool in ["hire", "files", "compile_workspace"] {
            assert_eq!(data(&call(&forwarder, tool, json!({})))["engine"], "two", "{tool}");
        }
    }

    #[test]
    fn a_handle_goes_back_and_a_status_question_asks_every_workspace() {
        let setup = Setup::new("handles");
        let forwarder = setup.forwarder(Some("/w/one"));
        call(&forwarder, "compile_workspace", json!({"projectKey": "key-two"}));
        assert_eq!(data(&call(&forwarder, "refactoring", json!({"action": "undo", "undoChangeId": "undo-two"})))["engine"], "two");

        let everywhere = setup.forwarder(None).handle(&request("tools/call", json!({"name": "health_check", "arguments": {}}))).unwrap();
        let texts: String = everywhere["result"]["content"].as_array().unwrap().iter().filter_map(|c| c["text"].as_str()).collect();
        for needed in ["Workspace one", "Workspace two", "\"engine\":\"one\"", "\"engine\":\"two\""] {
            assert!(texts.contains(needed), "{needed}: {texts}");
        }
    }

    /// A new workspace listed first moves every other one down; the handle still goes to the engine that issued it.
    #[test]
    fn a_handle_follows_its_workspace_when_the_list_changes() {
        let mut setup = Setup::new("moved");
        let forwarder = setup.forwarder(Some("/w/one"));
        call(&forwarder, "compile_workspace", json!({"projectKey": "key-two"}));
        setup.engines.insert(0, Engine::start("zero", "key-zero", "/w/zero".into()));
        setup.write_routes();
        assert_eq!(data(&call(&forwarder, "refactoring", json!({"action": "undo", "undoChangeId": "undo-two"})))["engine"], "two");
    }

    /// A project added to a workspace is found: after the agent adds it through the engine, and after the studio rewrites the routes.
    #[test]
    fn a_project_added_later_is_found() {
        let setup = Setup::new("added");
        let forwarder = setup.forwarder(None);
        let asked = || setup.engines[0].seen.lock().unwrap().iter().filter(|line| line.starts_with("tools/call project")).count();
        call(&forwarder, "compile_workspace", json!({"projectKey": "key-one"}));
        assert_eq!(asked(), 1, "the control: one question per engine");
        call(&forwarder, "project", json!({"action": "add", "projectPath": "/w/one/new", "projectKey": "key-one"}));
        call(&forwarder, "compile_workspace", json!({"projectKey": "key-one"}));
        assert_eq!(asked(), 3, "the add itself, and the list asked again");

        let mut routes: Value = serde_json::from_str(&std::fs::read_to_string(setup.dir.join("routes.json")).unwrap()).unwrap();
        routes["workspaces"][0]["projects"] = json!(["/w/one", "/w/one/other"]);
        std::fs::write(setup.dir.join("routes.json"), routes.to_string()).unwrap();
        call(&forwarder, "compile_workspace", json!({"projectKey": "key-one"}));
        assert_eq!(asked(), 4, "changed routes: asked again");
    }

    #[test]
    fn a_start_with_no_engine_answers_with_the_last_list_kept_on_disk() {
        let mut setup = Setup::new("kept");
        setup.forwarder(None).handle(&request("tools/list", json!({}))).unwrap();
        setup.engines.clear();
        let listed = setup.forwarder(None).handle(&request("tools/list", json!({}))).unwrap();
        let tools = listed["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 2, "{listed}");
        assert!(tools.iter().all(|t| t["inputSchema"]["properties"]["projectKey"].is_object()), "{listed}");
    }

    #[test]
    fn the_client_is_told_once_when_the_tool_list_appears() {
        let mut setup = Setup::new("appears");
        let engines: Vec<Engine> = setup.engines.drain(..).collect();
        setup.write_routes();
        let forwarder = setup.forwarder(None);
        let hello = forwarder.handle(&request("initialize", json!({}))).unwrap();
        assert_eq!(hello["result"]["capabilities"]["tools"]["listChanged"], true, "{hello}");
        let listed = forwarder.handle(&request("tools/list", json!({}))).unwrap();
        assert!(listed.get("result").is_none(), "the control: nothing to list yet, and no empty list in silence: {listed}");
        assert!(
            listed["error"]["message"].as_str().unwrap_or_default().contains("No jawata workspace is running"),
            "{listed}"
        );
        forwarder.check_list();
        assert!(forwarder.take_outgoing().is_empty(), "nothing changed yet");

        setup.engines = engines;
        setup.write_routes();
        forwarder.check_list();
        let told: Vec<Value> = forwarder.take_outgoing();
        assert_eq!(told, vec![json!({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"})]);
        forwarder.handle(&request("tools/list", json!({}))).unwrap();
        forwarder.check_list();
        assert!(forwarder.take_outgoing().is_empty(), "told once");
    }

    #[test]
    fn the_clients_folders_are_asked_and_decide_when_nothing_else_names_one() {
        let setup = Setup::new("roots");
        let answered_by = |forwarder: &Forwarder| data(&call(forwarder, "compile_workspace", json!({})))["engine"].clone();
        let greet = |forwarder: &Forwarder| {
            forwarder.handle(&request("initialize", json!({"capabilities": {"roots": {"listChanged": true}}})));
            forwarder.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
            let asked = forwarder.take_outgoing();
            assert_eq!(asked.len(), 1, "{asked:?}");
            assert_eq!(asked[0]["method"], "roots/list");
            let reply = json!({"jsonrpc": "2.0", "id": asked[0]["id"], "result": {"roots": [{"uri": "file:///elsewhere"}, {"uri": "file:///w/two%2Fsrc"}]}});
            assert!(forwarder.handle(&reply).is_none());
        };
        let from_roots = setup.forwarder(None).started_in(Some("/w/one".into()));
        greet(&from_roots);
        assert_eq!(answered_by(&from_roots), "two");
        let named = setup.forwarder(Some("/w/one"));
        greet(&named);
        assert_eq!(answered_by(&named), "one", "the folder the environment names stands");
        let started = setup.forwarder(None).started_in(Some("/w/one".into()));
        assert_eq!(answered_by(&started), "one", "no roots: the folder it was started in");
    }

    /// Audit round 2, R2-2: the person's forwarder tells the route whether the engines mark a tool as Java. A folder in the list of his
    /// window (workspace one) and of a window without Java (the own engine): since 5.3 no call is asked which one is meant, so a Java call
    /// that names nothing, a Java call that names the project and a call not about Java are all answered by the workspace with Java.
    #[test]
    fn a_java_call_in_a_folder_of_a_window_with_java_and_one_without_goes_to_the_workspace_over_http() {
        let setup = Setup::with_his_window("java-flag");
        std::fs::write(setup.dir.join("windows").join("window-plans.txt"), "/w/plans\n").unwrap();
        let person = setup.forwarder(Some("/w/plans"));
        person.handle(&request("tools/list", json!({}))).unwrap();
        let answered = call(&person, "search_symbols", json!({"query": "X"}));
        assert_eq!(data(&answered)["engine"], "one", "a Java call naming nothing, from a folder of a window with Java and of one without, was not answered by the workspace: {answered}");
        assert_eq!(data(&call(&person, "search_symbols", json!({"query": "X", "projectKey": "key-one"})))["engine"], "one");
        assert_eq!(data(&call(&person, "hire", json!({})))["engine"], "one");
    }

    /// Audit F5: a client's folder that is a folder of an open window and no Java project now decides as a project folder does: it is the
    /// session's folder, and the window's workspace answers; a client folder no window and no workspace holds is passed over as before.
    #[test]
    fn a_clients_folder_that_is_a_window_folder_decides_the_workspace() {
        let setup = Setup::with_his_window("roots-window");
        let forwarder = setup.forwarder(None).started_in(Some("/q/website".into()));
        forwarder.handle(&request("initialize", json!({"capabilities": {"roots": {"listChanged": true}}})));
        forwarder.handle(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        let asked = forwarder.take_outgoing();
        let reply = json!({"jsonrpc": "2.0", "id": asked[0]["id"], "result": {"roots": [{"uri": "file:///elsewhere"}, {"uri": "file:///w/plans"}]}});
        assert!(forwarder.handle(&reply).is_none());
        assert_eq!(data(&call(&forwarder, "files", json!({})))["engine"], "one", "the window folder among the client's folders did not decide");
    }

    #[test]
    fn a_call_that_waits_does_not_hold_up_another() {
        let setup = Setup::new("parallel");
        let forwarder = Arc::new(setup.forwarder(Some("/w/one")));
        forwarder.handle(&request("tools/list", json!({}))).unwrap();
        let slow = Arc::clone(&forwarder);
        let waiting = std::thread::spawn(move || call(&slow, "compile_workspace", json!({"slow": true})));
        std::thread::sleep(Duration::from_millis(100));
        let started = Instant::now();
        call(&forwarder, "compile_workspace", json!({}));
        assert!(started.elapsed() < Duration::from_millis(400), "{:?}", started.elapsed());
        waiting.join().unwrap();
    }

    #[test]
    fn an_engine_that_is_gone_is_named_and_found_again_when_it_returns() {
        let mut setup = Setup::new("restart");
        let forwarder = setup.forwarder(Some("/w/two"));
        assert_eq!(data(&call(&forwarder, "compile_workspace", json!({})))["engine"], "two");

        let gone = setup.engines.pop().unwrap();
        drop(gone);
        let answer = call(&forwarder, "compile_workspace", json!({}));
        assert_eq!(answer["result"]["isError"], true, "{answer}");
        assert!(answer["result"]["content"][0]["text"].as_str().unwrap().contains("two"), "{answer}");
        assert_eq!(data(&call(&forwarder, "compile_workspace", json!({"projectKey": "key-one"})))["engine"], "one");

        setup.engines.push(Engine::start("two", "key-two", "/w/two".into()));
        setup.write_routes();
        assert_eq!(data(&call(&forwarder, "compile_workspace", json!({})))["engine"], "two");
        assert!(setup.engines[1].seen.lock().unwrap().iter().any(|line| line.starts_with("initialize")), "a new engine is opened again");
    }

    /// A host that does not answer and never gave a list: the client is told why, not an empty list.
    #[test]
    fn tools_list_agent_host_that_does_not_answer_says_why() {
        let mut setup = Setup::new("tools-list-gone");
        drop(setup.engines.remove(0));
        let listed = agent_forwarder(&setup, "one", None).handle(&request("tools/list", json!({}))).unwrap();
        assert!(listed.get("result").is_none(), "no empty list in silence: {listed}");
        let message = listed["error"]["message"].as_str().unwrap_or_default();
        assert!(message.contains("`one`") && message.contains("did not answer the tool list"), "{listed}");
    }

    /// A host that answers HTTP 500, or the JSON-RPC error "the host is broken": the reason carries what it answered.
    #[test]
    fn tools_list_agent_host_that_answers_an_error_says_what_it_answered() {
        let mut setup = Setup::new("tools-list-500");
        setup.engines[0] = Engine::start_with("one", "key-one", "/w/one".into(), false, ListMode::Status500);
        setup.write_routes();
        let listed = agent_forwarder(&setup, "one", None).handle(&request("tools/list", json!({}))).unwrap();
        assert!(listed.get("result").is_none(), "{listed}");
        assert!(listed["error"]["message"].as_str().unwrap_or_default().contains("500"), "{listed}");

        let mut broken = Setup::new("tools-list-broken");
        broken.engines[0] = Engine::start_with("one", "key-one", "/w/one".into(), false, ListMode::Error("the host is broken"));
        broken.write_routes();
        let listed = agent_forwarder(&broken, "one", None).handle(&request("tools/list", json!({}))).unwrap();
        assert!(listed.get("result").is_none(), "{listed}");
        assert!(listed["error"]["message"].as_str().unwrap_or_default().contains("the host is broken"), "{listed}");
    }

    /// A host whose first `tools/list` fails and whose second answers: the host is asked again, and the list is answered.
    #[test]
    fn tools_list_agent_host_is_asked_again_after_a_failed_ask() {
        let mut setup = Setup::new("tools-list-again");
        setup.engines[0] = Engine::start_with("one", "key-one", "/w/one".into(), false, ListMode::Status500Once);
        setup.write_routes();
        let listed = agent_forwarder(&setup, "one", None).handle(&request("tools/list", json!({}))).unwrap();
        assert_eq!(listed["result"]["tools"].as_array().map(Vec::len), Some(2), "the list, after the second ask: {listed}");
        assert_eq!(asked_of(&setup.engines[0], "tools/list", "").len(), 2, "exactly two tools/list requests");
    }

    /// A host that gave its list and is then dropped: the last list it gave is answered again.
    #[test]
    fn tools_list_agent_host_keeps_the_last_list_when_it_is_dropped() {
        let mut setup = Setup::new("tools-list-kept");
        let forwarder = agent_forwarder(&setup, "one", None);
        let first = forwarder.handle(&request("tools/list", json!({}))).unwrap();
        assert_eq!(first["result"]["tools"].as_array().map(Vec::len), Some(2), "{first}");
        drop(setup.engines.remove(0));
        let second = forwarder.handle(&request("tools/list", json!({}))).unwrap();
        assert!(second.get("error").is_none(), "{second}");
        assert_eq!(second["result"]["tools"], first["result"]["tools"], "the last list it gave is kept");
    }

    /// The person's client with no engine named and no list kept on disk is told that no workspace is running.
    #[test]
    fn tools_list_person_mode_with_nothing_running_says_so() {
        let mut setup = Setup::new("tools-list-nothing");
        setup.engines.clear();
        setup.write_routes();
        let listed = setup.forwarder(None).handle(&request("tools/list", json!({}))).unwrap();
        assert!(listed.get("result").is_none(), "{listed}");
        assert!(listed["error"]["message"].as_str().unwrap_or_default().contains("No jawata workspace is running"), "{listed}");
    }

    fn agent_config(host: &str, java: Option<&str>) -> AgentConfig {
        AgentConfig {
            session: "agent-session".into(),
            host: host.into(),
            chat_session: "chat-1".into(),
            window: "win-1".into(),
            cwd: "/w/one".into(),
            java_workspace: java.map(str::to_string),
        }
    }

    fn agent_forwarder(setup: &Setup, host: &str, java: Option<&str>) -> Forwarder {
        setup.forwarder(None).agent(agent_config(host, java))
    }

    /// The requests an engine got, by method and tool name.
    fn asked_of(engine: &Engine, method: &str, tool: &str) -> Vec<Detail> {
        engine.detail.lock().unwrap().iter().filter(|d| d.method == method && d.tool == tool).cloned().collect()
    }

    #[test]
    fn agent_a_file_no_project_holds_goes_to_the_host() {
        let setup = Setup::new("agent-files");
        let forwarder = agent_forwarder(&setup, "one", None);
        let answer = call(&forwarder, "files", json!({"action": "read", "path": "/nowhere/A.java"}));
        assert_eq!(data(&answer)["engine"], "one", "{answer}");
    }

    #[test]
    fn agent_a_java_call_naming_b_goes_to_b_under_the_agent_session_with_its_meta_and_no_initialize() {
        let setup = Setup::marked("agent-java");
        let forwarder = agent_forwarder(&setup, "one", None);
        let answer = call(&forwarder, "search_symbols", json!({"projectKey": "key-two", "query": "X"}));
        assert_eq!(data(&answer)["engine"], "two", "{answer}");
        let got = asked_of(&setup.engines[1], "tools/call", "search_symbols");
        assert_eq!(got.len(), 1, "B was asked once");
        assert_eq!(got[0].session, "agent-session");
        assert_eq!(got[0].url, "/mcp?session=agent-session");
        assert_eq!(got[0].meta, json!({"jawata/root": "chat-1", "jawata/window": "win-1", "jawata/cwd": "/w/one"}));
        assert!(setup.engines[1].detail.lock().unwrap().iter().all(|d| d.method != "initialize"), "B was sent no initialize");
    }

    #[test]
    fn agent_hire_goes_to_the_host_even_when_it_names_b() {
        let setup = Setup::marked("agent-hire");
        let forwarder = agent_forwarder(&setup, "one", None);
        let answer = call(&forwarder, "hire", json!({"projectKey": "key-two", "filePath": "/w/two/A.java"}));
        assert_eq!(data(&answer)["engine"], "one", "{answer}");
    }

    #[test]
    fn agent_project_record_call_goes_to_the_host() {
        let setup = Setup::marked("agent-project-record");
        let forwarder = agent_forwarder(&setup, "one", Some("two"));
        forwarder.handle(&request("tools/list", json!({}))).unwrap();
        let answer = call(&forwarder, "project", json!({"action": "order_done"}));
        assert_eq!(data(&answer)["projects"][0]["projectKey"], "key-one", "{answer}");
        let asked = asked_of(&setup.engines[0], "tools/call", "project");
        assert_eq!(asked.len(), 1, "the host was asked project once");
        assert_eq!(asked[0].session, "agent-session");
        assert_eq!(asked[0].url, "/mcp?session=agent-session");
        assert!(asked_of(&setup.engines[1], "tools/call", "project").is_empty(), "B was not asked project");
        assert!(setup.engines[1].detail.lock().unwrap().iter().all(|d| d.method != "initialize"), "B was sent no initialize");
        assert_eq!(data(&call(&forwarder, "search_symbols", json!({"query": "X"})))["engine"], "two", "control: a Java call goes to B");
    }

    #[test]
    fn agent_project_list_goes_by_the_java_rule() {
        let setup = Setup::marked("agent-project-list");
        let forwarder = agent_forwarder(&setup, "one", Some("two"));
        forwarder.handle(&request("tools/list", json!({}))).unwrap();
        let answer = call(&forwarder, "project", json!({"action": "list"}));
        assert_eq!(data(&answer)["projects"][0]["projectKey"], "key-two", "{answer}");
        let asked = asked_of(&setup.engines[1], "tools/call", "project");
        let last = asked.last().expect("B was asked project");
        assert_eq!(last.session, "agent-session");
        assert_eq!(last.url, "/mcp?session=agent-session");
        assert_eq!(last.meta, json!({"jawata/root": "chat-1", "jawata/window": "win-1", "jawata/cwd": "/w/one"}));
        assert!(setup.engines[1].detail.lock().unwrap().iter().all(|d| d.method != "initialize"), "B was sent no initialize");
        let host_before = asked_of(&setup.engines[0], "tools/call", "project").len();
        assert!(host_before <= 1, "the host was asked project at most once (the workspace question)");
        let b_before = asked.len();
        let order = call(&forwarder, "project", json!({"action": "order_done"}));
        assert_eq!(data(&order)["projects"][0]["projectKey"], "key-one", "{order}");
        assert_eq!(asked_of(&setup.engines[0], "tools/call", "project").len(), host_before + 1, "order_done raised the host's count by one");
        assert_eq!(asked_of(&setup.engines[1], "tools/call", "project").len(), b_before, "order_done raised B's count by none");
    }

    #[test]
    fn agent_tools_list_is_the_hosts_list_asked_under_the_agent_session() {
        let setup = Setup::marked("agent-list");
        let forwarder = agent_forwarder(&setup, "one", None);
        let listed = forwarder.handle(&request("tools/list", json!({}))).unwrap();
        let names: Vec<&str> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["compile_workspace", "health_check", "search_symbols"], "{listed}");
        assert!(setup.engines[1].detail.lock().unwrap().iter().all(|d| d.method != "tools/list"), "B was not asked its list");
        let asked = asked_of(&setup.engines[0], "tools/list", "");
        assert_eq!(asked.len(), 1, "the host was asked its list once");
        assert_eq!(asked[0].session, "agent-session");
    }

    #[test]
    fn agent_a_java_call_naming_nothing_goes_to_the_java_workspace_or_else_the_host() {
        let setup = Setup::marked("agent-java-default");
        let with_java = agent_forwarder(&setup, "one", Some("two"));
        assert_eq!(data(&call(&with_java, "search_symbols", json!({"query": "X"})))["engine"], "two");
        let without = agent_forwarder(&setup, "one", None);
        assert_eq!(data(&call(&without, "search_symbols", json!({"query": "X"})))["engine"], "one");
    }

    #[test]
    fn agent_a_java_call_with_a_handle_b_issued_goes_back_to_b() {
        let setup = Setup::marked("agent-handle");
        let forwarder = agent_forwarder(&setup, "one", None);
        call(&forwarder, "search_symbols", json!({"projectKey": "key-two"}));
        assert_eq!(data(&call(&forwarder, "search_symbols", json!({"undoChangeId": "undo-two"})))["engine"], "two");
        let asked = asked_of(&setup.engines[1], "tools/call", "search_symbols");
        let last = asked.last().expect("B was asked");
        assert_eq!(last.session, "agent-session", "the agent's session header");
        assert_eq!(last.meta["jawata/root"], "chat-1", "the _meta keys");
    }

    #[test]
    fn agent_with_b_stopped_a_java_call_says_so_and_the_host_still_answers() {
        let mut setup = Setup::marked("agent-stopped");
        let forwarder = agent_forwarder(&setup, "one", None);
        call(&forwarder, "search_symbols", json!({"projectKey": "key-two"}));
        setup.engines.remove(1);
        let answer = call(&forwarder, "search_symbols", json!({"projectKey": "key-two"}));
        let text = answer["result"]["content"][0]["text"].as_str().unwrap_or_default();
        assert!(text.contains("The engine of workspace `two` did not answer"), "{answer}");
        assert_eq!(data(&call(&forwarder, "files", json!({"action": "read", "path": "/nowhere/A.java"})))["engine"], "one");
    }

    #[test]
    fn agent_neither_writes_nor_reads_the_kept_tool_list() {
        let setup = Setup::marked("agent-kept");
        let forwarder = agent_forwarder(&setup, "one", None);
        forwarder.handle(&request("tools/list", json!({}))).unwrap();
        assert!(!setup.dir.join("forwarder-tools.json").exists(), "agent mode writes no kept list");
    }

    /// The three modes of the 7d plan, and the tools the engine publishes to an agent in each.
    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Single,
        TeamMain,
        TeamWorker,
    }

    impl Mode {
        /// The tools the engine publishes in this mode, then `extra` (a tool its workspace carries, marked Java or C++).
        fn tools(self, extra: &[(&'static str, &'static str)]) -> &'static [(&'static str, &'static str)] {
            let base: &'static [&'static str] = match self {
                Mode::Single | Mode::TeamWorker => &["shell", "files", "rename_symbol", "health_check"],
                Mode::TeamMain => &["hire", "team", "plan_board", "files", "git", "experience", "health_check"],
            };
            let mut all: Vec<(&'static str, &'static str)> = base.iter().map(|name| (*name, "")).collect();
            all.extend_from_slice(extra);
            Box::leak(all.into_boxed_slice())
        }
    }

    impl Setup {
        /// The routes file with `own` as the own engine (marked, its windows the studio's list), and each workspace's window list when its folder `windows-<name>` exists.
        fn write_routes_for(&self, own: &str) {
            let workspaces: Vec<Value> = self
                .engines
                .iter()
                .map(|e| {
                    let mut entry = json!({"name": e.name, "url": e.url, "token": "t", "own": e.name == own});
                    if e.name == own {
                        entry["windows"] = json!(self.dir.join("windows").display().to_string());
                    } else if self.dir.join(format!("windows-{}", e.name)).is_dir() {
                        entry["windows"] = json!(self.dir.join(format!("windows-{}", e.name)).display().to_string());
                    }
                    entry
                })
                .collect();
            std::fs::write(self.dir.join("routes.json"), json!({ "workspaces": workspaces }).to_string()).unwrap();
        }
    }

    /// The routes of a window test (7d plan, step 7d.2): workspace `one` (Java-marked, /w/one), the C++ workspace `cpp` (/w/cpp,
    /// with its window list), and the own engine named `own` (the window without Java is /q/website, in the own engine's list).
    /// Every stand-in publishes the tools of `mode`; `one` and `cpp` add their marked tool.
    fn window_setup(tag: &str, own: &'static str, mode: Mode) -> Setup {
        let dir = std::env::temp_dir().join(format!("jw-forwarder-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("windows")).unwrap();
        std::fs::write(dir.join("windows").join("window-a.txt"), "/q/website\n").unwrap();
        std::fs::create_dir_all(dir.join("windows-cpp")).unwrap();
        std::fs::write(dir.join("windows-cpp").join("jawata-dev.txt"), "/w/cpp\n").unwrap();
        let engines = vec![
            Engine::start_listing("one", "key-one", "/w/one".into(), mode.tools(&[("search_symbols", "java")])),
            Engine::start_listing("cpp", "key-cpp", "/w/cpp".into(), mode.tools(&[("cpp_tool", "cpp")])),
            Engine::start_listing(own, "key-own", String::new(), mode.tools(&[])),
        ];
        let setup = Setup { dir, engines };
        setup.write_routes_for(own);
        setup
    }

    /// One window test: the agent of `host` (cwd /w/one, no Java workspace) asks its list, which must be the mode's list plus `extra`;
    /// then every tool of that list but health_check is called with {} arguments, and each answer must come from `answerer`.
    fn check_window(tag: &str, host: &str, own: &'static str, answerer: &str, mode: Mode, extra: &[(&'static str, &'static str)]) {
        let setup = window_setup(tag, own, mode);
        let forwarder = agent_forwarder(&setup, host, None);
        let expected: Vec<&str> = mode.tools(extra).iter().map(|(name, _)| *name).collect();
        let listed = forwarder.handle(&request("tools/list", json!({}))).unwrap();
        let names: Vec<&str> = listed["result"]["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| t["name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(names, expected, "the list: {listed}");
        if mode == Mode::TeamMain {
            assert!(!names.contains(&"shell") && !names.contains(&"rename_symbol"), "team main has no shell and no editing tool: {listed}");
        }
        for name in names.iter().copied().filter(|n| *n != "health_check") {
            let answer = call(&forwarder, name, json!({}));
            assert_eq!(data(&answer)["engine"], answerer, "{name}: {answer}");
        }
    }

    #[test]
    fn agent_tools_no_java_window_single_host_listed() {
        check_window("nj-single-listed", "windows-without-java", "windows-without-java", "windows-without-java", Mode::Single, &[]);
    }

    #[test]
    fn agent_tools_no_java_window_team_main_host_listed() {
        check_window("nj-main-listed", "windows-without-java", "windows-without-java", "windows-without-java", Mode::TeamMain, &[]);
    }

    #[test]
    fn agent_tools_no_java_window_team_worker_host_listed() {
        check_window("nj-worker-listed", "windows-without-java", "windows-without-java", "windows-without-java", Mode::TeamWorker, &[]);
    }

    #[test]
    fn agent_tools_no_java_window_single_host_unlisted_own_listed_under_another_name() {
        check_window("nj-single-unlisted", "windows-without-java", OWN, OWN, Mode::Single, &[]);
    }

    #[test]
    fn agent_tools_no_java_window_team_main_host_unlisted_own_listed_under_another_name() {
        check_window("nj-main-unlisted", "windows-without-java", OWN, OWN, Mode::TeamMain, &[]);
    }

    #[test]
    fn agent_tools_no_java_window_team_worker_host_unlisted_own_listed_under_another_name() {
        check_window("nj-worker-unlisted", "windows-without-java", OWN, OWN, Mode::TeamWorker, &[]);
    }

    #[test]
    fn agent_tools_cpp_window_single() {
        check_window("cpp-single", "cpp", OWN, "cpp", Mode::Single, &[("cpp_tool", "cpp")]);
    }

    #[test]
    fn agent_tools_cpp_window_team_main() {
        check_window("cpp-main", "cpp", OWN, "cpp", Mode::TeamMain, &[("cpp_tool", "cpp")]);
    }

    #[test]
    fn agent_tools_cpp_window_team_worker() {
        check_window("cpp-worker", "cpp", OWN, "cpp", Mode::TeamWorker, &[("cpp_tool", "cpp")]);
    }

    #[test]
    fn agent_tools_java_window_single() {
        check_window("java-single", "one", OWN, "one", Mode::Single, &[("search_symbols", "java")]);
    }

    #[test]
    fn agent_tools_java_window_team_main() {
        check_window("java-main", "one", OWN, "one", Mode::TeamMain, &[("search_symbols", "java")]);
    }

    #[test]
    fn agent_tools_java_window_team_worker() {
        check_window("java-worker", "one", OWN, "one", Mode::TeamWorker, &[("search_symbols", "java")]);
    }

    /// 28hb-304 step 7d.4b (a): a host the routes file does not list, named `windows-without-java`, is the own engine: the engine marked
    /// `own` answers its list, a tool that is not Java and a Java call, in a folder no workspace holds.
    #[test]
    fn agent_unlisted_own_engine_host_goes_to_the_marked_entry() {
        let dir = std::env::temp_dir().join(format!("jw-forwarder-own-marked-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("windows")).unwrap();
        std::fs::write(dir.join("windows").join("window-a.txt"), "/q/website\n").unwrap();
        let engines = vec![
            Engine::start_listing("one", "key-one", "/w/one".into(), Mode::Single.tools(&[("search_symbols", "java")])),
            Engine::start_listing(OWN, "key-own", String::new(), Mode::Single.tools(&[("search_symbols", "java")])),
        ];
        let setup = Setup { dir, engines };
        setup.write_routes_for(OWN);
        let config = crate::agent::AgentConfig { cwd: "/q/elsewhere".into(), ..agent_config("windows-without-java", None) };
        let forwarder = setup.forwarder(None).agent(config);
        let listed = forwarder.handle(&request("tools/list", json!({}))).unwrap();
        let names: Vec<&str> = listed["result"]["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|t| t["name"].as_str().unwrap_or_default())
            .collect();
        assert!(names.contains(&"shell") && names.contains(&"search_symbols"), "the list: {listed}");
        let plain = call(&forwarder, "shell", json!({}));
        assert_eq!(data(&plain)["engine"], OWN, "{plain}");
        let java = call(&forwarder, "search_symbols", json!({"query": "X"}));
        assert_eq!(data(&java)["engine"], OWN, "{java}");
    }

    /// 28hb-304 step 7d.4b (a): a host the routes file does not list and that is not the own engine's name is refused, though the own engine
    /// is listed and running: neither the list nor a call goes to it.
    #[test]
    fn agent_tools_host_gone_is_refused_not_routed_to_the_own_engine() {
        let setup = window_setup("nj-gone", OWN, Mode::Single);
        let forwarder = agent_forwarder(&setup, "gone", None);
        let listed = forwarder.handle(&request("tools/list", json!({}))).unwrap();
        let text = listed.to_string();
        assert!(text.contains("`gone`") && text.contains("is not in the routes file"), "{listed}");
        assert!(!text.contains("\"shell\""), "the own engine's list went to an unlisted host: {listed}");
        let plain = call(&forwarder, "shell", json!({}));
        assert!(plain.to_string().contains("is not in the routes file"), "{plain}");
        assert!(!plain.to_string().contains(OWN), "the own engine answered an unlisted host: {plain}");
        let java = call(&forwarder, "search_symbols", json!({"query": "X"}));
        assert!(!java.to_string().contains(OWN), "the own engine answered an unlisted host: {java}");
    }

    /// 28hb-304 step 7d.4b (a): the unlisted `windows-without-java` host with no engine marked own is refused, as before.
    #[test]
    fn agent_tools_own_engine_host_with_no_own_entry_is_refused() {
        let dir = std::env::temp_dir().join(format!("jw-forwarder-own-unmarked-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("windows")).unwrap();
        std::fs::write(dir.join("windows").join("window-a.txt"), "/q/website\n").unwrap();
        let engines = vec![
            Engine::start_listing("one", "key-one", "/w/one".into(), Mode::Single.tools(&[("search_symbols", "java")])),
            Engine::start_listing(OWN, "key-own", String::new(), Mode::Single.tools(&[])),
        ];
        let setup = Setup { dir, engines };
        setup.write_routes_for("nobody");
        let forwarder = agent_forwarder(&setup, "windows-without-java", None);
        let listed = forwarder.handle(&request("tools/list", json!({}))).unwrap();
        let text = listed.to_string();
        assert!(text.contains("is not in the routes file"), "{listed}");
        assert!(!text.contains("\"shell\""), "a list went to an unlisted host: {listed}");
        let plain = call(&forwarder, "shell", json!({}));
        assert!(plain.to_string().contains("is not in the routes file"), "{plain}");
        assert!(!plain.to_string().contains(OWN), "the own engine answered an unlisted host: {plain}");
    }
}
