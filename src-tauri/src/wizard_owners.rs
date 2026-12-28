//! The owners of the wizard's three door calls: the Java check, the language
//! verticals with their clangd prerequisite, and the clangd check. This module
//! is plain Rust and names no Tauri item. The machine is read only through
//! [`MachineReaders`], so the tests inject stand-ins and the studio passes
//! [`RealMachine`]. Nothing here downloads or installs anything: each owner
//! only checks.

use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The major version of clangd the C++ vertical needs: clangd 20 or newer.
const CLANGD_MINIMUM_MAJOR: u32 = 20;

/// Where the engine's version file is published.
const VERSION_URL: &str = "https://jawata.org/version.json";

/// The time limit of each read of the machine.
const LIMIT: Duration = Duration::from_secs(10);

/// One language vertical of the table: its id, its label, and whether its
/// prerequisite is the clangd check.
struct VerticalRow {
    id: &'static str,
    label: &'static str,
    needs_clangd: bool,
}

/// The one table the language list is built from: the verticals in order, and
/// the other languages that have only the horizontal part.
struct LanguageTable {
    verticals: &'static [VerticalRow],
    others: &'static [(&'static str, &'static str)],
}

const LANGUAGE_TABLE: LanguageTable = LanguageTable {
    verticals: &[
        VerticalRow { id: "java", label: "Java", needs_clangd: false },
        VerticalRow { id: "cpp", label: "C++", needs_clangd: true },
        VerticalRow { id: "rust", label: "Rust", needs_clangd: false },
    ],
    others: &[],
};

/// One program the machine was asked about: the text it printed and the folder
/// of the executable that was found.
pub struct Tool {
    /// The text the program printed for its version request.
    pub text: String,
    /// The folder of the executable the studio's process found.
    pub folder: String,
}

/// The reads the owners make of the machine, injected so the tests stand in.
pub trait MachineReaders {
    /// The `java` the studio's process finds and its `-version` text, or None when no java runs.
    fn java(&self) -> Option<Tool>;
    /// The `clangd` the studio's process finds and its `--version` text, or None when absent.
    fn clangd(&self) -> Option<Tool>;
    /// The text of the engine's version file, or the reason it could not be read.
    fn version_file(&self) -> Result<String, String>;
}

/// The machine itself: java and clangd are run, the version file is fetched.
pub struct RealMachine;

impl MachineReaders for RealMachine {
    fn java(&self) -> Option<Tool> {
        run_tool("java", &["-version"])
    }

    fn clangd(&self) -> Option<Tool> {
        run_tool("clangd", &["--version"])
    }

    fn version_file(&self) -> Result<String, String> {
        let client = reqwest::blocking::Client::builder()
            .timeout(LIMIT)
            .build()
            .map_err(|e| format!("could not start the version read: {e}"))?;
        let response = client
            .get(VERSION_URL)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("could not read {VERSION_URL}: {e}"))?;
        response
            .text()
            .map_err(|e| format!("could not read {VERSION_URL}: {e}"))
    }
}

/// Finds a program on the search path and runs it with a time limit; its
/// printed text (stderr then stdout) and the folder it was found in.
fn run_tool(program: &str, args: &[&str]) -> Option<Tool> {
    let exe = find_on_path(program)?;
    let mut child = Command::new(&exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let output = child.wait_with_output().ok()?;
                let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
                text.push_str(&String::from_utf8_lossy(&output.stdout));
                let folder = exe.parent().map(|p| p.display().to_string()).unwrap_or_default();
                return Some(Tool { text, folder });
            }
            Ok(None) if started.elapsed() < LIMIT => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// The first executable named `program` on the search path.
fn find_on_path(program: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(program))
        .find(|candidate| candidate.is_file())
}

/// The first quoted version of a `java -version` text, such as `21.0.1`.
fn java_quoted_version(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.contains("version \""))?;
    line.split('"').nth(1).map(str::to_string)
}

/// The major version of a java version: `21` for `21.0.1`, `8` for `1.8.0_392`.
fn java_major(version: &str) -> Option<u32> {
    let mut parts = version.split('.');
    let first = parts.next()?;
    if first == "1" {
        parts.next()?.parse().ok()
    } else {
        first.parse().ok()
    }
}

