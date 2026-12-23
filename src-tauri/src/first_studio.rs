//! The second start of the studio answers for a first one that hangs.
//!
//! The first studio keeps a heartbeat file that it refreshes only while its main thread answers. A second start reads that
//! file before the window system starts, and says so when a live process holds a heartbeat that has gone stale.

use std::path::{Path, PathBuf};

/// A heartbeat older than this, held by a live process, is a studio that has stopped answering.
pub const HEARTBEAT_STALE_MS: u64 = 15_000;

/// Where the heartbeat of the studio lives: beside its log.
pub fn heartbeat_file(log_dir: &Path) -> PathBuf {
    log_dir.join("studio-heartbeat.txt")
}

/// Writes `<pid> <now_ms>` to the heartbeat file, replacing it.
pub fn write_heartbeat(file: &Path, pid: u32, now_ms: u64) -> std::io::Result<()> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(file, format!("{pid} {now_ms}\n"))
}

/// The message a second start gives when the first studio holds a stale heartbeat, or nothing.
pub fn second_start_says(file: &Path, now_ms: u64, own_pid: u32, alive: impl Fn(u32) -> bool) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let mut parts = text.split_whitespace();
    let pid: u32 = parts.next()?.parse().ok()?;
    let ms: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || pid == own_pid || !alive(pid) {
        return None;
    }
    let age_ms = now_ms.saturating_sub(ms);
    if age_ms <= HEARTBEAT_STALE_MS {
        return None;
    }
    let seconds = age_ms / 1000;
    Some(format!(
        "The studio that is already running (process {pid}) has not answered for {seconds} seconds, so this start ended. End that process, then start the studio again."
    ))
}

/// Whether the heartbeat file holds a fresh beat of another process: `<pid> <ms>`, pid not ours, age within the limit, process alive.
pub fn heartbeat_is_fresh(file: &Path, now_ms: u64, own_pid: u32, alive: impl Fn(u32) -> bool) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else {
        return false;
    };
    let mut parts = text.split_whitespace();
    let (Some(pid), Some(ms), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let (Ok(pid), Ok(ms)) = (pid.parse::<u32>(), ms.parse::<u64>()) else {
        return false;
    };
    pid != own_pid && now_ms.saturating_sub(ms) <= HEARTBEAT_STALE_MS && alive(pid)
}

/// Tells the person a message: the studio log and, best effort, the desktop.
pub fn tell_the_person(message: &str) {
    crate::studio_log::say(message);
    #[cfg(target_os = "linux")]
    {
        let _ = std::process::Command::new("notify-send").arg("jawata-studio").arg(message).status();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("osascript")
            .arg("-e")
            .arg(format!("display notification \"{message}\" with title \"jawata-studio\""))
            .status();
    }
}

/// Keeps the heartbeat of the running studio: refreshed only while the main thread answers.
pub fn keep_heartbeat<R: tauri::Runtime>(app: tauri::AppHandle<R>, file: PathBuf) {
    std::thread::spawn(move || loop {
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let _ = app.run_on_main_thread(move || {
            let _ = tx.send(());
        });
        if let Ok(()) = rx.recv_timeout(std::time::Duration::from_secs(2)) {
            let _ = write_heartbeat(&file, std::process::id(), crate::field_view::now_millis());
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[cfg(unix)]
    #[test]
    fn second_start_says_the_first_hangs() {
        let dir = crate::testdir::TestDir::new("jawata-studio-first-hangs");
        let file = dir.join("studio-heartbeat.txt");
        let mut child = Command::new("sleep").arg("30").spawn().expect("spawn sleep");
        let pid = child.id();
        let now_ms = 1_000_000u64;
        write_heartbeat(&file, pid, now_ms - 60_000).unwrap();
        let said = second_start_says(&file, now_ms, std::process::id(), crate::runtime_manager::process_alive);
        let _ = child.kill();
        let _ = child.wait();
        let text = said.expect("a heartbeat 60 s old, held by a live process, is told");
        assert!(text.contains(&pid.to_string()), "it names the process: {text}");
        assert!(text.contains("has not answered"), "it says the first has not answered: {text}");
    }

    #[test]
    fn second_start_stays_silent_when_the_first_answers_or_is_gone() {
        let dir = crate::testdir::TestDir::new("jawata-studio-first-silent");
        let file = dir.join("studio-heartbeat.txt");
        let now_ms = 1_000_000u64;
        let own = 4242u32;
        let alive = |_pid: u32| true;
        let dead = |_pid: u32| false;

        write_heartbeat(&file, 77, now_ms - 5_000).unwrap();
        assert_eq!(second_start_says(&file, now_ms, own, alive), None, "a heartbeat 5 s old answers");

        write_heartbeat(&file, 77, now_ms - 60_000).unwrap();
        assert_eq!(second_start_says(&file, now_ms, own, dead), None, "a stale heartbeat of a dead process is not hanging");

        write_heartbeat(&file, own, now_ms - 60_000).unwrap();
        assert_eq!(second_start_says(&file, now_ms, own, alive), None, "our own heartbeat is not another studio");

        let _ = std::fs::remove_file(&file);
        assert_eq!(second_start_says(&file, now_ms, own, alive), None, "no heartbeat, nothing to say");

        std::fs::write(&file, "garbage\n").unwrap();
        assert_eq!(second_start_says(&file, now_ms, own, alive), None, "a file that is not a heartbeat is not read");
    }
}
