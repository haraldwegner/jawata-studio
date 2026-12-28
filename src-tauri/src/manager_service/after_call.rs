//! What a command does AFTER its call, as methods of the manager: asking the canary for a round, and telling the
//! window that the releases changed. Each is the order the command had, so a command is one line and a test needs no
//! window.

use super::{DeployToAgentsInput, DeployToAgentsResult, ManagerDashboard, ManagerService, RuntimeStatusRecord, UpdateSettingsInput};

impl ManagerService {
    /// The fleet start, then a canary round asked for whatever the start answered.
    /// Blocks; must never be called from the main thread.
    pub fn start_all_runtimes_and_ask_canary(&self) -> Result<ManagerDashboard, String> {
        let started = self.start_all_runtimes();
        crate::request_canary_round();
        started
    }

    /// The start of the named workspaces (or the join of the one start running for them), then a canary round.
    /// Blocks; must never be called from the main thread.
    pub fn start_workspaces_and_ask_canary(&self, workspace_names: &[String]) -> Result<ManagerDashboard, String> {
        let started = self.start_workspaces(workspace_names);
        crate::request_canary_round();
        started
    }

    /// The fleet stop, then a canary round asked for whatever the stop answered, then the release check started in
    /// the background of the host.
    pub fn stop_all_runtimes_and_ask_canary(&self) -> Result<ManagerDashboard, String> {
        let stopped = self.stop_all_runtimes();
        crate::request_canary_round();
        self.hand_to_host_in_background("check_for_newer_engine_now", |manager| manager.check_for_newer_engine_now());
        stopped
    }

