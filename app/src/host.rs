//! The process: its modes (`main`), windows and their messages, timers, hooks, and when each
//! dock and pop-up is drawn.

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use crate::{apps, gfx, glass, install, jumplist, keys, layout, liquid, media, pad, perf, platform, setup, startmenu, startwatch, status, store, taskbar, tasks, tray, ui, uia, view, winkey};
use crate::messages::*;
use crate::draw::Rect;
use crate::ui::{App, Bar, Launcher, LSpot, Popup, PopupKind, Spot, size};
use liquid_look::style::Style;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, HBRUSH, MONITOR_DEFAULTTONEAREST, MonitorFromWindow, SetWindowRgn};
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const MAIN_CLASS: PCWSTR = w!("Glassbar");
const VERSION: &str = env!("CARGO_PKG_VERSION");

const WM_MOUSELEAVE: u32 = 0x02A3;
/// The left button in a mouse message's wparam.
const MK_LEFT: usize = 0x0001;

const T_REFRESH: usize = 1;
const T_STATUS: usize = 2;
const T_HOVER: usize = 3;
const T_LEAVE: usize = 4;
const T_AUTOHIDE: usize = 5;
const T_TRIM: usize = 6;
const T_RAISE: usize = 7;
const T_ANIM: usize = 8;
const T_PANEL: usize = 9;
/// A slide has run for `SLIDE_LIMIT_MS`: it ends where it was going (`finish_slide`).
const T_SLIDE: usize = 10;
/// Once: draws again what could not be drawn.
const T_REDRAW: usize = 11;
const T_EDGE: usize = 12;
const T_START: usize = 13;
/// Once: the processor draws; is the graphics hardware back?
const T_HARDWARE: usize = 14;
/// Once: tries again to open live glass that failed.
const T_BEHIND: usize = 15;
/// Once: tries again to take the taskband.
const T_BAND: usize = 16;
/// Hides the pop-up once its closing motion is over.
const T_POPUP_GONE: usize = 17;
/// Under the wooden frame the bar needs no live glass: closes it once no panel does.
const T_CAPTURE: usize = 18;

/// Tries after the first to take the taskband.
const BAND_RETRIES: u32 = 6;
/// Timed tries after a failure to open live glass. Some causes stay (an HDR screen, one on
/// another adapter); after these, only a dock that is drawn anyway tries again.
const BEHIND_RETRIES: u32 = 6;

static QA: OnceLock<bool> = OnceLock::new();
static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
static START: OnceLock<std::time::Instant> = OnceLock::new();
static MAIN: AtomicIsize = AtomicIsize::new(0);
/// For the end of the session: writes the settings, whatever the app is doing.
static SAVER: OnceLock<std::sync::Arc<store::Saver>> = OnceLock::new();
/// The dock and panel wallpaper asked of the `wallpaper` thread. Locked only to hand things over,
/// never while reading, and nothing waits for the thread: quitting leaves it behind.
static READS: Mutex<Reads<Read, liquid::Backdrop, (ScreenKey, Strip)>> = Mutex::new(Reads::new());
/// The `frames` thread of the docks' slide.
static FRAMES: SlideRun = SlideRun::new();

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    static DRAW_PENDING: Cell<bool> = const { Cell::new(false) };
    /// The pop-up's glass picture was made while waiting for live glass (`make_popup_glass`).
    static GLASS_WAITING: Cell<bool> = const { Cell::new(false) };
    /// The docks, screens, wallpaper or look changed: panel wallpaper may be wanted (`read_ahead`).
    static READ_AHEAD: Cell<bool> = const { Cell::new(false) };
    /// The edge the docks were last made at.
    static DOCK_EDGE: Cell<Option<layout::Edge>> = const { Cell::new(None) };
    /// Something could not be drawn (`draw_failed` sees to it).
    static DRAW_FAILED: Cell<bool> = const { Cell::new(false) };
    /// When the graphics were last made again (ms).
    static RECOVERED_AT: Cell<f64> = const { Cell::new(-1e9) };
    /// Tries in a row to get the graphics hardware back.
    static HARDWARE_TRIES: Cell<u32> = const { Cell::new(0) };
    /// Tries in a row to take the taskband again.
    static BAND_TRIES: Cell<u32> = const { Cell::new(0) };
    /// Windows would not leave our windows out of captures: no live glass until the screens change.
    static CAPTURE_LOST: Cell<bool> = const { Cell::new(false) };
    static SCANNING: Cell<bool> = const { Cell::new(false) };
    static SCANNED_AT: Cell<f64> = const { Cell::new(-1e9) };
    static SHELLHOOK: Cell<u32> = const { Cell::new(0) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static FIRST_FRAME: Cell<bool> = const { Cell::new(false) };
    /// Since when the pointer has rested at the screen's edge by a hidden dock (ms; < 0: not).
    static EDGE_SINCE: Cell<f64> = const { Cell::new(-1.0) };
    /// How often the edge is looked at now (ms).
    static EDGE_EVERY: Cell<u32> = const { Cell::new(0) };
    /// A dock is up: `T_STATUS` runs, for the clock.
    static STATUS_ON: Cell<bool> = const { Cell::new(false) };
    /// The hook on Explorer showing its taskbar (`watch_taskbar`).
    static SHOW_HOOK: Cell<isize> = const { Cell::new(0) };
    /// When the message being handled came to the app (ms; kept only when `perf::on`).
    static MSG_AT: Cell<f64> = const { Cell::new(0.0) };
    /// A panel asked for and not yet handed to Windows: since when, and whether as another page.
    static OPENING: Cell<Option<(f64, bool)>> = const { Cell::new(None) };
    /// The kinds of panel opened since start: the next of each is "again".
    static OPENED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    static SLIDE_FRAMES: RefCell<perf::Frames> = RefCell::default();
    static DRAG_FRAMES: RefCell<perf::Frames> = RefCell::default();
    /// Steps taken to put the launcher in Start's place (`T_START`).
    static START_STEP: Cell<u32> = const { Cell::new(0) };
    static START_WATCH: RefCell<Option<startwatch::Watch>> = const { RefCell::new(None) };
    /// Our messages that came while the app was busy, posted again when it is free.
    static HELD: std::cell::RefCell<Vec<(isize, u32, usize, isize)>> = const { std::cell::RefCell::new(Vec::new()) };
}

pub fn qa() -> bool {
    QA.get().copied().unwrap_or(false)
}

/// Milliseconds since Glassbar started.
pub fn now() -> f64 {
    START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// A diagnostic log, only with `--log` (`%TEMP%\glassbar.log`) or in a QA run.
pub fn log(line: &str) {
    if let Ok(mut g) = LOG.lock()
        && let Some(f) = g.as_mut()
    {
        let _ = writeln!(f, "{:>9.0} {line}", now());
    }
}

// ---------- Timing lines (`perf`) ----------

/// Runs `f`, and logs how long it took from `perf::PART_MS` on.
pub fn part<R>(name: &str, f: impl FnOnce() -> R) -> R {
    if !perf::on() {
        return f();
    }
    let t = now();
    let r = f();
    let ms = now() - t;
    if ms >= perf::PART_MS {
        log(&format!("perf part {name} {ms:.1}"));
    }
    r
}

/// A click or hotkey is being handled: a panel it opens is timed from the start of its message.
pub fn perf_opening() {
    if perf::on() {
        OPENING.set(Some((MSG_AT.get(), false)));
    }
}

/// That panel is another page of the open one.
pub fn perf_paging() {
    OPENING.set(OPENING.get().map(|(at, _)| (at, true)));
}

/// The panel's frame and window are with Windows.
pub fn perf_opened(app: &App) {
    let Some((at, page)) = OPENING.get() else { return };
    let Some(kind) = app.popup.kind.as_ref().and_then(PopupKind::perf_name) else { return };
    OPENING.set(None);
    let first = OPENED.with_borrow_mut(|seen| {
        let new = !seen.contains(&kind);
        if new {
            seen.push(kind);
        }
        new
    });
    let how = if page { "page" } else if first { "first" } else { "again" };
    log(&format!("perf open {kind} {:.1} {how}", now() - at));
}

/// The pop-up's window was just hidden.
pub fn perf_closed(kind: &PopupKind) {
    if perf::on()
        && let Some(name) = kind.perf_name()
    {
        log(&format!("perf close {name} {:.1}", now() - MSG_AT.get()));
    }
}

#[derive(Clone, Copy)]
pub enum Motion {
    Slide,
    Drag,
}

impl Motion {
    fn frames(self) -> (&'static std::thread::LocalKey<RefCell<perf::Frames>>, &'static str) {
        match self {
            Motion::Slide => (&SLIDE_FRAMES, "slide"),
            Motion::Drag => (&DRAG_FRAMES, "drag"),
        }
    }
}

/// A frame of a motion that we make.
pub fn perf_frame(m: Motion) {
    if perf::on() {
        m.frames().0.with_borrow_mut(|f| f.frame(now()));
    }
}

pub fn perf_motion_end(m: Motion) {
    if perf::on() {
        let (frames, name) = m.frames();
        if let Some(line) = frames.with_borrow_mut(perf::Frames::finish) {
            log(&format!("perf motion {name} {line}"));
        }
    }
}

pub fn post(hwnd: isize, msg: u32, w: usize) {
    if hwnd != 0 {
        // SAFETY: posting to a window; a closed one just drops it.
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(w), LPARAM(0));
        }
    }
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn set_timer(hwnd: HWND, id: usize, ms: u32) {
    // SAFETY: a timer on our own window.
    unsafe {
        SetTimer(Some(hwnd), id, ms, None);
    }
}

/// Reads the windows again 30 ms after the last event, so what it reports has settled, but no
/// later than `logic::refresh_since` allows.
fn refresh_soon(main: HWND) {
    let Some(since) = crate::logic::refresh_since(REFRESH_SINCE.get(), now()) else { return };
    // SAFETY: a timer on our own window.
    if unsafe { SetTimer(Some(main), T_REFRESH, 30, None) } != 0 {
        REFRESH_SINCE.set(Some(since));
    }
}

fn kill_timer(hwnd: HWND, id: usize) {
    // SAFETY: a timer on our own window.
    unsafe {
        let _ = KillTimer(Some(hwnd), id);
    }
}

/// Forgets a resting pointer's tooltip that has not come up yet.
pub fn stop_hover_timer(main: HWND) {
    kill_timer(main, T_HOVER);
}

/// Auto-hide: checks soon whether the docks can go away (a panel or menu closed).
pub fn autohide_soon(main: HWND) {
    set_timer(main, T_AUTOHIDE, 250);
}

/// Auto-hide: a dock moves. The `frames` thread posts `WM_FRAME` once a frame until
/// `stop_slide`; `T_SLIDE` ends a slide that takes too long. False when there is no thread:
/// the caller puts the dock at its end.
pub fn start_slide(main: HWND) -> bool {
    if let Some(n) = FRAMES.start() {
        let main = main.0 as isize;
        if let Err(e) = std::thread::Builder::new().name("frames".into()).spawn(move || frames(main, n)) {
            log(&format!("frames thread: {e}"));
            FRAMES.stop();
            return false;
        }
    }
    set_timer(main, T_SLIDE, SLIDE_LIMIT_MS);
    true
}

/// The docks are still (or gone): the `frames` thread ends, nobody waits for it.
pub fn stop_slide(main: HWND) {
    FRAMES.stop();
    kill_timer(main, T_SLIDE);
    perf_motion_end(Motion::Slide);
}

