//! Drawing: the dock, the launcher and the pop-ups, over the glass each window gets from
//! `glass.rs`. One accent (amber) marks state only: a window asking for attention. Lucide line
//! icons at 1.5 px, Figtree for text.

use crate::draw::{Align, Color, Fit, Rect};
use crate::glass;
use crate::gfx::{Look, Warp};
use crate::icons::icon;
use crate::layout::{self, Badge, ButtonState, Edge, ItemIn, Layout, Metrics, Progress, Target};
use crate::status::Net;
use crate::ui::{App, Launcher, LSpot, MenuLine, Popup, PopupKind, PopupSpot, Spot, size};
use crate::uia::{self, Element, Role};
use paint::Fill;
use std::cell::Cell;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;

/// Every icon drawn (checked against `assets/icons.js` by a test).
#[cfg_attr(not(test), allow(dead_code))]
pub const ICONS_USED: &[&str] = &["grid", "taskview", "sofa", "chevronUp", "wifi", "wifiOff", "network", "sound", "volumeX", "battery", "plug", "search", "settings", "shutdown", "app", "close", "calculator", "arrowRight", "file", "globe", "folder", "terminal", "trash", "bluetooth", "sun", "scissors", "play", "pause", "skipBack", "skipForward", "chevronLeft", "chevronRight", "check", "headphones", "tv", "speaker", "bell", "lock", "user", "sleep", "restart", "pin", "pinOff", "shield", "folderOpen", "plus", "activity", "monitor", "toggles", "dock", "quit", "file"];

/// The glass tint behind every window (ARGB): dark and light enough for the blurred desktop
/// to show through.
pub const TINT: u32 = 0x78_18_18_1C;
/// Corner radii (device-independent pixels): the dock, the large panels, the small pop-ups.
/// The panels' corners are DWM's (8 px at 96 dpi), so the drawn rim follows them.
pub const DOCK_R: f32 = Metrics::STANDARD.radius;
pub const PANEL_R: f32 = 8.0;
pub const POPUP_R: f32 = 8.0;

/// The liquid glass over the blur: a soft sheen falling from the top, and a rim of light that
/// is brightest along the top edge, as on a curved pane.
fn glass_surface(app: &mut App, w: f32, h: f32, radius: f32, s: f32) {
    let r = Rect::new(0.0, 0.0, w, h);
    app.gfx.glass_gradient(r, radius, &[(0.0, paint::sheen(0.10)), (0.45, paint::sheen(0.025)), (1.0, paint::sheen(0.04))], None);
    let rim = r.inset(0.5 * s.max(1.0));
    app.gfx.glass_gradient(rim, radius - 0.5, &[(0.0, paint::sheen(0.50)), (0.35, paint::sheen(0.16)), (0.8, paint::sheen(0.08)), (1.0, paint::sheen(0.22))], Some(1.0 * s.max(1.0)));
}

/// Every colour the dock, the launcher and the pop-ups draw with, by what it is for and what it
/// is drawn on: the one place a theme has to answer.
pub mod paint {
    use crate::draw::Color;

    /// What is under a text or a line icon.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Fill {
        /// The bare glass.
        None,
        Hover,
        /// The active window's button, an open panel's button, a selected row.
        Active,
    }

    pub fn text(on: Fill) -> Color {
        tone(on, 0.95)
    }
    pub fn dim(on: Fill) -> Color {
        tone(on, 0.62)
    }
    pub fn faint(on: Fill) -> Color {
        tone(on, 0.42)
    }
    /// A thin separating line.
    pub fn line() -> Color {
        tone(Fill::None, 0.09)
    }
    /// The text's colour at another strength: marks, tracks, soft cards.
    pub fn tone(_on: Fill, strength: f32) -> Color {
        Color(1.0, 1.0, 1.0, strength)
    }
    /// Text and marks on a solid patch of the text's colour (a switched-on tile, today's date).
    pub fn ink(strength: f32) -> Color {
        Color(0.07, 0.07, 0.09, strength)
    }
    /// Light on the glass's own surface and rims.
    pub fn sheen(strength: f32) -> Color {
        Color(1.0, 1.0, 1.0, strength)
    }
    /// The soft dark under a slider's knob.
    pub fn shade(strength: f32) -> Color {
        Color(0.0, 0.0, 0.0, strength)
    }

    pub fn hover() -> Color {
        tone(Fill::None, 0.10)
    }
    pub fn active() -> Color {
        tone(Fill::None, 0.08)
    }
    pub fn pressed() -> Color {
        tone(Fill::None, 0.16)
    }
    pub fn selected() -> Color {
        tone(Fill::None, 0.13)
    }

    /// The one accent: a window asking for attention, an app's work paused, a low battery.
    pub fn attention(_on: Fill) -> Color {
        Color::hex(0xFFB547)
    }
    /// An app's work stopped on an error.
    pub fn error(_on: Fill) -> Color {
        Color::hex(0xFF6B5E)
    }
    /// Behind a close button under the pointer.
    pub fn close() -> Color {
        Color(0.77, 0.17, 0.11, 0.9)
    }
}

pub fn draw_icon(app: &mut App, name: &'static str, r: Rect, c: Color, s: f32) {
    if let Some((n, svg)) = icon(name) {
        app.gfx.icon(n, svg, r, c, false, 1.5 * s.max(1.0) * (r.w / (24.0 * s)).clamp(0.6, 1.2));
    }
}

pub fn centered(r: Rect, side: f32) -> Rect {
    Rect::new(r.x + (r.w - side) / 2.0, r.y + (r.h - side) / 2.0, side, side)
}

// ---------- Dock ----------

/// The dock's measures. The theme's place to come in.
pub fn metrics(_app: &App) -> Metrics {
    Metrics::STANDARD
}

/// What `ui.rs` calls a place on the dock; None while it has no name for it (then it is left out,
/// but for the menu of what did not fit, which shows and does nothing).
pub fn spot_of(t: Target) -> Option<Spot> {
    Some(match t {
        Target::Start => Spot::Launcher,
        Target::TaskView => Spot::TaskView,
        Target::Sofa => Spot::Sofa,
        Target::Item(n) => Spot::Item(n),
        Target::Media => Spot::Media,
        Target::MediaPlay => Spot::MediaPlay,
        Target::Chevron => Spot::Chevron,
        Target::Tray(n) => Spot::Tray(n),
        Target::Net => Spot::Net,
        Target::Volume => Spot::Volume,
        Target::Battery => Spot::Battery,
        Target::Control => Spot::Control,
        Target::Clock => Spot::Clock,
        Target::Search | Target::More | Target::Input | Target::Notifications | Target::ShowDesktop => return None,
    })
}

/// Where everything on dock `i` goes, left to right.
pub fn bar_layout(app: &mut App, i: usize) -> Layout {
    let s = app.scale(i);
    let m = metrics(app);
    let Some(screen) = app.bars.get(i).map(|b| area(&b.screen.area)) else { return Layout::default() };
    let bar = layout::frame(screen, s, Edge::Bottom, &m, 0.0).bar;
    let small = (m.small * s).round();
    let named = |t: &Target| spot_of(*t).is_some();

    let mut start = vec![Target::Start, Target::Search, Target::TaskView];
    if app.sofa.is_some() {
        start.push(Target::Sofa);
    }
    start.retain(named);

    let labels = app.store.flag("taskbarLabels");
    let names: Vec<String> = app.items.iter().map(|it| if labels { it.name.clone() } else { String::new() }).collect();
    let items: Vec<ItemIn> = names.iter().enumerate().map(|(n, name)| ItemIn { label: if labels { app.gfx.measure(name, m.label_text * s, 400).0 } else { 0.0 }, active: app.active_window(n).is_some() }).collect();

    // What is playing: art and title, then play/pause.
    let mut extras = Vec::new();
    if let Some(p) = app.playing.clone() {
        let tw = app.gfx.measure(&p.title, 13.0 * s, 500).0.max(app.gfx.measure(&p.artist, 11.0 * s, 400).0).min(MEDIA_TEXT_W * s);
        extras.push((Target::Media, (tw + (4.0 + 28.0 + 8.0 + 4.0) * s).ceil()));
        extras.push((Target::MediaPlay, small));
    }

    let (time, date) = (app.status.time.clone(), app.status.date.clone());
    let clock = app.gfx.measure(&time, CLOCK_TEXT * s, 400).0.max(app.gfx.measure(&date, CLOCK_TEXT * s, 400).0) + 16.0 * s;
    let mut end: Vec<(Target, f32)> = Vec::new();
    if input_language().is_some() {
        end.push((Target::Input, (m.button * s).round()));
    }
    end.extend([(Target::Net, small), (Target::Volume, small)]);
    if app.status.battery.is_some() {
        end.push((Target::Battery, small));
    }
    if app.store.flag("glassPanels") {
        end.push((Target::Control, small));
    }
    end.extend([(Target::Clock, clock.ceil()), (Target::Notifications, small), (Target::ShowDesktop, (m.strip * s).round())]);
    end.retain(|(t, _)| named(t));

    let tray = app.tray.iter().filter(|t| t.promoted).count();
    layout::layout(&layout::Input { w: bar.w, h: bar.h, scale: s, edge: Edge::Bottom, metrics: m, start: &start, items: &items, extras: &extras, tray, tray_hidden: app.tray.len() > tray, end: &end })
}

