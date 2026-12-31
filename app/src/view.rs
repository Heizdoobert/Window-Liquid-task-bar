//! Drawing: the dock, the launcher and the pop-ups, over their glass (`liquid.rs`; the launcher
//! also has the acrylic of `glass.rs`). One accent (amber) marks state only: a window asking for attention. Lucide line
//! icons at 1.5 px, Figtree for text.

use crate::draw::{Align, Color, Fit, Rect, battery_level, line_stroke};
use crate::glass;
use liquid_look::{frame, sprites};
use crate::icons::icon;
use crate::logic::clock_room;
use crate::liquid::Shape;
use crate::layout::{self, Badge, ButtonState, Edge, ItemIn, Layout, MENU_PAD, MENU_ROW, MENU_SEP, Metrics, Progress, Target};
use crate::status::Net;
use crate::taskgroup::ButtonId;
use crate::traydata::TrayId;
use crate::ui::{App, Launcher, LSpot, MenuLine, MenuOn, Popup, PopupKind, PopupSpot, Spot, size};
use crate::uia::{self, Element, Role};
use paint::Fill;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;

/// Every icon drawn (checked against `assets/icons.js` by a test).
#[cfg_attr(not(test), allow(dead_code))]
pub const ICONS_USED: &[&str] = &["grid", "taskview", "sofa", "chevronUp", "wifi", "wifiOff", "network", "sound", "volumeX", "battery", "plug", "search", "settings", "shutdown", "app", "close", "calculator", "arrowRight", "file", "globe", "folder", "terminal", "trash", "bluetooth", "sun", "scissors", "play", "pause", "skipBack", "skipForward", "chevronLeft", "chevronRight", "check", "headphones", "tv", "speaker", "bell", "lock", "user", "sleep", "restart", "pin", "pinOff", "shield", "folderOpen", "plus", "activity", "monitor", "toggles", "dock", "quit", "file"];

/// The launcher's corner radius (device-independent pixels): its corners are DWM's (8 px at 96
/// dpi), so the drawn rim follows them. Pop-ups draw their own (the theme's `radius.flyout`), the
/// dock's is in `metrics`.
pub const PANEL_R: f32 = 8.0;

/// The pop-up's wallpaper or solid glass picture, in `gfx`.
pub const POPUP_GLASS: &str = "glass:popup";

/// Over the glass: a soft sheen falling from the top, and a rim of light that is brightest along
/// the top edge, as on a curved pane. Nothing in high contrast.
fn glass_surface(app: &mut App, r: Rect, radius: f32, s: f32) {
    if crate::liquid::style().high_contrast() {
        return;
    }
    app.gfx.glass_gradient(r, radius, &[(0.0, paint::sheen(0.10)), (0.45, paint::sheen(0.025)), (1.0, paint::sheen(0.04))], None);
    let rim = r.inset(0.5 * s.max(1.0));
    app.gfx.glass_gradient(rim, radius - 0.5, &[(0.0, paint::sheen(0.50)), (0.35, paint::sheen(0.16)), (0.8, paint::sheen(0.08)), (1.0, paint::sheen(0.22))], Some(1.0 * s.max(1.0)));
}

/// Every colour the dock, the launcher and the pop-ups draw with, by what it is for and what it
/// is drawn on, from the look in force (`liquid::style`).
pub mod paint {
    use crate::draw::Color;
    use crate::liquid::style;
    pub use liquid_look::style::Fill;

    pub fn text(on: Fill) -> Color {
        style().text(on).into()
    }
    pub fn dim(on: Fill) -> Color {
        style().text_dim(on).into()
    }
    /// A thin separating line.
    pub fn line() -> Color {
        tone(Fill::None, 0.12)
    }
    /// The text's colour at another strength: marks, tracks, soft cards.
    pub fn tone(on: Fill, strength: f32) -> Color {
        text(on).alpha(strength)
    }
    /// Text and marks on a solid patch of the text's colour (a switched-on tile, today's date).
    pub fn ink(strength: f32) -> Color {
        Color::from(style().palette().tint.color).alpha(strength)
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
        style().palette().hover.into()
    }
    /// The active window's button, a pressed one, a selected row.
    pub fn active() -> Color {
        style().palette().active.into()
    }

    /// A window asking for attention, an app's work paused, a low battery.
    pub fn attention(on: Fill) -> Color {
        style().paused(on).into()
    }
    /// An app's work stopped on an error.
    pub fn error(on: Fill) -> Color {
        style().error(on).into()
    }
    /// The light edge of the frame's plates: its parchment, half way to white.
    pub fn light(strength: f32) -> Color {
        let Color(r, g, b, _) = Color::from(style().palette().tint.color);
        Color((r + 1.0) / 2.0, (g + 1.0) / 2.0, (b + 1.0) / 2.0, strength)
    }
    /// Behind a close button under the pointer.
    pub fn close() -> Color {
        Color(0.77, 0.17, 0.11, 0.9)
    }
}

pub fn draw_icon(app: &mut App, name: &'static str, r: Rect, c: Color, s: f32) {
    if let Some((n, svg)) = icon(name) {
        app.gfx.icon(n, svg, r, c, false, line_stroke(r.w.min(r.h), s));
    }
}

pub fn centered(r: Rect, side: f32) -> Rect {
    Rect::new(r.x + (r.w - side) / 2.0, r.y + (r.h - side) / 2.0, side, side)
}

// ---------- Dock ----------

/// The dock's measures, from the theme and the settings' `size` and `docked`.
pub fn metrics(app: &App) -> Metrics {
    let c = app.store.config();
    let m = Metrics::from_theme(app.themes.current(), c.size, c.docked);
    let plain = crate::liquid::style().high_contrast();
    let frame = c.wood_frame && !plain;
    // (The frame's posts stand where the end art would.)
    Metrics { art: m.art && !plain && !frame, frame, ..m }
}

/// The screen edge the docks are on.
pub fn edge(app: &App) -> Edge {
    app.store.config().edge.into()
}

/// Where a dock and its windows go on a screen.
pub fn bar_frame(app: &App, screen: &glass::Screen) -> layout::Frame {
    layout::frame(area(&screen.area), screen.scale, edge(app), &metrics(app), (size::ROOM * screen.scale).round())
}

