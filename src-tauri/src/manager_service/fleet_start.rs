//! The fleet start: the one owner of the queue of workspaces a start has not started yet, of the wait it is in, and of the
//! loop that brings the workspaces up one at a time (R-S, arch-1). A child module of `manager_service`, so it reads
//! `ManagerService`'s private items; it reaches the runtime manager only through [`StartPort`].

use super::ManagerService;
use crate::{
    config::ProjectRecord,
    runtime_manager::{EngineReadiness, RuntimePhase},
};
use std::{
    cell::Cell,
    collections::{HashSet, VecDeque},
    sync::{Mutex, MutexGuard},
};

/// One wait of a fleet start, as it is running: the workspace waited for, the workspace waiting, when it began, its limit.
struct ActiveWait {
    before: String,
    next: String,
    started: std::time::Instant,
    limit_secs: u64,
}

/// What a fleet start holds, behind the one mutex of [`FleetStart`].
#[derive(Default)]
struct FleetStartState {
    /// 28hb-98: the workspaces a running fleet start has not started yet. A fleet start brings them up one at a
    /// time, so until its turn a workspace is stopped while it is about to run; the verdict reads this to tell
    /// "waiting its turn" from "switched off". Set when the fleet start begins, one name taken out as each
    /// workspace is started, emptied when the start ends however it ends.
    queued: Vec<String>,
    /// The wait a fleet start is in now, for the queue's row text (B4): set just before the wait, cleared when it returns.
    active: Option<ActiveWait>,
    /// B4 (C1.1-4 F2): how many times a stop has ended the running start (Stop and Stop all count one each).
    stops: u64,
    /// The `stops` the running start has taken into account: a stop it has not yet seen makes `stops` differ, and the
    /// start then drops the project it holds and walks only what was asked after the stop.
    seen_stops: u64,
    /// C1.1-4 F4: whether a start is running (walking its workspaces); a start asked while one runs joins it.
    running: bool,
    /// C1.1-4 F4: the projects the running start still has to walk, in order; a joining start appends to it.
    remaining: VecDeque<ProjectRecord>,
    /// C1.1-4 F4: the workspaces the running start walks or has walked; a workspace in it is not queued a second time.
    walking: HashSet<String>,
}

impl FleetStartState {
    /// A start becomes the running one: its queue, its projects to walk and its walked workspaces begin empty, and the stops
    /// that came before it are no stops of its own.
    fn begin_run(&mut self) {
        self.running = true;
        self.seen_stops = self.stops;
        self.queued.clear();
        self.remaining.clear();
        self.walking.clear();
    }
}

/// What the loop of a fleet start asks of the service it starts for: the projects, the `workspace.json` write, whether a
/// project is stopped, the spawn, and the repaint of the tray.
pub(super) trait StartPort {
    /// Every project of the config store.
    fn projects(&self) -> Vec<ProjectRecord>;
    /// Writes the `workspace.json` of one workspace.
    fn write_workspace(&self, workspace: &str) -> Result<(), String>;
    /// Whether the project's runtime is stopped now; true when its runtime does not resolve.
    fn is_stopped(&self, project: &ProjectRecord) -> bool;
    /// Starts the project's runtime.
    fn spawn(&self, project: &ProjectRecord) -> Result<(), String>;
    /// Has the tray repaint: what is about to start changed.
    fn changed(&self);
}

impl StartPort for ManagerService {
    fn projects(&self) -> Vec<ProjectRecord> {
        self.config_store.list_projects()
    }

    fn write_workspace(&self, workspace: &str) -> Result<(), String> {
        self.write_workspace_json_for(workspace)
    }

    fn is_stopped(&self, project: &ProjectRecord) -> bool {
        self.resolve_runtime_reference(project)
            .ok()
            .and_then(|reference| self.runtime_manager.get_runtime_status(&reference).ok())
            .map_or(true, |status| matches!(status.phase, RuntimePhase::Stopped))
    }