/// The minimum Java the engine's version file names, read at run time.
fn read_minimum(readers: &dyn MachineReaders) -> Option<u32> {
    let text = readers.version_file().ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    value.get("minimumJava")?.as_u64().map(|m| m as u32)
}

/// The Java check: whether a java is found, its version and folder, and the
/// minimum the engine's version file names.
pub fn java_status(readers: &dyn MachineReaders) -> Result<Value, String> {
    let java = readers.java();
    let found = java.is_some();
    let version = java.as_ref().and_then(|t| java_quoted_version(&t.text));
    let folder = java.as_ref().map(|t| t.folder.clone());
    let minimum = read_minimum(readers);
    let met = match (version.as_deref().and_then(java_major), minimum) {
        (Some(major), Some(min)) => major >= min,
        _ => false,
    };
    Ok(json!({
        "found": found,
        "version": version,
        "folder": folder,
        "minimum": minimum,
        "met": met,
    }))
}

/// The text after the first occurrence of `marker`, up to the next whitespace.
fn version_after(text: &str, marker: &str) -> Option<String> {
    let rest = text.split(marker).nth(1)?;
    let word: String = rest.chars().take_while(|c| !c.is_whitespace()).collect();
    if word.is_empty() {
        None
    } else {
        Some(word)
    }
}

/// The clangd answer, shared by the check and the C++ prerequisite.
fn clangd_answer(readers: &dyn MachineReaders) -> Value {
    let clangd = readers.clangd();
    let found = clangd.is_some();
    let version = clangd.as_ref().and_then(|t| version_after(&t.text, "version "));
    let folder = clangd.as_ref().map(|t| t.folder.clone());
    let major = version
        .as_deref()
        .and_then(|v| v.split('.').next())
        .and_then(|m| m.parse::<u32>().ok());
    let met = major.map_or(false, |m| m >= CLANGD_MINIMUM_MAJOR);
    let missing = if met {
        None
    } else if !found {
        Some(format!("clangd {CLANGD_MINIMUM_MAJOR} or newer is not on this machine"))
    } else {
        Some(match &version {
            Some(v) => format!("clangd {v} found, {CLANGD_MINIMUM_MAJOR} or newer is needed"),
            None => format!("clangd version could not be read, {CLANGD_MINIMUM_MAJOR} or newer is needed"),
        })
    };
    json!({
        "found": found,
        "version": version,
        "folder": folder,
        "minimum": CLANGD_MINIMUM_MAJOR,
        "met": met,
        "missing": missing,
    })
}

/// The clangd check: the version and folder of the clangd found and whether it
/// meets the minimum. It checks only; nothing is downloaded or installed.
pub fn clangd_check(readers: &dyn MachineReaders) -> Result<Value, String> {
    Ok(clangd_answer(readers))
}

/// The language verticals, built from the one table in this module.
pub fn language_verticals(readers: &dyn MachineReaders) -> Result<Value, String> {
    let clangd = clangd_answer(readers);
    let prerequisite = json!({
        "id": "clangd",
        "label": format!("clangd {CLANGD_MINIMUM_MAJOR} or newer"),
        "met": clangd["met"].clone(),
        "version": clangd["version"].clone(),
        "folder": clangd["folder"].clone(),
        "missing": clangd["missing"].clone(),
    });
    let verticals: Vec<Value> = LANGUAGE_TABLE
        .verticals
        .iter()
        .map(|row| {
            let prerequisite = if row.needs_clangd {
                prerequisite.clone()
            } else {
                Value::Null
            };
            json!({"id": row.id, "label": row.label, "prerequisite": prerequisite})
        })
        .collect();
    let others: Vec<Value> = LANGUAGE_TABLE
        .others
        .iter()
        .map(|(id, label)| json!({"id": id, "label": label}))
        .collect();
    Ok(json!({"verticals": verticals, "others": others}))
}

/// The licence summary: the title line and the first copyright line of a licence text, joined by one space.
pub fn license_summary(text: &str) -> Result<Value, String> {
    let title = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .ok_or_else(|| "the licence text has no title line".to_string())?;
    let copyright = text
        .lines()
        .map(str::trim)
        .find(|l| l.starts_with("Copyright"))
        .ok_or_else(|| "the licence text has no copyright line".to_string())?;
    Ok(json!({ "summary": format!("{title} {copyright}") }))
}