/// What `ui.rs` calls a place on the dock.
pub fn spot_of(t: Target) -> Spot {
    match t {
        Target::Start => Spot::Launcher,
        Target::TaskView => Spot::TaskView,
        Target::Sofa => Spot::Sofa,
        Target::Item(n) => Spot::Item(n),
        Target::Media => Spot::Media,
        Target::MediaPlay => Spot::MediaPlay,
        Target::Chevron => Spot::Chevron,
        Target::Tray(id) => Spot::Tray(id),
        Target::Net => Spot::Net,
        Target::Volume => Spot::Volume,
        Target::Battery => Spot::Battery,
        Target::Control => Spot::Control,
        Target::Clock => Spot::Clock,
        Target::Search => Spot::Search,
        Target::More => Spot::More,
        Target::Input => Spot::Input,
        Target::Notifications => Spot::Notifications,
        Target::ShowDesktop => Spot::ShowDesktop,
    }
}

/// Where everything on dock `i` goes, left to right.
pub fn bar_layout(app: &mut App, i: usize) -> Layout {
    let s = app.scale(i);
    let m = metrics(app);
    let labels = app.store.flag("taskbarLabels");
    let dock = app.dock(i);
    let names: Vec<String> = dock.clone().map(|n| if labels { app.caption(n) } else { String::new() }).collect();
    let items: Vec<ItemIn> = dock.clone().zip(&names).map(|(n, name)| ItemIn { label: if labels { app.gfx.measure(name, m.label_text * s, 400).0 } else { 0.0 }, active: app.active_window(n).is_some() }).collect();

    // What is playing: art and title, then play/pause.
    let mut extras = Vec::new();
    if let Some(p) = app.playing.clone() {
        let tw = app.gfx.measure(&p.title, 13.0 * s, 600).0.max(app.gfx.measure(&p.artist, 12.0 * s, 400).0).min(MEDIA_TEXT_W * s);
        extras.push((Target::Media, (tw + (4.0 + 28.0 + 8.0 + 4.0) * s).ceil()));
        extras.push((Target::MediaPlay, (m.small * s).round()));
    }
    with_input(app, i, &items, &extras, layout::layout).unwrap_or_default().items_from(dock.start)
}

/// How many app buttons dock `i` has room for (`layout::app_room`).
pub fn app_room(app: &mut App, i: usize) -> usize {
    with_input(app, i, &[], &[], layout::app_room).unwrap_or(0)
}

