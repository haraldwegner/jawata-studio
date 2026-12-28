// Test code only: the one drop guard for a test's temporary folder, shared with jawata-hook.
#[cfg(test)]
#[path = "../jawata-hook/src/testdir.rs"]
mod testdir;

mod agent_brain_settings;
mod agent_registration;
mod backups;
mod brains;
mod client_dialect;
mod command_files;
mod commands;
mod store_compaction;
mod config;
mod field_view;
mod intellij;
mod jsonc_edit;
mod lombok;
mod permissions;
mod login_env;
mod conductor;
mod eclipse_notes;
mod door;
mod routes_file;
mod studio_door;
mod door_calls;
mod wizard_owners;
mod wizard_commands;
#[cfg(all(test, not(windows), feature = "offline-door"))]
mod door_calls_offline;
#[cfg(all(test, not(windows)))]
mod door_calls_success;
mod editor_launch;
mod workspaces_file;
mod engine_activity;
mod engine_floor;
#[cfg(test)]
mod tool_drivers;
#[doc(hidden)]
pub mod eclipse_probe;
mod manager_service;
mod manager_host;
mod tauri_host;
mod release_manager;
mod resident;
// MEASURED, Sprint 28 Stage 4 (D-UNWIRED) — the previous note here claimed
// this module was "consumed by the seat stages (9-14) + UI wiring". It is not.
// Production reaches exactly the seat-DEFINITION half — load_seat_definitions,
// parse_seat_definition, SeatDefinition, GateClass — from manager_service and
// conductor. The seat EXECUTION engine (run_seat, run_phase, the CLI adapters,
// the gate executors, proposals, journal, scheduler, shadow-apply) has no
// production caller: 72 items reachable only from this module's own tests,
// because the seats now run by stance handoff in the client rather than
// through a hosted runner.
//
// The attribute stays so the build is not buried in 74 warnings, but it no
// longer hides anything: build/unwired-gate.sh audits with --force-warn
// dead_code, which sees through it, and every one of those items is in the
// committed baseline.
//
// Whether the hosted runner ships or goes is SPRINT 28b's call (Lane B hosted
// execution — the sprint whose subject is exactly "the runner drives seats",
// and which already declares a dependency on Sprint 28). Shipping Lane B is
// what would give these items a production caller; deferring it again makes
// deleting them the honest alternative. The measurement is staged in that
// sprint's doc so the decision starts from evidence.
#[allow(dead_code)]
mod runner;
mod seat_configs;
mod seat_file;
#[cfg(test)]
mod seat_tool_lists;
#[cfg(test)]
mod seat_text_showstopper_tests;
mod runtime_manager;
mod leftover_processes;
mod seat_settings;
mod startup_problem;
mod first_studio;
mod vscode_deploy;
mod workflow;
mod store_seed;
mod studio_log;

use config::ConfigStore;
use manager_service::ManagerService;
use release_manager::ReleaseManager;
use runtime_manager::{RuntimeManager, RuntimePhase};
use serde::Serialize;
use tauri::{
    image::Image,
    menu::{Menu, MenuBuilder},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, Runtime, WindowEvent,
};

pub struct AppState {
    pub manager_service: ManagerService,
}

const TRAY_ICON_SIZE: u32 = 32;

/// Stable id of the singleton tray icon. The tray is built once in setup
/// and looked up via `app_handle.tray_by_id(TRAY_ICON_ID)` whenever the
/// menu needs rebuilding.
const TRAY_ICON_ID: &str = "jawata-tray";

/// Sprint 13 (v0.13.0): how often to refresh the tray menu in the
/// background. Catches both (a) status changes from external events
/// (workspace's jawata process killed from a shell) and (b) workspace
/// composition changes from the main window (rename / add / delete).
///
/// Set to 1 second so a rename in the dashboard propagates to the tray
/// within ~1 s, matching user expectation that "the tray follows what I
/// just changed". Per-tick cost is sub-50 ms (one
/// `workspace_status_summary` + one GTK menu rebuild + one D-Bus
/// `set_menu` to AppIndicator), well under 1 % CPU.
const TRAY_REFRESH_INTERVAL_SECS: u64 = 1;

/// How often every engine's `health_check` is read, on a thread of its own (`ManagerService::refresh_engine_readings`).
const ENGINE_READING_INTERVAL_SECS: u64 = 5;

/// Sprint 28b (D6): how long the canary waits before its first round, so a
/// resident that is still booting (OSGi + JDT, ~30 s) is not called degraded
/// for being slow to start.
///
/// A CEILING, NOT A FLOOR — and until now it was a floor. It was a plain
/// `thread::sleep`, so the wake channel could not reach it: a wake that arrives
/// while it is sleeping is buffered and consumed at the END of the first loop
/// iteration, which is after the first round has already run. The tray therefore
/// stayed amber for the full 45 s even when every resident was ready in ten, and
/// the one signal that says "booting finished" could not shorten it.
///
/// The deferral itself is right: without it a resident mid-boot is reported
/// degraded for being slow. What was wrong is that it ignored evidence. It is a
/// `recv_timeout` now, so "a resident just started" starts the first round at
/// once and the 45 s is only what happens when nothing says otherwise.
const CANARY_FIRST_DELAY_SECS: u64 = 45;

/// And how often it asks again WHEN THE LAST ANSWER WAS GOOD. Two real
/// round-trips per resident is not free, and a healthy channel that dies stays
/// dead — five minutes is soon enough to notice and rare enough to be invisible.
const CANARY_INTERVAL_SECS: u64 = 300;

/// How soon it asks again when the last answer was NOT good (studio#21).
///
/// Five minutes is the right cadence for confirming health and the wrong one
/// for confirming RECOVERY. Measured live on 2026-08-18: after a resident
/// restart both residents answered the canary's own probes correctly while the
/// tray was still amber, because the verdict was up to five minutes old. The
/// light's whole job is to be current when someone looks at it, so an unhappy
/// verdict is re-checked quickly and a happy one is not.
const CANARY_RECHECK_SECS: u64 = 15;

impl field_view::CanaryHealth {
    /// How long to wait before asking again, given what this round just learned.
    ///
    /// EXHAUSTIVE ON PURPOSE — there is no `_` arm, so adding a variant to
    /// `CanaryHealth` does not compile until someone decides its cadence. That is the
    /// property this method exists for, and it is the one a catch-all destroys.
    ///
    /// It is here rather than at the call site because the answer is a fact about the
    /// VERDICT, not about the loop: `StoreHealth::word` already states the same
    /// principle one type over. Written as a `match` in the thread, `Reduced` fell
    /// through `_` into the 15-second recheck the moment it was introduced — so a
    /// machine with one workspace deliberately switched off probed every remaining
    /// resident twenty times more often than intended, permanently, in exactly the
    /// configuration studio#48 exists to render correctly. Nothing failed; the light
    /// was right; only the cost was wrong, which is why no test and no user could see
    /// it.
    pub(crate) fn recheck_after_secs(self) -> u64 {
        match self {
            // Nothing is RUNNING, so there is nobody to ask and nothing a faster
            // cadence could learn. A resident coming up sends a wake, which is the
            // event that ends this state — polling for it would be asking an empty
            // machine the same question twenty times a minute.
            field_view::CanaryHealth::Idle => CANARY_INTERVAL_SECS,
            // Nothing is wrong, so there is nothing to confirm the recovery of.
            field_view::CanaryHealth::Green => CANARY_INTERVAL_SECS,
            // Nor here: a workspace switched off is a DECISION, not a fault. It earns
            // the slow cadence for the same reason Green does, and giving it the fast
            // one would charge a user for having configured their machine.
            field_view::CanaryHealth::Reduced => CANARY_INTERVAL_SECS,
            // Something is still on its way, so the verdict is about to change on its
            // own — the short cadence is what makes the tray catch up rather than sit on
            // a state it already knows is temporary.
            field_view::CanaryHealth::PartlyUp => CANARY_RECHECK_SECS,
            // These three are the ones a user is most likely to be staring at while
            // they are already out of date.
            field_view::CanaryHealth::Degraded
            | field_view::CanaryHealth::Loading
            | field_view::CanaryHealth::Unknown => CANARY_RECHECK_SECS,
        }
    }
}

/// How often the studio re-asks the one CHEAP question: can each resident read
/// its own workspace?
///
/// studio#26. Five seconds, and it is not a compromise between load and
/// freshness — it is measured. The question costs about twenty milliseconds
/// against the largest workspace on this machine (twenty-nine projects),
/// because the resident keeps the answer current and merely hands it over. The
/// five-minute spacing above protects the OTHER probe, which asks each resident
/// two real questions to prove its engine still answers.
const READABILITY_INTERVAL_SECS: u64 = 5;

#[derive(Clone, Copy, Debug)]
enum TrayIconVariant {
    /// The jawata arch mark (Sprint 22b brand) on the batik-indigo circle.
    ArchCircle,
    CoffeeCircle,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct QuitPromptEvent {
    source: String,
    running_services: usize,
    tray_enabled: bool,
}

fn selected_tray_icon_variant() -> TrayIconVariant {
    match std::env::var("JAWATA_TRAY_ICON")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "coffee" | "cup" => TrayIconVariant::CoffeeCircle,
        _ => TrayIconVariant::ArchCircle,
    }
}

/// The branded tray icon: the glyph on the batik-indigo disc. Used on EVERY
/// platform, macOS included.
///
/// Sprint 28 (v3.6.3): macOS gets this one, not a template image. v3.6.0
/// introduced a macOS-only template variant on the reasoning that an opaque
/// dark disc would be invisible against a dark menu bar. **That reasoning was
/// false, and the counterexample was in this product's own predecessor:**
/// javalens-manager drew the same full-bleed opaque disc (`#1c3a74`, white
/// glyph), passed it with no template flag, and had zero macOS-specific code
/// in its tray path — and its icon was visible on the same Mac. macOS renders
/// a non-template status-item image in full colour; template mode uses the
/// alpha channel alone, and that is what made the icon disappear. v3.6.1 then
/// changed the template's SHAPE, which was fixing the wrong thing twice.
fn build_tray_icon(variant: TrayIconVariant) -> Image<'static> {
    // IDLE, NOT GREEN. This is the icon the tray wears before the first probe has run,
    // and it hard-coded Green — a claim that every resident was asked and every one
    // answered, made before anything had been asked. Harald caught it dogfooding
    // v4.2.1: a fresh install showed full health while nothing was even started.
    build_tray_icon_for(variant, field_view::CanaryHealth::Idle)
}

/// The same mark, tinted by the canary verdict (Sprint 28b, D6).
fn build_tray_icon_for(
    variant: TrayIconVariant,
    health: field_view::CanaryHealth,
) -> Image<'static> {
    let mut rgba = vec![0u8; (TRAY_ICON_SIZE * TRAY_ICON_SIZE * 4) as usize];
    match tray_disc_style(health) {
        DiscStyle::Filled(fill) => {
            draw_base_circle_in(&mut rgba, fill);
            match variant {
                TrayIconVariant::ArchCircle => draw_arch_glyph(&mut rgba),
                TrayIconVariant::CoffeeCircle => draw_coffee_glyph(&mut rgba),
            }
        }
        DiscStyle::RingOn { ring, fill } => {
            // Fill first, then the ring over its edge, then the glyph in the ring's own
            // colour — the glyph has to read against the FILL, and the ring colour is the
            // one guaranteed to contrast with it.
            draw_base_circle_in(&mut rgba, fill);
            draw_base_ring_in(&mut rgba, ring);
            match variant {
                TrayIconVariant::ArchCircle => draw_arch_glyph_in(&mut rgba, ring),
                TrayIconVariant::CoffeeCircle => draw_coffee_glyph_in(&mut rgba, ring),
            }
        }
    }
    Image::new_owned(rgba, TRAY_ICON_SIZE, TRAY_ICON_SIZE)
}

/// The argument an extension passes when it starts the studio because the engine's service does not answer
/// (Sprint 28h Stage 21 (d)). The studio then runs with its tray icon and no window.
pub const BACKGROUND_ARG: &str = "--background";

/// Whether a launch asked for no window. Pure, so both launches are tested: the first one reads its own
/// arguments, a second one reaches the running studio through the single-instance callback, which is handed the
/// second process's arguments. The program name (the first argument) can never be the flag.
pub fn is_background_launch<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter().skip(1).any(|arg| arg.as_ref() == BACKGROUND_ARG)
}

/// Whether the workspaces that were running when the studio last closed are started again at launch. The saved
/// setting says so for a person who wants their services after a reboot; a launch with `--background` says so on
/// its own account, because the only reason an extension starts the studio that way is to have the engine
/// service answer, and without it the extension would wait its whole time for a service nobody starts
/// (Sprint 28h Stage 21, audit finding 2).
pub fn restore_services_at_launch(autostart_on_boot: bool, background_launch: bool) -> bool {
    autostart_on_boot || background_launch
}

/// Raise the main window, and on macOS make Studio a foreground app first.
///
/// Sprint 28 (v3.6.1): the ONE way the window is shown, so the activation
/// policy and the window state can never disagree. macOS ties Dock presence and
/// the Cmd+Tab list to `NSApplicationActivationPolicy`: `Regular` puts the app
/// in both, `Accessory` in neither while still allowing a status item and
/// windows. Studio is a service manager, so it is a foreground app only while
/// its window is open — see `hide_main_window` for the other half.
pub(crate) fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    // Bring the process itself forward — with no visible window macOS does not
    // activate the app on its own, so the freshly shown window would open
    // behind whatever the user was in.
    #[cfg(target_os = "macos")]
    let _ = app.show();
}

/// Hide the main window to the tray, and on macOS drop out of the foreground.
///
/// Sprint 28 (v3.6.1): the counterpart to `show_main_window`. Once the window
/// is hidden Studio is doing exactly what the jawata residents do — running
/// services in the background — so it stops occupying a Cmd+Tab slot. A pinned
/// Dock item is unaffected: that is a Launch Services shortcut, not the
/// running-app list, and clicking it reaches the running instance through
/// `RunEvent::Reopen`.
fn hide_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    #[cfg(target_os = "macos")]
    let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
}

fn set_px(rgba: &mut [u8], x: i32, y: i32, color: [u8; 4]) {
    if x < 0 || y < 0 || x >= TRAY_ICON_SIZE as i32 || y >= TRAY_ICON_SIZE as i32 {
        return;
    }
    let idx = ((y as u32 * TRAY_ICON_SIZE + x as u32) * 4) as usize;
    rgba[idx] = color[0];
    rgba[idx + 1] = color[1];
    rgba[idx + 2] = color[2];
    rgba[idx + 3] = color[3];
}

fn draw_rect(rgba: &mut [u8], x0: i32, y0: i32, x1: i32, y1: i32, color: [u8; 4]) {
    for y in y0..=y1 {
        for x in x0..=x1 {
            set_px(rgba, x, y, color);
        }
    }
}

fn draw_line_v(rgba: &mut [u8], x: i32, y0: i32, y1: i32, thickness: i32, color: [u8; 4]) {
    for dx in 0..thickness {
        draw_rect(rgba, x + dx, y0, x + dx, y1, color);
    }
}

fn draw_ring(rgba: &mut [u8], cx: i32, cy: i32, radius: i32, thickness: i32, color: [u8; 4]) {
    let min = -radius - thickness;
    let max = radius + thickness;
    let inner = (radius - thickness).max(0);
    let outer2 = radius * radius;
    let inner2 = inner * inner;
    for dy in min..=max {
        for dx in min..=max {
            let d2 = dx * dx + dy * dy;
            if d2 <= outer2 && d2 >= inner2 {
                set_px(rgba, cx + dx, cy + dy, color);
            }
        }
    }
}

/// How the tray disc is drawn for a given canary verdict: a colour, and whether the
/// disc is filled or an outline.
///
/// studio#48, and the palette is Harald's (2026-09-10). Two things changed at once and
/// they are separate claims.
///
/// **Healthy stopped being the brand colour.** It was batik-indigo `#1d2f4e`, which made
/// health the LOGO rather than a signal: meaning existed only in the departure from it,
/// so the tray carried one bit, and a rebrand would silently change what it meant.
/// Semantics must not hang off a brand asset. Every state now has a colour chosen for
/// meaning.
///
/// **`Unknown` moved to GREY rather than to amber.** Unknown is "not probed yet" — not
/// measured, not broken. Painted amber, every studio start would show a fault until the
/// first round landed, which is the complaint this issue came from. So grey is the
/// catch-all and what it catches is *we do not know*; amber is reserved for *we looked,
/// and it is wrong*, which is what makes amber worth reacting to.
///
/// It also honours a promise the enum makes and the tray used to break: `Unknown`
/// documents itself as "never rendered as green" while being painted byte-identical to
/// [`field_view::CanaryHealth::Green`].
///
/// **The reduced state is a SHAPE, not a fourth hue.** A hollow disc reads as "less"
/// without reading as "wrong", needs no extra colour at 22 px, and survives both a
/// rebrand and a colour-blind reader. Grass green rather than the dark green for that
/// one is practical: a hollow disc in the dark green nearly vanishes against a dark
/// shell panel, and a ring needs contrast to read as a ring.
///
/// The one weak pair is green against amber, which deuteranopia flattens and which —
/// unlike the two greens — has no shape difference to fall back on. That is why the
/// state is also carried in WORDS in the tray tooltip: it is the channel that still
/// works when the colour channel fails, not a nicety.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiscStyle {
    /// A filled disc, with the glyph in its own contrast colour.
    Filled([u8; 4]),
    /// TWO CHANNELS: a ring saying how the RUNNING residents are doing, on a fill saying
    /// what is happening with the rest.
    ///
    /// This replaced a hollow outline, on Harald's ruling of 2026-09-11, for a reason that
    /// is not aesthetic: a hollow mark's centre is whatever the user's menu bar happens to
    /// be. Its appearance is the only one in this file we do not control, it changes with
    /// the desktop theme, and it is the state that means "this is how things will stay" —
    /// so it is the one looked at longest.
    ///
    /// Filling it also makes the mark COMPOSE, which is what earns the second channel: the
    /// solid states stop being exceptions and become the case where both channels agree.
    /// All healthy is a green ring on green; nothing running is blue on blue. A hollow
    /// mark could never take part in that, because "no fill" is not a value — it is the
    /// absence of one, which is why it needed its own rule to explain.
    RingOn { ring: [u8; 4], fill: [u8; 4] },
}

