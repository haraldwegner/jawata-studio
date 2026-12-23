//! A second start of the studio (7d-arch-4a): it hands over to the first and ends, and builds no store and no service.

/// The second start: the single-instance plugin hands the start over to the first studio, whose callback answers it, and this start
/// exits at once. It writes one line to the studio log and builds nothing else.
pub fn run(context: tauri::Context) {
    crate::studio_log::say("the studio is already running or starting: this start handed over to it and ends");
    if let Ok(paths) = crate::config::AppPaths::detect() {
        let waited = wait_for_the_first_studio(&paths.log_dir, std::time::Duration::from_secs(30), std::time::Duration::from_millis(50));
        if waited == Wait::TimedOut {
            crate::studio_log::say("second start: the first studio did not become ready in 30 s; handing over anyway");
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _argv, _cwd| {}))
        .setup(|app| {
            app.handle().exit(0);
            Ok(())
        })
        .run(context)
        .expect("error while handing a second start over to the first studio");
}

/// What the second start found when it waited for the first studio.
#[derive(Debug, PartialEq, Eq)]
pub enum Wait {
    Ready,
    TimedOut,
}

/// Waits until the first studio's heartbeat is fresh, or the timeout passes.
pub fn wait_for_the_first_studio(log_dir: &std::path::Path, timeout: std::time::Duration, poll: std::time::Duration) -> Wait {
    let file = crate::first_studio::heartbeat_file(log_dir);
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if crate::first_studio::heartbeat_is_fresh(&file, crate::field_view::now_millis(), std::process::id(), crate::runtime_manager::process_alive) {
            return Wait::Ready;
        }
        if std::time::Instant::now() >= deadline {
            return Wait::TimedOut;
        }
        std::thread::sleep(poll);
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn the_wait_is_ready_when_the_first_studio_writes_its_heartbeat() {
        let dir = crate::testdir::TestDir::new("jawata-studio-wait-ready");
        let log = dir.join("log");
        let file = crate::first_studio::heartbeat_file(&log);
        let writer = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            crate::first_studio::write_heartbeat(&file, std::os::unix::process::parent_id(), crate::field_view::now_millis()).unwrap();
        });
        let got = super::wait_for_the_first_studio(&log, std::time::Duration::from_secs(5), std::time::Duration::from_millis(20));
        writer.join().unwrap();
        assert_eq!(got, super::Wait::Ready, "a fresh heartbeat of another process is ready");
    }

    #[test]
    fn the_wait_times_out_when_no_heartbeat_comes() {
        let dir = crate::testdir::TestDir::new("jawata-studio-wait-none");
        let log = dir.join("log");
        let got = super::wait_for_the_first_studio(&log, std::time::Duration::from_millis(200), std::time::Duration::from_millis(20));
        assert_eq!(got, super::Wait::TimedOut, "no heartbeat file, no first studio");
    }

    #[test]
    fn the_wait_times_out_on_a_heartbeat_of_a_dead_earlier_studio() {
        let dir = crate::testdir::TestDir::new("jawata-studio-wait-stale");
        let log = dir.join("log");
        let file = crate::first_studio::heartbeat_file(&log);
        crate::first_studio::write_heartbeat(&file, 77, crate::field_view::now_millis() - 60_000).unwrap();
        let got = super::wait_for_the_first_studio(&log, std::time::Duration::from_millis(200), std::time::Duration::from_millis(20));
        assert_eq!(got, super::Wait::TimedOut, "a heartbeat 60 s old is a dead studio, not a ready one");
    }

    #[test]
    fn a_heartbeat_is_fresh_only_for_another_process_written_now() {
        let dir = crate::testdir::TestDir::new("jawata-studio-fresh");
        let file = dir.join("studio-heartbeat.txt");
        let now = crate::field_view::now_millis();
        let own = std::process::id();
        crate::first_studio::write_heartbeat(&file, own, now).unwrap();
        assert!(!crate::first_studio::heartbeat_is_fresh(&file, now, own, |_| true), "our own pid is not another studio");
        std::fs::write(&file, "garbage\n").unwrap();
        assert!(!crate::first_studio::heartbeat_is_fresh(&file, now, own, |_| true), "a file that is not a heartbeat is not fresh");
        crate::first_studio::write_heartbeat(&file, 77, now).unwrap();
        assert!(crate::first_studio::heartbeat_is_fresh(&file, now, own, |_| true), "another pid written now is fresh");
    }

    #[test]
    fn a_fresh_beat_of_a_dead_process_is_not_ready() {
        let dir = crate::testdir::TestDir::new("jawata-studio-dead");
        let file = dir.join("studio-heartbeat.txt");
        let now = crate::field_view::now_millis();
        let own = std::process::id();
        crate::first_studio::write_heartbeat(&file, 77, now - 1000).unwrap();
        assert!(!crate::first_studio::heartbeat_is_fresh(&file, now, own, |_| false), "a beat of a dead process is not ready");
        assert!(crate::first_studio::heartbeat_is_fresh(&file, now, own, |_| true), "the same beat of a live process is ready");
    }

    #[test]
    fn the_second_start_waits_for_the_first_studio_before_it_takes_the_name() {
        let source = include_str!("second_start.rs");
        let before_tests = &source[..source.find("#[cfg(test)]").unwrap()];
        let in_run = &before_tests[before_tests.find("pub fn run(").unwrap()..];
        let wait_at = in_run.find("wait_for_the_first_studio(").unwrap_or(usize::MAX);
        let init_at = in_run.find("tauri_plugin_single_instance::init(").unwrap();
        assert!(wait_at < init_at, "the second start waits for the first studio before it takes the name");
        assert!(
            before_tests.contains("second start: the first studio did not become ready in 30 s; handing over anyway"),
            "the second start says so when it hands over without the first studio"
        );
    }

    /// 7d-arch-4a: the module's text above its tests names no store, no service and no background job, and holds the hand-over and the exit.
    #[test]
    fn the_second_start_builds_no_store_and_no_service() {
        let source = include_str!("second_start.rs");
        let before_tests = &source[..source.find("#[cfg(test)]").unwrap()];
        for built in ["ConfigStore", "ManagerService", "ReleaseManager", "RuntimeManager", "backups_gc", "keep_heartbeat"] {
            assert!(!before_tests.contains(built), "the second start names {built}");
        }
        assert!(before_tests.contains("tauri_plugin_single_instance::init("), "the second start has no single-instance hand-over");
        assert!(before_tests.contains("exit(0)"), "the second start does not end after the hand-over");
    }
}
