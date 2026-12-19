//! Finds the engines and studios that earlier runs left running, and ends them (spec B5 requirement 7: after Stop all, no studio and no
//! engine of the studio's earlier runs is left running).
#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

/// One process of the listing: its number, its parent's number and the command line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub args: String,
    /// The identity the listing carried (boot id and start time); None when the listing did not carry one.
    pub identity: Option<String>,
}

/// What `end_leftovers_with` did: the numbers it ended, the numbers it skipped because their identity changed since the listing, and,
/// for each it could not end, the reason.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct LeftoverReport {
    pub ended: Vec<u32>,
    pub skipped: Vec<u32>,
    pub failed: Vec<(u32, String)>,
}

/// Where the leftovers are looked for: the studio's workspace root, the file name of the studio program, the studio's own pid, and the
/// programs that must never be selected (the AppImage file and the folder it is mounted at, and everything below that folder).
pub(crate) struct Earlier {
    pub workspace_root: PathBuf,
    pub studio_exe_name: String,
    pub own_pid: u32,
    pub protected_programs: Vec<String>,
}

/// The programs the studio must never end: the value of `APPIMAGE` and of `APPDIR` when each is set and not empty, in that order.
pub(crate) fn protected_programs_from(get: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    ["APPIMAGE", "APPDIR"].iter().filter_map(|name| get(name)).filter(|value| !value.is_empty()).collect()
}

/// A process is protected when the first word of its args is a protected program or lies below one, compared by whole path components.
fn is_protected(args: &str, protected: &[String]) -> bool {
    match args.split_whitespace().next() {
        Some(first) => protected.iter().any(|program| Path::new(first).starts_with(Path::new(program))),
        None => false,
    }
}

/// Reads the output of `ps -eo pid=,ppid=,args=`: a line is the pid, the ppid and the rest as args; a blank or malformed line is skipped.
pub(crate) fn parse_ps(text: &str) -> Vec<Proc> {
    parse_lines(text)
}

/// Reads the lines `<pid> <ppid> <command line>` that the PowerShell listing prints; a malformed line is skipped.
pub(crate) fn parse_powershell(text: &str) -> Vec<Proc> {
    parse_lines(text)
}

fn parse_lines(text: &str) -> Vec<Proc> {
    text.lines().filter_map(parse_line).collect()
}

fn parse_line(line: &str) -> Option<Proc> {
    let (pid_text, rest) = line.trim_start().split_once(char::is_whitespace)?;
    let rest = rest.trim_start();
    let (ppid_text, args) = match rest.split_once(char::is_whitespace) {
        Some((ppid_text, args)) => (ppid_text, args.trim_start()),
        None => (rest, ""),
    };
    Some(Proc { pid: pid_text.parse().ok()?, ppid: ppid_text.parse().ok()?, args: args.trim_end().to_string(), identity: None })
}

/// Fills in the identity the listing carries for one process.
fn with_identity(mut proc_: Proc) -> Proc {
    proc_.identity = crate::runtime_manager::process_identity(proc_.pid);
    proc_
}

/// Lists every process of the machine.
#[cfg(not(windows))]
pub(crate) fn list_processes() -> Result<Vec<Proc>, String> {
    let out = Command::new("ps")
        .args(["-eo", "pid=,ppid=,args="])
        .output()
        .map_err(|error| format!("failed to run ps: {error}"))?;
    if !out.status.success() {
        return Err(format!("ps exited with {}", out.status));
    }
    Ok(parse_ps(&String::from_utf8_lossy(&out.stdout)).into_iter().map(with_identity).collect())
}

/// Lists every process of the machine.
#[cfg(windows)]
pub(crate) fn list_processes() -> Result<Vec<Proc>, String> {
    let script = "Get-CimInstance Win32_Process | ForEach-Object { '{0} {1} {2}' -f $_.ProcessId,$_.ParentProcessId,$_.CommandLine }";
    let out = Command::new("powershell")
        .args(["-NoProfile", "-Command", script])
        .output()
        .map_err(|error| format!("failed to run powershell: {error}"))?;
    if !out.status.success() {
        return Err(format!("powershell exited with {}", out.status));
    }
    Ok(parse_powershell(&String::from_utf8_lossy(&out.stdout)).into_iter().map(with_identity).collect())
}