/// The `frames` thread number `n`: waits for the compositor's next frame, then asks the UI thread
/// for a step unless it still has the last one.
fn frames(main: isize, n: u64) {
    let mut pace = Pace::default();
    loop {
        let t = now();
        // SAFETY: waits for the compositor; no arguments.
        let ok = unsafe { DwmFlush() }.is_ok();
        if let Some(ms) = pace.after(ok, now() - t) {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
        let Some(post_one) = FRAMES.due(n) else { break };
        // SAFETY: posting to a window; a closed one just refuses.
        if post_one && unsafe { PostMessageW(Some(HWND(main as *mut _)), WM_FRAME, WPARAM(0), LPARAM(0)) }.is_err() {
            FRAMES.none_waiting();
        }
    }
}

/// While a panel is open: watches for a click anywhere else, which closes it.
pub fn start_panel_timer(main: HWND) {
    set_timer(main, T_PANEL, 40);
}

/// False when there is no timer: the caller hides the pop-up itself.
pub fn start_popup_gone_timer(main: HWND, ms: u32) -> bool {
    // SAFETY: a timer on our own window.
    unsafe { SetTimer(Some(main), T_POPUP_GONE, ms, None) != 0 }
}

pub fn stop_popup_gone_timer(main: HWND) {
    kill_timer(main, T_POPUP_GONE);
}

pub fn start_leave_timer(main: HWND) {
    set_timer(main, T_LEAVE, 120);
}

pub fn trim_soon(main: HWND) {
    set_timer(main, T_TRIM, 4000);
    capture_soon(main);
}

/// Some seconds after a panel closed: live glass the wooden frame does not need is closed.
pub fn capture_soon(main: HWND) {
    set_timer(main, T_CAPTURE, 4000);
}

/// Reads the Start menu again (in the `--scan` child) when the last read is over ten
/// minutes old.
pub fn refresh_scan(app: &App) {
    if SCANNING.get() || now() - SCANNED_AT.get() < 600_000.0 || (app.qa && std::env::args().any(|a| a == "--no-scan")) {
        return;
    }
    SCANNING.set(true);
    let cache = app.cache.clone();
    let main = app.main.0 as isize;
    let _ = std::thread::Builder::new().name("scan".into()).spawn(move || {
        use std::os::windows::process::CommandExt;
        let exe = std::env::current_exe().unwrap_or_default();
        let _ = std::process::Command::new(exe).arg("--scan").arg(&cache).creation_flags(0x0800_0000).status();
        post(main, WM_SCANNED, 0);
    });
}

/// Tells the user about a problem with the settings, on a thread of its own: the dock goes on. One
/// box at a time; of those that come meanwhile the last is shown after it.
fn show_problem(text: String) {
    static NEXT: Mutex<(bool, Option<String>)> = Mutex::new((false, None));
    log(&format!("settings: {text}"));
    if qa() {
        return;
    }
    let Ok(mut n) = NEXT.lock() else { return };
    n.1 = Some(text);
    if !std::mem::replace(&mut n.0, true) {
        std::thread::spawn(|| {
            loop {
                let next = NEXT.lock().ok().and_then(|mut n| {
                    n.0 = n.1.is_some();
                    n.1.take()
                });
                let Some(text) = next else { break };
                message_box("Glassbar settings", &text, false);
            }
        });
    }
}

/// The pins in the settings, each once.
fn saved_pins(app: &App) -> Vec<apps::Pin> {
    let saved = app.store.list("pins").iter().filter_map(apps::Pin::from_json).collect();
    apps::tidy_pins(saved, |p| std::path::Path::new(p).exists())
}

/// `config.toml` was edited: takes what is new in it.
fn config_changed(app: &mut App) {
    let screens = |app: &App| (app.store.config().autohide, app.store.config().monitors, app.store.config().edge);
    let before = screens(app);
    let measures = view::metrics(app);
    match app.store.reload() {
        store::Reload::Same => return,
        store::Reload::Bad(why) => return show_problem(why),
        store::Reload::Changed => log("settings changed"),
    }
    app.pins = saved_pins(app);
    app.look_for_pins();
    // Read again too: with `windows_on`, a window's screen matters from now on.
    app.windows_changed();
    winkey::set_own_launcher(app.store.config().own_launcher);
    winkey::set_panels(app.store.config().glass_panels);
    // `windows_on` alone makes no new docks.
    watch_moves(app);
    status::set_clock_format(&app.store.config().clock_format);
    clock_tick(app);
    app.tray_changed();
    load_theme(app);
    restyle(app);
    // New measures need new docks: `restyle` says nothing of `size` or `docked`.
    if screens(app) != before || view::metrics(app) != measures {
        post(app.main.0 as isize, WM_SCREENS, 0);
    }
    app.check_covered();
    app.dirty_bars();
    app.launcher.dirty = true;
    app.popup.dirty = true;
}

/// Win+A (the control center) or Win+N (the calendar): as a click on the first dock's button, so
/// the same key again closes the panel.
fn open_panels(app: &mut App, calendar: bool) {
    if !app.store.flag("glassPanels") || app.bars.is_empty() {
        return;
    }
    if app.launcher.open {
        app.close_launcher();
    }
    perf_opening();
    // An auto-hide dock may never have been drawn: the panel is placed by its button.
    view::layout_bar(app, 0);
    let spot = if calendar { Spot::Clock } else { Spot::Control };
    app.click(0, spot, tray::Press::Left, false, false, false);
    if app.popup.kind.as_ref().is_some_and(PopupKind::sticky) {
        // The dock comes with its panel, and with auto-hide goes away after it.
        let bar = app.popup.bar;
        app.bars[bar].out |= app.hides();
        app.place_bar(bar);
    }
}

/// Asks once whether to use the panels, on a thread of its own: the docks go on meanwhile. No
/// answer (the app quits first) asks again next time.
fn ask_for_panels(main: isize) {
    std::thread::spawn(move || {
        let yes = message_box("Glassbar", "Glassbar can now open its own network, sound, quick settings and calendar panels in place of Windows'. Use them? You can change this with glass_panels in config.toml.", true);
        post(main, WM_PANELS_ANSWER, usize::from(yes));
    });
}

fn request_draw(app: &App) {
    if app.gfx.away {
        // Nobody sees it; what is dirty is drawn when the session is back.
        return;
    }
    let dirty = app.bars.iter().any(|b| b.dirty) || (app.launcher.open && app.launcher.dirty) || (app.popup.kind.is_some() && app.popup.dirty);
    if dirty && !DRAW_PENDING.get() {
        DRAW_PENDING.set(true);
        post(app.main.0 as isize, WM_DRAW, 0);
    }
}

// ---------- Drawing ----------

/// Notes what could not be drawn, for `draw_failed`.
fn drawn<T>(r: Result<T>) -> Option<T> {
    r.inspect_err(|e| {
        log(&format!("draw: {e}"));
        DRAW_FAILED.set(true);
    })
    .ok()
}

/// After a drawing that failed: new graphics when the device is gone, else another try in a
/// second. (Not at once: every message ends with a draw of what is dirty.)
fn draw_failed(app: &mut App) {
    if DRAW_FAILED.take() {
        if app.gfx.lost() {
            recover(app);
        } else {
            set_timer(app.main, T_REDRAW, 1000);
        }
    }
}

fn dirty_all(app: &mut App) {
    app.dirty_bars();
    app.launcher.dirty = true;
    app.popup.dirty = true;
}

/// Makes the graphics again after the device was lost, or on hardware that is back. While that
/// fails (the driver is still starting) it is tried again each second.
fn recover(app: &mut App) {
    if now() - RECOVERED_AT.get() < 900.0 {
        return set_timer(app.main, T_REDRAW, 1000);
    }
    RECOVERED_AT.set(now());
    // A pop-up would lose its picture.
    app.hide_popup_now();
    // A window takes only one composition target: the old ones go first.
    for b in &mut app.bars {
        b.surface = None;
        b.behind = None;
        b.behind_tried = -1e9;
        b.behind_failures = 0;
    }
    app.launcher.surface = None;
    app.popup.surface = None;
    show_in_captures(app);
    if let Err(e) = app.gfx.rebuild() {
        log(&format!("graphics not ready: {e}"));
        return set_timer(app.main, T_REDRAW, 1000);
    }
    log(&format!("graphics made again{}", if app.gfx.software() { " (software)" } else { "" }));
    // A lost device fails every picture: none of that says an icon file is bad. (`rebuild`
    // dropped the pictures that failed.)
    app.bad_icons.clear();
    app.icon_files.retain(|_, s| *s != ui::IconState::Failed);
    post(app.main.0 as isize, WM_REFRESH, 0);
    app.badges.sync(&mut app.gfx);
    app.tray_changed();
    restyle(app);
    watch_hardware(app);
    dirty_all(app);
}

/// While the processor draws: asks now and then whether the graphics hardware is back.
fn watch_hardware(app: &App) {
    if app.gfx.software() {
        set_timer(app.main, T_HARDWARE, liquid_look::watch::hardware(HARDWARE_TRIES.get()).as_millis() as u32);
    } else {
        kill_timer(app.main, T_HARDWARE);
        HARDWARE_TRIES.set(0);
    }
}

/// Starts badges and progress (nothing to do when they are on), trying again a few times while
/// the taskband cannot be taken. Never in a QA run.
fn start_badges(app: &mut App) {
    if app.qa {
        return;
    }
    if app.badges.start(app.main.0 as isize) {
        return kill_timer(app.main, T_BAND);
    }
    let n = BAND_TRIES.get();
    if n < BAND_RETRIES {
        BAND_TRIES.set(n + 1);
        set_timer(app.main, T_BAND, liquid_look::watch::again(n).as_millis() as u32);
    }
}

/// Takes the settings' theme; the last good one stays when it cannot be read.
fn load_theme(app: &mut App) {
    if let Some(why) = app.store.load_theme(&mut app.themes) {
        show_problem(why);
    }
}

/// Works the look out again, from the settings and what the system asks for. What was made for
/// the old one goes when it changed.
fn restyle(app: &mut App) {
    use liquid_look::mode::{GlassMode, ModeConfig};
    let c = app.store.config();
    let mut mode = ModeConfig { mode: c.glass_mode, on_battery: c.glass_on_battery };
    let mut sys = glass::system();
    if app.qa {
        // Pictures of the dock stay the same from run to run, unless live glass is asked for.
        mode.mode = if std::env::args().any(|a| a == "--live-glass") { GlassMode::Live } else { GlassMode::Wallpaper };
        sys.dark = true;
    }
    sys.env.no_gpu = app.gfx.software();
    sys.env.capture_lost = CAPTURE_LOST.get();
    if !liquid::restyle(app.themes.current().clone(), mode, c.glass_max_fps, sys) {
        return;
    }
    log(&format!("glass: {:?}", liquid::style().mode));
    // A fading pop-up shows the old look.
    app.finish_close();
    for b in &mut app.bars {
        b.behind = None;
        b.behind_tried = -1e9;
        b.behind_failures = 0;
        b.backdrop_old = true;
        b.popup_backdrop = None;
        // The picture is composed again at once, from the old strip, with the new tint: the new
        // look's ink goes on it.
        b.glass_at = (0, 0, 0, 0);
        b.maps_for = None;
    }
    reads().clear();
    READ_AHEAD.set(true);
    for key in ["bend:launcher", "light:launcher", "bend:popup", "light:popup", view::POPUP_GLASS] {
        app.gfx.drop_raw(key);
    }
    show_in_captures(app);
    app.gfx.release_glass();
    view::glass(app.launcher.hwnd, false);
    glass::plain(app.popup.hwnd);
    dirty_all(app);
}

static GARDEN_CAPTURED: AtomicBool = AtomicBool::new(false);

/// Leaves every window with live glass out of screen captures, or lets them in again.
fn glass_windows(app: &App, hide: bool) -> bool {
    let mut all: Vec<HWND> = app.bars.iter().map(|b| b.hwnd).collect();
    all.extend([app.launcher.hwnd, app.popup.hwnd]);
    let done = glass::hide_from_capture(&all, hide);
    // Apart from the rest: a refusal for a garden must not cost the live glass.
    let gardens: Vec<HWND> = app.bars.iter().filter_map(|b| b.garden.window).collect();
    if !glass::hide_from_capture(&gardens, hide) && !GARDEN_CAPTURED.swap(true, Ordering::Relaxed) {
        log("the garden can't be left out of captures");
    }
    done
}

/// Lets our windows into screen captures again once no dock has live glass. For whoever
/// drops a `Bar::behind`.
pub fn show_in_captures(app: &App) {
    if app.bars.iter().all(|b| b.behind.is_none()) {
        glass_windows(app, false);
    }
}

/// The session was locked or left (nothing is watched or drawn then), or is back.
fn session_changed(app: &mut App, event: usize) {
    if let Some(away) = liquid_look::watch::session_away(event) {
        app.gfx.away = away;
        for b in &mut app.bars {
            b.behind = None;
            b.behind_tried = -1e9;
            b.behind_failures = 0;
        }
        show_in_captures(app);
        if away {
            app.hide_popup_now();
            app.finish_slide();
            app.gfx.release_glass();
        } else {
            CAPTURE_LOST.set(false);
            dirty_all(app);
            if !app.qa {
                hide_taskbar_later(app.main.0 as isize);
            }
        }
    }
    // A remote session has another glass.
    restyle(app);
}

fn draw_all(app: &mut App) {
    poll_behind(app);
    app.animating = false;
    for i in 0..app.bars.len() {
        if !app.bars[i].dirty {
            continue;
        }
        app.bars[i].dirty = false;
        let (w, h) = view::layout_bar(app, i);
        if (w, h) != (app.bars[i].w, app.bars[i].h) {
            let at = view::bar_frame(app, &app.bars[i].screen).bar;
            let b = &mut app.bars[i];
            b.w = w;
            b.h = h;
            let a = b.screen.area;
            b.x = at.x as i32;
            b.y = if app.qa { a.top + (a.bottom - a.top) * 3 / 5 } else { at.y as i32 };
            limit_clicks(app, i);
            app.place_bar(i);
            app.bars[i].dirty = false;
        }
        crate::garden::sync(app, i);
        let (w, h) = (app.bars[i].w as u32, (app.bars[i].h + app.bars[i].room) as u32);
        if view::metrics(app).frame {
            drop_bar_glass(app, i);
        } else {
            app.gfx.drop_raws(&format!("frame:{i}:"));
            make_liquid(app, i);
        }
        if app.bars[i].surface.is_none() {
            app.bars[i].surface = drawn(app.gfx.surface(app.bars[i].hwnd, w, h));
        }
        let Some(mut s) = app.bars[i].surface.take() else { continue };
        if drawn(app.gfx.begin(&mut s, w, h)).is_some() {
            view::draw_bar(app, i);
            drawn(app.gfx.end(&mut s));
        }
        app.bars[i].surface = Some(s);
        app.frames += 1;
        if !FIRST_FRAME.get() {
            FIRST_FRAME.set(true);
            log(&format!("first frame {:.0} ms", now()));
        }
    }
    read_ahead(app);
    if app.launcher.open && app.launcher.dirty {
        draw_launcher_now(app);
    }
    if app.popup.kind.is_some() && app.popup.dirty {
        draw_popup_now(app);
        // A page that kept its size: its window is there already.
        perf_opened(app);
    }
    // Not for hidden docks: one that comes up is drawn again, which starts this again.
    if app.animating && app.bars.iter().any(|b| b.shown > 0.0) {
        set_timer(app.main, T_ANIM, 33);
    }
}

/// Cuts dock `i`'s window down to where it takes clicks (`Frame::input_area`), so the room for its
/// shadow leaves the windows under it alone. A window region, as `HTTRANSPARENT` does not pass
/// a click on to another program's window. It clips what is drawn above it too.
fn limit_clicks(app: &App, i: usize) {
    let b = &app.bars[i];
    let a = view::bar_frame(app, &b.screen).input_area(b.room as f32);
    // SAFETY: a region for our own window, which owns it once set; deleted if it is not taken.
    unsafe {
        let region = CreateRectRgn(a.x as i32, a.y as i32, a.right() as i32, a.bottom() as i32);
        if SetWindowRgn(b.hwnd, Some(region), false) == 0 {
            let _ = DeleteObject(region.into());
            log(&format!("dock {i} click region failed"));
        }
    }
}

/// Draws the launcher now. Called before it is shown too, so it never shows the picture it
/// had when it last closed (an old search) for a frame.
pub fn draw_launcher_now(app: &mut App) {
    if !app.launcher.open {
        return;
    }
    app.launcher.dirty = false;
    let l = &app.launcher;
    glass_behind(app, l.x + l.w / 2, l.y + l.h / 2);
    let (w, h) = (app.launcher.w as u32, app.launcher.h as u32);
    if app.launcher.surface.is_none() {
        app.launcher.surface = drawn(app.gfx.surface(app.launcher.hwnd, w, h));
    }
    if let Some(mut s) = app.launcher.surface.take() {
        if drawn(app.gfx.begin(&mut s, w, h)).is_some() {
            view::draw_launcher(app);
            drawn(app.gfx.end(&mut s));
        }
        app.launcher.surface = Some(s);
    }
}

/// Draws the pop-up now. Called before it is shown, moved or resized too: shown first, it
/// would flash the last panel's picture (or that picture stretched) until the next draw.
pub fn draw_popup_now(app: &mut App) {
    if app.popup.kind.is_none() {
        return;
    }
    app.popup.dirty = false;
    let p = &app.popup;
    glass_behind(app, p.x + p.w / 2, p.y + p.h / 2);
    make_popup_glass(app);
    let (w, h) = (app.popup.win.2 as u32, app.popup.win.3 as u32);
    if app.popup.surface.is_none() {
        app.popup.surface = drawn(app.gfx.surface(app.popup.hwnd, w, h));
    }
    if let Some(mut s) = app.popup.surface.take() {
        if drawn(app.gfx.begin(&mut s, w, h)).is_some() {
            view::draw_popup(app);
            drawn(app.gfx.end(&mut s));
            if app.popup.slide.is_some() {
                perf_frame(Motion::Drag);
            }
        }
        app.popup.surface = Some(s);
    }
}

/// Debugging the look (`GLASSBAR_GLASS_SHOT=1`): the dock can be captured, and its live glass
/// keeps the first picture (else it would show itself).
fn glass_shot() -> bool {
    std::env::var_os("GLASSBAR_GLASS_SHOT").is_some()
}

/// The strip of screen a dock's live glass is made from: the dock and a little around it (the
/// edges bend what lies just beyond them, the blur reaches a little further), and the dock's
/// window. Opened again when the dock changes size.
fn behind_band(app: &App, i: usize) -> RECT {
    let b = &app.bars[i];
    let a = b.screen.area;
    let reach = (48.0 * b.screen.scale) as i32;
    let top = b.y - view::edge(app).inset(b.room as f32) as i32;
    let mut r = RECT { left: b.x - reach, top: top - reach, right: b.x + b.w + reach, bottom: top + b.h + b.room + reach };
    // The launcher and pop-ups over this dock's screen are glass too: the band reaches them.
    let on_screen = |x: i32, y: i32| x >= a.left && x < a.right && y >= a.top && y < a.bottom;
    let mut add = |x: i32, y: i32, w: i32, h: i32| {
        if w > 0 && h > 0 && on_screen(x + w / 2, y + h / 2) {
            r = RECT { left: r.left.min(x - reach), top: r.top.min(y - reach), right: r.right.max(x + w + reach), bottom: r.bottom.max(y + h + reach) };
        }
    };
    if app.launcher.open {
        let l = &app.launcher;
        add(l.x, l.y, l.w, l.h);
    }
    if app.popup.kind.is_some() {
        let p = &app.popup;
        add(p.x, p.y, p.w, p.h);
    }
    RECT { left: r.left.max(a.left), top: r.top.max(a.top), right: r.right.min(a.right), bottom: r.bottom.min(a.bottom).max(b.y + 1) }
}

/// How long after a try (ms) live glass may be tried again, with this many failures in a row.
fn behind_wait(failures: u32) -> f64 {
    failures.checked_sub(1).map_or(0.0, |n| liquid_look::watch::again(n).as_secs_f64() * 1000.0)
}

/// Sets `T_BEHIND` for the dock that may try its live glass again soonest: nothing else draws a
/// dock that is standing still. (A timer may fire a little early, so it is set a little late.)
fn retry_behind_later(app: &App) {
    let t = now();
    let left = app
        .bars
        .iter()
        .filter(|b| b.behind.is_none() && (1..=BEHIND_RETRIES).contains(&b.behind_failures) && b.shown > 0.0 && b.h != 0)
        .map(|b| (b.behind_tried + behind_wait(b.behind_failures) - t).max(0.0))
        .min_by(f64::total_cmp);
    if let Some(left) = left {
        set_timer(app.main, T_BEHIND, left as u32 + 20);
    }
}

/// Opens dock `i`'s live picture of what is behind it, if it has none (after a failure, later
/// each time: `behind_wait`; at once when the dock was hidden, or the screens or the session changed).
fn open_behind(app: &mut App, i: usize) {
    let b = &app.bars[i];
    // (Over a full-screen window the dock is up only for the launcher or a panel.)
    if liquid::style().mode != liquid_look::mode::GlassMode::Live || app.gfx.away || b.h == 0 || b.shown <= 0.0 {
        return;
    }
    let band = behind_band(app, i);
    let b = &mut app.bars[i];
    if let Some(x) = b.behind.as_mut()
        && x.band != band
    {
        let gfx = &app.gfx;
        let moved = part("reband", || {
            let moved = gfx.behind_reband(x, band);
            if moved {
                gfx.behind_seed(x);
            }
            moved
        });
        if !moved {
            b.behind = None;
            b.behind_tried = -1e9;
        }
    }
    if b.behind.is_some() {
        return;
    }
    if now() - b.behind_tried < behind_wait(b.behind_failures) {
        return retry_behind_later(app);
    }
    b.behind_tried = now();
    let area = b.screen.area;
    if !glass_windows(app, true) {
        log("live glass would show itself: using the wallpaper");
        CAPTURE_LOST.set(true);
        return restyle(app);
    }
    app.bars[i].behind = app.gfx.behind_open(area, band);
    if app.bars[i].behind.is_some() {
        log("live glass on");
        app.popup.dirty |= app.popup.kind.is_some();
        let b = &mut app.bars[i];
        if let Some(x) = b.behind.as_mut() {
            let _ = app.gfx.behind_poll(x);
            if !x.has_frame {
                app.gfx.behind_seed(x);
            }
        }
    } else {
        log("live glass unavailable: using the wallpaper");
        show_in_captures(app);
        // A pop-up waiting for it takes the wallpaper.
        app.popup.dirty |= app.popup.kind.is_some();
        let b = &mut app.bars[i];
        b.behind_failures = b.behind_failures.saturating_add(1);
        retry_behind_later(app);
    }
}

/// Makes sure the live picture behind the dock on the screen at (`x`, `y`) reaches the
/// launcher or pop-up there (their glass is made from it).
fn glass_behind(app: &mut App, x: i32, y: i32) {
    let on = app.bars.iter().position(|b| {
        let a = b.screen.area;
        x >= a.left && x < a.right && y >= a.top && y < a.bottom
    });
    if let Some(i) = on {
        open_behind(app, i);
        // (And again when the panel closes, so that it fires no sooner than that after.)
        if app.bars[i].behind.is_some() && view::metrics(app).frame {
            capture_soon(app.main);
        }
    }
}

/// The wooden frame is the bar's whole picture: its glass goes, the pictures and the maps.
/// The wallpaper band stays where panels would show it: without it two of them at opposite ends
/// evict each other's (`layout::UNION_MAX`).
fn drop_bar_glass(app: &mut App, i: usize) {
    for key in ["liquid", "bend", "light"] {
        app.gfx.drop_raw(&format!("{key}:{i}"));
    }
    app.bars[i].maps_for = None;
    use liquid_look::mode::GlassMode;
    let mode = liquid::style().mode;
    // Under live glass, only once that has failed.
    if mode == GlassMode::Wallpaper || (mode == GlassMode::Live && app.bars[i].behind_failures > 0) {
        read_band(app, i);
    }
}

/// Takes the new pictures of what is behind the docks that are up. On WM_BEHIND, and before
/// drawing: a watcher waits until its picture was taken.
fn poll_behind(app: &mut App) {
    let mut lost = false;
    // The wooden frame shows nothing of what is behind it: only panels are drawn again.
    let framed = view::metrics(app).frame;
    for i in 0..app.bars.len() {
        let b = &mut app.bars[i];
        if b.shown <= 0.0 {
            continue;
        }
        let Some(x) = b.behind.as_mut() else { continue };
        if x.has_frame && x.fresh && glass_shot() {
            // The picture is kept: the dock and panels may now be captured (to check the look).
            // SAFETY: a display setting on our own windows.
            unsafe {
                // (Only those up now: one opened later waits for its own fresh picture.)
                let _ = SetWindowDisplayAffinity(b.hwnd, WDA_NONE);
                if app.launcher.open {
                    let _ = SetWindowDisplayAffinity(app.launcher.hwnd, WDA_NONE);
                }
                if app.popup.kind.is_some() {
                    let _ = SetWindowDisplayAffinity(app.popup.hwnd, WDA_NONE);
                }
            }
            continue;
        }
        match app.gfx.behind_poll(x) {
            Ok(true) => {
                if !std::mem::replace(&mut b.glass_seen, true) {
                    log("live glass first picture");
                }
                b.dirty |= !framed;
                // The launcher and pop-ups show the same picture.
                app.launcher.dirty |= app.launcher.open;
                app.popup.dirty |= app.popup.kind.is_some();
            }
            Ok(false) => {}
            Err(e) => {
                log(&format!("live glass lost: {e}"));
                b.behind = None;
                let lasted = std::time::Duration::from_secs_f64((now() - b.behind_tried).max(0.0) / 1000.0);
                b.behind_failures = liquid_look::watch::lost_again(b.behind_failures, lasted);
                b.behind_tried = now();
                // The draw this asks for sets the timer for the next try (`open_behind`).
                b.dirty = true;
                // (Under the wooden frame only a panel's drawing tries to open it again.)
                app.launcher.dirty |= app.launcher.open;
                app.popup.dirty |= app.popup.kind.is_some();
                lost = true;
            }
        }
    }
    if lost {
        show_in_captures(app);
        if app.bars.iter().all(|b| b.behind.is_none()) {
            app.gfx.release_glass();
        }
    }
}

/// Makes dock `i`'s glass: the light and bend maps for the live glass, or, without it, the
/// glass picture from the wallpaper.
fn make_liquid(app: &mut App, i: usize) {
    open_behind(app, i);
    if app.bars[i].behind.as_ref().is_some_and(|x| x.has_frame) {
        let shape = view::dock_shape(app, i);
        let b = &mut app.bars[i];
        // The strip is not kept beside the live picture.
        b.backdrop = None;
        if b.maps_for != Some(shape) || !app.gfx.has_raw(&format!("light:{i}")) {
            b.maps_for = Some(shape);
            let s = b.screen.scale;
            let (w, h) = (b.w.max(1) as usize, (b.h + b.room).max(1) as usize);
            let (bend, light) = liquid::glass_maps(w, h, &shape, s, liquid::bend_scale(s));
            app.gfx.put_raw(&format!("light:{i}"), w as u32, h as u32, &light);
            app.gfx.put_raw(&format!("bend:{i}"), w as u32, h as u32, &bend);
        }
        return;
    }
    make_wallpaper_glass(app, i);
}

/// Makes dock `i`'s glass picture from the wallpaper again when the dock moved or changed size
/// (or a strip arrived). The tint alone while there is no strip that holds the dock.
fn make_wallpaper_glass(app: &mut App, i: usize) {
    let shape = view::dock_shape(app, i);
    let inset = view::edge(app).inset(app.bars[i].room as f32) as i32;
    read_band(app, i);
    let b = &mut app.bars[i];
    let at = (b.x, b.y, b.w, b.h);
    let key = format!("liquid:{i}");
    if b.glass_at == at && app.gfx.has_raw(&key) {
        return;
    }
    let s = b.screen.scale;
    // The whole window: the shadow falls into the room beside the dock.
    let (w, h) = (b.w.max(0) as u32, (b.h + b.room).max(0) as u32);
    let unread = liquid::Backdrop::unread(b.x, b.y - inset, w as usize, h as usize);
    let need = dock_need(b);
    let bd = b.backdrop.as_ref().filter(|d| layout::spans(need, d.y, d.y + d.h as i32)).unwrap_or(&unread);
    let px = part("compose", || liquid::picture(bd, b.x, b.y - inset, w as usize, h as usize, &shape, s));
    b.glass_at = at;
    app.gfx.put_raw(&key, w, h, &px);
}

fn dock_need(b: &Bar) -> (i32, i32) {
    layout::dock_need(b.y, b.h, b.screen.area.top, b.screen.area.bottom, b.screen.scale)
}

/// Has the `wallpaper` thread read the band along dock `i`, which its glass and the pop-ups by it
/// are made of, when there is none, it is of an older wallpaper or look, or the dock moved out of
/// it. What is there stays until the answer (`wallpaper_arrived`).
fn read_band(app: &mut App, i: usize) {
    use liquid_look::mode::GlassMode;
    let edge = view::edge(app);
    // A dock that moved above the band (QA places it mid-screen) needs a band from higher up.
    // (Clamped to the screen, which is as far as a band can reach.)
    let need = dock_need(&app.bars[i]);
    let b = &app.bars[i];
    if !b.backdrop_old && b.backdrop.as_ref().is_some_and(|d| layout::spans(need, d.y, d.y + d.h as i32)) {
        return;
    }
    let mode = liquid::style().mode;
    // Live glass not opened yet, but coming: the tint, and nothing read. Once it is open with no
    // picture (a rotated screen, a still desktop) the wallpaper serves until one comes.
    if mode == GlassMode::Live && b.behind.is_none() && layout::waits_for_glass(false, b.behind_failures, b.shown > 0.0 || app.bar_wanted(i)) {
        return;
    }
    // The band a little past the dock (the edges bend what lies just beyond them), and on its
    // inner side as far as the pop-ups along it reach (menus, previews, labels): they read
    // nothing more.
    let s = b.screen.scale;
    let inner = (layout::DOCK_REACH * s).ceil() as i32;
    let outer = (40.0 * s) as i32;
    let (above, below) = match edge {
        layout::Edge::Bottom => (inner, outer),
        layout::Edge::Top => (outer, inner),
    };
    let a = b.screen.area;
    let band = RECT { left: a.left, top: b.y - above, right: a.right, bottom: b.y + b.h + below };
    let screen = b.screen;
    // Solid glass shows none of it: nothing is read, so there is nothing to wait for.
    let now = if mode == GlassMode::Solid {
        liquid::backdrop(&screen, band, &liquid::style())
    } else {
        let asked = reads().asked((screen_key(&screen), Strip::Dock)).is_some_and(|r| layout::spans(need, r.band.top, r.band.bottom));
        if asked || ask_wallpaper(screen, Strip::Dock, view::area(&band)) {
            return;
        }
        unread_band(&screen, need)
    };
    take_band(&mut app.bars[i], now);
}

/// The strip's place with no picture in it: the tint alone, and nothing is asked again until the
/// wallpaper, the look or the dock's place changes.
fn unread_band(screen: &glass::Screen, need: (i32, i32)) -> liquid::Backdrop {
    let a = screen.area;
    liquid::Backdrop::unread(a.left, need.0, (a.right - a.left).max(1) as usize, (need.1 - need.0).max(1) as usize)
}

/// Gives a dock its new strip; its picture is made from it at the next draw.
fn take_band(b: &mut Bar, band: liquid::Backdrop) {
    b.backdrop = Some(band);
    b.backdrop_old = false;
    b.glass_at = (0, 0, 0, 0);
}

/// The pop-up's glass picture for when there is no live one: from the wallpaper, or opaque (tint
/// alone while the wallpaper is being read). Made again only when its shape or place changes, or
/// the picture was dropped (a new look or wallpaper, a read that arrived, new graphics): moving the
/// pointer over a row composes nothing.
fn make_popup_glass(app: &mut App) {
    use liquid_look::mode::GlassMode;
    let (win, s) = (app.popup.win, app.popup.scale);
    if view::live_band(app, win).is_some() {
        return app.gfx.drop_raw(view::POPUP_GLASS);
    }
    let Some(shape) = view::popup_shape(app) else { return };
    let (x, y, w, h) = win;
    let (w, h) = (w.max(1), h.max(1));
    let mode = liquid::style().mode;
    let i = view::bar_at(app, x + w / 2, y + h / 2);
    // Live glass with no picture yet: tint only until it comes, and no wallpaper read for it.
    let waiting = mode == GlassMode::Live && i.is_some_and(|i| layout::waits_for_glass(app.bars[i].behind.is_some(), app.bars[i].behind_failures, app.bars[i].shown > 0.0 || app.bar_wanted(i)));
    // (`waiting` is part of the key, kept beside `glass_for`: hovering composes nothing.)
    let key = (shape, win, s);
    if app.popup.glass_for == Some(key) && GLASS_WAITING.get() == waiting && app.gfx.has_raw(view::POPUP_GLASS) {
        return;
    }
    let unread = liquid::Backdrop::unread(x, y, w as usize, h as usize);
    let backdrop = match i {
        Some(i) if !waiting && mode != GlassMode::Solid => popup_wallpaper(&app.bars[i], Rect::new(x as f32, y as f32, w as f32, h as f32), s),
        _ => None,
    };
    let px = part("compose", || liquid::picture(backdrop.unwrap_or(&unread), x, y, w as usize, h as usize, &shape, s));
    app.gfx.put_raw(view::POPUP_GLASS, w as u32, h as u32, &px);
    app.popup.glass_for = Some(key);
    GLASS_WAITING.set(waiting);
}

/// The wallpaper behind a pop-up's window: the dock's own band where that reaches, else the
/// screen's pop-up part. None while neither holds it: the `wallpaper` thread is asked for it.
fn popup_wallpaper(b: &Bar, win: Rect, s: f32) -> Option<&liquid::Backdrop> {
    let screen = view::area(&b.screen.area);
    let need = layout::popup_need(win, screen, s);
    let rect = |d: &liquid::Backdrop| Rect::new(d.x as f32, d.y as f32, d.w as f32, d.h as f32);
    let held = [&b.backdrop, &b.popup_backdrop].into_iter().flatten().find(|d| layout::holds(rect(d), need));
    // A dock strip on its way that will hold it: its arrival draws the pop-up again.
    let coming = || reads().asked((screen_key(&b.screen), Strip::Dock)).is_some_and(|r| layout::holds(view::area(&r.band), need));
    if held.is_none() && !coming() {
        // What is already on its way counts as old: it is not asked for twice.
        let old = reads().asked((screen_key(&b.screen), Strip::Panel)).map(|r| view::area(&r.band)).or_else(|| b.popup_backdrop.as_ref().map(rect));
        if let Some(r) = layout::popup_region(old, need, layout::popup_read(win, screen, s), s) {
            ask_wallpaper(b.screen, Strip::Panel, r);
        }
    }
    held
}

// ---------- The panel wallpaper, read on a thread of its own ----------

/// What the `wallpaper` thread reads for one screen.
#[derive(Clone)]
struct Read {
    screen: glass::Screen,
    band: RECT,
    style: Style,
}

fn reads() -> MutexGuard<'static, Reads<Read, liquid::Backdrop, (ScreenKey, Strip)>> {
    READS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn screen_key(s: &glass::Screen) -> ScreenKey {
    let a = s.area;
    (s.handle, [a.left, a.top, a.right, a.bottom], s.scale.to_bits())
}

/// Has `r` of `screen` read for the look in force, starting the thread if none runs. False when
/// there is no thread to read it.
fn ask_wallpaper(screen: glass::Screen, strip: Strip, r: Rect) -> bool {
    let band = RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 };
    let job = Read { screen, band, style: (*liquid::style()).clone() };
    if !reads().ask((screen_key(&screen), strip), job) {
        return true;
    }
    let main = MAIN.load(Ordering::SeqCst);
    if let Err(e) = std::thread::Builder::new().name("wallpaper".into()).spawn(move || read_wallpapers(main)) {
        log(&format!("no wallpaper thread: {e}"));
        let mut reads = reads();
        reads.clear();
        reads.idle();
        return false;
    }
    true
}

