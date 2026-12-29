//! The studio's door: a listener on 127.0.0.1 through which a program on this machine makes the calls the studio's
//! pages make through Tauri's `invoke`, and hears the events the manager owns. The calls are served from a table
//! (`CallTable`) the caller hands in; this file knows no command and no manager. A call needs the key the door wrote into
//! the handoff folder, and a peer that is not on the loopback is refused whatever it sends.
//!
//! (Not `door.rs`: that module is the agent session's door, the forwarder program and its routes file.)

use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The file in the handoff folder that holds the door's address and key.
pub const KEY_FILE: &str = "studio-door.json";

/// The events the door publishes: the three the manager owns. `jawata://quit-requested` is the tray's and is not here.
pub const MANAGER_EVENTS: [&str; 3] =
    ["jawata://settings-changed", "jawata://editor-prompts-changed", "jawata://brain-login-failed"];

/// What the door can call: names to functions, supplied by the caller.
pub trait CallTable: Send + Sync {
    /// The names this table serves.
    fn names(&self) -> Vec<String>;
    /// Calls `name` with the page's arguments; `None` for a name the table does not serve.
    fn call(&self, name: &str, args: serde_json::Value) -> Option<Result<serde_json::Value, String>>;
}

/// One event as a subscriber receives it.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamEvent {
    pub event: String,
    pub payload: serde_json::Value,
}

/// The one stream of events: whoever subscribes receives what is published after.
pub struct EventStream {
    subscribers: Mutex<Vec<Sender<StreamEvent>>>,
}

impl EventStream {
    pub fn new() -> Self {
        Self { subscribers: Mutex::new(Vec::new()) }
    }

    /// Hands the event to every subscriber when it is one of [`MANAGER_EVENTS`]; answers whether it was published.
    pub fn publish(&self, event: &str, payload: serde_json::Value) -> bool {
        if !MANAGER_EVENTS.contains(&event) {
            return false;
        }
        let mut subscribers = self.subscribers.lock().expect("the subscribers");
        subscribers.retain(|subscriber| subscriber.send(StreamEvent { event: event.to_string(), payload: payload.clone() }).is_ok());
        true
    }

    /// A receiver of what is published from now on.
    pub fn subscribe(&self) -> Receiver<StreamEvent> {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.subscribers.lock().expect("the subscribers").push(sender);
        receiver
    }
}

/// The stream of the running studio.
pub fn events() -> &'static Arc<EventStream> {
    static EVENTS: OnceLock<Arc<EventStream>> = OnceLock::new();
    EVENTS.get_or_init(|| Arc::new(EventStream::new()))
}

/// What the door answers to one request.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// A status and a JSON body.
    Json(u16, serde_json::Value),
    /// The request is for the event stream and is allowed.
    Events,
}

/// Decides one request from what the request carries, so the refusals are held without a socket.
pub fn decide(
    peer: Option<IpAddr>,
    authorization: Option<&str>,
    method: &str,
    path: &str,
    body: &[u8],
    key: &str,
    table: &dyn CallTable,
) -> Outcome {
    let refuse = |status: u16, text: &str| Outcome::Json(status, serde_json::json!({ "error": text }));
    if !peer.is_some_and(is_loopback) {
        return refuse(403, "only a program on this machine may use the door");
    }
    let given = authorization.and_then(|value| value.strip_prefix("Bearer "));
    if !given.is_some_and(|given| same_text(given.as_bytes(), key.as_bytes())) {
        return refuse(401, "the key is missing or wrong");
    }
    let path = path.split('?').next().unwrap_or("");
    if method == "GET" && path == "/events" {
        return Outcome::Events;
    }
    let Some(name) = path.strip_prefix("/call/").filter(|_| method == "POST") else {
        return refuse(404, "no such route");
    };
    if !table.names().iter().any(|served| served == name) {
        return refuse(404, "no such call");
    }
    let args = if body.iter().all(u8::is_ascii_whitespace) {
        serde_json::json!({})
    } else {
        match serde_json::from_slice(body) {
            Ok(args) => args,
            Err(_) => return refuse(400, "the body is not JSON"),
        }
    };
    match table.call(name, args) {
        None => refuse(404, "no such call"),
        Some(Ok(value)) => Outcome::Json(200, serde_json::json!({ "ok": value })),
        Some(Err(text)) => Outcome::Json(200, serde_json::json!({ "err": text })),
    }
}

