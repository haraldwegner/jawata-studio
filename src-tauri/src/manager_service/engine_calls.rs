//! What the studio's commands ask of the engines, as methods of the manager: each reads the manager's own list of
//! engines and does what the command did on its thread, so a command is one line and a test needs no window.

use super::{EngineVersionRow, KnowledgeWorkspaceStatus, ManagerService, ResolutionStatus};

impl ManagerService {
    /// What each workspace's engine knows, for the Memory view. Blocking: up to five seconds of HTTP per engine.
    pub fn knowledge_status_view(&self) -> Vec<KnowledgeWorkspaceStatus> {
        Self::knowledge_status_for(&self.knowledge_servers())
    }

    /// The three lists of the engine's permission file, read from the file each time.
    pub fn permissions_view(&self) -> Result<crate::permissions::Permissions, String> {
        let file = super::engine_permission_file(&self.knowledge_servers())?;
        crate::permissions::read(&file)
    }

    /// Saves the three lists into the engine's permission file and answers what the file holds now.
    pub fn permissions_save(
        &self,
        allow: &[String],
        deny: &[String],
        environment: &[String],
        shell_without_hooks: &str,
    ) -> Result<crate::permissions::Permissions, String> {
        let file = super::engine_permission_file(&self.knowledge_servers())?;
        crate::permissions::save(&file, allow, deny, environment, shell_without_hooks)
    }

    /// How each workspace's engine resolves names. Blocking, like [`Self::knowledge_status_view`].
    pub fn resolution_status_view(&self) -> Vec<ResolutionStatus> {
        super::resolution_status_for(&self.knowledge_servers())
    }

    /// One verb of the experience store, asked of the engine of `workspace`; an unknown workspace is refused by name.
    pub fn experience_verb_in(
        &self,
        workspace: &str,
        kind: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        Self::experience_verb_on(&self.find_knowledge_server(workspace)?, kind, args)
    }

    /// Which of the named brains this machine has, as the engine's check reads them.
    pub fn brains_status_view(&self, ids: &[String]) -> Result<Vec<crate::brains::BrainStatus>, String> {
        super::engine_brain_status(&self.knowledge_servers(), ids)
    }

    /// The version each workspace's engine reports about itself, from the latest reading the engine-reading thread
    /// kept: no engine is asked here.
    pub fn engine_versions_view(&self) -> Vec<EngineVersionRow> {
        self.version_rows_of_engines()
    }

    /// One test run through a brain, as the engine runs it.
    pub fn brain_probe_view(&self, brain: &str, model: Option<&str>) -> Result<crate::brains::ProbeResult, String> {
        super::engine_brain_probe(&self.knowledge_servers(), brain, model)
    }

