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
    /// True when the store is a shared one or a directory: the quit dialog then offers compact and quit.
    pub store_compactable: bool,
}

/// What a person chose in the quit dialog.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuitAction {
    Cancel,
    HideToTray,
    StopAndQuit,
    Quit,
    /// Stops the services, compacts the experience store in the engine's own process, then quits.
    CompactAndQuit,
    /// Cancels a compaction that runs; the store file stays as it was.
    CancelCompaction,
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
            store_compactable: self.store_compactable(),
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
            QuitAction::CompactAndQuit => {
                if self.has_running_services() {
                    self.stop_all_runtimes()?;
                }
                if let Some(host) = self.host() {
                    host.start_in_background(
                        "compact-store",
                        Box::new(|service: &ManagerService| {
                            let _ = service.run_store_compaction("java");
                        }),
                    );
                }
                Ok(())
            }
            QuitAction::CancelCompaction => {
                crate::store_compaction::cancel_running();
                Ok(())
            }
        }
    }

    /// The store can be compacted when it is a shared store or a directory; the workspace and memory stores cannot.
    fn store_compactable(&self) -> bool {
        let mode = self.config_store.get_settings().experience_store_mode;
        mode == "shared" || std::path::Path::new(&mode).is_dir()
    }

    /// Runs the engine's `--compact-store` process with the properties the residents get and the engine jar the
    /// runtime manager starts a resident with. Each COMPACT line goes to the page on `jawata://store-compaction`;
    /// the end goes on `jawata://store-compaction-ended` with the exit code and the last line. Exit 0 leaves the
    /// studio; any other exit leaves it open. Answers the exit code.
    pub fn run_store_compaction(&self, java: &str) -> Result<i32, String> {
        let settings = self.config_store.get_settings();
        let props = super::knowledge_jvm_properties(&settings);
        let host = self.host().cloned();
        // A missing engine jar or a program that cannot start is announced as an ended run with exit 1, so the page
        // can show the error with Quit and Cancel; the studio does not quit.
        let started = self.resolve_probe_runtime(&settings).map(|resolved| resolved.jar_path).and_then(move |jar| {
            crate::store_compaction::StoreCompaction::start(java, &jar, &props, move |line: &str| {
                if let Some(host) = &host {
                    host.emit("jawata://store-compaction", serde_json::Value::String(line.to_string()));
                }
            })
        });
        let run = match started {
            Ok(run) => std::sync::Arc::new(run),
            Err(err) => {
                self.announce("jawata://store-compaction-ended", serde_json::json!({"exitCode": 1, "last": err.clone()}));
                return Err(err);
            }
        };
        crate::store_compaction::set_running(Some(run.clone()));
        let code = run.outcome();
        crate::store_compaction::set_running(None);
        let last = run.last_line().unwrap_or_default();
        self.announce("jawata://store-compaction-ended", serde_json::json!({"exitCode": code, "last": last}));
        if code == 0 {
            self.leave_application();
        }
        Ok(code)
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

    /// A manager over a scratch folder with an engine jar and a stand-in compaction program written in it, the
    /// program printing the given body. The jar is the runtime the manager is set to use.
    #[cfg(unix)]
    fn compaction_service(label: &str, body: &str) -> (ManagerService, crate::testdir::TestDir, String) {
        use std::os::unix::fs::PermissionsExt;
        let (service, dir) = sandboxed_service(label);
        let jar = dir.join("jawata.jar");
        std::fs::write(&jar, b"not really a jar").unwrap();
        let stand_in = dir.join("java.sh");
        std::fs::write(&stand_in, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut settings = service.config_store.get_settings();
        settings.global_runtime_source = crate::config::RuntimeSource::LocalJar { jar_path: jar.display().to_string() };
        service.config_store.write_settings(settings).unwrap();
        (service, dir, stand_in.display().to_string())
    }

    /// Each COMPACT line goes to the page in order, and exit 0 is the one exit that leaves the studio.
    #[cfg(unix)]
    #[test]
    fn host_action_compaction_announces_every_line_and_exit_zero_leaves() {
        let (service, _dir, java) = compaction_service(
            "host-action-compaction-zero",
            "echo 'COMPACT store /x 10 bytes'\necho 'COMPACT done: 10 -> 5 bytes in 1 s, 3 entries'\nexit 0",
        );
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let code = service.run_store_compaction(&java).expect("the stand-in runs");

        assert_eq!(code, 0);
        let calls = host.calls();
        assert_eq!(calls[0], "emit jawata://store-compaction \"COMPACT store /x 10 bytes\"");
        assert_eq!(calls[1], "emit jawata://store-compaction \"COMPACT done: 10 -> 5 bytes in 1 s, 3 entries\"");
        assert_eq!(calls.last().map(String::as_str), Some("exit 0"));
    }

    /// Exits 1 to 6 leave the studio open and name the exit code and the last line on the ended event.
    #[cfg(unix)]
    #[test]
    fn host_action_compaction_other_exits_leave_the_studio_open() {
        for code in 1..=6 {
            let (service, _dir, java) = compaction_service(
                &format!("host-action-compaction-exit-{code}"),
                &format!("echo 'COMPACT failed: {code}'\nexit {code}"),
            );
            let host = Arc::new(RecordingHost::new());
            service.set_host(host.clone());

            let answered = service.run_store_compaction(&java).expect("the stand-in runs");

            assert_eq!(answered, code);
            let calls = host.calls();
            assert!(!calls.iter().any(|c| c.starts_with("exit")), "exit {code} leaves the studio open: {calls:?}");
            let ended = format!("emit jawata://store-compaction-ended {{\"exitCode\":{code},\"last\":\"COMPACT failed: {code}\"}}");
            assert_eq!(calls.last(), Some(&ended), "the ended event names the code and the last line");
        }
    }

    /// Compact and quit with nothing running starts the compaction as a background job and does not exit.
    #[test]
    fn host_action_quit_compact_starts_the_job_and_does_not_exit() {
        let (service, _dir) = sandboxed_service("host-action-quit-compact");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let answered = service.perform_quit(QuitAction::CompactAndQuit);

        assert_eq!(answered, Ok(()));
        assert_eq!(host.calls(), vec!["background compact-store".to_string()]);
    }

    /// Cancel compaction with nothing running answers Ok and asks the host for nothing.
    #[test]
    fn host_action_quit_cancel_compaction_with_nothing_running_touches_nothing() {
        let (service, _dir) = sandboxed_service("host-action-quit-cancel-compaction");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let answered = service.perform_quit(QuitAction::CancelCompaction);

        assert_eq!(answered, Ok(()));
        assert!(host.calls().is_empty(), "nothing to cancel asks nothing: {:?}", host.calls());
    }

    /// A program path that does not exist announces the ended event with a non-zero exit and the error text, and the host records no exit.
    #[cfg(unix)]
    #[test]
    fn host_action_compaction_missing_program_announces_ended_with_the_error() {
        let (service, _dir, _java) = compaction_service("host-action-compaction-missing", "exit 0");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let err = service.run_store_compaction("/no/such/java-for-fix4").expect_err("a missing program is an error");

        let calls = host.calls();
        assert!(!calls.iter().any(|c| c.starts_with("exit")), "the host records no exit: {calls:?}");
        let ended = calls.last().cloned().unwrap_or_default();
        assert!(ended.starts_with("emit jawata://store-compaction-ended"), "the ended event is announced: {calls:?}");
        assert!(ended.contains("\"exitCode\":1"), "a non-zero exit code: {ended}");
        assert!(ended.contains(&err), "the error text is the last line: {ended} / {err}");
    }

    /// A manager with no engine jar installed announces the ended event with a non-zero exit and does not quit.
    #[test]
    fn host_action_compaction_without_engine_jar_announces_ended() {
        let (service, _dir) = sandboxed_service("host-action-compaction-no-jar");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());

        let err = service.run_store_compaction("java").expect_err("no engine jar is an error");

        let calls = host.calls();
        assert!(!calls.iter().any(|c| c.starts_with("exit")), "the host records no exit: {calls:?}");
        let ended = calls.last().cloned().unwrap_or_default();
        assert!(ended.starts_with("emit jawata://store-compaction-ended"), "the ended event is announced: {calls:?}");
        assert!(ended.contains("\"exitCode\":1"), "a non-zero exit code: {ended}");
        assert!(ended.contains(&err), "the error text is the last line: {ended} / {err}");
    }

    /// The shared store and a directory are compactable; the workspace and memory stores are not.
    #[test]
    fn host_action_quit_prompt_context_store_compactable_follows_the_mode() {
        let (service, dir) = sandboxed_service("host-action-quit-compactable");
        let mut settings = service.config_store.get_settings();
        let folder = dir.join("store-folder");
        std::fs::create_dir_all(&folder).unwrap();
        let cases = [
            ("shared".to_string(), true),
            (folder.display().to_string(), true),
            ("workspace".to_string(), false),
            ("memory".to_string(), false),
        ];
        for (mode, expected) in cases {
            settings.experience_store_mode = mode.clone();
            service.config_store.write_settings(settings.clone()).unwrap();
            assert_eq!(service.quit_prompt_context().store_compactable, expected, "mode {mode}");
        }
    }

    /// Compact and quit with a recorded running resident stops it, and only then starts the compaction job.
    #[cfg(unix)]
    #[test]
    fn host_action_quit_compact_stops_the_running_resident_before_the_job() {
        let (service, dir, _java) = compaction_service("host-action-quit-compact-stops", "exit 0");
        let host = Arc::new(RecordingHost::new());
        service.set_host(host.clone());
        let project = service
            .add_project(crate::config::AddProjectInput {
                name: "alpha".into(),
                project_path: dir.join("alpha").display().to_string(),
                workspace_name: "alpha-ws".into(),
            })
            .expect("a project");
        let reference = service.resolve_runtime_reference(&project).expect("a reference");
        let resident = std::process::Command::new("sleep").arg("30").spawn().expect("sleep");
        service.runtime_manager.record_owned_for_test(&reference.workspace_name, resident);
        assert!(service.has_running_services(), "the recorded resident is running");

        let answered = service.perform_quit(QuitAction::CompactAndQuit);

        assert_eq!(answered, Ok(()));
        assert!(!service.has_running_services(), "the resident is stopped when the quit returns");
        assert_eq!(host.calls(), vec!["background compact-store".to_string()]);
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
