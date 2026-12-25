//! The one place the manager's host port meets the window system: `TauriHost` does what the manager asks of its
//! host with the application handle it wraps.

use crate::manager_host::ManagerHost;
use tauri::Manager;

/// The host of the manager inside the running application.
pub struct TauriHost<R: tauri::Runtime> {
    app: tauri::AppHandle<R>,
}

impl<R: tauri::Runtime> TauriHost<R> {
    pub fn new(app: tauri::AppHandle<R>) -> Self {
        Self { app }
    }
}

impl<R: tauri::Runtime> ManagerHost for TauriHost<R> {
    fn emit(&self, event: &str, payload: serde_json::Value) {
        // an event nobody hears is not an error, as with every emit of the application
        crate::studio_door::publish_to_pages(&self.app, event, payload);
    }

    fn set_autostart(&self, enabled: bool) -> Result<(), String> {
        use tauri_plugin_autostart::ManagerExt;
        let autolaunch = self.app.autolaunch();
        if enabled {
            autolaunch.enable().map_err(|error| error.to_string())
        } else {
            autolaunch.disable().map_err(|error| error.to_string())
        }
    }

    fn hide_main_window(&self) -> Result<(), String> {
        let window = self
            .app
            .get_webview_window("main")
            .ok_or_else(|| "Main window not found".to_string())?;
        window.hide().map_err(|error| error.to_string())
    }

    fn exit(&self, code: i32) {
        self.app.exit(code);
    }

    /// Runs `job` on a thread of its own with the manager of the application state; `name` is not used by the window.
    fn start_in_background(&self, _name: &str, job: Box<dyn FnOnce(&crate::manager_service::ManagerService) + Send + 'static>) {
        crate::commands::in_background(self.app.clone(), move |manager| job(manager));
    }
}

// The window part is not started: the mock runtime stands in for it. Like the canary tests of lib.rs, this runs on
// Linux and macOS and not on Windows, where a mock app's event loop is not on the main thread.
#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use crate::manager_service::ManagerService;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tauri::Listener;

    #[test]
    fn tauri_host_emits_what_the_manager_announces() {
        let dir = crate::testdir::TestDir::new("tauri-host-emit");
        let store = crate::config::ConfigStore::over(&dir);
        let paths = store.paths();
        let service = ManagerService::new(
            store,
            crate::release_manager::ReleaseManager::new().expect("http clients"),
            crate::runtime_manager::RuntimeManager::new(paths),
        );
        let app = tauri::test::mock_app();
        let heard = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&heard);
        app.handle().listen("jawata://settings-changed", move |_event| {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        service.set_host(Arc::new(TauriHost::new(app.handle().clone())));

        service.announce("jawata://settings-changed", serde_json::Value::Null);

        assert_eq!(heard.load(Ordering::SeqCst), 1, "the listener on the handle must be called once");
    }

    #[test]
    fn host_follow_up_tauri_host_runs_the_job_with_the_manager_of_the_app_state() {
        let dir = crate::testdir::TestDir::new("tauri-host-background");
        let store = crate::config::ConfigStore::over(&dir);
        let paths = store.paths();
        let service = ManagerService::new(
            store,
            crate::release_manager::ReleaseManager::new().expect("http clients"),
            crate::runtime_manager::RuntimeManager::new(paths),
        );
        let app = tauri::test::mock_app();
        app.manage(crate::AppState { manager_service: service });
        let expected = std::ptr::from_ref(&app.state::<crate::AppState>().manager_service) as usize;
        let host = TauriHost::new(app.handle().clone());
        let (sent, seen) = std::sync::mpsc::channel::<usize>();

        host.start_in_background(
            "test-job",
            Box::new(move |manager: &ManagerService| {
                let _ = sent.send(std::ptr::from_ref(manager) as usize);
            }),
        );

        let got = seen.recv_timeout(std::time::Duration::from_secs(10)).expect("the job ran on a thread of its own");
        assert_eq!(got, expected, "the job sees the manager of the app state");
    }
}
