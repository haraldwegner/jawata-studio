//! What a command asks of the host window and of the system, as methods of the manager: switching autostart, the
//! quit dialog, connecting a brain, the editor's open questions. The window system is reached only through the
//! manager's host port, so a command is one line and a test needs no window.

use super::ManagerDashboard;
use super::ManagerService;
use serde::{Deserialize, Serialize};

/// What the quit dialog shows: how many services run, and whether the tray keeps the application alive.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuitPromptContext {
    pub running_services: usize,
    pub tray_enabled: bool,
}

/// What a person chose in the quit dialog.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuitAction {
    Cancel,
    HideToTray,
    StopAndQuit,
    Quit,
}

impl ManagerService {
    /// Sprint 14 (v0.14.0): toggles autostart-on-boot in one round-trip. Persists the new value AND has the host
    /// reconcile the system's autostart, so both ends agree before the dashboard is rebuilt for the caller.
    pub fn apply_autostart_on_boot(&self, enabled: bool) -> Result<ManagerDashboard, String> {
        self.set_autostart_on_boot(enabled)?;
        if let Some(host) = self.host() {
            host.set_autostart(enabled)?;
        }
        self.load_dashboard()
    }

    /// What the quit dialog shows.
    pub fn quit_prompt_context(&self) -> QuitPromptContext {
        QuitPromptContext {
            running_services: self.running_services_count(),
            tray_enabled: self.is_system_tray_enabled(),
        }
    }

    /// Does what a person chose in the quit dialog. A manager without a host has no window to hide and no
    /// application to leave.
    pub fn perform_quit(&self, action: QuitAction) -> Result<(), String> {
        match action {
            QuitAction::Cancel => Ok(()),
            QuitAction::HideToTray => match self.host() {
                Some(host) => host.hide_main_window(),
                None => Err("Main window not found".to_string()),
            },
            QuitAction::StopAndQuit => {
                if self.has_running_services() {
                    self.stop_all_runtimes()?;
                }
                self.leave_application();
                Ok(())
            }
            QuitAction::Quit => {
                // Sprint 16 (bugs.md #13): residents are manager-owned — no
                // quit path may orphan them. Best-effort: a stop failure is
                // logged by the service layer and never blocks the exit.
                if self.has_running_services() {
                    let _ = self.stop_all_runtimes();
                }
                self.leave_application();
                Ok(())
            }
        }
    }

    fn leave_application(&self) {
        if let Some(host) = self.host() {
            host.exit(0);
        }
    }

    /// Connects a brain that is not logged in: starts the login command the ENGINE names for it, which opens the
    /// browser. The studio does not pick the command itself (the roster is the engine's), and a brain the engine does
    /// not know is refused by name. Blocking: it asks the engine over HTTP.
    pub fn connect_brain(&self, brain: &str) -> Result<(), String> {
        let servers = self.knowledge_servers();
        let status = super::engine_brain_status(&servers, std::slice::from_ref(&brain.to_string()))?;
        let Some(found) = status.into_iter().next() else {
            return Err(format!("the engine does not know a brain called {brain}"));
        };
        let host = self.host().cloned();
        let label = brain.to_string();
        crate::brains::connect(&found.login_command, move |why| {
            if let Some(host) = host {
                host.emit("jawata://brain-login-failed", serde_json::json!({ "brain": label, "why": why }));
            }
        })
    }