/// The `wallpaper` thread: reads what is asked, and ends when nothing is left.
// ponytail: a shell that never answers keeps this thread, and panels keep the tint alone; a time
// limit if that is ever seen.
fn read_wallpapers(main: isize) {
    // SAFETY: COM for this thread, given back below; what `backdrop` makes of it is gone by then.
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    loop {
        let Some((key, n, job)) = reads().take() else { break };
        let t = now();
        // (Release builds abort on a panic; the guard then sees to the taskbar.)
        let read = com.is_ok().then(|| std::panic::catch_unwind(|| liquid::backdrop(&job.screen, job.band, &job.style)).ok()).flatten();
        if perf::on() {
            let which = if key.1 == Strip::Dock { "dock" } else { "panel" };
            log(&format!("{which} wallpaper read in {:.0} ms on {}", now() - t, std::thread::current().name().unwrap_or("?")));
        }
        if !reads().answer(key, n, read) {
            continue;
        }
        // SAFETY: posts a number to our main window; no pointer goes with it.
        if unsafe { PostMessageW(Some(HWND(main as *mut _)), WM_WALLPAPER, WPARAM(0), LPARAM(0)) }.is_err() {
            reads().give_up(key, n);
        }
    }
    if com.is_ok() {
        // SAFETY: pairs the CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
}

/// `WM_WALLPAPER`: gives each answer to the dock of its screen, if it is still there, and draws
/// the glass again. A failed read leaves the tint: a panel's is asked again when next needed, the
/// dock's only after the wallpaper, look or its place changed. A strip the dock has since left is
/// dropped, and the next draw asks anew.
fn wallpaper_arrived(app: &mut App) {
    let answers = reads().collect();
    for ((key, strip), read) in answers {
        let Some(b) = app.bars.iter_mut().find(|b| screen_key(&b.screen) == key) else { continue };
        if strip == Strip::Dock {
            let need = dock_need(b);
            b.dirty = true;
            let read = read.unwrap_or_else(|| {
                log("dock wallpaper not read");
                unread_band(&b.screen, need)
            });
            // (The pop-up is drawn again all the same: it may have waited for this strip.)
            // A dock just made has no height until its first draw, where `read_band` checks it.
            if b.h == 0 || layout::spans(need, read.y, read.y + read.h as i32) {
                take_band(b, read);
            }
        } else if let Some(read) = read {
            b.popup_backdrop = Some(read);
        } else {
            log("panel wallpaper not read");
            // Not drawn now, which would only ask again at once: the next draw does.
            app.popup.glass_for = None;
            continue;
        }
        app.gfx.drop_raw(view::POPUP_GLASS);
        app.popup.dirty = true;
    }
}

/// Where the control center, calendar, network and sound panels of dock `i` would open (their
/// windows, as `ui/popup.rs` places them).
fn panel_windows(app: &mut App, i: usize) -> Vec<Rect> {
    let edge = view::edge(app);
    let panels = [(PopupKind::Control, Spot::Control), (PopupKind::Calendar { month: 0 }, Spot::Clock), (PopupKind::Network, Spot::Net), (PopupKind::Sound, Spot::Volume)];
    let mut windows = Vec::new();
    for (kind, spot) in panels {
        if !app.bars[i].hits.iter().any(|h| h.0 == spot) {
            continue;
        }
        let s = app.bars[i].screen.scale;
        let (w, h) = view::popup_size(app, &kind, s);
        let (w, h) = (w.ceil() as i32, h.ceil() as i32);
        let (cx, top) = app.spot_screen(i, spot);
        let b = &app.bars[i];
        let screen = view::area(&b.screen.area);
        let dock = Rect::new(b.x as f32, b.y as f32, b.w as f32, b.h as f32);
        let (x, y) = edge.panel_at(dock, cx, Some(top), (w, h), (10.0 * s) as i32, screen);
        windows.push(layout::popup_window(Rect::new(x as f32, y as f32, w as f32, h as f32), (size::ROOM * s).round(), screen, Some((edge, dock))));
    }
    windows
}

/// Once the docks are drawn: has the wallpaper for their panels read, so that the first panel
/// finds it. Not for live or solid glass, which do not show it, nor for a screen that has some.
fn read_ahead(app: &mut App) {
    if app.bars.is_empty() || app.bars.iter().any(|b| b.w == 0) || !READ_AHEAD.replace(false) {
        return;
    }
    let wallpaper = liquid::style().mode == liquid_look::mode::GlassMode::Wallpaper;
    for i in 0..app.bars.len() {
        let screen = app.bars[i].screen;
        let asked = reads().asked((screen_key(&screen), Strip::Panel)).is_some();
        if !reads_ahead(wallpaper, app.bars[i].popup_backdrop.is_some(), asked) {
            continue;
        }
        let r = layout::panels_region(&panel_windows(app, i), view::area(&screen.area), screen.scale);
        if r.w > 0.0 && r.h > 0.0 {
            ask_wallpaper(screen, Strip::Panel, r);
        }
    }
}

// ---------- Windows ----------

struct Classes {
    main: PCWSTR,
    bar: PCWSTR,
    launcher: PCWSTR,
    popup: PCWSTR,
    edge: PCWSTR,
    garden: PCWSTR,
    tray: PCWSTR,
}

/// The class of the layered windows the mouse passes through.
pub fn garden_class(qa: bool) -> PCWSTR {
    classes(qa).garden
}

fn classes(qa: bool) -> Classes {
    if qa {
        Classes { main: w!("GlassbarQA"), bar: w!("GlassbarBarQA"), launcher: w!("GlassbarLauncherQA"), popup: w!("GlassbarPopupQA"), edge: w!("GlassbarEdgeQA"), garden: w!("GlassbarGardenQA"), tray: w!("GlassbarQATray") }
    } else {
        Classes { main: MAIN_CLASS, bar: w!("GlassbarBar"), launcher: w!("GlassbarLauncher"), popup: w!("GlassbarPopup"), edge: w!("GlassbarEdge"), garden: w!("GlassbarGarden"), tray: w!("Shell_TrayWnd") }
    }
}

fn register(class: PCWSTR, proc_: WNDPROC, dbl: bool) {
    // SAFETY: registers a window class with a static name and our procedure.
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: if dbl { CS_DBLCLKS } else { WNDCLASS_STYLES(0) },
            lpfnWndProc: proc_,
            hInstance: inst.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH::default(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassExW(&wc);
    }
}

fn create(class: PCWSTR, ex: WINDOW_EX_STYLE, title: PCWSTR) -> HWND {
    // SAFETY: creates a top-level window of a class registered above.
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        CreateWindowExW(ex, class, title, WS_POPUP, 0, 0, 1, 1, None, None, Some(inst.into()), None).unwrap_or_default()
    }
}