fn tray_disc_style(health: field_view::CanaryHealth) -> DiscStyle {
    match health {
        // Batik indigo (#1d2f4e) — the company mark, and the ONLY state that wears it.
        // Harald, 2026-09-10: "not yet started anything" and "All off -> blue". This is
        // not the rule about semantics-not-hanging-off-a-brand being broken, it is that
        // rule holding: the blue makes no claim about health, it is what the product
        // looks like when it is merely present. Every VERDICT is still its own colour.
        field_view::CanaryHealth::Idle => DiscStyle::Filled([29, 47, 78, 255]),
        // Dark green (#1b5e20) — legible against a light and a dark menu bar alike.
        field_view::CanaryHealth::Green => DiscStyle::Filled([27, 94, 32, 255]),
        // Grass green (#7cb342) on the company blue: the running ones are healthy, and
        // the rest are off BY CHOICE. The blue fill is the same thing it means on its own
        // — present, nothing being asked of it — scoped to the part you switched off. So
        // nothing more is coming, and this is how the machine stays.
        field_view::CanaryHealth::Reduced => DiscStyle::RingOn {
            ring: [124, 179, 66, 255],
            fill: [29, 47, 78, 255],
        },
        // The same ring on GREY: some are answering and the rest are still importing.
        // Identical claim about the running ones, different claim about the remainder —
        // more is coming, so wait rather than act.
        field_view::CanaryHealth::PartlyUp => DiscStyle::RingOn {
            ring: [124, 179, 66, 255],
            fill: [110, 114, 120, 255],
        },
        // Amber (#a8621a) — we looked, and it is wrong.
        field_view::CanaryHealth::Degraded => DiscStyle::Filled([168, 98, 26, 255]),
        // Grey (#6e7278) — we do not know yet: mid-import, or not yet probed.
        field_view::CanaryHealth::Loading | field_view::CanaryHealth::Unknown => {
            DiscStyle::Filled([110, 114, 120, 255])
        }
    }
}

/// The ring the hollow variant draws, at the filled disc's own outer radius so the two
/// marks occupy the same slot and swapping between them does not appear to resize.
fn draw_base_ring_in(rgba: &mut [u8], stroke: [u8; 4]) {
    let center = (TRAY_ICON_SIZE as i32) / 2;
    draw_ring(rgba, center, center, center, 2, stroke);
}

fn draw_base_circle_in(rgba: &mut [u8], fill: [u8; 4]) {
    let center = (TRAY_ICON_SIZE as i32) / 2;
    // Draw slightly beyond the nominal radius so the circle nearly fills the tray slot.
    let radius = center + 1;
    for y in 0..TRAY_ICON_SIZE as i32 {
        for x in 0..TRAY_ICON_SIZE as i32 {
            let dx = x - center;
            let dy = y - center;
            let d2 = dx * dx + dy * dy;
            let r2 = radius * radius;
            if d2 <= r2 {
                set_px(rgba, x, y, fill);
            }
        }
    }
}

fn draw_disc(rgba: &mut [u8], cx: i32, cy: i32, radius: i32, color: [u8; 4]) {
    let r2 = radius * radius;
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy <= r2 {
                set_px(rgba, cx + dx, cy + dy, color);
            }
        }
    }
}

/// Sprint 22b: the jawata brand mark — the handwritten "arch" (Harald's monoline
/// abstraction of Javanese *ja*, concept sheet rev 5) — rasterized for the tray:
/// the cubic segments + flat tail of the agreed path (native box ~8..160 x 0..188)
/// sampled and stroked as discs, scaled into the 32×32 tray slot.
/// The arch, in the disc's own contrast colour.
///
/// studio#48 parameterised this: on a HOLLOW disc there is no dark fill behind the
/// glyph, so cream-on-transparent is legible over a dark menu bar and vanishes over a
/// light one. The hollow variant passes its own green instead, so the mark reads as an
/// outlined version of itself on either.
fn draw_arch_glyph(rgba: &mut [u8]) {
    draw_arch_glyph_in(rgba, [234, 227, 210, 255]); // #EAE3D2, per the concept sheet
}

fn draw_arch_glyph_in(rgba: &mut [u8], cream: [u8; 4]) {
    // Control points of the agreed path, cubic segments in order.
    let segs: [[(f32, f32); 4]; 6] = [
        [(52.0, 174.0), (40.0, 170.0), (33.0, 160.0), (33.0, 146.0)],
        [(33.0, 146.0), (30.0, 112.0), (30.0, 78.0), (35.0, 56.0)],
        [(35.0, 56.0), (42.0, 22.0), (60.0, 12.0), (75.0, 12.0)],
        [(75.0, 12.0), (92.0, 12.0), (110.0, 24.0), (113.0, 54.0)],
        [(113.0, 54.0), (115.0, 92.0), (113.0, 124.0), (113.0, 146.0)],
        [(113.0, 146.0), (113.0, 164.0), (119.0, 174.0), (131.0, 174.0)],
    ];
    // Map the native box (x 20..160, y 0..190) into the tray slot with padding.
    let scale = 20.0 / 190.0;
    let map = |p: (f32, f32)| -> (i32, i32) {
        (
            ((p.0 - 20.0) * scale + 8.5).round() as i32,
            (p.1 * scale + 6.0).round() as i32,
        )
    };
    for pts in &segs {
        for i in 0..=24 {
            let t = i as f32 / 24.0;
            let u = 1.0 - t;
            let x = u * u * u * pts[0].0
                + 3.0 * u * u * t * pts[1].0
                + 3.0 * u * t * t * pts[2].0
                + t * t * t * pts[3].0;
            let y = u * u * u * pts[0].1
                + 3.0 * u * u * t * pts[1].1
                + 3.0 * u * t * t * pts[2].1
                + t * t * t * pts[3].1;
            let (px, py) = map((x, y));
            draw_disc(rgba, px, py, 1, cream);
        }
    }
    // The flat tail: L149,173.
    for i in 0..=6 {
        let t = i as f32 / 6.0;
        let (px, py) = map((131.0 + t * 18.0, 174.0 - t));
        draw_disc(rgba, px, py, 1, cream);
    }
}

fn draw_coffee_glyph(rgba: &mut [u8]) {
    draw_coffee_glyph_in(rgba, [20, 24, 30, 255]);
}

fn draw_coffee_glyph_in(rgba: &mut [u8], white: [u8; 4]) {
    // Slightly larger coffee cup glyph for parity with the "J" icon.
    draw_rect(rgba, 7, 12, 21, 14, white);
    draw_rect(rgba, 7, 21, 21, 23, white);
    draw_line_v(rgba, 7, 12, 23, 2, white);
    draw_line_v(rgba, 20, 12, 23, 2, white);
    draw_ring(rgba, 24, 18, 5, 1, white);
    draw_line_v(rgba, 10, 7, 11, 1, white);
    draw_line_v(rgba, 14, 6, 10, 1, white);
    draw_line_v(rgba, 18, 7, 11, 1, white);
}

mod instance_lock;
mod early_launches;

/// What a start answers once it has claimed its state folder (7d-arch-4a): a second studio built nothing and ends.
pub enum Begin {
    /// Another studio runs over this state folder; nothing was built here.
    Second,
    /// The store could not be opened: its problem text.
    Problem(String),
    /// This start went on: the service, and the lock while the run lasts.
    Ready(Started),
}

/// What a started run keeps: the service and the claim it holds (None where the claim was unavailable).
pub struct Started {
    pub service: ManagerService,
    pub lock: Option<instance_lock::InstanceLock>,
}

/// Claims the state folder BEFORE anything is built. A second start answers Second and opens nothing. `before_construct`
/// runs after the claim and before construction (run() takes the login PATH there); `open` opens the store.
pub fn begin_start(
    state_dir: Option<&std::path::Path>,
    before_construct: impl FnOnce(),
    open: impl FnOnce() -> Result<ConfigStore, String>,
) -> Begin {
    let lock = match state_dir {
        Some(dir) => match instance_lock::claim(dir) {
            instance_lock::Claim::Taken => return Begin::Second,
            instance_lock::Claim::Held(lock) => Some(lock),
            instance_lock::Claim::Unavailable(_) => None,
        },
        None => None,
    };
    before_construct();
    match construct_services(open) {
        Ok(service) => Begin::Ready(Started { service, lock }),
        Err(problem) => Begin::Problem(problem),
    }
}

/// Opens the store the way `open` says, then builds the release manager, the runtime manager and the service over them.
/// The Err is the store's problem text, which `run` shows in the startup window.
fn construct_services(open: impl FnOnce() -> Result<ConfigStore, String>) -> Result<ManagerService, String> {
    let config_store = open()?;
    let release_manager = ReleaseManager::new().expect("failed to initialize release manager");
    let runtime_manager = RuntimeManager::new(config_store.paths());
    Ok(ManagerService::new(config_store, release_manager, runtime_manager))
}