/// Dock `i` as the layout takes it, with these apps and media buttons. None without that dock.
fn with_input<R>(app: &mut App, i: usize, items: &[ItemIn], extras: &[(Target, f32)], f: impl FnOnce(&layout::Input) -> R) -> Option<R> {
    let s = app.scale(i);
    let (m, edge) = (metrics(app), edge(app));
    let bar = app.bars.get(i).map(|b| bar_frame(app, &b.screen).bar)?;
    let small = (m.small * s).round();

    let mut start = vec![Target::Start, Target::Search, Target::TaskView];
    if app.sofa.is_some() {
        start.push(Target::Sofa);
    }

    let (time, date) = (app.status.time.clone(), app.status.date.clone());
    let clock = app.gfx.measure(&clock_room(&time), TIME_TEXT * s, 600).0.max(app.gfx.measure(&date, DATE_TEXT * s, 400).0) + 16.0 * s;
    let mut end: Vec<(Target, f32)> = Vec::new();
    if input_language(app).is_some() {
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

    let tray: Vec<TrayId> = app.tray.iter().filter(|t| t.promoted).map(|t| t.id()).collect();
    Some(f(&layout::Input { w: bar.w, h: bar.h, scale: s, edge, metrics: m, start: &start, items, extras, tray: &tray, tray_hidden: app.tray.len() > tray.len(), end: &end }))
}

pub fn area(r: &RECT) -> Rect {
    Rect::new(r.left as f32, r.top as f32, (r.right - r.left) as f32, (r.bottom - r.top) as f32)
}

/// What the arrow's menu on dock `i` lists, in the tray's order (`layout::overflow`).
pub fn overflow_icons(app: &mut App, i: usize) -> Vec<TrayId> {
    let shown = bar_layout(app, i).tray;
    layout::overflow(app.tray.iter().map(|t| (t.id(), t.promoted)), shown)
}

/// Lays out dock `i`: where a click means each button (`Bar::hits`, which reach past the dock to
/// the screen's edge), and the dock's size in pixels.
pub fn layout_bar(app: &mut App, i: usize) -> (i32, i32) {
    let l = bar_layout(app, i);
    app.bars[i].hits = l.places.iter().map(|p| (spot_of(p.target), p.hit)).collect();
    let bar = bar_frame(app, &app.bars[i].screen).bar;
    (bar.w as i32, bar.h as i32)
}

/// The keyboard's language as the taskbar shows it ("ENG"), for the window in front; None with
/// one keyboard layout only.
pub fn input_language(app: &App) -> Option<String> {
    app.status.input.clone()
}

/// All an app's button shows.
pub fn item_state(app: &App, bar: usize, n: usize) -> ButtonState {
    let (progress, badge) = app.items.get(n).map_or_else(Default::default, |it| app.badges.of(&it.windows));
    ButtonState {
        windows: app.items.get(n).map_or(0, |it| it.windows.len()),
        active: app.active_window(n).is_some(),
        attention: app.flashing(n),
        focused: bar == 0 && app.pad == Some(Spot::Item(n)),
        progress,
        badge,
    }
}

/// What a place on the dock is called, and its state, both in words.
fn describe(app: &App, bar: usize, t: Target, hidden: usize) -> (String, String) {
    let (name, state) = match t {
        Target::Start => ("Start", String::new()),
        Target::Search => ("Search", String::new()),
        Target::TaskView => ("Task view", String::new()),
        Target::Sofa => ("Sofa", if app.sofa_windows.is_empty() { String::new() } else { "open".into() }),
        Target::Item(n) => return (app.caption(n), item_state(app, bar, n).words()),
        Target::More => ("More", format!("{hidden} hidden")),
        Target::Media => ("Now playing", app.playing.as_ref().map(|p| if p.artist.is_empty() { p.title.clone() } else { format!("{}, {}", p.title, p.artist) }).unwrap_or_default()),
        Target::MediaPlay => (if app.playing.as_ref().is_some_and(|p| p.playing) { "Pause" } else { "Play" }, String::new()),
        Target::Chevron => ("Show hidden icons", String::new()),
        Target::Tray(id) => return (app.tray_icon(id).map(tray_name).unwrap_or_default(), String::new()),
        Target::Input => ("Input language", input_language(app).unwrap_or_default()),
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
            Target::Item(n) => app.items.get(n).zip(app.id_of(n)).map(|(it, id)| id.key(&it.icon_key)).unwrap_or_default(),
            t => format!("{t:?}"),
        };
        let (name, status) = describe(app, i, p.target, l.hidden.len());
        let name = if status.is_empty() { name } else { format!("{name}, {status}") };
        let rect = Rect::new(b.x as f32 + p.rect.x, (b.y + b.slide_y) as f32 + p.rect.y, p.rect.w, p.rect.h);
        let focused = i == 0 && app.pad == Some(spot_of(p.target));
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
pub fn target_by_id(app: &mut App, i: usize, id: i32) -> Option<Target> {
    let l = bar_layout(app, i);
    bar_elements(app, i, &l).into_iter().find(|(_, e)| e.id == id).map(|(t, _)| t)
}

/// What a row of the `More` menu stands for: by window handle and id, as the dock may change
/// while the menu is open.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    Window(isize),
    /// A pinned app that is not running.
    Item(ButtonId),
    Place(Target),
}

/// The `More` menu's first command; row `n` of the picks is `PICK + n`.
pub const PICK: u32 = 2000;

/// The menu of what did not fit on dock `i`: every window by its title, pinned apps that are not
/// running, and the buttons that gave way.
pub fn more_menu(app: &mut App, i: usize) -> (Vec<MenuLine>, Vec<Pick>) {
    let hidden = bar_layout(app, i).hidden;
    let (mut lines, mut picks) = (Vec::new(), Vec::new());
    let mut add = |text: String, checked: bool, image: Option<std::path::PathBuf>, pick: Pick| {
        lines.push(MenuLine { cmd: PICK + picks.len() as u32, text, checked, icon: Some("app"), image, toggle: false, keys: "" });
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
        if it.windows.is_empty()
            && let Some(id) = app.id_of(n)
        {
            add(it.name.clone(), false, image, Pick::Item(id));
        }
    }
    (lines, picks)
}

/// The dock's liquid shape, on its window's side by the screen's edge.
pub fn dock_shape(app: &App, i: usize) -> crate::liquid::Shape {
    let b = &app.bars[i];
    let (s, edge) = (b.screen.scale, edge(app));
    let shape = crate::liquid::Shape::new(edge.inset(b.room as f32), b.w as f32, b.h as f32, metrics(app).radius * s, s, true);
    crate::liquid::Shape { edge_below: edge == Edge::Top, ..shape }
}

pub fn draw_bar(app: &mut App, i: usize) {
    let s = app.scale(i);
    let b = &app.bars[i];
    let room = b.room as f32;
    let (w, h) = (b.w as f32, b.h as f32);
    let inset = edge(app).inset(room);
    let m = metrics(app);
    // The wooden frame draws with its own ink, put back when this is dropped.
    let framed = m.frame.then(|| crate::liquid::framed(app.status.moment.phase));
    // Under everything, the frame or the glass: live (what is behind the dock) or from the
    // wallpaper.
    match b.behind.as_ref().filter(|x| x.has_frame) {
        _ if m.frame => draw_frame(app, i, Rect::new(0.0, inset, w, h)),
        Some(live) => {
            let (x, y) = ((b.x - live.band.left) as f32, (b.y + b.slide_y - inset as i32 - live.band.top) as f32);
            let outline = dock_shape(app, i).outline();
            if let Err(e) = app.gfx.draw_glass(live, x, y, &outline, &format!("bend:{i}"), &format!("light:{i}")) {
                crate::log(&format!("live glass draw: {e}"));
            }
        }
        None => {
            app.gfx.raw(&format!("liquid:{i}"), Rect::new(0.0, 0.0, w, room + h), 1.0);
        }
    }
    let l = bar_layout(app, i);
    if let Some(art) = l.art {
        draw_art_ends(app, art, inset);
    }
    draw_shelf(app, i, &l, inset);
    draw_shelf_target(app, i, inset);
    let round = m.button_radius * s;
    let pressed = app.press.filter(|(b, _, _)| *b == i).map(|(_, sp, _)| sp);
    for p in &l.places {
        // The buttons sit in the dock, past any of the room for its shadow that is above it.
        let mut r = Rect::new(p.rect.x, p.rect.y + inset, p.rect.w, p.rect.h);
        if m.frame {
            // Marks, backgrounds and text stay on the parchment, between the rails.
            let rail = (sprites::cell(h) * frame::RAIL) as f32;
            let top = r.y.max(inset + rail);
            (r.y, r.h) = (top, r.bottom().min(inset + h - rail) - top);
        }
        let spot = spot_of(p.target);
        let active = match p.target {
            Target::Item(n) => app.active_window(n).is_some(),
            Target::Start => app.launcher.open,
            Target::Chevron => app.popup.kind == Some(PopupKind::Overflow),
            Target::More => matches!(app.menu_on, Some(MenuOn::More(_))) && app.popup.bar == i,
            Target::Clock => matches!(app.popup.kind, Some(PopupKind::Calendar { .. })),
            // Only the button whose page is open.
            Target::Net | Target::Volume | Target::Battery | Target::Media | Target::Control => app.popup.kind.as_ref().is_some_and(PopupKind::page) && app.page_spot == Some(spot),
            _ => false,
        };
        let hovered = app.hover == Some((i, spot));
        let bg = if pressed == Some(spot) {
            Some(paint::active())
        } else if hovered {
            Some(paint::hover())
        } else {
            active.then_some(paint::active())
        };
        let on = match bg {
            None => Fill::None,
            Some(_) if hovered && pressed != Some(spot) => Fill::Hover,
            Some(_) => Fill::Active,
        };
        if let Some(g) = frame_grid(app, i) {
            let asks = matches!(p.target, Target::Item(n) if item_state(app, i, n).attention);
            let look = match (bg, on) {
                (Some(c), Fill::Hover) => Some((c, layout::PLATE_HOVER)),
                (Some(c), _) => Some((c, layout::PLATE_ACTIVE)),
                (None, _) => asks.then(|| (paint::attention(Fill::None).alpha(layout::PLATE_AMBER), layout::PLATE_ATTENTION)),
            };
            if let Some((face, (dark, light))) = look {
                let [mid, top, left, bottom, right] = layout::plate(g.snap(r), g.k as f32);
                let (dark, light) = (paint::tone(Fill::None, dark), paint::light(light));
                for (part, colour) in [(mid, face), (top, dark), (left, dark), (bottom, light), (right, light)] {
                    app.gfx.fill(part, colour, 0.0);
                }
            }
        } else if let Some(c) = bg {
            app.gfx.fill(r, c, round);
        }
        if matches!(p.target, Target::Item(n) if app.drag.as_ref().is_some_and(|(bar, id)| *bar == i && app.id_of(n).as_ref() == Some(id))) {
            app.gfx.stroke(r.inset(0.5 * s), paint::tone(Fill::None, 0.35), round, 1.0 * s);
        }
        draw_target(app, i, p, r, l.hidden.as_slice(), on, s);
        // The keyboard's or a controller's focus ring.
        if i == 0 && app.pad == Some(spot) {
            app.gfx.stroke(r.inset(1.0 * s), paint::tone(Fill::None, 0.92), round - 1.0 * s, 2.0 * s);
        }
    }
    drop(framed);
    let elements = bar_elements(app, i, &l).into_iter().map(|(_, e)| e).chain(shelf_elements(app, i, &l).into_iter().map(|(_, e)| e)).collect();
    uia::publish(app.bars[i].hwnd, "Taskbar", elements);
}

/// The frame's cell grid on dock `i`; None while the frame is off.
fn frame_grid(app: &App, i: usize) -> Option<layout::Grid> {
    let b = app.bars.get(i).filter(|_| metrics(app).frame)?;
    Some(layout::Grid { w: b.w as u32, h: b.h as u32, k: sprites::cell(b.h as f32), top: edge(app).inset(b.room as f32) })
}

/// A mark of `n` cells by two, then `more` two by two after a cell's gap: in the middle of
/// `slot`, a cell clear of the bottom rail.
fn draw_cells(app: &mut App, g: layout::Grid, slot: Rect, n: u32, c: Color, more: bool) {
    let k = g.k as f32;
    let all = (n + if more { 3 } else { 0 }) as f32 * k;
    let (x, y) = (g.x(slot.x + (slot.w - all) / 2.0), g.y(slot.bottom() - 3.0 * k));
    app.gfx.fill(Rect::new(x, y, n as f32 * k, 2.0 * k), c, 0.0);
    if more {
        app.gfx.fill(Rect::new(x + (n + 1) as f32 * k, y, 2.0 * k, 2.0 * k), c.alpha(0.7), 0.0);
    }
}

/// What `layout::shelf` needs of dock `i`, and each item's name: the items as `config.toml`
/// has them, the dock's size, its cell and what the frame's posts take.
struct ShelfInput {
    names: Vec<&'static str>,
    items: Vec<(u32, (u32, u32))>,
    w: f32,
    h: f32,
    k: u32,
    ends: f32,
}

fn shelf_input(app: &App, i: usize) -> Option<ShelfInput> {
    let b = app.bars.get(i)?;
    let (w, h) = (b.w as f32, b.h as f32);
    let k = sprites::cell(h);
    // The frame's posts are taken; its bottom rail is where the items stand.
    let ends = if metrics(app).frame { (k * frame::POST) as f32 } else { 0.0 };
    // What is being dragged stands nowhere: the others are as letting go would leave them.
    let all = &app.store.config().shelf_items;
    let lifted = app.shelf_drag.as_ref().filter(|d| d.lifted()).map(|d| layout::shelf_without(all, d.name, d.from));
    let (names, items) = lifted
        .as_ref()
        .unwrap_or(all)
        .iter()
        .filter_map(|(name, at)| {
            let name = sprites::SHELF.iter().find(|s| s.0 == name)?.0;
            Some((name, (*at, sprites::shelf_cells(name)?)))
        })
        .unzip();
    Some(ShelfInput { names, items, w, h, k, ends })
}

/// The shelf's items with room on dock `i`, laid out as `l`: the name and where it stands
/// (dock pixels). None when the shelf is off or in high contrast.
pub fn shelf_spots(app: &App, i: usize, l: &Layout) -> Vec<(&'static str, Rect)> {
    let Some(s) = shelf_input(app, i).filter(|_| shelf_on(app)) else { return Vec::new() };
    layout::shelf(l, &s.items, s.w, s.h, s.k, s.ends).into_iter().map(|(n, r)| (s.names[n], r)).collect()
}

fn shelf_on(app: &App) -> bool {
    app.store.config().shelf && !crate::liquid::style().high_contrast()
}

/// The item standing at `x`, `y` of dock `i` (dock pixels): its name and place.
pub fn shelf_entry(app: &App, i: usize, l: &Layout, x: f32, y: f32) -> Option<(&'static str, u32)> {
    let s = shelf_input(app, i).filter(|_| shelf_on(app))?;
    let spots = layout::shelf(l, &s.items, s.w, s.h, s.k, s.ends);
    let (n, _) = spots.into_iter().find(|(_, r)| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())?;
    Some((s.names[n], s.items[n].0))
}

/// Where a dragged `name` with its middle at `x` of dock `i` would stand: the place for
/// `shelf_items` and the rect. None when it is taken, or the shelf is off or full.
pub fn shelf_drop(app: &App, i: usize, l: &Layout, name: &str, x: f32) -> Option<(u32, Rect)> {
    let s = shelf_input(app, i).filter(|s| shelf_on(app) && s.items.len() < crate::config::SHELF_MAX)?;
    let size = sprites::shelf_cells(name)?;
    layout::shelf_target(l, &s.items, size, x - (size.0 * s.k) as f32 / 2.0, s.w, s.h, s.k, s.ends)
}

/// The dashed outline where letting go puts the dragged item, a cell of its sprites wide.
fn draw_shelf_target(app: &mut App, i: usize, inset: f32) {
    let Some((_, _, r)) = app.shelf_drag.as_ref().and_then(|d| d.target).filter(|t| t.0 == i) else { return };
    let cell = app.bars.get(i).map_or(1, |b| sprites::cell(b.h as f32)) as f32;
    let colour = Color::hex(0xffe27a);
    let (top, bottom) = (r.y + inset, r.bottom() + inset - cell);
    // Dashes of two cells, one cell apart.
    let dashes = |length: f32| (0..(length / (3.0 * cell)).ceil() as u32).map(move |n| (n as f32 * 3.0 * cell, (2.0 * cell).min(length - n as f32 * 3.0 * cell)));
    for (at, len) in dashes(r.w) {
        for y in [top, bottom] {
            app.gfx.fill(Rect::new(r.x + at, y, len, cell), colour, 0.0);
        }
    }
    for (at, len) in dashes(r.h) {
        for x in [r.x, r.right() - cell] {
            app.gfx.fill(Rect::new(x, top + at, cell, len), colour, 0.0);
        }
    }
}

/// Where a `name` added to the shelf would stand on dock `i`, laid out as `l`: the first place
/// from the left with room. None when there is none, or the list is full.
pub fn shelf_room(app: &App, i: usize, l: &Layout, name: &str) -> Option<u32> {
    let s = shelf_input(app, i).filter(|_| app.store.config().shelf_items.len() < crate::config::SHELF_MAX)?;
    layout::shelf_free(l, &s.items, sprites::shelf_cells(name)?, s.w, s.h, s.k, s.ends)
}

/// The sprite shelf item `name` shows now: the hour's, unless a click changed it.
fn form<'a>(app: &App, name: &'a str) -> &'a str {
    layout::shelf_form(name, app.status.moment.phase, app.shelf_flipped.iter().any(|f| f.0 == name))
}

