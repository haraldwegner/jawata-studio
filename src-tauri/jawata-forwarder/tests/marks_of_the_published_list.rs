//! 35a C1-audit-1: a window without Java routes the neutral search tools as on v4.6.45, and a window with Java sends its
//! Java-marked search tools to its Java workspace. The stand-in engines answer over tiny_http; the forwarder is used only
//! through its public API (`Forwarder::new`, `agent`, `handle`) and `AgentConfig`.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use jawata_forwarder::agent::AgentConfig;
use jawata_forwarder::serve::Forwarder;
use serde_json::{json, Value};

/// The four tools each stand-in publishes, in this order, with the jawata/code mark each carries ("" for none).
const NAMES: [&str; 4] = ["health_check", "compile_workspace", "search_symbols", "find_references"];
/// The M2 head with no Java bound: no tool carries a mark.
const UNMARKED: [(&str, &str); 4] = [("health_check", ""), ("compile_workspace", ""), ("search_symbols", ""), ("find_references", "")];
/// What v4.6.45 published, and the M2 head with Java bound: the two search tools are marked "java".
const MARKED: [(&str, &str); 4] = [("health_check", ""), ("compile_workspace", ""), ("search_symbols", "java"), ("find_references", "java")];

/// A stand-in engine: answers every message over HTTP, records what it was asked, and stops when dropped.
struct Stand {
    name: &'static str,
    url: String,
    server: Option<Arc<tiny_http::Server>>,
    thread: Option<JoinHandle<()>>,
    /// (method, tool name) of every message this stand-in answered, in order.
    asked: Arc<Mutex<Vec<(String, String)>>>,
}

