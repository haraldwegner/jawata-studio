//! The rendered editing rules, shared by the integration tests that send an own-editor payload to the binary.
//!
//! The studio writes `editing-rules.json` beside `hook_config.json`; the hook reads it from the folder of its own
//! executable. A test that sends an own-editor call writes the file the studio would write, so the hook has its rules.

#![allow(dead_code)]

/// The text of the engine's RoleTools#render() for the Java rules, byte for byte (no whitespace; the extensions in
/// their order).
pub const JAVA_RULES: &str = r#"{"version":1,"editors":["Edit","MultiEdit","NotebookEdit","Write"],"languages":[{"language":"java","extensions":[".classpath",".java","MANIFEST.MF","build.gradle","pom.xml"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#;

/// The text the engine renders with C++ bound together with Java, character for character.
pub const CPP_AND_JAVA_RULES: &str = r#"{"version":1,"editors":["Edit","MultiEdit","NotebookEdit","Write"],"languages":[{"language":"cpp","extensions":[".cc",".cpp",".cxx",".h",".hh",".hpp",".hxx"],"ownEditor":"FREE","ownReaders":"FREE","shellWritesWatched":false},{"language":"java","extensions":[".classpath",".java","MANIFEST.MF","build.gradle","pom.xml"],"ownEditor":"AUTHORING_ONLY","ownReaders":"THROUGH_JAWATA","shellWritesWatched":true}]}"#;

/// The text the engine renders with C++ bound alone, character for character.
pub const CPP_ONLY_RULES: &str = r#"{"version":1,"editors":["Edit","MultiEdit","NotebookEdit","Write"],"languages":[{"language":"cpp","extensions":[".cc",".cpp",".cxx",".h",".hh",".hpp",".hxx"],"ownEditor":"FREE","ownReaders":"FREE","shellWritesWatched":false}]}"#;

/// Writes the Java rules into `dir` as `editing-rules.json`.
pub fn write_java_rules(dir: &std::path::Path) {
    write_rules(dir, JAVA_RULES);
}

/// Writes the Java rules beside this test executable, once per process, so an in-process library call finds them.
pub fn ensure_java_rules_beside_this_test_exe() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let exe = std::env::current_exe().expect("the test executable");
        let dir = exe.parent().expect("the folder of the test executable");
        let tmp = dir.join("editing-rules.json.tmp");
        std::fs::write(&tmp, JAVA_RULES).expect("write the temporary rules file");
        std::fs::rename(&tmp, dir.join("editing-rules.json")).expect("rename the rules file into place");
    });
}

/// Writes `text` into `dir` as `editing-rules.json`.
pub fn write_rules(dir: &std::path::Path, text: &str) {
    std::fs::write(dir.join("editing-rules.json"), text).expect("write editing-rules.json");
}