/// The processes that are leftovers of the earlier runs: an engine (`-jar` and `-data` under the root, strictly below it) or an earlier
/// studio (the first word of its args has the studio's file name). Protected processes are never selected.
pub(crate) fn select_leftovers(procs: &[Proc], earlier: &Earlier) -> Vec<Proc> {
    let protected = protected_pids(procs, earlier.own_pid);
    procs
        .iter()
        .filter(|p| !protected.contains(&p.pid))
        .filter(|p| !is_protected(&p.args, &earlier.protected_programs))
        .filter(|p| is_engine(&p.args, &earlier.workspace_root) || is_earlier_studio(&p.args, &earlier.studio_exe_name))
        .cloned()
        .collect()
}

/// Pids 0 and 1, the own pid and every ancestor of it by the ppid chain of the listing. Descendants of the own pid are NOT protected: an engine
/// started by this run is a leftover like any other (rule a, restated by the chief engineer).
fn protected_pids(procs: &[Proc], own_pid: u32) -> HashSet<u32> {
    let parent: HashMap<u32, u32> = procs.iter().map(|p| (p.pid, p.ppid)).collect();
    let mut protected: HashSet<u32> = HashSet::from([0, 1, own_pid]);
    let mut cur = own_pid;
    for _ in 0..procs.len() {
        match parent.get(&cur) {
            Some(&up) if up != cur => {
                protected.insert(up);
                cur = up;
            }
            _ => break,
        }
    }
    protected
}

/// An engine: `-jar` is one of the words, and the word after `-data` is a folder strictly under the workspace root, compared as a path.
fn is_engine(args: &str, root: &Path) -> bool {
    let words: Vec<&str> = args.split_whitespace().collect();
    if !words.contains(&"-jar") {
        return false;
    }
    words
        .windows(2)
        .any(|pair| pair[0] == "-data" && Path::new(pair[1]) != root && Path::new(pair[1]).starts_with(root))
}

/// An earlier studio: the file name of the first word of the args is the studio's file name.
fn is_earlier_studio(args: &str, studio_exe_name: &str) -> bool {
    args.split_whitespace()
        .next()
        .and_then(|first| Path::new(first).file_name())
        .and_then(|name| name.to_str())
        == Some(studio_exe_name)
}

/// Ends each selected process once, through `end`, and reports what ended and what did not.
pub(crate) fn end_leftovers_with(
    selected: &[Proc],
    end: &dyn Fn(u32) -> Result<(), String>,
    identity_now: &dyn Fn(u32) -> Option<String>,
) -> LeftoverReport {
    let mut seen = HashSet::new();
    let mut report = LeftoverReport::default();
    for proc_ in selected {
        if !seen.insert(proc_.pid) {
            continue;
        }
        if let Some(listed) = &proc_.identity {
            if identity_now(proc_.pid).as_ref() != Some(listed) {
                report.skipped.push(proc_.pid);
                continue;
            }
        }
        match end(proc_.pid) {
            Ok(()) => report.ended.push(proc_.pid),
            Err(reason) => report.failed.push((proc_.pid, reason)),
        }
    }
    report
}

/// Finds the leftovers in the listing of the machine and ends them with the studio's own `kill_pid`.
pub(crate) fn end_leftovers(earlier: &Earlier) -> Result<LeftoverReport, String> {
    let procs = list_processes()?;
    let selected = select_leftovers(&procs, earlier);
    Ok(end_leftovers_with(&selected, &|pid| crate::runtime_manager::kill_pid(pid), &crate::runtime_manager::process_identity))
}