/// `name`'s picture now, shaded for the time of day; its greens stay summer's all year.
pub fn shelf_picture(app: &App, name: &str) -> Option<sprites::Picture> {
    sprites::picture(form(app, name), sprites::Moment { season: sprites::Season::Summer, ..app.status.moment })
}

/// The shelf's items that a click changes, as assistive programs see them on dock `i`.
fn shelf_elements(app: &App, i: usize, l: &Layout) -> Vec<(&'static str, Element)> {
    let Some(b) = app.bars.get(i) else { return Vec::new() };
    let mut out: Vec<(&'static str, Element)> = Vec::new();
    for (name, r) in shelf_spots(app, i, l) {
        let (label, status) = match (name, form(app, name)) {
            ("cat", "catsleep") => ("Cat", "asleep"),
            ("cat", _) => ("Cat", "awake"),
            ("lantern", "lantern_on") => ("Lantern", "lit"),
            ("lantern", _) => ("Lantern", "unlit"),
            _ => continue,
        };
        let id = free_id(&format!("shelf:{name}"), out.iter().map(|(_, e)| e.id));
        let rect = Rect::new(b.x as f32 + r.x, (b.y + b.slide_y) as f32 + r.y, r.w, r.h);
        out.push((name, Element { id, name: format!("{label}, {status}"), status: status.into(), role: Role::Button, rect, focused: false }));
    }
    out
}

/// The shelf item on dock `i` an assistive program means.
pub fn shelf_by_id(app: &mut App, i: usize, id: i32) -> Option<&'static str> {
    let l = bar_layout(app, i);
    shelf_elements(app, i, &l).into_iter().find(|(_, e)| e.id == id).map(|(n, _)| n)
}