fn area(r: &RECT) -> Rect {
    Rect::new(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}

/// Lays out dock `i`: where a click means each button (`Bar::hits`, which reach past the dock to
/// the screen's edge), and the dock's size in pixels.
pub fn layout_bar(app: &mut App, i: usize) -> (i32, i32) {
    let l = bar_layout(app, i);
    app.bars[i].hits = l.places.iter().filter_map(|p| Some((spot_of(p.target)?, p.hit))).collect();
    let bar = layout::frame(area(&app.bars[i].screen.area), app.scale(i), Edge::Bottom, &metrics(app), 0.0).bar;
    (bar.w as i32, bar.h as i32)
}

/// The keyboard's language as the taskbar shows it ("ENG"), for the window in front; None with
/// one keyboard layout only.
fn input_language() -> Option<String> {
    use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SISO639LANGNAME2};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut buf = [0u16; 9];
    // SAFETY: reads keyboard and locale settings into a local buffer.
    let n = unsafe {
        if GetKeyboardLayoutList(None) < 2 {
            return None;
        }
        let layout = GetKeyboardLayout(GetWindowThreadProcessId(GetForegroundWindow(), None));
        GetLocaleInfoW((layout.0 as usize & 0xffff) as u32, LOCALE_SISO639LANGNAME2, Some(&mut buf))
    };
    let text = String::from_utf16_lossy(buf.get(..(n - 1).max(0) as usize)?);
    (!text.is_empty()).then(|| text.to_uppercase())
}

/// All an app's button shows. (`progress` and `badge`: the taskband's to fill in, here.)
pub fn item_state(app: &App, bar: usize, n: usize) -> ButtonState {
    ButtonState {
        windows: app.items.get(n).map_or(0, |it| it.windows.len()),
        active: app.active_window(n).is_some(),
        attention: app.flashing(n),
        focused: bar == 0 && app.pad == Some(Spot::Item(n)),
        progress: Progress::None,
        badge: Badge::None,
    }
}

/// What a place on the dock is called, and its state, both in words.
fn describe(app: &App, bar: usize, t: Target, hidden: usize) -> (String, String) {
    let tray = |n: usize| app.tray.iter().filter(|t| t.promoted).nth(n).map(tray_name).unwrap_or_default();
    let (name, state) = match t {
        Target::Start => ("Start", String::new()),
        Target::Search => ("Search", String::new()),
        Target::TaskView => ("Task view", String::new()),
        Target::Sofa => ("Sofa", if app.sofa_windows.is_empty() { String::new() } else { "open".into() }),
        Target::Item(n) => (app.items.get(n).map_or("", |it| it.name.as_str()), item_state(app, bar, n).words()),
        Target::More => ("More", format!("{hidden} hidden")),
        Target::Media => ("Now playing", app.playing.as_ref().map(|p| if p.artist.is_empty() { p.title.clone() } else { format!("{}, {}", p.title, p.artist) }).unwrap_or_default()),
        Target::MediaPlay => (if app.playing.as_ref().is_some_and(|p| p.playing) { "Pause" } else { "Play" }, String::new()),
        Target::Chevron => ("Show hidden icons", String::new()),
        Target::Tray(n) => return (tray(n), String::new()),
        Target::Input => ("Input language", input_language().unwrap_or_default()),
        Target::Net => (
            "Network",
            match app.status.net {
                Net::Wireless => "Wi-Fi",
                Net::Wired => "Ethernet",
                Net::None => "not connected",
            }
            .into(),
        ),
        Target::Volume => (
            "Volume",
            match app.status.volume {
                Some((v, false)) => format!("{v} percent"),
                Some((_, true)) => "muted".into(),
                None => "no sound output".into(),
            },
        ),
        Target::Battery => ("Battery", app.status.battery.map(|(p, on)| format!("{p} percent{}", if on { ", charging" } else { "" })).unwrap_or_default()),
        Target::Control => ("Quick settings", String::new()),
        Target::Clock => ("Clock", format!("{}, {}", app.status.time, app.status.date)),
        Target::Notifications => ("Notifications", String::new()),
        Target::ShowDesktop => ("Show desktop", String::new()),
    };
    (name.to_owned(), state)
}

fn tray_name(t: &crate::tray::Icon) -> String {
    let exe = || t.exe.rsplit(['\\', '/']).next().unwrap_or_default().trim_end_matches(".exe").to_owned();
    if t.tip.trim().is_empty() { exe() } else { t.tip.clone() }
}

/// Dock `i`'s places as assistive programs see them.
fn bar_elements(app: &App, i: usize, l: &Layout) -> Vec<(Target, Element)> {
    let Some(b) = app.bars.get(i) else { return Vec::new() };
    let mut out: Vec<(Target, Element)> = Vec::new();
    for p in &l.places {
        let key = match p.target {
            // (A pin's own key is its place among the pins, which changes.)
            Target::Item(n) => app.items.get(n).map(|it| format!("item:{}", it.icon_key)).unwrap_or_default(),
            Target::Tray(n) => app.tray.iter().filter(|t| t.promoted).nth(n).map(|t| format!("tray:{}:{}", t.owner, t.uid)).unwrap_or_default(),
            t => format!("{t:?}"),
        };
        let (name, status) = describe(app, i, p.target, l.hidden.len());
        let name = if status.is_empty() { name } else { format!("{name}, {status}") };
        let rect = Rect::new(b.x as f32 + p.rect.x, (b.y + b.slide_y) as f32 + p.rect.y, p.rect.w, p.rect.h);
        let focused = i == 0 && app.pad.is_some() && app.pad == spot_of(p.target);
        out.push((p.target, Element { id: free_id(&key, out.iter().map(|(_, e)| e.id)), name, status, role: Role::Button, rect, focused }));
    }
    out
}

/// An id for `key` that no earlier element has (two pins of one program).
fn free_id(key: &str, taken: impl Iterator<Item = i32>) -> i32 {
    let taken: Vec<i32> = taken.collect();
    let mut id = uia::id_of(key);
    while taken.contains(&id) {
        id = (id + 1) & i32::MAX;
    }
    id
}

/// The place on dock `i` an assistive program means (`uia::WM_UIA`'s id).
#[allow(dead_code)] // Called in main.rs once wired.
pub fn target_by_id(app: &mut App, i: usize, id: i32) -> Option<Target> {
    let l = bar_layout(app, i);
    bar_elements(app, i, &l).into_iter().find(|(_, e)| e.id == id).map(|(t, _)| t)
}

/// What a row of the `More` menu stands for: by window handle and key, as the dock may change
/// while the menu is open.
#[derive(Clone, Debug, PartialEq)]
#[allow(dead_code)] // Read in ui.rs once wired.
pub enum Pick {
    Window(isize),
    /// A pinned app that is not running (`Item::key`).
    Item(String),
    Place(Target),
}

/// The `More` menu's first command; row `n` of the picks is `PICK + n`.
#[allow(dead_code)] // Read in ui.rs once wired.
pub const PICK: u32 = 2000;

