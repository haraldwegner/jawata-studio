//! The command files (stage 2f W2): `commands/*.md` in the repository, embedded in the binary like the seat files,
//! are the one source of every word that is not a seat's own: the utility words a person types (`/sprint`, `/memorize`),
//! the chat-only word of the release manager, and the template the engine and the deploy fill to hire a seat.
//!
//! A file is a frontmatter of `key: value` lines between a first line `---` and the next line `---`, and a body, which is
//! every byte after the closing line, never trimmed. Keys: `name` (the word, the file name without `.md`), `kind`
//! (`command`, `skill` or `template`), `purpose`, `title` (optional) and `clients` (optional): absent, the file is
//! materialized into `<config>/skills` and deployed to the three clients; `deployed`, deployed and not materialized;
//! `chat`, neither. Optional: `input` (the hint of a word that needs text after it) and `acts: start` (typing the word starts something at once).

use std::sync::OnceLock;

/// Every command file shipped in the binary, one row per `commands/*.md`.
pub const EMBEDDED_COMMANDS: [(&str, &str); 12] = [
    ("_hire.md", include_str!("../../commands/_hire.md")),
    ("autocontinue.md", include_str!("../../commands/autocontinue.md")),
    ("autocontinue-off.md", include_str!("../../commands/autocontinue-off.md")),
    ("brainstorm.md", include_str!("../../commands/brainstorm.md")),
    ("btw.md", include_str!("../../commands/btw.md")),
    ("compact.md", include_str!("../../commands/compact.md")),
    ("cover.md", include_str!("../../commands/cover.md")),
    ("memorize.md", include_str!("../../commands/memorize.md")),
    ("refactor.md", include_str!("../../commands/refactor.md")),
    ("release.md", include_str!("../../commands/release.md")),
    ("setup.md", include_str!("../../commands/setup.md")),
    ("sprint.md", include_str!("../../commands/sprint.md")),
];

/// What a page says of a word that has no `title:` key.
pub const DEFAULT_TITLE: &str = "jawata utility";

/// One parsed command file.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandFile {
    pub name: String,
    pub kind: String,
    pub purpose: String,
    pub title: Option<String>,
    pub clients: Option<String>,
    /// The hint of a word that needs text after it (`input:`), shown where the word is picked.
    pub input: Option<String>,
    /// `acts: start`: typing the word starts something at once, whatever follows it.
    pub acts_start: bool,
    pub body: String,
}

impl CommandFile {
    /// The page title: the file's `title`, or `jawata utility`.
    pub fn title(&self) -> &str {
        self.title.as_deref().unwrap_or(DEFAULT_TITLE)
    }
}

/// Reads one command file; `file_name` is the name of the file (with `.md`), used to name a refused file.
pub fn parse_command_file(file_name: &str, text: &str) -> Result<CommandFile, String> {
    let refuse = |why: &str| format!("command file {file_name}: {why}");
    let mut rest = text;
    let first = rest.split_inclusive('\n').next().unwrap_or("");
    if first.trim_end_matches('\n') != "---" {
        return Err(refuse("it must start with a '---' frontmatter line"));
    }
    rest = &rest[first.len()..];
    let (mut name, mut kind, mut purpose, mut title, mut clients) = (None, None, None, None, None);
    let (mut input, mut acts_start) = (None, false);
    let mut closed = false;
    for line in rest.split_inclusive('\n') {
        rest = &rest[line.len()..];
        let line = line.trim_end_matches('\n');
        if line == "---" {
            closed = true;
            break;
        }
        let Some((key, value)) = line.split_once(": ") else {
            return Err(refuse(&format!("the frontmatter line `{line}` is not `key: value`")));
        };
        match key {
            "name" => name = Some(value.to_string()),
            "kind" => kind = Some(value.to_string()),
            "purpose" => purpose = Some(value.to_string()),
            "title" => title = Some(value.to_string()),
            "clients" => clients = Some(value.to_string()),
            "input" => input = Some(value.to_string()),
            "acts" => {
                if value != "start" {
                    return Err(refuse(&format!("`acts: {value}` is not `start`")));
                }
                acts_start = true;
            }
            other => return Err(refuse(&format!("unknown key `{other}`"))),
        }
    }
    if !closed {
        return Err(refuse("the frontmatter has no closing '---' line"));
    }
    let name = name.ok_or_else(|| refuse("it has no `name:` line"))?;
    if format!("{name}.md") != file_name {
        return Err(refuse(&format!("`name: {name}` is not the file's name")));
    }
    let kind = kind.ok_or_else(|| refuse("it has no `kind:` line"))?;
    if !["command", "skill", "template"].contains(&kind.as_str()) {
        return Err(refuse(&format!("`kind: {kind}` is none of command, skill, template")));
    }
    let purpose = purpose.ok_or_else(|| refuse("it has no `purpose:` line"))?;
    if let Some(clients) = &clients {
        if !["deployed", "chat"].contains(&clients.as_str()) {
            return Err(refuse(&format!("`clients: {clients}` is neither deployed nor chat")));
        }
    }
    Ok(CommandFile { name, kind, purpose, title, clients, input, acts_start, body: rest.to_string() })
}