/// Keeps the claim on the state folder for as long as the app lives (managed state; never read).
struct InstanceHolder(#[allow(dead_code)] Option<instance_lock::InstanceLock>);

/// What a launch that reaches the running studio does, once the studio is ready for it (7d-arch-9: `early.deliver` holds it until then).
/// A studio that shows a problem has no `AppState`: it only raises its window.
fn deliver_launch<R: Runtime>(app: &AppHandle<R>, argv: Vec<String>) {
    // Stage 21 (j): a second launch that carries the editor's folders is decided here, on a thread of its own,
    // before the window is considered: the folders pick the jawata workspace, and only a partly matching one
    // raises the window, by its own question.
    if app.try_state::<AppState>().is_some() {
        editor_launch::handle_editor_launch(app, &argv);
    }
    // Stage 21 (d): an extension may start the studio when it already runs. That second launch carries
    // `--background` and must not raise a window the person did not ask for.
    if is_background_launch(&argv) {
        return;
    }
    // Sprint 28 (v3.6.1): through the one show path, so a second launch
    // restores the foreground activation policy as well as the window.
    // On macOS this is the route a Dock-icon click takes when Launch
    // Services starts a second process instead of reopening the first.
    show_main_window(app);
}

pub fn run() {
    // Studio's own log, first — before anything that reports. The desktop launcher hands
    // studio a standard error that is /dev/null, so every background report (the release
    // check, the store reload) used to vanish. See studio_log.
    let detected = config::AppPaths::detect();
    if let Ok(paths) = &detected {
        studio_log::install(&paths.log_dir);
        if let Some(message) = first_studio::second_start_says(
            &first_studio::heartbeat_file(&paths.log_dir),
            field_view::now_millis(),
            std::process::id(),
            runtime_manager::process_alive,
        ) {
            first_studio::tell_the_person(&message);
        }
    }

    // Sprint 16.2 (bugs.md #20): disable WebKitGTK accelerated compositing on
    // Linux. On hybrid Intel+NVIDIA (and other partial-GPU) stacks the AC path
    // is half-initialised in the WRY webview — present enough to be used, broken
    // enough to make scrolling jump (a native GTK app like yelp scrolls fine on
    // the same WebKitGTK, which is how we isolated it; see tauri#10566). Turning
    // AC off entirely drops to a clean, consistently-smooth path. Set before the
    // webview is created so WebKitGTK reads it at compositor init. Covers dev and
    // every Linux package in one place (the CI bake only touches AppImage/.deb).
    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none() {
            std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
        }
    }

    // 28h z21: a studio started from the desktop has the desktop session's PATH, not the person's shell's, so the engines it starts, the
    // brains those start and a hire's shell never found Maven. Taken once, before anything is started from it.
    // One call site for both ways of starting: the macro may be expanded once only.
    let context = tauri::generate_context!();
    // 7d-arch-9: the single-instance name is taken first, before the claim on the state folder and before anything is built (the plugin
    // takes it while the builder is built); the claim and the construction run in the app's own setup. A second start that arrives
    // while this studio still constructs hands its arguments over, and they are held in `early` until the setup has opened it.
    let state_dir = detected.as_ref().ok().map(|paths| paths.state_dir.clone());
    let early = std::sync::Arc::new(early_launches::EarlyLaunches::new());

    tauri::Builder::default()
        // Sprint 14 (v0.14.0, bugs.md #3): single-instance MUST be the first
        // plugin in the chain so the duplicate process exits before any
        // expensive setup (tray icon registration, config-store init). The
        // callback fires on the *original* running process when the second
        // launch is rejected; `deliver_launch` decides it once the studio is ready for it.
        .plugin(tauri_plugin_single_instance::init({
            let early = early.clone();
            move |app, argv, _cwd| early.deliver(argv, |argv| deliver_launch(app, argv))
        }))
        // Sprint 14 (v0.14.0): autostart-on-boot. Per-OS plumbing
        // (Linux ~/.config/autostart/, macOS LaunchAgent, Windows
        // registry) lives in the plugin; ManagerSettings.autostart_on_boot
        // is the persisted state, reconciled on every launch (see the
        // setup block) and on every toggle (set_autostart_on_boot
        // command + tray on_menu_event arm).
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            // The claim on the state folder comes first; a second studio builds nothing. The login PATH (28h z21) is taken after the
            // claim and before anything is built from it.
            let started = match begin_start(state_dir.as_deref(), login_env::adopt_login_path, ConfigStore::new) {
                Begin::Second => {
                    // Another studio holds the claim: it has the launch arguments this one was started with, if the plugin passed them.
                    studio_log::say("another studio holds the state folder: this start ends");
                    app.handle().exit(0);
                    return Ok(());
                }
                // A file the studio cannot read is the person's to repair: say which and why, and touch nothing. No state, no tray.
                Begin::Problem(problem) => {
                    startup_problem::show_in(app.handle(), problem);
                    early.open(|argv| deliver_launch(app.handle(), argv));
                    return Ok(());
                }
                Begin::Ready(started) => started,
            };
            app.manage(AppState { manager_service: started.service });
            tauri::Manager::state::<AppState>(app).manager_service.set_host(std::sync::Arc::new(tauri_host::TauriHost::new(app.handle().clone())));
            // The claim lasts as long as the process does.
            app.manage(InstanceHolder(started.lock));

            // Sprint 21b (item E): backups are plumbing — sweep historically scattered
            // .bak-<ms> files into the managed area once per launch, automatically. Only
            // recognized jawata-studio patterns move; unrecognized files are never touched.
            let gc = app.state::<AppState>().manager_service.backups_gc(false);
            if !gc.items.is_empty() || gc.unrecognized_skipped > 0 {
                eprintln!(
                    "jawata-studio: backup GC — {} recognized backup(s) swept into the managed area, {} unrecognized left untouched ({} dirs scanned)",
                    gc.moved, gc.unrecognized_skipped, gc.scanned_dirs
                );
            }
            if let Ok(paths) = config::AppPaths::detect() {
                first_studio::keep_heartbeat(app.handle().clone(), first_studio::heartbeat_file(&paths.log_dir));
            }
            studio_door::start_in_setup(app.handle());
            // Stage 21 (d): the main window is configured hidden (tauri.conf.json `visible: false`), so a launch
            // with `--background` shows nothing but the tray icon, and every other launch shows it here, before
            // the macOS activation policy below reads its visibility.
            if !is_background_launch(std::env::args()) {
                show_main_window(app.handle());
            }
            // 28h S2a: a download that begins, or an engine that is installed, reaches the open window at once
            // (the window reloads the dashboard on this event) instead of at the next time something else changes.
            {
                let announce = app.handle().clone();
                engine_activity::set_notifier(std::sync::Arc::new(move || {
                    studio_door::publish_to_pages(&announce, "jawata://settings-changed", serde_json::Value::Null);
                }));
            }
            // Sprint 13 (v0.13.0): native dynamic menu — the libappindicator
            // path on GNOME hard-routes left-click to the menu and strips
            // per-item icons. Workspace status is shown via monochrome
            // unicode bullets in the menu label (●/◐/○/✗). The webview
            // popover stays as a "rich dashboard" reachable via the
            // "Open dashboard" menu item; "Open manager" raises the full
            // configuration window.
            let initial_menu = rebuild_tray_menu(app.handle())?;

            // Sprint 28 (v3.6.3): NO icon_as_template — see build_tray_icon. The
            // predecessor shipped exactly this call shape and its icon was visible
            // on macOS; the template flag added in v3.6.0 is what removed it.
            let _tray = TrayIconBuilder::with_id(TRAY_ICON_ID)
                .icon(build_tray_icon(selected_tray_icon_variant()))
                .menu(&initial_menu)
                .on_menu_event(|tray, event| {
                    let app_handle = tray.app_handle();
                    let id = event.id().as_ref();
                    match id {
                        "tray_open_dashboard" => {
                            // "Dashboard" is the default view of the main
                            // manager window — raise + focus it. Used both
                            // for routine "I want to glance at status" and
                            // for one-off configuration.
                            show_main_window(app_handle);
                        }
                        "tray_start_all_services" => {
                            run_fleet_action_off_the_event_thread(
                                app_handle,
                                ManagerService::start_all_runtimes,
                            );
                        }
                        "tray_reload_all_services" => {
                            // Sprint 14 (v0.14.0): sequenced stop+start
                            // across every workspace. REL44-12: this used to
                            // block the menu event for the whole stop, and the
                            // start now waits for each import, so it runs on
                            // its own thread; the periodic refresh ticker keeps
                            // the bullets next to each workspace current.
                            run_fleet_action_off_the_event_thread(
                                app_handle,
                                ManagerService::reload_all_runtimes,
                            );
                        }
                        "tray_stop_all_services" => {
                            run_fleet_action_off_the_event_thread(
                                app_handle,
                                ManagerService::stop_all_runtimes,
                            );
                        }
                        "tray_autostart_on_boot" => {
                            // Sprint 14 (v0.14.0): toggle the persisted
                            // setting AND reconcile OS-level autostart
                            // via tauri-plugin-autostart in one click.
                            use tauri_plugin_autostart::ManagerExt;
                            let state = app_handle.state::<AppState>();
                            let next = !state
                                .manager_service
                                .get_settings()
                                .autostart_on_boot;
                            let _ = state.manager_service.set_autostart_on_boot(next);
                            let autolaunch = app_handle.autolaunch();
                            let _ = if next {
                                autolaunch.enable()
                            } else {
                                autolaunch.disable()
                            };
                            refresh_tray_menu(app_handle);
                            // v0.14.1 (bugs.md #4): notify the frontend
                            // that a backend-driven settings write just
                            // happened, so the Settings UI reloads its
                            // locally-cached Svelte variables. Payload
                            // is unit — the listener just calls
                            // getDashboard() to pull the fresh state.
                            studio_door::publish_to_pages(app_handle, "jawata://settings-changed", serde_json::Value::Null);
                        }
                        "tray_quit" => {
                            // The quit prompt is a window dialog, so the window
                            // must be foreground-visible before it is emitted —
                            // on macOS that means restoring the Regular policy
                            // too, or the prompt appears behind everything.
                            show_main_window(app_handle);
                            emit_quit_prompt_event(app_handle, "tray");
                        }
                        other => {
                            if let Some(workspace_name) =
                                other.strip_prefix("tray_workspace_toggle:")
                            {
                                let state = app_handle.state::<AppState>();
                                let _ = state.manager_service.toggle_workspace(workspace_name);
                                refresh_tray_menu(app_handle);
                            }
                        }
                    }
                })
                .build(app)?;

            // Periodic refresh — same cadence and rationale as Sprint 12:
            // catches external state changes (e.g. a workspace's jawata
            // process killed from a shell) so the bullet next to each
            // workspace stays current.
            // The same tick drops the folder lists of editor windows that ended without saying so (a crash, a kill, a shutdown), once at
            // the start so a list from before a reboot is not read, then on every tick (second audit 2026-11-20, finding 2).
            let refresh_handle = app.handle().clone();
            std::thread::spawn(move || {
                refresh_handle.state::<AppState>().manager_service.editor_sweep_ended_windows();
                loop {
                    std::thread::sleep(std::time::Duration::from_secs(
                        TRAY_REFRESH_INTERVAL_SECS,
                    ));
                    refresh_tray_menu(&refresh_handle);
                    refresh_handle.state::<AppState>().manager_service.editor_sweep_ended_windows();
                }
            });

            // The engines' readings (`health_check`) on a thread of their own, every ENGINE_READING_INTERVAL_SECS: every engine is asked in
            // parallel, so one hung engine delays only its own entry and never the tray thread above.
            let reading_handle = app.handle().clone();
            std::thread::spawn(move || loop {
                reading_handle.state::<AppState>().manager_service.refresh_engine_readings();
                std::thread::sleep(std::time::Duration::from_secs(ENGINE_READING_INTERVAL_SECS));
            });

            // Sprint 28b (D6): the canary. Every resident is asked ONE real
            // recall and ONE real compiler question against a fixture every
            // Java workspace has; a resident that cannot answer both flips the
            // tray icon and the dashboard to non-green.
            //
            // Its own thread because each probe is two blocking round-trips
            // against a JVM, and the first round is deferred so a just-launched
            // resident is not called dead while OSGi and JDT are still booting.
            let canary_handle = app.handle().clone();
            let (wake_tx, wake_rx) = std::sync::mpsc::sync_channel::<()>(1);
            let _ = CANARY_WAKE.set(wake_tx);
            std::thread::spawn(move || {
                // The first wait is INTERRUPTIBLE, for the reason on
                // CANARY_FIRST_DELAY_SECS: a wake means a resident just came up, which
                // is exactly the news that makes deferring pointless.
                let _ = wake_rx.recv_timeout(
                    std::time::Duration::from_secs(CANARY_FIRST_DELAY_SECS));
                loop {
                    let health = run_canary_round(&canary_handle);
                    // studio#21: how long to wait depends on WHAT WE JUST LEARNED.
                    // A good answer keeps the slow cadence; anything else is
                    // re-checked quickly, because a stale unhappy verdict is the
                    // one a user is actually staring at. A wake request (a
                    // resident just started, the Field view just opened) cuts
                    // either wait short — and `sync_channel(1)` collapses a burst
                    // of them into a single extra round.
                    let _ = wake_rx.recv_timeout(
                        std::time::Duration::from_secs(health.recheck_after_secs()));
                }
            });

            // studio#26: the fast lane. It asks ONLY whether each resident can
            // read its workspace, and it repaints only when that answer changed
            // — so a healthy machine does no work here beyond one cheap
            // question per resident per five seconds, and a workspace that goes
            // bad is on screen within that.
            let readability_handle = app.handle().clone();
            std::thread::spawn(move || {
                // What the canary was last asked ABOUT. Held here rather than announced
                // by whoever changed it: "Stop all services" from the tray menu left the
                // icon on its previous verdict for up to five minutes, because that
                // handler calls the manager directly while only the dashboard command
                // asked for a fresh round. The stale wait was the worst one available —
                // the verdict before a stop is healthy, and healthy is deliberately on
                // the slow cadence, so stopping invalidated exactly the verdict that is
                // rechecked least often.
                //
                // Detecting the change rather than being told about it covers every
                // path at once — start, stop, reload, a single project, and anything
                // that changes a phase without going through a menu at all.
                let mut last_population: Option<(Vec<String>, Vec<String>)> = None;
                let (changed_tx, changed_rx) = std::sync::mpsc::sync_channel::<()>(1);
                let _ = RUNTIME_CHANGED.set(changed_tx);
                loop {
                    // THE WAIT IS INTERRUPTIBLE, which is what makes the colour event-based
                    // rather than polled. A start or a stop ends it at once and the repaint
                    // below needs no probe to answer; the five-second tick that remains is
                    // the regular check, not the mechanism.
                    let woke_on_a_change = changed_rx
                        .recv_timeout(std::time::Duration::from_secs(READABILITY_INTERVAL_SECS))
                        .is_ok();
                    let state = readability_handle.state::<AppState>();

                    {
                        // EVERY TICK, not only when an event arrived. The event fires the
                        // instant a start is requested, which is BEFORE the phase it
                        // depends on has been written — so the immediate repaint drew the
                        // old answer and, with nothing repainting afterwards, it stayed
                        // there. Harald, dogfooding v4.2.3: "I switch on all. Long time
                        // still blue."
                        //
                        // Affordable because it asks nobody anything, and the tray applier
                        // already skips a repaint when the verdict has not moved.
                        let _ = woke_on_a_change;
                        // 28hb-98: the words are made from the readings the verdict was taken
                        // over, which hold the workspaces a fleet start has not reached yet.
                        let (health, switched_off, board) = state.manager_service.verdict_now();
                        let tooltip = field_view::canary_tooltip(
                            health,
                            &board,
                            &switched_off,
                            field_view::now_millis(),
                        );
                        apply_canary_health_to_tray(&readability_handle, health, &tooltip);
                    }

                    let population = state.manager_service.canary_population_names();
                    if population_change_wakes_the_canary(&last_population, &population) {
                        request_canary_round();
                    }
                    last_population = Some(population);
                    // studio#48: this asks for no server list any more — the refresher
                    // derives the population itself, so this loop and the deep round
                    // cannot disagree about which residents are supposed to be running.
                    if let Some((health, switched_off)) =
                        state.manager_service.refresh_workspace_readability()
                    {
                        let board = state.manager_service.canary_board();
                        let tooltip = field_view::canary_tooltip(
                            health,
                            &board,
                            &switched_off,
                            field_view::now_millis(),
                        );
                        apply_canary_health_to_tray(&readability_handle, health, &tooltip);
                    }
                }
            });

            // Sprint 14 (v0.14.0): reconcile OS-level autostart with
            // the saved `autostart_on_boot` setting at every launch.
            // Best-effort — errors here don't block startup; the next
            // launch reconciles again.
            {
                use tauri_plugin_autostart::ManagerExt;
                let want_autostart = app
                    .state::<AppState>()
                    .manager_service
                    .get_settings()
                    .autostart_on_boot;
                let autolaunch = app.autolaunch();
                let _ = if want_autostart {
                    autolaunch.enable()
                } else {
                    autolaunch.disable()
                };
            }

            // REL44-36: an update changes the text deployed into every client's rules file,
            // and a user who then changed no workspace kept the old text (it was rewritten
            // only when a workspace was added, removed or renamed). Once per studio version,
            // and deferred like the restore below so the window and tray register first.
            {
                let app_handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    app_handle
                        .state::<AppState>()
                        .manager_service
                        .refresh_deployed_configs_after_update();
                });
            }

            // v0.14.1 (bugs.md #7, redesign 2026-06-04): if
            // autostart_on_boot is set, restore the workspaces that
            // were running at last shutdown. "Running at last shutdown"
            // = any project with phase Running | Starting | Failed in
            // the persisted runtime-state.json. (Failed counts because
            // it represents "user wanted this running; it died — retry
            // on next launch".) Deferred ~2 s + separate thread so the
            // tray icon, main window, and event listeners register
            // first.
            //
            // If the user cleanly stopped everything via tray
            // "Stop and Quit", the snapshot reflects Stopped → no
            // restoration. If they Quit (or close-to-tray + Quit, or
            // crash), the snapshot keeps the Running phases →
            // restoration fires.
            // Stage 21 (j): a launch that carries the editor's folders starts the workspace those folders pick (below),
            // not everything that ran at last close; the saved autostart setting still restores all.
            if restore_services_at_launch(
                app.state::<AppState>().manager_service.get_settings().autostart_on_boot,
                is_background_launch(std::env::args()) && editor_launch::editor_folders(std::env::args()).is_empty(),
            ) {
                let app_handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(2));
                    let state = app_handle.state::<AppState>();
                    if let Err(error) = state.manager_service.restore_last_running_workspaces() {
                        eprintln!("auto-restore workspaces failed: {error}");
                    }
                });
            }

            // Stage 21 (j): the first launch carries the editor's folders in the process's own arguments; a second launch
            // reaches the same function through the single-instance callback. The work runs on a thread of its own.
            editor_launch::handle_editor_launch(app.handle(), &std::env::args().collect::<Vec<_>>());

            // Sprint 28 (v3.6.2): check for a runtime update OFF the main thread.
            //
            // This work used to happen inside load_dashboard, which every dashboard read
            // and nine mutating operations call, and which runs on the main thread. With
            // the update policy set to install, launching the app and pressing "stop the
            // services" each blocked the UI for a 112 MB download, and overlapping calls
            // ran several at once. The window painted white and the OS offered to force
            // quit it.
            //
            // Deferred a few seconds so the tray, window and listeners register first —
            // the same reason the auto-restore below waits.
            {
                let app_handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    let state = app_handle.state::<AppState>();
                    match state.manager_service.sync_releases_now() {
                        // Only nudge the UI when something actually changed; a routine
                        // "already current" must not churn the dashboard.
                        Ok(true) => {
                            studio_door::publish_to_pages(&app_handle, "jawata://settings-changed", serde_json::Value::Null);
                        }
                        Ok(false) => {}
                        Err(error) => {
                            studio_log::say(&format!("runtime update check failed: {error}"))
                        }
                    }
                });
            }

            // Sprint 28 (v3.6.1): seat the macOS activation policy on the
            // window's ACTUAL initial visibility rather than assuming it. A normal
            // launch has shown the window just above, so this resolves to
            // `Regular`; a `--background` launch resolves to `Accessory`, no Dock
            // entry and no Cmd+Tab slot, only the tray. It is here so
            // that a later "start hidden to the tray" or autostart-launch change
            // cannot leave Studio in the Cmd+Tab list with no window, which is
            // exactly the dead-entry state this release fixes.
            #[cfg(target_os = "macos")]
            {
                let visible = app
                    .get_webview_window("main")
                    .and_then(|w| w.is_visible().ok())
                    .unwrap_or(true);
                let _ = app.set_activation_policy(if visible {
                    tauri::ActivationPolicy::Regular
                } else {
                    tauri::ActivationPolicy::Accessory
                });
            }

            // Last: the studio is ready, so the launches that arrived while it was constructing are decided now, in arrival order.
            early.open(|argv| deliver_launch(app.handle(), argv));
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // A studio that shows a problem has no state: its window closes as any window does.
                let Some(state) = window.try_state::<AppState>() else {
                    return;
                };
                if state.manager_service.should_close_to_tray() {
                    api.prevent_close();
                    hide_main_window(window.app_handle());
                } else {
                    api.prevent_close();
                    emit_quit_prompt_event(window.app_handle(), "window");
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            startup_problem::startup_problem,
            commands::get_dashboard,
            commands::editor_update_prompts,
            commands::answer_editor_update,
            door_calls::port_call,
            commands::add_project,
            commands::set_project_workspace,
            commands::rename_workspace,
            commands::delete_workspace,
            commands::set_workspace_max_heap,
            commands::set_workspace_plans_folder_command,
            commands::set_workspace_debuggable,
            commands::rename_project,
            commands::delete_project,
            commands::start_all_runtimes,
            commands::start_workspaces,
            commands::fleet_start_running,
            commands::stop_all_runtimes,
            commands::reload_all_runtimes,
            commands::set_autostart_on_boot,
            commands::delete_all_projects,
            commands::discover_workspace_projects,
            commands::scan_folder_for_projects,
            commands::import_workspace_projects,
            commands::update_settings,
            commands::redetect_mcp_client_paths,
            commands::download_or_update_jawata,
            commands::start_runtime,
            commands::stop_runtime,
            commands::get_runtime_status,
            commands::get_services_inventory,
            commands::clean_logs,
            commands::clean_workspaces,
            commands::clean_generated_data,
            commands::probe_services,
            commands::deploy_to_agents,
            commands::deploy_seats,
            commands::knowledge_status,
            commands::resolution_status,
            commands::experience_verb,
            commands::field_status,
            commands::workspace_readability,
            commands::eclipse_workspaces,
            commands::forget_eclipse_workspace,
            commands::editor_theme,
            commands::field_set_silence,
            commands::seats_view,
            commands::permissions_view,
            commands::save_permissions,
            commands::workflow_view,
            commands::seat_change,
            commands::seat_config_save,
            commands::seat_config_apply,
            commands::brains_status,
            commands::brain_probe,
            commands::brain_connect,
            commands::engine_versions,
            wizard_commands::java_status,
            wizard_commands::language_verticals,
            wizard_commands::clangd_check,
            wizard_commands::license_status,
            commands::conversation_models,
            commands::get_quit_prompt_context,
            commands::perform_quit_action,
        ])
        .build(context)
        .expect("error while running jawata-studio")
        .run(|_app_handle, _event| {
            // Sprint 28 (v3.6.1): macOS "reopen" — clicking the Dock icon, or
            // selecting the app, while it runs with no visible window. Without
            // this the event was dropped and the window never came back, so a
            // Studio closed to the tray was a dead entry: selectable, and doing
            // nothing when selected. `.run(context)` takes no callback at all,
            // which is why nothing handled it.
            //
            // macOS-only: `RunEvent::Reopen` does not exist on other targets.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen {
                has_visible_windows,
                ..
            } = _event
            {
                if !has_visible_windows {
                    show_main_window(_app_handle);
                }
            }
            // Quitting stops every process the studio recorded, by its recorded handle or pid only, on every target.
            if let tauri::RunEvent::Exit = _event {
                // A studio that ended before it had a state (a second start, a problem) has nothing recorded to stop.
                if let Some(state) = _app_handle.try_state::<AppState>() {
                    state.manager_service.stop_recorded_on_exit();
                }
            }
        });
}

/// Ask the canary thread for a round NOW (studio#21).
///
/// Bounded to one pending request: a burst — several residents starting at
/// once, a window regaining focus while the Field view mounts — costs one extra
/// round, not one per event. Silent when the thread is not up yet; a missed
/// wake only means the periodic cadence applies, never a wrong verdict.
/// Whether a change in what the canary would probe should cut its wait short.
///
/// TWO CLAUSES, and the second is the one that is easy to get wrong. A change wakes the
/// canary — that is the whole point, because the verdict standing before a stop is
/// healthy, and healthy is deliberately on the slow cadence, so a stop invalidates
/// exactly the answer that is rechecked least often.
///
/// But the FIRST observation wakes nothing. There is no previous answer for it to differ
/// from, and treating "I have not looked before" as a change would fire a round seconds
/// after launch — pre-empting the deliberate first delay that exists so a resident still
/// booting is not probed and called dead. That delay is a design decision this watcher
/// must not quietly overturn.
fn population_change_wakes_the_canary(
    last: &Option<(Vec<String>, Vec<String>)>,
    current: &(Vec<String>, Vec<String>),
) -> bool {
    match last {
        None => false,
        Some(previous) => previous != current,
    }
}

/// Fired whenever a runtime actually starts or stops, so the tray repaints on the ACTION.
///
/// Harald, dogfooding v4.2.2: *"The color change should be event based and immediate. The
/// pull after x seconds is just to prove and check on a regular basis."*
///
/// It is sent from `RuntimeManager`'s own three mutators rather than from the five service
/// methods above them, and that is the whole design: every start and every stop in this
/// product passes through those three, so a caller cannot forget to announce what it just
/// did. The tray menu forgetting exactly that is what made a stop take five minutes to
/// show.
///
/// `sync_channel(1)` deliberately: a burst — "stop all" across three workspaces — collapses
/// into one repaint rather than three, and a full buffer means a repaint is already owed.
static RUNTIME_CHANGED: std::sync::OnceLock<std::sync::mpsc::SyncSender<()>> =
    std::sync::OnceLock::new();

/// Announce that a runtime's state changed. Never blocks, so it is safe to call while
/// holding the runtime lock.
pub(crate) fn notify_runtime_changed() {
    if let Some(tx) = RUNTIME_CHANGED.get() {
        let _ = tx.try_send(());
    }
}

static CANARY_WAKE: std::sync::OnceLock<std::sync::mpsc::SyncSender<()>> =
    std::sync::OnceLock::new();

pub(crate) fn request_canary_round() {
    #[cfg(test)]
    CANARY_REQUESTS_ON_THIS_THREAD.with(|count| count.set(count.get() + 1));
    if let Some(tx) = CANARY_WAKE.get() {
        let _ = tx.try_send(());
    }
}