/// The menu of what did not fit on dock `i`: every window by its title, pinned apps that are not
/// running, and the buttons that gave way.
#[allow(dead_code)] // Called in ui.rs once wired.
pub fn more_menu(app: &mut App, i: usize) -> (Vec<MenuLine>, Vec<Pick>) {
    let hidden = bar_layout(app, i).hidden;
    let (mut lines, mut picks) = (Vec::new(), Vec::new());
    let mut add = |text: String, checked: bool, image: Option<std::path::PathBuf>, pick: Pick| {
        lines.push(MenuLine { cmd: PICK + picks.len() as u32, text, checked, icon: Some("app"), image, toggle: false });
        picks.push(pick);
    };
    for t in hidden {
        let Target::Item(n) = t else {
            add(describe(app, i, t, 0).0, false, None, Pick::Place(t));
            continue;
        };
        let Some(it) = app.items.get(n) else { continue };
        let image = app.icon_of(&it.icon_key).cloned();
        for w in &it.windows {
            let title = app.tracker.tasks.iter().find(|t| t.hwnd == *w).map(|t| t.title.clone()).filter(|t| !t.is_empty()).unwrap_or_else(|| it.name.clone());
            add(title, *w == app.tracker.foreground, image.clone(), Pick::Window(*w));
        }
        if it.windows.is_empty() {
            add(it.name.clone(), false, image, Pick::Item(it.key.clone()));
        }
    }
    (lines, picks)
}

/// How high the dock's top edge swells under the pointer (device-independent pixels).
const SWELL: f32 = 9.0;

/// The dock's liquid shape now: at rest, or swollen up where the pointer's weight is.
pub fn dock_shape(b: &crate::ui::Bar) -> crate::liquid::Shape {
    let s = b.screen.scale;
    let mut shape = crate::liquid::Shape::new(b.room as f32, b.w as f32, b.h as f32, DOCK_R * s, s, true);
    // In half pixels and whole columns: the maps are made again only when the swell moved.
    shape.swell = (b.swell * 2.0).round() / 2.0;
    shape.at = b.warp_at.0.round();
    shape
}

/// Moves the pointer's weight on dock `i` one step: the thick spot follows the pointer on a
/// spring (it lags, overshoots and wobbles when the pointer stops), the top edge swells up over
/// it (more while it moves fast, pushed in while a button is held), and it all fades in and out.
/// Sets `app.animating` while anything still moves.
pub fn step_weight(app: &mut App, i: usize) {
    let pressed = app.press.is_some_and(|(b, _, _)| b == i);
    let t = crate::now();
    let b = &mut app.bars[i];
    let s = b.screen.scale;
    // After a rest, the first step is one frame long, not the whole rest.
    let dt = if t - b.weight_t > 100.0 { 16.0 } else { (t - b.weight_t).max(0.0) as f32 };
    b.weight_t = t;
    if let Some(p) = b.pointer
        && b.weight_on <= 0.01
    {
        b.warp_at = p;
        b.warp_v = (0.0, 0.0);
    }
    let goal = b.pointer.unwrap_or(b.warp_at);
    let rest = match b.pointer {
        Some(_) if pressed => -3.0 * s,
        Some(_) => SWELL * s,
        None => 0.0,
    };
    // Springs, stepped in 4 ms slices (stiffness and damping per ms).
    let mut left = dt;
    while left > 0.0 {
        let d = left.min(4.0);
        left -= d;
        b.warp_v.0 += (0.00035 * (goal.0 - b.warp_at.0) - 0.026 * b.warp_v.0) * d;
        b.warp_v.1 += (0.00035 * (goal.1 - b.warp_at.1) - 0.026 * b.warp_v.1) * d;
        b.warp_at.0 += b.warp_v.0 * d;
        b.warp_at.1 += b.warp_v.1 * d;
        // Dragged fast, the liquid heaps up higher behind the pointer.
        let heap = if b.pointer.is_some() && !pressed { (b.warp_v.0.abs() * 6.0 * s).min(7.0 * s) } else { 0.0 };
        b.swell_v += (0.0009 * (rest + heap - b.swell) - 0.02 * b.swell_v) * d;
        b.swell += b.swell_v * d;
    }
    let on = if b.pointer.is_some() { 1.0 } else { 0.0 };
    b.weight_on += (on - b.weight_on) * (1.0 - (-dt / 90.0).exp());
    let still = (goal.0 - b.warp_at.0).abs() < 0.3 && (goal.1 - b.warp_at.1).abs() < 0.3 && b.warp_v.0.abs() + b.warp_v.1.abs() < 0.003;
    let settled = (b.swell - rest).abs() < 0.05 && b.swell_v.abs() < 0.001;
    if (b.weight_on - on).abs() < 0.01 && still && settled {
        b.weight_on = on;
        b.swell = rest;
        b.swell_v = 0.0;
    } else {
        app.animating = true;
    }
}

pub fn draw_bar(app: &mut App, i: usize) {
    let s = app.scale(i);
    let b = &app.bars[i];
    let room = b.room as f32;
    let (w, h) = (b.w as f32, b.h as f32);
    // The glass under everything: live (what is behind the dock) or from the wallpaper.
    match b.behind.as_ref().filter(|x| x.has_frame) {
        Some(live) => {
            let (x, y) = ((b.x - live.band.left) as f32, (b.y + b.slide_y - b.room - live.band.top) as f32);
            let outline = dock_shape(b).outline();
            let look = Look { blur: 2.5 * s, saturation: 1.7, keep: 0.74, lift: 0.04, scale: crate::liquid::bend_scale(s), fringe: 0.16 };
            let pressed = app.press.is_some_and(|(p, _, _)| p == i);
            let warp = Warp { x: b.warp_at.0.clamp(DOCK_R * s, (w - DOCK_R * s).max(DOCK_R * s)), y: room + h * 0.5, rx: 54.0 * s, ry: h * 0.7, mag: if pressed { 1.34 } else { 1.22 }, on: b.weight_on };
            if let Err(e) = app.gfx.draw_glass(live, x, y, &outline, &look, &format!("bend:{i}"), &format!("light:{i}"), Some(warp)) {
                crate::log(&format!("live glass draw: {e}"));
            }
        }
        None => {
            app.gfx.raw(&format!("liquid:{i}"), Rect::new(0.0, room, w, h), 1.0);
        }
    }
    step_magnify(app, i);
    let l = bar_layout(app, i);
    let m = metrics(app);
    let round = (m.radius - m.gap).max(6.0) * s;
    let pressed = app.press.filter(|(b, _, _)| *b == i).map(|(_, sp, _)| sp);
    for p in &l.places {
        // The buttons sit in the dock, below the room its glass swells into.
        let r = Rect::new(p.rect.x, p.rect.y + room, p.rect.w, p.rect.h);
        let spot = spot_of(p.target);
        let active = match p.target {
            Target::Item(n) => app.active_window(n).is_some(),
            Target::Start => app.launcher.open,
            Target::Chevron => app.popup.kind == Some(PopupKind::Overflow),
            Target::Clock => matches!(app.popup.kind, Some(PopupKind::Calendar { .. })),
            // Only the button whose page is open.
            Target::Net | Target::Volume | Target::Battery | Target::Media | Target::Control => app.popup.kind.as_ref().is_some_and(PopupKind::page) && app.page_spot == spot,
            _ => false,
        };
        let hovered = spot.is_some_and(|sp| app.hover == Some((i, sp)));
        let bg = if spot.is_some() && pressed == spot {
            Some(paint::pressed())
        } else if hovered {
            Some(paint::hover())
        } else {
            active.then_some(paint::active())
        };
        if let Some(c) = bg {
            app.gfx.fill(r, c, round);
        }
        if matches!(p.target, Target::Item(n) if app.drag.is_some() && app.items.get(n).and_then(|it| it.pin) == app.drag) {
            app.gfx.stroke(r.inset(0.5 * s), paint::tone(Fill::None, 0.35), round, 1.0 * s);
        }
        let on = match bg {
            None => Fill::None,
            Some(_) if hovered && pressed != spot => Fill::Hover,
            Some(_) => Fill::Active,
        };
        draw_target(app, i, p, r, l.hidden.as_slice(), on, s);
        // The keyboard's or a controller's focus ring.
        if i == 0 && spot.is_some() && app.pad == spot {
            app.gfx.stroke(r.inset(1.0 * s), paint::tone(Fill::None, 0.92), round - 1.0 * s, 2.0 * s);
        }
    }
    let elements = bar_elements(app, i, &l).into_iter().map(|(_, e)| e).collect();
    uia::publish(app.bars[i].hwnd, "Taskbar", elements);
}

