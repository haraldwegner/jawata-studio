//! The port through which the manager object asks its host to do things only a host can do: tell an open
//! window that something changed, switch autostart at the operating system, hide the window and leave.
//!
//! The manager knows no window system. Its host implements this trait; a test implements it with
//! [`RecordingHost`], which writes each call down.

/// What the manager asks of its host. The first host given to the manager is the one it keeps.
pub trait ManagerHost: Send + Sync {
    /// Tell the open window that `event` happened, with `payload`.
    fn emit(&self, event: &str, payload: serde_json::Value);
    /// Switch the start of the application at the person's login on or off.
    fn set_autostart(&self, enabled: bool) -> Result<(), String>;
    /// Hide the main window; the application keeps running.
    fn hide_main_window(&self) -> Result<(), String>;
    /// Leave the application with `code`.
    fn exit(&self, code: i32);
    /// Run `job` on a background thread with the manager, and name it `name` in the record of the host.
    fn start_in_background(&self, name: &str, job: Box<dyn FnOnce(&crate::manager_service::ManagerService) + Send + 'static>);
}

/// A host that writes every call down, one line per call, for the tests of the manager.
#[cfg(test)]
pub struct RecordingHost {
    calls: std::sync::Mutex<Vec<String>>,
}

#[cfg(test)]
impl RecordingHost {
    pub fn new() -> Self {
        Self { calls: std::sync::Mutex::new(Vec::new()) }
    }

    /// The calls so far, oldest first: `emit <event> <payload>`, `set_autostart <true|false>`,
    /// `hide_main_window`, `exit <code>`.
    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().expect("the call record").clone()
    }

    fn record(&self, line: String) {
        self.calls.lock().expect("the call record").push(line);
    }
}

#[cfg(test)]
impl ManagerHost for RecordingHost {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        self.record(format!("emit {event} {payload}"));
    }

    fn set_autostart(&self, enabled: bool) -> Result<(), String> {
        self.record(format!("set_autostart {enabled}"));
        Ok(())
    }

    fn hide_main_window(&self) -> Result<(), String> {
        self.record("hide_main_window".to_string());
        Ok(())
    }

    fn exit(&self, code: i32) {
        self.record(format!("exit {code}"));
    }

    fn start_in_background(&self, name: &str, _job: Box<dyn FnOnce(&crate::manager_service::ManagerService) + Send + 'static>) {
        self.record(format!("background {name}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager_service::ManagerService;
    use std::sync::Arc;

    /// A manager over a scratch folder, given no host.
    fn service_without_host(label: &str) -> (ManagerService, crate::testdir::TestDir) {
        let dir = crate::testdir::TestDir::new(label);
        let store = crate::config::ConfigStore::over(&dir);
        let paths = store.paths();
        let service = ManagerService::new(
            store,
            crate::release_manager::ReleaseManager::new().expect("http clients"),
            crate::runtime_manager::RuntimeManager::new(paths),
        );
        (service, dir)
    }

    #[test]
    fn host_port_without_a_host_does_nothing() {
        let (service, _dir) = service_without_host("host-port-none");

        service.announce("jawata://settings-changed", serde_json::Value::Null);

        assert!(service.host().is_none(), "no host was given, so none is held");
    }

    #[test]
    fn host_port_announce_reaches_the_host() {
        let (service, _dir) = service_without_host("host-port-reaches");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        service.announce("jawata://settings-changed", serde_json::Value::Null);

        assert_eq!(host.calls(), vec!["emit jawata://settings-changed null".to_string()]);
    }

    #[test]
    fn host_port_keeps_the_first_host() {
        let (service, _dir) = service_without_host("host-port-first");
        let first = Arc::new(RecordingHost::new());
        let second = Arc::new(RecordingHost::new());
        service.set_host(first.clone());
        service.set_host(second.clone());

        service.announce("jawata://settings-changed", serde_json::Value::Null);

        assert_eq!(first.calls(), vec!["emit jawata://settings-changed null".to_string()]);
        assert!(second.calls().is_empty(), "the second host must never be called");
    }
}