#[cfg(test)]
thread_local! {
    static CANARY_REQUESTS_ON_THIS_THREAD: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How often the canary was asked for a round on the calling thread: the seam a test of the manager reads, because a
/// test thread of its own sees no other test's requests.
#[cfg(test)]
pub(crate) fn canary_requests_on_this_thread() -> usize {
    CANARY_REQUESTS_ON_THIS_THREAD.with(|count| count.get())
}

#[cfg(test)]
mod canary_counter_tests {
    #[test]
    fn after_call_canary_counter_counts_this_threads_requests() {
        let before = crate::canary_requests_on_this_thread();

        crate::request_canary_round();
        crate::request_canary_round();

        assert_eq!(crate::canary_requests_on_this_thread(), before + 2);
    }
}

/// One canary round: probe every resident, publish the verdict, and let the
/// tray wear it. Passive throughout — the only user-visible effect is a colour.
///
/// Returns the verdict so the caller can decide how soon to ask again.
fn run_canary_round<R: Runtime>(app: &AppHandle<R>) -> field_view::CanaryHealth {
    // 28h S15 (D27): a resident that has come up on a newer engine is the moment a held skill may be
    // written. Cheap when nothing is pending: one lock and a return.
    if let Err(error) = app.state::<AppState>().manager_service.redeploy_seats_for_new_engine() {
        studio_log::say(&format!("seats not deployed again after an engine change: {error}"));
    }
    let population = app.state::<AppState>().manager_service.canary_population();
    if population.probe.is_empty() && population.switched_off.is_empty() {
        // Nothing deployed yet — an absence, not a failure, and the SAME truth as
        // everything being stopped: there is nobody to ask. Both are Idle.
        return field_view::CanaryHealth::Idle;
    }
    // studio#48: only the residents that are SUPPOSED to be running are probed. A
    // stopped one is not asked and so cannot be classified — which is the fix, rather
    // than probing it and giving its silence a gentler name.
    // MARKED, so a resident whose process is up but not yet ready is not counted a
    // fault. Both judging paths must use the marked form or they disagree, and the deep
    // round is the one that runs while a cold start is actually happening.
    let results = app
        .state::<AppState>()
        .manager_service
        .canary_round_marked(&population);
    let probed = results.len();
    let health = app.state::<AppState>().manager_service.publish_canary(results);
    let health = field_view::fold_switched_off(health, probed, population.switched_off.len());
    // The board is read back rather than kept, so the words describe the SAME rows the
    // verdict was taken over — publish_canary stitches loading runs into them, and a
    // tooltip built from the pre-stitch copy would report a fresh import every round.
    let board = app.state::<AppState>().manager_service.canary_board();
    let tooltip = field_view::canary_tooltip(
        health,
        &board,
        &population.switched_off,
        field_view::now_millis(),
    );
    apply_canary_health_to_tray(app, health, &tooltip);
    health
}

/// How long an UNCHANGED verdict may go without its icon being sent again.
///
/// REL44-10, measured on 4.4.5 (2026-10-15): a sent icon is not a shown icon. The Ubuntu
/// AppIndicator shell reads the PNG the tray library writes AFTER the call that wrote it has
/// returned Ok, and it failed to — "Impossible to read image info … Failed to recognize image
/// format", 28 such lines in 36 hours — so the panel kept the old amber while the studio held
/// green, and nothing ever sent the icon again because the verdict did not move. The newest file
/// on disk decoded to the green disc while the user looked at amber.
///
/// So an unchanged verdict is re-sent once a minute. The readability tick calls the applier
/// every five seconds, which is why this is an interval and not "every call": every send writes
/// a new file for the shell to read, and twelve a minute would buy nothing a single one does
/// not.
const TRAY_REASSERT_MILLIS: u64 = 60_000;

/// Whether the icon must be sent now, given what was last sent and when.
///
/// Pure so the rule the fix rests on is testable without a tray: a CHANGED verdict is sent at
/// once, and an unchanged one is sent again once [`TRAY_REASSERT_MILLIS`] has passed — because
/// the only evidence that a send was shown is the shell's, and the studio cannot read it.
fn tray_icon_paint_due(
    last: Option<(field_view::CanaryHealth, u64)>,
    health: field_view::CanaryHealth,
    now_millis: u64,
) -> bool {
    match last {
        None => true,
        Some((sent, _)) if sent != health => true,
        Some((_, sent_at)) => now_millis.saturating_sub(sent_at) >= TRAY_REASSERT_MILLIS,
    }
}

/// One send of the tray icon. `Ok` means the platform ACCEPTED the send — never that the shell
/// SHOWED it, which is the gap REL44-10 is about: the AppIndicator shell read the icon file after
/// the call had returned Ok, and failed to.
trait IconSink {
    fn send(&self, health: field_view::CanaryHealth) -> Result<(), String>;
}

/// What the applier remembers between calls: the verdict it last sent, and when.
///
/// REL44-10: the decide-send-record sequence lives here rather than inline in the applier, so a
/// test can drive it through a fake tray. With the rule tested alone, a send-only-on-change check
/// kept in the applier would have passed every test while the panel stayed amber for good.
struct TrayIconPainter {
    last: Option<(field_view::CanaryHealth, u64)>,
}

impl TrayIconPainter {
    const fn new() -> Self {
        Self { last: None }
    }

    /// Send `health` when [`tray_icon_paint_due`] says so, and remember it only when the send
    /// was accepted — so a refused send is tried again on the next call, and an accepted one is
    /// repeated once the interval passes. Answers whether a send was accepted.
    fn paint(
        &mut self,
        health: field_view::CanaryHealth,
        now_millis: u64,
        sink: &dyn IconSink,
    ) -> bool {
        if !tray_icon_paint_due(self.last, health, now_millis) {
            return false;
        }
        if let Err(e) = sink.send(health) {
            eprintln!("jawata-studio: {e}");
            return false;
        }
        self.last = Some((health, now_millis));
        true
    }
}

/// The live tray as an [`IconSink`].
struct AppTraySink<'a, R: Runtime> {
    app: &'a AppHandle<R>,
}

impl<R: Runtime> IconSink for AppTraySink<'_, R> {
    fn send(&self, health: field_view::CanaryHealth) -> Result<(), String> {
        let tray = self
            .app
            .tray_by_id(TRAY_ICON_ID)
            .ok_or_else(|| format!("tray_by_id({TRAY_ICON_ID}) returned None"))?;
        let icon = build_tray_icon_for(selected_tray_icon_variant(), health);
        tray.set_icon(Some(icon))
            .map_err(|e| format!("tray.set_icon failed: {e}"))
    }
}

/// Swap the tray icon when the verdict changed, and send an unchanged one again once
/// [`TRAY_REASSERT_MILLIS`] has passed. Every swap is a D-Bus message the shell re-renders,
/// and the tray menu ticker already taught this file what a per-second swap looks like to a
/// user — which is why the re-send is an interval rather than every call.
fn apply_canary_health_to_tray<R: Runtime>(
    app: &AppHandle<R>,
    health: field_view::CanaryHealth,
    tooltip: &str,
) {
    use std::sync::Mutex;
    static PAINTER: Mutex<TrayIconPainter> = Mutex::new(TrayIconPainter::new());
    static LAST_TOOLTIP: Mutex<Option<String>> = Mutex::new(None);

    // studio#48: THE TOOLTIP IS TRACKED SEPARATELY FROM THE VERDICT, because its text
    // moves while the verdict does not — a load's minute count climbs, and a second
    // workspace can break while the tray is already amber. Gating the words on the
    // colour would freeze them at whatever was true when the colour last changed, which
    // is the same staleness studio#21 fixed one layer up.
    let tooltip_changed = {
        let last = LAST_TOOLTIP.lock().unwrap();
        last.as_deref() != Some(tooltip)
    };
    if tooltip_changed {
        // REL44-11: the same words go into the menu, which every platform renders — the tooltip
        // is not shown at all by the Ubuntu/Pop!_OS AppIndicator shell. Stored before the
        // tooltip is attempted, so a platform that refuses tooltips still gets the words.
        *TRAY_VERDICT_WORDS.lock().unwrap() = Some(tooltip.to_string());
        refresh_tray_menu(app);
        if let Some(tray) = app.tray_by_id(TRAY_ICON_ID) {
            if let Err(e) = tray.set_tooltip(Some(tooltip)) {
                // Not fatal and deliberately not an early return: the COLOUR is the
                // load-bearing half, and a platform that refuses tooltips must not cost
                // the user their icon as well.
                eprintln!("jawata-studio: tray.set_tooltip failed: {e}");
            } else {
                *LAST_TOOLTIP.lock().unwrap() = Some(tooltip.to_string());
            }
        }
    }

    PAINTER
        .lock()
        .unwrap()
        .paint(health, field_view::now_millis(), &AppTraySink { app });
}

fn emit_quit_prompt_event<R: Runtime>(app_handle: &tauri::AppHandle<R>, source: &str) {
    let state = app_handle.state::<AppState>();
    let payload = QuitPromptEvent {
        source: source.to_string(),
        running_services: state.manager_service.running_services_count(),
        tray_enabled: state.manager_service.is_system_tray_enabled(),
    };
    let _ = app_handle.emit("jawata://quit-requested", payload);
}

/// Sprint 13 (v0.13.0): monochrome status glyph for the workspace menu
/// rows. `IconMenuItem` images are stripped at the AppIndicator D-Bus
/// boundary on GNOME, so the menu label is the only place we can show
/// status — and emoji glyphs (🟢/🟡) come from the system emoji font at
/// a fixed pixel size unrelated to the menu's point size, which makes
/// them dominate the row. These monochrome shapes (●/◐/○/✗) render in
/// the menu's own font, sized 1× with the surrounding text.
fn phase_glyph(phase: &RuntimePhase) -> &'static str {
    match phase {
        RuntimePhase::Running => "●",   // solid       — running
        RuntimePhase::Starting => "◐",  // half-filled — transitioning
        // hollow — off; a workspace waiting its turn in a fleet start is not running yet either
        RuntimePhase::Stopped | RuntimePhase::Queued => "○",
        RuntimePhase::Failed => "✗",    // ballot X    — error
    }
}

/// Sprint 13 (v0.13.0): build the tray menu reflecting the current set
/// of workspaces.
///
/// Menu shape (his order, 2026-10-23, refined 2026-10-24):
///   Open dashboard            (raises the full manager window)
///   ─────
///   jawata studio 4.4.10 / engine 4.4.15   (disabled; the versions)
///   ─────
///   Workspaces — 3 of 3 healthy  (disabled header, only when ≥1 workspace; carries the
///                                           verdict in words, REL44-11; with no workspace the
///                                           verdict is a line of its own)
///     ●  Jawata_WS          (toggle on click)
///     ○  BETA-WS
///   ─────
///   Start all services / Reload all services / Stop all services
///   ─────
///   Autostart on boot
///   ─────
///   Quit
///
/// Per-workspace items have id `tray_workspace_toggle:<workspace_name>`;
/// the tray's `on_menu_event` handler parses the suffix and toggles.
/// The tray's verdict IN WORDS, as the menu's own first row.
///
/// REL44-11 (Harald, 2026-10-15: "No tooltip on ubuntu / PopOs"). studio#48 made the tooltip the
/// channel that says WHICH workspace and WHY when the disc turns amber, and the Ubuntu/Pop!_OS
/// AppIndicator shell shows no tooltip at all — so on his platform an amber tray could not say
/// anything, and the menu's dots are the PROCESS phase, not the health. The menu is the one
/// surface every platform renders, so the same sentence is carried there.
static TRAY_VERDICT_WORDS: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The label of the verdict row, or none before the first verdict exists.
///
/// Pure so the menu's rule is testable without a tray: the row is exactly the tooltip's words,
/// never a summary of them, because a second phrasing is a second thing that can drift.
fn tray_verdict_row(words: Option<&str>) -> Option<String> {
    words
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_string)
}

/// What decides whether the menu must be rebuilt: the workspaces' phases, the autostart
/// checkmark, and — since REL44-11 — the verdict words, so a change in WHY the tray is amber
/// reaches the menu and is not held back by an unchanged workspace list.
type TrayMenuKey = (Vec<(String, RuntimePhase)>, Vec<String>, bool, Option<String>, Option<String>);

fn tray_menu_key(
    workspaces: Vec<(String, RuntimePhase)>,
    eclipse: &[eclipse_notes::EclipseWorkspaceRow],
    autostart_on_boot: bool,
    words: Option<&str>,
    versions: Option<&str>,
) -> TrayMenuKey {
    let eclipse_lines = eclipse.iter().map(eclipse_notes::EclipseWorkspaceRow::tray_label).collect();
    (workspaces, eclipse_lines, autostart_on_boot, tray_verdict_row(words), versions.map(str::to_string))
}

/// One row of the tray menu, before any platform builds it.
#[derive(Debug, Clone, PartialEq)]
enum TrayRow {
    Item { id: String, label: String, enabled: bool },
    Check { id: String, label: String, checked: bool },
    Separator,
}

/// The tray menu's rows, decided without a tray.
///
/// REL44-11: what the menu SAYS is decided here, so a test reads the rows a platform would show.
/// When the verdict row was decided inside the builder, its tests could only reach the helper
/// that names it, and dropping the row from the menu passed every one of them.
fn tray_menu_rows(
    words: Option<&str>,
    workspaces: &[(String, RuntimePhase)],
    eclipse: &[eclipse_notes::EclipseWorkspaceRow],
    autostart_on_boot: bool,
    versions: Option<&str>,
) -> Vec<TrayRow> {
    let item = |id: &str, label: &str, enabled: bool| TrayRow::Item {
        id: id.to_string(),
        label: label.to_string(),
        enabled,
    };
    let mut rows = Vec::new();
    // His order, 2026-10-23: "Open dashboard should be the first in the tray, because this is what
    // you do most. then status which is jawata versions first and then the healthiness".
    rows.push(item("tray_open_dashboard", "Open dashboard", true));
    rows.push(TrayRow::Separator);
    // The status: both are statements, so greyed. His request of 2026-10-22 put the versions in
    // the tray; REL44-11 made the verdict words a row because his shell shows no tooltip.
    let verdict = tray_verdict_row(words);
    if let Some(versions) = versions {
        rows.push(item("tray_versions", versions, false));
    }
    // His order, 2026-10-24: "The healthy status goes in Workspaces (3/3 healthy)". The health is
    // the state of the workspaces, so it rides in their line; only with no workspace to carry it
    // does it keep a line of its own, because the menu is the one surface a tray without tooltips
    // can say WHY it is amber on.
    let health_on_its_own_line = workspaces.is_empty() && eclipse.is_empty() && verdict.is_some();
    if health_on_its_own_line {
        if let Some(row) = &verdict {
            rows.push(item("tray_verdict", row, false));
        }
    }
    if versions.is_some() || health_on_its_own_line {
        rows.push(TrayRow::Separator);
    }
    if !workspaces.is_empty() || !eclipse.is_empty() {
        let header = match &verdict {
            Some(words) => format!("Workspaces — {}", words.strip_prefix("jawata — ").unwrap_or(words)),
            None => "Workspaces".to_string(),
        };
        rows.push(item("tray_workspaces_header", &header, false));
        for (name, phase) in workspaces {
            // 28h-bugfixes 2e W4 (row 28hb-256): a workspace waiting its turn in a fleet start says so in its own row, in the words
            // of the header and the dashboard; with the hollow dot alone it read as switched off
            let waiting = if *phase == RuntimePhase::Queued { " — waiting to start" } else { "" };
            rows.push(item(
                &format!("tray_workspace_toggle:{name}"),
                &format!("  {}  {}{}", phase_glyph(phase), name, waiting),
                true,
            ));
        }
        // 28k Stage 20: the Eclipse workspaces, beside the headless ones. A greyed statement with an id the menu
        // handler does not act on: an Eclipse workspace is shown, never started (contract §14.1, S3).
        for workspace in eclipse {
            rows.push(item(&format!("tray_eclipse:{}", workspace.id), &workspace.tray_label(), false));
        }
        rows.push(TrayRow::Separator);
    }
    rows.push(item("tray_start_all_services", "Start all services", true));
    rows.push(item("tray_reload_all_services", "Reload all services", true));
    rows.push(item("tray_stop_all_services", "Stop all services", true));
    rows.push(TrayRow::Separator);
    // Sprint 14 (v0.14.0): tray-side autostart toggle. A check item surfaces a native checkmark
    // on most platforms; GNOME-via-AppIndicator strips per-item icons but still honours the menu
    // protocol's checked state, so the toggle stays legible.
    rows.push(TrayRow::Check {
        id: "tray_autostart_on_boot".to_string(),
        label: "Autostart on boot".to_string(),
        checked: autostart_on_boot,
    });
    rows.push(TrayRow::Separator);
    rows.push(item("tray_quit", "Quit", true));
    rows
}

/// The rows with a row for each window without Java of the studio's own engine, each directly above the separator that precedes
/// "Start all services" (the place the own engine's line had). With no such window the rows are as they were.
fn tray_with_windows_without_java(rows: Vec<TrayRow>, own: Option<&(RuntimePhase, Vec<String>)>) -> Vec<TrayRow> {
    let Some((_, names)) = own else { return rows };
    if names.is_empty() {
        return rows;
    }
    let labels = window_tray_labels(own);
    let Some(start_all) = rows.iter().position(|r| matches!(r, TrayRow::Item { id, .. } if id == "tray_start_all_services")) else {
        return rows;
    };
    let mut rows = rows;
    // the separator before "Start all services" sits at start_all - 1; the window rows go in before it, in the order given
    let at = start_all.saturating_sub(1);
    for (offset, (name, label)) in names.iter().zip(labels).enumerate() {
        rows.insert(at + offset, TrayRow::Item { id: format!("tray_window_without_java:{name}"), label, enabled: false });
    }
    rows
}

/// The labels of the windows without Java, one per window: `  <glyph>  <name> (no Java)`, in the order given.
fn window_tray_labels(own: Option<&(RuntimePhase, Vec<String>)>) -> Vec<String> {
    match own {
        Some((phase, names)) => names.iter().map(|name| format!("  {}  {} (no Java)", phase_glyph(phase), name)).collect(),
        None => Vec::new(),
    }
}

#[cfg(test)]
mod own_engine_tray_tests {
    use super::*;

    fn header(rows: &[TrayRow]) -> Option<String> {
        rows.iter().find_map(|r| match r {
            TrayRow::Item { id, label, .. } if id == "tray_workspaces_header" => Some(label.clone()),
            _ => None,
        })
    }

    fn position_of(rows: &[TrayRow], wanted: &str) -> usize {
        rows.iter().position(|r| matches!(r, TrayRow::Item { id, .. } if id == wanted)).expect(wanted)
    }