/// An app's button: its icon (and label), and what its state says about it.
fn draw_item(app: &mut App, n: usize, r: Rect, label: bool, st: &ButtonState, on: Fill, s: f32) {
    let Some(it) = app.items.get(n).cloned() else { return };
    let m = metrics(app);
    let slot = Rect::new(r.x, r.y, (m.button * s).min(r.w), r.h);
    // Magnified while the pointer is near: grows and lifts a little.
    let zoom = app.mag.get(n).copied().unwrap_or(1.0);
    let ir = centered(Rect::new(slot.x, slot.y - 2.0 * s - (zoom - 1.0) * 6.0 * s, slot.w, slot.h), m.icon * s * zoom);
    let drawn = match app.icon_of(&it.icon_key).cloned() {
        // Decoded once at the largest it is drawn (magnified, at this screen's scale: from
        // the 256 px icons, sharp on 4K screens too), not again at each step of the zoom.
        Some(path) => {
            let most = (m.icon * s * 1.22).ceil();
            app.gfx.image_sized(&path, ir, (most, most), Fit::Contain, 0.0, 1.0).is_some()
        }
        None => false,
    };
    if !drawn {
        draw_icon(app, "app", ir, paint::dim(on), s);
    }
    if label {
        app.gfx.text(&it.name, slot.right(), r.y + (r.h - 16.0 * s) / 2.0, r.right() - slot.right() - m.gap * s, m.label_text * s, 400, paint::text(on), Align::Left, 1, 0.0);
    }
    match &st.badge {
        Badge::None => {}
        Badge::Picture(key) => {
            let side = m.icon * s * 0.6;
            app.gfx.raw(key, Rect::new(ir.right() - side * 0.7, ir.bottom() - side * 0.7, side, side), 1.0);
        }
        Badge::Dot => {
            let side = 8.0 * s;
            app.gfx.fill(Rect::new(ir.right() - side * 0.6, ir.y - side * 0.4, side, side), paint::attention(on), side / 2.0);
        }
    }
    // Along the bottom: how far the app's work is, or its windows.
    let y = r.bottom() - 4.0 * s;
    let bar = |x: f32, w: f32, c: Color, app: &mut App| app.gfx.fill(Rect::new(x, y, w, 3.0 * s), c, 1.5 * s);
    let track = Rect::new(r.x + 6.0 * s, y, r.w - 12.0 * s, 3.0 * s);
    let filled = |f: f32, c: Color, app: &mut App| {
        bar(track.x, track.w, paint::tone(on, 0.2), app);
        bar(track.x, (track.w * f.clamp(0.0, 1.0)).max(3.0 * s), c, app);
    };
    match st.progress {
        Progress::Normal(f) => return filled(f, paint::text(on), app),
        Progress::Paused(f) => return filled(f, paint::attention(on), app),
        Progress::Error(f) => return filled(f, paint::error(on), app),
        Progress::Busy => {
            bar(track.x, track.w, paint::tone(on, 0.2), app);
            // A third of the track, going back and forth.
            let t = ((crate::now() / 900.0) % 2.0) as f32;
            bar(track.x + track.w * 2.0 / 3.0 * (1.0 - (t - 1.0).abs()), track.w / 3.0, paint::text(on), app);
            app.animating = true;
            return;
        }
        Progress::None => {}
    }
    if st.windows == 0 {
        return;
    }
    let (w, c) = match (st.attention, st.active) {
        (true, _) => (14.0, paint::attention(on)),
        (_, true) => (14.0, paint::text(on)),
        _ => (4.0, paint::tone(on, 0.6)),
    };
    // A group has a second dot after its mark.
    let group = if st.windows > 1 { 6.0 } else { 0.0 };
    let x = slot.x + (slot.w - (w + group) * s) / 2.0;
    bar(x, w * s, c, app);
    if st.windows > 1 {
        bar(x + (w + 2.0) * s, 4.0 * s, c.alpha(0.7), app);
    }
}

fn draw_target(app: &mut App, bar: usize, place: &layout::Place, r: Rect, hidden: &[Target], on: Fill, s: f32) {
    let m = metrics(app);
    // The line icons: beside the apps, and in the notification area.
    let (glyph, small) = (m.icon * s * 0.83, m.icon * s * 0.75);
    match place.target {
        Target::Start => {
            // The start button sits on its own small pane of lighter glass.
            let tile = r.inset(2.0 * s);
            app.gfx.glass_gradient(tile, 12.0 * s, &[(0.0, paint::sheen(0.16)), (1.0, paint::sheen(0.07))], None);
            app.gfx.glass_gradient(tile.inset(0.5), 11.5 * s, &[(0.0, paint::sheen(0.30)), (1.0, paint::sheen(0.06))], Some(1.0));
            draw_icon(app, "grid", centered(r, glyph), paint::text(on), s);
        }
        Target::TaskView => draw_icon(app, "taskview", centered(r, glyph), paint::text(on), s),
        Target::Control => draw_icon(app, "toggles", centered(r, small), paint::text(on), s),
        Target::Sofa => {
            draw_icon(app, "sofa", centered(r, glyph), paint::text(on), s);
            // Open: the same dot as an open app's.
            if !app.sofa_windows.is_empty() {
                let dot = Rect::new(r.x + r.w / 2.0 - 3.0 * s, r.bottom() - 4.0 * s, 6.0 * s, 3.0 * s);
                app.gfx.fill(dot, paint::tone(on, 0.55), 1.5 * s);
            }
        }
        Target::Item(n) => {
            let st = item_state(app, bar, n);
            draw_item(app, n, r, place.label, &st, on, s);
        }
        Target::More => {
            // Three dots; amber when an app behind them asks for attention.
            let asks = hidden.iter().any(|t| matches!(t, Target::Item(n) if app.flashing(*n)));
            let d = 4.0 * s;
            for k in [-1.0, 0.0, 1.0] {
                let dot = Rect::new(r.x + r.w / 2.0 - d / 2.0 + k * 7.0 * s, r.y + (r.h - d) / 2.0, d, d);
                app.gfx.fill(dot, if asks { paint::attention(on) } else { paint::text(on) }, d / 2.0);
            }
        }
        Target::Search => draw_icon(app, "search", centered(r, glyph), paint::text(on), s),
        Target::Notifications => draw_icon(app, "bell", centered(r, small), paint::text(on), s),
        Target::Input => {
            if let Some(t) = input_language() {
                app.gfx.text(&t, r.x, r.y + (r.h - 16.0 * s) / 2.0, r.w, m.label_text * s, 400, paint::text(on), Align::Center, 1, 0.0);
            }
        }
        Target::ShowDesktop => app.gfx.fill(Rect::new((r.x + r.w / 2.0).round(), r.y + r.h * 0.3, 1.0 * s.max(1.0), r.h * 0.4), paint::dim(on), 0.0),
        Target::Chevron => draw_icon(app, "chevronUp", centered(r, small), paint::text(on), s),
        Target::Tray(n) => {
            let icons: Vec<String> = app.tray.iter().filter(|t| t.promoted).map(|t| t.picture_key()).collect();
            if let Some(key) = icons.get(n) {
                app.gfx.raw(key, centered(r, m.icon * s * 2.0 / 3.0), 1.0);
            }
        }
        Target::Net => {
            let name = match app.status.net {
                Net::Wireless => "wifi",
                Net::Wired => "network",
                Net::None => "wifiOff",
            };
            draw_icon(app, name, centered(r, small), paint::text(on), s);
        }
        Target::Volume => {
            let muted = app.status.volume.is_none_or(|(v, m)| m || v == 0);
            draw_icon(app, if muted { "volumeX" } else { "sound" }, centered(r, small), paint::text(on), s);
        }
        Target::Battery => {
            let Some((pct, charging)) = app.status.battery else { return };
            let b = centered(r, small * 1.1);
            draw_icon(app, "battery", b, paint::text(on), s);
            // The level inside the outline (the outline is 16 x 10 of 24, from x 2, y 7).
            let u = b.w / 24.0;
            let inner = Rect::new(b.x + 3.5 * u, b.y + 8.5 * u, 13.0 * u * (pct as f32 / 100.0).clamp(0.08, 1.0), 7.0 * u);
            let c = if pct <= 15 && !charging { paint::attention(on) } else { paint::text(on) };
            app.gfx.fill(inner, c, 1.0 * u);
            if charging {
                draw_icon(app, "plug", Rect::new(b.right() - 6.0 * s, b.y - 2.0 * s, 9.0 * s, 9.0 * s), paint::text(on), s);
            }
        }
        Target::Clock => {
            let (time, date) = (app.status.time.clone(), app.status.date.clone());
            let mid = r.y + r.h / 2.0;
            app.gfx.text(&time, r.x, mid - 16.0 * s, r.w, CLOCK_TEXT * s, 400, paint::text(on), Align::Center, 0, 0.0);
            app.gfx.text(&date, r.x, mid, r.w, CLOCK_TEXT * s, 400, paint::dim(on), Align::Center, 0, 0.0);
        }
        Target::Media => {
            let Some(p) = app.playing.clone() else { return };
            let art = Rect::new(r.x + 4.0 * s, r.y + (r.h - 28.0 * s) / 2.0, 28.0 * s, 28.0 * s);
            let tx = if draw_art(app, p.art.as_deref(), art, 6.0 * s) { art.right() + 8.0 * s } else { r.x + 8.0 * s };
            let tw = r.right() - tx - 4.0 * s;
            let mid = r.y + r.h / 2.0;
            app.gfx.text(&p.title, tx, mid - 17.0 * s, tw, 13.0 * s, 500, paint::text(on), Align::Left, 1, 0.0);
            app.gfx.text(&p.artist, tx, mid + 1.0 * s, tw, 11.0 * s, 400, paint::dim(on), Align::Left, 1, 0.0);
        }
        Target::MediaPlay => {
            let playing = app.playing.as_ref().is_some_and(|p| p.playing);
            draw_filled(app, if playing { "pause" } else { "play" }, centered(r, 16.0 * s), paint::text(on));
        }
    }
}