    /// The questions that wait for an answer: a jawata workspace holds only some of an editor workspace's projects.
    pub fn editor_update_prompts(&self) -> Vec<crate::editor_launch::UpdatePrompt> {
        crate::editor_launch::book().list()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager_host::{ManagerHost, RecordingHost};
    use std::sync::Arc;

    /// A manager over a scratch folder that knows no workspace.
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

    /// A host whose system refuses autostart and which has no window to hide.
    struct FailingHost;

    impl ManagerHost for FailingHost {
        fn emit(&self, _event: &str, _payload: serde_json::Value) {}
        fn set_autostart(&self, _enabled: bool) -> Result<(), String> {
            Err("autostart refused".to_string())
        }
        fn hide_main_window(&self) -> Result<(), String> {
            Err("Main window not found".to_string())
        }
        fn exit(&self, _code: i32) {}
        fn start_in_background(&self, _name: &str, _job: Box<dyn FnOnce(&crate::manager_service::ManagerService) + Send + 'static>) {}
    }

    #[test]
    fn host_action_autostart_applies_to_host_and_returns_dashboard() {
        let (service, _dir) = sandboxed_service("host-action-autostart");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let dashboard = service.apply_autostart_on_boot(true).expect("the dashboard");

        assert_eq!(host.calls(), vec!["set_autostart true".to_string()]);
        assert!(dashboard.settings.autostart_on_boot, "the persisted setting is in the dashboard");
    }

    #[test]
    fn host_action_autostart_failure_names_the_host_error() {
        let (service, _dir) = sandboxed_service("host-action-autostart-fails");
        service.set_host(Arc::new(FailingHost));

        let answered = service.apply_autostart_on_boot(true);

        assert_eq!(answered.err(), Some("autostart refused".to_string()));
    }

    #[test]
    fn host_action_quit_prompt_context_counts_services_and_tray() {
        let (service, _dir) = sandboxed_service("host-action-quit-context");

        let context = service.quit_prompt_context();

        assert_eq!(context.running_services, service.running_services_count());
        assert_eq!(context.tray_enabled, service.is_system_tray_enabled());
    }

    #[test]
    fn host_action_quit_cancel_touches_nothing() {
        let (service, _dir) = sandboxed_service("host-action-quit-cancel");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let answered = service.perform_quit(QuitAction::Cancel);

        assert_eq!(answered, Ok(()));
        assert!(host.calls().is_empty(), "cancel asks nothing of the host: {:?}", host.calls());
    }

    #[test]
    fn host_action_quit_hide_to_tray_hides_main_window() {
        let (service, _dir) = sandboxed_service("host-action-quit-hide");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let answered = service.perform_quit(QuitAction::HideToTray);

        assert_eq!(answered, Ok(()));
        assert_eq!(host.calls(), vec!["hide_main_window".to_string()]);

        let (failing, _failing_dir) = sandboxed_service("host-action-quit-hide-fails");
        failing.set_host(Arc::new(FailingHost));
        assert_eq!(failing.perform_quit(QuitAction::HideToTray), Err("Main window not found".to_string()));
    }

    #[test]
    fn host_action_quit_exits_with_code_zero() {
        let (service, _dir) = sandboxed_service("host-action-quit-exit");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let answered = service.perform_quit(QuitAction::Quit);

        assert_eq!(answered, Ok(()));
        assert_eq!(host.calls(), vec!["exit 0".to_string()]);
    }

    /// The question put in the book comes back in the list the manager answers, found by its id.
    #[test]
    fn host_action_editor_update_prompts_lists_what_the_book_holds() {
        let (service, _dir) = sandboxed_service("host-action-editor-prompts");
        let id = "c4-studio-prompt-1";
        crate::editor_launch::book().put(crate::editor_launch::pending_for_test(id, "c4-workspace"));

        let listed = service.editor_update_prompts();
        let found = listed.iter().find(|p| p.id == id).cloned();
        crate::editor_launch::book().take(id);

        let found = found.expect("the question put in the book is listed");
        assert_eq!(found.workspace, "c4-workspace");
    }

    /// With no engine running, connecting a brain is refused by name, and the call returns at once.
    #[test]
    fn host_action_connect_brain_with_no_engine_says_so() {
        let (service, _dir) = sandboxed_service("host-action-connect-no-engine");

        let answered = service.connect_brain("claude-code");

        let text = answered.expect_err("with no engine the connect is refused");
        assert!(text.contains("no jawata engine"), "the refusal names the missing engine: {text}");
    }

    /// The two Tauri commands ask the manager, and the connect runs on a blocking thread: read from commands.rs.
    #[test]
    fn host_action_commands_ask_the_manager_and_connect_runs_off_the_main_thread() {
        let commands = include_str!("../commands.rs");

        let editor = commands
            .split("pub fn editor_update_prompts(")
            .nth(1)
            .expect("the editor_update_prompts command is in commands.rs");
        let editor_body = editor.split("\n}\n").next().expect("its body ends");
        assert!(editor_body.contains("manager_service.editor_update_prompts()"), "editor_update_prompts asks the manager: {editor_body}");

        let connect = commands
            .split("pub async fn brain_connect(")
            .nth(1)
            .expect("the brain_connect command is in commands.rs");
        let connect_body = connect.split("\n}\n").next().expect("its body ends");
        assert!(connect_body.contains("on_blocking_thread("), "brain_connect runs on a blocking thread: {connect_body}");
        assert!(connect_body.contains("connect_brain("), "brain_connect asks the manager to connect: {connect_body}");
    }
}
