//! The program as an agent starts it: one message per line on its input, one answer per line on its output.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

#[test]
fn it_answers_over_stdio_and_outlives_what_it_cannot_read() {
    let routes = std::env::temp_dir().join(format!("jw-forwarder-stdio-{}-routes.json", std::process::id()));
    let _ = std::fs::remove_file(&routes);
    let mut child = Command::new(env!("CARGO_BIN_EXE_jawata-forwarder"))
        .args(["--routes", routes.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for line in [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}).to_string(),
        "not a message".to_string(),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string(),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "compile_workspace", "arguments": {}}}).to_string(),
    ] {
        writeln!(input, "{line}").unwrap();
    }
    drop(input);
    let mut answers: Vec<Value> =
        BufReader::new(child.stdout.take().unwrap()).lines().map(|line| serde_json::from_str(&line.unwrap()).unwrap()).collect();
    answers.sort_by_key(|a| a["id"].as_i64());
    assert!(child.wait().unwrap().success(), "it ends when its input ends");
    assert_eq!(answers.len(), 2, "{answers:?}");
    assert_eq!(answers[0]["result"]["serverInfo"]["name"], "jawata");
    assert_eq!(answers[1]["result"]["isError"], true);
    assert!(answers[1]["result"]["content"][0]["text"].as_str().unwrap().contains("No jawata workspace is running"), "{answers:?}");
}

#[test]
fn agent_without_its_session_exits_with_two() {
    let routes = std::env::temp_dir().join(format!("jw-forwarder-stdio-agent-{}-routes.json", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_jawata-forwarder"))
        .args(["--routes", routes.to_str().unwrap(), "--agent"])
        .env_remove("JAWATA_DOOR_SESSION")
        .env_remove("JAWATA_DOOR_HOST")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(2), "{status:?}");
}