/// The widest a track's title gets on the dock.
const MEDIA_TEXT_W: f32 = 150.0;
const CLOCK_TEXT: f32 = 12.0;

/// A filled icon (play, pause, skip).
pub fn draw_filled(app: &mut App, name: &'static str, r: Rect, c: Color) {
    if let Some((n, svg)) = icon(name) {
        // Filled, with the outline drawn too, so lines (a skip button's bar) show.
        app.gfx.icon(n, svg, r, c, true, 2.0);
    }
}

/// Album or video art; nothing without it (a speaker there read as a second volume button).
/// True when drawn: the text then starts after it.
pub fn draw_art(app: &mut App, art: Option<&std::path::Path>, r: Rect, radius: f32) -> bool {
    art.is_some_and(|p| app.gfx.image(p, r, Fit::Cover, radius, 1.0).is_some())
}

/// Moves each button's magnification toward its target (the hovered button most, its
/// neighbours a little), eased by time. Sets `app.animating` while anything still moves.
fn step_magnify(app: &mut App, i: usize) {
    let n = app.items.len();
    app.mag.resize(n, 1.0);
    let hovered = match app.hover {
        Some((b, Spot::Item(h))) if b == i && app.drag.is_none() => Some(h),
        _ => None,
    };
    let t = crate::now();
    // After a rest, the first step is one frame long, not the whole rest.
    let dt = if t - app.mag_at > 100.0 { 16.0 } else { (t - app.mag_at).max(0.0) as f32 };
    app.mag_at = t;
    let k = 1.0 - (-dt / 45.0).exp();
    let mut moving = false;
    for (j, m) in app.mag.iter_mut().enumerate() {
        let target = match hovered {
            Some(h) if h == j => 1.22,
            Some(h) if h.abs_diff(j) == 1 => 1.07,
            _ => 1.0,
        };
        *m += (target - *m) * k;
        if (target - *m).abs() > 0.004 {
            moving = true;
        } else {
            *m = target;
        }
    }
    app.animating |= moving;
}

/// The launcher's or a pop-up's liquid glass, from the live picture behind the dock on its
/// screen: the same glass as the dock's, frostier so text on it reads. `at`: the window on the
/// screen (x, y, w, h). False while there is no picture of what is behind it yet (the system's
/// blur under the window shows meanwhile).
fn panel_glass(app: &mut App, key: &str, at: (i32, i32, i32, i32), radius: f32, s: f32) -> bool {
    let (x, y, w, h) = at;
    let (cx, cy) = (x + w / 2, y + h / 2);
    let Some(i) = app.bars.iter().position(|b| {
        let a = b.screen.area;
        cx >= a.left && cx < a.right && cy >= a.top && cy < a.bottom
    }) else {
        return false;
    };
    let Some(band) = app.bars[i].behind.as_ref().filter(|b| b.has_frame && b.fresh).map(|b| b.band) else { return false };
    if w <= 0 || h <= 0 || x < band.left || y < band.top || x + w > band.right || y + h > band.bottom {
        return false;
    }
    let shape = crate::liquid::Shape::new(0.0, w as f32, h as f32, radius, s, false);
    let (bend, light) = (format!("bend:{key}"), format!("light:{key}"));
    if app.gfx.raw_size(&bend) != Some((w as u32, h as u32)) {
        let (bm, lm) = crate::liquid::glass_maps(w as usize, h as usize, &shape, s, crate::liquid::bend_scale(s));
        app.gfx.put_raw(&bend, w as u32, h as u32, &bm);
        app.gfx.put_raw(&light, w as u32, h as u32, &lm);
    }
    let look = Look { blur: 9.0 * s, saturation: 1.5, keep: 0.52, lift: 0.03, scale: crate::liquid::bend_scale(s), fringe: 0.12 };
    let Some(live) = app.bars[i].behind.as_ref() else { return false };
    match app.gfx.draw_glass(live, (x - band.left) as f32, (y - band.top) as f32, &shape.outline(), &look, &bend, &light, None) {
        Ok(()) => true,
        Err(e) => {
            crate::log(&format!("panel glass draw: {e}"));
            false
        }
    }
}

// ---------- Launcher ----------

const SEARCH_TOP: f32 = 20.0;
const SEARCH_H: f32 = 46.0;
const LIST_TOP: f32 = 82.0;
const FOOTER_H: f32 = 56.0;

pub fn list_height(l: &Launcher, s: f32) -> f32 {
    l.h as f32 - (LIST_TOP + FOOTER_H) * s
}

/// Where row `r` sits in the list (from the list's top, before scrolling).
pub fn row_span(l: &Launcher, r: usize, s: f32) -> (f32, f32) {
    let mut y = 0.0;
    for n in 0..=r.min(l.rows.len()) {
        if l.sections.iter().any(|(at, _)| *at == n) {
            y += size::HEADER_H * s;
        }
        if n == r {
            return (y, y + size::ROW_H * s);
        }
        y += size::ROW_H * s;
    }
    (y, y + size::ROW_H * s)
}

pub fn content_height(l: &Launcher, s: f32) -> f32 {
    row_span(l, l.rows.len().saturating_sub(1), s).1 + 8.0 * s
}