/// A shelf item's picture at the moment, `k` pixels to a cell, standing in the middle of the
/// foot of `r` (which fits it).
pub fn draw_shelf_item(app: &mut App, name: &str, k: u32, r: Rect, opacity: f32) {
    let key = format!("shelf:{name}:{k}:{:?}:{}", app.status.moment.phase, form(app, name));
    // Gone after the graphics were made again, or with the last moment.
    if !app.gfx.has_raw(&key) {
        let Some(p) = shelf_picture(app, name) else { return };
        app.gfx.put_raw(&key, p.w * k, p.h * k, &sprites::enlarge(&p, k));
    }
    let Some((w, h)) = app.gfx.raw_size(&key) else { return };
    let (w, h) = (w as f32, h as f32);
    app.gfx.raw(&key, Rect::new((r.x + (r.w - w) / 2.0).round(), r.bottom() - h, w, h), opacity);
}

/// The shelf: each item on the glass bar stands on a little wooden ledge; on the frame its
/// bottom rail is the ledge.
fn draw_shelf(app: &mut App, i: usize, l: &Layout, inset: f32) {
    let spots = shelf_spots(app, i, l);
    let Some(b) = app.bars.get(i) else { return };
    let (w, k) = (b.w as f32, sprites::cell(b.h as f32));
    let cell = k as f32;
    let ledges = if metrics(app).frame { &[] } else { &spots[..] };
    for (_, r) in ledges {
        // Two cells wider than the item on both sides: ledges that touch become one.
        let (from, to) = ((r.x - 2.0 * cell).max(0.0), (r.right() + 2.0 * cell).min(w));
        for (row, colour) in [(0.0, 0xd99a55), (1.0, 0x74431f)] {
            app.gfx.fill(Rect::new(from, r.bottom() + inset + row * cell, to - from, cell), Color::hex(colour), 0.0);
        }
    }
    for (name, r) in spots {
        draw_shelf_item(app, name, k, Rect::new(r.x, r.y + inset, r.w, r.h), 1.0);
    }
}

/// The wooden frame over the whole dock `at`, made again when the dock's size or the phase
/// changes.
fn draw_frame(app: &mut App, i: usize, at: Rect) {
    let phase = app.status.moment.phase;
    let key = format!("frame:{i}:{phase:?}");
    let (w, h) = (at.w as u32, at.h as u32);
    // (Also gone after the graphics were made again.)
    if app.gfx.raw_size(&key) != Some((w, h)) {
        app.gfx.put_raw(&key, w, h, &frame::pixels(w, h, sprites::cell(at.h), phase));
    }
    app.gfx.raw(&key, at, 1.0);
}

/// The pixel art at the dock's two ends, one picture pixel to a screen pixel.
fn draw_art_ends(app: &mut App, art: layout::Art, inset: f32) {
    use liquid_look::decor;
    let k = art.scale;
    for (side, sprite, r) in [("left", &decor::LEFT, art.left), ("right", &decor::RIGHT, art.right)] {
        // Docks on screens of other scales share the pictures, so the scale is in the name.
        let key = format!("decor:{side}:{k}");
        // Gone after the graphics were made again.
        if !app.gfx.has_raw(&key) {
            app.gfx.put_raw(&key, decor::W * k, decor::H * k, &decor::render(sprite, k));
        }
        app.gfx.raw(&key, Rect::new(r.x, r.y + inset, r.w, r.h), 1.0);
    }
}

