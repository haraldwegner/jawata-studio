//! The Permissions section of the Settings page (28h-bugfixes 1a, M1a): the one permission set, the engine's access policy file.
//!
//! The engine owns the file and names it in its health answer (`accessPolicy`); this module reads its three lists for the page and
//! writes back the lists the person changed, keeping every other key of the file (its `about` text, its `offered` record). The studio
//! keeps no copy of the values: each read goes to the file, and the engine reads the file on every call, so a saved change decides the
//! next call.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// The three lists the page shows and edits, and the file they are in.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    /// The engine's policy file, shown so the person knows which file this is.
    pub file: String,
    /// Places an agent may name.
    pub allow: Vec<String>,
    /// Places refused even inside an allowed one.
    pub deny: Vec<String>,
    /// Environment variables the engine's shell takes out before a command runs.
    pub environment: Vec<String>,
    /// Whether the chat asks before a shell command of an agent that runs without jawata's hooks: "ask" or "allow".
    pub shell_without_hooks: String,
}

/// Reads the three lists from `file`. A file that is missing or not a JSON object is an error in words, never an empty set: an empty
/// page would look like a policy that allows nothing.
pub fn read(file: &Path) -> Result<Permissions, String> {
    let root = object_of(file)?;
    Ok(Permissions {
        file: file.display().to_string(),
        allow: list(&root, "allow"),
        deny: list(&root, "deny"),
        environment: list(&root, "environment"),
        shell_without_hooks: shell_of(&root),
    })
}

/// "allow" when the file says so; a file without the key, or with any other value, reads as "ask".
fn shell_of(root: &serde_json::Value) -> String {
    match root.get("shellWithoutHooks").and_then(|value| value.as_str()) {
        Some("allow") => "allow".into(),
        _ => "ask".into(),
    }
}

/// The two choices the page offers; any other value is refused by name.
fn shell_value(value: &str) -> Result<String, String> {
    match value {
        "ask" | "allow" => Ok(value.to_string()),
        other => Err(format!("shellWithoutHooks: '{other}' is neither ask nor allow; choose ask or allow")),
    }
}

/// Writes the three lists into `file`, keeping every other key, after checking each entry; nothing is written when one is wrong.
pub fn save(file: &Path, allow: &[String], deny: &[String], environment: &[String], shell_without_hooks: &str) -> Result<Permissions, String> {
    let shell_without_hooks = shell_value(shell_without_hooks)?;
    let mut root = object_of(file)?;
    let allow = cleaned(allow);
    let deny = cleaned(deny);
    let environment = cleaned(environment);
    for (list, entries) in [("Allowed places", &allow), ("Refused places", &deny)] {
        if let Some(bad) = entries.iter().find(|entry| !is_place(entry)) {
            return Err(format!(
                "{list}: '{bad}' is not an absolute path; write it from / (or a drive letter), or begin it with ${{home}}, ${{temp}} or ${{workspace}}"
            ));
        }
    }
    if let Some(bad) = environment.iter().find(|name| !is_variable(name)) {
        return Err(format!(
            "Taken out of the shell: '{bad}' is not a variable name; use letters, digits and underscores, with a * at the start or the end"
        ));
    }
    let map = root.as_object_mut().expect("checked to be an object");
    map.insert("allow".into(), serde_json::json!(allow));
    map.insert("deny".into(), serde_json::json!(deny));
    map.insert("environment".into(), serde_json::json!(environment));
    map.insert("shellWithoutHooks".into(), serde_json::json!(shell_without_hooks));
    let text = serde_json::to_string_pretty(&root).map_err(|error| error.to_string())? + "\n";
    std::fs::write(file, text).map_err(|error| format!("{} could not be written: {error}", file.display()))?;
    read(file)
}

/// The policy file an engine health answer names, or why there is none.
pub fn file_of_health(data: &serde_json::Value) -> Result<PathBuf, String> {
    data.get("accessPolicy")
        .and_then(|value| value.as_str())
        .filter(|path| !path.trim().is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| "the running engine does not name its permission file; it is older than this studio, so update the engine".to_string())
}

fn object_of(file: &Path) -> Result<serde_json::Value, String> {
    let text = std::fs::read_to_string(file).map_err(|error| format!("{} could not be read: {error}", file.display()))?;
    let root: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| format!("{} is not valid JSON ({error}); every place is refused until it is mended", file.display()))?;
    if !root.is_object() {
        return Err(format!("{} is not a JSON object; every place is refused until it is mended", file.display()));
    }
    Ok(root)
}