pub fn draw_launcher(app: &mut App) {
    let s = app.launcher.scale;
    let (w, h) = (app.launcher.w as f32, app.launcher.h as f32);
    let l = &app.launcher;
    let at = (l.x, l.y, l.w, l.h);
    if !panel_glass(app, "launcher", at, PANEL_R * s, s) {
        glass_surface(app, w, h, PANEL_R * s, s);
    }
    let mut hits: Vec<(LSpot, Rect)> = Vec::new();
    // The search field, with the cursor in it.
    let field = Rect::new(20.0 * s, SEARCH_TOP * s, w - 40.0 * s, SEARCH_H * s);
    app.gfx.fill(field, paint::tone(Fill::None, 0.08), 14.0 * s);
    app.gfx.glass_gradient(field.inset(0.5), 13.5 * s, &[(0.0, paint::sheen(0.05)), (1.0, paint::sheen(0.18))], Some(1.0));
    draw_icon(app, "search", Rect::new(field.x + 14.0 * s, field.y + (field.h - 18.0 * s) / 2.0, 18.0 * s, 18.0 * s), paint::dim(Fill::None), s);
    let tx = field.x + 44.0 * s;
    let ty = field.y + (field.h - 20.0 * s) / 2.0;
    let q = app.launcher.query.clone();
    if q.is_empty() {
        app.gfx.text("Search apps, settings and files", tx, ty, field.w - 60.0 * s, 15.0 * s, 400, paint::faint(Fill::None), Align::Left, 0, 0.0);
    } else {
        app.gfx.text(&q, tx, ty, field.w - 60.0 * s, 15.0 * s, 400, paint::text(Fill::None), Align::Left, 0, 0.0);
    }
    let cw = if q.is_empty() { 0.0 } else { app.gfx.measure(&q, 15.0 * s, 400).0 };
    app.gfx.fill(Rect::new((tx + cw + 1.0 * s).min(field.right() - 16.0 * s), field.y + 13.0 * s, 1.5 * s, field.h - 26.0 * s), paint::text(Fill::None), 0.0);
    // The rows.
    let list = Rect::new(12.0 * s, LIST_TOP * s, w - 24.0 * s, list_height(&app.launcher, s));
    app.gfx.clip(list);
    let scroll = app.launcher.scroll;
    let rows = app.launcher.rows.clone();
    let sections = app.launcher.sections.clone();
    let searching = !q.trim().is_empty();
    for (n, row) in rows.iter().enumerate() {
        let (top, bottom) = row_span(&app.launcher, n, s);
        if bottom - scroll < 0.0 {
            continue;
        }
        if top - scroll > list.h {
            break;
        }
        if let Some((_, title)) = sections.iter().find(|(at, _)| *at == n) {
            app.gfx.text(title, list.x + 12.0 * s, list.y + top - scroll - size::HEADER_H * s + 8.0 * s, list.w, 12.0 * s, 600, paint::faint(Fill::None), Align::Left, 0, 0.0);
        }
        let r = Rect::new(list.x, list.y + top - scroll, list.w, bottom - top);
        hits.push((LSpot::Row(n), r));
        let mut on = Fill::None;
        if n == app.launcher.sel && (searching || app.launcher.hover.is_none()) {
            app.gfx.fill(r, paint::selected(), 8.0 * s);
            on = Fill::Active;
        } else if app.launcher.hover == Some(LSpot::Row(n)) {
            app.gfx.fill(r, paint::hover(), 8.0 * s);
            on = Fill::Hover;
        }
        let ir = Rect::new(r.x + 10.0 * s, r.y + (r.h - 26.0 * s) / 2.0, 26.0 * s, 26.0 * s);
        let png = row.entry.and_then(|e| app.entries.get(e)).and_then(|e| e.icon.clone());
        let drawn = match png {
            Some(p) => app.gfx.image(&p, ir, Fit::Contain, 0.0, 1.0).is_some(),
            None => false,
        };
        if !drawn {
            draw_icon(app, row.glyph, centered(ir, 20.0 * s), paint::dim(on), s);
        }
        let label_w = if searching { 90.0 * s } else { 0.0 };
        app.gfx.text(&row.name, ir.right() + 12.0 * s, r.y + (r.h - 18.0 * s) / 2.0, r.w - 70.0 * s - label_w, 14.0 * s, 400, paint::text(on), Align::Left, 0, 0.0);
        if searching {
            app.gfx.text(row.kind.label(), r.right() - label_w - 12.0 * s, r.y + (r.h - 16.0 * s) / 2.0, label_w, 12.0 * s, 400, paint::faint(on), Align::Right, 0, 0.0);
        }
    }
    if rows.is_empty() && !app.entries.is_empty() {
        app.gfx.text("Nothing found", list.x, list.y + 24.0 * s, list.w, 14.0 * s, 400, paint::dim(Fill::None), Align::Center, 0, 0.0);
    } else if app.entries.is_empty() && !searching {
        app.gfx.text("Reading the Start menu…", list.x, list.y + 24.0 * s, list.w, 14.0 * s, 400, paint::dim(Fill::None), Align::Center, 0, 0.0);
    }
    app.gfx.unclip();
    // The footer: Settings and Power, Windows' own.
    let fy = h - FOOTER_H * s;
    app.gfx.fill(Rect::new(0.0, fy, w, 1.0), paint::line(), 0.0);
    let b = 36.0 * s;
    let power = Rect::new(w - 20.0 * s - b, fy + (FOOTER_H * s - b) / 2.0, b, b);
    if app.launcher.hover == Some(LSpot::Power) {
        app.gfx.fill(power, paint::hover(), 8.0 * s);
    }
    draw_icon(app, "shutdown", centered(power, 18.0 * s), paint::text(Fill::None), s);
    hits.push((LSpot::Power, power));
    app.launcher.hits = hits;
}

// ---------- Pop-ups ----------

/// The most room a pop-up has on its dock's screen: what `ui.rs` keeps clear around it is left
/// out, so it can always be placed whole.
fn popup_room(app: &App, s: f32) -> (f32, f32) {
    let Some(b) = app.bars.get(app.popup.bar).or(app.bars.first()) else { return (f32::MAX, f32::MAX) };
    let a = area(&b.screen.area);
    let dock = layout::frame(a, b.screen.scale, Edge::Bottom, &metrics(app), 0.0).reserve;
    ((a.w - 18.0 * s.max(1.0)).max(1.0).floor(), (a.h - dock - 20.0 * s.max(1.0)).max(1.0).floor())
}

const LIST_W: f32 = 340.0;
const LIST_ROW: f32 = 36.0;

fn preview_card(s: f32) -> (f32, f32) {
    (size::THUMB_W * s + 16.0 * s, size::THUMB_H * s + 50.0 * s)
}

