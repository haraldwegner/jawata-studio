//! The editing rules the studio writes as `editing-rules.json` beside `hook_config.json`.
//!
//! The hook reads them from the same folder instead of its own editor list and its own `.java` test. Each language
//! says whether its own editor is free or authoring-only, whether its own readers are free or go through jawata, and
//! whether the shell's writes to it are watched. An extension entry with a leading dot matches a path by suffix,
//! ignoring case; an entry without a leading dot matches nothing.

use std::path::Path;

/// The file the studio writes beside the hook's config.
pub const RULES_FILE: &str = "editing-rules.json";

/// The parsed rules. Every answer is read from the file; nothing here names a tool or an extension.
#[derive(Debug, Clone, Default)]
pub struct EditingRules {
    editors: Vec<String>,
    languages: Vec<Language>,
}

#[derive(Debug, Clone, Default)]
struct Language {
    extensions: Vec<String>,
    own_editor_authoring_only: bool,
    own_readers_through_jawata: bool,
    shell_writes_watched: bool,
}

/// Reads the text of a rules file. Every failure is a full sentence that names the file.
pub fn parse(text: &str) -> Result<EditingRules, String> {
    let value: serde_json::Value = serde_json::from_str(text).map_err(|e| refuse(&format!("is not JSON: {e}")))?;
    if value.get("version").and_then(|v| v.as_u64()) != Some(1) {
        return Err(refuse("has a version other than 1"));
    }
    let editors = value
        .get("editors")
        .and_then(|v| v.as_array())
        .ok_or_else(|| refuse("has no editors list"))?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let languages = value
        .get("languages")
        .and_then(|v| v.as_array())
        .ok_or_else(|| refuse("has no languages list"))?
        .iter()
        .map(language)
        .collect::<Result<Vec<_>, _>>()?;
    Ok(EditingRules { editors, languages })
}

fn language(value: &serde_json::Value) -> Result<Language, String> {
    let name = value
        .get("language")
        .and_then(|v| v.as_str())
        .ok_or_else(|| refuse("has a language with no name"))?;
    let extensions = value
        .get("extensions")
        .and_then(|v| v.as_array())
        .ok_or_else(|| refuse(&format!("has no extensions for the language {name}")))?
        .iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    Ok(Language {
        extensions,
        own_editor_authoring_only: rule(value, "ownEditor", "AUTHORING_ONLY", name)?,
        own_readers_through_jawata: rule(value, "ownReaders", "THROUGH_JAWATA", name)?,
        shell_writes_watched: value.get("shellWritesWatched").and_then(|v| v.as_bool()).unwrap_or(false),
    })
}

/// A rule field: the given word is true; FREE or an absent field is false; any other value refuses the file.
fn rule(value: &serde_json::Value, field: &str, word: &str, language: &str) -> Result<bool, String> {
    match value.get(field).and_then(|v| v.as_str()) {
        None | Some("FREE") => Ok(false),
        Some(v) if v == word => Ok(true),
        Some(other) => Err(refuse(&format!("has {other:?} as {field} for the language {language}"))),
    }
}

/// The sentence every refusal of the file ends with: the reason, then where the file comes from.
fn refuse(reason: &str) -> String {
    format!("{RULES_FILE} {reason}; the studio writes this file when it deploys the hooks")
}

/// A dot entry matches a path that ends with it, ignoring case. An entry without a dot matches nothing.
fn suffix_matches(entry: &str, path: &str) -> bool {
    entry.starts_with('.') && path.to_ascii_lowercase().ends_with(&entry.to_ascii_lowercase())
}

impl EditingRules {
    /// Whether the tool is one of the file's editors, ignoring case.
    pub fn is_editing_tool(&self, tool: &str) -> bool {
        self.editors.iter().any(|e| e.eq_ignore_ascii_case(tool))
    }

    /// Whether an authoring-only language's dot extension matches the path by suffix. Entries without a dot match nothing.
    pub fn edit_gated(&self, path: &str) -> bool {
        self.languages
            .iter()
            .any(|l| l.own_editor_authoring_only && l.extensions.iter().any(|e| suffix_matches(e, path)))
    }

