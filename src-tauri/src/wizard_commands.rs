//! The studio's Tauri commands of the wizard owners. Each answers the owner of the same name over the real machine
//! ([`crate::wizard_owners::RealMachine`]); the owners themselves name no Tauri item.

use crate::wizard_owners::{self, RealMachine};

/// The Java check, as `invoke` answers the wizard's `javaStatus` call.
#[tauri::command]
pub fn java_status() -> Result<serde_json::Value, String> {
    wizard_owners::java_status(&RealMachine)
}

/// The language verticals, as `invoke` answers the wizard's `languageVerticals` call.
#[tauri::command]
pub fn language_verticals() -> Result<serde_json::Value, String> {
    wizard_owners::language_verticals(&RealMachine)
}

/// The clangd check, as `invoke` answers the wizard's `clangdCheck` call. It checks only.
#[tauri::command]
pub fn clangd_check() -> Result<serde_json::Value, String> {
    wizard_owners::clangd_check(&RealMachine)
}

/// The studio's licence summary, as `invoke` answers the wizard's `licenseStatus` call. It reads no file at run time.
#[tauri::command]
pub fn license_status() -> Result<serde_json::Value, String> {
    wizard_owners::license_status()
}