/// An app's button: its icon (and label), and what its state says about it.
fn draw_item(app: &mut App, bar_i: usize, n: usize, r: Rect, label: bool, st: &ButtonState, on: Fill) {
    let (s, grid) = (app.scale(bar_i), frame_grid(app, bar_i));
    let Some(it) = app.items.get(n).cloned() else { return };
    let m = metrics(app);
    let slot = Rect::new(r.x, r.y, (m.button * s).min(r.w), r.h);
    let ir = centered(Rect::new(slot.x, slot.y - 2.0 * s, slot.w, slot.h), m.icon * s);
    let drawn = match app.icon_of(&it.icon_key).cloned() {
        // Dim while its program is not there.
        Some(path) => {
            let loaded = app.gfx.image(&path, ir, Fit::Contain, 0.0, if app.is_missing(n) { 0.4 } else { 1.0 }).is_some();
            if !loaded {
                app.icon_load_failed(&it.icon_key, &path);
            }
            loaded
        }
        None => false,
    };
    if !drawn {
        draw_icon(app, "app", ir, paint::dim(on), s);
    }
    if label {
        app.gfx.text(&app.caption(n), slot.right(), r.y + (r.h - 16.0 * s) / 2.0, r.right() - slot.right() - m.gap * s, m.label_text * s, 400, paint::text(on), Align::Left, 1, 0.0);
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
            // Without motion it stands still, in the middle.
            let moves = crate::glass::motion_allowed(app.gfx.software());
            let t = if moves { ((crate::now() / 900.0) % 2.0) as f32 } else { 0.5 };
            bar(track.x + track.w * 2.0 / 3.0 * (1.0 - (t - 1.0).abs()), track.w / 3.0, paint::text(on), app);
            app.animating |= moves;
            return;
        }
        Progress::None => {}
    }
    if st.windows == 0 {
        return;
    }
    if let Some(g) = grid {
        let (cells, c) = match (st.attention, st.active) {
            (true, _) => (8, paint::attention(on)),
            (_, true) => (8, paint::text(on)),
            _ => (2, paint::tone(on, 0.84)),
        };
        return draw_cells(app, g, slot, cells, c, st.windows > 1);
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
            // (Not on the frame, whose states are square cells.)
            if !m.frame {
                let tile = r.inset(2.0 * s);
                app.gfx.glass_gradient(tile, 12.0 * s, &[(0.0, paint::sheen(0.16)), (1.0, paint::sheen(0.07))], None);
                app.gfx.glass_gradient(tile.inset(0.5), 11.5 * s, &[(0.0, paint::sheen(0.30)), (1.0, paint::sheen(0.06))], Some(1.0));
            }
            draw_icon(app, "grid", centered(r, glyph), paint::text(on), s);
        }
        Target::TaskView => draw_icon(app, "taskview", centered(r, glyph), paint::text(on), s),
        Target::Control => draw_icon(app, "toggles", centered(r, small), paint::text(on), s),
        Target::Sofa => {
            draw_icon(app, "sofa", centered(r, glyph), paint::text(on), s);
            // Open: the same dot as an open app's.
            if app.sofa_windows.is_empty() {
            } else if let Some(g) = frame_grid(app, bar) {
                draw_cells(app, g, r, 2, paint::tone(on, 0.84), false);
            } else {
                let dot = Rect::new(r.x + r.w / 2.0 - 3.0 * s, r.bottom() - 4.0 * s, 6.0 * s, 3.0 * s);
                app.gfx.fill(dot, paint::tone(on, 0.55), 1.5 * s);
            }
        }
        Target::Item(n) => {
            let st = item_state(app, bar, n);
            draw_item(app, bar, n, r, place.label, &st, on);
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
            if let Some(t) = input_language(app) {
                app.gfx.text(&t, r.x, r.y + (r.h - 16.0 * s) / 2.0, r.w, m.label_text * s, 400, paint::text(on), Align::Center, 1, 0.0);
            }
        }
        Target::ShowDesktop => app.gfx.fill(Rect::new((r.x + r.w / 2.0).round(), r.y + r.h * 0.3, 1.0 * s.max(1.0), r.h * 0.4), paint::dim(on), 0.0),
        Target::Chevron => draw_icon(app, "chevronUp", centered(r, small), paint::text(on), s),
        Target::Tray(id) => {
            if let Some(key) = app.tray_icon(id).map(|t| t.picture_key()) {
                let side = m.icon * s * 2.0 / 3.0;
                // Windows' icons are white in dark mode and near black in light: a plate of the
                // frame's wood shows both, which the parchment does not.
                if let Some(g) = frame_grid(app, bar) {
                    for part in layout::plate(g.snap(centered(r, side + 8.0 * s)), g.k as f32) {
                        app.gfx.fill(part, Color::hex(frame::WOOD), 0.0);
                    }
                }
                app.gfx.raw(&key, centered(r, side), 1.0);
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
            let u = b.w / 24.0;
            let inner = battery_level(b, s, pct as f32);
            let c = if pct <= 15 && !charging { paint::attention(on) } else { paint::text(on) };
            app.gfx.fill(inner, c, 1.0 * u);
            if charging {
                draw_icon(app, "plug", Rect::new(b.right() - 6.0 * s, b.y - 2.0 * s, 9.0 * s, 9.0 * s), paint::text(on), s);
            }
        }
        Target::Clock => {
            let (time, date) = (app.status.time.clone(), app.status.date.clone());
            let mid = r.y + r.h / 2.0;
            app.gfx.text(&time, r.x, mid - 16.0 * s, r.w, TIME_TEXT * s, 600, paint::text(on), Align::Center, 0, 0.0);
            app.gfx.text(&date, r.x, mid, r.w, DATE_TEXT * s, 400, paint::dim(on), Align::Center, 0, 0.0);
        }
        Target::Media => {
            let Some(p) = app.playing.clone() else { return };
            let art = Rect::new(r.x + 4.0 * s, r.y + (r.h - 28.0 * s) / 2.0, 28.0 * s, 28.0 * s);
            let tx = if draw_art(app, p.art.as_deref(), art, 6.0 * s) { art.right() + 8.0 * s } else { r.x + 8.0 * s };
            let tw = r.right() - tx - 4.0 * s;
            let mid = r.y + r.h / 2.0;
            app.gfx.text(&p.title, tx, mid - 16.0 * s, tw, 13.0 * s, 600, paint::text(on), Align::Left, 1, 0.0);
            app.gfx.text(&p.artist, tx, mid, tw, 12.0 * s, 400, paint::dim(on), Align::Left, 1, 0.0);
        }
        Target::MediaPlay => {
            let playing = app.playing.as_ref().is_some_and(|p| p.playing);
            draw_filled(app, if playing { "pause" } else { "play" }, centered(r, 16.0 * s), paint::text(on));
        }
    }
}

/// The widest a track's title gets on the dock.
const MEDIA_TEXT_W: f32 = 150.0;
/// The clock's two lines, on the same places as a track's title and artist. Both fit between the
/// wooden frame's rails.
const TIME_TEXT: f32 = 13.0;
const DATE_TEXT: f32 = 12.0;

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

/// The dock whose screen has the point (`x`, `y`).
pub fn bar_at(app: &App, x: i32, y: i32) -> Option<usize> {
    app.bars.iter().position(|b| {
        let a = b.screen.area;
        x >= a.left && x < a.right && y >= a.top && y < a.bottom
    })
}