fn glass_ex(activate: bool) -> WINDOW_EX_STYLE {
    WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP | if activate { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE }
}

/// The docks: one per screen (or the main one only), with their app bar space and, for
/// auto-hide, the strip along the screen's edge that brings them out.
fn make_bars(app: &mut App) {
    part("make_bars", || remake_bars(app));
}

fn remake_bars(app: &mut App) {
    // The dock with the keyboard goes: it can't tell while the app is busy here.
    if app.keys_from != 0 {
        app.keys_gone();
    }
    // A press, a drag and a pop-up name a dock and a button of the docks that go. A page of the
    // control center stays: its own switches remake the docks.
    app.press = None;
    app.drag = None;
    app.shelf_cancel();
    if !app.popup.kind.as_ref().is_some_and(PopupKind::page) {
        app.hide_popup_now();
    }
    // Their wallpaper goes on to the new docks of the same screens (an auto-hide toggle reads
    // nothing), unless the docks change edges: the panels are then elsewhere.
    let edge_now = view::edge(app);
    let same_edge = DOCK_EDGE.replace(Some(edge_now)) == Some(edge_now);
    let mut kept = Vec::new();
    stop_slide(app.main);
    for b in app.bars.drain(..) {
        if same_edge {
            kept.push((screen_key(&b.screen), (b.backdrop, b.backdrop_old, b.popup_backdrop)));
        }
        if b.appbar {
            appbar(b.hwnd, None);
        }
        // SAFETY: destroys our own windows.
        unsafe {
            if let Some(g) = b.garden.window {
                let _ = DestroyWindow(g);
            }
            let _ = DestroyWindow(b.hwnd);
            if let Some(e) = b.edge {
                let _ = DestroyWindow(e);
            }
        }
    }
    let c = classes(app.qa);
    let auto = app.store.flag("autoHide") && !app.qa;
    let mut screens = glass::screens();
    if app.qa || !app.store.flag("allDisplays") {
        screens.truncate(1);
    }
    for screen in screens {
        let hwnd = create(c.bar, glass_ex(false), w!("Glassbar"));
        // The dock draws its own glass (`liquid`): no system blur, no DWM corners or border.
        glass::plain(hwnd);
        let room = (size::ROOM * screen.scale) as i32;
        // The strip that brings a hidden dock out; shown only while the dock is down.
        let strip = view::bar_frame(app, &screen).edge_window(false);
        let edge = {
            let e = create(c.edge, WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, w!(""));
            // SAFETY: our own layered window: almost transparent, but still under the pointer.
            unsafe {
                let _ = SetLayeredWindowAttributes(e, COLORREF(0), 1, LWA_ALPHA);
                let _ = SetWindowPos(e, Some(HWND_TOPMOST), strip.x as i32, strip.y as i32, strip.w as i32, strip.h as i32, SWP_NOACTIVATE);
            }
            Some(e)
        };
        let garden = crate::garden::create(c.garden, hwnd);
        let appbar_on = !app.qa && !auto;
        let (backdrop, backdrop_old, popup_backdrop) = handed_on(&mut kept, screen_key(&screen)).unwrap_or_default();
        app.bars.push(Bar { hwnd, surface: None, screen, x: 0, y: 0, w: 0, h: 0, hits: Vec::new(), appbar: appbar_on, covered: false, out: false, edge, garden, dirty: true, backdrop, backdrop_old, glass_at: (0, 0, 0, 0), popup_backdrop, shown: if auto { 0.0 } else { 1.0 }, slide_y: 0, slid_at: 0.0, behind: None, behind_tried: -1e9, behind_failures: 0, maps_for: None, glass_seen: false, room, items: 0..0, fits: 0 });
        if appbar_on {
            reserve(app, app.bars.len() - 1);
        }
    }
    // The page's screen may have lost its dock.
    app.popup.bar = app.popup.bar.min(app.bars.len().saturating_sub(1));
    app.popup.dirty = true;
    // Each new dock's buttons, from the windows as they are now: they may be on other screens.
    app.read_windows();
    READ_AHEAD.set(true);
    // The old docks' live glass went with them, and the pop-up's picture of it may be of another.
    app.gfx.drop_raw(view::POPUP_GLASS);
    show_in_captures(app);
    watch_moves(app);
    app.check_covered();
    watch_edge(app.main, app.hides());
}

/// Dock `i`'s screen has a new scale: all that was sized or made for the old one is made again
/// at the next draw, and the reserved strip now.
fn rescale_bar(app: &mut App, i: usize) {
    // The screen's own scale, not the one in the message: that is also sent when a new dock first
    // moves to its screen (made for it already), and when a dock slides down over a screen below.
    let old = app.bars[i].screen;
    let Some(screen) = glass::screens().into_iter().find(|s| s.handle == old.handle) else { return };
    if screen.scale == old.scale {
        return;
    }
    log(&format!("dock {i} scale {} -> {}", old.scale, screen.scale));
    // Sized for the old scale; they open again at the new one.
    app.hide_popup_now();
    app.close_launcher();
    let b = &mut app.bars[i];
    b.screen = screen;
    b.room = (size::ROOM * screen.scale) as i32;
    b.backdrop = None;
    b.popup_backdrop = None;
    b.behind = None;
    b.behind_tried = -1e9;
    b.behind_failures = 0;
    b.maps_for = None;
    // No size: the next draw lays the dock out and places it.
    (b.w, b.h) = (0, 0);
    b.dirty = true;
    READ_AHEAD.set(true);
    app.gfx.drop_raw(view::POPUP_GLASS);
    show_in_captures(app);
    let b = &app.bars[i];
    if b.appbar {
        reserve(app, i);
    }
    app.check_room();
}

/// Watches the screen's edge (`edge_poll`) while a dock hides, and only then.
pub fn watch_edge(main: HWND, on: bool) {
    if on {
        set_timer(main, T_EDGE, 50);
        EDGE_EVERY.set(50);
    } else {
        kill_timer(main, T_EDGE);
    }
}

/// Keeps the clock and the input language right while a dock is up (`on`), and not while all are
/// hidden. True when that starts now: they may be out of date.
pub fn watch_status(main: HWND, on: bool) -> bool {
    if STATUS_ON.replace(on) == on {
        return false;
    }
    status::set_seen(on);
    if on {
        set_timer(main, T_STATUS, status::clock_due());
    } else {
        kill_timer(main, T_STATUS);
    }
    on
}

/// Reads the status, and sets the timer for when the clock changes next.
fn clock_tick(app: &mut App) {
    app.status_tick();
    if STATUS_ON.get() {
        set_timer(app.main, T_STATUS, status::clock_due());
    }
}

/// Keeps a dock's strip free of maximized windows.
fn reserve(app: &App, i: usize) {
    let b = &app.bars[i];
    let f = view::bar_frame(app, &b.screen);
    let r = f.reserve_rect();
    let rc = RECT { left: r.x as i32, top: r.y as i32, right: r.right() as i32, bottom: r.bottom() as i32 };
    appbar(b.hwnd, Some((f.edge, rc)));
}

/// Auto-hide: the pointer resting at the screen's edge by a hidden dock for 150 ms brings it out.
/// The strip along the edge does it at once, but another program's topmost window can end up above
/// the strip (Sofa and games re-assert topmost when they come forward): looking at the pointer
/// itself works whatever is stacked there. Twenty quick looks a second while the pointer is in the
/// quarter of a screen by that edge, five while it is anywhere else; no drawing.
fn edge_poll(app: &mut App) {
    let mut p = POINT::default();
    // SAFETY: reads the pointer position into a local.
    if unsafe { GetCursorPos(&mut p) }.is_err() {
        return;
    }
    let (edge, x, y) = (view::edge(app), p.x as f32, p.y as f32);
    let near = app.bars.iter().any(|b| edge.near_edge(view::area(&b.screen.area), x, y));
    let every = if near { 50 } else { 200 };
    if EDGE_EVERY.replace(every) != every {
        set_timer(app.main, T_EDGE, every);
    }
    let under = app.bars.iter().position(|b| !b.out && b.shown <= 0.0 && edge.at_edge(view::area(&b.screen.area), x, y));
    let Some(i) = under else {
        EDGE_SINCE.set(-1.0);
        return;
    };
    let t = now();
    if EDGE_SINCE.get() < 0.0 {
        EDGE_SINCE.set(t);
    } else if t - EDGE_SINCE.get() >= 150.0 {
        EDGE_SINCE.set(-1.0);
        app.check_covered();
        app.bring_out(i);
        set_timer(app.main, T_AUTOHIDE, 250);
    }
}

/// Registers a dock as an app bar keeping `rc` (the strip along its screen edge) free of
/// maximized windows, or removes it (`None`).
fn appbar(hwnd: HWND, at: Option<(layout::Edge, RECT)>) {
    let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, ..Default::default() };
    // SAFETY: a struct of the size it is given, for our own window.
    unsafe {
        match at {
            None => {
                SHAppBarMessage(ABM_REMOVE, &mut d);
            }
            Some((edge, rc)) => {
                d.uEdge = if edge == layout::Edge::Top { ABE_TOP } else { ABE_BOTTOM };
                let new = SHAppBarMessage(ABM_NEW, &mut d);
                let h = rc.bottom - rc.top;
                d.rc = rc;
                let q = SHAppBarMessage(ABM_QUERYPOS, &mut d);
                let asked = (d.rc.top, d.rc.bottom);
                let strip = edge.after_query(view::area(&d.rc), h as f32);
                (d.rc.top, d.rc.bottom) = (strip.y as i32, strip.bottom() as i32);
                let s = SHAppBarMessage(ABM_SETPOS, &mut d);
                log(&format!("appbar new {new} query {q} {asked:?} set {s} -> {}..{} {edge:?}", d.rc.top, d.rc.bottom));
            }
        }
    }
}

// ---------- Window procedure ----------

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Main,
    Bar(usize),
    Launcher,
    Popup,
    Edge(usize),
}

fn role(app: &App, hwnd: HWND) -> Option<Role> {
    if hwnd == app.main {
        return Some(Role::Main);
    }
    if hwnd == app.launcher.hwnd {
        return Some(Role::Launcher);
    }
    if hwnd == app.popup.hwnd {
        return Some(Role::Popup);
    }
    if let Some(i) = app.bars.iter().position(|b| b.hwnd == hwnd) {
        return Some(Role::Bar(i));
    }
    app.bars.iter().position(|b| b.edge == Some(hwnd)).map(Role::Edge)
}

fn xy(l: LPARAM) -> (i32, i32) {
    ((l.0 & 0xffff) as i16 as i32, ((l.0 >> 16) & 0xffff) as i16 as i32)
}

fn keys_held() -> (bool, bool) {
    // SAFETY: plain reads of key state.
    unsafe { (GetKeyState(VK_SHIFT.0 as i32) < 0, GetKeyState(VK_CONTROL.0 as i32) < 0) }
}

fn track_leave(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
    // SAFETY: a struct of the size it is given, for our own window.
    unsafe {
        let _ = TrackMouseEvent(&mut t);
    }
}

fn log_state(app: &mut App) {
    log(&format!("state {}", app.state()));
}

fn handle(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let shellhook = SHELLHOOK.get();
    let created = TASKBAR_CREATED.get();
    let timed = perf::on();
    let began = if timed { now() } else { 0.0 };
    let mut who = None;
    let r = with_app(|app| {
        let role = role(app, hwnd)?;
        if timed {
            // Set only here: a message that comes while the app is busy leaves it alone.
            MSG_AT.set(began);
            who = Some(role);
            if perf::input(msg) {
                // SAFETY: two plain reads of the thread's own times.
                let waited = unsafe { perf::waited(GetTickCount(), GetMessageTime() as u32) };
                if waited >= perf::LATE_MS {
                    log(&format!("perf late {waited} msg {msg}"));
                }
            }
        }
        let r = match role {
            Role::Main => main_message(app, msg, w, l, shellhook, created),
            Role::Bar(i) => bar_message(app, i, hwnd, msg, w, l),
            Role::Launcher => launcher_message(app, msg, w, l),
            Role::Popup => popup_message(app, hwnd, msg, w, l),
            // The dock is up: its margin, where the pointer means the dock just the same.
            Role::Edge(i) if app.bar_wanted(i) => match msg {
                WM_MOUSEWHEEL | WM_MOUSELEAVE | WM_MOUSEACTIVATE => bar_message(app, i, hwnd, msg, w, l),
                WM_MOUSEFIRST..=WM_MOUSELAST => {
                    let (x, y) = xy(l);
                    let mut p = POINT { x, y };
                    // SAFETY: converts a point for our own window.
                    unsafe {
                        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut p);
                    }
                    let b = &app.bars[i];
                    let inset = view::edge(app).inset(b.room as f32) as i32;
                    let (x, y) = layout::in_window((p.x, p.y), (b.x, b.y + b.slide_y), inset);
                    bar_message(app, i, hwnd, msg, w, LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as i32 as isize))
                }
                _ => None,
            },
            Role::Edge(i) => {
                if msg == WM_MOUSEMOVE {
                    // Not over a game or anything else full screen (looked at now: the edge may
                    // still be up from before it took the screen).
                    app.check_covered();
                    app.bring_out(i);
                    set_timer(app.main, T_AUTOHIDE, 250);
                }
                None
            }
        };
        // Here, after every message, so that no way of closing a pop-up can leave Esc taken.
        winkey::set_sticky(app.popup.kind.as_ref().is_some_and(PopupKind::sticky));
        if app.quit {
            // SAFETY: ends the message loop.
            unsafe { PostQuitMessage(0) };
        }
        if let Some(why) = app.store.take_problem() {
            show_problem(why);
        }
        app.drop_covered_close();
        draw_failed(app);
        request_draw(app);
        // A click that opened no panel times nothing.
        if timed && app.popup.kind.as_ref().and_then(PopupKind::perf_name).is_none() {
            OPENING.set(None);
        }
        r
    });
    if let Some(role) = who {
        let ms = now() - began;
        if ms >= perf::STALL_MS {
            let role = match role {
                Role::Main => "main",
                Role::Bar(_) => "bar",
                Role::Launcher => "launcher",
                Role::Popup => "popup",
                Role::Edge(_) => "edge",
            };
            let timer = if msg == WM_TIMER { w.0 } else { 0 };
            log(&format!("perf stall {ms:.1} {role} msg {msg} timer {timer}"));
        }
    }
    // Done, and not inside another action: messages held meanwhile go out now.
    if r.is_some() {
        for (h, m, hw, hl) in HELD.with(|h| std::mem::take(&mut *h.borrow_mut())) {
            // SAFETY: posting to our own window.
            unsafe {
                let _ = PostMessageW(Some(HWND(h as *mut _)), m, WPARAM(hw), LPARAM(hl));
            }
        }
    }
    r.flatten()
}

