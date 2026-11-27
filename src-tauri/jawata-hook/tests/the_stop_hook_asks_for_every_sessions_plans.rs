//! 28h z20: the stop hook sends no session id, so as itself the engine would tell it only of plans nobody owns, and a hire another session
//! runs would be invisible to it. The real call must therefore ask for every session's plans, and read the running ones from the answer.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

use jawata_hook::pipeline::{LiveStore, Store};
use jawata_hook::query::Endpoint;

#[test]
fn the_stop_hooks_call_asks_for_every_sessions_plans_and_counts_the_running_ones() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind an ephemeral port");
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let (sent, received) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("the hook connects");
        stream.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        let mut request = Vec::new();
        let mut chunk = [0u8; 4096];
        while let Ok(read) = stream.read(&mut chunk) {
            request.extend_from_slice(&chunk[..read]);
            if read == 0 || String::from_utf8_lossy(&request).contains("tools/call") {
                break;
            }
        }
        let inner = r#"{"success":true,"data":{"pending":[{"inFlight":true},{"inFlight":false}]}}"#;
        let body = serde_json::json!({"jsonrpc": "2.0", "id": 1, "result": {"content": [{"type": "text", "text": inner}]}}).to_string();
        let response = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        stream.write_all(response.as_bytes()).unwrap();
        sent.send(String::from_utf8_lossy(&request).into_owned()).unwrap();
    });

    let running = LiveStore(Endpoint { url, token: "t".into(), timeout: Duration::from_secs(5) }, None).hires_running();

    let request = received.recv_timeout(Duration::from_secs(5)).expect("the call reached the server");
    let json: serde_json::Value = serde_json::from_str(&request[request.find('{').expect("a JSON body")..]).expect("the request body");
    assert_eq!(json["params"]["name"], "plan_steps", "{json}");
    assert_eq!(json["params"]["arguments"]["all"], true, "without all=true another session's hire is not seen: {json}");
    assert_eq!(running, 1, "the running hire in the answer was not counted");
}