/// The dock whose live picture covers all of a window at `at` (x, y, w, h), and its band.
pub fn live_band(app: &App, at: (i32, i32, i32, i32)) -> Option<(usize, RECT)> {
    let (x, y, w, h) = at;
    let i = bar_at(app, x + w / 2, y + h / 2)?;
    let band = app.bars[i].behind.as_ref().filter(|b| b.has_frame && b.fresh)?.band;
    (w > 0 && h > 0 && x >= band.left && y >= band.top && x + w <= band.right && y + h <= band.bottom).then_some((i, band))
}

/// The open pop-up's pane in its window.
pub fn popup_shape(app: &App) -> Option<Shape> {
    let p = &app.popup;
    let panel = p.kind.as_ref()?.panel();
    let (dx, dy) = p.inset();
    // (Never 0, which would mean a docked bar.)
    let radius = (crate::liquid::style().theme.radius.flyout * p.scale).max(1.0);
    Some(Shape { x: dx as f32, y: dy as f32, w: p.w as f32, h: p.h as f32, radius, edge_below: false, panel })
}

/// The launcher's or a pop-up's liquid glass, from the live picture behind the dock on its
/// screen: the same glass as the dock's. `at`: the window on the
/// screen (x, y, w, h); `shape`: the pane in it. False while there is no picture of what is behind it yet (the system's
/// blur under the window shows meanwhile).
fn panel_glass(app: &mut App, key: &'static str, at: (i32, i32, i32, i32), shape: Shape, s: f32) -> bool {
    let (x, y, w, h) = at;
    let Some((i, band)) = live_band(app, at) else { return false };
    let (bend, light) = (format!("bend:{key}"), format!("light:{key}"));
    // (Two shapes can share a window's size.)
    if app.gfx.raw_size(&bend) != Some((w as u32, h as u32)) || MAPS.with_borrow(|m| m.get(key).copied()) != Some((shape, s)) {
        MAPS.with_borrow_mut(|m| m.insert(key, (shape, s)));
        let (bm, lm) = crate::liquid::glass_maps(w as usize, h as usize, &shape, s, crate::liquid::bend_scale(s));
        app.gfx.put_raw(&bend, w as u32, h as u32, &bm);
        app.gfx.put_raw(&light, w as u32, h as u32, &lm);
    }
    let Some(live) = app.bars[i].behind.as_ref() else { return false };
    match app.gfx.draw_glass(live, (x - band.left) as f32, (y - band.top) as f32, &shape.outline(), &bend, &light) {
        Ok(()) => true,
        Err(e) => {
            crate::log(&format!("panel glass draw: {e}"));
            false
        }
    }
}