fn main_message(app: &mut App, msg: u32, w: WPARAM, l: LPARAM, shellhook: u32, created: u32) -> Option<LRESULT> {
    if msg == shellhook && shellhook != 0 {
        match w.0 as u32 {
            0x8006 => {
                app.tracker.flash(l.0);
                app.dirty_bars();
            }
            // Created, destroyed, activated, title changed, ...: read the windows again soon.
            _ => refresh_soon(app.main),
        }
        return Some(LRESULT(0));
    }
    if msg == created && created != 0 {
        // Explorer started again (or a program said so): take the tray back if it is a new
        // Explorer, and hide its taskbar again.
        if !app.qa && tray::explorer_tray() != 0 {
            let before = EXPLORER.with(Cell::get);
            let now_tray = tray::explorer_tray();
            if now_tray != before {
                EXPLORER.with(|c| c.set(now_tray));
                log("explorer restarted");
                taskbar::hide(&app.data);
                // Both watches belonged to the Explorer that is gone.
                watch_taskbar();
                watch_start(app.main);
                hide_taskbar_later(app.main.0 as isize);
                tray::explorer_restarted();
                tray::announce();
                // Only here, for a new Explorer: the message also comes from `announce`.
                app.badges.explorer_restarted();
                // And if the taskband was never taken, a new round of tries.
                BAND_TRIES.set(0);
                start_badges(app);
                make_bars(app);
            } else {
                // Sent again by the same Explorer (the main screen's scale changed, say).
                hide_taskbar_later(app.main.0 as isize);
            }
        }
        return Some(LRESULT(0));
    }
    // QA messages drive only a QA run: any program on the desktop can post to our window.
    if !app.qa && (WM_QA_WIN..=WM_QA_SHELF).contains(&msg) {
        return Some(LRESULT(0));
    }
    match msg {
        WM_TIMER => {
            match w.0 {
                T_REFRESH => {
                    kill_timer(app.main, T_REFRESH);
                    REFRESH_SINCE.set(None);
                    app.windows_changed();
                }
                T_STATUS => clock_tick(app),
                T_HOVER => {
                    kill_timer(app.main, T_HOVER);
                    if let Some((bar, spot)) = app.hover {
                        app.hover_popup(bar, spot);
                    }
                }
                T_POPUP_GONE => app.popup_gone(),
                T_PANEL => {
                    app.sound_tick();
                    if !app.popup.kind.as_ref().is_some_and(PopupKind::sticky) {
                        kill_timer(app.main, T_PANEL);
                        PANEL_DOWN.set(true);
                        // A dock brought up over a full-screen program for its panel leaves it.
                        for i in 0..app.bars.len() {
                            if app.bars[i].covered {
                                app.place_bar(i);
                            }
                        }
                    } else if !app.qa {
                        // A press anywhere but the panel (or the dock, whose own click handles
                        // it) closes the panel.
                        // SAFETY: reads the buttons' and the pointer's state.
                        let (down, p) = unsafe {
                            let down = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0;
                            let mut p = POINT::default();
                            let _ = GetCursorPos(&mut p);
                            (down, p)
                        };
                        let inside = |x: i32, y: i32, w: i32, h: i32| p.x >= x && p.x < x + w && p.y >= y && p.y < y + h;
                        let on_panel = inside(app.popup.x, app.popup.y, app.popup.w, app.popup.h);
                        let on_dock = (0..app.bars.len()).any(|i| app.on_dock(i, p));
                        if down && !PANEL_DOWN.get() && !on_panel && !on_dock {
                            app.hide_popup();
                        }
                        PANEL_DOWN.set(down);
                    }
                }
                T_LEAVE => {
                    // No pop-up, or a panel (which stays until clicked off): nothing to watch.
                    if app.popup.kind.as_ref().is_none_or(PopupKind::sticky) {
                        kill_timer(app.main, T_LEAVE);
                    } else if !app.qa && app.pointer_left() {
                        app.hide_popup();
                        kill_timer(app.main, T_LEAVE);
                    }
                }
                T_AUTOHIDE => {
                    if !app.put_away_check() {
                        kill_timer(app.main, T_AUTOHIDE);
                    }
                }
                T_TRIM => {
                    kill_timer(app.main, T_TRIM);
                    if !app.launcher.open {
                        // Every dock away (auto-hide, or covered): the graphics memory goes too.
                        if app.popup.kind.is_none() && app.bars.iter().all(|b| b.shown <= 0.0 || b.covered) {
                            app.gfx.release_glass();
                        }
                        part("trim", platform::trim_working_set);
                    }
                }
                T_CAPTURE => {
                    // Not at once on closing: moving from label to label keeps it open.
                    if app.popup.kind.is_none() && !app.launcher.open {
                        kill_timer(app.main, T_CAPTURE);
                        if view::metrics(app).frame && app.bars.iter().any(|b| b.behind.is_some()) {
                            for b in &mut app.bars {
                                b.behind = None;
                                b.behind_tried = -1e9;
                            }
                            log("live glass off: the wooden frame needs none");
                            show_in_captures(app);
                            app.gfx.release_glass();
                        }
                    }
                }
                T_RAISE => tray::raise(),
                T_SLIDE => {
                    log("slide ended by its timer");
                    FRAMES.none_waiting();
                    app.finish_slide();
                }
                T_EDGE => edge_poll(app),
                T_START => {
                    let n = START_STEP.get() + 1;
                    START_STEP.set(n);
                    let up = START_WATCH.with_borrow(|w| w.as_ref().is_some_and(startwatch::Watch::shown));
                    if !app.start_step(n, up) {
                        kill_timer(app.main, T_START);
                    }
                }
                T_REDRAW => {
                    kill_timer(app.main, T_REDRAW);
                    dirty_all(app);
                }
                T_HARDWARE => {
                    kill_timer(app.main, T_HARDWARE);
                    HARDWARE_TRIES.set(HARDWARE_TRIES.get() + 1);
                    if app.gfx.hardware_back() {
                        recover(app);
                    }
                    watch_hardware(app);
                }
                T_BEHIND => {
                    kill_timer(app.main, T_BEHIND);
                    // Drawing opens it (`open_behind`). Not for docks hidden meanwhile: they cost
                    // nothing, and are tried at once when they come up.
                    if app.bars.iter().any(|b| b.shown > 0.0 && b.behind.is_none() && b.behind_failures > 0) {
                        dirty_all(app);
                    }
                }
                T_BAND => {
                    kill_timer(app.main, T_BAND);
                    start_badges(app);
                }
                T_ANIM => {
                    kill_timer(app.main, T_ANIM);
                    for b in &mut app.bars {
                        b.dirty |= b.shown > 0.0;
                    }
                }
                _ => {}
            }
            Some(LRESULT(0))
        }
        WM_REFRESH => {
            // 1: another window is in front (`win_event`).
            if w.0 == 1 {
                app.mark_front();
            }
            refresh_soon(app.main);
            Some(LRESULT(0))
        }
        WM_DRAW => {
            DRAW_PENDING.set(false);
            draw_all(app);
            Some(LRESULT(0))
        }
        WM_FRAME => {
            if FRAMES.taken() && !app.slide_step() {
                stop_slide(app.main);
            }
            Some(LRESULT(0))
        }
        WM_WALLPAPER => {
            wallpaper_arrived(app);
            Some(LRESULT(0))
        }
        WM_BEHIND => {
            poll_behind(app);
            Some(LRESULT(0))
        }
        WM_SESSION => {
            session_changed(app, w.0);
            Some(LRESULT(0))
        }
        WM_SYSCOLORCHANGE => {
            restyle(app);
            None
        }
        WM_IMAGE => {
            if app.gfx.take_decoded() {
                app.dirty_bars();
                app.launcher.dirty = true;
                app.popup.dirty = true;
            }
            Some(LRESULT(0))
        }
        WM_ICONS => {
            app.icons_ready();
            Some(LRESULT(0))
        }
        WM_MEDIA => {
            app.media_changed();
            Some(LRESULT(0))
        }
        WM_CONTROLS => {
            app.controls_changed();
            Some(LRESULT(0))
        }
        WM_CONFIG => {
            config_changed(app);
            Some(LRESULT(0))
        }
        WM_TRAY => {
            app.tray_changed();
            Some(LRESULT(0))
        }
        WM_JUMPLIST => {
            app.jumplist_ready();
            Some(LRESULT(0))
        }
        WM_TASKBAND => {
            app.badges.sync(&mut app.gfx);
            app.dirty_bars();
            Some(LRESULT(0))
        }
        WM_SCREENS => {
            make_bars(app);
            // Explorer shows its taskbar on some of these changes without an event we see.
            if !app.qa {
                hide_taskbar_later(app.main.0 as isize);
            }
            Some(LRESULT(0))
        }
        WM_DISPLAYCHANGE => {
            app.hide_popup_now();
            post(app.main.0 as isize, WM_SCREENS, 0);
            CAPTURE_LOST.set(false);
            if app.gfx.hardware_back() {
                recover(app);
            }
            restyle(app);
            Some(LRESULT(0))
        }
        WM_SETTINGCHANGE => {
            // A new wallpaper (SPI_SETDESKWALLPAPER): the docks' glass is made from it.
            if w.0 == 0x14 {
                for b in &mut app.bars {
                    b.backdrop_old = true;
                    b.popup_backdrop = None;
                }
                reads().clear();
                READ_AHEAD.set(true);
                app.gfx.drop_raw(view::POPUP_GLASS);
                app.dirty_bars();
                app.popup.dirty = true;
            }
            // The screens' layout or scale changed (not just the work area, which our own app
            // bars change).
            let now: Vec<(isize, RECT, u32)> = glass::screens().iter().map(|s| (s.handle, s.area, (s.scale * 100.0) as u32)).collect();
            let had: Vec<(isize, RECT, u32)> = app.bars.iter().map(|b| (b.screen.handle, b.screen.area, (b.screen.scale * 100.0) as u32)).collect();
            let wanted = if app.qa || !app.store.flag("allDisplays") { now.into_iter().take(1).collect::<Vec<_>>() } else { now };
            if wanted != had {
                post(app.main.0 as isize, WM_SCREENS, 0);
            }
            app.status_tick();
            restyle(app);
            None
        }
        WM_SCANNED => {
            SCANNING.set(false);
            SCANNED_AT.set(now());
            app.entries = apps::load_entries(&app.cache);
            if app.qa {
                app.entries = apps::only_built_in(std::mem::take(&mut app.entries));
            }
            log(&format!("start menu: {} apps", app.entries.len()));
            app.look_for_pins();
            app.rebuild();
            app.dirty_bars();
            if app.launcher.open {
                app.search();
            }
            Some(LRESULT(0))
        }
        WM_TASKBAR_SHOWN => {
            if !app.qa {
                taskbar::hide_again();
            }
            Some(LRESULT(0))
        }
        WM_WINKEY | WM_QA_WIN | WM_SECOND => {
            app.toggle_launcher(None);
            qa_state(app, msg);
            Some(LRESULT(0))
        }
        WM_START_SHOWN => {
            winkey::rearm();
            if app.start_shown() {
                START_STEP.set(0);
                set_timer(app.main, T_START, 40);
            }
            Some(LRESULT(0))
        }
        WM_PAD => {
            app.pad_button(w.0 as u32);
            Some(LRESULT(0))
        }
        WM_PUT_AWAY => {
            app.put_everything_away();
            Some(LRESULT(0))
        }
        WM_WINNUM | WM_QA_WINNUM => {
            use keys::NumberKey::*;
            // On the first dock.
            if let Some((n, what)) = keys::NumberKey::decode(w.0).and_then(|(n, k)| Some((app.dock(0).nth(n - 1)?, k))) {
                app.hide_popup();
                if app.launcher.open {
                    app.close_launcher();
                }
                match what {
                    Activate => app.activate_item(n),
                    NewWindow => app.open_new(n, false),
                    LastWindow => app.activate_last(n),
                    Menu => app.click(0, Spot::Item(n), tray::Press::Right, false, false, false),
                    NewAsAdmin => app.open_new(n, true),
                }
            }
            qa_state(app, msg);
            Some(LRESULT(0))
        }
        WM_ESCAPE => {
            // Esc in mid-drag ends the drag only; the next one closes the page.
            if !app.shelf_escape() {
                app.close_sticky();
            }
            Some(LRESULT(0))
        }
        WM_PANELS => {
            open_panels(app, w.0 == 1);
            Some(LRESULT(0))
        }
        WM_PANELS_ANSWER => {
            app.store.answer_panels(w.0 != 0);
            app.store.flush();
            winkey::set_panels(app.store.config().glass_panels);
            app.dirty_bars();
            Some(LRESULT(0))
        }
        WM_DOCKFOCUS => {
            match w.0 {
                winkey::FOCUS_TRAY => app.focus_tray(),
                w => app.focus_apps(w == winkey::FOCUS_BUTTONS_BACK),
            }
            Some(LRESULT(0))
        }
        WM_APP_VOLUME => {
            app.app_volume_stepped();
            Some(LRESULT(0))
        }
        WM_MIXER => {
            app.take_mixer();
            Some(LRESULT(0))
        }
        WM_STATUS => {
            app.status_tick();
            Some(LRESULT(0))
        }
        WM_DEVICECHANGE => {
            // A drive came or went (DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE).
            if matches!(w.0, 0x8000 | 0x8004) {
                app.look_for_pins();
            }
            None
        }
        WM_TIMECHANGE => {
            clock_tick(app);
            None
        }
        WM_POWERBROADCAST => {
            // Going to sleep (PBT_APMSUSPEND): no dock is left half way.
            if w.0 == 0x4 {
                app.finish_slide();
            }
            clock_tick(app);
            restyle(app);
            // Back from sleep (PBT_APMRESUMESUSPEND, PBT_APMRESUMEAUTOMATIC): screens may have
            // come back in another order or size, and the edge strips lost their place on top.
            if matches!(w.0, 0x7 | 0x12) {
                post(app.main.0 as isize, WM_SCREENS, 0);
            }
            None
        }
        // QA: what a person would do, by message.
        WM_QA_CLICK => {
            let spot = Spot::from_code(w.0, &app.tray)?;
            let bar = 0;
            let press = match l.0 {
                2 => tray::Press::Right,
                4 => tray::Press::Double,
                _ => tray::Press::Left,
            };
            app.click(bar, spot, press, l.0 == 1, l.0 == 3 || l.0 == 5, l.0 == 5);
            Some(LRESULT(0))
        }
        WM_QA_POINT => {
            app.press = (w.0 == 1).then(|| (0, app.hover.map_or(Spot::Launcher, |(_, sp)| sp), 0));
            app.dirty_bars();
            Some(LRESULT(0))
        }
        WM_QA_SHELF => {
            let (x, y) = xy(l);
            match w.0 {
                0 => {
                    let at = app.popup.hits.iter().find(|(s, _)| *s == ui::PopupSpot::Item(l.0 as usize)).map(|(_, r)| (app.popup.x + (r.x + r.w / 2.0) as i32, app.popup.y + (r.y + r.h / 2.0) as i32));
                    if let Some(at) = at {
                        app.shelf_press_tile(l.0 as usize, at);
                    }
                }
                // 5 presses and lets go: a click.
                1 | 5 => {
                    let lay = view::bar_layout(app, 0);
                    if let Some((_, r)) = view::shelf_spots(app, 0, &lay).get(l.0 as usize) {
                        let (x, y) = ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32);
                        app.shelf_press_dock(0, x, y);
                        if w.0 == 5 {
                            app.shelf_release(app.dock_point(0, x, y));
                        }
                    }
                }
                2 => app.shelf_move(app.dock_point(0, x, y)),
                3 => {
                    app.shelf_release(app.dock_point(0, x, y));
                }
                _ => app.shelf_cancel(),
            }
            Some(LRESULT(0))
        }
        WM_QA_HOVER => {
            if let Some(spot) = Spot::from_code(w.0, &app.tray) {
                app.set_hover(Some((0, spot)));
                app.hover_popup(0, spot);
            } else {
                app.set_hover(None);
                app.hide_popup();
            }
            Some(LRESULT(0))
        }
        WM_QA_CMD => {
            app.run_command(w.0 as u32);
            Some(LRESULT(0))
        }
        WM_QA_DRAG => {
            app.move_item(w.0, l.0 as usize);
            app.save_pins();
            Some(LRESULT(0))
        }
        WM_QA_POPUP => {
            // The n-th preview's window (0, no window's, when there is none).
            let window = match &app.popup.kind {
                Some(PopupKind::Previews { windows, .. }) => windows.get(w.0).map_or(0, |(h, _)| *h),
                _ => 0,
            };
            let spot = match l.0 {
                1 => ui::PopupSpot::Close(window),
                2 => ui::PopupSpot::Tray(*crate::view::overflow_icons(app, app.popup.bar).get(w.0)?),
                3 => ui::PopupSpot::Tile(w.0 as u8),
                // A slider: w = which * 1000 + value (0 to 100).
                4 => {
                    app.slide((w.0 / 1000) as u8, (w.0 % 1000) as f32 / 100.0);
                    return Some(LRESULT(0));
                }
                // The network page: the last look at a joining network, a refused wired switch.
                15 => {
                    crate::controls::qa_last_look(app.main.0 as isize);
                    return Some(LRESULT(0));
                }
                16 => {
                    crate::controls::qa_refuse(w.0, app.main.0 as isize);
                    return Some(LRESULT(0));
                }
                5 => ui::PopupSpot::Month(w.0 as i32 - 1),
                6 => ui::PopupSpot::Output(w.0),
                8 => ui::PopupSpot::Power(w.0),
                7 => ui::PopupSpot::AppMute(w.0),
                9 => ui::PopupSpot::Menu(w.0),
                10 => ui::PopupSpot::Wired(w.0),
                11 => ui::PopupSpot::Wlan(w.0),
                12 => ui::PopupSpot::Setting(w.0 as u8),
                13 => ui::PopupSpot::Engine(w.0),
                14 => ui::PopupSpot::Item(w.0),
                _ => ui::PopupSpot::Window(window),
            };
            app.popup_click(spot, tray::Press::Left);
            Some(LRESULT(0))
        }
        WM_QA_WHEEL => {
            // From 100000 up: the pop-up's slider w - 100000.
            if let Some(n) = w.0.checked_sub(100_000) {
                app.popup_wheel(Some(ui::PopupSpot::Slider(n as u8)), l.0 as i32);
            } else if let Some(spot) = Spot::from_code(w.0, &app.tray) {
                // The pointer is there, as it is for a real wheel.
                app.hover = Some((0, spot));
                app.wheel(0, spot, l.0 as i32);
                app.dirty_bars();
            }
            Some(LRESULT(0))
        }
        WM_QA_ROW => {
            match l.0 {
                1 => {
                    app.launcher_menu(w.0, 0, 0);
                }
                _ => app.run_row(w.0, false),
            }
            Some(LRESULT(0))
        }
        WM_QA_DESKTOP => {
            app.show_desktop();
            Some(LRESULT(0))
        }
        WM_QA_STATE => {
            log_state(app);
            Some(LRESULT(0))
        }
        _ => None,
    }
}