    /// The fleet reload, then a canary round asked for whatever the reload answered, then the release check started
    /// in the background of the host.
    /// Blocks; must never be called from the main thread.
    pub fn reload_all_runtimes_and_ask_canary(&self) -> Result<ManagerDashboard, String> {
        let reloaded = self.reload_all_runtimes();
        crate::request_canary_round();
        self.hand_to_host_in_background("check_for_newer_engine_now", |manager| manager.check_for_newer_engine_now());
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

    /// One project's stop, then the release check started in the background of the host; the stop's own answer is
    /// passed on unchanged.
    pub fn stop_runtime_and_check_for_newer_engine(&self, project_id: &str) -> Result<RuntimeStatusRecord, String> {
        let stopped = self.stop_runtime(project_id);
        self.hand_to_host_in_background("check_for_newer_engine_now", |manager| manager.check_for_newer_engine_now());
        stopped
    }

    /// The settings update, answering the dashboard; when the release repository changed, the re-poll is started in
    /// the background of the host.
    pub fn update_settings_and_resync(&self, input: UpdateSettingsInput) -> Result<ManagerDashboard, String> {
        let (dashboard, release_repo_changed) = self.update_settings(input)?;
        if release_repo_changed {
            self.hand_to_host_in_background("resync_releases_now", |manager| manager.resync_releases_now());
        }
        Ok(dashboard)
    }

    /// The deploy to the agents, answering its result; after an Ok deploy the warm-up of the conversation models is
    /// started in the background of the host.
    pub fn deploy_to_agents_and_warm(&self, input: DeployToAgentsInput) -> Result<DeployToAgentsResult, String> {
        let result = self.deploy_to_agents(input);
        if result.is_ok() {
            self.hand_to_host_in_background("warm_conversation_models", |manager| manager.warm_conversation_models());
        }
        result
    }

    /// The manager with `release_manager` in place of its own, for a test that needs a release host. Only the tests of the
    /// window's door call it; the release manager is the one the manager gets at its start.
    #[cfg(test)]
    pub(crate) fn with_release_manager_for_tests(mut self, release_manager: crate::release_manager::ReleaseManager) -> Self {
        self.release_manager = release_manager;
        self
    }

    /// Hands `job` to the held host to run in the background under `name`; with no host held, nothing runs.
    fn hand_to_host_in_background<F>(&self, name: &str, job: F)
    where
        F: FnOnce(&ManagerService) + Send + 'static,
    {
        if let Some(host) = self.host() {
            host.start_in_background(name, Box::new(job));
        }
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
    fn a_background_job_is_handed_to_the_held_host() {
        let (service, _dir) = sandboxed_service("background-handed");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        service.hand_to_host_in_background("check_for_newer_engine_now", |_manager| {});

        assert_eq!(host.calls(), vec!["background check_for_newer_engine_now".to_string()]);
    }

    #[test]
    fn a_background_job_with_no_host_held_does_nothing_and_does_not_fail() {
        let (service, _dir) = sandboxed_service("background-no-host");

        service.hand_to_host_in_background("check_for_newer_engine_now", |_manager| {});

        assert!(service.host().is_none(), "no host was given, so none is held");
    }

    #[test]
    fn host_follow_up_stop_all_records_the_release_check() {
        let (service, _dir) = sandboxed_service("host-follow-up-stop-all");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let _ = service.stop_all_runtimes_and_ask_canary();

        assert!(host.calls().contains(&"background check_for_newer_engine_now".to_string()), "the stop starts the release check: {:?}", host.calls());
    }

    #[test]
    fn host_follow_up_reload_all_records_the_release_check() {
        let (service, _dir) = sandboxed_service("host-follow-up-reload-all");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let _ = service.reload_all_runtimes_and_ask_canary();

        assert!(host.calls().contains(&"background check_for_newer_engine_now".to_string()), "the reload starts the release check: {:?}", host.calls());
    }

    #[test]
    fn host_follow_up_stop_runtime_records_the_release_check_and_keeps_its_answer() {
        let (service, _dir) = sandboxed_service("host-follow-up-stop-runtime");
        let (plain, _plain_dir) = sandboxed_service("host-follow-up-stop-runtime-plain");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let answered = service.stop_runtime_and_check_for_newer_engine("no-such-project");

        assert_eq!(answered.is_ok(), plain.stop_runtime("no-such-project").is_ok());
        assert!(host.calls().contains(&"background check_for_newer_engine_now".to_string()), "the stop starts the release check: {:?}", host.calls());
    }

    /// The settings input of the current settings, with the release repository set to `release_repo`.
    fn settings_input_with_release_repo(service: &ManagerService, release_repo: &str) -> UpdateSettingsInput {
        let mut value = serde_json::to_value(service.config_store.get_settings()).expect("the settings as json");
        value["releaseRepo"] = serde_json::Value::String(release_repo.to_string());
        serde_json::from_value(value).expect("the settings as an update input")
    }

    #[test]
    fn host_follow_up_update_settings_records_the_resync_when_the_release_repo_changed() {
        let (service, _dir) = sandboxed_service("host-follow-up-settings-changed");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());
        let input = settings_input_with_release_repo(&service, "example-owner/other-repo");

        let answered = service.update_settings_and_resync(input);

        assert!(answered.is_ok(), "the settings are saved and the dashboard is answered: {:?}", answered.err());
        assert!(host.calls().contains(&"background resync_releases_now".to_string()), "a changed release repository starts the re-poll: {:?}", host.calls());
    }

    #[test]
    fn host_follow_up_update_settings_records_nothing_when_the_release_repo_stays() {
        let (service, _dir) = sandboxed_service("host-follow-up-settings-same");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());
        let current = service.config_store.get_settings().release_repo;
        let input = settings_input_with_release_repo(&service, &current);

        let _ = service.update_settings_and_resync(input);

        assert!(!host.calls().iter().any(|call| call.starts_with("background")), "the same repository starts nothing: {:?}", host.calls());
    }

    #[test]
    fn host_follow_up_deploy_records_nothing_after_a_refused_deploy() {
        let (service, _dir) = sandboxed_service("host-follow-up-deploy-refused");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());
        let input = DeployToAgentsInput { mode: crate::manager_service::DeployMode::Deploy, target_clients: Some(vec!["claude".into()]) };

        let _ = service.deploy_to_agents_and_warm(input);

        assert!(!host.calls().iter().any(|call| call.starts_with("background")), "a deploy that is not Ok starts no warm-up: {:?}", host.calls());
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