    fn spawn(&self, project: &ProjectRecord) -> Result<(), String> {
        self.write_forwarder_routes();
        let launch_request = self.resolve_launch_request(project)?;
        let started = self.runtime_manager.start_runtime(&launch_request).map(|_| ());
        self.write_forwarder_routes();
        started
    }

    fn changed(&self) {
        crate::notify_runtime_changed();
    }
}

/// The owner of a fleet start: its queue, its active wait and its loop.
pub(super) struct FleetStart {
    state: Mutex<FleetStartState>,
}

impl FleetStart {
    pub(super) fn new() -> Self {
        Self { state: Mutex::new(FleetStartState::default()) }
    }

    /// 28hb-98: the workspaces a running fleet start has not started yet; empty when none is going.
    pub(super) fn queued_now(&self) -> Vec<String> {
        self.state.lock().map(|state| state.queued.clone()).unwrap_or_default()
    }

    /// Replaces the queue of a fleet start and has the tray repaint: what is about to start changed.
    #[cfg(test)] // test receiver: the loop reaches the queue through FleetStart
    pub(super) fn set_queued(&self, workspaces: Vec<String>) {
        self.replace_queue(workspaces);
        crate::notify_runtime_changed();
    }

    /// Replaces the queue and nothing else.
    #[cfg(test)] // test receiver: the loop reaches the queue through FleetStart
    fn replace_queue(&self, workspaces: Vec<String>) {
        if let Ok(mut state) = self.state.lock() {
            state.queued = workspaces;
        }
    }

    /// The state, also when a thread that held it panicked: the state is plain data and stays usable.
    fn lock(&self) -> MutexGuard<'_, FleetStartState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// B4 (C1.1-4 F2): a stop ends the running start: counts the stop and empties the queue and the projects still to walk.
    /// A start asked after it adds its own work to the emptied queue and is walked (F4).
    pub(super) fn cancel(&self) {
        {
            let mut state = self.lock();
            state.stops += 1;
            state.queued.clear();
            state.remaining.clear();
            state.walking.clear();
        }
        crate::notify_runtime_changed();
    }

    /// B4 (C1.1-4 F2): whether a stop has come that the running start has not yet taken into account.
    pub(super) fn is_cancelled(&self) -> bool {
        let state = self.lock();
        state.stops != state.seen_stops
    }

    /// C1.1-4 F4: whether a start is running now.
    pub(super) fn is_running(&self) -> bool {
        self.state.lock().map(|state| state.running).unwrap_or(false)
    }

    /// Takes one workspace out of the queue: it is being started now, so its own phase says what it is doing.
    pub(super) fn unqueue(&self, workspace: &str) {
        if let Ok(mut state) = self.state.lock() {
            state.queued.retain(|waiting| waiting != workspace);
        }
    }

    /// B4 (4.2b): the wait a fleet start is in now, for the queue's row text.
    pub(super) fn begin_active_wait(&self, before: &str, next: &str, started: std::time::Instant, limit_secs: u64) {
        if let Ok(mut state) = self.state.lock() {
            state.active = Some(ActiveWait {
                before: before.to_string(),
                next: next.to_string(),
                started,
                limit_secs,
            });
        }
    }

