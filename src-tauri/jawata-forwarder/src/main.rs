//! `jawata-forwarder --routes <file>`: the one jawata server of an agent session, over standard input and output.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use jawata_forwarder::agent::AgentConfig;
use jawata_forwarder::serve::Forwarder;
use serde_json::Value;

/// One message to the client, whole on its line.
fn send(message: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{message}").and_then(|()| out.flush());
}

fn main() {
    let mut arguments = std::env::args().skip(1);
    let mut routes = None;
    let mut agent = false;
    while let Some(argument) = arguments.next() {
        if argument == "--routes" {
            routes = arguments.next().map(PathBuf::from);
        } else if argument == "--agent" {
            agent = true;
        }
    }
    let Some(routes) = routes else {
        eprintln!("usage: jawata-forwarder --routes <file>");
        std::process::exit(2);
    };
    // Claude Code names the session's folder; another client is asked for its folders, and failing that is taken at the folder it
    // started this program in, which decides nothing unless a workspace holds it.
    // agent mode: one agent's session, its folder being the chat's own and not the environment's; its configuration comes from the environment
    let config = if agent {
        match AgentConfig::from_env() {
            Ok(config) => Some(config),
            Err(why) => {
                eprintln!("jawata-forwarder: {why}");
                eprintln!("usage: jawata-forwarder --routes <file> --agent (with JAWATA_DOOR_SESSION and JAWATA_DOOR_HOST set)");
                std::process::exit(2);
            }
        }
    } else {
        None
    };
    let named = match config {
        Some(_) => None,
        None => std::env::var("CLAUDE_PROJECT_DIR").ok().filter(|dir| !dir.is_empty()),
    };
    let started = std::env::current_dir().ok().map(|dir| dir.to_string_lossy().into_owned());
    let mut forwarder = Forwarder::new(routes, named).started_in(started);
    if let Some(config) = config {
        forwarder = forwarder.agent(config);
    }
    let forwarder = Arc::new(forwarder);
    let watching = Arc::clone(&forwarder);
    // ends with the program, when its input ends
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(10));
        watching.check_list();
        watching.take_outgoing().iter().for_each(send);
    });
    let mut running = Vec::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            eprintln!("jawata-forwarder: a line that is not a message was left out");
            continue;
        };
        // each message on its own thread, so a long call holds up neither another call nor the cancel of itself
        let forwarder = Arc::clone(&forwarder);
        running.push(std::thread::spawn(move || {
            if let Some(answer) = forwarder.handle(&message) {
                send(&answer);
            }
            forwarder.take_outgoing().iter().for_each(send);
        }));
        running.retain(|thread| !thread.is_finished());
    }
    for thread in running {
        let _ = thread.join();
    }
}