    fn three() -> Vec<(String, RuntimePhase)> {
        vec![
            ("a".to_string(), RuntimePhase::Running),
            ("b".to_string(), RuntimePhase::Running),
            ("c".to_string(), RuntimePhase::Running),
        ]
    }

    fn labels_of(rows: &[TrayRow]) -> Vec<String> {
        rows.iter().filter_map(|r| match r {
            TrayRow::Item { label, .. } => Some(label.clone()),
            _ => None,
        }).collect()
    }

    #[test]
    fn tray_two_windows_without_java_show_a_row_each_with_the_own_engines_circle() {
        let rows = tray_menu_rows(Some("jawata — 3 of 3 healthy"), &three(), &[], false, Some("jawata 4.6.0"));
        let own = (RuntimePhase::Running, vec!["notes".to_string(), "quantefakt-web".to_string()]);
        let with = tray_with_windows_without_java(rows.clone(), Some(&own));
        assert_eq!(with.len(), rows.len() + 2, "one row more per window");
        let glyph = phase_glyph(&RuntimePhase::Running);
        let notes = TrayRow::Item {
            id: "tray_window_without_java:notes".into(),
            label: format!("  {glyph}  notes (no Java)"),
            enabled: false,
        };
        let quantefakt = TrayRow::Item {
            id: "tray_window_without_java:quantefakt-web".into(),
            label: format!("  {glyph}  quantefakt-web (no Java)"),
            enabled: false,
        };
        let notes_at = with.iter().position(|r| *r == notes).expect("the notes row");
        let quantefakt_at = with.iter().position(|r| *r == quantefakt).expect("the quantefakt-web row");
        let last_workspace = with.iter().rposition(|r| matches!(r, TrayRow::Item { id, .. } if id.starts_with("tray_workspace_toggle:"))).expect("a workspace");
        let start = position_of(&with, "tray_start_all_services");
        assert!(last_workspace < notes_at && notes_at < quantefakt_at && quantefakt_at < start, "under the workspaces, in order, above Start all");
        assert_eq!(header(&with), header(&rows), "the workspaces header is unchanged");
    }

    #[test]
    fn tray_own_engine_running_with_no_window_shows_no_window_row_and_no_windows_without_java_line() {
        let rows = tray_menu_rows(Some("jawata — 3 of 3 healthy"), &three(), &[], false, Some("jawata 4.6.0"));
        let empty = (RuntimePhase::Running, Vec::<String>::new());
        assert_eq!(tray_with_windows_without_java(rows.clone(), Some(&empty)), rows, "no window, no row");
        assert_eq!(tray_with_windows_without_java(rows.clone(), None), rows, "no own engine, no row");
        assert!(labels_of(&rows).iter().all(|l| !l.contains("Windows without Java")));
    }

    #[test]
    fn tray_no_row_says_windows_without_java() {
        let rows = tray_menu_rows(Some("jawata — 3 of 3 healthy"), &three(), &[], false, Some("jawata 4.6.0"));
        let own = (RuntimePhase::Running, vec!["notes".to_string(), "quantefakt-web".to_string()]);
        let with = tray_with_windows_without_java(rows, Some(&own));
        assert!(labels_of(&with).iter().all(|l| !l.contains("Windows without Java")), "{:?}", labels_of(&with));
    }

    #[test]
    fn tray_window_labels_change_when_a_window_opens_or_the_phase_changes() {
        let one = window_tray_labels(Some(&(RuntimePhase::Running, vec!["notes".to_string()])));
        let two = window_tray_labels(Some(&(RuntimePhase::Running, vec!["notes".to_string(), "quantefakt-web".to_string()])));
        let stopped = window_tray_labels(Some(&(RuntimePhase::Stopped, vec!["notes".to_string()])));
        let none = window_tray_labels(None);
        assert_eq!(one.len(), 1, "{one:?}");
        assert_eq!(two.len(), 2, "{two:?}");
        assert!(none.is_empty(), "{none:?}");
        assert!(one != two && one != stopped && two != stopped && none != one && none != stopped, "four different answers");
    }
}

/// `studio <v> · engine <v>` for the tray, from the running studio and the engine it starts.
fn tray_versions_row<R: Runtime>(app: &AppHandle<R>) -> String {
    // The tray refreshes every second, and the engine's version is a directory read plus a manifest
    // parse per installed engine (the S19 round-2 audit). It changes only on an engine update, so it
    // is read at most every 30 s.
    static CACHE: std::sync::Mutex<Option<(std::time::Instant, String)>> = std::sync::Mutex::new(None);
    let mut cache = CACHE.lock().unwrap();
    let fresh = cache
        .as_ref()
        .filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(30))
        .map(|(_, label)| label.clone());
    let engine = fresh.unwrap_or_else(|| {
        let label = app
            .state::<AppState>()
            .manager_service
            .engine_version_label()
            .unwrap_or_else(|| "not installed".to_string());
        *cache = Some((std::time::Instant::now(), label.clone()));
        label
    });
    tray_versions_label(&app.package_info().version.to_string(), &engine)
}

/// The tray's versions line.
fn tray_versions_label(studio: &str, engine: &str) -> String {
    format!("jawata studio {studio} / engine {engine}")
}

fn rebuild_tray_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    use tauri::menu::{CheckMenuItemBuilder, MenuItemBuilder};

    let workspaces: Vec<(String, RuntimePhase)> = app
        .state::<AppState>()
        .manager_service
        .workspace_status_summary()
        .into_iter()
        .map(|s| (s.workspace_name, s.phase))
        .collect();

    // Sprint 14 (v0.14.0): pulled out separately because the tray-side
    // toggle for "Autostart on boot" needs its CURRENT value to render
    // the checkmark correctly each rebuild. Tray refresh is keyed off
    // both the workspace snapshot AND this bool (see refresh_tray_menu).
    let autostart_on_boot = app
        .state::<AppState>()
        .manager_service
        .get_settings()
        .autostart_on_boot;
    let words = TRAY_VERDICT_WORDS.lock().unwrap().clone();

    // The Eclipse rows come from the same function the dashboard list is built from (28k Stage 20, S2).
    let eclipse = app.state::<AppState>().manager_service.eclipse_workspace_rows();

    let versions = tray_versions_row(app);
    let mut builder = MenuBuilder::new(app);
    // the studio's own engine, for windows without Java, has a row of its own for each such window, beside the workspaces, which it is not counted among
    let own = app.state::<AppState>().manager_service.own_engine_tray_windows();
    let rows = tray_with_windows_without_java(
        tray_menu_rows(words.as_deref(), &workspaces, &eclipse, autostart_on_boot, Some(&versions)),
        own.as_ref(),
    );
    for row in rows {
        builder = match row {
            TrayRow::Item { id, label, enabled } => {
                let item = MenuItemBuilder::new(label).id(id).enabled(enabled).build(app)?;
                builder.item(&item)
            }
            TrayRow::Check { id, label, checked } => {
                let item = CheckMenuItemBuilder::with_id(id, label).checked(checked).build(app)?;
                builder.item(&item)
            }
            TrayRow::Separator => builder.separator(),
        };
    }
    builder.build()
}

/// Rebuild the tray menu and swap it onto the live tray icon — but only
/// when the underlying state changed since the last tick. Skipping the
/// swap on steady state matters because every `tray.set_menu` swap fires
/// a D-Bus message that the GNOME shell extension re-renders, which is
/// visible to the user as menu flicker. With change-detection, the menu
/// only re-renders when something actually changed (rename / add /
/// delete / phase transition).
///
/// The cached `LAST` value is the snapshot of `(workspace_name, phase)`
/// pairs that drove the most recent successful menu swap.
/// REL44-12: a fleet action from the tray runs on a thread of its own. The tray's menu event
/// arrives on the UI thread, and a fleet start now WAITS for each workspace's import to finish
/// before starting the next — minutes, not seconds. On the event thread that wait froze the
/// tray and the window for its whole length; here the menu answers at once and the periodic
/// refresh shows each workspace come up.
fn run_fleet_action_off_the_event_thread<R: Runtime>(
    app: &AppHandle<R>,
    action: fn(&ManagerService) -> Result<manager_service::ManagerDashboard, String>,
) {
    let handle = app.clone();
    std::thread::spawn(move || {
        let _ = action(&handle.state::<AppState>().manager_service);
        // studio#21: residents just changed state — ask the canary now.
        request_canary_round();
        refresh_tray_menu(&handle);
    });
}

fn refresh_tray_menu<R: Runtime>(app: &AppHandle<R>) {
    use std::sync::Mutex;
    // Sprint 14 (v0.14.0): cache key extended with `autostart_on_boot`
    // so toggling the tray checkable from elsewhere (Settings checkbox
    // saves through update_settings) forces a rebuild — otherwise the
    // periodic refresh would see the workspace snapshot unchanged and
    // skip the swap, leaving the checkmark stale.
    static LAST: Mutex<Option<(TrayMenuKey, Vec<String>)>> = Mutex::new(None);

    let workspace_snapshot: Vec<(String, RuntimePhase)> = app
        .state::<AppState>()
        .manager_service
        .workspace_status_summary()
        .into_iter()
        .map(|s| (s.workspace_name, s.phase))
        .collect();
    let autostart_on_boot = app
        .state::<AppState>()
        .manager_service
        .get_settings()
        .autostart_on_boot;
    let words = TRAY_VERDICT_WORDS.lock().unwrap().clone();
    let versions = tray_versions_row(app);
    let eclipse = app.state::<AppState>().manager_service.eclipse_workspace_rows();
    // the own engine's windows without Java are part of what decides a rebuild: a window opened or closed, or a change of the own
    // engine's phase, must reach the menu, or it would never show
    let own = app.state::<AppState>().manager_service.own_engine_tray_windows();
    let snapshot = (tray_menu_key(workspace_snapshot, &eclipse, autostart_on_boot, words.as_deref(), Some(&versions)), window_tray_labels(own.as_ref()));

    {
        let last = LAST.lock().unwrap();
        if last.as_ref() == Some(&snapshot) {
            return; // unchanged — no rebuild, no swap, no flicker
        }
    }

    let menu = match rebuild_tray_menu(app) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("jawata-studio: rebuild_tray_menu failed: {e}");
            return;
        }
    };
    if let Some(tray) = app.tray_by_id(TRAY_ICON_ID) {
        if let Err(e) = tray.set_menu(Some(menu)) {
            eprintln!("jawata-studio: tray.set_menu failed: {e}");
            return;
        }
    } else {
        eprintln!("jawata-studio: tray_by_id({TRAY_ICON_ID}) returned None");
        return;
    }

    *LAST.lock().unwrap() = Some(snapshot);
}


#[cfg(test)]
mod tray_icon_tests {
    /// The disc colour alone, for assertions that are about the hue and not the shape.
    ///
    /// It lived in production until the tray gained a hollow style: the only caller that
    /// wanted a bare colour was a fixed-green wrapper that the parameterised drawing
    /// superseded, and once that went this had none. The hollow-wiring gate is what said
    /// so — dead without `cfg(test)`, alive with it, which is its definition of a
    /// function the product does not run and the tests keep alive.
    fn tray_disc_colour(health: super::field_view::CanaryHealth) -> [u8; 4] {
        match super::tray_disc_style(health) {
            super::DiscStyle::Filled(colour) => colour,
            // The RING is the hue these assertions are about — it is what says how the
            // running residents are doing. The fill answers a different question.
            super::DiscStyle::RingOn { ring, .. } => ring,
        }
    }

    use super::*;

    /// REL44-10: a verdict that does not move is SENT AGAIN, because a send the shell failed to
    /// show is invisible to the studio. Before the fix the applier sent only on a change, so on
    /// 4.4.5 a green verdict whose one send the AppIndicator shell could not read left the panel
    /// amber for good.
    #[test]
    fn an_unchanged_verdict_is_sent_again_once_the_interval_passes() {
        use field_view::CanaryHealth::Green;
        let sent_at = 1_000_000;
        assert!(
            tray_icon_paint_due(Some((Green, sent_at)), Green, sent_at + TRAY_REASSERT_MILLIS),
            "green sent a minute ago is sent again — the only evidence it was SHOWN is the shell's"
        );
        assert!(
            tray_icon_paint_due(Some((Green, sent_at)), Green, sent_at + 10 * TRAY_REASSERT_MILLIS),
            "and an hour later still: the re-send is not a one-off"
        );
    }

    /// A shell that accepts every send and silently fails to show the first `drops` of them —
    /// the 4.4.5 AppIndicator shell, which logged "Failed to recognize image format" for a file
    /// the studio had already been told was set. `shown` is what the user sees.
    struct DroppingShell {
        drops: usize,
        sends: std::cell::Cell<usize>,
        shown: std::cell::Cell<field_view::CanaryHealth>,
    }

    impl IconSink for DroppingShell {
        fn send(&self, health: field_view::CanaryHealth) -> Result<(), String> {
            self.sends.set(self.sends.get() + 1);
            if self.sends.get() > self.drops {
                self.shown.set(health);
            }
            Ok(())
        }
    }

    /// REL44-10, the test the finding named: a tray whose first send of the new verdict is
    /// silently dropped still ends on that verdict. The panel shows amber, the studio's verdict
    /// turns green, and the applier is called on the five-second readability tick for two
    /// minutes. Before the fix the one accepted send was the last one, and the panel stayed
    /// amber however long the studio held green.
    #[test]
    fn a_tray_that_drops_the_first_send_still_ends_on_the_current_verdict() {
        use field_view::CanaryHealth::{Degraded, Green};
        let shell = DroppingShell {
            drops: 1,
            sends: std::cell::Cell::new(0),
            shown: std::cell::Cell::new(Degraded),
        };
        let mut painter = TrayIconPainter::new();
        for tick in 0..=24u64 {
            painter.paint(Green, 1_000_000 + tick * 5_000, &shell);
        }
        assert_eq!(
            shell.shown.get(),
            Green,
            "the panel must end on the studio's verdict, not on the send the shell dropped \
             ({} sends in two minutes)",
            shell.sends.get()
        );
        assert!(
            shell.sends.get() <= 3,
            "and the five-second tick must not become a send every five seconds: {} sends",
            shell.sends.get()
        );
    }

    /// A send the platform REFUSED is not remembered as sent, so the next tick tries again at
    /// once instead of waiting out the interval — the behaviour the applier had before REL44-10,
    /// kept when the decision moved into the painter.
    #[test]
    fn a_refused_send_is_tried_again_on_the_next_tick() {
        use field_view::CanaryHealth::Green;
        struct RefusesOnce(std::cell::Cell<usize>);
        impl IconSink for RefusesOnce {
            fn send(&self, _: field_view::CanaryHealth) -> Result<(), String> {
                self.0.set(self.0.get() + 1);
                if self.0.get() == 1 { Err("tray.set_icon failed: test".into()) } else { Ok(()) }
            }
        }
        let sink = RefusesOnce(std::cell::Cell::new(0));
        let mut painter = TrayIconPainter::new();
        assert!(!painter.paint(Green, 1_000_000, &sink), "the refused send reports false");
        assert!(painter.paint(Green, 1_005_000, &sink), "and the next tick sends again");
    }

    /// REL44-11: on Linux the tooltip is never shown, so the menu carries the verdict's words —
    /// the SAME sentence, naming the workspace and the reason, and nothing before the first
    /// verdict exists.
    #[test]
    fn the_menu_carries_the_verdict_words_a_linux_tray_cannot_show() {
        let degraded = field_view::judge_canary(
            "orb-strategy",
            "http://127.0.0.1:65000/mcp",
            Err("request failed: connection refused".into()),
            Err("request failed: connection refused".into()),
            0,
            0,
        );
        let board = vec![degraded];
        let health = field_view::canary_health(&board, 0);
        let words = field_view::canary_tooltip(health, &board, &[], 0);

        let row = tray_verdict_row(Some(&words)).expect("a verdict gives the menu a row");
        assert_eq!(row, words.trim(), "the row IS the tooltip's sentence, not a second phrasing");
        assert!(row.contains("orb-strategy"), "it names the workspace: {row}");
        assert!(row.contains("not accepting connections"), "and why it is amber: {row}");
        assert_eq!(tray_verdict_row(None), None, "no verdict yet, no row");
        assert_eq!(tray_verdict_row(Some("  ")), None, "and an empty sentence is not a row");
    }

    /// REL44-11, the test the finding named: for a Degraded board the menu a platform builds
    /// carries the verdict's words, as its first row, disabled, naming the workspace and why.
    #[test]
    fn the_menu_of_a_degraded_board_names_the_workspace_and_why() {
        let degraded = field_view::judge_canary(
            "orb-strategy",
            "http://127.0.0.1:65000/mcp",
            Err("request failed: connection refused".into()),
            Err("request failed: connection refused".into()),
            0,
            0,
        );
        let board = vec![degraded];
        let words = field_view::canary_tooltip(field_view::canary_health(&board, 0), &board, &[], 0);
        let workspaces = vec![("orb-strategy".to_string(), RuntimePhase::Running)];

        let rows = tray_menu_rows(Some(&words), &workspaces, &[], false, None);
        // His order of 2026-10-24: the health goes in the Workspaces line, not on a line of its own.
        let at = rows
            .iter()
            .position(|r| matches!(r, TrayRow::Item { id, .. } if id == "tray_workspaces_header"))
            .unwrap_or_else(|| panic!("the menu carries the Workspaces line: {rows:?}"));
        match &rows[at] {
            TrayRow::Item { label, enabled, .. } => {
                assert!(label.starts_with("Workspaces"), "it is still the Workspaces line: {label}");
                assert!(label.contains("orb-strategy"), "it names the workspace: {label}");
                assert!(label.contains("not accepting connections"), "and why it is amber: {label}");
                assert!(!enabled, "a statement, not a command");
            }
            other => panic!("unexpected row {other:?}"),
        }
        assert!(
            !rows.iter().any(|r| matches!(r, TrayRow::Item { id, .. } if id == "tray_verdict")),
            "with workspaces to hang it on, the health has no line of its own: {rows:?}"
        );
        let plain = tray_menu_rows(None, &workspaces, &[], false, None);
        assert!(
            plain.iter().any(|r| matches!(r, TrayRow::Item { id, label, .. }
                if id == "tray_workspaces_header" && label == "Workspaces")),
            "and before any verdict exists the line says only Workspaces"
        );
    }