    /// Whether a dot extension of a language whose readers go through jawata matches the path.
    pub fn read_gated_suffix(&self, path: &str) -> bool {
        self.languages
            .iter()
            .any(|l| l.own_readers_through_jawata && l.extensions.iter().any(|e| suffix_matches(e, path)))
    }

    /// Whether a dot extension of a language whose shell writes are watched matches the path.
    pub fn write_watched_suffix(&self, path: &str) -> bool {
        self.languages
            .iter()
            .any(|l| l.shell_writes_watched && l.extensions.iter().any(|e| suffix_matches(e, path)))
    }

    /// Whether a dot extension of a language whose readers go through jawata occurs in the text, ignoring case.
    pub fn read_gated_mentions(&self, text: &str) -> bool {
        let lower = text.to_ascii_lowercase();
        self.languages.iter().any(|l| {
            l.own_readers_through_jawata
                && l.extensions.iter().any(|e| e.starts_with('.') && lower.contains(&e.to_ascii_lowercase()))
        })
    }

    /// Whether a dot extension of a language whose shell writes are watched occurs in the text, ignoring case.
    pub fn write_watched_mentions(&self, text: &str) -> bool {
        let lower = text.to_ascii_lowercase();
        self.languages.iter().any(|l| {
            l.shell_writes_watched && l.extensions.iter().any(|e| e.starts_with('.') && lower.contains(&e.to_ascii_lowercase()))
        })
    }

    /// The ascending byte offsets where a dot extension of a language whose shell writes are watched starts in the text.
    pub fn write_watched_positions(&self, text: &str) -> Vec<usize> {
        let lower = text.to_ascii_lowercase();
        let mut at: Vec<usize> = Vec::new();
        for l in self.languages.iter().filter(|l| l.shell_writes_watched) {
            for e in l.extensions.iter().filter(|e| e.starts_with('.')) {
                at.extend(lower.match_indices(&e.to_ascii_lowercase()).map(|(i, _)| i));
            }
        }
        at.sort_unstable();
        at.dedup();
        at
    }
}

/// Loads a rules file from a path. A missing, empty or unreadable file is a named refusal, like a bad one.
pub fn load_from(path: &Path) -> Result<EditingRules, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(refuse(&format!("is missing at {}", path.display())))
        }
        Err(e) => return Err(refuse(&format!("could not be read at {}: {e}", path.display()))),
    };
    if text.trim().is_empty() {
        return Err(refuse(&format!("at {} is empty", path.display())));
    }
    parse(&text)
}

/// The rules of this process: in production the file beside the running program, loaded once.
#[cfg(not(test))]
pub fn current() -> Result<EditingRules, String> {
    static LOADED: std::sync::OnceLock<Result<EditingRules, String>> = std::sync::OnceLock::new();
    LOADED
        .get_or_init(|| {
            let dir = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf));
            match dir {
                Some(dir) => load_from(&dir.join(RULES_FILE)),
                None => Err(refuse("cannot be found: the folder of the running program is unknown")),
            }
        })
        .clone()
}

/// Under test: the java rules, unless a test has set its own rules for this thread with `with_rules`.
#[cfg(test)]
pub fn current() -> Result<EditingRules, String> {
    match OVERRIDE.with(|o| o.borrow().clone()) {
        Some(over) => over,
        None => parse(JAVA_RENDERED),
    }
}

#[cfg(test)]
thread_local! {
    static OVERRIDE: std::cell::RefCell<Option<Result<EditingRules, String>>> = const { std::cell::RefCell::new(None) };
}

/// The rendered java rules as the studio writes them.
#[cfg(test)]
pub const JAVA_RENDERED: &str = r#"{"version":1,"editors":["Edit","MultiEdit","NotebookEdit","Write"],"languages":[{"language":"java","extensions":[".classpath",".java","MANIFEST.MF","build.gradle","pom.xml"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#;

