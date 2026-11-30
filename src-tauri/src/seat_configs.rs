//! Named seat configurations (28h D58 (d), his words of 2026-11-27: *"This is just studio config. There is no change on running
//! hires."*): every role's agent program, model and replacement size, stored under a name. Picking a name stores its choices the way
//! choosing them one by one does; the next hire reads them.

#[cfg(test)]
use crate::testdir::TestDir;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::seat_settings::{SeatRow, SeatSettings};

/// Beside the seats and the settings, dot-named, never written by `materialize_seats`.
pub const CONFIGS_FILE: &str = ".configurations.json";

/// One role's stored choice.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RoleChoice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brain: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<String>,
}

/// The saved configurations, and which one was last saved or picked.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Configurations {
    #[serde(default)]
    pub current: Option<String>,
    #[serde(default)]
    pub configurations: BTreeMap<String, BTreeMap<String, RoleChoice>>,
}

impl Configurations {
    /// An absent file is no configurations; an unreadable one is an error, never an empty list that the next save would write over it.
    pub fn load(seats_dir: &Path) -> Result<Self, String> {
        let path = seats_dir.join(CONFIGS_FILE);
        if !path.exists() {
            return Ok(Self::default());
        }
        let body = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        serde_json::from_str(&body).map_err(|e| format!("{} is not readable: {e}", path.display()))
    }

    /// Written beside and renamed over, so a reader sees the old file or the new one.
    fn save(&self, seats_dir: &Path) -> Result<(), String> {
        let path = seats_dir.join(CONFIGS_FILE);
        let next = seats_dir.join(format!("{CONFIGS_FILE}.next"));
        let body = serde_json::to_string_pretty(self).map_err(|e| format!("cannot serialize configurations: {e}"))?;
        fs::write(&next, body).map_err(|e| format!("cannot write {}: {e}", next.display()))?;
        fs::rename(&next, &path).map_err(|e| format!("cannot write {}: {e}", path.display()))
    }
}

fn choice(row: &SeatRow) -> RoleChoice {
    let brain = (!row.brain.is_empty()).then(|| row.brain.clone());
    RoleChoice { model: brain.as_ref().and(row.model.clone()), brain, limit: row.limit.clone() }
}

/// Stores the choices the page shows under `name`; an existing name is overwritten.
pub fn save_as(seats_dir: &Path, name: &str, rows: &[SeatRow]) -> Result<(), String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("a configuration needs a name".to_string());
    }
    let mut stored = Configurations::load(seats_dir)?;
    stored.configurations.insert(name.to_string(), rows.iter().map(|row| (row.name.clone(), choice(row))).collect());
    stored.current = Some(name.to_string());
    stored.save(seats_dir)
}

/// One role's agent program and model as the engine stores them: (role, program, model).
pub type EngineChoice = (String, String, Option<String>);

/// Stores the named configuration's choices in one engine call, so a hire started meanwhile reads either the old set or the new one.
/// `current` is what the engine holds now: a role the configuration never knew keeps it, and a role the configuration holds with no agent
/// loses its choice. `replace` answers the roles the engine refused, as (role, reason); a refused role keeps its choice and is named in the
/// error, and the configuration is then not marked as the current one. A replace that fails changes nothing.
pub fn apply(
    seats_dir: &Path,
    name: &str,
    current: &HashMap<String, (String, Option<String>)>,
    replace: &mut dyn FnMut(&[EngineChoice]) -> Result<Vec<(String, String)>, String>,
) -> Result<(), String> {
    let mut stored = Configurations::load(seats_dir)?;
    let Some(roles) = stored.configurations.get(name).cloned() else {
        return Err(format!("no configuration named '{name}'"));
    };
    let mut settings = SeatSettings::load(seats_dir)?;
    let mut choices: Vec<EngineChoice> = roles
        .iter()
        .filter_map(|(seat, choice)| choice.brain.clone().map(|brain| (seat.clone(), brain, choice.model.clone())))
        .chain(
            current
                .iter()
                .filter(|(seat, _)| !roles.contains_key(*seat))
                .map(|(seat, (brain, model))| (seat.clone(), brain.clone(), model.clone())),
        )
        .collect();
    choices.sort();
    let refused = replace(&choices)?;
    for (seat, choice) in &roles {
        if refused.iter().any(|(name, _)| name == seat) {
            continue;
        }
        match &choice.brain {
            Some(brain) => settings.set_brain(seat, brain.clone(), choice.model.clone()),
            None => settings.clear_brain(seat),
        }
        settings.set_limit(seat, choice.limit.clone());
    }
    // Only the choices and limits are stored: the role files are written by the person's deploy and nothing else (28h-bugfixes
    // 1a.4), and no setting lives in a role text.
    settings.save(seats_dir)?;
    if !refused.is_empty() {
        let named: Vec<String> = refused.iter().map(|(seat, reason)| format!("{seat}: {reason}")).collect();
        return Err(format!("these roles kept their choice: {}", named.join("; ")));
    }
    stored.current = Some(name.to_string());
    stored.save(seats_dir)
}