impl Stand {
    /// Publishes `tools`; a workspace whose `path` is empty lists no projects, otherwise it lists one project `key` at `path`.
    fn start(name: &'static str, path: &str, key: &str, tools: &[(&'static str, &'static str)]) -> Stand {
        let server = Arc::new(tiny_http::Server::http("127.0.0.1:0").unwrap());
        let url = format!("http://{}/mcp", server.server_addr().to_ip().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let listening = Arc::clone(&server);
        let log = Arc::clone(&asked);
        let (path, key, tools) = (path.to_string(), key.to_string(), tools.to_vec());
        let thread = std::thread::spawn(move || {
            for mut request in listening.incoming_requests() {
                let mut body = String::new();
                request.as_reader().read_to_string(&mut body).unwrap();
                let message: Value = serde_json::from_str(&body).unwrap();
                let method = message["method"].as_str().unwrap_or("").to_string();
                let tool = message["params"]["name"].as_str().unwrap_or("").to_string();
                log.lock().unwrap().push((method.clone(), tool.clone()));
                let (path, key, tools) = (path.clone(), key.clone(), tools.clone());
                std::thread::spawn(move || {
                    let text = |value: Value| json!({"content": [{"type": "text", "text": value.to_string()}]});
                    let result = match (method.as_str(), tool.as_str()) {
                        ("initialize", _) => json!({"protocolVersion": "2025-06-18", "capabilities": {}}),
                        ("tools/list", _) => json!({"tools": listed(&tools)}),
                        ("tools/call", "project") => {
                            let projects = if path.is_empty() { json!([]) } else { json!([{"projectKey": key, "projectPath": path}]) };
                            text(json!({"success": true, "data": {"projects": projects}}))
                        }
                        _ => text(json!({"success": true, "data": {"engine": name}})),
                    };
                    let mut response = tiny_http::Response::from_string(
                        json!({"jsonrpc": "2.0", "id": message["id"], "result": result}).to_string(),
                    );
                    if method == "initialize" {
                        response.add_header(
                            tiny_http::Header::from_bytes("Mcp-Session-Id", format!("session-of-{name}")).unwrap(),
                        );
                    }
                    let _ = request.respond(response);
                });
            }
        });
        Stand { name, url, server: Some(server), thread: Some(thread), asked }
    }

    /// The tool names of the `tools/call` messages this stand-in answered, in order.
    fn tool_calls(&self) -> Vec<String> {
        self.asked.lock().unwrap().iter().filter(|(method, _)| method == "tools/call").map(|(_, tool)| tool.clone()).collect()
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        if let Some(server) = self.server.take() {
            server.unblock();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The tools a stand-in lists, each with its mark in `_meta` when it has one.
fn listed(tools: &[(&str, &str)]) -> Vec<Value> {
    tools
        .iter()
        .map(|(tool, mark)| {
            let mut entry = json!({"name": tool, "inputSchema": {"type": "object", "properties": {"projectKey": {"type": "string"}}}});
            if !mark.is_empty() {
                entry["_meta"] = json!({"jawata/code": mark});
            }
            entry
        })
        .collect()
}

/// A scratch folder under /tmp holding this test's routes.json, removed when the test ends.
struct Scratch {
    dir: PathBuf,
}

impl Scratch {
    fn new(tag: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("jw-c1-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch { dir }
    }

    /// The routes file lists the two stand-ins as workspaces, `one` at /w/one and `two` at /w/two.
    fn write_routes(&self, stands: &[&Stand]) {
        let workspaces: Vec<Value> =
            stands.iter().map(|stand| json!({"name": stand.name, "url": stand.url, "token": "t", "own": false})).collect();
        std::fs::write(self.dir.join("routes.json"), json!({ "workspaces": workspaces }).to_string()).unwrap();
    }

    fn routes(&self) -> PathBuf {
        self.dir.join("routes.json")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The agent's configuration: the given host, the given folder as its working folder, and the Java workspace the window names, if any.
fn agent_in(host: &str, folder: &str, java_workspace: Option<&str>) -> AgentConfig {
    AgentConfig {
        session: "session-c1".into(),
        host: host.into(),
        chat_session: "chat-c1".into(),
        window: "window-c1".into(),
        cwd: folder.into(),
        java_workspace: java_workspace.map(str::to_string),
    }
}

/// The agent's configuration: host `one`, its folder /w/one, and the Java workspace the window names, if any.
fn agent(java_workspace: Option<&str>) -> AgentConfig {
    agent_in("one", "/w/one", java_workspace)
}

fn request(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params})
}

/// The names the forwarder's tools/list holds, in order.
fn listed_names(forwarder: &Forwarder) -> Vec<String> {
    let answer = forwarder.handle(&request("tools/list", json!({}))).expect("a list is answered");
    answer["result"]["tools"]
        .as_array()
        .unwrap_or_else(|| panic!("{answer}"))
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_string())
        .collect()
}

fn call(forwarder: &Forwarder, tool: &str) -> Value {
    forwarder.handle(&request("tools/call", json!({"name": tool, "arguments": {}}))).expect("a call is answered")
}

/// The `data` of a tool answer.
fn data(answer: &Value) -> Value {
    let text = answer["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{answer}"));
    serde_json::from_str::<Value>(text).unwrap_or_else(|_| panic!("{text}"))["data"].clone()
}

/// The calls of the two search tools a stand-in answered.
fn search_calls(stand: &Stand) -> Vec<String> {
    stand.tool_calls().into_iter().filter(|tool| tool == "search_symbols" || tool == "find_references").collect()
}

#[test]
fn a_window_without_java_holds_and_routes_the_neutral_search_tools_to_its_host_at_the_m2_marks() {
    let scratch = Scratch::new("m2");
    let one = Stand::start("one", "/w/one", "key-one", &UNMARKED);
    let two = Stand::start("two", "/w/two", "key-two", &UNMARKED);
    scratch.write_routes(&[&one, &two]);
    let forwarder = Forwarder::new(scratch.routes(), None).agent(agent(None));
    assert_eq!(listed_names(&forwarder), NAMES.map(String::from).to_vec());
    for tool in ["search_symbols", "find_references"] {
        let answer = call(&forwarder, tool);
        assert_eq!(data(&answer)["engine"], "one", "{tool}: {answer}");
    }
    assert_eq!(search_calls(&one), vec!["search_symbols", "find_references"]);
    assert!(search_calls(&two).is_empty(), "engine two was asked {:?}", search_calls(&two));
}

#[test]
fn the_same_window_on_the_v4_6_45_marks_holds_and_routes_the_same_tools_to_the_same_host() {
    let scratch = Scratch::new("v45");
    let one = Stand::start("one", "/w/one", "key-one", &MARKED);
    let two = Stand::start("two", "/w/two", "key-two", &MARKED);
    scratch.write_routes(&[&one, &two]);
    let forwarder = Forwarder::new(scratch.routes(), None).agent(agent(None));
    assert_eq!(listed_names(&forwarder), NAMES.map(String::from).to_vec());
    for tool in ["search_symbols", "find_references"] {
        let answer = call(&forwarder, tool);
        assert_eq!(data(&answer)["engine"], "one", "{tool}: {answer}");
    }
    assert_eq!(search_calls(&one), vec!["search_symbols", "find_references"]);
    assert!(search_calls(&two).is_empty(), "engine two was asked {:?}", search_calls(&two));
}

#[test]
fn a_window_with_java_sends_its_java_marked_search_tools_to_its_java_workspace() {
    let scratch = Scratch::new("java");
    let one = Stand::start("one", "/w/one", "key-one", &MARKED);
    let two = Stand::start("two", "/w/two", "key-two", &MARKED);
    scratch.write_routes(&[&one, &two]);
    let forwarder = Forwarder::new(scratch.routes(), None).agent(agent(Some("two")));
    for tool in ["search_symbols", "find_references"] {
        let answer = call(&forwarder, tool);
        assert_eq!(data(&answer)["engine"], "two", "{tool}: {answer}");
    }
    let health = call(&forwarder, "health_check");
    assert_eq!(data(&health)["engine"], "one", "health_check: {health}");
}

#[test]
fn a_window_hosted_by_one_whose_folder_two_holds_sends_the_search_tools_to_two_at_the_m2_marks() {
    let scratch = Scratch::new("hosted-m2");
    let one = Stand::start("one", "/w/one", "key-one", &UNMARKED);
    let two = Stand::start("two", "/w/two", "key-two", &UNMARKED);
    scratch.write_routes(&[&one, &two]);
    let forwarder = Forwarder::new(scratch.routes(), None).agent(agent_in("one", "/w/two", None));
    for tool in ["search_symbols", "find_references"] {
        let answer = call(&forwarder, tool);
        assert_eq!(data(&answer)["engine"], "two", "{tool}: {answer}");
    }
    assert_eq!(search_calls(&two), vec!["search_symbols", "find_references"]);
    assert!(search_calls(&one).is_empty(), "engine one was asked {:?}", search_calls(&one));
}

#[test]
fn a_window_hosted_by_one_whose_folder_two_holds_sends_the_search_tools_to_two_at_the_v4_6_45_marks() {
    let scratch = Scratch::new("hosted-v45");
    let one = Stand::start("one", "/w/one", "key-one", &MARKED);
    let two = Stand::start("two", "/w/two", "key-two", &MARKED);
    scratch.write_routes(&[&one, &two]);
    let forwarder = Forwarder::new(scratch.routes(), None).agent(agent_in("one", "/w/two", None));
    for tool in ["search_symbols", "find_references"] {
        let answer = call(&forwarder, tool);
        assert_eq!(data(&answer)["engine"], "two", "{tool}: {answer}");
    }
    assert_eq!(search_calls(&two), vec!["search_symbols", "find_references"]);
    assert!(search_calls(&one).is_empty(), "engine one was asked {:?}", search_calls(&one));
}

#[test]
fn a_window_hosted_by_one_whose_folder_two_holds_keeps_health_check_on_its_host_at_the_m2_marks() {
    let scratch = Scratch::new("hosted-health");
    let one = Stand::start("one", "/w/one", "key-one", &UNMARKED);
    let two = Stand::start("two", "/w/two", "key-two", &UNMARKED);
    scratch.write_routes(&[&one, &two]);
    let forwarder = Forwarder::new(scratch.routes(), None).agent(agent_in("one", "/w/two", None));
    let health = call(&forwarder, "health_check");
    assert_eq!(data(&health)["engine"], "one", "health_check: {health}");
    assert!(!two.tool_calls().iter().any(|tool| tool == "health_check"), "engine two was asked health_check: {:?}", two.tool_calls());
}
