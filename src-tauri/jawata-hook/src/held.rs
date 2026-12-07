//! 28hb-85 (K28): A FILE A RUNNING HIRE HOLDS IS NOT THE PRINCIPAL'S TO CHANGE.
//!
//! With autocontinue off the main agent changes code itself, with its program's own editor. A hire
//! started before the switch may still be running, and the reviewers main hires in that state run
//! beside it: two writers of one file undo each other's work, and nothing told either of the other.
//! The engine knows which files and folders each running hire holds (its claims). It cannot refuse
//! the agent program's own editor, which never asks it, and this hook cannot ask the engine in the
//! time a write is decided in. So the engine writes what is held into a file, names that file to
//! the brain it started as a chat's principal in [`HELD_FILES_VARIABLE`], and rewrites it whenever
//! a hire takes, widens or gives up a claim (jawata-mcp `HeldFilesFile`). This module reads it.
//!
//! One line for each held file or folder: the path in the form the engine compares paths in, a
//! tab, and the holder as first name, seat and plan id.
//!
//! SILENT WHEN IT CANNOT SEE. No variable, an unreadable file, a line it cannot read: nothing is
//! held as far as this hook can tell, and the write is judged by the other rules. Only a brain the
//! engine started as a principal is given the variable, so no other session is judged here.

use std::path::{Path, PathBuf};

/// The variable the engine names its list of held files in (jawata-mcp `HeldFilesFile.VARIABLE`).
pub const HELD_FILES_VARIABLE: &str = "JAWATA_HELD_FILES";

/// The engine's list as this process is told it; `None` where no file is named or it cannot be read.
pub fn listing() -> Option<String> {
    std::fs::read_to_string(std::env::var_os(HELD_FILES_VARIABLE)?).ok()
}

/// Who holds `path` according to `listing`: the holder of the file itself or of a folder above it.
pub fn holder_in(listing: &str, path: &str) -> Option<String> {
    let target = comparable(Path::new(path));
    for line in listing.lines() {
        let Some((held, holder)) = line.split_once('\t') else {
            continue;
        };
        let held = held.trim().trim_end_matches('/');
        if held.is_empty() {
            continue;
        }
        if target == held || target.starts_with(&format!("{held}/")) {
            return Some(holder.trim().to_string());
        }
    }
    None
}

/// What the agent is told when its write is refused: which file, who holds it, and what it can do.
pub fn refusal(path: &str, holder: &str) -> String {
    format!(
        "THIS FILE IS HELD BY A RUNNING HIRE. {path} lies in what {holder} holds, and that hire is still \
         working. Two writers of one file undo each other's work, so the file is not yours to change now. \
         Wait for its report, which comes to you as a turn of its own, or stop that hire, and then make \
         the change. A file no running hire holds is yours as before."
    )
}

/// A path in the form the engine compares paths in (jawata-mcp `HireRegistry.comparable`): absolute,
/// `.` and `..` removed, links resolved as far as the path exists, forward slashes.
pub fn comparable(path: &Path) -> String {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(path)
    };
    let mut normal = PathBuf::new();
    for part in absolute.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normal.pop();
            }
            other => normal.push(other.as_os_str()),
        }
    }
    // A file that is about to be created does not exist yet: the nearest folder that does is resolved,
    // and what lies below it is kept as written.
    let mut existing = normal.clone();
    let mut below: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() {
        match (existing.file_name().map(|name| name.to_os_string()), existing.parent().map(Path::to_path_buf)) {
            (Some(name), Some(parent)) => {
                below.push(name);
                existing = parent;
            }
            _ => break,
        }
    }
    let mut resolved = std::fs::canonicalize(&existing).unwrap_or(existing);
    for name in below.iter().rev() {
        resolved.push(name);
    }
    let text = resolved.to_string_lossy().replace('\\', "/");
    // Windows resolves to a verbatim path (`\\?\C:\...`), which the engine's form does not carry.
    text.strip_prefix("//?/").map(str::to_string).unwrap_or(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_variable_is_the_one_the_engine_sets() {
        assert_eq!("JAWATA_HELD_FILES", HELD_FILES_VARIABLE);
    }

    #[test]
    fn a_file_under_a_held_folder_and_the_held_file_itself_name_their_holder() {
        let root = std::env::temp_dir().join("jawata-held-test-a");
        let folder = comparable(&root.join("src/held"));
        let file = comparable(&root.join("src/One.java"));
        let listing = format!("{folder}\tAda · developer (hire plan-1)\n{file}\tBen · senior-developer (hire plan-2)");

        let under = holder_in(&listing, &root.join("src/held/deep/Theirs.java").to_string_lossy());
        let itself = holder_in(&listing, &root.join("src/One.java").to_string_lossy());

        assert_eq!(under.as_deref(), Some("Ada · developer (hire plan-1)"), "a file under a held folder");
        assert_eq!(itself.as_deref(), Some("Ben · senior-developer (hire plan-2)"), "the held file itself");
    }

    #[test]
    fn a_file_beside_what_is_held_is_free_and_a_name_that_only_begins_alike_is_not_under_it() {
        let root = std::env::temp_dir().join("jawata-held-test-b");
        let folder = comparable(&root.join("src/held"));
        let listing = format!("{folder}\tAda · developer (hire plan-1)");

        assert_eq!(holder_in(&listing, &root.join("src/free/Mine.java").to_string_lossy()), None, "a file beside it");
        assert_eq!(holder_in(&listing, &root.join("src/held-too/Mine.java").to_string_lossy()), None, "a folder whose name only begins alike");
        assert_eq!(holder_in("", &root.join("src/held/A.java").to_string_lossy()), None, "nothing is held");
        assert_eq!(holder_in("no tab in this line\n\t\n", &root.join("src/held/A.java").to_string_lossy()), None, "lines it cannot read");
    }

    #[test]
    fn a_path_written_with_dots_is_compared_as_the_file_it_names() {
        let root = std::env::temp_dir().join("jawata-held-test-c");
        let folder = comparable(&root.join("src/held"));
        let listing = format!("{folder}\tAda · developer (hire plan-1)");

        let dotted = root.join("src/free/../held/./A.java");
        assert_eq!(holder_in(&listing, &dotted.to_string_lossy()).as_deref(), Some("Ada · developer (hire plan-1)"));
    }

    #[test]
    fn the_refusal_names_the_file_the_holder_and_what_to_do() {
        let said = refusal("/ws/src/held/A.java", "Ada · developer (hire plan-1)");
        assert!(said.contains("/ws/src/held/A.java") && said.contains("Ada · developer (hire plan-1)"), "{said}");
        assert!(said.contains("Wait for its report") && said.contains("stop that hire"), "{said}");
    }
}