    /// Without a workspace there is nothing for the health to hang on, so it keeps a line of its
    /// own, below the versions: the words are the only place a tray with no tooltip can say why.
    #[test]
    fn without_workspaces_the_health_keeps_a_line_of_its_own() {
        let rows = tray_menu_rows(Some("jawata — nothing started yet"), &[], &[], false, Some("jawata studio 4.4.10 / engine 4.4.15"));
        let ids: Vec<&str> = rows
            .iter()
            .filter_map(|r| match r {
                TrayRow::Item { id, .. } | TrayRow::Check { id, .. } => Some(id.as_str()),
                TrayRow::Separator => None,
            })
            .collect();
        assert_eq!(&ids[..3], &["tray_open_dashboard", "tray_versions", "tray_verdict"], "{ids:?}");
    }

    /// His wording, 2026-10-24: "jawata studio 4.4.10 / engine 4.4.15".
    #[test]
    fn the_versions_line_reads_jawata_studio_slash_engine() {
        assert_eq!(tray_versions_label("4.4.10", "4.4.15"), "jawata studio 4.4.10 / engine 4.4.15");
        assert_eq!(tray_versions_label("4.4.10", "not installed"), "jawata studio 4.4.10 / engine not installed");
    }

    /// 28h-bugfixes 2e W4 (row 28hb-256), his words: "the java desing workspace did not start from studio immediately. I had to
    /// psuh it once again." During a fleet start the tray row of a workspace that waits its turn showed the hollow dot of one that
    /// is off and no word, so it looked as if the start had not taken. The row says it now, in the words the header and the
    /// dashboard use; a stopped workspace's row and a running one's are as before.
    #[test]
    fn the_tray_row_of_a_workspace_waiting_its_turn_says_so() {
        let workspaces = vec![
            ("dev".to_string(), RuntimePhase::Running),
            ("off".to_string(), RuntimePhase::Stopped),
            ("patterns".to_string(), RuntimePhase::Queued),
        ];
        let rows = tray_menu_rows(None, &workspaces, &[], false, None);
        let label_of = |name: &str| {
            rows.iter()
                .find_map(|r| match r {
                    TrayRow::Item { id, label, .. } if id == &format!("tray_workspace_toggle:{name}") => Some(label.clone()),
                    _ => None,
                })
                .expect("the workspace has a row")
        };
        assert_eq!(label_of("patterns"), "  ○  patterns — waiting to start", "THE CLAIM: the waiting workspace's row does not say it waits");
        assert_eq!(label_of("off"), "  ○  off", "CONTROL: a stopped workspace's row is unchanged");
        assert_eq!(label_of("dev"), "  ●  dev", "CONTROL: a running workspace's row is unchanged");
    }

    /// His request, 2026-10-22: "tray -> I would like to have the version numbers of studio and
    /// mcp shown". One greyed row, above Quit; and a new engine must rebuild the menu.
    #[test]
    fn the_tray_names_the_studio_and_engine_versions() {
        let workspaces = vec![("patterns".to_string(), RuntimePhase::Running)];
        let rows = tray_menu_rows(None, &workspaces, &[], false, Some("studio 4.4.8 · engine 4.4.13"));
        let at = rows
            .iter()
            .position(|r| matches!(r, TrayRow::Item { id, .. } if id == "tray_versions"))
            .expect("the menu carries a versions row");
        match &rows[at] {
            TrayRow::Item { label, enabled, .. } => {
                assert_eq!(label, "studio 4.4.8 · engine 4.4.13");
                assert!(!enabled, "a statement, not a command");
            }
            other => panic!("unexpected row {other:?}"),
        }
        assert!(
            matches!(rows.last(), Some(TrayRow::Item { id, .. }) if id == "tray_quit"),
            "Quit stays last"
        );
        assert_ne!(
            tray_menu_key(workspaces.clone(), &[], true, None, Some("studio 4.4.8 · engine 4.4.12")),
            tray_menu_key(workspaces, &[], true, None, Some("studio 4.4.8 · engine 4.4.13")),
            "an engine update must rebuild the menu"
        );
    }

    /// His order, 2026-10-23: "Open dashboard should be the first in the tray, because this is what
    /// you do most. then status which is jawata versions first and then the healthiness e.g. 3
    /// residents healthy and then the workspaces etc".
    #[test]
    fn the_tray_opens_with_the_dashboard_then_the_versions_then_the_health() {
        let workspaces = vec![("patterns".to_string(), RuntimePhase::Running)];
        let rows = tray_menu_rows(
            Some("jawata — 3 of 3 healthy"),
            &workspaces,
            &[],
            false,
            Some("studio 4.4.9 · engine 4.4.15"),
        );
        let ids: Vec<&str> = rows
            .iter()
            .filter_map(|r| match r {
                TrayRow::Item { id, .. } | TrayRow::Check { id, .. } => Some(id.as_str()),
                TrayRow::Separator => None,
            })
            .collect();
        assert_eq!(
            &ids[..4],
            &["tray_open_dashboard", "tray_versions", "tray_workspaces_header", "tray_workspace_toggle:patterns"],
            "the dashboard first, then the versions, then the workspaces with the health in their line: {ids:?}"
        );
        let header = rows
            .iter()
            .find_map(|r| match r {
                TrayRow::Item { id, label, .. } if id == "tray_workspaces_header" => Some(label.as_str()),
                _ => None,
            })
            .expect("the Workspaces line");
        assert_eq!(header, "Workspaces — 3 of 3 healthy", "his '3/3 healthy' in the Workspaces line");
        assert_eq!(ids.last(), Some(&"tray_quit"), "Quit stays last: {ids:?}");
    }

    /// REL44-11's other half: a change in the WORDS alone must rebuild the menu — the workspace
    /// list does not move when a second workspace breaks while the tray is already amber.
    #[test]
    fn a_change_in_the_words_alone_changes_the_menu_key() {
        let workspaces = vec![("patterns".to_string(), RuntimePhase::Running)];
        let healthy = tray_menu_key(workspaces.clone(), &[], true, Some("jawata — 1 of 1 healthy"), None);
        let broken = tray_menu_key(workspaces.clone(), &[], true, Some("jawata — patterns: store not answering"), None);
        assert_ne!(healthy, broken, "new words must not be held back by an unchanged workspace list");
        assert_eq!(
            healthy,
            tray_menu_key(workspaces, &[], true, Some("jawata — 1 of 1 healthy"), None),
            "and the same words and list are the same key, so a steady state does not flicker"
        );
    }

    /// TEXTUAL, on purpose: building the tray needs a live app handle, which a unit test cannot stand up, so what the two
    /// tray functions ask for is read from their source. `rebuild_tray_menu` (builds the menu) and `refresh_tray_menu`
    /// (decides whether to rebuild it) must each obtain the Eclipse rows by calling
    /// `ManagerService::eclipse_workspace_rows`, the function the dashboard builds its list from. A tray fed by another
    /// reader or row builder would pass every test that supplies the rows itself.
    #[test]
    fn the_tray_obtains_its_eclipse_rows_from_the_one_function_the_dashboard_uses() {
        let source = include_str!("lib.rs");
        let body = |name: &str| -> &str {
            let start = source.find(&format!("\nfn {name}<R: Runtime>")).unwrap_or_else(|| panic!("no fn {name}"));
            let rest = &source[start + 1..];
            // A top-level function ends at the first closing brace in column 0.
            &rest[..rest.find("\n}\n").unwrap_or(rest.len())]
        };
        for name in ["rebuild_tray_menu", "refresh_tray_menu"] {
            let text = body(name);
            assert_eq!(
                1,
                text.matches("manager_service.eclipse_workspace_rows()").count(),
                "{name} must take the Eclipse rows from ManagerService::eclipse_workspace_rows"
            );
            for other in ["eclipse_notes::", "read_notes(", "eclipse_rows(", "default_notes_dir"] {
                assert!(!text.contains(other), "{name} must not build Eclipse rows another way ({other})");
            }
        }
    }

    fn eclipse_row(name: &str, running: bool) -> eclipse_notes::EclipseWorkspaceRow {
        eclipse_notes::EclipseWorkspaceRow {
            id: format!("/ws/{name}"),
            name: name.to_string(),
            path: Some(format!("/ws/{name}")),
            running,
            newer_jawata: false,
            status_text: if running { "running" } else { "not running" }.to_string(),
            projects: vec![],
        }
    }

    /// 28k Stage 20 (S2/S3): an Eclipse workspace is a greyed statement beside the headless ones, with an id the
    /// menu handler does not act on, so there is nothing in the tray to start.
    #[test]
    fn eclipse_workspaces_stand_beside_the_headless_ones_as_greyed_statements() {
        let workspaces = vec![("patterns".to_string(), RuntimePhase::Running)];
        let eclipse = vec![eclipse_row("ide", true), eclipse_row("closed", false)];
        let rows = tray_menu_rows(None, &workspaces, &eclipse, false, None);
        let items: Vec<(&str, &str, bool)> = rows
            .iter()
            .filter_map(|r| match r {
                TrayRow::Item { id, label, enabled } => Some((id.as_str(), label.as_str(), *enabled)),
                _ => None,
            })
            .collect();
        let at = |id: &str| items.iter().position(|(i, _, _)| *i == id).unwrap_or_else(|| panic!("no row {id}: {items:?}"));
        assert!(at("tray_workspace_toggle:patterns") < at("tray_eclipse:/ws/ide"), "after the headless workspaces");
        assert!(at("tray_eclipse:/ws/ide") < at("tray_start_all_services"), "inside the Workspaces block");
        assert_eq!(("tray_eclipse:/ws/ide", "  ●  ide — Eclipse", false), items[at("tray_eclipse:/ws/ide")]);
        assert_eq!(("tray_eclipse:/ws/closed", "  ○  closed — Eclipse, not running", false), items[at("tray_eclipse:/ws/closed")]);
        assert!(items[at("tray_workspace_toggle:patterns")].2, "the headless workspace is still a switch");
        // Nothing in the handler acts on an Eclipse id.
        let source = include_str!("lib.rs");
        let handler_start = source.find(".on_menu_event(").unwrap();
        let handler = &source[handler_start..handler_start + source[handler_start..].find(".build(app)?").unwrap()];
        assert!(!handler.contains("tray_eclipse"), "the tray's menu handler must not act on an Eclipse row");
    }

    #[test]
    fn a_machine_with_only_eclipse_workspaces_still_has_a_workspaces_block() {
        let rows = tray_menu_rows(Some("jawata — nothing started yet"), &[], &[eclipse_row("ide", true)], false, None);
        assert!(rows.iter().any(|r| matches!(r, TrayRow::Item { id, label, .. }
            if id == "tray_workspaces_header" && label == "Workspaces — nothing started yet")));
        assert!(!rows.iter().any(|r| matches!(r, TrayRow::Item { id, .. } if id == "tray_verdict")), "the words ride in the Workspaces line");
    }

    #[test]
    fn an_eclipse_workspace_opening_or_closing_changes_the_menu_key() {
        let key = |eclipse: &[eclipse_notes::EclipseWorkspaceRow]| tray_menu_key(vec![], eclipse, false, None, None);
        assert_ne!(key(&[eclipse_row("ide", true)]), key(&[eclipse_row("ide", false)]), "closing is a change");
        assert_ne!(key(&[]), key(&[eclipse_row("ide", true)]), "opening is a change");
        assert_eq!(key(&[eclipse_row("ide", true)]), key(&[eclipse_row("ide", true)]), "a steady state is the same key");
    }

    /// The control: the five-second readability tick must NOT turn into a send every five
    /// seconds, and a change must not wait for the interval.
    #[test]
    fn a_change_is_sent_at_once_and_a_repeat_inside_the_interval_is_not() {
        use field_view::CanaryHealth::{Degraded, Green};
        let sent_at = 1_000_000;
        assert!(tray_icon_paint_due(None, Green, sent_at), "nothing sent yet: send");
        assert!(
            tray_icon_paint_due(Some((Degraded, sent_at)), Green, sent_at + 1),
            "a changed verdict is sent at once, not a minute later"
        );
        assert!(
            !tray_icon_paint_due(Some((Green, sent_at)), Green, sent_at + 5_000),
            "the same verdict five seconds later is not sent again — that is the tick"
        );
        assert!(
            !tray_icon_paint_due(Some((Green, sent_at)), Green, sent_at + TRAY_REASSERT_MILLIS - 1),
            "nor one millisecond before the interval"
        );
    }

    /// Sprint 28 (v3.6.3): the tray icon is the BRANDED, FULL-COLOUR mark on every
    /// platform — macOS included — and is handed to the tray with no template flag.
    ///
    /// This replaces two tests that pinned a macOS-only template image. The premise
    /// behind that image was wrong: v3.6.0 assumed an opaque dark disc would be
    /// invisible on a dark menu bar, and the predecessor product disproved it —
    /// javalens-manager drew the same full-bleed opaque disc, passed it with no
    /// template flag, carried zero macOS-specific tray code, and its icon was visible
    /// on the same machine. Template mode uses the alpha channel alone, which is what
    /// made the icon disappear; v3.6.1 then changed the template's shape, fixing the
    /// wrong thing a second time.
    ///
    /// So what needs pinning is the opposite of what was pinned before: the icon must
    /// stay OPAQUE and COLOURED, because an alpha-only or transparent-background icon
    /// is the failure.
    #[test]
    fn tray_icon_is_opaque_and_coloured_on_every_platform() {
        for variant in [TrayIconVariant::ArchCircle, TrayIconVariant::CoffeeCircle] {
            let icon = build_tray_icon(variant);
            let rgba = icon.rgba();
            let total = (TRAY_ICON_SIZE * TRAY_ICON_SIZE) as usize;

            // The disc is opaque across the middle — not a silhouette, not a stroke.
            let centre = ((TRAY_ICON_SIZE / 2) * TRAY_ICON_SIZE + TRAY_ICON_SIZE / 2) as usize;
            assert_eq!(
                rgba[centre * 4 + 3],
                255,
                "{variant:?}: the disc must be opaque at its centre"
            );

            // And it carries COLOUR. A template image would be alpha-only, so its
            // colour channels convey nothing; that is the state this test forbids.
            let coloured = (0..total).any(|i| {
                let (r, g, b, a) = (rgba[i * 4], rgba[i * 4 + 1], rgba[i * 4 + 2], rgba[i * 4 + 3]);
                a == 255 && !(r == g && g == b)
            });
            assert!(
                coloured,
                "{variant:?}: the tray icon must carry brand colour — an alpha-only \
                 image is what vanished from the macOS menu bar in v3.6.0/v3.6.1"
            );
        }
    }

    /// Sprint 28b (D6): a degraded canary changes the tray icon, and it changes
    /// it PASSIVELY — a different colour on the same mark, nothing else.
    ///
    /// The verdict half of this is driven with no resident, no agent session and
    /// no network: `judge_canary` is pure, so "the resident could not answer"
    /// is expressible as data. That matters because the state this guards is
    /// precisely the one where nothing is running to ask.
    #[test]
    fn a_degraded_resident_flips_the_tray_icon() {
        let degraded = field_view::judge_canary(
            "alpha",
            "http://127.0.0.1:65000/mcp",
            Err("request failed: connection refused".into()),
            Err("request failed: connection refused".into()),
            0, // never answered, so no latency to report
            0,
        );
        assert!(!degraded.green);
        let health = field_view::canary_health(std::slice::from_ref(&degraded), 0);
        assert_eq!(field_view::CanaryHealth::Degraded, health);

        let alarmed = tray_disc_colour(health);
        let healthy = tray_disc_colour(field_view::CanaryHealth::Green);
        assert_ne!(healthy, alarmed, "the tray must LOOK different, not merely know");

        // The centre pixel of the built icon carries the alarmed colour, so the
        // flip reaches the image the tray is handed and not just a helper.
        let icon = build_tray_icon_for(TrayIconVariant::ArchCircle, health);
        let rgba = icon.rgba();
        let centre = ((TRAY_ICON_SIZE / 2) * TRAY_ICON_SIZE + TRAY_ICON_SIZE / 2) as usize;
        let corner_of_disc = ((2 * TRAY_ICON_SIZE) + TRAY_ICON_SIZE / 2) as usize;
        assert_eq!(255, rgba[centre * 4 + 3], "still an opaque disc");
        assert_eq!(
            [alarmed[0], alarmed[1], alarmed[2]],
            [
                rgba[corner_of_disc * 4],
                rgba[corner_of_disc * 4 + 1],
                rgba[corner_of_disc * 4 + 2]
            ],
            "the disc wears the alarmed colour"
        );

        // studio#48 CHANGED WHAT THESE TWO CLAIM, and the change is the point.
        //
        // They used to assert that "not looked yet" and "still starting up" are painted
        // the SAME as healthy — true then, because all three shared the brand colour, and
        // the claim being made was only "this is not an alarm". That is the weaker half of
        // what a reader needs: it says the tray will not cry wolf, and says nothing about
        // whether the tray can tell them apart. It could not. Three states, one colour.
        //
        // Now each is its own state, so both halves are asserted: NOT the alarm, and NOT
        // healthy either. Grey is the catch-all and what it catches is "we do not know" —
        // which is also the promise `CanaryHealth::Unknown` makes in its own doc comment
        // ("never rendered as green") and which the tray used to break by painting it
        // byte-identical to Green.
        let unknown = tray_disc_colour(field_view::CanaryHealth::Unknown);
        let loading = tray_disc_colour(field_view::CanaryHealth::Loading);
        assert_ne!(alarmed, unknown, "not looked yet is not an alarm");
        assert_ne!(healthy, unknown, "and it must not claim health either");
        // issue #16: every healthy launch of a large workspace used to wear the alarm for
        // five minutes. It must still not — and it must still not read as finished.
        assert_ne!(alarmed, loading, "still starting up is not an alarm");
        assert_ne!(healthy, loading, "nor is it done");
        assert_eq!(unknown, loading, "both are the one state: we do not know yet");
    }