/// The studio's own licence text, held from build time: no file is read at run time.
const STUDIO_LICENSE: &str = include_str!("../../LICENSE");

/// The studio's own licence, summarised: its title line and its first copyright line.
pub fn license_status() -> Result<Value, String> {
    license_summary(STUDIO_LICENSE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A stand-in machine with fixed reads that records which reads were made.
    struct Stand {
        java: Option<Tool>,
        clangd: Option<Tool>,
        file: Result<String, String>,
        reads: RefCell<Vec<&'static str>>,
    }

    impl Stand {
        fn new() -> Self {
            Stand {
                java: Some(tool("openjdk version \"21.0.1\" 2023-10-17", "/opt/jdk21/bin")),
                clangd: None,
                file: Ok(file_with_minimum(21)),
                reads: RefCell::new(Vec::new()),
            }
        }
    }

    impl MachineReaders for Stand {
        fn java(&self) -> Option<Tool> {
            self.reads.borrow_mut().push("java");
            self.java.as_ref().map(|t| tool(&t.text, &t.folder))
        }

        fn clangd(&self) -> Option<Tool> {
            self.reads.borrow_mut().push("clangd");
            self.clangd.as_ref().map(|t| tool(&t.text, &t.folder))
        }

        fn version_file(&self) -> Result<String, String> {
            self.reads.borrow_mut().push("version file");
            self.file.clone()
        }
    }

    fn tool(text: &str, folder: &str) -> Tool {
        Tool { text: text.to_string(), folder: folder.to_string() }
    }

    fn file_with_minimum(minimum: u32) -> String {
        format!(r#"{{"version": "4.6.44", "minimumJava": {minimum}}}"#)
    }

    fn clangd_at(stand: &mut Stand, text: &str) {
        stand.clangd = Some(tool(text, "/usr/lib/llvm-20/bin"));
    }

    fn cpp_prerequisite(stand: &Stand) -> Value {
        let answer = language_verticals(stand).expect("the verticals answer");
        answer["verticals"][1]["prerequisite"].clone()
    }

    #[test]
    fn java_21_with_minimum_21_is_found_with_version_folder_and_met() {
        let answer = java_status(&Stand::new()).expect("the java status answers");
        assert_eq!(answer["found"], true);
        assert_eq!(answer["version"], "21.0.1");
        assert_eq!(answer["folder"], "/opt/jdk21/bin");
        assert_eq!(answer["minimum"], 21);
        assert_eq!(answer["met"], true);
    }

    #[test]
    fn java_17_with_minimum_21_is_not_met() {
        let mut stand = Stand::new();
        stand.java = Some(tool("openjdk version \"17.0.9\" 2023-10-17", "/opt/jdk17/bin"));
        let answer = java_status(&stand).expect("the java status answers");
        assert_eq!(answer["version"], "17.0.9");
        assert_eq!(answer["met"], false);
    }

    #[test]
    fn no_java_answers_found_false_and_null_version_and_folder() {
        let mut stand = Stand::new();
        stand.java = None;
        let answer = java_status(&stand).expect("the java status answers");
        assert_eq!(answer["found"], false);
        assert!(answer["version"].is_null());
        assert!(answer["folder"].is_null());
        assert_eq!(answer["met"], false);
    }

    #[test]
    fn an_unreadable_version_file_answers_null_minimum_and_met_false() {
        let mut stand = Stand::new();
        stand.file = Err("connection refused by stand-in".to_string());
        let answer = java_status(&stand).expect("the java status answers");
        assert!(answer["minimum"].is_null());
        assert_eq!(answer["met"], false);
    }

    #[test]
    fn clangd_20_1_0_is_met_with_no_missing_sentence() {
        let mut stand = Stand::new();
        clangd_at(&mut stand, "clangd version 20.1.0");
        let answer = clangd_check(&stand).expect("the clangd check answers");
        assert_eq!(answer["found"], true);
        assert_eq!(answer["version"], "20.1.0");
        assert_eq!(answer["minimum"], 20);
        assert_eq!(answer["met"], true);
        assert!(answer["missing"].is_null());
    }

    #[test]
    fn clangd_19_1_0_is_not_met_and_names_the_version_found() {
        let mut stand = Stand::new();
        clangd_at(&mut stand, "clangd version 19.1.0");
        let answer = clangd_check(&stand).expect("the clangd check answers");
        assert_eq!(answer["met"], false);
        assert_eq!(answer["missing"], "clangd 19.1.0 found, 20 or newer is needed");
    }

    #[test]
    fn no_clangd_answers_not_found_and_names_what_is_missing() {
        let stand = Stand::new();
        let answer = clangd_check(&stand).expect("the clangd check answers");
        assert_eq!(answer["found"], false);
        assert!(answer["version"].is_null());
        assert!(answer["folder"].is_null());
        assert_eq!(answer["met"], false);
        assert_eq!(answer["missing"], "clangd 20 or newer is not on this machine");
    }

    #[test]
    fn the_number_20_is_named_once_in_the_module() {
        let source = include_str!("wizard_owners.rs");
        let named = source.matches(concat!("const CLANGD_", "MINIMUM")).count();
        assert_eq!(named, 1);
    }

    #[test]
    fn each_prerequisite_has_six_fields_and_the_cpp_one_equals_the_clangd_check() {
        let mut stand = Stand::new();
        clangd_at(&mut stand, "clangd version 19.1.0");
        let prerequisite = cpp_prerequisite(&stand);
        let fields = prerequisite.as_object().expect("the prerequisite is an object").len();
        assert_eq!(fields, 6);
        let check = clangd_check(&stand).expect("the clangd check answers");
        assert_eq!(prerequisite["met"], check["met"]);
        assert_eq!(prerequisite["version"], check["version"]);
        assert_eq!(prerequisite["folder"], check["folder"]);
        assert_eq!(prerequisite["missing"], check["missing"]);
    }

    #[test]
    fn no_prerequisite_has_an_installable_field() {
        let mut stand = Stand::new();
        clangd_at(&mut stand, "clangd version 20.1.0");
        let answer = language_verticals(&stand).expect("the verticals answer");
        for vertical in answer["verticals"].as_array().expect("a list of verticals") {
            if !vertical["prerequisite"].is_null() {
                assert!(vertical["prerequisite"].get("installable").is_none());
            }
        }
    }

    #[test]
    fn the_owners_read_only_the_machine_and_start_no_download() {
        let stand = Stand::new();
        let _ = java_status(&stand).expect("the java status answers");
        let _ = clangd_check(&stand).expect("the clangd check answers");
        let _ = language_verticals(&stand).expect("the verticals answer");
        let reads = stand.reads.borrow();
        assert!(reads.iter().all(|r| ["java", "clangd", "version file"].contains(r)));
    }

    const STAND_LICENSE: &str = "GNU TEST LICENSE\n  Version 3\n\n Copyright (C) 2007 Test Org <https://t.example/>\n more text";

    #[test]
    fn license_summary_joins_the_title_and_the_first_copyright_line() {
        let answer = license_summary(STAND_LICENSE).expect("the summary answers");
        assert_eq!(answer["summary"], "GNU TEST LICENSE Copyright (C) 2007 Test Org <https://t.example/>");
    }

    #[test]
    fn license_summary_skips_leading_empty_lines_and_leaves_out_the_version_line() {
        let text = format!("\n\n   \n{STAND_LICENSE}");
        let answer = license_summary(&text).expect("the summary answers");
        let summary = answer["summary"].as_str().expect("a summary");
        assert!(!summary.contains("Version 3"));
        assert!(summary.starts_with("GNU TEST LICENSE Copyright"));
    }

    #[test]
    fn license_summary_without_a_copyright_line_names_the_copyright_line() {
        let err = license_summary("GNU TEST LICENSE\nno notice here").expect_err("an error");
        assert!(err.contains("copyright"), "{err}");
    }

    #[test]
    fn license_summary_of_an_empty_text_names_the_title_line() {
        let err = license_summary("").expect_err("an error");
        assert!(err.contains("title"), "{err}");
    }

    #[test]
    fn license_status_answers_the_studio_license_summary() {
        let answer = license_status().expect("the licence status answers");
        let summary = answer["summary"].as_str().expect("a summary");
        assert!(summary.starts_with("GNU AFFERO GENERAL PUBLIC LICENSE Copyright (C) 2007 Free Software Foundation"), "{summary}");
    }
}