thread_local! {
    static EXPLORER: Cell<isize> = const { Cell::new(0) };
    /// When the first event the running `T_REFRESH` timer waits for came; None: not running.
    static REFRESH_SINCE: Cell<Option<f64>> = const { Cell::new(None) };
    /// A mouse button was down at the panel timer's last look (a press counts once).
    static PANEL_DOWN: Cell<bool> = const { Cell::new(true) };
}

fn qa_state(app: &App, _msg: u32) {
    let _ = app;
}

/// How far the dock sits below its window's top (the room for its shadow).
fn dock_inset(app: &App, i: usize) -> i32 {
    view::edge(app).inset(app.bars[i].room as f32) as i32
}

fn bar_message(app: &mut App, i: usize, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let (x, y) = xy(l);
    let s = app.scale(i);
    match msg {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            if app.shelf_drag.is_some() {
                if w.0 & MK_LEFT == 0 {
                    // The release went elsewhere (a lost capture that came while we were busy).
                    app.shelf_cancel();
                } else {
                    app.shelf_move(app.dock_point(i, x, y - dock_inset(app, i)));
                }
                return Some(LRESULT(0));
            }
            let spot = app.spot_at(i, x as f32, y as f32);
            if let Some((pb, Spot::Item(n), px)) = app.press
                && pb == i
                && app.drag.is_none()
                && (x - px).abs() as f32 > 6.0 * s
                && n < app.items.len()
            {
                app.drag = app.id_of(n).map(|id| (i, id));
                app.hide_popup();
            }
            if let Some((bar, id)) = app.drag.clone() {
                if bar == i
                    && let Some(d) = app.item(bar, &id)
                    && let Some(to) = app.drag_slot_at(x as f32)
                    && to != d
                {
                    app.move_item(d, to);
                }
                app.dirty_bars();
                return Some(LRESULT(0));
            }
            let now_on = spot.map(|sp| (i, sp));
            if app.set_hover(now_on) {
                match spot {
                    // Moving along the dock with previews up: follow at once.
                    Some(sp @ Spot::Item(_)) if matches!(app.popup.kind, Some(PopupKind::Previews { .. } | PopupKind::Label(_))) => app.hover_popup(i, sp),
                    Some(_) => {
                        if !app.popup.kind.as_ref().is_some_and(|k| *k == PopupKind::Overflow || k.sticky()) {
                            app.hide_popup();
                        }
                        set_timer(app.main, T_HOVER, app.store.config().preview_delay_ms);
                    }
                    None => kill_timer(app.main, T_HOVER),
                }
            }
            if app.hides() {
                set_timer(app.main, T_AUTOHIDE, 250);
            }
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            // From the dock to its margin or back: the other window has the pointer now.
            let mut p = POINT::default();
            // SAFETY: reads the pointer position into a local, and which window is there.
            let on = unsafe { GetCursorPos(&mut p).map(|()| WindowFromPoint(p)) };
            if on.is_ok_and(|h| h != hwnd && (h == app.bars[i].hwnd || Some(h) == app.bars[i].edge)) {
                return Some(LRESULT(0));
            }
            if app.press.is_none() {
                app.set_hover(None);
                kill_timer(app.main, T_HOVER);
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            app.shelf_new_press();
            if let Some(spot) = app.spot_at(i, x as f32, y as f32) {
                app.press = Some((i, spot, x));
                // SAFETY: captures the pointer for our own window until the button is let go.
                unsafe { SetCapture(hwnd) };
                app.dirty_bars();
            } else if app.shelf_press_dock(i, x, y - dock_inset(app, i)) {
                // A fast drag off the page and dock must not look like a click beside them.
                PANEL_DOWN.set(true);
                // SAFETY: captures the pointer for our own window until the button is let go.
                unsafe { SetCapture(hwnd) };
            }
            Some(LRESULT(0))
        }
        // The pointer was taken from a dragged item: no button-up follows.
        WM_CAPTURECHANGED => {
            app.shelf_cancel();
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            // SAFETY: lets go of the capture taken on the press.
            unsafe {
                let _ = ReleaseCapture();
            }
            if app.shelf_drag.is_some() {
                app.shelf_release(app.dock_point(i, x, y - dock_inset(app, i)));
                return Some(LRESULT(0));
            }
            let pressed = app.press.take();
            if std::mem::take(&mut app.shelf_swallow) {
                app.dirty_bars();
                return Some(LRESULT(0));
            }
            if let Some((bar, id)) = app.drag.take() {
                if app.item(bar, &id).and_then(|d| app.items.get(d)).is_some_and(|it| it.pin.is_some()) {
                    app.save_pins();
                }
                app.dirty_bars();
                return Some(LRESULT(0));
            }
            if let Some((_, spot, _)) = pressed
                && app.spot_at(i, x as f32, y as f32) == Some(spot)
            {
                let (shift, ctrl) = keys_held();
                app.click(i, spot, tray::Press::Left, false, shift, ctrl);
            }
            app.dirty_bars();
            Some(LRESULT(0))
        }
        WM_LBUTTONDBLCLK => {
            if let Some(spot @ Spot::Tray(_)) = app.spot_at(i, x as f32, y as f32) {
                app.click(i, spot, tray::Press::Double, false, false, false);
            } else {
                return bar_message(app, i, hwnd, WM_LBUTTONDOWN, w, l);
            }
            Some(LRESULT(0))
        }
        WM_RBUTTONUP => {
            match app.spot_at(i, x as f32, y as f32) {
                Some(spot) => app.click(i, spot, tray::Press::Right, false, false, false),
                None => app.click(i, Spot::TaskView, tray::Press::Right, false, false, false),
            }
            Some(LRESULT(0))
        }
        WM_MBUTTONUP => {
            if let Some(spot) = app.spot_at(i, x as f32, y as f32) {
                app.click(i, spot, tray::Press::Left, true, false, false);
            }
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            let mut p = POINT { x, y };
            // SAFETY: converts a point for our own window.
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(app.bars[i].hwnd, &mut p);
            }
            if let Some(spot) = app.spot_at(i, p.x as f32, p.y as f32) {
                app.wheel(i, spot, ((w.0 >> 16) & 0xffff) as i16 as i32);
            }
            Some(LRESULT(0))
        }
        WM_APPBAR => {
            match w.0 as u32 {
                ABN_POSCHANGED => reserve(app, i),
                ABN_FULLSCREENAPP => app.check_covered(),
                _ => {}
            }
            Some(LRESULT(0))
        }
        WM_DPI => {
            rescale_bar(app, i);
            Some(LRESULT(0))
        }
        // The dock has the keyboard only after Win+T or Win+B (`App::focus_dock`).
        WM_KEYDOWN | WM_SYSKEYDOWN => app.dock_key(w.0 as u16, keys_held().0, msg == WM_SYSKEYDOWN).then_some(LRESULT(0)),
        WM_ACTIVATE => {
            if (w.0 & 0xffff) as u32 == WA_INACTIVE {
                app.keys_gone();
            }
            None
        }
        // Alt+F4 on the dock.
        WM_CLOSE => Some(LRESULT(0)),
        WM_UIA => {
            app.element_asked(Some(i), w.0 as i32, l.0);
            Some(LRESULT(0))
        }
        WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
        _ => None,
    }
}

fn launcher_message(app: &mut App, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let (x, y) = xy(l);
    let spot_at = |app: &App, x: i32, y: i32| app.launcher.hits.iter().find(|(_, r)| (x as f32) >= r.x && (x as f32) < r.right() && (y as f32) >= r.y && (y as f32) < r.bottom()).map(|(s, _)| *s);
    match msg {
        WM_CHAR => {
            if let Some(c) = char::from_u32(w.0 as u32)
                && !c.is_control()
            {
                if app.popup.kind == Some(ui::PopupKind::Menu) {
                    app.hide_popup();
                }
                app.type_text(c);
            }
            Some(LRESULT(0))
        }
        WM_KEYDOWN => {
            let (_, ctrl) = keys_held();
            app.launcher_key(w.0 as u16, ctrl).then_some(LRESULT(0))
        }
        WM_MOUSEMOVE => {
            let h = spot_at(app, x, y);
            if h != app.launcher.hover {
                app.launcher.hover = h;
                app.launcher.dirty = true;
            }
            None
        }
        WM_LBUTTONUP => {
            match spot_at(app, x, y) {
                Some(LSpot::Row(r)) => {
                    app.launcher.sel = r;
                    app.run_row(r, false);
                }
                Some(LSpot::Power) => {
                    let r = app.launcher.hits.iter().find(|(s, _)| *s == LSpot::Power).map(|(_, r)| *r).unwrap_or_default();
                    let (px, py) = (app.launcher.x + r.right() as i32, app.launcher.y + r.y as i32);
                    app.power_menu(px, py);
                }
                None => {}
            }
            Some(LRESULT(0))
        }
        WM_RBUTTONUP => {
            if let Some(LSpot::Row(r)) = spot_at(app, x, y) {
                let (px, py) = (app.launcher.x + x, app.launcher.y + y);
                app.launcher_menu(r, px, py);
            }
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            app.scroll_launcher(((w.0 >> 16) & 0xffff) as i16 as f32);
            Some(LRESULT(0))
        }
        WM_ACTIVATE => {
            // Clicking anywhere else closes the launcher, as Start does. A QA run is driven by
            // messages while other windows are in front: it closes only when told.
            if (w.0 & 0xffff) as u32 == WA_INACTIVE && !app.qa && app.launcher.open && app.menu_on.is_none() && now() - app.launcher.opened_at > 150.0 {
                app.close_launcher();
            }
            None
        }
        _ => None,
    }
}

