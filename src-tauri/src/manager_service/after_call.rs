//! What a command does AFTER its call, as methods of the manager: asking the canary for a round, and telling the
//! window that the releases changed. Each is the order the command had, so a command is one line and a test needs no
//! window.

use super::{ManagerDashboard, ManagerService, RuntimeStatusRecord};

impl ManagerService {
    /// The fleet start, then a canary round asked for whatever the start answered.
    /// Blocks; must never be called from the main thread.
    pub fn start_all_runtimes_and_ask_canary(&self) -> Result<ManagerDashboard, String> {
        let started = self.start_all_runtimes();
        crate::request_canary_round();
        started
    }

    /// The fleet stop, then a canary round asked for whatever the stop answered.
    pub fn stop_all_runtimes_and_ask_canary(&self) -> Result<ManagerDashboard, String> {
        let stopped = self.stop_all_runtimes();
        crate::request_canary_round();
        stopped
    }

    /// The fleet reload, then a canary round asked for whatever the reload answered.
    /// Blocks; must never be called from the main thread.
    pub fn reload_all_runtimes_and_ask_canary(&self) -> Result<ManagerDashboard, String> {
        let reloaded = self.reload_all_runtimes();
        crate::request_canary_round();
        reloaded
    }

    /// One project's start, then a canary round asked for whatever the start answered.
    pub fn start_runtime_and_ask_canary(&self, project_id: &str) -> Result<RuntimeStatusRecord, String> {
        let started = self.start_runtime(project_id);
        crate::request_canary_round();
        started
    }

    /// A canary round asked for first, then the field status read.
    pub fn field_status_and_ask_canary(&self) -> crate::field_view::FieldStatus {
        crate::request_canary_round();
        self.field_status()
    }

    /// Tells the window that the releases changed when the check found a change; a failed check is written to the
    /// studio log as `{failure}: {error}` and announces nothing.
    pub(super) fn announce_release_outcome(&self, outcome: Result<bool, String>, failure: &str) {
        match outcome {
            Ok(true) => self.announce("jawata://settings-changed", serde_json::Value::Null),
            Ok(false) => {}
            Err(error) => crate::studio_log::say(&format!("{failure}: {error}")),
        }
    }

    /// The throttled release check that follows a stop or a reload, announced by its outcome.
    /// Blocks; must never be called from the main thread.
    pub fn check_for_newer_engine_now(&self) {
        self.announce_release_outcome(
            self.sync_releases_throttled(std::time::Duration::from_secs(600)),
            "release check after stop or reload failed",
        );
    }

    /// The release re-poll that follows a change of the release repository, announced by its outcome.
    /// Blocks; must never be called from the main thread.
    pub fn resync_releases_now(&self) {
        self.announce_release_outcome(self.sync_releases_now(), "release re-poll failed");
    }

    /// Asks the engine for the conversation models once, so the next ask finds them warm; the answer is dropped.
    pub fn warm_conversation_models(&self) {
        let servers = self.knowledge_servers();
        let _ = super::engine_models(&servers, None, 180);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager_host::RecordingHost;
    use std::sync::Arc;

    /// A manager over a scratch folder that knows no project and no workspace.
    fn sandboxed_service(label: &str) -> (ManagerService, crate::testdir::TestDir) {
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
    fn after_call_start_all_asks_the_canary_once() {
        let (service, _dir) = sandboxed_service("after-call-start-all");
        let (plain, _plain_dir) = sandboxed_service("after-call-start-all-plain");
        let before = crate::canary_requests_on_this_thread();

        let answered = service.start_all_runtimes_and_ask_canary();

        assert_eq!(crate::canary_requests_on_this_thread(), before + 1);
        assert_eq!(answered.is_ok(), plain.start_all_runtimes().is_ok());
    }

    #[test]
    fn after_call_stop_all_asks_the_canary_once() {
        let (service, _dir) = sandboxed_service("after-call-stop-all");
        let (plain, _plain_dir) = sandboxed_service("after-call-stop-all-plain");
        let before = crate::canary_requests_on_this_thread();

        let answered = service.stop_all_runtimes_and_ask_canary();

        assert_eq!(crate::canary_requests_on_this_thread(), before + 1);
        assert_eq!(answered.is_ok(), plain.stop_all_runtimes().is_ok());
    }

    #[test]
    fn after_call_reload_all_asks_the_canary_once() {
        let (service, _dir) = sandboxed_service("after-call-reload-all");
        let (plain, _plain_dir) = sandboxed_service("after-call-reload-all-plain");
        let before = crate::canary_requests_on_this_thread();

        let answered = service.reload_all_runtimes_and_ask_canary();

        assert_eq!(crate::canary_requests_on_this_thread(), before + 1);
        assert_eq!(answered.is_ok(), plain.reload_all_runtimes().is_ok());
    }

    #[test]
    fn after_call_start_runtime_asks_the_canary_once() {
        let (service, _dir) = sandboxed_service("after-call-start-runtime");
        assert!(service.start_runtime("no-such-project").is_err(), "the plain start refuses an unknown project");
        let before = crate::canary_requests_on_this_thread();

        let answered = service.start_runtime_and_ask_canary("no-such-project");

        assert_eq!(crate::canary_requests_on_this_thread(), before + 1);
        assert!(answered.is_err(), "the answer of the plain start is passed on");
    }

    #[test]
    fn after_call_field_status_asks_the_canary_once() {
        let (service, _dir) = sandboxed_service("after-call-field-status");
        let before = crate::canary_requests_on_this_thread();

        let _status = service.field_status_and_ask_canary();

        assert_eq!(crate::canary_requests_on_this_thread(), before + 1);
    }

    #[test]
    fn after_call_release_outcome_changed_announces_settings_changed() {
        let (service, _dir) = sandboxed_service("after-call-changed");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        service.announce_release_outcome(Ok(true), "x");

        assert_eq!(host.calls(), vec!["emit jawata://settings-changed null".to_string()]);
    }

    #[test]
    fn after_call_release_outcome_unchanged_announces_nothing() {
        let (service, _dir) = sandboxed_service("after-call-unchanged");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        service.announce_release_outcome(Ok(false), "x");

        assert!(host.calls().is_empty(), "nothing changed, so nothing is announced: {:?}", host.calls());
    }

    #[test]
    fn after_call_release_outcome_failed_announces_nothing() {
        let (service, _dir) = sandboxed_service("after-call-failed");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        service.announce_release_outcome(Err("boom".to_string()), "x");

        assert!(host.calls().is_empty(), "a failed check is logged, not announced: {:?}", host.calls());
    }
}
