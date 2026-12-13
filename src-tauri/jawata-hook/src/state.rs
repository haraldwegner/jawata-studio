//! `state` — the one folder the hook keeps its own state in.
//!
//! 28i R1.1 F5: the hook used to build `~/.claude/jawata-studio/...` itself in a dozen places. It holds no path of its own now: the
//! deploy writes the folder as `state_dir` into `hook_config.json` beside every hook program, and every module that keeps state takes
//! a [`StateDir`]. The type is what makes this safe: a function that wants one cannot be handed a plain home folder.
//!
//! No config, or a config with no `state_dir` (an older deploy), means the hook keeps NO state, and it does not fall back to any path.

use crate::config::HookConfig;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The hooks' state folder: where every file the hook keeps for itself lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateDir(PathBuf);

impl StateDir {
    pub fn new(path: impl Into<PathBuf>) -> StateDir {
        StateDir(path.into())
    }

    /// The folder itself.
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// `name` under the state folder.
    pub fn join(&self, name: impl AsRef<Path>) -> PathBuf {
        self.0.join(name)
    }
}

impl HookConfig {
    /// The state folder the deploy named; None when the config names none or a blank one.
    pub fn state_dir(&self) -> Option<StateDir> {
        self.state_dir
            .as_deref()
            .map(str::trim)
            .filter(|folder| !folder.is_empty())
            .map(StateDir::new)
    }
}

/// The state folder of this process: read from the config beside the running program, once. None when that config cannot be loaded or
/// names no `state_dir`: the hook then keeps no state.
pub fn current() -> Option<StateDir> {
    static HELD: OnceLock<Option<StateDir>> = OnceLock::new();
    HELD.get_or_init(|| crate::config::load().ok().and_then(|config| config.state_dir())).clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    fn config_text(extra: &str) -> HookConfig {
        let text = format!(r#"{{"url":"http://127.0.0.1:8800/mcp","token":"t","client":"claude-code"{extra}}}"#);
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn a_config_with_a_state_dir_reads_it() {
        let config = config_text(r#","state_dir":"/tmp/s""#);
        assert_eq!(Some(StateDir::new("/tmp/s")), config.state_dir());
    }

    #[test]
    fn a_config_without_a_state_dir_has_none() {
        assert_eq!(None, config_text("").state_dir());
    }

    #[test]
    fn a_blank_state_dir_is_none() {
        assert_eq!(None, config_text(r#","state_dir":"  ""#).state_dir());
    }

    #[test]
    fn join_puts_a_name_under_the_state_folder() {
        let dir = TestDir::new("jawata-hook-state-join");
        let state = StateDir::new(dir.to_path_buf());
        assert_eq!(dir.join("x"), state.join("x"));
    }

    #[test]
    fn current_is_none_when_no_config_sits_beside_the_test_program() {
        assert_eq!(None, current());
    }
}