    /// B4 (4.2b): ends the active wait.
    pub(super) fn end_active_wait(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.active = None;
        }
    }

    /// B4 (4.2b): one wait per queued workspace, for the rows. The workspace whose wait is running carries the workspace it
    /// waits for and the seconds left; each other queued workspace waits for the one before it in the queue and carries no seconds (R-A8).
    pub(super) fn queue_waits(&self, limit_secs: u64) -> Vec<crate::runtime_manager::QueueWait> {
        let queued = self.queued_now();
        let active = self.state.lock().ok().and_then(|guard| guard.active.as_ref().map(|wait| (wait.before.clone(), wait.next.clone(), wait.started, wait.limit_secs)));
        queued
            .iter()
            .enumerate()
            .map(|(index, name)| match &active {
                Some((before, next, started, wait_limit)) if next == name => crate::runtime_manager::QueueWait {
                    workspace: name.clone(),
                    waiting_for: before.clone(),
                    left_secs: Some(wait_limit.saturating_sub(started.elapsed().as_secs())),
                    limit_secs: *wait_limit,
                },
                _ => crate::runtime_manager::QueueWait {
                    workspace: name.clone(),
                    waiting_for: if index == 0 { String::new() } else { queued[index - 1].clone() },
                    left_secs: None,
                    limit_secs,
                },
            })
            .collect()
    }

    /// The fleet start with its wait handed in — `wait_for_next` is called with the first
    /// project of the PREVIOUS workspace and the name of the workspace about to start, before
    /// that workspace is started (REL44-12, B4). The seam exists so a test can see the wait fire
    /// without a resident to wait for.
    pub(super) fn run(
        &self,
        port: &dyn StartPort,
        only: Option<&HashSet<String>>,
        wait_for_next: &mut dyn FnMut(&ProjectRecord, &str),
    ) -> Vec<String> {
        // C1.1-4 F4: one start at a time. A start asked while one runs JOINS it: it adds its workspaces that are not
        // queued yet to the running start's queue, walks nothing itself and returns; the queue and the waiting rows stay one.
        let mut is_runner = {
            let mut state = self.lock();
            if state.running {
                false
            } else {
                state.begin_run();
                true
            }
        };
        // Whether this call has nothing left to clean up: a joiner never has. A runner sets it when its walk has ended normally
        // (the end of the walk has then set `running` false itself); a runner that ends abnormally (a panic in the wait or
        // the spawn) is cleaned up by the drop below, so a queue left behind does not hold the tray at "waiting to start".
        let finished = Cell::new(!is_runner);
        struct QueueEmptiedAtTheEnd<'a>(&'a FleetStart, &'a dyn StartPort, &'a Cell<bool>);
        impl Drop for QueueEmptiedAtTheEnd<'_> {
            fn drop(&mut self) {
                if !self.2.get() {
                    let mut state = self.0.lock();
                    state.queued.clear();
                    state.remaining.clear();
                    state.walking.clear();
                    state.running = false;
                }
                self.1.changed();
            }
        }
        let _queue = QueueEmptiedAtTheEnd(self, port, &finished);

        let projects: Vec<ProjectRecord> = port
            .projects()
            .into_iter()
            .filter(|p| only.map_or(true, |set| set.contains(&p.workspace_name)))
            .collect();
        let mut errors = Vec::new();

        // Write workspace.json files first — once per distinct workspace.
        let mut workspaces_written: HashSet<String> = HashSet::new();
        for project in &projects {
            if workspaces_written.insert(project.workspace_name.clone()) {
                if let Err(e) = port.write_workspace(&project.workspace_name) {
                    errors.push(format!("{}: {e}", project.workspace_name));
                }
            }
        }

        // STAGGERED, because starting them together is what made the machine
        // unusable. Measured 2026-09-01, seventeen minutes after v4.0.0
        // published: studio restarted all three residents onto the new engine
        // at the same instant and each began a cold workspace import — 189%,
        // 211% and 133% CPU plus children, roughly ten of twenty cores, load
        // average 17, and a machine its owner described as stuck for minutes.
        //
        // The total work is unchanged; only its CONCENTRATION is. That is the
        // whole point — the peak is what a person feels, and three cold imports
        // beginning in the same second is a peak nobody asked for. It scales
        // the wrong way too: the more workspaces a user has, the worse the
        // simultaneous start, and this machine holds three against 290
        // repositories.
        //
        // The delay is between DISTINCT WORKSPACES, not projects: several
        // projects sharing a workspace collapse into one spawn, and the ones
        // that merely join a running process cost nothing to wait for.
        //
        // Studio is only half of this. The engine's own fix (jawata-mcp) makes
        // each re-import cheap by remembering resolved classpaths across a
        // restart; this stops the cheap-but-not-free work from landing all at
        // once. Neither alone is enough: staggering three expensive imports
        // still burns the cores in sequence, and three cheap ones starting
        // together still spike.
        //
        // REL44-12 (2026-10-15): the fixed ten-second gap spaced the SPAWNS and not the
        // IMPORTS — measured four minutes after a tray restart, the three residents had averaged
        // 178%, 367% and 266% CPU, about eight of twenty cores, and the machine stood still for
        // five minutes. A cold import takes minutes, so ten seconds apart is still all at once.
        // B4: the next workspace starts when the previous one's engine is UP (its health_check
        // answers, or its READY line shows), or when NEXT_START_LIMIT_SECS has passed, whichever
        // comes first. It never waits for the import to finish. `JAWATA_STUDIO_START_STAGGER_MS=0` still means "no
        // spacing at all", for a caller that wants every workspace started at once.
        let stagger = std::env::var("JAWATA_STUDIO_START_STAGGER_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok());
        let spacing_off = stagger == Some(0);
        if let Some(ms) = stagger.filter(|ms| *ms > 0) {
            // A spacing set before REL44-12 is not silently dropped: the variable now reads only
            // 0, and someone who set another value should learn it no longer does anything.
            eprintln!(
                "jawata-studio: JAWATA_STUDIO_START_STAGGER_MS={ms} is not read any more — the \
                 next workspace starts when the previous one's engine is up or the limit has passed; only 0 \
                 (start them all at once) is read"
            );
        }
        // 28hb-98: what this start is about to bring up is said BEFORE the first workspace is
        // started, and each name is taken out as its workspace is started. Until its turn a
        // workspace is stopped, and without this the tray read it as switched off by choice:
        // one healthy and two waiting showed "this is how it stays" in the middle of a start.
        // Only a workspace that is stopped now is queued; one that already runs is not waiting.
        let mut requested: Vec<(String, bool)> = Vec::new();
        for project in &projects {
            if !requested.iter().any(|(workspace, _)| *workspace == project.workspace_name) {
                requested.push((project.workspace_name.clone(), port.is_stopped(project)));
            }
        }
        // C1.1-4 F4: the one place work enters the queue. A workspace the running start already walks (or has walked) is not
        // added a second time. A start that found none running when it began but finds one now joins it; one that finds none
        // now becomes the runner (a start that ended in between would otherwise leave this one's work unwalked).
        {
            let mut state = self.lock();
            if !is_runner && !state.running {
                state.begin_run();
                is_runner = true;
                finished.set(false);
            }
            for (workspace, stopped) in &requested {
                if !state.walking.insert(workspace.clone()) {
                    continue;
                }
                state
                    .remaining
                    .extend(projects.iter().filter(|project| project.workspace_name == *workspace).cloned());
                if *stopped && !state.queued.contains(workspace) {
                    state.queued.push(workspace.clone());
                }
            }
        }
        port.changed();
        if !is_runner {
            return errors;
        }

        let mut spawned_workspaces: HashSet<String> = HashSet::new();
        let mut previous: Option<ProjectRecord> = None;
        loop {
            // One critical section: the stop the start has not seen yet is taken into account (a stop emptied the queue; what
            // a start asked after it added stays), the next project is taken, and when none is left the start ends: `running`
            // goes false in this same section, so a joiner either added its work before it or finds no start running.
            let (next, stopped) = {
                let mut state = self.lock();
                let stopped = state.stops != state.seen_stops;
                state.seen_stops = state.stops;
                let next = state.remaining.pop_front();
                if next.is_none() {
                    state.running = false;
                    finished.set(true);
                }
                (next, stopped)
            };
            if stopped {
                spawned_workspaces.clear();
                previous = None;
            }
            let Some(project) = next else {
                break;
            };
            let first_of_its_workspace = spawned_workspaces.insert(project.workspace_name.clone());
            if first_of_its_workspace && !spacing_off {
                if let Some(before) = previous.take() {
                    wait_for_next(&before, &project.workspace_name);
                }
            }
            // C1.1-4 F2: a stop during the wait ends this workspace's start: back to the top, which takes the stop into account.
            if self.is_cancelled() {
                continue;
            }
            if first_of_its_workspace {
                previous = Some(project.clone());
                // Its turn has come: from here its own phase says what it is doing.
                self.unqueue(&project.workspace_name);
            }
            if let Err(error) = port.spawn(&project) {
                errors.push(format!("{}: {error}", project.name));
            }
        }

        errors
    }
}