/// What the page shows above the roles: the saved names, the current one, and whether the shown choices differ from it.
pub fn shown_state(seats_dir: &Path, rows: &[SeatRow]) -> Result<(Vec<String>, Option<String>, bool), String> {
    let stored = Configurations::load(seats_dir)?;
    let current = stored.current.filter(|name| stored.configurations.contains_key(name));
    let changed = current.as_ref().is_some_and(|name| {
        let roles = &stored.configurations[name];
        rows.iter().any(|row| roles.get(&row.name).is_some_and(|held| *held != choice(row)))
    });
    Ok((stored.configurations.into_keys().collect(), current, changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seat_settings::{change_seat, seats_view, SeatChange};

    fn seats(tag: &str) -> TestDir {
        let dir = TestDir::new(&format!("jw-seat-configs-{tag}"));
        crate::conductor::materialize_seats(&dir).unwrap();
        dir
    }

    /// The page's rows with the engine's stored choice filled in, as the studio's seats view does it.
    fn rows(dir: &Path, choices: &[(&str, &str, Option<&str>)]) -> Vec<SeatRow> {
        let mut rows = seats_view(dir).seats;
        for row in &mut rows {
            row.brain.clear();
            row.model = None;
            if let Some((_, brain, model)) = choices.iter().find(|(seat, ..)| *seat == row.name) {
                row.brain = brain.to_string();
                row.model = model.map(str::to_string);
            }
        }
        rows
    }

    fn row<'a>(rows: &'a [SeatRow], name: &str) -> &'a SeatRow {
        rows.iter().find(|r| r.name == name).unwrap()
    }

    #[test]
    fn a_picked_configuration_stores_every_roles_agent_model_and_size_again() {
        let dir = seats("pick");
        change_seat(&dir, "developer", SeatChange::Limit { value: "256k".into() }).unwrap();
        let week = [("developer", "claude-code", Some("haiku")), ("main", "claude-code", None)];
        save_as(&dir, "week", &rows(&dir, &week)).unwrap();
        change_seat(&dir, "developer", SeatChange::Limit { value: "768k".into() }).unwrap();
        save_as(&dir, "weekend", &rows(&dir, &[("developer", "cursor", Some("grok"))])).unwrap();

        let mut calls = 0;
        let mut stored = Vec::new();
        apply(&dir, "week", &HashMap::new(), &mut |choices| {
            calls += 1;
            stored = choices.to_vec();
            Ok(Vec::new())
        })
        .unwrap();

        assert_eq!(calls, 1, "a hire started during the pick would read a mix");
        assert_eq!(
            stored,
            vec![
                ("developer".to_string(), "claude-code".to_string(), Some("haiku".to_string())),
                ("main".to_string(), "claude-code".to_string(), None),
            ]
        );
        assert_eq!(row(&seats_view(&dir).seats, "developer").limit.as_deref(), Some("256k"));
        let (names, current, changed) = shown_state(&dir, &rows(&dir, &week)).unwrap();
        assert_eq!(names, vec!["week".to_string(), "weekend".to_string()]);
        assert_eq!(current.as_deref(), Some("week"));
        assert!(!changed);
    }

    #[test]
    fn a_choice_changed_after_picking_shows_as_changed() {
        let dir = seats("changed");
        let week = [("developer", "claude-code", Some("haiku"))];
        save_as(&dir, "week", &rows(&dir, &week)).unwrap();
        assert!(!shown_state(&dir, &rows(&dir, &week)).unwrap().2);
        assert!(shown_state(&dir, &rows(&dir, &[("developer", "claude-code", Some("opus"))])).unwrap().2);
        change_seat(&dir, "developer", SeatChange::Limit { value: "none".into() }).unwrap();
        assert!(shown_state(&dir, &rows(&dir, &week)).unwrap().2);
    }

    #[test]
    fn a_choice_the_engine_refuses_is_named_and_the_configuration_is_not_marked_picked() {
        let dir = seats("refused");
        let week = [("developer", "claude-code", Some("haiku")), ("pm", "claude-code", Some("gone"))];
        save_as(&dir, "week", &rows(&dir, &week)).unwrap();
        save_as(&dir, "other", &rows(&dir, &[])).unwrap();

        let error = apply(&dir, "week", &HashMap::new(), &mut |_| Ok(vec![("pm".to_string(), "no model called gone".to_string())]))
            .unwrap_err();

        assert!(error.contains("pm: no model called gone"), "{error}");
        assert_eq!(shown_state(&dir, &rows(&dir, &week)).unwrap().1.as_deref(), Some("other"));
    }

    #[test]
    fn a_role_with_no_choice_in_the_configuration_loses_its_own_and_a_role_it_never_knew_keeps_it() {
        let dir = seats("replaced");
        change_seat(&dir, "pm", SeatChange::Brain { brain: "cursor".into(), model: None }).unwrap();
        save_as(&dir, "week", &rows(&dir, &[("developer", "claude-code", Some("haiku"))])).unwrap();
        let current = HashMap::from([
            ("pm".to_string(), ("cursor".to_string(), None)),
            ("newer-role".to_string(), ("claude-code".to_string(), Some("opus".to_string()))),
        ]);

        let mut stored = Vec::new();
        apply(&dir, "week", &current, &mut |choices| {
            stored = choices.to_vec();
            Ok(Vec::new())
        })
        .unwrap();

        assert_eq!(
            stored,
            vec![
                ("developer".to_string(), "claude-code".to_string(), Some("haiku".to_string())),
                ("newer-role".to_string(), "claude-code".to_string(), Some("opus".to_string())),
            ]
        );
        assert_eq!(SeatSettings::load(&dir).unwrap().brain("pm"), None, "the studio still records the dropped choice");
    }

    #[test]
    fn a_replace_the_engine_did_not_answer_changes_nothing() {
        let dir = seats("unanswered");
        change_seat(&dir, "developer", SeatChange::Limit { value: "256k".into() }).unwrap();
        save_as(&dir, "week", &rows(&dir, &[("developer", "claude-code", Some("haiku"))])).unwrap();
        change_seat(&dir, "developer", SeatChange::Limit { value: "768k".into() }).unwrap();

        let error = apply(&dir, "week", &HashMap::new(), &mut |_| Err("no jawata engine is running".to_string())).unwrap_err();

        assert!(error.contains("no jawata engine"), "{error}");
        assert_eq!(SeatSettings::load(&dir).unwrap().limit("developer"), Some("768k"));
    }

    #[test]
    fn a_configuration_needs_a_name_and_picking_an_unknown_one_is_refused() {
        let dir = seats("names");
        assert!(save_as(&dir, "  ", &rows(&dir, &[])).unwrap_err().contains("name"));
        assert!(apply(&dir, "nobody", &HashMap::new(), &mut |_| Ok(Vec::new())).unwrap_err().contains("nobody"));
    }

    #[test]
    fn a_hired_role_shows_the_default_size_and_a_conversation_compacts_at_none_until_one_is_chosen() {
        let dir = seats("sizes");
        let view = seats_view(&dir).seats;
        assert_eq!(row(&view, "tester").limit.as_deref(), Some("512k"));
        // the developers hand over earlier (28h D58 (c)), by what their role file says
        assert_eq!(row(&view, "developer").limit.as_deref(), Some("256k"));
        // 28h-bugfixes D3: main and btw get a compaction size too, none until the person chooses one
        assert_eq!(row(&view, "main").limit.as_deref(), Some("none"));
        assert_eq!(row(&view, "btw").limit.as_deref(), Some("none"));
        change_seat(&dir, "main", SeatChange::Limit { value: "256k".into() }).unwrap();
        change_seat(&dir, "btw", SeatChange::Limit { value: "768k".into() }).unwrap();
        let view = seats_view(&dir).seats;
        assert_eq!(row(&view, "main").limit.as_deref(), Some("256k"), "main's size was not stored");
        assert_eq!(row(&view, "btw").limit.as_deref(), Some("768k"), "btw's size was not stored");
        let stored = std::fs::read_to_string(dir.join(crate::seat_settings::SETTINGS_FILE)).unwrap();
        let stored: serde_json::Value = serde_json::from_str(&stored).unwrap();
        assert_eq!(stored["seats"]["main"]["replace_at"], "256k", "the engine reads main's size from the settings file: {stored}");
        assert!(!std::fs::read_to_string(dir.join("main.md")).unwrap().contains("replace_at"), "the size was written into main's role text");
        assert!(change_seat(&dir, "developer", SeatChange::Limit { value: "128k".into() }).is_err());
    }
}
