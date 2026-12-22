//! A second start of the studio (7d-arch-4a): it hands over to the first and ends, and builds no store and no service.

/// The second start: the single-instance plugin hands the start over to the first studio, whose callback answers it, and this start
/// exits at once. It writes one line to the studio log and builds nothing else.
pub fn run(context: tauri::Context) {
    crate::studio_log::say("the studio is already running or starting: this start handed over to it and ends");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _argv, _cwd| {}))
        .setup(|app| {
            app.handle().exit(0);
            Ok(())
        })
        .run(context)
        .expect("error while handing a second start over to the first studio");
}

#[cfg(test)]
mod tests {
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