fn popup_message(app: &mut App, hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    // A fading pop-up is closed: the pointer goes to our windows under it, and it does nothing.
    if matches!(app.popup.state, ui::PopupWindow::Closing { .. }) {
        if msg == WM_NCHITTEST {
            return Some(LRESULT(HTTRANSPARENT as isize));
        }
        if (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg) || msg == WM_UIA {
            return Some(LRESULT(0));
        }
    }
    if msg == WM_NCHITTEST {
        // The margin for the shadow takes no clicks (screen coordinates here). Passed on to our
        // own windows under it only; a click there on another program closes the panel instead.
        let ((x, y), p) = (xy(l), &app.popup);
        let outside = x < p.x || x >= p.x + p.w || y < p.y || y >= p.y + p.h;
        return outside.then_some(LRESULT(HTTRANSPARENT as isize));
    }
    // Window coordinates to the panel's, which `hits` are in.
    let ((x, y), (dx, dy)) = (xy(l), app.popup.inset());
    let (x, y) = (x - dx, y - dy);
    let on_screen = (app.popup.x + x, app.popup.y + y);
    let spot_at = |app: &App| app.popup.hits.iter().find(|(_, r)| (x as f32) >= r.x && (x as f32) < r.right() && (y as f32) >= r.y && (y as f32) < r.bottom()).map(|(s, _)| *s);
    // Where a slider's pointer is, as a fraction of the slider's track.
    let slide_to = |app: &mut App, n: u8| {
        if let Some((_, r)) = app.popup.hits.iter().find(|(s, _)| *s == ui::PopupSpot::Slider(n)) {
            let f = (x as f32 - r.x) / r.w.max(1.0);
            app.slide(n, f);
        }
    };
    match msg {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            if let Some(n) = app.popup.slide {
                slide_to(app, n);
                return Some(LRESULT(0));
            }
            if app.shelf_drag.is_some() {
                if w.0 & MK_LEFT == 0 {
                    app.shelf_cancel();
                } else {
                    app.shelf_move(on_screen);
                }
                return Some(LRESULT(0));
            }
            let h = spot_at(app);
            if h != app.popup.hover {
                app.popup.hover = h;
                app.popup.dirty = true;
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            app.shelf_new_press();
            if let Some(ui::PopupSpot::Item(n)) = spot_at(app)
                && app.shelf_press_tile(n, on_screen)
            {
                PANEL_DOWN.set(true);
                // SAFETY: captures the pointer for our own window while the item is dragged.
                unsafe { SetCapture(hwnd) };
            }
            if msg == WM_LBUTTONDOWN && let Some(ui::PopupSpot::Slider(n)) = spot_at(app) {
                app.popup.slide = Some(n);
                // The knob shows that it is held, even when the value stays.
                app.popup.dirty = true;
                // SAFETY: captures the pointer for our own window while the slider is dragged.
                unsafe { SetCapture(hwnd) };
                slide_to(app, n);
            }
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            if app.end_slide() {
                perf_motion_end(Motion::Drag);
                // SAFETY: lets go of the capture taken on the press.
                unsafe {
                    let _ = ReleaseCapture();
                }
                app.popup.dirty = true;
                return Some(LRESULT(0));
            }
            if std::mem::take(&mut app.shelf_swallow) {
                return Some(LRESULT(0));
            }
            if app.shelf_drag.is_some() {
                let dragged = app.shelf_release(on_screen);
                // SAFETY: lets go of the capture taken on the press.
                unsafe {
                    let _ = ReleaseCapture();
                }
                // A press that did not move is the click it always was, below.
                if dragged {
                    return Some(LRESULT(0));
                }
            }
            if let Some(s) = spot_at(app) {
                app.popup_click(s, tray::Press::Left);
            }
            Some(LRESULT(0))
        }
        // The pointer was taken from a held slider: no button-up follows.
        WM_CAPTURECHANGED => {
            app.shelf_cancel();
            if app.end_slide() {
                perf_motion_end(Motion::Drag);
                app.popup.dirty = true;
            }
            Some(LRESULT(0))
        }
        WM_RBUTTONUP => {
            match spot_at(app) {
                Some(s @ ui::PopupSpot::Tray(_)) => app.popup_click(s, tray::Press::Right),
                // A menu's row takes either button, as Windows' menus do.
                Some(s @ ui::PopupSpot::Menu(_)) => app.popup_click(s, tray::Press::Left),
                _ => {}
            }
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            // The wheel's point is the screen's, not the window's.
            let ((sx, sy), p) = (xy(l), &app.popup);
            let (px, py) = ((sx - p.x) as f32, (sy - p.y) as f32);
            let at = p.hits.iter().find(|(_, r)| px >= r.x && px < r.right() && py >= r.y && py < r.bottom()).map(|(s, _)| *s);
            app.popup_wheel(at, ((w.0 >> 16) & 0xffff) as i16 as i32);
            Some(LRESULT(0))
        }
        WM_UIA => {
            app.element_asked(None, w.0 as i32, l.0);
            Some(LRESULT(0))
        }
        WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
        _ => None,
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_GETMINMAXINFO {
        // Our windows take the sizes they are given: without this Windows keeps each at least its
        // minimum tracking size (160 x 28), which made the 2-pixel strip at the screen's edge 28
        // tall and moved it off the edge (the dock stopped coming out). Answered here, not
        // through the app: it arrives inside SetWindowPos, while the app is busy.
        // SAFETY: for WM_GETMINMAXINFO, lparam points to a MINMAXINFO.
        let mm = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
        mm.ptMinTrackSize = POINT { x: 1, y: 1 };
        return LRESULT(0);
    }
    if matches!(msg, WM_CLOSE | WM_ENDSESSION) && hwnd.0 as isize == MAIN.load(Ordering::SeqCst) {
        // Answered here, not through the app: it may be busy (or not made yet), and the default
        // would destroy the window but leave Glassbar running with the taskbar hidden. After
        // WM_ENDSESSION Windows may end the process at once, so the taskbar is seen to first.
        if msg == WM_ENDSESSION {
            if w.0 == 0 {
                return LRESULT(0); // shutting down was called off
            }
            if !qa() {
                // The folder `run` gives `taskbar::hide` outside QA.
                taskbar::end_session(&store::data_dir());
            }
            // Changes still on their way to the disk; the thread writing them needs nothing of ours.
            if let Some(s) = SAVER.get() {
                s.wait();
            }
        }
        // SAFETY: ends the message loop, and any menu's own loop before it.
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    if msg == WM_DPICHANGED {
        // It can come inside SetWindowPos, while the app is busy: taken up after. Never the
        // default, which may move the window to the size Windows suggests; ours are placed by us.
        post(hwnd.0 as isize, WM_DPI, 0);
        return LRESULT(0);
    }
    if msg == WM_WTSSESSION_CHANGE {
        // Posted, so that it is kept while the app is busy: a missed unlock would leave the docks
        // undrawn.
        post(hwnd.0 as isize, WM_SESSION, w.0);
        return LRESULT(0);
    }
    if msg == WM_PAINT {
        // Nothing to paint through GDI (frames come from Direct2D), but the paint must be taken:
        // BeginPaint and EndPaint clear what asked for it. (ValidateRect alone left the hidden
        // edge strip asking again and again, and each ask redrew everything: the stream of paints
        // and draws starved the timers, the edge poll among them, so the dock stopped coming out.)
        let mut ps = windows::Win32::Graphics::Gdi::PAINTSTRUCT::default();
        // SAFETY: a paint cycle on our own window.
        unsafe {
            windows::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps);
            let _ = windows::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
        }
        // Only the windows that draw are drawn again (not the main window or the edge strips).
        with_app(|app| {
            match role(app, hwnd) {
                Some(Role::Bar(i)) => app.bars[i].dirty = true,
                Some(Role::Launcher) => app.launcher.dirty = true,
                Some(Role::Popup) => app.popup.dirty = true,
                _ => return,
            }
            request_draw(app);
        });
        return LRESULT(0);
    }
    // Assistive programs: answered without the app, as they ask while it is busy too.
    if msg == WM_GETOBJECT
        && let Some(r) = uia::get_object(hwnd, w, l)
    {
        return r;
    }
    if msg == WM_DESTROY {
        uia::gone(hwnd);
    }
    if let Some(r) = handle(hwnd, msg, w, l) {
        return r;
    }
    // Messages that came while Glassbar was busy (a call inside an action pumps messages, such
    // as a menu waiting for a pick): ours are held and posted once the action is done (posting
    // them again at once would go round the inner loop at full speed until it ends), everything
    // else gets the default.
    if (0x8000..0xC000).contains(&msg) && APP.with(|a| a.try_borrow_mut().is_err()) {
        HELD.with(|h| h.borrow_mut().push((hwnd.0 as isize, msg, w.0, l.0)));
        return LRESULT(0);
    }
    // SAFETY: default handling for our own window.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Explorer applies the auto-hide change a moment after `taskbar::hide`, and a guard that is
/// still giving the taskbar back (a restart) can show it too, before our event hook is in
/// place: look again after 0.3, 1 and 3 s. Also after what may show it again unseen: changed
/// screens or scale, and coming back to the session (`WM_TASKBAR_SHOWN` hides only what is visible).
fn hide_taskbar_later(main: isize) {
    std::thread::spawn(move || {
        for ms in [300, 700, 2000] {
            std::thread::sleep(std::time::Duration::from_millis(ms));
            post(main, WM_TASKBAR_SHOWN, 0);
        }
    });
}

// ---------- Windows events ----------

unsafe extern "system" fn win_event(_h: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, id_child: i32, _thread: u32, _time: u32) {
    if id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 || hwnd.is_invalid() {
        return;
    }
    let main = MAIN.load(Ordering::SeqCst);
    if event == EVENT_OBJECT_LOCATIONCHANGE {
        // Only the window in front matters: moved to another screen (`watch_moves`). Very
        // frequent, so anything else leaves at once.
        // SAFETY: reads which window is in front.
        if unsafe { GetForegroundWindow() } != hwnd {
            return;
        }
        if WATCH_ZOOM.load(Ordering::Relaxed) {
            let now = maximized_on(hwnd);
            if FRONT_MAXIMIZED.swap(now, Ordering::Relaxed) != now {
                post(main, WM_REFRESH, 0);
            }
        }
        if WATCH_SCREEN.load(Ordering::Relaxed) {
            let (was_on, on) = see_front_screen(hwnd);
            if was_on != on {
                post(main, WM_REFRESH, 0);
            }
        }
        return;
    }
    // Another window in front: what a move or a maximize is told from, and whose moves to watch.
    if event == EVENT_SYSTEM_FOREGROUND {
        if WATCH_SCREEN.load(Ordering::Relaxed) {
            see_front_screen(hwnd);
        }
        FRONT_MAXIMIZED.store(maximized_on(hwnd), Ordering::Relaxed);
        if MOVE_HOOK.load(Ordering::Relaxed) != 0 {
            hook_front(hwnd);
        }
    }
    if event == EVENT_OBJECT_SHOW {
        let class = tasks::class_of(hwnd);
        if class == "Shell_TrayWnd" || class == "Shell_SecondaryTrayWnd" {
            post(main, WM_TASKBAR_SHOWN, 0);
        }
        return;
    }
    post(main, WM_REFRESH, usize::from(event == EVENT_SYSTEM_FOREGROUND));
}

/// The screen (`HMONITOR`) of the window in front when last seen (`watch_moves`).
static FRONT_SCREEN: AtomicIsize = AtomicIsize::new(0);
/// Whether the hook on windows moving is wanted (`layout::move_watch`).
static WATCH_SCREEN: AtomicBool = AtomicBool::new(false);
/// Whether the hook also looks for the window in front being maximized or restored, and the
/// screen it was maximized on when last seen (0: it was not).
static WATCH_ZOOM: AtomicBool = AtomicBool::new(false);
static FRONT_MAXIMIZED: AtomicIsize = AtomicIsize::new(0);
/// The hook on windows moving, and the process whose windows it watches.
static MOVE_HOOK: AtomicIsize = AtomicIsize::new(0);
static HOOKED_PID: AtomicU32 = AtomicU32::new(0);

/// Stores the screen `hwnd` is on. Returns (the one stored before, this one).
fn see_front_screen(hwnd: HWND) -> (isize, isize) {
    // SAFETY: a plain lookup.
    let screen = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }.0 as isize;
    (FRONT_SCREEN.swap(screen, Ordering::Relaxed), screen)
}

fn maximized_on(hwnd: HWND) -> isize {
    // SAFETY: plain lookups.
    unsafe { if IsZoomed(hwnd).as_bool() { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize } else { 0 } }
}

/// Sets or drops the hook on windows moving, as wanted: for the process of `front` only (all for a
/// console window), so that other programs' moves wake nothing. (Only the window in front is looked at.)
fn hook_front(front: HWND) {
    let on = WATCH_SCREEN.load(Ordering::Relaxed) || WATCH_ZOOM.load(Ordering::Relaxed);
    let mut pid = 0;
    // SAFETY: writes the window's process ID into a local.
    unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
    // A classic console window names its client program's process, while the events come from
    // conhost's: all processes then.
    if tasks::class_of(front) == "ConsoleWindowClass" {
        pid = 0;
    }
    let hook = MOVE_HOOK.load(Ordering::Relaxed);
    // SAFETY: an out-of-context hook calling a static function on this thread's message loop,
    // removed with the handle it gave.
    unsafe {
        if hook != 0 && (!on || HOOKED_PID.load(Ordering::Relaxed) != pid) {
            let _ = UnhookWinEvent(HWINEVENTHOOK(hook as *mut _));
            MOVE_HOOK.store(0, Ordering::Relaxed);
        }
        if on && MOVE_HOOK.load(Ordering::Relaxed) == 0 {
            // (`pid` 0, nothing or a console in front: all processes, until another window comes
            // forward.)
            let h = SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(win_event), pid, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            MOVE_HOOK.store(h.0 as isize, Ordering::Relaxed);
            HOOKED_PID.store(pid, Ordering::Relaxed);
        }
    }
}

/// Watches for the window in front going to another screen (with `windows_on = "same-monitor"`,
/// it moves to that screen's dock), and for it being maximized or restored (the garden hides).
/// Windows moving is a busy event: watched only while needed.
pub fn watch_moves(app: &App) {
    let screens = layout::move_watch(app.store.config().windows_on, app.bars.len());
    let zoom = !app.qa && app.store.config().garden && app.store.config().edge == crate::config::Edge::Bottom;
    WATCH_SCREEN.store(screens, Ordering::Relaxed);
    WATCH_ZOOM.store(zoom, Ordering::Relaxed);
    // SAFETY: reads which window is in front.
    let front = unsafe { GetForegroundWindow() };
    if screens {
        // Again at every call: a new screen layout has new handles.
        see_front_screen(front);
    }
    FRONT_MAXIMIZED.store(maximized_on(front), Ordering::Relaxed);
    hook_front(front);
}

fn hook_events(qa: bool) {
    // SAFETY: out-of-context hooks calling a static function on this thread's message loop.
    unsafe {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(win_event), 0, 0, flags);
        SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(win_event), 0, 0, flags);
        SetWinEventHook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(win_event), 0, 0, flags);
    }
    if !qa {
        watch_taskbar();
    }
}

/// Watches for Explorer showing its taskbar again: only Explorer's own windows. Called again when
/// Explorer restarts, for the new one.
fn watch_taskbar() {
    // SAFETY: an out-of-context hook calling a static function on this thread's message loop,
    // removed with the handle it gave.
    unsafe {
        let old = SHOW_HOOK.replace(0);
        if old != 0 {
            let _ = UnhookWinEvent(HWINEVENTHOOK(old as *mut _));
        }
        let tray = tray::explorer_tray();
        if tray != 0 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(HWND(tray as *mut _), Some(&mut pid));
            let h = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_SHOW, None, Some(win_event), pid, 0, WINEVENT_OUTOFCONTEXT);
            SHOW_HOOK.set(h.0 as isize);
        }
    }
}

/// Watches for Windows' Start menu opening (`startwatch`).
fn watch_start(main: HWND) {
    let watch = startwatch::Watch::new(main.0 as isize);
    if let Err(e) = &watch {
        log(&format!("startwatch: {e}"));
    }
    START_WATCH.set(watch.ok());
}

// ---------- Modes ----------

/// `--standin <name> [--aumid <id>] [--tray]`: a made-up program for QA runs. Its window is of
/// class `GlassbarStandin` (the only windows a QA dock lists), it can carry an app ID, add a
/// tray icon to the QA tray host, and flash when told. What reaches it is written to
/// `%TEMP%\glassbar-qa\standin-<name>.log`.
fn standin(args: &[String]) {
    let arg = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let name = arg("--standin").unwrap_or_else(|| "Stand-in".into());
    let log_file = std::env::temp_dir().join("glassbar-qa").join(format!("standin-{name}.log"));
    let _ = std::fs::write(&log_file, "");
    STANDIN_LOG.with(|l| *l.borrow_mut() = Some(log_file));
    register(w!("GlassbarStandin"), Some(standin_proc), false);
    let title = HSTRING::from(name.as_str());
    let at = (args.iter().position(|a| a == "--standin").unwrap_or(0) as i32) * 7 + (name.len() as i32 * 37) % 200;
    // SAFETY: a normal top-level window of our class; a message loop until it is closed.
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("GlassbarStandin"), &title, WS_OVERLAPPEDWINDOW, 40 + at, 40 + at, 420, 260, None, None, Some(inst.into()), None) else { return };
        if let Some(id) = arg("--aumid") {
            set_window_app_id(hwnd, &id);
        }
        // `--icon <file>`: the window's icon, taken from a real program (the README pictures).
        if let Some(file) = arg("--icon") {
            let mut path = [0u16; 260];
            for (d, s) in path.iter_mut().zip(file.encode_utf16().take(259)) {
                *d = s;
            }
            let mut icons = [HICON::default(); 1];
            if PrivateExtractIconsW(&path, 0, 256, 256, Some(&mut icons), None, 0) == 1 && !icons[0].is_invalid() {
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(icons[0].0 as isize)));
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(icons[0].0 as isize)));
            }
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        if args.iter().any(|a| a == "--tray") {
            let icon = LoadIconW(None, IDI_INFORMATION).unwrap_or_default();
            if let Ok(host) = FindWindowW(w!("GlassbarQATray"), None) {
                let data = tray::build(tray::NIM_ADD, hwnd.0 as usize as u32, 1, WM_STANDIN_TRAY, icon.0 as usize as u32, &format!("{name} tray"));
                standin_log(&format!("tray added {}", tray::send_to(host.0 as isize, &data)));
            }
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

thread_local! {
    static STANDIN_LOG: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn standin_log(line: &str) {
    STANDIN_LOG.with(|l| {
        if let Some(p) = l.borrow().as_ref()
            && let Ok(mut f) = std::fs::OpenOptions::new().append(true).create(true).open(p)
        {
            let _ = writeln!(f, "{line}");
        }
    });
}

extern "system" fn standin_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_STANDIN_TRAY => {
            standin_log(&format!("tray message {:#x}", l.0 & 0xffff));
            LRESULT(0)
        }
        WM_STANDIN_FLASH => {
            let f = FLASHWINFO { cbSize: std::mem::size_of::<FLASHWINFO>() as u32, hwnd, dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 0, dwTimeout: 0 };
            // SAFETY: flashes our own window.
            unsafe {
                let _ = FlashWindowEx(&f);
            }
            standin_log("flash");
            LRESULT(0)
        }
        WM_CLOSE => {
            standin_log("close");
            // SAFETY: our own window.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: ends the stand-in's loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (w.0 & 0xffff) as u32 != WA_INACTIVE {
                standin_log("activated");
            }
            // SAFETY: default handling.
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        WM_SIZE => {
            if w.0 as u32 == SIZE_MINIMIZED {
                standin_log("minimized");
            }
            // SAFETY: default handling.
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }
        // SAFETY: default handling.
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

/// Gives a window an app ID, as programs that group their windows do.
fn set_window_app_id(hwnd: HWND, id: &str) {
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    // SAFETY: COM on this thread; the property store is our own window's.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) else { return };
        let pv = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::from(id);
        let _ = store.SetValue(&PKEY_AppUserModel_ID, &pv);
        let _ = store.Commit();
    }
}

/// Every box is put in front: one with no owner and no dock button can open behind other windows.
fn front_box(title: &str, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    // SAFETY: a plain modal box.
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), style | MB_SETFOREGROUND | MB_TOPMOST) }
}