/// The longest a fleet start waits for the previous workspace's engine to come up before it starts
/// the next workspace anyway. Overridable with `JAWATA_STUDIO_NEXT_START_LIMIT_SECS` (B4).
pub(super) const NEXT_START_LIMIT_SECS: u64 = 60;

/// The limit of the fleet-start wait: the environment variable when it holds a whole number of
/// seconds, otherwise `NEXT_START_LIMIT_SECS` (B4).
pub(super) fn next_start_limit() -> std::time::Duration {
    std::time::Duration::from_secs(
        std::env::var("JAWATA_STUDIO_NEXT_START_LIMIT_SECS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(NEXT_START_LIMIT_SECS),
    )
}

/// Whether a fleet start may start the next workspace (B4, C1.1-4 F1). Yes when the limit has passed, when the
/// engine is Ready (its READY line came), when it has stopped or failed (nothing is coming up), or when the
/// engine's health_check answers — whatever `project.loaded` says, which is never read: the import is not
/// waited for. A probe that fails while the engine is still Coming is an engine not answering yet, and it is
/// waited for. The phase word is never read here: it turns Running after 2 s whether READY came or not.
pub(super) fn next_start_wait_over(
    probe: &Result<serde_json::Value, String>,
    readiness: Option<&EngineReadiness>,
    waited: std::time::Duration,
    limit: std::time::Duration,
) -> bool {
    if waited >= limit {
        return true;
    }
    if matches!(
        readiness,
        Some(EngineReadiness::Ready | EngineReadiness::Stopped | EngineReadiness::Failed(_))
    ) {
        return true;
    }
    probe.is_ok()
}

/// Waits for the previous workspace's engine to come up before the next is started (B4). Polls
/// `probe` and `readiness` every `poll` until `next_start_wait_over` ends the wait, writes one line to
/// `log` with both names, the whole seconds waited, the limit and why it ended, and returns how
/// long it waited. The wait without a cancel, for the tests; the studio waits with `wait_next_start_unless`.
#[cfg(test)]
pub(super) fn wait_next_start(
    before_workspace: &str,
    next_workspace: &str,
    probe: &mut dyn FnMut() -> Result<serde_json::Value, String>,
    readiness: &mut dyn FnMut() -> Option<EngineReadiness>,
    limit: std::time::Duration,
    poll: std::time::Duration,
    log: &mut dyn FnMut(&str),
) -> std::time::Duration {
    wait_next_start_unless(before_workspace, next_workspace, probe, readiness, limit, poll, log, &|| false)
}

/// C1.1-4 F2: the wait of a fleet start, which also ends when `cancelled` says a stop has asked the start to end (checked at
/// every poll, before the probe and the readiness are read). Logs the cancel as `cancelled`.
pub(super) fn wait_next_start_unless(
    before_workspace: &str,
    next_workspace: &str,
    probe: &mut dyn FnMut() -> Result<serde_json::Value, String>,
    readiness: &mut dyn FnMut() -> Option<EngineReadiness>,
    limit: std::time::Duration,
    poll: std::time::Duration,
    log: &mut dyn FnMut(&str),
    cancelled: &dyn Fn() -> bool,
) -> std::time::Duration {
    let started = std::time::Instant::now();
    loop {
        if cancelled() {
            log(&format!(
                "start wait: {before_workspace} -> {next_workspace}: waited {} s of {} s, cancelled",
                started.elapsed().as_secs(),
                limit.as_secs()
            ));
            return started.elapsed();
        }
        let answer = probe();
        let current = readiness();
        let elapsed = started.elapsed();
        if next_start_wait_over(&answer, current.as_ref(), elapsed, limit) {
            let why = if answer.is_ok() || matches!(current, Some(EngineReadiness::Ready)) {
                "engine up"
            } else if matches!(current, Some(EngineReadiness::Stopped | EngineReadiness::Failed(_))) {
                "stopped or failed"
            } else {
                "limit reached"
            };
            log(&format!(
                "start wait: {before_workspace} -> {next_workspace}: waited {} s of {} s, {why}",
                elapsed.as_secs(),
                limit.as_secs()
            ));
            return elapsed;
        }
        std::thread::sleep(poll);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A port over three projects in three workspaces, which spawns nothing and records each spawn (C1.1-4 F2 tests).
    struct FakePort {
        projects: Vec<ProjectRecord>,
        spawned: RefCell<Vec<String>>,
    }

    impl FakePort {
        fn project(name: &str, workspace: &str) -> ProjectRecord {
            ProjectRecord {
                id: name.into(),
                name: name.into(),
                project_path: format!("/p/{name}"),
                workspace_name: workspace.into(),
                assigned_port: 0,
                source_roots: Default::default(),
            }
        }

        fn three_workspaces() -> Self {
            Self {
                projects: vec![
                    Self::project("alpha", "a-ws"),
                    Self::project("beta", "b-ws"),
                    Self::project("gamma", "c-ws"),
                ],
                spawned: RefCell::new(Vec::new()),
            }
        }

        fn four_workspaces() -> Self {
            let mut port = Self::three_workspaces();
            port.projects.push(Self::project("delta", "d-ws"));
            port
        }
    }

    impl StartPort for FakePort {
        fn projects(&self) -> Vec<ProjectRecord> {
            self.projects.clone()
        }
        fn write_workspace(&self, _workspace: &str) -> Result<(), String> {
            Ok(())
        }
        fn is_stopped(&self, _project: &ProjectRecord) -> bool {
            true
        }
        fn spawn(&self, project: &ProjectRecord) -> Result<(), String> {
            self.spawned.borrow_mut().push(project.name.clone());
            Ok(())
        }
        fn changed(&self) {}
    }

    /// C1.1-4 F2: Stop all during the first wait starts no further workspace.
    #[test]
    fn stop_during_the_first_wait_starts_no_further_workspace() {
        let port = FakePort::three_workspaces();
        let fleet = FleetStart::new();

        fleet.run(&port, None, &mut |_before, _next| fleet.cancel());

        assert_eq!(
            *port.spawned.borrow(),
            vec!["alpha".to_string()],
            "a stop at the first wait ends the start: only the first project is spawned"
        );
    }

    fn workspaces(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn strings(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// C1.1-4 F4 (a): a start asked while one runs adds its workspaces to the running start's queue and spawns nothing itself.
    #[test]
    fn a_start_asked_while_one_runs_joins_the_queue_and_spawns_nothing_itself() {
        let port = FakePort::four_workspaces();
        let fleet = FleetStart::new();
        let mut seen: Option<(Vec<String>, Vec<String>, Vec<String>)> = None;

        fleet.run(&port, Some(&workspaces(&["a-ws", "b-ws"])), &mut |_before, next| {
            if next == "b-ws" {
                let errors = fleet.run(&port, Some(&workspaces(&["c-ws"])), &mut |_, _| {});
                seen = Some((errors, port.spawned.borrow().clone(), fleet.queued_now()));
            }
        });

        let (errors, spawned_then, queued_then) = seen.expect("the first start waited before b-ws");
        assert!(errors.is_empty(), "the joined start reports no error: {errors:?}");
        assert_eq!(spawned_then, strings(&["alpha"]), "the joined start spawned nothing itself");
        assert_eq!(queued_then, strings(&["b-ws", "c-ws"]), "the joined workspace stands in the running start's queue");
        assert_eq!(*port.spawned.borrow(), strings(&["alpha", "beta", "gamma"]), "the running start walked the joined workspace, once, last");
        assert!(fleet.queued_now().is_empty(), "the queue is empty when the start ends");
        assert!(!fleet.is_running(), "no start runs after it ended");
    }

    /// C1.1-4 F4 (b): two starts keep one queue to the end; the one to end first does not empty the other's queue.
    #[test]
    fn two_starts_keep_one_queue_to_the_end() {
        let port = FakePort::four_workspaces();
        let fleet = FleetStart::new();
        let mut after_join: Vec<String> = Vec::new();
        let mut second_wait: Vec<String> = Vec::new();

        fleet.run(&port, Some(&workspaces(&["a-ws", "b-ws", "c-ws"])), &mut |_before, next| {
            if next == "b-ws" {
                fleet.run(&port, Some(&workspaces(&["d-ws"])), &mut |_, _| {});
                after_join = fleet.queued_now();
            }
            if next == "c-ws" {
                second_wait = fleet.queued_now();
            }
        });

        assert_eq!(after_join, strings(&["b-ws", "c-ws", "d-ws"]), "the join neither replaced nor emptied the queue");
        assert_eq!(second_wait, strings(&["c-ws", "d-ws"]), "b-ws left the queue when its turn came");
        assert_eq!(*port.spawned.borrow(), strings(&["alpha", "beta", "gamma", "delta"]));
        assert!(fleet.queued_now().is_empty(), "the queue is empty at the end");
    }

    /// C1.1-4 F4 (c): a workspace already queued is not queued twice, and is not started twice.
    #[test]
    fn a_workspace_already_queued_is_not_queued_twice() {
        let port = FakePort::four_workspaces();
        let fleet = FleetStart::new();
        let mut queued_after_join: Vec<String> = Vec::new();

        fleet.run(&port, Some(&workspaces(&["a-ws", "b-ws", "c-ws"])), &mut |_before, next| {
            if next == "b-ws" {
                fleet.run(&port, Some(&workspaces(&["b-ws", "c-ws"])), &mut |_, _| {});
                queued_after_join = fleet.queued_now();
            }
        });

        assert_eq!(queued_after_join, strings(&["b-ws", "c-ws"]), "no name stands twice in the queue");
        assert_eq!(*port.spawned.borrow(), strings(&["alpha", "beta", "gamma"]), "each workspace was started once");
    }

    /// C1.1-4 F4 (d): a start asked right after a stop, while the stopped one winds down, is not lost.
    #[test]
    fn a_start_asked_right_after_a_stop_is_not_lost() {
        let port = FakePort::four_workspaces();
        let fleet = FleetStart::new();

        fleet.run(&port, Some(&workspaces(&["a-ws", "b-ws", "c-ws"])), &mut |_before, next| {
            if next == "b-ws" {
                fleet.cancel();
                fleet.run(&port, Some(&workspaces(&["d-ws"])), &mut |_, _| {});
            }
        });

        assert_eq!(
            *port.spawned.borrow(),
            strings(&["alpha", "delta"]),
            "b-ws and c-ws were stopped, d-ws was asked after the stop"
        );
        assert!(fleet.queued_now().is_empty());
        assert!(!fleet.is_running());
    }

    /// Control (C1.1-4 F2): a start asked after a stop walks every workspace again.
    #[test]
    fn a_start_asked_after_a_stop_walks_every_workspace_again() {
        let port = FakePort::three_workspaces();
        let fleet = FleetStart::new();
        fleet.cancel();

        fleet.run(&port, None, &mut |_before, _next| {});

        assert_eq!(
            *port.spawned.borrow(),
            vec!["alpha".to_string(), "beta".to_string(), "gamma".to_string()],
            "the start after a stop spawns all three"
        );
    }
}