thread_local! {
    /// What the launcher's and the pop-up's glass maps were last made for.
    static MAPS: RefCell<HashMap<&'static str, (Shape, f32)>> = RefCell::new(HashMap::new());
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
    if !panel_glass(app, "launcher", at, Shape::new(0.0, w, h, PANEL_R * s, s, false), s) {
        glass_surface(app, Rect::new(0.0, 0.0, w, h), PANEL_R * s, s);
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
        app.gfx.text("Search apps, settings and files", tx, ty, field.w - 60.0 * s, 15.0 * s, 400, paint::dim(Fill::None), Align::Left, 0, 0.0);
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
            app.gfx.text(title, list.x + 12.0 * s, list.y + top - scroll - size::HEADER_H * s + 8.0 * s, list.w, 12.0 * s, 600, paint::dim(Fill::None), Align::Left, 0, 0.0);
        }
        let r = Rect::new(list.x, list.y + top - scroll, list.w, bottom - top);
        hits.push((LSpot::Row(n), r));
        let mut on = Fill::None;
        if n == app.launcher.sel && (searching || app.launcher.hover.is_none()) {
            app.gfx.fill(r, paint::active(), 8.0 * s);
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
            app.gfx.text(row.kind.label(), r.right() - label_w - 12.0 * s, r.y + (r.h - 16.0 * s) / 2.0, label_w, 12.0 * s, 400, paint::dim(on), Align::Right, 0, 0.0);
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
    let dock = bar_frame(app, &b.screen).reserve;
    ((a.w - 18.0 * s.max(1.0)).max(1.0).floor(), (a.h - dock - 20.0 * s.max(1.0)).max(1.0).floor())
}

const LIST_W: f32 = 340.0;
const LIST_ROW: f32 = 36.0;

// The dock's wallpaper band (`layout::DOCK_REACH`) is worked out from these.
const _: () = assert!(layout::PREVIEW_H == size::THUMB_H + 50.0 && layout::SHADOW_ROOM == size::ROOM);

fn preview_card(s: f32) -> (f32, f32) {
    (size::THUMB_W * s + 16.0 * s, layout::PREVIEW_H * s)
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
        app.gfx.fill(Rect::new(w - 5.0 * s, top + tall * v.start as f32 / n as f32, 3.0 * s, tall * v.len() as f32 / n as f32), paint::dim(Fill::None), 1.5 * s);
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
            let n = overflow_icons(app, app.popup.bar).len().max(1);
            let rows = (((room.1 - 16.0 * s) / (36.0 * s)) as usize).max(1);
            let cols = n.div_ceil(rows).max(n.min(5));
            (cols as f32 * 36.0 * s + 16.0 * s, n.div_ceil(cols) as f32 * 36.0 * s + 16.0 * s)
        }
        PopupKind::Network => crate::panels::network_size(app, s),
        PopupKind::Dock => crate::panels::dock_size(s),
        PopupKind::Decor => crate::panels::decor_size(s),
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
    // The glass is in window pixels, around the panel; all after it in the panel's.
    let (at, (dx, dy)) = (app.popup.win, app.popup.inset());
    let (dx, dy) = (dx as f32, dy as f32);
    let Some(shape) = popup_shape(app) else { return };
    let panel = Rect::new(dx, dy, w, h);
    // Live glass; else the picture `host` made from the wallpaper; a plain tint should both fail.
    if !panel_glass(app, "popup", at, shape, s) && !app.gfx.raw(POPUP_GLASS, Rect::new(0.0, 0.0, at.2 as f32, at.3 as f32), 1.0) {
        app.gfx.fill(panel, crate::liquid::style().palette().tint.into(), shape.radius);
    }
    if shape.panel {
        glass_surface(app, panel, shape.radius, s);
    }
    app.gfx.origin(dx, dy);
    let mut hits: Vec<(PopupSpot, Rect)> = Vec::new();
    // The windows whose live pictures show (none in any other pop-up).
    let mut places: Vec<(isize, Rect)> = Vec::new();
    match &kind {
        PopupKind::Label(t) => {
            app.gfx.text(t, 13.0 * s, (h - 17.0 * s) / 2.0, w - 26.0 * s, 13.0 * s, 400, paint::text(Fill::None), Align::Center, 0, 0.0);
        }
        PopupKind::Previews { windows, item } => {
            let button = app.item(app.popup.bar, item);
            let icon_path = button.and_then(|i| app.items.get(i)).and_then(|it| app.icon_of(&it.icon_key).cloned());
            let card = preview_card(s);
            let strip = layout::as_strip(windows.len(), card, 8.0 * s, popup_room(app, s));
            let hover = match app.popup.hover {
                Some(PopupSpot::Window(m) | PopupSpot::Close(m)) => windows.iter().position(|(h, _)| *h == m),
                _ => None,
            };
            let row = if strip { 0.0 } else { LIST_ROW * s };
            let v = if strip { 0..windows.len() } else { rows_in_view(&vec![row; windows.len()], button.map_or(usize::MAX, |i| i - app.dock(app.popup.bar).start + 1), hover, h - 8.0 * s) };
            for (at, n) in v.clone().enumerate() {
                let (hwnd, title) = &windows[n];
                let r = if strip { Rect::new(4.0 * s + at as f32 * card.0, 4.0 * s, card.0, h - 8.0 * s) } else { Rect::new(4.0 * s, 4.0 * s + at as f32 * row, w - 12.0 * s, row) };
                hits.push((PopupSpot::Window(*hwnd), r));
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
                    if app.popup.hover == Some(PopupSpot::Close(*hwnd)) {
                        app.gfx.fill(close, paint::close(), 6.0 * s);
                    }
                    draw_icon(app, "close", centered(close, 14.0 * s), paint::text(on), s);
                    hits.insert(0, (PopupSpot::Close(*hwnd), close));
                }
                if strip {
                    places.push((*hwnd, Rect::new(r.x + 8.0 * s, r.y + 34.0 * s, size::THUMB_W * s, size::THUMB_H * s)));
                }
            }
            draw_scroll_mark(app, &v, windows.len(), w, h, s);
        }
        PopupKind::Overflow => {
            let hidden: Vec<(TrayId, String)> = overflow_icons(app, app.popup.bar).into_iter().filter_map(|id| app.tray_icon(id).map(|t| (id, t.picture_key()))).collect();
            let cols = (((w - 16.0 * s) / (36.0 * s)).round() as usize).max(1);
            for (n, (id, key)) in hidden.iter().enumerate() {
                let r = Rect::new(8.0 * s + (n % cols) as f32 * 36.0 * s, 8.0 * s + (n / cols) as f32 * 36.0 * s, 36.0 * s, 36.0 * s);
                if app.popup.hover == Some(PopupSpot::Tray(*id)) {
                    app.gfx.fill(r.inset(2.0 * s), paint::hover(), 6.0 * s);
                }
                app.gfx.raw(key, centered(r, 16.0 * s), 1.0);
                hits.push((PopupSpot::Tray(*id), r));
            }
        }
        PopupKind::Network => crate::panels::draw_network(app, w, s, &mut hits),
        PopupKind::Dock => crate::panels::draw_dock(app, w, s, &mut hits),
        PopupKind::Decor => crate::panels::draw_decor(app, w, s, &mut hits),
        PopupKind::Menu => draw_menu(app, w, h, s, &mut hits),
        PopupKind::Control => crate::panels::draw_control(app, w, s, &mut hits),
        PopupKind::Calendar { month } => crate::panels::draw_calendar(app, *month, w, h, s, &mut hits),
        PopupKind::Sound => crate::panels::draw_sound(app, w, s, &mut hits),
        PopupKind::Power { back } => crate::panels::draw_power(app, *back, w, s, &mut hits),
    }
    app.popup.hits = hits;
    // (DWM places them in the window.)
    places.iter_mut().for_each(|(_, r)| (r.x, r.y) = (r.x + dx, r.y + dy));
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
            (Some(PopupKind::Previews { windows, .. }), PopupSpot::Window(w) | PopupSpot::Close(w)) => {
                let Some((hwnd, title)) = windows.iter().find(|(h, _)| *h == w) else { continue };
                if *spot == PopupSpot::Close(w) {
                    (format!("close:{hwnd}"), format!("Close {title}"), "", Role::Button)
                } else {
                    (format!("window:{hwnd}"), title.clone(), if *hwnd == app.tracker.foreground { "active" } else { "" }, Role::ListItem)
                }
            }
            (Some(PopupKind::Overflow), PopupSpot::Tray(id)) => {
                let Some(t) = app.tray_icon(id) else { continue };
                (format!("{id:?}"), tray_name(t), "", Role::Button)
            }
            (Some(PopupKind::Menu), PopupSpot::Menu(n)) => {
                let Some(l) = app.menu.get(n) else { continue };
                let state = match (l.toggle, l.checked) {
                    (true, true) => "on",
                    (true, false) => "off",
                    (false, true) => "checked",
                    (false, false) => "",
                };
                let name = if l.keys.is_empty() { l.text.clone() } else { format!("{}, {}", l.text, l.keys) };
                (format!("menu:{n}:{}", l.text), name, state, Role::MenuItem)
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
pub fn popup_spot_by_id(app: &App, id: i32) -> Option<PopupSpot> {
    popup_elements(app).into_iter().find(|(_, e)| e.id == id).map(|(s, _)| s)
}

// ---------- Menus ----------

const MENU_HEAD: f32 = 28.0;
/// From a row's left edge to its text: the room for an icon or a check mark.
const MENU_TEXT_X: f32 = 40.0;
/// Between a row's text and its shortcut.
const MENU_KEYS_GAP: f32 = 24.0;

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
            let mut row = app.gfx.measure(&l.text, 13.0 * s, 400).0;
            if !l.keys.is_empty() {
                row += MENU_KEYS_GAP * s + app.gfx.measure(l.keys, 12.0 * s, 400).0;
            }
            tw = tw.max(row / s);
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
                app.gfx.text(&l.text, x + 12.0 * s, y + 10.0 * s, rw - 24.0 * s, 12.0 * s, 600, paint::dim(Fill::None), Align::Left, 1, 0.0);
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
        let mut room = if l.toggle { 44.0 * s } else { 0.0 };
        if !l.keys.is_empty() {
            let kw = app.gfx.measure(l.keys, 12.0 * s, 400).0.ceil();
            app.gfx.text(l.keys, r.right() - 12.0 * s - kw, y + (h - 16.0 * s) / 2.0, kw, 12.0 * s, 400, paint::dim(on), Align::Left, 1, 0.0);
            room = kw + MENU_KEYS_GAP * s;
        }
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
    glass::make_glass(hwnd, small);
}