/// All command files, in file-name order (the file name without `.md`); a file that does not parse stops the build's tests.
pub fn all() -> &'static [CommandFile] {
    static ALL: OnceLock<Vec<CommandFile>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut files: Vec<CommandFile> = EMBEDDED_COMMANDS
            .iter()
            .map(|(file, text)| parse_command_file(file, text).unwrap_or_else(|e| panic!("{e}")))
            .collect();
        files.sort_by(|a, b| a.name.cmp(&b.name));
        files
    })
}

/// The file of one word.
pub fn by_word(word: &str) -> Option<&'static CommandFile> {
    all().iter().find(|file| file.name == word)
}

/// The words deployed to the three clients: `clients` absent or `deployed`, and not a template.
pub fn deployed() -> Vec<&'static CommandFile> {
    all()
        .iter()
        .filter(|file| file.kind != "template" && file.clients.as_deref() != Some("chat"))
        .collect()
}

/// The words materialized into `<config>/skills`: `clients` absent, and not a template.
pub fn materialized() -> Vec<&'static CommandFile> {
    all().iter().filter(|file| file.kind != "template" && file.clients.is_none()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(files: Vec<&CommandFile>) -> Vec<&str> {
        files.into_iter().map(|file| file.name.as_str()).collect()
    }

    #[test]
    fn the_twelve_files_all_parse_and_the_module_lists_exactly_twelve_names() {
        for (file, text) in EMBEDDED_COMMANDS {
            parse_command_file(file, text).unwrap_or_else(|e| panic!("{file} does not parse: {e}"));
        }
        let listed: Vec<&str> = all().iter().map(|file| file.name.as_str()).collect();
        assert_eq!(
            listed,
            ["_hire", "autocontinue", "autocontinue-off", "brainstorm", "btw", "compact", "cover", "memorize", "refactor", "release", "setup", "sprint"]
        );
        assert!(by_word("sprint").is_some_and(|file| file.kind == "command"));
        assert!(by_word("nonsense").is_none());
    }

    #[test]
    fn the_deployed_list_is_exactly_the_nine_utility_words() {
        assert_eq!(
            names(deployed()),
            ["autocontinue", "autocontinue-off", "brainstorm", "btw", "cover", "memorize", "refactor", "setup", "sprint"]
        );
    }

    #[test]
    fn the_materialized_list_is_exactly_the_six_typed_skills() {
        assert_eq!(names(materialized()), ["brainstorm", "cover", "memorize", "refactor", "setup", "sprint"]);
    }

    #[test]
    fn refactor_and_cover_are_deployed_and_materialized_and_compact_is_in_neither() {
        for word in ["refactor", "cover"] {
            assert!(names(deployed()).contains(&word), "{word} is not deployed");
            assert!(names(materialized()).contains(&word), "{word} is not materialized");
        }
        assert!(by_word("compact").is_some(), "compact is a file");
        assert!(!names(deployed()).contains(&"compact"), "compact is deployed");
        assert!(!names(materialized()).contains(&"compact"), "compact is materialized");
        assert_eq!(by_word("compact").unwrap().clients.as_deref(), Some("chat"));
    }

    #[test]
    fn an_input_hint_keeps_its_text_after_the_first_colon_space() {
        let file = parse_command_file("x.md", "---\nname: x\nkind: command\npurpose: p\ninput: What should I refactor?\n---\nbody\n").unwrap();
        assert_eq!(file.input.as_deref(), Some("What should I refactor?"));
        let hint = parse_command_file("x.md", "---\nname: x\nkind: command\npurpose: p\ninput: a: b\n---\n").unwrap();
        assert_eq!(hint.input.as_deref(), Some("a: b"));
    }

    #[test]
    fn acts_start_sets_the_flag_and_any_other_value_is_refused_naming_the_file() {
        let start = parse_command_file("x.md", "---\nname: x\nkind: command\npurpose: p\nacts: start\n---\n").unwrap();
        assert!(start.acts_start);
        let plain = parse_command_file("x.md", "---\nname: x\nkind: command\npurpose: p\n---\n").unwrap();
        assert!(!plain.acts_start);
        let refused = parse_command_file("stopper.md", "---\nname: stopper\nkind: command\npurpose: p\nacts: stop\n---\n").unwrap_err();
        assert!(refused.contains("stopper.md"), "{refused}");
    }

    #[test]
    fn only_four_files_act_at_once_and_only_refactor_and_cover_carry_an_input_hint() {
        let acting: Vec<&str> = all().iter().filter(|file| file.acts_start).map(|file| file.name.as_str()).collect();
        assert_eq!(acting, ["autocontinue", "autocontinue-off", "compact", "release"]);
        let hinted: Vec<&str> = all().iter().filter(|file| file.input.is_some()).map(|file| file.name.as_str()).collect();
        assert_eq!(hinted, ["cover", "refactor"]);
    }

    #[test]
    fn release_and_the_hire_template_are_in_neither_list() {
        for word in ["release", "_hire"] {
            assert!(by_word(word).is_some(), "{word} is a file");
            assert!(!names(deployed()).contains(&word), "{word} is deployed");
            assert!(!names(materialized()).contains(&word), "{word} is materialized");
        }
        assert_eq!(by_word("release").unwrap().clients.as_deref(), Some("chat"));
        assert_eq!(by_word("release").unwrap().body, "");
    }

    #[test]
    fn a_purpose_that_contains_a_colon_keeps_everything_after_the_first_colon() {
        let file = parse_command_file("x.md", "---\nname: x\nkind: command\npurpose: a: b: c\n---\nbody\n").unwrap();
        assert_eq!(file.purpose, "a: b: c");
        assert_eq!(file.body, "body\n");
    }

    #[test]
    fn a_file_with_no_name_line_is_refused_naming_the_file() {
        let refused = parse_command_file("nameless.md", "---\nkind: command\npurpose: p\n---\nbody\n").unwrap_err();
        assert!(refused.contains("nameless.md"), "{refused}");
    }

    #[test]
    fn a_missing_title_reads_jawata_utility() {
        assert_eq!(by_word("memorize").unwrap().title(), "jawata utility");
        assert_eq!(by_word("sprint").unwrap().title(), "the two-seat artifact pipeline");
    }

    #[test]
    fn the_body_is_every_byte_after_the_closing_line_never_trimmed() {
        let file = parse_command_file("x.md", "---\nname: x\nkind: skill\npurpose: p\n---\n\n  body  \n\n").unwrap();
        assert_eq!(file.body, "\n  body  \n\n");
    }
}