/// Makes `current()` answer `text` for this thread while `f` runs, and restores the previous setting after it,
/// also when `f` panics.
#[cfg(test)]
pub fn with_rules<R>(text: &str, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<Result<EditingRules, String>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take();
            OVERRIDE.with(|o| *o.borrow_mut() = previous);
        }
    }
    let previous = OVERRIDE.with(|o| o.replace(Some(parse(text))));
    let _restore = Restore(previous);
    f()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdir::TestDir;

    /// One kotlin language with one dot extension, `.kt`, and the given rule values.
    fn one_language(own_editor: &str, own_readers: &str, shell: bool) -> String {
        format!(
            r#"{{"version":1,"editors":["Edit"],"languages":[{{"language":"kotlin","extensions":[".kt"],"ownEditor":"{own_editor}","ownReaders":"{own_readers}","shellWritesWatched":{shell}}}]}}"#
        )
    }

    /// The error `load_from` gives for a file holding `text` (or no file), or an empty string when it loads.
    fn unusable(label: &str, text: Option<&str>) -> String {
        let path = TestDir::new(&format!("jawata-hook-rules-{label}")).child(RULES_FILE);
        if let Some(text) = text {
            std::fs::write(&path, text).expect("a test file");
        }
        load_from(&path).err().unwrap_or_default()
    }

    #[test]
    fn parse_reads_the_rendered_java_file_and_names_its_editors() {
        let rules = parse(JAVA_RENDERED).expect("the rendered java file parses");

        assert!(rules.is_editing_tool("Edit"));
        assert!(rules.is_editing_tool("write"));
        assert!(rules.is_editing_tool("MultiEdit"));
        assert!(rules.is_editing_tool("NotebookEdit"));
        assert!(!rules.is_editing_tool("Read"));
        assert!(!rules.is_editing_tool("Bash"));
    }

    #[test]
    fn editor_names_come_from_the_file_only() {
        let rules = parse(r#"{"version":1,"editors":["Poke"],"languages":[]}"#).expect("a file with one editor parses");

        assert!(rules.is_editing_tool("Poke"));
        assert!(!rules.is_editing_tool("Edit"));
    }

    #[test]
    fn read_gated_mentions_find_a_dot_extension_of_a_read_gated_language_without_case() {
        let gated = parse(&one_language("AUTHORING_ONLY", "THROUGH_JAWATA", true)).expect("parses");
        assert!(gated.read_gated_mentions("**/*.kt"));
        assert!(gated.read_gated_mentions("A.KT"));
        assert!(!gated.read_gated_mentions("**/*.java"));
        let free = parse(&one_language("AUTHORING_ONLY", "FREE", true)).expect("parses");
        assert!(!free.read_gated_mentions("**/*.kt"), "a language whose readers are free has no read-gated mention");
    }

    #[test]
    fn write_watched_mentions_find_a_dot_extension_of_a_watched_language_without_case() {
        let watched = parse(&one_language("AUTHORING_ONLY", "THROUGH_JAWATA", true)).expect("parses");
        assert!(watched.write_watched_mentions("cat A.KT"));
        let unwatched = parse(&one_language("AUTHORING_ONLY", "THROUGH_JAWATA", false)).expect("parses");
        assert!(!unwatched.write_watched_mentions("cat A.kt"), "a language whose shell writes are not watched has no mention");
        let java = parse(JAVA_RENDERED).expect("parses");
        assert!(java.write_watched_mentions("cat A.java"));
        assert!(java.write_watched_mentions("x/.classpath"));
        assert!(!java.write_watched_mentions("cat pom.xml"), "a name entry matches nothing");
    }

    #[test]
    fn write_watched_positions_list_every_start_of_a_watched_extension_without_case() {
        let watched = parse(&one_language("AUTHORING_ONLY", "THROUGH_JAWATA", true)).expect("parses");
        assert_eq!(watched.write_watched_positions("a.kt b.KT c.java"), vec![1, 6]);
        assert_eq!(watched.write_watched_positions("cat notes.txt"), Vec::<usize>::new());
    }

    #[test]
    fn a_dot_entry_matches_by_suffix_without_case() {
        let rules = parse(JAVA_RENDERED).expect("the rendered java file parses");

        assert!(rules.edit_gated("/p/A.java"));
        assert!(rules.edit_gated("/p/A.JAVA"));
        assert!(rules.edit_gated(".classpath"));
        assert!(rules.edit_gated("/p/x/.classpath"));
        assert!(!rules.edit_gated("/java/notes.txt"));
        assert!(!rules.edit_gated("/p/Ajava"));
        assert!(!rules.edit_gated("/p/A.java.txt"));
    }

    #[test]
    fn a_name_entry_matches_nothing_and_only_dot_entries_gate_edits() {
        let rules = parse(JAVA_RENDERED).expect("the rendered java file parses");

        assert!(!rules.edit_gated("/p/pom.xml"), "a name entry gates no edit");
        assert!(!rules.edit_gated("/p/MANIFEST.MF"), "a name entry gates no edit");
        assert!(!rules.edit_gated("/p/build.gradle"), "a name entry gates no edit");
        assert!(rules.edit_gated("/p/A.java"));
        assert!(rules.edit_gated("/p/x/.classpath"), "known limit: .classpath is a dot entry and counts as java source");
        assert!(!rules.read_gated_suffix("/p/pom.xml"), "a name entry is no suffix for the readers");
        assert!(!rules.write_watched_suffix("/p/pom.xml"), "a name entry is no suffix for the shell");
        assert!(rules.read_gated_suffix("/p/A.java"));
        assert!(rules.write_watched_suffix("/p/A.java"));

        let makefile = parse(
            r#"{"version":1,"editors":["Edit"],"languages":[{"language":"make","extensions":["Makefile"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#,
        )
        .expect("parses");
        assert!(!makefile.edit_gated("/p/Makefile"), "a name-only entry matches no file");
    }

    #[test]
    fn a_free_language_gates_no_edit() {
        let free_editor = parse(&one_language("FREE", "THROUGH_JAWATA", true)).expect("parses");
        assert!(!free_editor.edit_gated("/p/A.kt"));
        assert!(free_editor.read_gated_suffix("/p/A.kt"), "its readers are still gated");

        let free_readers = parse(&one_language("AUTHORING_ONLY", "FREE", true)).expect("parses");
        assert!(!free_readers.read_gated_suffix("/p/A.kt"));

        let unwatched = parse(&one_language("AUTHORING_ONLY", "THROUGH_JAWATA", false)).expect("parses");
        assert!(!unwatched.write_watched_suffix("/p/A.kt"));
    }

    #[test]
    fn an_unusable_file_is_an_error_naming_the_file() {
        let cases = [
            ("missing", None),
            ("empty", Some("")),
            ("not-json", Some("not json")),
            ("version-two", Some(r#"{"version":2,"editors":[],"languages":[]}"#)),
        ];

        for (label, text) in cases {
            let err = unusable(label, text);
            assert!(err.contains(RULES_FILE), "{label}: the error names the file: {err:?}");
        }
    }

    #[test]
    fn a_usable_file_loads() {
        let path = TestDir::new("jawata-hook-rules-usable").child(RULES_FILE);
        std::fs::write(&path, JAVA_RENDERED).expect("a test file");

        assert!(load_from(&path).is_ok(), "the rendered java file loads");
        assert_eq!(load_from(&path).map(|r| r.edit_gated("/p/A.java")), Ok(true));
    }

    #[test]
    fn current_answers_java_under_test_and_with_rules_overrides_and_restores() {
        let kotlin_only = one_language("AUTHORING_ONLY", "THROUGH_JAWATA", true);

        assert_eq!(current().map(|r| r.edit_gated("/p/A.java")), Ok(true), "by default under test: the java rules");
        with_rules(&kotlin_only, || {
            assert_eq!(current().map(|r| r.edit_gated("/p/A.java")), Ok(false), "inside: the kotlin-only rules");
        });
        with_rules("garbage", || {
            assert!(current().is_err(), "inside: an unusable text is an error");
        });
        assert_eq!(current().map(|r| r.edit_gated("/p/A.java")), Ok(true), "after with_rules: the default is back");

        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            with_rules(&kotlin_only, || -> () { panic!("inside with_rules") })
        }));
        assert!(panicked.is_err());
        assert_eq!(current().map(|r| r.edit_gated("/p/A.java")), Ok(true), "after a panic inside with_rules: the default is back");
    }
}