fn list(root: &serde_json::Value, key: &str) -> Vec<String> {
    root.get(key)
        .and_then(|value| value.as_array())
        .map(|items| items.iter().filter_map(|item| item.as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

fn cleaned(entries: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for entry in entries.iter().map(|entry| entry.trim()).filter(|entry| !entry.is_empty()) {
        if !out.iter().any(|kept| kept == entry) {
            out.push(entry.to_string());
        }
    }
    out
}

fn is_place(entry: &str) -> bool {
    let bytes = entry.as_bytes();
    let drive = bytes.len() > 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && (bytes[2] == b'\\' || bytes[2] == b'/');
    entry.starts_with('/') || drive || ["${home}", "${temp}", "${workspace}"].iter().any(|variable| entry.starts_with(variable))
}

fn is_variable(name: &str) -> bool {
    let core = name.strip_prefix('*').unwrap_or(name);
    let core = core.strip_suffix('*').unwrap_or(core);
    !core.is_empty() && core.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(dir: &Path) -> PathBuf {
        let file = dir.join("access-policy.json");
        std::fs::write(
            &file,
            r#"{"about":"his file","allow":["${workspace}","/opt"],"deny":["${home}/.ssh"],"environment":["GITHUB_TOKEN"],"offered":["deny:${home}/.ssh"]}"#,
        )
        .unwrap();
        file
    }

    #[test]
    fn the_page_reads_the_three_lists_from_the_engines_file() {
        let dir = crate::testdir::TestDir::new("permissions-read");
        let file = policy(dir.as_ref());
        let read = read(&file).unwrap();
        assert_eq!(read.allow, vec!["${workspace}", "/opt"]);
        assert_eq!(read.deny, vec!["${home}/.ssh"]);
        assert_eq!(read.environment, vec!["GITHUB_TOKEN"]);
        assert_eq!(read.file, file.display().to_string());
    }

    #[test]
    fn a_save_writes_the_lists_and_keeps_every_other_key() {
        let dir = crate::testdir::TestDir::new("permissions-save");
        let file = policy(dir.as_ref());
        let saved = save(
            &file,
            &["${workspace}".into(), " /srv/data ".into(), "".into(), "/srv/data".into()],
            &[],
            &["GITHUB_TOKEN".into(), "*_SECRET".into()],
            "ask",
        )
        .unwrap();
        assert_eq!(saved.allow, vec!["${workspace}", "/srv/data"], "blank and repeated entries are dropped, spaces trimmed");
        assert!(saved.deny.is_empty());
        let on_disk: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(on_disk["about"], "his file");
        assert_eq!(on_disk["offered"], serde_json::json!(["deny:${home}/.ssh"]), "the record of offered defaults was lost");
        assert_eq!(on_disk["environment"], serde_json::json!(["GITHUB_TOKEN", "*_SECRET"]));
    }

    #[test]
    fn a_wrong_entry_is_refused_by_name_and_nothing_is_written() {
        let dir = crate::testdir::TestDir::new("permissions-refuse");
        let file = policy(dir.as_ref());
        let before = std::fs::read_to_string(&file).unwrap();
        let place = save(&file, &["relative/place".into()], &[], &[], "ask").unwrap_err();
        assert!(place.contains("'relative/place'"), "{place}");
        let name = save(&file, &["/opt".into()], &[], &["MY-TOKEN".into()], "ask").unwrap_err();
        assert!(name.contains("'MY-TOKEN'"), "{name}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "a refused save changed the file");
    }

    #[test]
    fn a_policy_without_the_shell_key_reads_ask() {
        let dir = crate::testdir::TestDir::new("permissions-shell-default");
        let file = policy(dir.as_ref());
        assert_eq!(read(&file).unwrap().shell_without_hooks, "ask", "a file without shellWithoutHooks must read as ask");
    }

    #[test]
    fn a_save_of_allow_writes_the_shell_key_and_keeps_the_other_keys() {
        let dir = crate::testdir::TestDir::new("permissions-shell-allow");
        let file = policy(dir.as_ref());
        let saved = save(&file, &["${workspace}".into()], &[], &[], "allow").unwrap();
        assert_eq!(saved.shell_without_hooks, "allow");
        let on_disk: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(on_disk["shellWithoutHooks"], "allow");
        assert_eq!(on_disk["about"], "his file", "the about text was lost");
        assert_eq!(on_disk["offered"], serde_json::json!(["deny:${home}/.ssh"]), "the record of offered defaults was lost");
    }

    #[test]
    fn a_shell_value_other_than_ask_or_allow_is_refused_and_nothing_is_written() {
        let dir = crate::testdir::TestDir::new("permissions-shell-refuse");
        let file = policy(dir.as_ref());
        let before = std::fs::read_to_string(&file).unwrap();
        let refused = save(&file, &["${workspace}".into()], &[], &[], "deny").unwrap_err();
        assert!(refused.contains("shellWithoutHooks") && refused.contains("'deny'"), "{refused}");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), before, "a refused shell value changed the file");
    }

    #[test]
    fn a_damaged_file_is_said_in_words_not_shown_empty() {
        let dir = crate::testdir::TestDir::new("permissions-damaged");
        let file = dir.join("access-policy.json");
        std::fs::write(&file, "{ not json").unwrap();
        assert!(read(&file).unwrap_err().contains("not valid JSON"));
        assert!(read(&dir.join("missing.json")).unwrap_err().contains("could not be read"));
    }

    #[test]
    fn the_file_is_the_one_the_engine_names() {
        assert_eq!(file_of_health(&serde_json::json!({"accessPolicy": "/d/access-policy.json"})).unwrap(), PathBuf::from("/d/access-policy.json"));
        assert!(file_of_health(&serde_json::json!({"version": "4.6.18"})).unwrap_err().contains("older than this studio"));
    }
}