thread_local! {
    /// The first row in view of a list or menu too long for the screen, and which app's list it
    /// was scrolled in (0: a menu's).
    static SCROLL: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

/// The rows of the open pop-up in view, with the keyboard's row brought into it.
fn rows_in_view(heights: &[f32], owner: usize, want: Option<usize>, room: f32) -> std::ops::Range<usize> {
    let (of, first) = SCROLL.get();
    let v = layout::rows_in_view(heights, if of == owner { first } else { 0 }, want, room);
    SCROLL.set((owner, v.start));
    v
}

/// The wheel over the pop-up (`delta`: 120 a notch, up is positive): scrolls a long list or menu.
#[allow(dead_code)] // Called in main.rs once wired.
pub fn scroll_popup(app: &mut App, delta: i32) {
    let (of, first) = SCROLL.get();
    let rows = (delta.unsigned_abs() as usize * 3).div_ceil(120);
    SCROLL.set((of, if delta > 0 { first.saturating_sub(rows) } else { first.saturating_add(rows) }));
    // (Else the row under the pointer would be brought back into view.)
    app.popup.hover = None;
    app.popup.dirty = true;
}

/// Where a scrolled list is, at its right edge; nothing when all of it shows.
fn draw_scroll_mark(app: &mut App, v: &std::ops::Range<usize>, n: usize, w: f32, h: f32, s: f32) {
    if v.len() < n {
        let (top, tall) = (6.0 * s, h - 12.0 * s);
        app.gfx.fill(Rect::new(w - 5.0 * s, top + tall * v.start as f32 / n as f32, 3.0 * s, tall * v.len() as f32 / n as f32), paint::faint(Fill::None), 1.5 * s);
    }
}

/// A pop-up's size in pixels: never more than its screen has room for.
pub fn popup_size(app: &mut App, kind: &PopupKind, s: f32) -> (f32, f32) {
    let room = popup_room(app, s);
    let (w, h) = wanted_size(app, kind, room, s);
    (w.min(room.0), h.min(room.1))
}

fn wanted_size(app: &mut App, kind: &PopupKind, room: (f32, f32), s: f32) -> (f32, f32) {
    match kind {
        PopupKind::Label(t) => {
            let (tw, _) = app.gfx.measure(t, 13.0 * s, 400);
            ((tw + 26.0 * s).min(480.0 * s), 32.0 * s)
        }
        PopupKind::Previews { windows, .. } => {
            let (n, card) = (windows.len().max(1), preview_card(s));
            if layout::as_strip(n, card, 8.0 * s, room) {
                return (n as f32 * card.0 + 8.0 * s, card.1);
            }
            let v = layout::rows_in_view(&vec![LIST_ROW * s; n], 0, None, room.1 - 8.0 * s);
            (LIST_W * s, v.len() as f32 * LIST_ROW * s + 8.0 * s)
        }
        PopupKind::Overflow => {
            // The hidden icons, five to a row, or more when that would be too tall.
            let n = app.tray.iter().filter(|t| !t.promoted).count().max(1);
            let rows = (((room.1 - 16.0 * s) / (36.0 * s)) as usize).max(1);
            let cols = n.div_ceil(rows).max(n.min(5));
            (cols as f32 * 36.0 * s + 16.0 * s, n.div_ceil(cols) as f32 * 36.0 * s + 16.0 * s)
        }
        PopupKind::Network => crate::panels::network_size(app, s),
        PopupKind::Dock => crate::panels::dock_size(s),
        PopupKind::Menu => menu_size(app, room.1, s),
        PopupKind::Control => crate::panels::control_size(app, s),
        PopupKind::Calendar { .. } => crate::panels::calendar_size(s),
        PopupKind::Sound => crate::panels::sound_size(app, s),
        PopupKind::Power { back } => crate::panels::power_size(*back, s),
    }
}

/// The pop-up closes: unregisters its live window thumbnails and forgets its scrolling.
pub fn drop_thumbnails(p: &mut Popup) {
    SCROLL.set((0, 0));
    place_thumbnails(p, &[]);
}

pub fn draw_popup(app: &mut App) {
    let Some(kind) = app.popup.kind.clone() else { return };
    let s = app.popup.scale;
    let (w, h) = (app.popup.w as f32, app.popup.h as f32);
    let p = &app.popup;
    let at = (p.x, p.y, p.w, p.h);
    if !panel_glass(app, "popup", at, POPUP_R * s, s) {
        glass_surface(app, w, h, POPUP_R * s, s);
    }
    let mut hits: Vec<(PopupSpot, Rect)> = Vec::new();
    // The windows whose live pictures show (none in any other pop-up).
    let mut places: Vec<(isize, Rect)> = Vec::new();
    match &kind {
        PopupKind::Label(t) => {
            app.gfx.text(t, 13.0 * s, (h - 17.0 * s) / 2.0, w - 26.0 * s, 13.0 * s, 400, paint::text(Fill::None), Align::Center, 0, 0.0);
        }
        PopupKind::Previews { windows, item } => {
            let icon_path = app.items.get(*item).and_then(|it| app.icon_of(&it.icon_key).cloned());
            let card = preview_card(s);
            let strip = layout::as_strip(windows.len(), card, 8.0 * s, popup_room(app, s));
            let hover = match app.popup.hover {
                Some(PopupSpot::Window(m) | PopupSpot::Close(m)) => Some(m),
                _ => None,
            };
            let row = if strip { 0.0 } else { LIST_ROW * s };
            let v = if strip { 0..windows.len() } else { rows_in_view(&vec![row; windows.len()], item + 1, hover, h - 8.0 * s) };
            for (at, n) in v.clone().enumerate() {
                let (hwnd, title) = &windows[n];
                let r = if strip { Rect::new(4.0 * s + at as f32 * card.0, 4.0 * s, card.0, h - 8.0 * s) } else { Rect::new(4.0 * s, 4.0 * s + at as f32 * row, w - 12.0 * s, row) };
                hits.push((PopupSpot::Window(n), r));
                let hovered = hover == Some(n);
                let on = if hovered { Fill::Hover } else { Fill::None };
                if hovered {
                    app.gfx.fill(r, paint::hover(), 8.0 * s);
                }
                let mut tx = r.x + 10.0 * s;
                if let Some(p) = &icon_path {
                    app.gfx.image(p, Rect::new(tx, r.y + 9.0 * s, 16.0 * s, 16.0 * s), Fit::Contain, 0.0, 1.0);
                    tx += 22.0 * s;
                }
                app.gfx.text(title, tx, r.y + 9.0 * s, r.right() - tx - 34.0 * s, 12.0 * s, 400, paint::text(on), Align::Left, 1, 0.0);
                if hovered {
                    let close = Rect::new(r.right() - 30.0 * s, r.y + 4.0 * s, 26.0 * s, 26.0 * s);
                    if app.popup.hover == Some(PopupSpot::Close(n)) {
                        app.gfx.fill(close, paint::close(), 6.0 * s);
                    }
                    draw_icon(app, "close", centered(close, 14.0 * s), paint::text(on), s);
                    hits.insert(0, (PopupSpot::Close(n), close));
                }
                if strip {
                    places.push((*hwnd, Rect::new(r.x + 8.0 * s, r.y + 34.0 * s, size::THUMB_W * s, size::THUMB_H * s)));
                }
            }
            draw_scroll_mark(app, &v, windows.len(), w, h, s);
        }
        PopupKind::Overflow => {
            let hidden: Vec<String> = app.tray.iter().filter(|t| !t.promoted).map(|t| t.picture_key()).collect();
            let cols = (((w - 16.0 * s) / (36.0 * s)).round() as usize).max(1);
            for (n, key) in hidden.iter().enumerate() {
                let r = Rect::new(8.0 * s + (n % cols) as f32 * 36.0 * s, 8.0 * s + (n / cols) as f32 * 36.0 * s, 36.0 * s, 36.0 * s);
                if app.popup.hover == Some(PopupSpot::Tray(n)) {
                    app.gfx.fill(r.inset(2.0 * s), paint::hover(), 6.0 * s);
                }
                app.gfx.raw(key, centered(r, 16.0 * s), 1.0);
                hits.push((PopupSpot::Tray(n), r));
            }
        }
        PopupKind::Network => crate::panels::draw_network(app, w, s, &mut hits),
        PopupKind::Dock => crate::panels::draw_dock(app, w, s, &mut hits),
        PopupKind::Menu => draw_menu(app, w, h, s, &mut hits),
        PopupKind::Control => crate::panels::draw_control(app, w, s, &mut hits),
        PopupKind::Calendar { month } => crate::panels::draw_calendar(app, *month, w, h, s, &mut hits),
        PopupKind::Sound => crate::panels::draw_sound(app, w, s, &mut hits),
        PopupKind::Power { back } => crate::panels::draw_power(app, *back, w, s, &mut hits),
    }
    app.popup.hits = hits;
    place_thumbnails(&mut app.popup, &places);
    let elements = popup_elements(app).into_iter().map(|(_, e)| e).collect();
    let name = match kind {
        PopupKind::Previews { .. } => "Windows",
        PopupKind::Overflow => "Hidden icons",
        PopupKind::Menu => "Menu",
        _ => "",
    };
    uia::publish(app.popup.hwnd, name, elements);
}

/// The pop-up's rows as assistive programs see them: previews, hidden icons and menus. (Not the
/// panels: Windows' own take their place.)
fn popup_elements(app: &App) -> Vec<(PopupSpot, Element)> {
    let p = &app.popup;
    let mut out: Vec<(PopupSpot, Element)> = Vec::new();
    for (spot, r) in &p.hits {
        let (key, name, status, role) = match (&p.kind, *spot) {
            (Some(PopupKind::Previews { windows, .. }), PopupSpot::Window(n) | PopupSpot::Close(n)) => {
                let Some((hwnd, title)) = windows.get(n) else { continue };
                if *spot == PopupSpot::Close(n) {
                    (format!("close:{hwnd}"), format!("Close {title}"), "", Role::Button)
                } else {
                    (format!("window:{hwnd}"), title.clone(), if *hwnd == app.tracker.foreground { "active" } else { "" }, Role::ListItem)
                }
            }
            (Some(PopupKind::Overflow), PopupSpot::Tray(n)) => {
                let Some(t) = app.tray.iter().filter(|t| !t.promoted).nth(n) else { continue };
                (format!("tray:{}:{}", t.owner, t.uid), tray_name(t), "", Role::Button)
            }
            (Some(PopupKind::Menu), PopupSpot::Menu(n)) => {
                let Some(l) = app.menu.get(n) else { continue };
                let state = match (l.toggle, l.checked) {
                    (true, true) => "on",
                    (true, false) => "off",
                    (false, true) => "checked",
                    (false, false) => "",
                };
                (format!("menu:{n}:{}", l.text), l.text.clone(), state, Role::MenuItem)
            }
            _ => continue,
        };
        let name = if status.is_empty() { name } else { format!("{name}, {status}") };
        let rect = Rect::new(p.x as f32 + r.x, p.y as f32 + r.y, r.w, r.h);
        out.push((*spot, Element { id: free_id(&key, out.iter().map(|(_, e)| e.id)), name, status: status.to_owned(), role, rect, focused: role == Role::MenuItem && p.hover == Some(*spot) }));
    }
    out
}

/// The place in the pop-up an assistive program means (`uia::WM_UIA`'s id).
#[allow(dead_code)] // Called in main.rs once wired.
pub fn popup_spot_by_id(app: &App, id: i32) -> Option<PopupSpot> {
    popup_elements(app).into_iter().find(|(_, e)| e.id == id).map(|(s, _)| s)
}

// ---------- Menus ----------

const MENU_PAD: f32 = 6.0;
const MENU_ROW: f32 = 34.0;
const MENU_SEP: f32 = 9.0;
const MENU_HEAD: f32 = 28.0;
/// From a row's left edge to its text: the room for an icon or a check mark.
const MENU_TEXT_X: f32 = 40.0;

fn menu_row_h(l: &crate::ui::MenuLine) -> f32 {
    match (l.cmd, l.text.is_empty()) {
        (0, true) => MENU_SEP,
        (0, false) => MENU_HEAD,
        _ => MENU_ROW,
    }
}

fn menu_size(app: &mut App, room: f32, s: f32) -> (f32, f32) {
    let lines = app.menu.clone();
    let mut tw: f32 = 0.0;
    let heights: Vec<f32> = lines.iter().map(|l| menu_row_h(l) * s).collect();
    let v = layout::rows_in_view(&heights, 0, None, room - 2.0 * MENU_PAD * s);
    let h = 2.0 * MENU_PAD * s + heights[v].iter().sum::<f32>();
    for l in &lines {
        if !l.text.is_empty() {
            tw = tw.max(app.gfx.measure(&l.text, 13.0 * s, 400).0 / s);
        }
    }
    let switch = if lines.iter().any(|l| l.toggle) { 44.0 } else { 0.0 };
    let w = (MENU_PAD + MENU_TEXT_X + tw + 24.0 + switch + MENU_PAD).clamp(200.0, 400.0);
    (w * s, h)
}

/// A menu: rows with an icon (or a check mark) and text, headings and separators.
fn draw_menu(app: &mut App, w: f32, tall: f32, s: f32, hits: &mut Vec<(PopupSpot, Rect)>) {
    let lines = app.menu.clone();
    let mut y = MENU_PAD * s;
    let x = MENU_PAD * s;
    let rw = w - 2.0 * MENU_PAD * s;
    let heights: Vec<f32> = lines.iter().map(|l| menu_row_h(l) * s).collect();
    let at = match app.popup.hover {
        Some(PopupSpot::Menu(n)) => Some(n),
        _ => None,
    };
    let v = rows_in_view(&heights, 0, at, tall - 2.0 * MENU_PAD * s);
    draw_scroll_mark(app, &v, lines.len(), w, tall, s);
    for (n, l) in lines.iter().enumerate().skip(v.start).take(v.len()) {
        let h = menu_row_h(l) * s;
        if l.cmd == 0 {
            if l.text.is_empty() {
                app.gfx.fill(Rect::new(x + 8.0 * s, y + h / 2.0, rw - 16.0 * s, 1.0), paint::line(), 0.0);
            } else {
                app.gfx.text(&l.text, x + 12.0 * s, y + 10.0 * s, rw - 24.0 * s, 11.5 * s, 500, paint::dim(Fill::None), Align::Left, 1, 0.0);
            }
            y += h;
            continue;
        }
        let r = Rect::new(x, y, rw, h);
        let on = if at == Some(n) { Fill::Hover } else { Fill::None };
        if at == Some(n) {
            app.gfx.fill(r, paint::hover(), 7.0 * s);
        }
        let slot = Rect::new(x + 12.0 * s, y + (h - 16.0 * s) / 2.0, 16.0 * s, 16.0 * s);
        let drawn = match &l.image {
            Some(img) => app.gfx.image(img, slot, Fit::Contain, 0.0, 1.0).is_some(),
            None => false,
        };
        if !drawn {
            match (l.icon, l.checked && !l.toggle) {
                (_, true) => draw_icon(app, "check", slot, paint::text(on), s),
                (Some(name), false) => draw_icon(app, name, slot, paint::dim(on), s),
                (None, false) => {}
            }
        }
        let room = if l.toggle { 44.0 * s } else { 0.0 };
        app.gfx.text(&l.text, x + MENU_TEXT_X * s, y + (h - 17.0 * s) / 2.0, rw - MENU_TEXT_X * s - 12.0 * s - room, 13.0 * s, 400, paint::text(on), Align::Left, 1, 0.0);
        if l.toggle {
            crate::panels::draw_switch(app, r.right() - 10.0 * s, y + h / 2.0, l.checked, false, s * 0.85);
        }
        hits.push((PopupSpot::Menu(n), r));
        y += h;
    }
}

/// Live previews of windows, drawn by DWM into the pop-up, each fitted into its place. Kept by
/// window: a preview that stays is not registered again, and one that can't be registered leaves
/// its own place empty instead of showing the next window's picture there.
/// (`Popup::thumbs` holds pairs: a window's handle, then its thumbnail's, 0 when it has none.)
fn place_thumbnails(p: &mut Popup, places: &[(isize, Rect)]) {
    let mut had: Vec<(isize, isize)> = p.thumbs.as_chunks::<2>().0.iter().map(|c| (c[0], c[1])).collect();
    p.thumbs.clear();
    for (hwnd, r) in places {
        let kept = had.iter().position(|(w, _)| w == hwnd).map(|at| had.swap_remove(at).1);
        // SAFETY: registers a thumbnail of another window into our own.
        let t = kept.unwrap_or_else(|| unsafe { DwmRegisterThumbnail(p.hwnd, HWND(*hwnd as *mut _)) }.unwrap_or(0));
        if t == 0 {
            p.thumbs.extend([*hwnd, 0]);
            continue;
        }
        // SAFETY: asks DWM about a thumbnail we registered.
        let src = unsafe { DwmQueryThumbnailSourceSize(t) }.unwrap_or_default();
        let (sw, sh) = (src.cx.max(1) as f32, src.cy.max(1) as f32);
        let k = (r.w / sw).min(r.h / sh);
        let (dw, dh) = (sw * k, sh * k);
        let d = RECT { left: (r.x + (r.w - dw) / 2.0) as i32, top: (r.y + (r.h - dh) / 2.0) as i32, right: (r.x + (r.w + dw) / 2.0) as i32, bottom: (r.y + (r.h + dh) / 2.0) as i32 };
        let props = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY, rcDestination: d, opacity: 255, fVisible: TRUE, fSourceClientAreaOnly: FALSE, ..Default::default() };
        // SAFETY: updates our own thumbnail.
        if unsafe { DwmUpdateThumbnailProperties(t, &props) }.is_ok() {
            p.thumbs.extend([*hwnd, t]);
        } else {
            p.thumbs.extend([*hwnd, 0]);
            had.push((*hwnd, t));
        }
    }
    for (_, t) in had.into_iter().filter(|(_, t)| *t != 0) {
        // SAFETY: a thumbnail Glassbar registered, not used after this.
        unsafe {
            let _ = DwmUnregisterThumbnail(t);
        }
    }
}

/// Makes a window glass (dock, launcher, pop-up).
pub fn glass(hwnd: HWND, small: bool) {
    glass::make_glass(hwnd, TINT, small);
}