fn message_box(title: &str, text: &str, question: bool) -> bool {
    let style = if question { MB_YESNO | MB_ICONQUESTION } else { MB_OK | MB_ICONINFORMATION };
    front_box(title, text, style) == IDYES
}

fn retry_box(title: &str, text: &str) -> bool {
    front_box(title, text, MB_RETRYCANCEL | MB_ICONWARNING) == IDRETRY
}

/// One setup or uninstall at a time: two would stop each other's dock and write the same files.
/// False when another has it. Held until the process ends (never closed). Not the dock's mutex.
fn only_setup() -> bool {
    // SAFETY: a named mutex; the last error is read right after it is made.
    unsafe { windows::Win32::System::Threading::CreateMutexW(None, true, w!("Local\\GlassbarSetup")).is_ok() && GetLastError() != ERROR_ALREADY_EXISTS }
}

/// The setup file: installs, then asks (a first install), starts the dock and watches it.
/// `quiet` (for CI) shows no box and starts nothing.
fn run_setup(quiet: bool) -> std::process::ExitCode {
    const TITLE: &str = "Glassbar setup";
    if !only_setup() {
        return std::process::ExitCode::FAILURE;
    }
    let done = loop {
        match install::install(VERSION, install::autostart()) {
            Ok(done) => break done,
            Err(install::Failure::StillOpen) if !quiet && retry_box(TITLE, "Glassbar is still open, and this setup can't close it (it was probably started as administrator). Quit Glassbar from its menu, then choose Retry.") => continue,
            Err(e) => {
                if !quiet && let install::Failure::Error(e) = e {
                    message_box(TITLE, &e, false);
                }
                return std::process::ExitCode::FAILURE;
            }
        }
    };
    if !quiet && let Some(warning) = &done.warning {
        message_box(TITLE, warning, false);
    }
    let start = match setup::next(done.fresh, quiet) {
        setup::Next::Nothing => false,
        setup::Next::Start => true,
        setup::Next::Ask => front_box(TITLE, "Glassbar is installed. It is experimental: it hides Windows' taskbar and shows its own dock.\n\nTo get the taskbar back at any time press Ctrl+Alt+Shift+R (left Alt), or right-click the dock and choose Quit Glassbar.\n\nIf you choose Yes, Glassbar also starts every time you sign in. Dock settings > Start with Windows turns that off. If you choose No, it is in the Start menu.\n\nStart it now?", MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES,
    };
    if start {
        match start_and_watch(&done.target) {
            // Only now that the dock has proved itself does a first install start with Windows.
            setup::Watched::Running if done.fresh => install::set_autostart(setup::autostart(done.fresh, false, true)),
            setup::Watched::Running | setup::Watched::Quit => {}
            setup::Watched::Failed => {
                taskbar::restore(&store::data_dir());
                message_box(TITLE, "Glassbar could not stay open. Windows' taskbar should be back; if not, sign out and in.", false);
                return std::process::ExitCode::FAILURE;
            }
        }
    }
    if done.warning.is_some() { std::process::ExitCode::FAILURE } else { std::process::ExitCode::SUCCESS }
}

/// Starts the installed dock and watches it for ten seconds. One that did not start has failed.
fn start_and_watch(target: &std::path::Path) -> setup::Watched {
    let Ok(mut dock) = std::process::Command::new(target).spawn() else { return setup::Watched::Failed };
    setup::watch(50, std::time::Duration::from_millis(200), || dock.try_wait().ok().flatten().map(|status| status.success()))
}

pub fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let has = |k: &str| args.iter().any(|a| a == k);
    let qa_run = has("--qa") || has("--standin");
    let _ = QA.set(qa_run);
    let _ = START.set(std::time::Instant::now());
    // SAFETY: process-wide settings made once, before any window.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if let Some(i) = args.iter().position(|a| a == "--scan") {
        let cache = args.get(i + 1).map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("glassbar-scan"));
        let _ = std::fs::create_dir_all(&cache);
        startmenu::scan(&cache);
        return std::process::ExitCode::SUCCESS;
    }
    if has("--standin") {
        standin(&args);
        return std::process::ExitCode::SUCCESS;
    }
    if let Some(i) = args.iter().position(|a| a == "--guard") {
        let pid = args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or(0);
        taskbar::guard(pid, &store::data_dir(), MAIN_CLASS);
        return std::process::ExitCode::SUCCESS;
    }
    if has("--recover") {
        taskbar::recover(&store::data_dir(), MAIN_CLASS);
        return std::process::ExitCode::SUCCESS;
    }
    if has("--restore") {
        taskbar::restore(&store::data_dir());
        return std::process::ExitCode::SUCCESS;
    }
    if has("--uninstall") {
        let quiet = has("--quiet");
        if !only_setup() {
            return std::process::ExitCode::FAILURE;
        }
        if !quiet && !message_box("Uninstall Glassbar", "Remove Glassbar from this PC? Windows' own taskbar comes back. Your pinned apps, settings and the mini player's sign-in stay in case you install it again.", true) {
            return std::process::ExitCode::SUCCESS;
        }
        loop {
            match install::uninstall() {
                Ok(()) => break,
                Err(install::Failure::StillOpen) if !quiet && retry_box("Uninstall Glassbar", "Glassbar is still open, and Uninstall can't close it (it was probably started as administrator). Quit Glassbar from its menu, then choose Retry.") => continue,
                Err(e) => {
                    if !quiet && let install::Failure::Error(e) = e {
                        message_box("Uninstall Glassbar", &e, false);
                    }
                    return std::process::ExitCode::FAILURE;
                }
            }
        }
        taskbar::restore(&store::data_dir());
        if !quiet {
            message_box("Glassbar", &setup::removed(&install::install_dir()), false);
        }
        return std::process::ExitCode::SUCCESS;
    }
    if install::is_setup() && !qa_run {
        return run_setup(has("--quiet"));
    }
    let signin = has("--signin");
    if signin && install::switched_off() {
        // Switched off in Task Manager's start-up list: Windows' taskbar stays as it was.
        taskbar::restore(&store::data_dir());
        return std::process::ExitCode::SUCCESS;
    }
    match run(qa_run, has("--log"), signin) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            log(&format!("error: {e}"));
            if !qa_run {
                taskbar::restore(&store::data_dir());
            }
            std::process::ExitCode::FAILURE
        }
    }
}

/// The graphics. This early at sign-in the driver may not be ready: tried again for five seconds.
fn make_gfx(main: HWND, qa: bool) -> Result<gfx::Gfx> {
    let mut tries = if qa { 0 } else { 20 };
    loop {
        match gfx::Gfx::new(main, include_bytes!("../assets/fonts/figtree.woff2")) {
            Err(e) if tries > 0 => {
                log(&format!("graphics not ready: {e}"));
                tries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(250));
            }
            r => return r,
        }
    }
}

fn run(qa: bool, log_on: bool, signin: bool) -> Result<()> {
    let data = if qa { std::env::temp_dir().join("glassbar-qa") } else { store::data_dir() };
    let cache = if qa { data.join("cache") } else { std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("glassbar").join("cache") };
    let _ = std::fs::create_dir_all(&cache);
    if qa || log_on {
        let path = if qa { data.join("qa.log") } else { std::env::temp_dir().join("glassbar.log") };
        if let Ok(mut g) = LOG.lock() {
            *g = std::fs::File::create(path).ok();
            if g.is_some() {
                perf::enable();
            }
        }
    }
    log(&format!("Glassbar {VERSION}{}", if qa { " (QA)" } else { "" }));
    let c = classes(qa);
    // One Glassbar at a time: a second start opens the first one's launcher (not at sign-in, where
    // the task and the Run key both start it).
    // SAFETY: a named mutex owned until the process ends.
    let _mutex = unsafe {
        let m = windows::Win32::System::Threading::CreateMutexW(None, true, if qa { w!("Local\\GlassbarQA") } else { w!("Local\\Glassbar") })?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if !signin && let Ok(h) = FindWindowW(c.main, None) {
                let _ = PostMessageW(Some(h), WM_SECOND, WPARAM(0), LPARAM(0));
            }
            return Ok(());
        }
        m
    };
    if !qa {
        // An older Glassbar was perhaps still ending when `data_dir` looked. Now none runs.
        store::bring_taskbar_file(&data);
    }
    for (class, dbl) in [(c.main, false), (c.bar, true), (c.launcher, false), (c.popup, false), (c.edge, true)] {
        register(class, Some(wndproc), dbl);
    }
    register(c.garden, Some(crate::garden::wndproc), false);
    register(c.tray, Some(tray::host_proc), false);
    if !qa {
        // A Glassbar that crashed left Explorer's taskbar pointing at its window.
        liquid_taskband::restore_explorer();
    }
    let main = create(c.main, WS_EX_TOOLWINDOW, w!("Glassbar"));
    MAIN.store(main.0 as isize, Ordering::SeqCst);
    // First, before anything slower: the Windows key (a press now waits in the queue until the
    // launcher can open), and Windows' taskbar, on screen until now. `taskbar::hide` starts the
    // guard before it hides anything: should the rest fail, that gives the taskbar back.
    let mut winkey_thread = None;
    // Dropped by a `?` below: stopped and waited for before `main` gives the taskbar back.
    let mut early_hide = None;
    if !qa {
        winkey_thread = winkey::start(main.0 as isize);
        if !taskbar::hide(&data) {
            early_hide = Some(taskbar::EarlyHide::start(&data));
        }
    }
    let launcher = create(c.launcher, glass_ex(true), w!("Glassbar launcher"));
    view::glass(launcher, false);
    let popup = create(c.popup, glass_ex(false), w!(""));
    // It draws its own glass and shadow: no system blur, which would fill the shadow's margin.
    glass::plain(popup);
    let gfx = make_gfx(main, qa)?;
    let mut store = store::Store::open(&data);
    winkey::set_own_launcher(store.config().own_launcher);
    winkey::set_panels(store.config().glass_panels);
    if let Some(why) = store.take_problem() {
        show_problem(why);
    }
    let _ = SAVER.set(store.saver());
    let config_to = main.0 as isize;
    store.watch(move || post(config_to, WM_CONFIG, 0));
    let entries = if qa { apps::only_built_in(apps::load_entries(&cache)) } else { apps::load_entries(&cache) };
    apps::drop_old_icons(&cache);
    let icons = apps::Icons::start(cache.clone(), main.0 as isize, WM_ICONS);
    let cache_for_media = cache.clone();
    status::set_clock_format(&store.config().clock_format);
    status::post_mixer_as(WM_MIXER);
    status::watch(main);
    let mut tracker = tasks::Tracker::default();
    if qa {
        tracker.only_class = Some("GlassbarStandin");
    }
    let mut app = App {
        qa,
        data: data.clone(),
        cache,
        store,
        gfx,
        main,
        bars: Vec::new(),
        launcher: Launcher { hwnd: launcher, surface: None, open: false, query: String::new(), rows: Vec::new(), sections: Vec::new(), sel: 0, scroll: 0.0, x: 0, y: 0, w: 0, h: 0, scale: 1.0, hits: Vec::new(), hover: None, dirty: false, opened_at: 0.0, before: 0, toggled_at: -1e9 },
        popup: Popup { hwnd: popup, surface: None, kind: None, bar: 0, x: 0, y: 0, w: 0, h: 0, win: (0, 0, 0, 0), glass_for: None, scale: 1.0, hits: Vec::new(), hover: None, thumbs: Vec::new(), dirty: false, slide: None, state: ui::PopupWindow::Hidden, shown: liquid_look::motion::Animated::new(0.0, false), from_dock: 0.0 },
        tracker,
        entries,
        pins: Vec::new(),
        missing: Default::default(),
        items: Vec::new(),
        buttons: Vec::new(),
        icons,
        icon_files: Default::default(),
        bad_icons: Default::default(),
        status: if qa { status::Status::qa() } else { status::Status::read() },
        tray: Vec::new(),
        hover: None,
        press: None,
        drag: None,
        shelf_drag: None,
        shelf_flipped: Vec::new(),
        shelf_swallow: false,
        loose: Vec::new(),
        menu: Vec::new(),
        menu_on: None,
        last_active: Default::default(),
        recent_docs: Vec::new(),
        jumplists: jumplist::JumpLists::start(main.0 as isize, WM_JUMPLIST),
        quit: false,
        frames: 0,
        animating: false,
        media: media::Media::start(cache_for_media, main.0 as isize, !qa),
        playing: None,
        controls: Default::default(),
        mixer: Default::default(),
        pad: None,
        keys_from: 0,
        mixer_at: std::time::Instant::now(),
        notches: Default::default(),
        wheeled: 0,
        sofa: apps::sofa_exe(qa),
        sofa_windows: Vec::new(),
        page_spot: None,
        badges: Default::default(),
        themes: Default::default(),
    };
    load_theme(&mut app);
    restyle(&mut app);
    watch_hardware(&app);
    if qa {
        // A made-up track: a QA run never controls the real players.
        app.media.set(Some(media::NowPlaying { title: "Night Drive".into(), artist: "Glass Ensemble".into(), app: "Spotify".into(), playing: true, art: None }));
        app.playing = app.media.snapshot();
    }
    // Pins: saved ones, or on the first start Windows' own taskbar's.
    if !app.store.top_flag("imported") && !qa {
        app.pins = apps::windows_taskbar_pins(&app.entries);
        app.store.set_top("imported", serde_json::Value::Bool(true));
        app.save_pins();
        log(&format!("imported {} pins from the taskbar", app.pins.len()));
    } else {
        app.pins = saved_pins(&app);
        app.look_for_pins();
    }
    // The sign-in task can start Glassbar before Explorer has its taskbar. Glassbar's tray window
    // must come after it, and there is nothing to hide until then.
    if let Some(early) = early_hide {
        early.join();
    }
    // Take over from Windows' taskbar (never in a QA run).
    if !qa {
        hide_taskbar_later(main.0 as isize);
        EXPLORER.with(|e| e.set(tray::explorer_tray()));
        pad::start(main.0 as isize);
    }
    tray::host(c.tray, main.0 as isize, WM_TRAY, qa);
    // SAFETY: registers our main window for shell and Explorer notifications.
    unsafe {
        let _ = RegisterShellHookWindow(main);
        SHELLHOOK.set(RegisterWindowMessageW(w!("SHELLHOOK")));
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        let _ = ChangeWindowMessageFilterEx(main, TASKBAR_CREATED.get(), MSGFLT_ALLOW, None);
    }
    if !qa && !glass::watch_session(main, true) {
        log("no session notices");
    }
    hook_events(qa);
    make_bars(&mut app);
    if !qa && app.store.asks_for_panels() {
        ask_for_panels(main.0 as isize);
    }
    app.tray_changed();
    watch_status(main, true);
    if app.bars.iter().all(|b| b.shown <= 0.0) {
        // Auto-hide: every dock starts out of sight.
        watch_status(main, false);
    }
    if !qa {
        watch_start(main);
        set_timer(main, T_RAISE, 10_000);
        // After the tray window is there, and with nothing slow left before the message loop.
        start_badges(&mut app);
    }
    trim_soon(main);
    refresh_scan(&app);
    request_draw(&app);
    // So the first control center has its final height.
    crate::controls::refresh(main.0 as isize);
    APP.with(|a| *a.borrow_mut() = Some(app));
    // SAFETY: the message loop of the UI thread.
    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    log("quitting");
    if !qa {
        glass::watch_session(main, false);
    }
    // Give everything back: the tray to Explorer, the taskbar, the keyboard.
    let mut app = APP.with(|a| a.borrow_mut().take());
    if let Some(app) = app.as_mut() {
        app.store.finish();
        // Nothing waits for a motion to quit.
        app.finish_slide();
        app.finish_close();
        for b in &app.bars {
            if b.appbar {
                appbar(b.hwnd, None);
            }
        }
        view::drop_thumbnails(&mut app.popup);
        // Before the tray window goes: programs find Explorer's taskband through it.
        app.badges.stop();
    }
    START_WATCH.set(None);
    status::stop();
    winkey::stop();
    if let Some(t) = winkey_thread {
        let _ = t.join();
    }
    // Its window goes with its own thread: no other thread can destroy it.
    tray::stop();
    if !qa {
        taskbar::restore(&data);
    }
    if let Some(app) = app.as_mut() {
        let mut threads = Vec::new();
        threads.extend(app.gfx.stop_decoder());
        threads.extend(app.icons.stop());
        threads.extend(app.media.stop());
        pad::stop();
        for t in threads {
            let _ = t.join();
        }
    }
    drop(app);
    log("quit");
    Ok(())
}
