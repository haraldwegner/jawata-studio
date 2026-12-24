//! The studio that could not load its own files at start-up: it opens its window, says which file and why, and does
//! nothing else.
//!
//! It deliberately has no manager service. Going on with default values would act on choices the person never made
//! (deploying into agents they had switched off, taking the autostart entry away) and would sooner or later write
//! those defaults over their file. So nothing here reads settings or writes a file: the person repairs the file, or
//! moves it away, and starts the studio again. Before this, a settings.json without a `version` field made the
//! studio panic with no window and no message.

use tauri::{AppHandle, Manager, Runtime};

// The page's half is src/lib/components/StartupProblem.svelte, chosen in src/main.ts.

/// Why this start stopped short. Managed only by the setup of `run()` in lib.rs, through [`show_in`].
struct StartupProblem(String);

/// What the page asks before it draws anything: `None` is a studio that started normally.
#[tauri::command]
pub fn startup_problem<R: Runtime>(app: AppHandle<R>) -> Option<String> {
    app.try_state::<StartupProblem>().map(|stopped| stopped.0.clone())
}

/// Makes the running app a studio that says `problem`: the state the page asks about, and the studio log line.
fn tell<R: Runtime>(app: &AppHandle<R>, problem: String) {
    crate::studio_log::say(&format!("studio could not start: {problem}"));
    app.manage(StartupProblem(problem));
}

/// Makes the running app say `problem` and shows its window. Shown also for a `--background` launch: there is no tray here, so a
/// hidden window would be a process nobody can see or end. A second launch raises this window (the person has to close it before a
/// repaired file is read).
pub fn show_in<R: Runtime>(app: &AppHandle<R>, problem: String) {
    tell(app, problem);
    crate::show_main_window(app);
}

#[cfg(test)]
mod tests {
    // Not built on Windows: see the note on `canary_duty_tests` in lib.rs.
    #[cfg(not(windows))]
    #[test]
    fn tell_makes_the_running_app_say_the_problem() {
        let app = tauri::test::mock_app();
        super::tell(&app.handle().clone(), "settings.json has no version".to_string());
        assert_eq!(
            super::startup_problem(app.handle().clone()),
            Some("settings.json has no version".to_string()),
            "the page is told the problem"
        );
    }

    /// `run` cannot be run without a display. What can be held is the wiring: a config store that does not load
    /// leads (in the setup of `run()`) to `startup_problem::show_in(` and not to a panic, and the page asks before it draws.
    #[test]
    fn a_config_store_that_does_not_load_opens_the_window_instead_of_panicking() {
        let source = include_str!("lib.rs");
        let from = source.find("pub fn run() {").unwrap();
        let end = from + source[from..].find("/// Ask the canary thread for a round NOW").unwrap();
        let run = &source[from..end];
        assert!(!run.contains("failed to initialize config store"), "run() must not panic on a file it cannot read");
        let problem = run.find("Begin::Problem(problem) =>").expect("the setup of run() answers a problem");
        assert!(
            run[problem..].find("startup_problem::show_in(").is_some_and(|shown| shown < 200),
            "the setup must show the person why"
        );
        assert!(
            source.contains("startup_problem::startup_problem,"),
            "the normal studio answers the page's question too"
        );
        let page = include_str!("../../src/main.ts");
        assert!(page.contains("startupProblem()") && page.contains("StartupProblemView"), "the page shows the answer");
    }

    // Not built on Windows: see the note on `canary_duty_tests` in lib.rs.
    #[cfg(not(windows))]
    #[test]
    fn a_settings_file_without_a_version_is_named_with_its_reason_and_left_as_it_was() {
        let dir = crate::testdir::TestDir::new("jawata-studio-startup-problem");
        let settings = dir.join("settings.json");
        let written = "{\n  \"updatePolicy\": \"ask\",\n  \"autoCheckForUpdates\": false\n}\n";
        std::fs::write(&settings, written).unwrap();
        let reason = crate::config::ConfigStore::in_directory(&dir)
            .err()
            .expect("control: this file does not load");

        let stopped = tauri::test::mock_app();
        super::tell(&stopped.handle().clone(), reason);
        let told = super::startup_problem(stopped.handle().clone()).expect("the page is told");

        assert!(told.contains(&settings.display().to_string()), "it names the file: {told}");
        assert!(told.contains("version"), "and the reason: {told}");
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), written, "the person's file is as they left it");
        let normal = tauri::test::mock_app();
        assert_eq!(super::startup_problem(normal.handle().clone()), None, "a studio that started has nothing to say");
    }
}
