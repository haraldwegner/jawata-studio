//! Drives the engine's compaction run: starts `<java> <props> -jar <engine jar> --compact-store`,
//! hands each `COMPACT ` line of its stdout to a callback as it arrives, and reports its exit code.
//! The studio opens and locates no store file itself; this module only runs the engine's process.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// How long `cancel` waits after closing the child's stdin before it kills the child.
pub const CANCEL_GRACE: Duration = Duration::from_secs(10);

/// Prefix of every line of the engine's compaction protocol.
pub const COMPACT_PREFIX: &str = "COMPACT ";

/// One compaction run of the engine, from its start to its exit.
pub struct StoreCompaction {
    child: Arc<Mutex<Child>>,
    stdin: Mutex<Option<ChildStdin>>,
    grace: Duration,
    reader: Mutex<Option<thread::JoinHandle<()>>>,
    last: Arc<Mutex<Option<String>>>,
}

impl StoreCompaction {
    /// Starts the engine's compaction process with the default cancel grace, see `start_with_grace`.
    pub fn start(
        java: &str,
        jar: &str,
        props: &[String],
        on_line: impl FnMut(&str) + Send + 'static,
    ) -> Result<Self, String> {
        Self::start_with_grace(java, jar, props, CANCEL_GRACE, on_line)
    }

