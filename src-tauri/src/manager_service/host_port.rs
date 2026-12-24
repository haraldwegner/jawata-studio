//! The manager's side of the host port: it holds the host it was given and hands events to it.

use super::ManagerService;

impl ManagerService {
    /// Gives the manager its host. The first host wins; a second call changes nothing.
    pub fn set_host(&self, host: std::sync::Arc<dyn crate::manager_host::ManagerHost>) {
        let _ = self.host.set(host);
    }

    /// Hands `event` to the host when there is one; does nothing when there is none.
    pub(crate) fn announce(&self, event: &str, payload: serde_json::Value) {
        if let Some(host) = self.host() {
            host.emit(event, payload);
        }
    }

    /// The host the manager holds, if it was given one.
    pub(crate) fn host(&self) -> Option<&std::sync::Arc<dyn crate::manager_host::ManagerHost>> {
        self.host.get()
    }
}