/// Whether the peer is on this machine: the loopback of either family, or a v6 address that carries a loopback v4 one.
fn is_loopback(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
    }
}

/// Compares two texts without stopping at the first difference, so the time it takes says nothing of the key.
fn same_text(a: &[u8], b: &[u8]) -> bool {
    let mut difference = a.len() ^ b.len();
    for index in 0..a.len().max(b.len()) {
        difference |= usize::from(a.get(index).copied().unwrap_or(0) ^ b.get(index).copied().unwrap_or(0));
    }
    difference == 0
}

/// 32 random bytes as 64 hex digits.
fn new_key() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::getrandom(&mut bytes).map_err(|e| format!("the door could not get random bytes: {e}"))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Writes `{url, key}` to `<dir>/studio-door.json` atomically, readable by its owner only, over any file of that name.
fn write_key_file(dir: &Path, address: SocketAddr, key: &str) -> Result<(), String> {
    use std::sync::atomic::AtomicU64;
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    std::fs::create_dir_all(dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    let target = dir.join(KEY_FILE);
    let temp = dir.join(format!(".{KEY_FILE}.tmp-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    let text = serde_json::json!({ "url": format!("http://{address}"), "key": key }).to_string();
    let written = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("could not write {}: {e}", temp.display()));
    }
    if let Err(e) = std::fs::rename(&temp, &target) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("could not place {}: {e}", target.display()));
    }
    Ok(())
}