/// May a test end processes here? Only inside the sandbox: the marker `JAWATA_SANDBOX=1` is set and the own pid is below 1000.
pub(crate) fn sandbox_ok(marker: Option<&str>, own_pid: u32) -> bool {
    marker == Some("1") && own_pid < 1000
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime_manager::{kill_pid, process_alive};
    use std::cell::RefCell;

    const STUDIO: &str = "jawata-studio-leftover-test";

    fn proc_(pid: u32, ppid: u32, args: &str) -> Proc {
        Proc { pid, ppid, args: args.to_string(), identity: None }
    }

    fn proc_with_identity(pid: u32, ppid: u32, args: &str, identity: &str) -> Proc {
        Proc { pid, ppid, args: args.to_string(), identity: Some(identity.to_string()) }
    }

    fn earlier(root: &str, own_pid: u32) -> Earlier {
        Earlier { workspace_root: PathBuf::from(root), studio_exe_name: STUDIO.to_string(), own_pid, protected_programs: Vec::new() }
    }

    fn earlier_studio_with(own_pid: u32, protected: &[&str]) -> Earlier {
        Earlier {
            workspace_root: PathBuf::from("/tmp/w"),
            studio_exe_name: "jawata-studio".to_string(),
            own_pid,
            protected_programs: protected.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn pids(procs: &[Proc]) -> Vec<u32> {
        let mut found: Vec<u32> = procs.iter().map(|p| p.pid).collect();
        found.sort();
        found
    }

    #[test]
    fn leftover_processes_parse_ps_reads_padded_lines_and_skips_blank_and_bad_ones() {
        let text = "  123     1 java -jar /x/engine.jar -data /w/old -port 9\n\n  abc 5 sleep 1\n    7   3 sleep 600\n";
        assert_eq!(
            parse_ps(text),
            vec![proc_(123, 1, "java -jar /x/engine.jar -data /w/old -port 9"), proc_(7, 3, "sleep 600")]
        );
    }

    #[test]
    fn leftover_processes_parse_powershell_reads_lines_and_skips_malformed_ones() {
        let text = "4242 4000 C:\\x\\java.exe -jar a.jar -data C:\\w\\old\n12 notanumber x\nlonely\n";
        assert_eq!(parse_powershell(text), vec![proc_(4242, 4000, "C:\\x\\java.exe -jar a.jar -data C:\\w\\old")]);
    }

    #[test]
    fn leftover_processes_select_picks_an_engine_the_own_engine_and_an_earlier_studio() {
        let procs = vec![
            proc_(201, 1, "java -jar /x/engine.jar -data /tmp/w/old-engine -port 9"),
            proc_(202, 1, "java -jar /x/engine.jar -data /tmp/w/windows-without-java -port 9"),
            proc_(203, 1, "/tmp/bin/jawata-studio-leftover-test"),
            proc_(204, 1, "/tmp/bin/jawata-studio-leftover-test (deleted) --x"),
        ];
        assert_eq!(pids(&select_leftovers(&procs, &earlier("/tmp/w", 100))), vec![201, 202, 203, 204]);
    }

    #[test]
    fn leftover_processes_select_picks_none_of_the_ancestors_or_foreign_processes() {
        let procs = vec![
            proc_(100, 50, "java -jar /x/engine.jar -data /tmp/w/own-proc"), // the own pid itself
            proc_(50, 1, "java -jar /x/engine.jar -data /tmp/w/ancestor"),   // an ancestor of the own pid
            proc_(300, 100, "java -jar /x/engine.jar -data /tmp/w/desc"),    // a descendant of the own pid: an engine of this run, selected (rule a restated)
            proc_(0, 0, "java -jar /x/engine.jar -data /tmp/w/zero"),
            proc_(1, 0, "java -jar /x/engine.jar -data /tmp/w/one"),
            proc_(400, 1, "java -jar /x/engine.jar -data /elsewhere/x"),
            proc_(401, 1, "java -jar /x/engine.jar -data /tmp/w-other/x"),
            proc_(402, 1, "java -jar /x/engine.jar -data /tmp/wx/y"),
            proc_(403, 1, "java -cp /x -data /tmp/w/nojar"),
            proc_(404, 1, "sleep 600"),
        ];
        assert_eq!(pids(&select_leftovers(&procs, &earlier("/tmp/w", 100))), vec![300]);
    }

    #[test]
    fn leftover_processes_end_with_reports_a_failed_pid_and_ends_each_once() {
        let selected = vec![proc_(11, 1, "a"), proc_(12, 1, "b"), proc_(13, 1, "c"), proc_(11, 1, "a")];
        let calls = RefCell::new(Vec::new());
        let end = |pid: u32| -> Result<(), String> {
            calls.borrow_mut().push(pid);
            if pid == 12 { Err("no".to_string()) } else { Ok(()) }
        };
        let report = end_leftovers_with(&selected, &end, &|_| None);
        assert_eq!(report.ended, vec![11, 13]);
        assert_eq!(report.failed, vec![(12, "no".to_string())]);
        assert_eq!(calls.into_inner(), vec![11, 12, 13]);
    }

    #[test]
    fn leftover_identity_changed_since_the_listing_is_skipped_and_not_ended() {
        let selected = vec![proc_with_identity(21, 1, "a", "a")];
        let calls = RefCell::new(Vec::new());
        let end = |pid: u32| -> Result<(), String> {
            calls.borrow_mut().push(pid);
            Ok(())
        };
        let report = end_leftovers_with(&selected, &end, &|_| Some("b".to_string()));
        assert!(calls.into_inner().is_empty(), "end was called: {report:?}");
        assert_eq!(report.skipped, vec![21], "report: {report:?}");
        assert!(report.ended.is_empty() && report.failed.is_empty(), "report: {report:?}");
    }

    #[test]
    fn leftover_identity_unchanged_since_the_listing_is_ended_and_not_skipped() {
        let selected = vec![proc_with_identity(22, 1, "a", "a")];
        let calls = RefCell::new(Vec::new());
        let end = |pid: u32| -> Result<(), String> {
            calls.borrow_mut().push(pid);
            Ok(())
        };
        let report = end_leftovers_with(&selected, &end, &|_| Some("a".to_string()));
        assert_eq!(calls.into_inner(), vec![22]);
        assert_eq!(report.ended, vec![22], "report: {report:?}");
        assert!(report.skipped.is_empty(), "report: {report:?}");
    }

    #[test]
    fn leftover_identity_gone_since_the_listing_is_skipped_and_not_ended() {
        let selected = vec![proc_with_identity(23, 1, "a", "a")];
        let calls = RefCell::new(Vec::new());
        let end = |pid: u32| -> Result<(), String> {
            calls.borrow_mut().push(pid);
            Ok(())
        };
        let report = end_leftovers_with(&selected, &end, &|_| None);
        assert!(calls.into_inner().is_empty(), "end was called: {report:?}");
        assert_eq!(report.skipped, vec![23], "report: {report:?}");
    }

    #[test]
    fn leftover_identity_not_listed_with_an_identity_is_ended_whatever_it_answers_now() {
        let selected = vec![proc_(24, 1, "a")];
        let calls = RefCell::new(Vec::new());
        let end = |pid: u32| -> Result<(), String> {
            calls.borrow_mut().push(pid);
            Ok(())
        };
        let report = end_leftovers_with(&selected, &end, &|_| Some("b".to_string()));
        assert_eq!(calls.into_inner(), vec![24]);
        assert_eq!(report.ended, vec![24], "report: {report:?}");
        assert!(report.skipped.is_empty(), "report: {report:?}");
    }

    #[test]
    fn leftover_identity_pid_listed_twice_is_ended_or_skipped_once() {
        let selected = vec![proc_with_identity(25, 1, "a", "a"), proc_with_identity(25, 1, "a", "a")];
        let calls = RefCell::new(Vec::new());
        let end = |pid: u32| -> Result<(), String> {
            calls.borrow_mut().push(pid);
            Ok(())
        };
        let report = end_leftovers_with(&selected, &end, &|_| Some("b".to_string()));
        assert!(calls.into_inner().is_empty());
        assert_eq!(report.skipped, vec![25], "report: {report:?}");
    }

    #[test]
    fn leftover_processes_sandbox_ok_only_for_the_marker_and_a_small_pid() {
        assert!(!sandbox_ok(None, 7));
        assert!(!sandbox_ok(Some("0"), 7));
        assert!(!sandbox_ok(Some("1"), 1000));
        assert!(sandbox_ok(Some("1"), 7));
    }

    #[test]
    fn leftover_processes_select_keeps_the_protected_running_studio_and_selects_only_the_earlier_one() {
        let procs = vec![
            proc_(100, 1, "/tmp/.mount_a/usr/bin/jawata-studio"),
            proc_(101, 1, "/home/x/.local/bin/jawata-studio"),
            proc_(102, 1, "/old/place/jawata-studio"),
        ];
        let selected = select_leftovers(&procs, &earlier_studio_with(100, &["/home/x/.local/bin/jawata-studio"]));
        assert_eq!(pids(&selected), vec![102]);
    }

    #[test]
    fn leftover_processes_select_protects_a_folder_by_whole_components_only() {
        let procs = vec![
            proc_(201, 1, "/tmp/.mount_a/usr/bin/jawata-studio"),
            proc_(202, 1, "/tmp/.mount_a2/usr/bin/jawata-studio"),
        ];
        let selected = select_leftovers(&procs, &earlier_studio_with(100, &["/tmp/.mount_a"]));
        assert_eq!(pids(&selected), vec![202]);
    }

    #[test]
    fn leftover_processes_protected_programs_from_reads_both_variables_in_order() {
        use std::collections::HashMap;
        let env: HashMap<&str, &str> = HashMap::from([("APPIMAGE", "/x/app.AppImage"), ("APPDIR", "/tmp/.mount_a")]);
        let get = |name: &str| env.get(name).map(|v| v.to_string());
        assert_eq!(protected_programs_from(&get), vec!["/x/app.AppImage".to_string(), "/tmp/.mount_a".to_string()]);
    }

    #[test]
    fn leftover_processes_protected_programs_from_skips_missing_and_empty_variables() {
        use std::collections::HashMap;
        let only_dir: HashMap<&str, &str> = HashMap::from([("APPDIR", "/tmp/.mount_a")]);
        let get_dir = |name: &str| only_dir.get(name).map(|v| v.to_string());
        assert_eq!(protected_programs_from(&get_dir), vec!["/tmp/.mount_a".to_string()]);
        let empty: HashMap<&str, &str> = HashMap::from([("APPIMAGE", ""), ("APPDIR", "")]);
        let get_empty = |name: &str| empty.get(name).map(|v| v.to_string());
        assert!(protected_programs_from(&get_empty).is_empty());
    }

    /// The stand-ins of the sandbox test: each is ended by its recorded pid when the test ends, even when an assertion fails.
    struct Stands(Vec<std::process::Child>);

    impl Drop for Stands {
        fn drop(&mut self) {
            for child in self.0.iter_mut() {
                if matches!(child.try_wait(), Ok(None)) {
                    let _ = kill_pid(child.id());
                    let _ = child.wait();
                }
            }
        }
    }

    /// Removes the test's folder when the test ends.
    struct Cleanup(PathBuf);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    #[test]
    #[ignore]
    fn leftover_processes_sandbox_ends_the_three_leftovers_and_no_other() {
        use std::os::unix::process::CommandExt;

        assert!(sandbox_ok(std::env::var("JAWATA_SANDBOX").ok().as_deref(), std::process::id()));
        let root = PathBuf::from(format!("/tmp/leftover-test-{}", std::process::id()));
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let _cleanup = Cleanup(root.clone());
        let mut stands = Stands(Vec::new());
        let with_arg0 = |arg0: String| std::process::Command::new("sleep").arg0(arg0).arg("600").spawn().unwrap();
        stands.0.push(with_arg0(format!("java -jar /x/engine.jar -data {}/old-engine -port 9", root.display())));
        stands.0.push(with_arg0(format!("java -jar /x/engine.jar -data {}/windows-without-java -port 9", root.display())));
        stands.0.push(with_arg0(format!("{}/bin/{}", root.display(), STUDIO)));
        stands.0.push(with_arg0("java -jar /x/engine.jar -data /elsewhere/workspaces/x -port 9".to_string()));
        stands.0.push(std::process::Command::new("sleep").arg("600").spawn().unwrap());
        let recorded: Vec<u32> = stands.0.iter().map(|child| child.id()).collect();
        let (leftover_pids, kept_pids) = (recorded[..3].to_vec(), recorded[3..].to_vec());

        let report = end_leftovers(&Earlier {
            workspace_root: root.clone(),
            studio_exe_name: STUDIO.to_string(),
            own_pid: std::process::id(),
            protected_programs: Vec::new(),
        })
        .unwrap();
        let mut ended = report.ended.clone();
        ended.sort();
        let mut expected = leftover_pids.clone();
        expected.sort();
        assert_eq!(ended, expected, "report: {report:?}");
        assert!(report.failed.is_empty(), "report: {report:?}");
        for index in 0..3 {
            stands.0[index].wait().unwrap();
            assert!(!process_alive(leftover_pids[index]), "pid {} is still alive", leftover_pids[index]);
        }
        for pid in kept_pids {
            assert!(process_alive(pid), "pid {pid} was ended but must survive");
        }
    }
}