    /// Starts `<java> <props> -jar <jar> --compact-store` and calls `on_line` with each COMPACT line in arrival order.
    /// `grace` is how long `cancel` waits after closing stdin before it kills the child.
    pub fn start_with_grace(
        java: &str,
        jar: &str,
        props: &[String],
        grace: Duration,
        mut on_line: impl FnMut(&str) + Send + 'static,
    ) -> Result<Self, String> {
        let mut child = Command::new(java)
            .args(props)
            .arg("-jar")
            .arg(jar)
            .arg("--compact-store")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("could not start {java}: {e}"))?;
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().ok_or_else(|| "no stdout pipe".to_string())?;
        let last = Arc::new(Mutex::new(None));
        let sink = last.clone();
        let reader = thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if line.starts_with(COMPACT_PREFIX) {
                    *sink.lock().unwrap() = Some(line.clone());
                    on_line(&line);
                }
            }
        });
        Ok(Self {
            child: Arc::new(Mutex::new(child)),
            stdin: Mutex::new(stdin),
            grace,
            reader: Mutex::new(Some(reader)),
            last,
        })
    }

    /// The last COMPACT line the child printed, if it printed any.
    pub fn last_line(&self) -> Option<String> {
        self.last.lock().unwrap().clone()
    }

    /// Waits for the end of the child and answers its exit code (-1 when it was killed by a signal).
    pub fn outcome(&self) -> i32 {
        let reader = self.reader.lock().unwrap().take();
        if let Some(handle) = reader {
            let _ = handle.join();
        }
        loop {
            if let Some(status) = self.child.lock().unwrap().try_wait().expect("try_wait on the compaction child") {
                return status.code().unwrap_or(-1);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Closes the child's stdin; after the grace period, kills the child if it has not ended.
    pub fn cancel(&self) {
        drop(self.stdin.lock().unwrap().take());
        let child = self.child.clone();
        let grace = self.grace;
        thread::spawn(move || {
            thread::sleep(grace);
            let mut child = child.lock().unwrap();
            if let Ok(None) = child.try_wait() {
                let _ = child.kill();
            }
        });
    }
}

/// The run the studio is waiting for, if any: the quit dialog's cancel reaches it through `cancel_running`.
static RUNNING: Mutex<Option<Arc<StoreCompaction>>> = Mutex::new(None);

/// Records the run the studio is waiting for, or clears it with `None`.
pub fn set_running(run: Option<Arc<StoreCompaction>>) {
    *RUNNING.lock().unwrap() = run;
}

/// Cancels the run the studio is waiting for; does nothing when none runs.
pub fn cancel_running() {
    let run = RUNNING.lock().unwrap().clone();
    if let Some(run) = run {
        run.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    #[cfg(unix)]
    use std::path::PathBuf;

    /// Held by every test that writes a stand-in script and spawns a process, from the write until the spawn has returned:
    /// a fork by a parallel test could otherwise inherit the script's open write handle, and exec then fails with
    /// "Text file busy".
    #[cfg(unix)]
    static SPAWN_LOCK: Mutex<()> = Mutex::new(());

    /// Writes a shell script as the stand-in for the java program and answers its path.
    #[cfg(unix)]
    fn stand_in(name: &str, body: &str) -> String {
        let dir: PathBuf = std::env::temp_dir().join(format!("jawata-studio-compaction-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("java.sh");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path.to_string_lossy().into_owned()
    }

    /// A callback that collects every line it is handed, for the test to read back.
    fn collector() -> (Arc<Mutex<Vec<String>>>, impl FnMut(&str) + Send + 'static) {
        let lines = Arc::new(Mutex::new(Vec::new()));
        let sink = lines.clone();
        (lines, move |line: &str| sink.lock().unwrap().push(line.to_string()))
    }

    #[cfg(unix)]
    #[test]
    fn every_compact_line_reaches_the_callback_in_order_and_exit_zero() {
        let _spawn = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let java = stand_in(
            "three-lines",
            "echo 'COMPACT store /x 10 bytes'\necho 'COMPACT counted 3 entries'\necho 'COMPACT done: 10 -> 5 bytes in 1 s, 3 entries'\nexit 0",
        );
        let (lines, on_line) = collector();
        let run = StoreCompaction::start(&java, "engine.jar", &[], on_line).expect("the stand-in starts");
        assert_eq!(run.outcome(), 0);
        assert_eq!(
            *lines.lock().unwrap(),
            vec![
                "COMPACT store /x 10 bytes".to_string(),
                "COMPACT counted 3 entries".to_string(),
                "COMPACT done: 10 -> 5 bytes in 1 s, 3 entries".to_string(),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn exit_four_after_held_line_gives_code_four_and_last_line() {
        let _spawn = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let java = stand_in("held","echo 'COMPACT held: x'\nexit 4");
        let (_lines, on_line) = collector();
        let run = StoreCompaction::start(&java, "engine.jar", &[], on_line).expect("the stand-in starts");
        assert_eq!(run.outcome(), 4);
        assert_eq!(run.last_line().as_deref(), Some("COMPACT held: x"));
    }

    #[cfg(unix)]
    #[test]
    fn cancel_closes_stdin_so_the_child_ends_without_a_kill() {
        let _spawn = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let java = stand_in("stdin","cat > /dev/null\necho 'COMPACT cancelled'\nexit 3");
        let (_lines, on_line) = collector();
        let run = StoreCompaction::start_with_grace(&java, "engine.jar", &[], Duration::from_secs(30), on_line)
            .expect("the stand-in starts");
        run.cancel();
        assert_eq!(run.outcome(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn cancel_kills_a_child_that_ignores_stdin_after_grace() {
        let _spawn = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let java = stand_in("ignores","exec sleep 30");
        let (_lines, on_line) = collector();
        let run = StoreCompaction::start_with_grace(&java, "engine.jar", &[], Duration::from_millis(200), on_line)
            .expect("the stand-in starts");
        run.cancel();
        assert_eq!(run.outcome(), -1);
    }

    #[test]
    fn missing_program_answers_an_error_naming_it() {
        #[cfg(unix)]
        let _spawn = SPAWN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (_lines, on_line) = collector();
        let err = StoreCompaction::start("/nonexistent/jawata-java", "engine.jar", &[], on_line)
            .err()
            .expect("a missing program is an error");
        assert!(err.contains("/nonexistent/jawata-java"), "error was: {err}");
    }
}