    /// studio#48: the reduced state is a SHAPE, and the shape is what carries it.
    ///
    /// A hollow disc reads as "less" without reading as "wrong". The test is therefore
    /// about PIXELS rather than about the enum: the centre of a reduced icon is
    /// transparent where every other state's centre is opaque, and the ring is present
    /// at the edge — so the two claims a hollow mark makes (it is still there; it is
    /// visibly less) are checked separately.
    #[test]
    fn the_two_partial_states_share_a_ring_and_differ_in_what_fills_it() {
        // THE MARK HAS TWO CHANNELS, and each assertion below reads one of them.
        //
        // It used to be a hollow ring with nothing inside, which this test pinned as "the
        // middle is empty — that IS the signal". Harald's ruling of 2026-09-11 filled it:
        // a hollow centre is the only part of this icon whose appearance belongs to the
        // user's menu bar rather than to us, and it is the mark that means "this is how
        // things will stay", so it is the one looked at longest.
        let centre = ((TRAY_ICON_SIZE / 2) * TRAY_ICON_SIZE + TRAY_ICON_SIZE / 2) as usize;
        let fill_of = |health| {
            let icon = build_tray_icon_for(TrayIconVariant::ArchCircle, health);
            let rgba = icon.rgba();
            [
                rgba[centre * 4],
                rgba[centre * 4 + 1],
                rgba[centre * 4 + 2],
                rgba[centre * 4 + 3],
            ]
        };

        // CHANNEL ONE — the ring. Both partial states make the same claim about the
        // residents that ARE answering, so both rings are the same green.
        assert_eq!(
            tray_disc_colour(field_view::CanaryHealth::Reduced),
            tray_disc_colour(field_view::CanaryHealth::PartlyUp),
            "both mean 'the running ones are healthy', so the ring must not differ"
        );

        // CHANNEL TWO — the fill, which is the whole reason there are two states. Blue
        // says nothing more is coming; grey says more is.
        assert_eq!([29, 47, 78, 255], fill_of(field_view::CanaryHealth::Reduced),
            "the rest are off BY CHOICE — the company blue, the same 'present, nothing \
             being asked' it means on its own, scoped to the part switched off");
        assert_eq!([110, 114, 120, 255], fill_of(field_view::CanaryHealth::PartlyUp),
            "the rest are still coming — grey, so the user waits rather than acts");
        assert_ne!(
            fill_of(field_view::CanaryHealth::Reduced),
            fill_of(field_view::CanaryHealth::PartlyUp),
            "settled and transient must be tellable apart, or the second state buys nothing"
        );

        // AND NOTHING IS TRANSPARENT ANY MORE. Without this a build that drew no fill at
        // all would satisfy the ring assertions above, and the mark would once again take
        // its centre from whatever the menu bar happens to be.
        for health in [
            field_view::CanaryHealth::Idle,
            field_view::CanaryHealth::Green,
            field_view::CanaryHealth::Reduced,
            field_view::CanaryHealth::PartlyUp,
            field_view::CanaryHealth::Degraded,
            field_view::CanaryHealth::Loading,
            field_view::CanaryHealth::Unknown,
        ] {
            assert_eq!(255, fill_of(health)[3], "{health:?} must be opaque at its centre");
        }
    }

    /// studio#48: healthy stopped being the company colour, deliberately.
    ///
    /// Harald, 2026-09-10, on why: *"if we give it real meaning all the time and not only
    /// showing company color which might change."* With healthy painted in the brand, the
    /// tray carried ONE bit — meaning lived only in the departure from the logo — and a
    /// rebrand would silently change what the tray meant. Semantics must not hang off a
    /// brand asset.
    #[test]
    fn healthy_is_not_the_brand_colour() {
        let batik_indigo = [29, 47, 78, 255];

        // THE ONE STATE THAT WEARS THE BRAND, and pinning it here is what keeps the rule
        // above honest rather than merely narrowed. Idle makes NO health claim: it is
        // what the product looks like when nothing is running and nothing has been
        // asked. So a rebrand changes how "nothing running" looks and leaves every
        // verdict about a running system alone — which is exactly the property the rest
        // of this test exists to protect. Without this assertion the rule could be
        // satisfied by the blue disappearing entirely, which is not what was decided.
        assert_eq!(
            batik_indigo,
            tray_disc_colour(field_view::CanaryHealth::Idle),
            "nothing-running is the company mark, by Harald's ruling of 2026-09-10"
        );

        for health in [
            field_view::CanaryHealth::Green,
            field_view::CanaryHealth::Reduced,
            field_view::CanaryHealth::Degraded,
            field_view::CanaryHealth::Loading,
            field_view::CanaryHealth::Unknown,
        ] {
            assert_ne!(
                batik_indigo,
                tray_disc_colour(health),
                "{health:?} must mean something on its own, not borrow the logo"
            );
        }
    }

    /// studio#21: an UNHAPPY verdict is re-checked soon, a happy one is not.
    ///
    /// Measured live on 2026-08-18: after a resident restart both residents
    /// answered the canary's own probes correctly while the tray was still
    /// amber, because the verdict was up to five minutes old. Harald's ruling:
    /// "Cold start is ok until it is up, but not 5 minutes." The colour during
    /// startup is honest; the staleness afterwards is the defect.
    ///
    /// This pins the RULE (which wait follows which verdict) rather than the
    /// thread, because the thread's sleep is not observable from a test — and a
    /// rule nothing asserts is how a constant drifts back.
    /// The FIRST wait must be interruptible, and the wake must survive arriving early.
    ///
    /// The canary defers its first round by 45 s so a resident still booting is not
    /// called degraded. That deferral was a plain `thread::sleep`, which the wake
    /// channel could not reach — so the tray stayed amber for the full 45 s even when
    /// every resident was ready in ten, and the signal saying "booting finished" could
    /// not shorten it. Reported as a couple of minutes of amber after an upgrade.
    ///
    /// What this pins is the CHANNEL BEHAVIOUR the fix rests on, not the thread — the
    /// thread's wait is no more observable from a test than the sleep was. The crux is
    /// ordering: the wake is sent when a resident comes up, which is BEFORE the canary
    /// thread reaches its wait. `sync_channel(1)` buffers exactly that one send, so the
    /// wait returns at once instead of losing the wake and sitting out the timeout.
    #[test]
    fn a_wake_sent_before_the_first_wait_is_not_lost() {
        let (tx, rx) = std::sync::mpsc::sync_channel::<()>(1);

        // The resident comes up FIRST — the ordering that matters.
        tx.send(()).expect("the buffered slot takes one wake");

        let started = std::time::Instant::now();
        let woke = rx.recv_timeout(std::time::Duration::from_secs(CANARY_FIRST_DELAY_SECS));
        let waited = started.elapsed();

        assert!(woke.is_ok(), "the early wake must be delivered, not dropped");
        assert!(
            waited < std::time::Duration::from_secs(1),
            "the first wait must END on the wake rather than run out the {}s deferral - it waited {:?}",
            CANARY_FIRST_DELAY_SECS,
            waited
        );
    }

    /// The control: with no wake, the wait is the deferral and not zero.
    ///
    /// Without this the assertion above passes against a channel that returns
    /// immediately whatever happens, which would defeat the deferral entirely and
    /// report a booting resident as degraded — the defect the 45 s exists to prevent.
    #[test]
    fn with_no_wake_the_first_wait_actually_waits() {
        let (_tx, rx) = std::sync::mpsc::sync_channel::<()>(1);

        let started = std::time::Instant::now();
        let woke = rx.recv_timeout(std::time::Duration::from_millis(150));

        assert!(woke.is_err(), "no wake means the wait times out rather than returning");
        assert!(
            started.elapsed() >= std::time::Duration::from_millis(140),
            "and it must actually have waited"
        );
    }

    #[test]
    fn stopping_a_workspace_wakes_the_canary_and_starting_the_app_does_not() {
        // THE DEFECT THIS CLOSES, in its own terms: "Stop all services" from the tray
        // menu left the icon showing the previous verdict for up to five minutes. That
        // handler calls the manager directly, and only the dashboard command asked for a
        // fresh round — one operation, two callers, one of them remembering. The change
        // is now DETECTED, so a caller cannot forget and a caller that does not exist yet
        // is covered too.
        let all_running = (
            vec!["javata-dev".to_string(), "orb-strategy".to_string()],
            vec![],
        );
        let one_stopped = (
            vec!["javata-dev".to_string()],
            vec!["orb-strategy".to_string()],
        );
        let all_stopped = (
            vec![],
            vec!["javata-dev".to_string(), "orb-strategy".to_string()],
        );

        assert!(
            !population_change_wakes_the_canary(&None, &all_running),
            "the FIRST observation must wake nothing — there is nothing to differ from, \
             and firing here would pre-empt the deliberate first delay that keeps a \
             still-booting resident from being probed and called dead"
        );
        assert!(
            !population_change_wakes_the_canary(&Some(all_running.clone()), &all_running),
            "an unchanged population must not wake it every five seconds"
        );
        assert!(
            population_change_wakes_the_canary(&Some(all_running.clone()), &one_stopped),
            "stopping ONE workspace moves it from probed to switched-off, and the tray \
             owes a fresh verdict"
        );
        assert!(
            population_change_wakes_the_canary(&Some(one_stopped), &all_stopped),
            "and stopping the rest is the case that was slowest of all — the verdict it \
             invalidates is the healthy one, which is rechecked least often"
        );
        assert!(
            population_change_wakes_the_canary(&Some(all_stopped), &all_running),
            "starting again must wake it too, or the tray stays blue over a running machine"
        );
    }

    #[test]
    fn an_unhappy_verdict_is_rechecked_soon_a_happy_one_is_not() {
        // IT CALLS THE PRODUCTION RULE. The previous version declared its own copy of
        // the `match` and looped over three of the five variants, so it was blind twice
        // over: a changed arm would not have reached it, and `Reduced` was simply not in
        // the list. Both halves were live — `Reduced` fell through the production `_`
        // into the fast cadence and this test stayed green.
        let wait_for = field_view::CanaryHealth::recheck_after_secs;

        assert_eq!(CANARY_INTERVAL_SECS, wait_for(field_view::CanaryHealth::Green));
        assert_eq!(
            CANARY_INTERVAL_SECS,
            wait_for(field_view::CanaryHealth::Reduced),
            "a workspace switched off is a DECISION, not a fault, so it earns the slow \
             cadence — charging a user twenty times the probe load for having configured \
             their machine is what the catch-all arm did"
        );
        for unhappy in [
            field_view::CanaryHealth::Degraded,
            field_view::CanaryHealth::Loading,
            field_view::CanaryHealth::Unknown,
        ] {
            assert_eq!(
                CANARY_RECHECK_SECS,
                wait_for(unhappy),
                "{unhappy:?} must be re-checked on the short cadence — a user \
                 staring at amber is staring at the verdict that is most likely \
                 to be out of date"
            );
        }
        assert!(
            CANARY_RECHECK_SECS * 4 <= CANARY_INTERVAL_SECS,
            "the recheck cadence must be materially faster than the healthy one, \
             or recovery is still invisible: recheck={CANARY_RECHECK_SECS}s \
             healthy={CANARY_INTERVAL_SECS}s"
        );
        assert!(
            CANARY_RECHECK_SECS >= 5,
            "but not so fast that two blocking round-trips per resident become a \
             load generator"
        );
    }

    /// The branded (Linux/Windows) icon keeps its filled disc — the template
    /// change must not have flattened the brand mark everywhere.
    #[test]
    fn branded_icon_keeps_its_opaque_disc() {
        let branded = build_tray_icon(TrayIconVariant::ArchCircle);
        let alphas: Vec<u8> = branded.rgba().iter().skip(3).step_by(4).copied().collect();
        let center = ((TRAY_ICON_SIZE / 2) * TRAY_ICON_SIZE + TRAY_ICON_SIZE / 2) as usize;
        assert_eq!(alphas[center], 255, "the branded disc stays opaque");
    }
}

/// REL44-12: the rule two comments cited for months while the test they named did not exist.
/// A fleet action that WAITS — a start that waits for each import, a reload that polls the stop —
/// must never run on a thread a person is looking at. On the event thread the tray and the window
/// froze for the whole wait; the fix is to put the wait elsewhere, and this test is what keeps it
/// there, because nothing about a blocking call looks wrong where it is written.
#[cfg(test)]
mod ui_thread_tests {
    /// Quitting the studio stops every recorded runtime: the run-event closure of `run()` has an Exit arm that calls
    /// `stop_recorded_on_exit(`. The slice ends at the test module, so this test's own text cannot satisfy it.
    #[test]
    fn exit_event_stops_recorded_runtimes() {
        let source = include_str!("lib.rs");
        let from = source.find(".run(|_app_handle, _event| {").expect("run() ends with the run-event closure");
        let end = from + source[from..].find("#[cfg(test)]").expect("the closure is followed by the test modules");
        let closure = &source[from..end];
        let exit = closure.find("tauri::RunEvent::Exit").expect("the run-event closure has an Exit arm");
        assert!(
            closure[exit..].contains("stop_recorded_on_exit("),
            "the Exit arm must stop every recorded runtime"
        );
        assert!(
            closure[exit..].contains("try_state::<AppState>()"),
            "7d-arch-9: a studio that ends before it has a state (a second start, a problem) must not panic in the Exit arm"
        );
    }

    /// A second start is checked for a hanging first studio before the window system is built, and the first studio
    /// keeps its heartbeat from `.setup(` onward. The slices end before the test modules, so this test's own text cannot satisfy them.
    #[test]
    fn second_start_is_checked_before_the_builder_and_the_heartbeat_is_kept() {
        let source = include_str!("lib.rs");
        let from = source.find("pub fn run() {").expect("run() is in lib.rs");
        let builder = from + source[from..].find("tauri::Builder::default()").expect("run() builds the window system");
        assert!(
            source[from..builder].contains("first_studio::second_start_says("),
            "run() must check for a hanging first studio before the builder"
        );
        let setup = source.find(".setup(move |app| {").expect("the builder has a setup closure");
        let end = setup + source[setup..].find("#[cfg(test)]").expect("the setup closure is followed by the test modules");
        assert!(
            source[setup..end].contains("first_studio::keep_heartbeat("),
            "the setup closure must keep the heartbeat of this studio"
        );
    }

    /// The fleet methods that sleep or poll. A call to one of them from a synchronous command or
    /// from inside the tray's menu handler is a call that blocks the thread the UI runs on.
    const WAITING_FLEET_CALLS: [&str; 4] = [
        "manager_service.start_all_runtimes(",
        "manager_service.reload_all_runtimes(",
        "manager_service.start_workspaces(",
        "manager_service.stop_all_runtimes(",
    ];

    /// The tray's menu handler as written, from `.on_menu_event(` to the `.build(app)?` that
    /// closes it — the only region whose code runs on the tray's event thread.
    fn tray_menu_handler() -> &'static str {
        let source = include_str!("lib.rs");
        let start = source.find(".on_menu_event(").expect("the tray has a menu handler");
        let end = start
            + source[start..]
                .find(".build(app)?")
                .expect("the menu handler is closed by the tray builder's .build(app)?");
        &source[start..end]
    }

    /// Every Tauri command as (is it async, its body), in source order.
    fn commands() -> Vec<(bool, String, &'static str)> {
        let source = include_str!("commands.rs");
        let mut out = Vec::new();
        let marks: Vec<usize> = source.match_indices("#[tauri::command]").map(|(i, _)| i).collect();
        for (n, &at) in marks.iter().enumerate() {
            let end = marks.get(n + 1).copied().unwrap_or(source.len());
            let block = &source[at..end];
            let signature = block.lines().find(|l| l.contains("fn ")).unwrap_or("");
            let name = signature
                .split("fn ")
                .nth(1)
                .and_then(|rest| rest.split(['(', '<']).next())
                .unwrap_or("")
                .trim()
                .to_string();
            out.push((signature.contains("async fn"), name, block));
        }
        out
    }

    #[test]
    fn ui_thread_is_not_a_sleeping_place() {
        let handler = tray_menu_handler();
        for call in WAITING_FLEET_CALLS {
            assert!(
                !handler.contains(call),
                "the tray's menu handler calls `{call}` on the event thread — a fleet action waits \
                 for minutes, so the tray and the window freeze for that long; run it through \
                 run_fleet_action_off_the_event_thread"
            );
        }
        let commands = commands();
        assert!(commands.len() > 10, "the control: the command scan found the commands");
        for (is_async, name, body) in &commands {
            if *is_async {
                continue;
            }
            for call in &WAITING_FLEET_CALLS[..3] {
                assert!(
                    !body.contains(call),
                    "the command `{name}` is synchronous and calls `{call}` — a synchronous command \
                     runs on the main thread, so the window freezes while the fleet waits; make it async"
                );
            }
        }
    }

    /// 28h Stage 21 (h)3. "Deploy to agents" was greyed for good in the installed 4.4.17: the page's busy flag is
    /// cleared when `invoke` settles, and a deploy that panicked, or sat behind another command on the one main
    /// thread, never settled it. The two deploy commands therefore run on a blocking worker, whose panic is a
    /// `JoinError` turned into the `Err` the page shows.
    #[test]
    fn the_deploy_commands_run_off_the_main_thread_and_report_a_panic() {
        let commands = commands();
        for wanted in ["deploy_to_agents", "deploy_seats"] {
            let (is_async, _, body) = commands
                .iter()
                .find(|(_, name, _)| name == wanted)
                .unwrap_or_else(|| panic!("the command scan found {wanted}"));
            assert!(*is_async, "{wanted} must be async: a synchronous command runs on the main thread");
            assert!(
                body.contains("spawn_blocking") || body.contains("on_blocking_thread("),
                "{wanted} must run its work on a blocking worker (`on_blocking_thread` is the one that spawns it)"
            );
            assert!(
                body.contains("stopped unexpectedly"),
                "{wanted} must turn a panic in the worker into an error the page can show"
            );
        }
    }

    /// The control that the scan can see a violation: the region it reads is the real handler
    /// and the commands it reads include the two fleet commands, so a green run is not an
    /// empty search.
    #[test]
    fn the_scan_reads_the_real_handler_and_the_real_commands() {
        let handler = tray_menu_handler();
        assert!(handler.contains("tray_start_all_services"));
        assert!(handler.contains("tray_reload_all_services"));
        let names: Vec<String> = commands().into_iter().map(|(_, name, _)| name).collect();
        assert!(names.iter().any(|n| n == "start_all_runtimes"), "{names:?}");
        assert!(names.iter().any(|n| n == "reload_all_runtimes"), "{names:?}");
    }

    /// 28l S4: the studio's command count is held (57, then 58 with 28l, 62 with 28l's four wizard calls, 64 with main's start_workspaces
    /// and fleet_start_running) while the commands' bodies move into the manager object. A
    /// command that loses its attribute is no longer registered; a name dropped from the handler list is not callable. The
    /// attributes are counted in the two files that hold commands (not in this file, so the test does not read itself),
    /// the handler list in the real builder, whose text is the first of the file.
    #[test]
    fn the_studio_registers_64_commands() {
        let attributes = |source: &str| source.lines().filter(|line| line.trim() == "#[tauri::command]").count();
        let declared = attributes(include_str!("commands.rs")) + attributes(include_str!("startup_problem.rs")) + attributes(include_str!("door_calls.rs")) + attributes(include_str!("wizard_commands.rs"));
        assert_eq!(declared, 64, "the commands that carry the attribute");

        let source = include_str!("lib.rs");
        let builder = &source[source.find("tauri::Builder::default()").expect("the real builder")..];
        let list_start = builder.find("tauri::generate_handler![").expect("the handler list") + "tauri::generate_handler![".len();
        let list = &builder[list_start..list_start + builder[list_start..].find(']').expect("the list is closed")];
        let registered = list.split(',').filter(|name| !name.trim().is_empty()).count();
        assert_eq!(registered, 64, "the names in the handler list");
    }
}