/// Writes the event stream on a raw connection: the answer's head, `: open`, then each event as `event:` and `data:`
/// lines, and a comment every 15 seconds. Every piece is flushed as it is written, so no padding is needed. The body
/// ends when the connection closes; it ends too when the stop flag is set, when a write fails (the client went away)
/// or when the sender is disconnected.
fn write_stream(
    mut connection: Box<dyn std::io::Write + Send>,
    receiver: Receiver<StreamEvent>,
    stop: Arc<AtomicBool>,
) -> std::io::Result<()> {
    connection.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
    )?;
    connection.write_all(b": open\n\n")?;
    connection.flush()?;
    let mut quiet_seconds = 0u32;
    loop {
        match receiver.recv_timeout(Duration::from_secs(1)) {
            Ok(event) => {
                quiet_seconds = 0;
                connection.write_all(format!("event: {}\ndata: {}\n\n", event.event, event.payload).as_bytes())?;
                connection.flush()?;
            }
            Err(RecvTimeoutError::Timeout) => {
                if stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                quiet_seconds += 1;
                if quiet_seconds >= 15 {
                    quiet_seconds = 0;
                    connection.write_all(b": keep-alive\n\n")?;
                    connection.flush()?;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}

fn header(name: &str, value: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("a header of plain text")
}

/// The most a call's body may be.
const MAX_BODY: u64 = 8 * 1024 * 1024;

/// Answers one request: decides it, then writes the answer.
fn serve(mut request: tiny_http::Request, key: &str, table: &dyn CallTable, events: &EventStream, stop: Arc<AtomicBool>) {
    use std::io::Read;
    let peer = request.remote_addr().map(|address| address.ip());
    let authorization = request.headers().iter().find(|h| h.field.equiv("Authorization")).map(|h| h.value.as_str().to_string());
    let method = request.method().as_str().to_string();
    let path = request.url().to_string();
    let mut body = Vec::new();
    if method == "POST" {
        let _ = request.as_reader().take(MAX_BODY).read_to_end(&mut body);
    }
    let outcome = decide(peer, authorization.as_deref(), &method, &path, &body, key, table);
    let _ = match outcome {
        Outcome::Json(status, value) => request.respond(
            tiny_http::Response::from_string(value.to_string())
                .with_status_code(status)
                .with_header(header("Content-Type", "application/json")),
        ),
        Outcome::Events => {
            // subscribed before the response is sent, so an event published once the client has its answer is not lost
            let receiver = events.subscribe();
            let connection = request.into_writer();
            write_stream(connection, receiver, stop)
        }
    };
}

/// A running door.
pub struct Door {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
}

impl Door {
    /// Starts the door on `bind`, which must be a loopback address, and writes its address and key into `handoff_dir`.
    pub fn start(
        bind: SocketAddr,
        handoff_dir: &Path,
        table: Arc<dyn CallTable>,
        events: Arc<EventStream>,
    ) -> Result<Door, String> {
        if !is_loopback(bind.ip()) {
            return Err(format!("the door binds the loopback only, not {}", bind.ip()));
        }
        let key = new_key()?;
        let listener = std::net::TcpListener::bind(bind).map_err(|e| format!("the door could not bind {bind}: {e}"))?;
        let address = listener.local_addr().map_err(|e| format!("the door has no address: {e}"))?;
        let server = tiny_http::Server::from_listener(listener, None).map_err(|e| format!("the door could not listen: {e}"))?;
        write_key_file(handoff_dir, address, &key)?;
        let stop = Arc::new(AtomicBool::new(false));
        let accepting = stop.clone();
        let key: Arc<str> = Arc::from(key);
        std::thread::Builder::new()
            .name("studio-door".to_string())
            .spawn(move || {
                while !accepting.load(Ordering::SeqCst) {
                    match server.recv_timeout(Duration::from_millis(100)) {
                        Ok(Some(request)) => {
                            let (key, table, events, stop) = (key.clone(), table.clone(), events.clone(), accepting.clone());
                            let _ = std::thread::Builder::new()
                                .name("studio-door-request".to_string())
                                .spawn(move || serve(request, &key, &*table, &events, stop));
                        }
                        Ok(None) => {}
                        Err(_) => break,
                    }
                }
            })
            .map_err(|e| format!("the door could not start its thread: {e}"))?;
        Ok(Door { address, stop })
    }

    /// The address the door is bound to.
    pub fn address(&self) -> SocketAddr {
        self.address
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Starts the studio's own door in `setup`: port chosen by the operating system, the key in the real handoff folder, no
/// call served yet. A door that cannot start is logged (never with its key) and does not stop the studio.
pub fn start_in_setup<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    use tauri::Manager;
    let folder = crate::editor_launch::handoff_dir(&app.state::<crate::AppState>().manager_service.studio_config_dir());
    let bind = SocketAddr::from(([127, 0, 0, 1], 0));
    match Door::start(bind, &folder, Arc::new(crate::door_calls::app_table(app.clone())), events().clone()) {
        Ok(door) => {
            crate::studio_log::say(&format!("the studio's door listens on {}", door.address()));
            app.manage(door);
        }
        Err(e) => crate::studio_log::say(&format!("the studio's door did not start: {e}")),
    }
}

/// Emits `event` to the pages of the application, and publishes it on the door's stream when it is one the manager owns.
pub fn publish_to_pages<R: tauri::Runtime>(app: &tauri::AppHandle<R>, event: &str, payload: serde_json::Value) {
    use tauri::Emitter;
    let _ = app.emit(event, payload.clone());
    events().publish(event, payload);
}

/// The key with its last character replaced by 0, or by 1 when that character already is 0: never the key, and the key's length.
#[cfg(test)]
pub(crate) fn wrong_key_of(key: &str) -> String {
    let last = if key.ends_with('0') { '1' } else { '0' };
    format!("{}{}", &key[..key.len() - 1], last)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn a_wrong_key_never_equals_the_key_whatever_its_last_digit() {
        for key in [
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde0",
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        ] {
            let wrong = wrong_key_of(key);
            assert_ne!(wrong, key);
            assert_eq!(wrong.len(), key.len());
        }
    }

    /// A table of two entries and no other name; it remembers how often it was called.
    struct FakeTable {
        calls: Mutex<Vec<(String, serde_json::Value)>>,
    }

    impl FakeTable {
        fn new() -> Arc<Self> {
            Arc::new(Self { calls: Mutex::new(Vec::new()) })
        }
        fn called(&self) -> usize {
            self.calls.lock().unwrap().len()
        }
    }

    impl CallTable for FakeTable {
        fn names(&self) -> Vec<String> {
            vec!["fine".to_string(), "broken".to_string()]
        }
        fn call(&self, name: &str, args: serde_json::Value) -> Option<Result<serde_json::Value, String>> {
            match name {
                "fine" => {
                    self.calls.lock().unwrap().push((name.to_string(), args.clone()));
                    Some(Ok(serde_json::json!({ "heard": args })))
                }
                "broken" => {
                    self.calls.lock().unwrap().push((name.to_string(), args));
                    Some(Err("it broke".to_string()))
                }
                _ => None,
            }
        }
    }

    /// A temporary handoff folder, unique by process and test, removed when the test ends.
    struct TempFolder(std::path::PathBuf);

    impl TempFolder {
        fn new(test: &str) -> Self {
            let path = std::env::temp_dir().join(format!("jawata-door-{}-{test}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn loopback_any_port() -> SocketAddr {
        "127.0.0.1:0".parse().unwrap()
    }

    fn start(folder: &TempFolder, table: Arc<dyn CallTable>, stream: Arc<EventStream>) -> Door {
        Door::start(loopback_any_port(), folder.path(), table, stream).expect("the door starts on the loopback")
    }

    /// The url and the key the door wrote.
    fn written(folder: &TempFolder) -> (String, String) {
        let text = std::fs::read_to_string(folder.path().join(KEY_FILE)).expect("the key file");
        let value: serde_json::Value = serde_json::from_str(&text).expect("the key file is JSON");
        (value["url"].as_str().unwrap().to_string(), value["key"].as_str().unwrap().to_string())
    }

    fn client() -> reqwest::blocking::Client {
        reqwest::blocking::Client::builder().no_proxy().timeout(std::time::Duration::from_secs(10)).build().unwrap()
    }

    #[test]
    fn door_start_refuses_a_bind_address_that_is_not_loopback() {
        let folder = TempFolder::new("bind");
        for bind in ["0.0.0.0:0", "10.0.0.5:0", "[::]:0"] {
            let refused = Door::start(bind.parse().unwrap(), folder.path(), FakeTable::new(), Arc::new(EventStream::new()));
            assert!(refused.is_err(), "{bind} is not a loopback address and must be refused");
        }
        assert!(!folder.path().join(KEY_FILE).exists(), "a refused start writes no key file");

        let accepted = Door::start(loopback_any_port(), folder.path(), FakeTable::new(), Arc::new(EventStream::new()));
        let door = accepted.expect("127.0.0.1:0 is accepted");
        assert!(door.address().ip().is_loopback());
        assert_ne!(door.address().port(), 0, "the operating system chose a port");
    }

    #[test]
    fn door_writes_its_address_and_key_into_the_handoff_folder() {
        let folder = TempFolder::new("keyfile");
        std::fs::create_dir_all(folder.path()).unwrap();
        let handoff = folder.path().join("abc123.json");
        std::fs::write(&handoff, "{\"state\":\"ready\"}").unwrap();

        let first = start(&folder, FakeTable::new(), Arc::new(EventStream::new()));
        let (url, key) = written(&folder);
        assert_eq!(url, format!("http://127.0.0.1:{}", first.address().port()));
        assert_eq!(key.len(), 64, "32 random bytes as hex");
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(folder.path().join(KEY_FILE)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "readable by its owner only");
        }

        let second = start(&folder, FakeTable::new(), Arc::new(EventStream::new()));
        let (second_url, second_key) = written(&folder);
        assert_eq!(second_url, format!("http://127.0.0.1:{}", second.address().port()));
        assert_ne!(second_key, key, "a start overwrites the file with a key of its own");
        assert_eq!(std::fs::read_to_string(&handoff).unwrap(), "{\"state\":\"ready\"}", "a handoff file is left alone");
    }

    #[test]
    fn door_refuses_a_call_without_the_key() {
        let folder = TempFolder::new("nokey");
        let table = FakeTable::new();
        let door = start(&folder, table.clone(), Arc::new(EventStream::new()));
        let (url, _key) = written(&folder);

        let answer = client().post(format!("{url}/call/fine")).body("{}").send().expect("an answer");

        assert_eq!(answer.status().as_u16(), 401);
        assert_eq!(table.called(), 0, "the table was not asked");
        drop(door);
    }

    #[test]
    fn door_refuses_a_call_with_a_wrong_key() {
        let folder = TempFolder::new("wrongkey");
        let table = FakeTable::new();
        let door = start(&folder, table.clone(), Arc::new(EventStream::new()));
        let (url, key) = written(&folder);
        let wrong = super::wrong_key_of(&key);

        let answer = client().post(format!("{url}/call/fine")).bearer_auth(wrong).body("{}").send().expect("an answer");

        assert_eq!(answer.status().as_u16(), 401);
        assert_eq!(table.called(), 0, "the table was not asked");
        drop(door);
    }

    #[test]
    fn door_answers_a_call_with_the_key() {
        let folder = TempFolder::new("answers");
        let table = FakeTable::new();
        let door = start(&folder, table.clone(), Arc::new(EventStream::new()));
        let (url, key) = written(&folder);

        let fine = client().post(format!("{url}/call/fine")).bearer_auth(&key).body("{\"projectId\":\"p1\",\"n\":[1,2]}").send().unwrap();
        assert_eq!(fine.status().as_u16(), 200);
        let fine: serde_json::Value = fine.json().unwrap();
        assert_eq!(fine, serde_json::json!({ "ok": { "heard": { "projectId": "p1", "n": [1, 2] } } }));

        let broken = client().post(format!("{url}/call/broken")).bearer_auth(&key).body("{}").send().unwrap();
        assert_eq!(broken.status().as_u16(), 200);
        let broken: serde_json::Value = broken.json().unwrap();
        assert_eq!(broken, serde_json::json!({ "err": "it broke" }));

        let unknown = client().post(format!("{url}/call/nothing")).bearer_auth(&key).body("{}").send().unwrap();
        assert_eq!(unknown.status().as_u16(), 404);
        assert_eq!(table.called(), 2, "the unknown name reached no entry");
        drop(door);
    }

    #[test]
    fn door_refuses_a_peer_that_is_not_loopback() {
        let table = FakeTable::new();
        let bearer = format!("Bearer {KEY}");
        for peer in ["10.0.0.5", "::ffff:10.0.0.5"] {
            let outcome = decide(Some(peer.parse().unwrap()), Some(&bearer), "POST", "/call/fine", b"{}", KEY, &*table);
            assert!(matches!(outcome, Outcome::Json(403, _)), "{peer} must be refused: {outcome:?}");
        }
        assert_eq!(table.called(), 0, "a refused peer reached no entry");
        let nobody = decide(None, Some(&bearer), "POST", "/call/fine", b"{}", KEY, &*table);
        assert!(matches!(nobody, Outcome::Json(403, _)), "a peer nobody knows is refused: {nobody:?}");

        for peer in ["127.0.0.1", "::1"] {
            let outcome = decide(Some(peer.parse().unwrap()), Some(&bearer), "POST", "/call/fine", b"{}", KEY, &*table);
            assert!(matches!(outcome, Outcome::Json(200, _)), "{peer} is served: {outcome:?}");
        }
        assert_eq!(table.called(), 2);
    }

    #[test]
    fn door_stream_carries_the_three_manager_events() {
        let stream = Arc::new(EventStream::new());
        let heard = stream.subscribe();
        for event in MANAGER_EVENTS {
            assert!(stream.publish(event, serde_json::json!({ "of": event })), "{event} is published");
        }
        let got: Vec<StreamEvent> = heard.try_iter().collect();
        assert_eq!(got.len(), 3);
        for (event, got) in MANAGER_EVENTS.iter().zip(&got) {
            assert_eq!(got.event, *event);
            assert_eq!(got.payload, serde_json::json!({ "of": event }));
        }

        let folder = TempFolder::new("stream");
        let door = start(&folder, FakeTable::new(), stream.clone());
        let (url, key) = written(&folder);
        let without = client().get(format!("{url}/events")).send().unwrap();
        assert_eq!(without.status().as_u16(), 401, "the stream needs the key as a call does");

        let answer = client().get(format!("{url}/events")).bearer_auth(&key).send().unwrap();
        assert_eq!(answer.status().as_u16(), 200);
        let mut lines = std::io::BufReader::new(answer).lines();
        stream.publish("jawata://settings-changed", serde_json::json!({ "n": 1 }));
        let mut seen = Vec::new();
        while let Some(Ok(line)) = lines.next() {
            if line.starts_with("event:") || line.starts_with("data:") {
                seen.push(line);
            }
            if seen.len() == 2 {
                break;
            }
        }
        assert_eq!(seen, vec!["event: jawata://settings-changed".to_string(), "data: {\"n\":1}".to_string()]);
        drop(door);
    }

    #[test]
    fn door_stream_delivers_one_event_without_padding() {
        let stream = Arc::new(EventStream::new());
        let folder = TempFolder::new("stream-unpadded");
        let door = start(&folder, FakeTable::new(), stream.clone());
        let (url, key) = written(&folder);
        let address = url.trim_start_matches("http://").to_string();
        let mut socket = std::net::TcpStream::connect(&address).expect("the door accepts a connection");
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .expect("a read timeout is set");
        let request = format!(
            "GET /events HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {key}\r\nConnection: close\r\n\r\n"
        );
        std::io::Write::write_all(&mut socket, request.as_bytes()).expect("the request is sent");

        let mut received: Vec<u8> = Vec::new();
        let mut one = [0u8; 1];
        while !received.ends_with(b"\r\n\r\n") {
            match std::io::Read::read(&mut socket, &mut one) {
                Ok(1) => received.push(one[0]),
                Ok(_) => panic!("the door closed after {} bytes before its head ended", received.len()),
                Err(error) => panic!("the head did not arrive: {error}; {} bytes had been read", received.len()),
            }
        }
        assert!(
            String::from_utf8_lossy(&received).starts_with("HTTP/1.1 200"),
            "the answer is a 200 stream: {}",
            String::from_utf8_lossy(&received)
        );

        stream.publish("jawata://settings-changed", serde_json::json!({ "n": 1 }));
        let started = std::time::Instant::now();
        let data_line_end = loop {
            match std::io::Read::read(&mut socket, &mut one) {
                Ok(1) => {
                    received.push(one[0]);
                    if one[0] == b'\n' && String::from_utf8_lossy(&received).contains("data: {\"n\":1}") {
                        break received.len();
                    }
                }
                Ok(_) => panic!("the door closed after {} bytes before the event arrived", received.len()),
                Err(error) => panic!(
                    "no event within 3 seconds of its publish: {error}; {} bytes had been read",
                    received.len()
                ),
            }
        };
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "the event arrives within 3 seconds of its publish"
        );
        assert!(
            data_line_end < 2048,
            "the stream carried {data_line_end} bytes from the start of the response up to the end of the event's data line; the limit is 2048"
        );
        drop(door);
    }

    #[test]
    fn door_stream_never_carries_quit_requested() {
        let stream = EventStream::new();
        let heard = stream.subscribe();
        assert!(!stream.publish("jawata://quit-requested", serde_json::Value::Null));
        assert!(heard.try_recv().is_err(), "a subscriber received nothing");

        // and the function of lib.rs that emits it, run over a mock app, publishes nothing to the studio's own stream
        #[cfg(not(windows))]
        {
            use crate::manager_service::engine_switch_fixture::EngineSwitch;
            use tauri::Manager;
            let mut fixture = EngineSwitch::new("door-quit-requested");
            let app = tauri::test::mock_app();
            app.manage(crate::AppState { manager_service: fixture.take_service() });
            let on_the_studio_stream = events().subscribe();
            crate::emit_quit_prompt_event(app.handle(), "tray");
            let published: Vec<String> = on_the_studio_stream.try_iter().map(|e| e.event).collect();
            assert!(!published.iter().any(|e| e == "jawata://quit-requested"), "the tray's event is not on the stream: {published:?}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn door_publish_to_pages_emits_to_the_page_and_the_stream() {
        use tauri::Listener;
        let app = tauri::test::mock_app();
        let page = Arc::new(AtomicUsize::new(0));
        let counter = page.clone();
        app.handle().listen("jawata://settings-changed", move |_event| {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        let heard = events().subscribe();

        publish_to_pages(app.handle(), "jawata://settings-changed", serde_json::Value::Null);
        publish_to_pages(app.handle(), "jawata://quit-requested", serde_json::json!({ "source": "test" }));

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while page.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
            std::thread::yield_now();
        }
        assert_eq!(page.load(Ordering::SeqCst), 1, "the page's listener heard settings-changed once");
        let on_stream: Vec<String> = heard.try_iter().map(|e| e.event).collect();
        assert!(on_stream.iter().any(|e| e == "jawata://settings-changed"), "the stream carried it: {on_stream:?}");
        assert!(!on_stream.iter().any(|e| e == "jawata://quit-requested"), "quit-requested never reaches the stream: {on_stream:?}");
    }

    #[test]
    fn door_emit_sites_are_routed() {
        let lib = include_str!("lib.rs");
        let editor = include_str!("editor_launch.rs");
        let host = include_str!("tauri_host.rs");
        // the three emits of settings-changed in lib.rs go through the door's function; the tray's quit-requested stays a plain emit
        assert_eq!(lib.matches("studio_door::publish_to_pages(").count(), 3, "the three sites of lib.rs");
        assert!(!lib.contains(".emit(\"jawata://settings-changed\""), "no direct emit of settings-changed is left in lib.rs");
        assert!(lib.contains(".emit(\"jawata://quit-requested\""), "the tray's emit of quit-requested stays a plain emit");
        assert!(!lib.contains("publish_to_pages(app_handle, \"jawata://quit-requested\""), "and is not routed");
        // editor_launch.rs: the prompts event and settings-changed
        assert_eq!(editor.matches("studio_door::publish_to_pages(").count(), 2, "the two sites of editor_launch.rs");
        assert!(!editor.contains(".emit(PROMPTS_CHANGED_EVENT"), "no direct emit of the prompts event is left");
        assert!(!editor.contains(".emit(\"jawata://settings-changed\""), "no direct emit of settings-changed is left in editor_launch.rs");
        // the host's emit carries brain-login-failed
        assert_eq!(host.matches("studio_door::publish_to_pages(").count(), 1, "the host's emit");
        assert!(!host.contains("self.app.emit("), "the host no longer emits straight to Tauri");
    }

    #[test]
    fn door_setup_starts_the_door() {
        let lib = include_str!("lib.rs");
        let setup = lib.split(concat!(".setup(move |app", "| {")).nth(1).expect("the setup closure");
        let host = setup.find("set_host(").expect("the manager is given its host in setup");
        let door = setup.find("studio_door::start_in_setup(").expect("setup starts the door");
        assert!(host < door, "the door starts after the manager's host is set");
    }
}
