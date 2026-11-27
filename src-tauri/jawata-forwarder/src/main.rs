//! `jawata-forwarder --routes <file>`: the one jawata server of an agent session, over standard input and output.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use jawata_forwarder::serve::Forwarder;
use serde_json::Value;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let mut routes = None;
    while let Some(argument) = arguments.next() {
        if argument == "--routes" {
            routes = arguments.next().map(PathBuf::from);
        }
    }
    let Some(routes) = routes else {
        eprintln!("usage: jawata-forwarder --routes <file>");
        std::process::exit(2);
    };
    // Claude Code names the session's folder; another client is taken at the folder it started this program in, which decides
    // nothing unless a workspace holds it.
    let folder = std::env::var("CLAUDE_PROJECT_DIR")
        .ok()
        .filter(|dir| !dir.is_empty())
        .or_else(|| std::env::current_dir().ok().map(|dir| dir.to_string_lossy().into_owned()));
    let forwarder = Arc::new(Forwarder::new(routes, folder));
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
                let mut out = std::io::stdout().lock();
                let _ = writeln!(out, "{answer}").and_then(|()| out.flush());
            }
        }));
        running.retain(|thread| !thread.is_finished());
    }
    for thread in running {
        let _ = thread.join();
    }
}