/// Stage 21 (d): the studio started by an extension shows no window.
#[cfg(test)]
mod background_launch_tests {
    use super::*;

    #[test]
    fn a_first_launch_with_the_argument_is_a_background_launch_and_one_without_is_not() {
        assert!(is_background_launch(["jawata-studio", "--background"]));
        assert!(is_background_launch(["/home/h/.local/bin/jawata-studio", "--other", "--background"]));
        assert!(!is_background_launch(["jawata-studio"]));
        assert!(!is_background_launch(Vec::<String>::new()));
    }

    #[test]
    fn a_second_launch_is_judged_by_its_own_arguments() {
        // what the single-instance callback receives for the second process
        let plain_second_launch = vec!["jawata-studio".to_string()];
        let extension_second_launch = vec!["jawata-studio".to_string(), "--background".to_string()];
        assert!(!is_background_launch(&plain_second_launch), "a plain second launch raises the window");
        assert!(is_background_launch(&extension_second_launch), "an extension's second launch does not");
    }

    #[test]
    fn a_background_launch_restores_the_services_even_when_the_person_never_asked_for_autostart() {
        // audit finding 2: the extensions start the studio with `--background` so that the engine service answers; with the
        // default settings (autostart off) nothing started the services and the extension waited its whole time for nothing
        assert!(restore_services_at_launch(false, true), "an extension's start must bring the services up");
        assert!(restore_services_at_launch(true, false), "the person's own setting still does");
        assert!(!restore_services_at_launch(false, false), "a plain launch with autostart off starts nothing");
        // the real setup block only: from its first occurrence to this test module, so the test's own text cannot satisfy the check
        let source = include_str!("lib.rs");
        let from = source.find(".setup(move |app| {").unwrap();
        let to = source.find("mod background_launch_tests").unwrap();
        let setup = &source[from..to];
        assert!(
            setup.contains("restore_services_at_launch(")
                && setup.contains("is_background_launch(std::env::args()) && editor_launch::editor_folders(std::env::args()).is_empty(),"),
            "the setup reads the launch's own arguments when it decides to restore the services, and a launch that carries the editor's folders restores only what they pick"
        );
    }

    /// Stage 21 (j): both launches reach `handle_editor_launch`, and neither raises the window by itself. 7d-arch-9: the second
    /// launch reaches it through `deliver_launch`, which the plugin callback runs through `early.deliver`. The regions are the real
    /// code (from `deliver_launch` to this test module), so this test cannot read its own text.
    #[test]
    fn both_launches_reach_the_one_editor_function_and_neither_raises_the_window_for_it() {
        let source = include_str!("lib.rs");
        let real = &source[source.find("fn deliver_launch<").unwrap()..source.find("mod background_launch_tests").unwrap()];
        assert_eq!(real.matches("editor_launch::handle_editor_launch(").count(), 2, "one call for each launch kind");
        let deliver = &real[..real.find("pub fn run() {").unwrap()];
        assert!(deliver.contains("editor_launch::handle_editor_launch(app, &argv)"), "the second launch hands its own argv over");
        assert!(
            deliver.find("handle_editor_launch(").unwrap() < deliver.find("is_background_launch(&argv)").unwrap(),
            "and does so before the background return, which is what a background launch takes"
        );
        let callback = real.split("tauri_plugin_single_instance::init(").nth(1).unwrap().split(".plugin(tauri_plugin_autostart").next().unwrap();
        assert!(callback.contains("deliver_launch(app, argv)"), "the plugin callback hands the launch to deliver_launch");
        let setup = real.split(".setup(move |app| {").nth(1).unwrap();
        assert!(
            setup.contains("editor_launch::handle_editor_launch(app.handle(), &std::env::args().collect::<Vec<_>>())"),
            "the first launch hands over the process's own arguments"
        );
        // the function raises a window only through the question (held in editor_launch's own tests); here, that the two
        // launch paths add no show_main_window of their own beside the ones that were there
        assert_eq!(deliver.matches("show_main_window(").count(), 1, "deliver_launch's only raise is the plain second launch");
        assert!(!callback.contains("show_main_window("), "the plugin callback raises nothing itself");
    }

    #[test]
    fn only_the_exact_argument_counts_and_the_program_name_never_does() {
        assert!(!is_background_launch(["jawata-studio", "--background=1"]));
        assert!(!is_background_launch(["jawata-studio", "--backgrounds"]));
        assert!(!is_background_launch(["jawata-studio", "background"]));
        assert!(!is_background_launch(["--background"]), "argument zero is the program, not a flag");
    }

    /// The window parts cannot be run without a display. What can be held is the wiring: the window starts hidden,
    /// the first launch shows it unless it is a background launch, and the single-instance callback returns before
    /// it raises the window for a background launch.
    #[test]
    fn the_window_is_configured_hidden_and_shown_only_by_a_launch_that_is_not_a_background_one() {
        let config: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let window = &config["app"]["windows"][0];
        assert_eq!(window["label"], "main");
        assert_eq!(window["visible"], false, "created hidden, so a background launch never flashes a window");
        let source = include_str!("lib.rs");
        let setup = source.split(".setup(move |app| {").nth(1).unwrap();
        assert!(
            setup.find("!is_background_launch(std::env::args())").unwrap() < setup.find("show_main_window(app.handle())").unwrap(),
            "setup shows the window only for a launch that is not a background one"
        );
        let deliver = source.split("fn deliver_launch<").nth(1).unwrap();
        let deliver = deliver.split("pub fn run() {").next().unwrap();
        assert!(
            deliver.find("is_background_launch(&argv)").unwrap() < deliver.find("show_main_window(app)").unwrap(),
            "a second launch with the argument returns before it raises the window"
        );
        assert!(
            deliver.contains("try_state::<AppState>()"),
            "a studio that shows a problem has no state: its second launch only raises the window"
        );
    }
}

/// 28h S15 (D27, the deploy trigger): the engine switch is noticed by the ready listener, but nothing
/// deploys until the canary round asks. The round is RUN, against a mock app and a sandboxed service with
/// a newer engine waiting, and what it did is read back from the disk.
// Not built on Windows: tauri's `test` feature links a Windows API that needs the application manifest, which a unit-test
// program does not carry, so the program stops at start with 0xc0000139 (STATUS_ENTRYPOINT_NOT_FOUND) before any test runs
// and takes every other test of the crate with it (release job 42489119961, windows-2022 and windows-11-arm). The
// behaviour proven here has no platform part and runs on Linux and macOS.
#[cfg(all(test, not(windows)))]
mod canary_duty_tests {
    use super::*;
    use crate::manager_service::engine_switch_fixture::EngineSwitch;

    const NEW_ENGINE: &str = "/engines/4.4.9/jawata.jar";

    fn app_over(fixture: &mut EngineSwitch) -> tauri::App<tauri::test::MockRuntime> {
        let app = tauri::test::mock_app();
        app.manage(AppState { manager_service: fixture.take_service() });
        app
    }

    #[test]
    fn the_canary_round_deploys_the_seats_of_a_changed_engine() {
        let mut fixture = EngineSwitch::new("canary-switch");
        fixture.mark_pending(NEW_ENGINE);
        assert!(!fixture.skill_written(), "control: nothing is written before the round");
        let app = app_over(&mut fixture);

        run_canary_round(app.handle());

        assert!(fixture.skill_written(), "the round must deploy the seats of the engine that came up");
        assert_eq!(fixture.deployed_against().as_deref(), Some(NEW_ENGINE), "and record the engine");
    }

    #[test]
    fn a_canary_round_with_no_engine_change_deploys_nothing() {
        let mut fixture = EngineSwitch::new("canary-quiet");
        let app = app_over(&mut fixture);

        run_canary_round(app.handle());

        assert!(!fixture.skill_written(), "no engine is pending, so the round writes no seat");
        assert_eq!(fixture.deployed_against(), None);
    }
}

/// 7d-arch-4a: the claim of the state folder comes before any construction, and a second start builds and writes nothing.
#[cfg(test)]
mod second_start_tests {
    use super::*;
    use crate::testdir::TestDir;
    use std::path::{Path, PathBuf};

    /// Every file under `dir`, with its bytes and modification time, in path order.
    fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>, Option<std::time::SystemTime>)> {
        let mut found = Vec::new();
        let mut pending = vec![dir.to_path_buf()];
        while let Some(folder) = pending.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
                    found.push((path.clone(), std::fs::read(&path).unwrap(), modified));
                }
            }
        }
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    }

    #[test]
    fn a_second_start_over_one_state_folder_constructs_nothing_and_writes_nothing() {
        let dir = TestDir::new("second-start");
        let root: PathBuf = dir.to_path_buf();
        let first = match begin_start(Some(root.as_path()), || {}, || ConfigStore::in_directory(&root)) {
            Begin::Ready(started) => started,
            _ => panic!("the first start answers Ready"),
        };
        std::fs::write(root.join("routes.json"), "sentinel").unwrap();
        let before = snapshot(&root);
        let mut opened = false;
        let second = begin_start(Some(root.as_path()), || {}, || {
            opened = true;
            ConfigStore::in_directory(&root)
        });
        assert!(matches!(second, Begin::Second), "a second start over a running studio answers Second");
        assert!(!opened, "a second start opens no store");
        assert_eq!(std::fs::read_to_string(root.join("routes.json")).unwrap(), "sentinel", "routes.json is not rewritten");
        assert_eq!(snapshot(&root), before, "no other state file is written, changed or added");
        drop(first);
    }

    #[test]
    fn a_claim_over_a_folder_that_cannot_be_made_does_not_block_the_start() {
        let dir = TestDir::new("start-unavailable");
        let root: PathBuf = dir.to_path_buf();
        let blocker = root.join("a-file");
        std::fs::write(&blocker, "not a folder").unwrap();
        let state = blocker.join("state");
        let answer = begin_start(Some(state.as_path()), || {}, || ConfigStore::in_directory(&root));
        assert!(matches!(answer, Begin::Ready(_)), "a claim that cannot be made does not stop the start");
    }

    /// 7d-arch-4a, re-aimed by 7d-arch-9: a second start has handed its arguments over through the plugin callback; where the claim
    /// is still held by another studio, the setup ends this start, after the claim and before anything is built or managed.
    #[test]
    fn a_second_start_ends_in_the_setup_after_the_claim() {
        let source = include_str!("lib.rs");
        let run = &source[source.find("pub fn run() {").unwrap()..];
        let run = &run[..run.find("/// Ask the canary thread for a round NOW").unwrap()];
        assert!(!run.contains("second_start::"), "no second_start module any more: the plugin hands the launch over");
        let claim = run.find("begin_start(").unwrap();
        let second = run.find("Begin::Second =>").expect("the setup answers a second start");
        let exit = run[second..].find("app.handle().exit(0)").expect("a second start ends") + second;
        let managed = run.find("app.manage(AppState").unwrap();
        assert!(claim < second && second < exit && exit < managed, "the second start ends after the claim, before AppState is managed");
    }

    #[test]
    fn the_claim_comes_before_every_construction_in_run() {
        let source = include_str!("lib.rs");
        let begin = &source[source.find("pub fn begin_start(").unwrap()..source.find("pub fn run() {").unwrap()];
        let claim = begin.find("instance_lock::claim(").expect("begin_start claims the state folder");
        let callback = begin.find("before_construct()").expect("begin_start runs the callback before construction");
        let build = begin.find("construct_services(").expect("begin_start builds the services");
        assert!(claim < callback && callback < build, "the claim comes first, then the PATH callback, then the construction");
        let run = &source[source.find("pub fn run() {").unwrap()..source.find("/// Ask the canary thread for a round NOW").unwrap()];
        let setup = run.find(".setup(move |app| {").expect("run() constructs in the app's setup");
        let started = run.find("begin_start(").expect("run() starts through begin_start");
        assert!(started > setup, "the claim and the construction are in the setup, after the plugin took the name");
        assert!(
            run[setup..started].find("app.manage(").is_none() && run[setup..started].find("ConfigStore::new").is_none(),
            "the claim is the first thing the setup does: nothing is managed or opened before it"
        );
        assert!(run.find("construct_services(").is_none(), "run() builds nothing itself; begin_start does, after the claim");
    }
}

/// 28h z21: the studio takes the person's login-shell PATH before it starts anything, so the engines, the brains they start and a hire's shell
/// find the build tools the person's terminal finds.
#[cfg(test)]
mod login_path_wiring_tests {
    #[test]
    fn run_adopts_the_login_path_before_it_builds_the_manager_that_starts_the_engines() {
        let source = include_str!("lib.rs");
        // 7d-arch-4a re-aim: run() hands the PATH adoption to begin_start as its callback; begin_start calls it after the claim and before
        // it builds the manager (construct_services). The assertion is the same: the PATH is taken before anything is started from it.
        let begin = &source[source.find("pub fn begin_start(").unwrap()..source.find("pub fn run() {").unwrap()];
        let adopt = begin.find("before_construct()").expect("begin_start takes the login PATH before it builds");
        let manager = begin.find("construct_services(").expect("begin_start builds the manager");
        assert!(adopt < manager, "the PATH is taken before anything is started from it");
        // 7d-arch-9: and run() hands that adoption to begin_start in its setup, which is where the manager is built
        let run = &source[source.find("pub fn run() {").unwrap()..source.find("/// Ask the canary thread for a round NOW").unwrap()];
        let setup = run.find(".setup(move |app| {").expect("run() constructs in the app's setup");
        assert!(
            run[setup..].contains("begin_start(state_dir.as_deref(), login_env::adopt_login_path, ConfigStore::new)"),
            "the setup's claim takes the login PATH before it builds the manager"
        );
    }
}

/// 7d-arch-9: the single-instance name is registered before anything is constructed, so a second start that arrives while the first
/// studio still constructs hands its launch arguments over, and they are held until the first studio is ready for them.
#[cfg(test)]
mod early_start_tests {
    /// The text of `run()`, from its head to the doc comment of the function after it, so no test module's own text is in it.
    fn run_text() -> &'static str {
        let source = include_str!("lib.rs");
        let from = source.find("pub fn run() {").expect("run() is in lib.rs");
        let end = from + source[from..].find("/// Ask the canary thread for a round NOW").expect("run() is followed by the canary wake");
        &source[from..end]
    }

    #[test]
    fn the_single_instance_name_is_registered_before_the_claim_and_every_construction() {
        let run = run_text();
        let plugin = run.find("tauri_plugin_single_instance::init(");
        let claim = run.find("begin_start(");
        assert!(plugin.is_some(), "run() registers the single-instance plugin");
        assert!(claim.is_some(), "run() starts through begin_start");
        assert!(plugin < claim, "the plugin is registered before begin_start claims and constructs");
    }

    #[test]
    fn the_plugin_callback_goes_through_the_early_launches() {
        let run = run_text();
        let from = run.find("tauri_plugin_single_instance::init(").expect("run() registers the single-instance plugin");
        let init = &run[from..];
        let init = &init[..init.find(".plugin(tauri_plugin_autostart").expect("the autostart plugin follows")];
        assert!(init.contains("early.deliver("), "the callback hands the launch to early.deliver, which holds it until the studio is ready");
        assert!(!init.contains("handle_editor_launch("), "the callback does not decide a launch itself");
    }

    #[test]
    fn the_setup_opens_the_early_launches_after_the_state_is_managed() {
        let run = run_text();
        let managed = run.find("app.manage(AppState");
        assert!(managed.is_some(), "the setup manages AppState");
        // the last call: the setup's end (a studio that shows a problem opens its own, earlier, with no state to wait for)
        let open = run.rfind("early.open(");
        assert!(open.is_some(), "the setup opens the early launches");
        assert!(managed < open, "the held launches are delivered only after AppState is managed");
    }

    /// 7d-arch-9 measurement, kept as the guard of the premise: a plugin's own set-up (where the single-instance plugin takes its name)
    /// runs before the app's `.setup` closure (where the studio constructs) on tauri's mock runtime.
    // Not built on Windows: see the note on `canary_duty_tests` above.
    #[cfg(not(windows))]
    #[test]
    fn a_plugin_is_set_up_before_the_apps_own_setup() {
        let order: std::sync::Arc<std::sync::Mutex<Vec<&'static str>>> = Default::default();
        let plugin_order = order.clone();
        let probe = tauri::plugin::Builder::<tauri::test::MockRuntime>::new("order-probe")
            .setup(move |_app, _api| {
                plugin_order.lock().unwrap().push("plugin");
                Ok(())
            })
            .build();
        let app_order = order.clone();
        let mut app = tauri::test::mock_builder()
            .plugin(probe)
            .setup(move |_app| {
                app_order.lock().unwrap().push("setup");
                Ok(())
            })
            .build(tauri::test::mock_context(tauri::test::noop_assets()))
            .expect("the mock app builds");
        app.run_iteration(|_handle, _event| {});
        let recorded = order.lock().unwrap().clone();
        assert_eq!(recorded, vec!["plugin", "setup"], "the plugin's set-up runs before the app's own set-up");
    }
}