    /// The model names a conversation brain's own session offers, from the engine's one catalogue; none when the
    /// catalogue does not list the brain.
    pub fn conversation_models_view(&self, brain: &str) -> Result<Vec<String>, String> {
        let answer = super::engine_models(&self.knowledge_servers(), Some(brain), 60)?;
        Ok(answer.into_iter().find(|(id, _)| id == brain).map(|(_, models)| models).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manager_service::engine_switch_fixture::EngineSwitch;

    const NO_ENGINE: &str = "no jawata engine is running to ask; start the jawata studio's engine, then open this section again";
    const NO_ENGINE_PAGE: &str = "no jawata engine is running to ask; start the jawata studio's engine, then open this page again";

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

    /// How many files lie under `dir`, at any depth.
    fn files_under(dir: &std::path::Path) -> usize {
        std::fs::read_dir(dir)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| {
                        let path = entry.path();
                        if path.is_dir() { files_under(&path) } else { 1 }
                    })
                    .sum()
            })
            .unwrap_or(0)
    }

    #[test]
    fn engine_call_knowledge_status_answers_one_row_for_the_workspace() {
        let fixture = EngineSwitch::new("engine-call-knowledge");

        let rows = fixture.service().knowledge_status_view();

        assert_eq!(rows.len(), 1, "one workspace, one row");
        assert_eq!(rows[0].workspace, "alpha-ws");
        assert!(!rows[0].reachable, "nothing listens on the engine's port");
        assert!(rows[0].error.is_some(), "and the row says why");
    }

    #[test]
    fn engine_call_resolution_status_answers_one_row_naming_the_workspace() {
        let fixture = EngineSwitch::new("engine-call-resolution");

        let rows = fixture.service().resolution_status_view();

        assert_eq!(rows.len(), 1, "one workspace, one row");
        assert_eq!(rows[0].workspace, "alpha-ws");
        assert!(!rows[0].reachable, "nothing listens on the engine's port");
    }

    #[test]
    fn engine_call_engine_versions_names_the_workspace() {
        let fixture = EngineSwitch::new("engine-call-versions");

        let rows = fixture.service().engine_versions_view();

        assert_eq!(rows.len(), 1, "one workspace, one row");
        assert_eq!(rows[0].workspace, "alpha-ws");
    }

    #[test]
    fn engine_call_experience_verb_names_an_unknown_workspace() {
        let fixture = EngineSwitch::new("engine-call-verb");
        let service = fixture.service();

        let unknown = service.experience_verb_in("no-such-workspace", "x", serde_json::Value::Null).err();
        assert_eq!(unknown.as_deref(), Some("no resident for workspace 'no-such-workspace'"));

        let known = service.experience_verb_in("alpha-ws", "x", serde_json::Value::Null).err();
        assert!(known.is_some(), "the engine is not running, so the verb is refused");
        assert_ne!(known.as_deref(), Some("no resident for workspace 'alpha-ws'"), "alpha-ws is a known workspace");
    }

    #[test]
    fn engine_call_permissions_view_answers_no_engine_without_a_workspace() {
        let (service, _dir) = sandboxed_service("engine-call-permissions-none");

        assert_eq!(service.permissions_view().err().as_deref(), Some(NO_ENGINE));
    }

    #[test]
    fn engine_call_permissions_view_asks_the_workspace_engine() {
        let fixture = EngineSwitch::new("engine-call-permissions");

        let got = fixture.service().permissions_view().err();

        assert!(got.is_some(), "the engine is not running, so nothing is read");
        assert_ne!(got.as_deref(), Some(NO_ENGINE), "the workspace's engine is asked, not reported as absent");
    }

    #[test]
    fn engine_call_permissions_save_answers_no_engine_without_a_workspace() {
        let (service, _dir) = sandboxed_service("engine-call-save-none");

        assert_eq!(service.permissions_save(&[], &[], &[], "").err().as_deref(), Some(NO_ENGINE));
    }

    #[test]
    fn engine_call_permissions_save_asks_the_workspace_engine_and_writes_no_file() {
        let fixture = EngineSwitch::new("engine-call-save");
        let before = files_under(fixture.dir());

        let got = fixture.service().permissions_save(&[], &[], &[], "").err();

        assert!(got.is_some(), "the engine is not running, so nothing is saved");
        assert_ne!(got.as_deref(), Some(NO_ENGINE), "the workspace's engine is asked, not reported as absent");
        assert_eq!(files_under(fixture.dir()), before, "no permission file is written into the scratch folder");
    }

    #[test]
    fn engine_call_brains_status_asks_the_workspace_engine() {
        let fixture = EngineSwitch::new("engine-call-brains");

        let got = fixture.service().brains_status_view(&["claude".to_string()]).err();

        assert!(got.is_some(), "the engine is not running, so the brains are not read");
        assert_ne!(got.as_deref(), Some(NO_ENGINE_PAGE), "the workspace's engine is asked, not reported as absent");
    }

    #[test]
    fn engine_call_brains_status_answers_no_engine_page_without_a_workspace() {
        let (service, _dir) = sandboxed_service("engine-call-brains-none");

        assert_eq!(service.brains_status_view(&["claude".to_string()]).err().as_deref(), Some(NO_ENGINE_PAGE));
    }

    #[test]
    fn engine_call_brain_probe_asks_the_workspace_engine() {
        let fixture = EngineSwitch::new("engine-call-probe");

        assert!(fixture.service().brain_probe_view("claude", None).is_err());
    }

    #[test]
    fn engine_call_brain_probe_answers_no_engine_page_without_a_workspace() {
        let (service, _dir) = sandboxed_service("engine-call-probe-none");

        assert_eq!(service.brain_probe_view("claude", None).err().as_deref(), Some(NO_ENGINE_PAGE));
    }

    #[test]
    fn engine_call_conversation_models_asks_the_workspace_engine() {
        let fixture = EngineSwitch::new("engine-call-models");

        assert!(fixture.service().conversation_models_view("claude").is_err());
    }

    #[test]
    fn engine_call_conversation_models_answers_no_engine_page_without_a_workspace() {
        let (service, _dir) = sandboxed_service("engine-call-models-none");

        assert_eq!(service.conversation_models_view("claude").err().as_deref(), Some(NO_ENGINE_PAGE));
    }
}
