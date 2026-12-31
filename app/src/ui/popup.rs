//! What opens over the dock or the launcher: names and window previews, hidden tray icons, the
//! panels (control center, calendar, power) and the menus with their commands.

use super::*;
use crate::layout::Edge;
use crate::gfx::Play;
use liquid_look::motion::Animated;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;

/// How far from its place a pop-up starts, towards its dock (DIP): no more than the gap to the
/// dock, so the pane is never cut by its window.
const RISE: f32 = 8.0;
/// The gaps between a pop-up and its dock (DIP).
const MENU_GAP: f32 = 8.0;
const PANEL_GAP: f32 = 10.0;

/// `RISE` in pixels, rounded down as the gaps are.
fn rise_px(scale: f32) -> f32 {
    (RISE * scale).floor()
}

/// What the pop-up's window is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum PopupWindow {
    Hidden,
    Open,
    /// Fading away after `hide_popup`: still shown, but it takes no clicks. It was `kind` in the
    /// window `win`, and may be hidden from `until` (ms) on.
    Closing { kind: PopupKind, win: (i32, i32, i32, i32), until: f64 },
}

/// How a pop-up that is about to be shown comes in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Entrance {
    /// It is open already: whatever motion runs goes on.
    Keep,
    /// Fully visible and in its place at once.
    Rest,
    /// The motion, from this far open (0 to 1).
    Play(f32),
}

/// Names follow the pointer, and previews' thumbnails are drawn by Windows outside our picture:
/// neither moves.
fn moves(kind: &PopupKind) -> bool {
    !matches!(kind, PopupKind::Label(_) | PopupKind::Previews { .. })
}

/// How `kind` comes into the window `win`, which `was` in this state and `shown` this far open.
/// True: the window goes at once first, as it still shows another pop-up fading.
fn entrance(was: &PopupWindow, kind: &PopupKind, win: (i32, i32, i32, i32), shown: f32, allowed: bool) -> (bool, Entrance) {
    let motion = allowed && moves(kind);
    let from_start = if motion { Entrance::Play(0.0) } else { Entrance::Rest };
    match was {
        PopupWindow::Hidden => (false, from_start),
        PopupWindow::Open if moves(kind) => (false, Entrance::Keep),
        PopupWindow::Open => (false, Entrance::Rest),
        PopupWindow::Closing { kind: old, win: at, .. } if motion && old == kind && *at == win => (false, Entrance::Play(shown)),
        PopupWindow::Closing { .. } => (true, from_start),
    }
}

/// Whether closing `kind` moves. Not `at_once` (screens or graphics change, a screen capture), nor
/// under a program that covers the dock's screen.
fn leaves(was: &PopupWindow, kind: &PopupKind, allowed: bool, at_once: bool, covered: bool) -> bool {
    *was == PopupWindow::Open && moves(kind) && allowed && !at_once && !covered
}

/// Whether the timer that hides a closed pop-up is due. A tick left from an earlier closing comes
/// before this one's `until`.
fn gone(was: &PopupWindow, now: f64) -> bool {
    matches!(was, PopupWindow::Closing { until, .. } if now >= *until)
}

/// (opacity, pixels down) of a pop-up `shown` this far open that starts `rise` pixels down.
fn pose(shown: f32, rise: f32) -> (f32, f32) {
    (shown, (1.0 - shown) * rise)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PopupSpot {
    /// A menu's row (`menu_rows`).
    Menu(usize),
    /// The network page: a wired adapter's switch.
    Wired(usize),
    /// The network page: a Wi-Fi network.
    Wlan(usize),
    /// The dock page: a switch (`setting::…`).
    Setting(u8),
    /// The dock page: a web search engine (`WEB`, then off).
    Engine(usize),
    /// The decor page: an item of the shelf, by its place in `sprites::SHELF`.
    Item(usize),
    /// A preview, by its window: the list may change before the click.
    Window(isize),
    /// A preview's close button, by its window.
    Close(isize),
    /// A hidden notification icon: the list may change before the click.
    Tray(tray::TrayId),
    /// A button of the control center or the calendar (`tile::…`).
    Tile(u8),
    /// A slider of the control center (`slider::…`).
    Slider(u8),
    /// The calendar's previous (-1) or next (1) month.
    Month(i32),
    /// The sound page: an output to play the sound on.
    Output(usize),
    /// The sound page: an app's mute button.
    AppMute(usize),
    /// The power panel: lock, sign out, sleep, restart, shut down.
    Power(usize),
}

/// The control center's and calendar's buttons.
pub mod tile {
    pub const WIFI: u8 = 0;
    pub const BLUETOOTH: u8 = 1;
    pub const MUTE: u8 = 2;
    pub const CAPTURE: u8 = 3;
    pub const SETTINGS: u8 = 4;
    pub const POWER: u8 = 5;
    pub const PREVIOUS: u8 = 7;
    pub const PLAY: u8 = 8;
    pub const NEXT: u8 = 9;
    pub const NOTIFICATIONS: u8 = 10;
    pub const TODAY: u8 = 11;
    /// The dock and power pages' back arrow.
    pub const BACK: u8 = 14;
    /// The sound page's link to Settings' sound page.
    pub const MORE_SOUND: u8 = 15;
    /// The network page's link to Settings' network page.
    pub const MORE_NETWORK: u8 = 21;
    /// The dock page's link to Settings' taskbar page.
    pub const MORE_TASKBAR: u8 = 22;
    /// The network page's Wi-Fi switch.
    pub const WIFI_SWITCH: u8 = 23;
    /// The dock page's link to the decor page.
    pub const DECOR: u8 = 24;
}

/// The dock and decor pages' switches.
pub mod setting {
    pub const ALWAYS_SHOW: u8 = 0;
    pub const ALL_DISPLAYS: u8 = 1;
    pub const AUTOSTART: u8 = 2;
    pub const OVER_FULL_SCREEN: u8 = 3;
    pub const GARDEN: u8 = 4;
    pub const SHELF: u8 = 5;
    pub const WOOD_FRAME: u8 = 6;
}

pub mod slider {
    pub const VOLUME: u8 = 0;
    pub const BRIGHTNESS: u8 = 1;
    /// The sound page's app sliders: `APP + n` for the n-th app.
    pub const APP: u8 = 16;
}

#[derive(Clone, Debug, PartialEq)]
pub enum PopupKind {
    Label(String),
    Previews { item: ButtonId, windows: Vec<(isize, String)> },
    Overflow,
    /// Wi-Fi, Bluetooth, sound, brightness, what is playing, power.
    Control,
    /// The month (`month` months from this one), today's date and time.
    Calendar { month: i32 },
    /// The control center's second page: the outputs and each app's volume.
    Sound,
    /// Lock, sign out, sleep, restart, shut down: a page of the control center (`back`), or a
    /// panel of its own over the launcher's power button.
    Power { back: bool },
    /// The control center's network page: wired adapters and Wi-Fi networks.
    Network,
    /// The control center's dock page: the dock's few settings.
    Dock,
    /// The dock page's page of decor: its switches and the shelf's items.
    Decor,
    /// A menu (`App::menu`), drawn as glass like the panels.
    Menu,
}

impl PopupKind {
    /// A panel stays open until clicked off, not just pointed off.
    pub fn sticky(&self) -> bool {
        matches!(self, PopupKind::Control | PopupKind::Calendar { .. } | PopupKind::Sound | PopupKind::Power { .. } | PopupKind::Network | PopupKind::Dock | PopupKind::Decor | PopupKind::Menu)
    }
    /// One of the large panels: the longer tint ramp, a sheen and a rim of light.
    pub fn panel(&self) -> bool {
        self.sticky() && *self != PopupKind::Menu
    }
    /// A page of the control center (it keeps its edge by the dock when it changes size).
    pub fn page(&self) -> bool {
        matches!(self, PopupKind::Control | PopupKind::Sound | PopupKind::Power { back: true } | PopupKind::Network | PopupKind::Dock | PopupKind::Decor)
    }
    /// The name in the `perf` lines. None for names and previews, which are not timed (and hold
    /// window titles).
    pub fn perf_name(&self) -> Option<&'static str> {
        Some(match self {
            PopupKind::Label(_) | PopupKind::Previews { .. } => return None,
            PopupKind::Overflow => "overflow",
            PopupKind::Control => "control",
            PopupKind::Calendar { .. } => "calendar",
            PopupKind::Sound => "sound",
            PopupKind::Power { .. } => "power",
            PopupKind::Network => "network",
            PopupKind::Dock => "dock",
            PopupKind::Decor => "decor",
            PopupKind::Menu => "menu",
        })
    }
}

/// A pop-up's pane, its window and the scale.
pub type GlassKey = (crate::liquid::Shape, (i32, i32, i32, i32), f32);

pub struct Popup {
    pub hwnd: HWND,
    pub surface: Option<Surface>,
    pub kind: Option<PopupKind>,
    pub bar: usize,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// The window on the screen: the panel (`x`, `y`, `w`, `h`) plus the room for its shadow.
    pub win: (i32, i32, i32, i32),
    /// What the wallpaper or solid glass picture was last made for.
    pub glass_for: Option<GlassKey>,
    pub scale: f32,
    pub hits: Vec<(PopupSpot, Rect)>,
    pub hover: Option<PopupSpot>,
    /// The live previews, in pairs: a window's handle, then its thumbnail's (0: it could not be
    /// made). Only `view::place_thumbnails` changes it.
    pub thumbs: Vec<isize>,
    pub dirty: bool,
    /// The slider being dragged.
    pub slide: Option<u8>,
    pub state: PopupWindow,
    /// Our copy of how far open Windows shows it (0 to 1), to go on from the middle of a motion.
    pub shown: Animated,
    /// 1: it comes up from a dock below, -1: down from one above, 0: it only fades.
    pub from_dock: f32,
}

impl Popup {
    /// Where the panel sits in the window.
    pub fn inset(&self) -> (i32, i32) {
        (self.x - self.win.0, self.y - self.win.1)
    }
}

/// What the wheel last turned, for adding up its small steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelOn {
    Volume,
    Media,
    /// A pop-up's slider.
    Slider(u8),
}

/// What a menu was opened on.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuOn {
    Item(ButtonId),
    Bar,
    LauncherRow(usize),
    /// The dock's menu of what did not fit: what each of its rows stands for.
    More(Vec<crate::view::Pick>),
}

/// Menu command numbers.
pub mod cmd {
    pub const OPEN_NEW: u32 = 1;
    pub const PIN: u32 = 2;
    pub const CLOSE: u32 = 3;
    pub const ADMIN: u32 = 4;
    pub const LOCATION: u32 = 5;
    pub const TASK_MANAGER: u32 = 20;
    pub const TASKBAR_SETTINGS: u32 = 21;
    pub const AUTO_HIDE: u32 = 22;
    pub const ALL_DISPLAYS: u32 = 23;
    pub const AUTOSTART: u32 = 24;
    pub const WEB_BING: u32 = 25;
    pub const WEB_GOOGLE: u32 = 26;
    pub const WEB_DDG: u32 = 27;
    pub const WEB_OFF: u32 = 28;
    pub const QUIT: u32 = 29;
    /// The dock page of the control center.
    pub const DOCK_SETTINGS: u32 = 30;
    /// Show the dock over full-screen windows (videos, apps), not over games.
    pub const OVER_FULL_SCREEN: u32 = 31;
    /// Starts `liquid-mini.exe`, when it is beside our own program.
    pub const MINI_PLAYER: u32 = 32;
    /// The decor page.
    pub const DECOR: u32 = 33;

    pub const RECENT: u32 = 1000;
}

pub const WEB: [(u32, &str, &str); 3] = [
    (cmd::WEB_BING, "Bing", "https://www.bing.com/search?q=%s"),
    (cmd::WEB_GOOGLE, "Google", "https://www.google.com/search?q=%s"),
    (cmd::WEB_DDG, "DuckDuckGo", "https://duckduckgo.com/?q=%s"),
];

/// A menu line: command (0: a separator), text, a check mark, and what is drawn before the text:
/// a line icon, or a picture (an app's icon).
#[derive(Clone, Debug, PartialEq)]
pub struct MenuLine {
    pub cmd: u32,
    pub text: String,
    pub checked: bool,
    pub icon: Option<&'static str>,
    pub image: Option<PathBuf>,
    /// An on/off setting: drawn with a switch (on: `checked`).
    pub toggle: bool,
    /// The keyboard shortcut that does the same, at the row's right end (empty: none).
    pub keys: &'static str,
}

impl App {
    // ---------- Menus ----------

    /// A button's menu. Its app's recent files join it when they have been read (`jumplist_ready`).
    pub(super) fn item_menu(&mut self, bar: usize, i: usize) {
        let (Some(it), Some(id)) = (self.items.get(i), self.id_of(i)) else { return };
        let windows = self.tracker.tasks.iter().filter(|t| it.windows.contains(&t.hwnd)).filter_map(|t| t.aumid.clone());
        let entry = it.entry.and_then(|e| self.entries.get(e)).map(|e| e.app_id.clone());
        let ids = windows.chain(it.aumid.clone()).chain(entry).collect();
        self.jumplists.ask(id, ids, it.exe.clone());
        self.recent_docs.clear();
        self.show_item_menu(bar, i);
    }

    /// The recent files asked for came: the menu shows them if it is still that button's.
    pub fn jumplist_ready(&mut self) {
        let Some((id, files)) = self.jumplists.take() else { return };
        if files.is_empty() || self.popup.kind != Some(PopupKind::Menu) || self.menu_on.as_ref() != Some(&MenuOn::Item(id.clone())) {
            return;
        }
        let Some(i) = self.item(self.popup.bar, &id) else { return };
        self.recent_docs = files;
        // Drawn again in place: hiding it first (`open_menu`) would blink.
        self.popup.kind = None;
        self.show_item_menu(self.popup.bar, i);
    }

    fn show_item_menu(&mut self, bar: usize, i: usize) {
        let (Some(it), Some(id)) = (self.items.get(i).cloned(), self.id_of(i)) else { return };
        let mut m = Vec::new();
        if !self.recent_docs.is_empty() {
            m.push(line(0, "Recent"));
            for (n, file) in self.recent_docs.iter().enumerate() {
                m.push(with_icon(cmd::RECENT + n as u32, &file.name, "file"));
            }
            m.push(sep());
        }
        if self.launch_of(i).is_some() {
            let image = self.icon_of(&it.icon_key).cloned();
            m.push(MenuLine { image, ..with_icon(cmd::OPEN_NEW, &it.name, "app") });
            m.push(with_icon(cmd::ADMIN, "Run as administrator", "shield"));
        }
        if it.exe.is_some() {
            m.push(with_icon(cmd::LOCATION, "Open file location", "folderOpen"));
        }
        m.push(if it.pin.is_some() { with_icon(cmd::PIN, "Unpin from dock", "pinOff") } else { with_icon(cmd::PIN, "Pin to dock", "pin") });
        match it.windows.len() {
            0 => {}
            1 => m.extend([sep(), with_icon(cmd::CLOSE, "Close window", "close")]),
            _ => m.extend([sep(), with_icon(cmd::CLOSE, "Close all windows", "close")]),
        }
        self.show_menu(bar, Spot::Item(i), m, MenuOn::Item(id));
    }

    pub(super) fn bar_menu(&mut self, bar: usize, spot: Spot) {
        let mut m = vec![with_icon(cmd::TASK_MANAGER, "Task Manager", "activity")];
        if mini_player().is_some() {
            m.push(with_icon(cmd::MINI_PLAYER, "Mini player", "play"));
        }
        m.extend([
            sep(),
            toggle(cmd::AUTO_HIDE, "Always show the dock", "dock", !self.store.flag("autoHide")),
            with_icon(cmd::DOCK_SETTINGS, "Dock settings", "settings"),
            with_icon(cmd::DECOR, "Decor", "grid"),
            sep(),
            // The rescue key, which works when the dock does not.
            MenuLine { keys: "Ctrl+Alt+Shift+R", ..with_icon(cmd::QUIT, "Quit Glassbar", "quit") },
        ]);
        self.show_menu(bar, spot, m, MenuOn::Bar);
    }

    /// Shows a menu just off a dock spot, on the dock's inner side.
    pub(super) fn show_menu(&mut self, bar: usize, spot: Spot, m: Vec<MenuLine>, on: MenuOn) {
        let (x, mut y) = self.spot_screen(bar, spot);
        let edge = crate::view::edge(self);
        if edge == Edge::Bottom {
            y = self.bars.get(bar).map_or(y, |b| y.min(b.y + b.room));
        }
        let s = self.scale(bar);
        self.popup.bar = bar;
        self.open_menu(x, y, Some(edge), s, m, on);
    }

    /// Shows a menu: centred off a dock on `dock`'s edge (`y`: the dock's inner side), or hanging
    /// from the point (`x`, `y`) on the screen, kept on that screen. It is glass like the panels,
    /// stays until a row is picked or it is clicked off, and Start or a click on the dock puts it
    /// away.
    pub fn open_menu(&mut self, x: i32, y: i32, dock: Option<Edge>, s: f32, m: Vec<MenuLine>, on: MenuOn) {
        self.hide_popup();
        self.menu = m;
        self.menu_on = Some(on);
        crate::log(&format!("menu {:?}", self.menu.iter().map(|l| l.text.as_str()).collect::<Vec<_>>()));
        let kind = PopupKind::Menu;
        let (w, h) = crate::view::popup_size(self, &kind, s);
        let (w, h) = (w.ceil() as i32, h.ceil() as i32);
        let area = work_area_at(x, y);
        let gap = (MENU_GAP * s) as i32;
        let (mut px, mut py) = match dock {
            Some(edge) => edge.popup_at(Rect::new(x as f32, y as f32, 0.0, 0.0), x, (w, h), gap, gap, crate::view::area(&area)),
            None => (x + 2, y + 2),
        };
        if dock.is_none() && py + h > area.bottom - gap {
            py = y - h - 2;
        }
        px = logic::fit(px, area.left + gap, area.right - gap - w);
        py = logic::fit(py, area.top + gap, area.bottom - gap - h);
        self.popup.kind = Some(kind);
        self.popup.scale = s;
        self.popup.hover = None;
        (self.popup.x, self.popup.y, self.popup.w, self.popup.h) = (px, py, w, h);
        self.popup.from_dock = dock.map_or(0.0, from_dock);
        self.move_popup();
        crate::start_panel_timer(self.main);
    }

    /// The menu's rows that can be picked, in order (keyboard moves through these).
    fn menu_picks(&self) -> Vec<usize> {
        self.menu.iter().enumerate().filter(|(_, l)| l.cmd != 0).map(|(n, _)| n).collect()
    }

    /// Keys while a menu is open over the launcher: up and down move, Enter picks, Esc closes.
    pub(super) fn menu_key(&mut self, vk: u16) {
        let picks = self.menu_picks();
        let at = match self.popup.hover {
            Some(PopupSpot::Menu(n)) => picks.iter().position(|p| *p == n),
            _ => None,
        };
        match vk {
            0x1B => self.hide_popup(),
            0x0D => {
                if let Some(n) = at.map(|a| picks[a]) {
                    self.popup_click(PopupSpot::Menu(n), Press::Left);
                }
            }
            0x26 | 0x28 | 0x09 if !picks.is_empty() => {
                let next = match (at, vk) {
                    (None, 0x26) => picks.len() - 1,
                    (None, _) => 0,
                    (Some(a), 0x26) => (a + picks.len() - 1) % picks.len(),
                    (Some(a), _) => (a + 1) % picks.len(),
                };
                self.popup.hover = Some(PopupSpot::Menu(picks[next]));
                self.popup.dirty = true;
            }
            _ => {}
        }
    }

    /// Runs a menu's command on what the menu was opened on.
    pub fn run_command(&mut self, c: u32) {
        // The glass menu goes first (a command may open a panel in its place).
        if self.popup.kind == Some(PopupKind::Menu) {
            let on = self.menu_on.take();
            self.hide_popup();
            self.menu_on = on;
        }
        let on = self.menu_on.take();
        self.menu.clear();
        crate::log(&format!("command {c} on {on:?}"));
        match (on, c) {
            (Some(MenuOn::Item(id)), cmd::OPEN_NEW | cmd::ADMIN | cmd::PIN | cmd::CLOSE | cmd::LOCATION | cmd::RECENT..) => {
                if let Some(i) = self.item(self.popup.bar, &id) {
                    self.item_command(&id, i, c);
                }
            }
            (Some(MenuOn::LauncherRow(r)), cmd::PIN) => {
                if let Some(e) = self.launcher.rows.get(r).and_then(|f| f.entry) {
                    let pin = Pin::from_entry(&self.entries[e]);
                    match self.pins.iter().position(|p| p.app_id == pin.app_id) {
                        Some(at) => {
                            crate::log(&format!("action unpin {}", pin.name));
                            self.pins.remove(at);
                        }
                        None => {
                            crate::log(&format!("action pin {}", pin.name));
                            self.pins.push(pin);
                        }
                    }
                    self.save_pins();
                    self.rebuild();
                    self.dirty_bars();
                }
            }
            (Some(MenuOn::LauncherRow(r)), cmd::ADMIN) => {
                if let Some(f) = self.launcher.rows.get(r).cloned() {
                    self.close_launcher();
                    apps::launch(&f.launch, true);
                }
            }
            (Some(MenuOn::LauncherRow(r)), cmd::LOCATION) => {
                if let Some(exe) = self.launcher.rows.get(r).and_then(|f| f.entry).and_then(|e| self.entries[e].exe.clone()) {
                    self.close_launcher();
                    open_location(&exe);
                }
            }
            (Some(MenuOn::More(picks)), n) if n >= crate::view::PICK => {
                if let Some(p) = picks.get((n - crate::view::PICK) as usize) {
                    self.run_pick(self.popup.bar, p);
                }
            }
            (_, cmd::TASK_MANAGER) => {
                if let Some(exe) = crate::controls::system_file("taskmgr.exe") {
                    apps::launch(&Launch::Open(exe), false);
                }
            }
            (_, cmd::MINI_PLAYER) => {
                if let Some(exe) = mini_player() {
                    apps::launch(&Launch::Open(exe), false);
                }
            }
            (_, cmd::TASKBAR_SETTINGS) => {
                apps::launch(&Launch::Open("ms-settings:taskbar".into()), false);
            }
            (_, cmd::AUTO_HIDE) => {
                let on = !self.store.flag("autoHide");
                self.store.set("autoHide", Value::Bool(on));
                self.store.flush();
                crate::post(self.main.0 as isize, crate::messages::WM_SCREENS, 0);
            }
            (_, cmd::OVER_FULL_SCREEN) => {
                let on = !self.store.flag("overFullScreen");
                self.store.set("overFullScreen", Value::Bool(on));
                self.store.flush();
                self.check_covered();
            }
            (_, cmd::ALL_DISPLAYS) => {
                let on = !self.store.flag("allDisplays");
                self.store.set("allDisplays", Value::Bool(on));
                self.store.flush();
                crate::post(self.main.0 as isize, crate::messages::WM_SCREENS, 0);
            }
            (_, cmd::AUTOSTART) => {
                if !self.qa {
                    let main = self.main.0 as isize;
                    std::thread::spawn(move || {
                        crate::install::set_autostart(!crate::install::autostart());
                        // The switch shows what is set now: draw it again.
                        crate::post(main, crate::messages::WM_CONTROLS, 0);
                    });
                }
            }
            (_, cmd::WEB_OFF) => {
                self.store.set("webSearch", Value::from(""));
                self.store.flush();
            }
            (_, n) if WEB.iter().any(|(c, _, _)| *c == n) => {
                if let Some((_, _, url)) = WEB.iter().find(|(c, _, _)| *c == n) {
                    self.store.set("webSearch", Value::from(*url));
                    self.store.flush();
                }
            }
            (_, cmd::DOCK_SETTINGS | cmd::DECOR) => {
                let bar = self.popup.bar.min(self.bars.len().saturating_sub(1));
                self.page_spot = Some(Spot::Clock);
                let kind = if c == cmd::DECOR { PopupKind::Decor } else { PopupKind::Dock };
                self.open_panel(bar, kind, Spot::Clock);
            }
            (_, cmd::QUIT) => {
                self.quit = true;
            }
            _ => {}
        }
        self.dirty_bars();
    }

    /// A command of a button's own menu (`item_menu`).
    fn item_command(&mut self, id: &ButtonId, i: usize, c: u32) {
        match c {
            cmd::OPEN_NEW => self.open_new(i, false),
            cmd::ADMIN => self.open_new(i, true),
            cmd::PIN => self.toggle_pin(i),
            cmd::CLOSE => self.close_item(self.popup.bar, id),
            cmd::LOCATION => {
                if let Some(exe) = self.items.get(i).and_then(|it| it.exe.clone()) {
                    open_location(&exe);
                }
            }
            cmd::RECENT.. => {
                if let Some(file) = self.recent_docs.get((c - cmd::RECENT) as usize) {
                    crate::jumplist::open(file.path.clone());
                }
            }
            _ => {}
        }
    }

    // ---------- Pop-ups ----------

    /// Nothing is open or dragged that a tooltip or previews would replace.
    pub(super) fn tooltip_allowed(&self) -> bool {
        self.drag.is_none() && !self.launcher.open && !self.popup.kind.as_ref().is_some_and(|k| *k == PopupKind::Overflow || k.sticky())
    }

    /// The pointer rested on a dock spot: its windows' previews, or its name.
    pub fn hover_popup(&mut self, bar: usize, spot: Spot) {
        if !self.tooltip_allowed() {
            return;
        }
        match spot {
            Spot::Item(i) => {
                if self.items.get(i).is_some_and(|it| !it.windows.is_empty()) {
                    self.popup.bar = bar;
                    self.show_previews(i);
                } else if let Some(it) = self.items.get(i) {
                    let name = it.name.clone();
                    self.show_label(bar, spot, name);
                }
            }
            Spot::Launcher => self.show_label(bar, spot, "Start".into()),
            Spot::TaskView => self.show_label(bar, spot, "Task view".into()),
            Spot::Sofa => self.show_label(bar, spot, "Sofa".into()),
            Spot::Control => self.show_label(bar, spot, "Quick settings".into()),
            Spot::Search => self.show_label(bar, spot, "Search".into()),
            Spot::More => self.show_label(bar, spot, "More".into()),
            Spot::Input => self.show_label(bar, spot, "Input language".into()),
            Spot::Notifications => self.show_label(bar, spot, "Notifications".into()),
            Spot::ShowDesktop => self.show_label(bar, spot, "Show desktop".into()),
            Spot::Chevron => self.show_label(bar, spot, "Show hidden icons".into()),
            Spot::Tray(id) => {
                if let Some(icon) = self.tray_icon(id).cloned() {
                    let (x, y) = self.spot_screen(bar, spot);
                    tray::hover(&icon, true, x, y);
                    if icon.show_tip && !icon.tip.is_empty() {
                        self.show_label(bar, spot, icon.tip.clone());
                    }
                }
            }
            Spot::Net | Spot::Volume | Spot::Battery => {
                let tip = self.status.tip();
                self.show_label(bar, spot, tip);
            }
            Spot::Clock => {
                let tip = long_date();
                self.show_label(bar, spot, tip);
            }
            Spot::Media => {
                if let Some(p) = &self.playing {
                    let tip = if p.artist.is_empty() { p.title.clone() } else { format!("{} · {}", p.title, p.artist) };
                    self.show_label(bar, spot, tip);
                }
            }
            Spot::MediaPlay => {
                let tip = if self.playing.as_ref().is_some_and(|p| p.playing) { "Pause" } else { "Play" };
                self.show_label(bar, spot, tip.into());
            }
        }
    }

    // ---------- Panels: the control center and the calendar ----------

    /// Opens a panel above a dock spot. It stays until clicked off (`T_PANEL` in main).
    pub fn open_panel(&mut self, bar: usize, kind: PopupKind, spot: Spot) {
        self.load_page(&kind);
        crate::log(&format!("panel {kind:?}"));
        self.popup.bar = bar;
        self.set_popup(Some(kind), Some(spot));
        crate::start_panel_timer(self.main);
    }

    pub fn media_command(&mut self, c: crate::media::Cmd) {
        let name = match c {
            crate::media::Cmd::Toggle => "toggle",
            crate::media::Cmd::Next => "next",
            crate::media::Cmd::Previous => "previous",
            _ => "refresh",
        };
        crate::log(&format!("action media {name}"));
        if self.qa {
            if let Some(p) = self.playing.as_mut()
                && name == "toggle"
            {
                p.playing = !p.playing;
            }
        } else {
            self.media.send(c);
        }
        self.dirty_bars();
        self.popup.dirty = true;
    }

    /// What is playing changed (the `media` thread).
    pub fn media_changed(&mut self) {
        let now = self.media.snapshot();
        if now != self.playing {
            self.keep_focus(|app| app.playing = now);
            self.dirty_bars();
            self.popup.dirty = true;
            self.fit_panel();
            self.fit_overflow();
        }
    }

    /// The radios, network name or brightness changed (`controls`).
    pub fn controls_changed(&mut self) {
        let c = crate::controls::snapshot();
        // Also sent when Start with Windows changed, which is not in the snapshot.
        self.popup.dirty = true;
        if c != self.controls {
            self.controls = c;
            self.fit_panel();
        }
    }

    /// The control center grows or shrinks (brightness found, a track started), keeping the
    /// edge by the dock where it is.
    fn fit_panel(&mut self) {
        let Some(kind) = self.popup.kind.clone().filter(PopupKind::page) else { return };
        let (w, h) = crate::view::popup_size(self, &kind, self.popup.scale);
        let (w, h) = (w.ceil() as i32, h.ceil() as i32);
        if (w, h) == (self.popup.w, self.popup.h) {
            return;
        }
        if crate::view::edge(self) == Edge::Bottom {
            self.popup.y += self.popup.h - h;
        }
        // The decor page is wider than the others: the panel keeps its right edge, on screen.
        if let Some(b) = self.bars.get(self.popup.bar) {
            self.popup.x = (self.popup.x + self.popup.w - w).max(b.screen.area.left);
        }
        (self.popup.w, self.popup.h) = (w, h);
        self.move_popup();
    }

    /// A slider moved to `frac` (0 to 1) of its width. A step that leaves what is shown as it
    /// was draws nothing.
    pub fn slide(&mut self, which: u8, frac: f32) {
        self.set_slider(which, frac, true);
    }

    /// `slide`; `unmute` false (the wheel turned down): an app's muted sessions stay muted.
    fn set_slider(&mut self, which: u8, frac: f32, unmute: bool) {
        let v = (frac.clamp(0.0, 1.0) * 100.0).round() as u32;
        match which {
            slider::VOLUME => {
                let Some(now) = status::set_volume(v) else { return };
                if self.status.volume == Some(now) {
                    return;
                }
                self.status.volume = Some(now);
                // Every screen's dock shows the volume.
                self.dirty_bars();
            }
            n if n >= slider::APP => {
                let Some(a) = self.mixer.apps.get_mut((n - slider::APP) as usize) else { return };
                if self.qa {
                    crate::log(&format!("action app-volume {} {v}", a.name));
                } else {
                    crate::mixer::set_app_volume(&a.key, v, unmute);
                }
                let was = (a.volume, a.muted);
                a.volume = v;
                if unmute && v > 0 {
                    a.muted = false;
                }
                if was == (a.volume, a.muted) {
                    return;
                }
            }
            _ => {
                // Always sent: the value shown is one screen's, and it is set on every screen.
                crate::controls::set_brightness(v, self.main.0 as isize);
                if self.controls.brightness == Some(v) {
                    return;
                }
                self.controls.brightness = Some(v);
            }
        }
        self.popup.dirty = true;
    }

    /// The wheel over the pop-up, on `at`: a slider moves 2 points a notch (not while one is
    /// dragged), and a list or menu scrolls.
    pub fn popup_wheel(&mut self, at: Option<PopupSpot>, delta: i32) {
        if self.popup.slide.is_some() {
            return;
        }
        match at {
            Some(PopupSpot::Slider(which)) => {
                let step = 2 * self.notches.add(WheelOn::Slider(which), delta);
                let level = match which {
                    slider::VOLUME => self.status.volume,
                    n if n >= slider::APP => self.mixer.apps.get((n - slider::APP) as usize).map(|a| (a.volume, a.muted)),
                    _ => self.controls.brightness.map(|b| (b, false)),
                };
                // (A muted slider draws at 0: turning it down changes nothing.)
                if let Some((level, _)) = level.filter(|(_, muted)| step != 0 && !crate::logic::hushed(*muted, step)) {
                    self.set_slider(which, (level as i32 + step) as f32 / 100.0, step > 0);
                }
            }
            _ if matches!(self.popup.kind, Some(PopupKind::Menu | PopupKind::Previews { .. })) => crate::view::scroll_popup(self, delta),
            _ => {}
        }
    }

    /// Lets go of a held slider; false when none was. The volume `status_tick` held back under
    /// it is looked at again.
    pub fn end_slide(&mut self) -> bool {
        let Some(n) = self.popup.slide.take() else { return false };
        if n == slider::VOLUME {
            crate::post(self.main.0 as isize, crate::messages::WM_STATUS, 0);
        }
        true
    }

    fn panel_tile(&mut self, t: u8) {
        let main = self.main.0 as isize;
        match t {
            tile::WIFI => {
                if let Some(on) = self.controls.wifi {
                    crate::controls::set_radio(crate::controls::Radio::Wifi, !on, main);
                } else {
                    status::open("ms-settings:network");
                }
            }
            tile::BLUETOOTH => {
                if let Some(on) = self.controls.bluetooth {
                    crate::controls::set_radio(crate::controls::Radio::Bluetooth, !on, main);
                }
            }
            tile::WIFI_SWITCH => {
                if let Some(on) = self.controls.wifi {
                    crate::controls::set_radio(crate::controls::Radio::Wifi, !on, main);
                }
            }
            tile::MORE_NETWORK => {
                self.hide_popup();
                status::open("ms-settings:network");
            }
            tile::MORE_TASKBAR => {
                self.hide_popup();
                status::open("ms-settings:taskbar");
            }
            // Back from the decor page to the dock page, from that and the power page further.
            tile::BACK => self.go_page(if self.popup.kind == Some(PopupKind::Decor) { PopupKind::Dock } else { PopupKind::Control }),
            tile::DECOR => self.go_page(PopupKind::Decor),
            tile::MORE_SOUND => {
                self.hide_popup();
                status::open("ms-settings:sound");
            }
            tile::MUTE => {
                if let Some(v) = status::toggle_mute(self.status.volume) {
                    self.status.volume = Some(v);
                }
                self.dirty_bars();
            }
            tile::CAPTURE => {
                // At once: a panel still fading would be in the picture.
                self.hide_popup_now();
                // Win+Shift+S: Windows' own screen capture.
                self.press_keys(&[VK_LWIN, VK_SHIFT, VIRTUAL_KEY(0x53)]);
            }
            tile::SETTINGS => {
                self.hide_popup();
                status::open("ms-settings:");
            }
            tile::POWER => {
                crate::log("panel Power");
                self.popup.kind = Some(PopupKind::Power { back: true });
                self.popup.hover = None;
                self.fit_panel();
            }
            tile::PREVIOUS => self.media_command(crate::media::Cmd::Previous),
            tile::PLAY => self.media_command(crate::media::Cmd::Toggle),
            tile::NEXT => self.media_command(crate::media::Cmd::Next),
            tile::NOTIFICATIONS => {
                self.hide_popup();
                status::open_notifications();
            }
            tile::TODAY => {
                if let Some(PopupKind::Calendar { .. }) = self.popup.kind {
                    self.popup.kind = Some(PopupKind::Calendar { month: 0 });
                }
            }
            _ => {}
        }
    }

    /// The control center's page a dock button opens; None for Windows' own quick settings.
    pub(super) fn page_of(&self, spot: Spot) -> Option<PopupKind> {
        if !self.store.flag("glassPanels") {
            return None;
        }
        match spot {
            Spot::Net => Some(PopupKind::Network),
            Spot::Volume => Some(PopupKind::Sound),
            Spot::Battery | Spot::Media | Spot::Control => Some(PopupKind::Control),
            _ => None,
        }
    }

    /// Turns the open control center to one of its pages, its data read first. The panel keeps
    /// its edge by the dock where it is.
    pub(super) fn go_page(&mut self, kind: PopupKind) {
        crate::perf_paging();
        // Win+A turns the decor page into quick settings in mid-drag too.
        self.shelf_cancel();
        self.load_page(&kind);
        crate::log(&format!("panel {kind:?}"));
        self.popup.kind = Some(kind);
        self.popup.hover = None;
        self.fit_panel();
        self.popup.dirty = true;
    }

    /// Reads what a page shows before it is drawn: the radios and the network name (quick
    /// settings, network page), the adapters and Wi-Fi networks, or the sound outputs and apps.
    /// What the threads find later redraws it (`controls_changed`).
    fn load_page(&mut self, kind: &PopupKind) {
        crate::controls::forget_clicks();
        self.controls = crate::controls::snapshot();
        match kind {
            PopupKind::Control | PopupKind::Network => {
                crate::controls::refresh(self.main.0 as isize);
                if *kind == PopupKind::Network {
                    crate::controls::refresh_network(self.main.0 as isize);
                } else {
                    self.status_tick();
                }
                self.controls = crate::controls::snapshot();
            }
            PopupKind::Sound => {
                self.mixer = if self.qa { crate::mixer::Mixer::qa() } else { crate::part("mixer", crate::mixer::Mixer::read) };
                self.mixer_at = std::time::Instant::now();
                self.want_mixer_icons();
            }
            _ => {}
        }
    }

    /// The dock and decor pages' switches.
    fn dock_setting(&mut self, n: u8) {
        crate::log(&format!("action dock-setting {n}"));
        let decor = match n {
            setting::GARDEN => Some("garden"),
            setting::SHELF => Some("shelf"),
            setting::WOOD_FRAME => Some("wood_frame"),
            _ => None,
        };
        if let Some(key) = decor {
            let on = !self.store.flag(key);
            self.store.set(key, on.into());
            self.store.flush();
            match n {
                setting::GARDEN => crate::watch_moves(self),
                // The buttons move past the posts and the glass goes: new docks.
                setting::WOOD_FRAME => crate::post(self.main.0 as isize, crate::messages::WM_SCREENS, 0),
                _ => {}
            }
            self.dirty_bars();
            self.popup.dirty = true;
            return;
        }
        let c = match n {
            setting::ALWAYS_SHOW => cmd::AUTO_HIDE,
            setting::ALL_DISPLAYS => cmd::ALL_DISPLAYS,
            setting::OVER_FULL_SCREEN => cmd::OVER_FULL_SCREEN,
            _ => cmd::AUTOSTART,
        };
        // The same as the dock's menu, without closing the page.
        let kind = self.popup.kind.clone();
        self.menu_on = Some(MenuOn::Bar);
        self.run_command(c);
        self.popup.kind = kind;
        self.popup.dirty = true;
    }

    /// The decor page's item tiles: one on the shelf goes, another stands at the first free
    /// place of the page's dock, if there is one.
    fn shelf_item(&mut self, n: usize) {
        let Some(&(name, _)) = liquid_look::sprites::SHELF.get(n) else { return };
        let mut items = self.store.config().shelf_items.clone();
        if items.iter().any(|(i, _)| i == name) {
            crate::log(&format!("action shelf remove {name}"));
            items.retain(|(i, _)| i != name);
        } else {
            let bar = self.popup.bar;
            if bar >= self.bars.len() {
                return;
            }
            let l = crate::view::bar_layout(self, bar);
            let Some(at) = crate::view::shelf_room(self, bar, &l, name) else { return };
            crate::log(&format!("action shelf add {name} {at}"));
            items.push((name.to_owned(), at));
        }
        self.store.set("shelf_items", crate::config::shelf_entries(&items).into());
        self.store.flush();
        self.dirty_bars();
    }

    /// The network page: a wired adapter's switch (Windows asks for consent).
    fn network_wired(&mut self, n: usize) {
        let Some(w) = self.controls.wired.get(n).cloned() else { return };
        crate::controls::set_wired(&w.name, !w.enabled, self.main.0 as isize);
        self.controls = crate::controls::snapshot();
    }

    /// The network page: a Wi-Fi network picked. A saved one is joined here; a new one needs
    /// its password typed in Settings.
    fn network_wlan(&mut self, n: usize) {
        let Some(net) = self.controls.wlans.get(n).cloned() else { return };
        if net.connected {
            return;
        }
        // Clicked before: being joined, or not joined, and then Settings can mend its password.
        if let Some(j) = self.controls.join.as_ref().filter(|j| j.ssid == net.ssid) {
            if j.failed {
                self.hide_popup();
                status::open("ms-settings:network-wifi");
            }
            return;
        }
        if net.saved || !net.secure {
            crate::controls::join_wlan(&net, self.main.0 as isize);
            self.controls = crate::controls::snapshot();
        } else {
            self.hide_popup();
            status::open("ms-settings:network-wifi");
        }
    }

    /// While the sound page is open: asks every half second for outputs and apps that came,
    /// went or changed elsewhere.
    pub fn sound_tick(&mut self) {
        if self.mixer_at.elapsed() < std::time::Duration::from_millis(500) {
            return;
        }
        self.mixer_at = std::time::Instant::now();
        self.take_mixer();
    }

    /// The outputs and apps as last read, on the open sound page, drawn only when they differ;
    /// also asks for a new read (`WM_MIXER` follows if it changed). Not under a held slider, as
    /// the apps could move. A QA run keeps its made-up mixer.
    pub fn take_mixer(&mut self) {
        if self.qa || self.popup.kind != Some(PopupKind::Sound) || self.popup.slide.is_some() {
            return;
        }
        let now = crate::part("mixer", crate::mixer::Mixer::read);
        if now != self.mixer {
            self.mixer = now;
            self.want_mixer_icons();
            self.popup.dirty = true;
            self.fit_panel();
        }
    }

    /// The icons of the programs on the sound page, through the `icons` thread.
    fn want_mixer_icons(&mut self) {
        let exes: Vec<String> = self.mixer.apps.iter().filter_map(|a| a.exe.clone()).collect();
        for exe in exes {
            let key = format!("sound:{exe}");
            if self.icon_files.contains_key(&key) {
                continue;
            }
            let saved = apps::icon_file(&self.cache, &key);
            if saved.exists() {
                self.icon_files.insert(key, IconState::Ready(saved));
                continue;
            }
            self.icon_files.insert(key.clone(), IconState::Pending);
            self.icons.ask(&key, vec![IconSource::Exe(exe.clone()), IconSource::Shell(exe)]);
        }
    }

    pub(super) fn show_label(&mut self, bar: usize, spot: Spot, text: String) {
        self.popup.bar = bar;
        self.set_popup(Some(PopupKind::Label(text)), Some(spot));
    }

    pub fn show_previews(&mut self, i: usize) {
        let (Some(it), Some(item)) = (self.items.get(i), self.id_of(i)) else { return };
        if it.windows.is_empty() {
            self.hide_popup();
            return;
        }
        let windows: Vec<(isize, String)> = it.windows.iter().map(|w| (*w, self.tracker.tasks.iter().find(|t| t.hwnd == *w).map(|t| t.title.clone()).unwrap_or_default())).collect();
        let bar = self.popup.bar;
        self.set_popup(Some(PopupKind::Previews { item, windows }), Some(Spot::Item(i)));
        let _ = bar;
    }

    pub(super) fn show_overflow(&mut self, bar: usize) {
        if self.popup.kind == Some(PopupKind::Overflow) {
            self.hide_popup();
            return;
        }
        tray::refresh_promoted();
        self.tray_changed();
        self.popup.bar = bar;
        if crate::view::overflow_icons(self, bar).is_empty() {
            return;
        }
        self.set_popup(Some(PopupKind::Overflow), Some(Spot::Chevron));
    }

    /// Sizes and places the pop-up above `spot`, then shows it (drawing happens in `view`).
    pub(super) fn set_popup(&mut self, kind: Option<PopupKind>, spot: Option<Spot>) {
        let bar = self.popup.bar.min(self.bars.len().saturating_sub(1));
        let s = self.scale(bar);
        let Some(kind) = kind else {
            self.hide_popup();
            return;
        };
        if kind != PopupKind::Decor {
            self.shelf_cancel();
        }
        let (w, h) = crate::view::popup_size(self, &kind, s);
        let edge = crate::view::edge(self);
        let at = spot.map(|sp| self.spot_screen(bar, sp));
        let Some(b) = self.bars.get(bar) else { return };
        let area = b.screen.area;
        let (w, h) = (w.ceil() as i32, h.ceil() as i32);
        let dock = Rect::new(b.x as f32, b.y as f32, b.w as f32, b.h as f32);
        let (x, y) = edge.panel_at(dock, at.map_or(0, |a| a.0), at.map(|a| a.1), (w, h), (PANEL_GAP * s) as i32, crate::view::area(&area));
        let same = self.popup.kind.as_ref() == Some(&kind) && (self.popup.x, self.popup.y, self.popup.w, self.popup.h) == (x, y, w, h);
        self.popup.kind = Some(kind);
        self.popup.scale = s;
        self.popup.from_dock = from_dock(edge);
        if !same {
            self.popup.x = x;
            self.popup.y = y;
            self.popup.w = w;
            self.popup.h = h;
            self.popup.hover = None;
            self.move_popup();
        } else {
            self.popup.dirty = true;
        }
        crate::start_leave_timer(self.main);
    }

    /// Puts the pop-up's window around its panel: `size::ROOM` more on each side for the shadow,
    /// cut to its screen and at the dock. Drawn before it shows or moves: never a frame of the
    /// last pop-up's picture, or of this one stretched.
    fn move_popup(&mut self) {
        let p = &self.popup;
        let (cx, cy) = (p.x + p.w / 2, p.y + p.h / 2);
        let bar = self.bars.iter().find(|b| {
            let a = b.screen.area;
            cx >= a.left && cx < a.right && cy >= a.top && cy < a.bottom
        });
        let screen = crate::view::area(&bar.map_or_else(|| work_area_at(cx, cy), |b| b.screen.area));
        let edge = crate::view::edge(self);
        let dock = bar.filter(|b| b.w > 0).map(|b| (edge, Rect::new(b.x as f32, b.y as f32, b.w as f32, b.h as f32)));
        let panel = Rect::new(p.x as f32, p.y as f32, p.w as f32, p.h as f32);
        let r = crate::layout::popup_window(panel, (size::ROOM * p.scale).round(), screen, dock);
        let (x, y, w, h) = (r.x as i32, r.y as i32, r.w as i32, r.h as i32);
        self.popup.win = (x, y, w, h);
        let Some(kind) = self.popup.kind.clone() else { return };
        let allowed = crate::glass::motion_allowed(self.gfx.software());
        let (hide_first, entrance) = entrance(&self.popup.state, &kind, self.popup.win, self.popup.shown.value(crate::now()), allowed);
        if hide_first {
            self.hide_window();
        } else if matches!(self.popup.state, PopupWindow::Closing { .. }) {
            crate::stop_popup_gone_timer(self.main);
        }
        self.popup.state = PopupWindow::Open;
        crate::platform::set_fading(0);
        // Drawn, then set in motion (or at rest), then shown: never a frame at full strength
        // before the motion, nor an empty one.
        crate::draw_popup_now(self);
        match entrance {
            Entrance::Keep => {}
            Entrance::Rest => {
                if let Some(s) = &self.popup.surface
                    && let Err(e) = self.gfx.rest(s, 1.0, 0.0)
                {
                    crate::log(&format!("popup motion: {e}"));
                    self.remake_popup_surface();
                }
                self.popup.shown = Animated::new(1.0, false);
            }
            Entrance::Play(from) => {
                let ms = crate::liquid::style().theme.motion.flyout_in;
                if !self.play_popup(from, 1.0, ms) {
                    self.remake_popup_surface();
                }
            }
        }
        // SAFETY: moves and shows our own window without activating it.
        unsafe {
            let _ = SetWindowPos(self.popup.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
        crate::perf_opened(self);
    }

    /// The visual may have been left see-through, with live hits: the next draw makes a new,
    /// opaque one. A draw starts no motion, so this cannot come round again.
    fn remake_popup_surface(&mut self) {
        self.popup.surface = None;
        self.popup.dirty = true;
    }

    /// Hands Windows the pop-up's way from `from` to `to` (0 hidden, 1 open) in place of any motion
    /// that runs. False when it was not taken: the picture then rests fully visible.
    fn play_popup(&mut self, from: f32, to: f32, ms: f32) -> bool {
        let curve = crate::liquid::style().theme.motion.entrance;
        let rise = self.popup.from_dock * rise_px(self.popup.scale);
        let Some(s) = &self.popup.surface else {
            self.popup.shown = Animated::new(1.0, false);
            return false;
        };
        if let Err(e) = self.gfx.play(s, Play { from: pose(from, rise), to: pose(to, rise), ms }, &curve) {
            crate::log(&format!("popup motion: {e}"));
            self.popup.shown = Animated::new(1.0, false);
            return false;
        }
        if crate::perf::on() {
            crate::log(&format!("perf motion popup {} {ms:.0} dwm", if to > from { "in" } else { "out" }));
        }
        self.popup.shown = Animated::new(from, false);
        self.popup.shown.retarget(crate::now(), to, ms, curve);
        true
    }

    /// Takes the pop-up's window off the screen now.
    fn hide_window(&mut self) {
        if matches!(self.popup.state, PopupWindow::Closing { .. }) {
            crate::stop_popup_gone_timer(self.main);
        }
        self.popup.state = PopupWindow::Hidden;
        crate::platform::set_fading(0);
        self.popup.shown = Animated::new(0.0, false);
        // SAFETY: hides our own window.
        unsafe {
            let _ = ShowWindow(self.popup.hwnd, SW_HIDE);
        }
    }

    /// Ends a closing motion at once: what it shows on, or with, is about to change.
    pub fn finish_close(&mut self) {
        if matches!(self.popup.state, PopupWindow::Closing { .. }) {
            self.hide_window();
        }
    }

    /// The closing motion's timer ticked.
    pub fn popup_gone(&mut self) {
        if gone(&self.popup.state, crate::now()) {
            self.hide_window();
        } else if !matches!(self.popup.state, PopupWindow::Closing { .. }) {
            crate::stop_popup_gone_timer(self.main);
        }
    }

    /// A program went full screen over a pop-up that is fading: it goes now.
    pub fn drop_covered_close(&mut self) {
        if self.bars.get(self.popup.bar).is_some_and(|b| b.covered) {
            self.finish_close();
        }
    }

    /// Closes the pop-up: in state at once, on screen after its closing motion.
    pub fn hide_popup(&mut self) {
        self.close_popup(false);
    }

    /// Closes the pop-up with no motion, one that is fading too.
    pub fn hide_popup_now(&mut self) {
        self.close_popup(true);
    }

    fn close_popup(&mut self, at_once: bool) {
        self.shelf_cancel();
        if self.popup.kind.is_none() {
            if at_once {
                self.finish_close();
            }
            return;
        }
        if let (Some((bar, spot @ Spot::Tray(id))), false) = (self.hover, self.qa)
            && let Some(icon) = self.tray_icon(id).cloned()
        {
            let (x, y) = self.spot_screen(bar, spot);
            tray::hover(&icon, false, x, y);
        }
        if self.popup.kind == Some(PopupKind::Menu) {
            self.menu.clear();
            self.menu_on = None;
        }
        let was = self.popup.kind.take();
        self.popup.hover = None;
        // A slider still held goes with its panel, and lets go of the pointer now.
        crate::perf_motion_end(crate::Motion::Drag);
        if self.end_slide() {
            // SAFETY: lets go of a capture of this thread's.
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        crate::view::drop_thumbnails(&mut self.popup);
        if self.hides() {
            crate::autohide_soon(self.main);
        }
        let Some(kind) = was else { return };
        // A button can show that its panel or menu is open; not for a label or previews.
        if !matches!(kind, PopupKind::Label(_) | PopupKind::Previews { .. }) {
            self.dirty_bars();
        }
        let covered = self.bars.get(self.popup.bar).is_some_and(|b| b.covered);
        let ms = crate::liquid::style().theme.motion.flyout_out;
        let now = crate::now();
        // With no timer to hide it afterwards there is no motion either.
        if leaves(&self.popup.state, &kind, crate::glass::motion_allowed(self.gfx.software()), at_once, covered)
            && self.play_popup(self.popup.shown.value(now), 0.0, ms)
            && crate::start_popup_gone_timer(self.main, ms as u32 + 20)
        {
            self.popup.state = PopupWindow::Closing { kind: kind.clone(), win: self.popup.win, until: now + f64::from(ms) };
            crate::platform::set_fading(self.popup.hwnd.0 as isize);
        } else {
            self.hide_window();
        }
        crate::capture_soon(self.main);
        crate::perf_closed(&kind);
    }

    /// A click in the pop-up.
    pub fn popup_click(&mut self, spot: PopupSpot, press: Press) {
        crate::log(&format!("popup click {spot:?} {press:?}"));
        match (self.popup.kind.clone(), spot) {
            (Some(PopupKind::Menu), PopupSpot::Menu(n)) => {
                if let Some(c) = self.menu.get(n).map(|l| l.cmd).filter(|c| *c != 0) {
                    self.run_command(c);
                }
                return;
            }
            (Some(PopupKind::Network), PopupSpot::Wired(n)) => self.network_wired(n),
            (Some(PopupKind::Network), PopupSpot::Wlan(n)) => self.network_wlan(n),
            (Some(PopupKind::Dock | PopupKind::Decor), PopupSpot::Setting(n)) => self.dock_setting(n),
            (Some(PopupKind::Decor), PopupSpot::Item(n)) => self.shelf_item(n),
            (Some(PopupKind::Dock), PopupSpot::Engine(n)) => {
                let url = WEB.get(n).map_or("", |(_, _, u)| *u);
                crate::log(&format!("action web-search {}", WEB.get(n).map_or("off", |(_, name, _)| *name)));
                self.store.set("webSearch", Value::from(url));
                self.store.flush();
            }
            (Some(PopupKind::Previews { windows, .. }), PopupSpot::Window(w)) => {
                if let Some(n) = windows.iter().position(|(h, _)| *h == w) {
                    crate::log(&format!("action activate-window {n}"));
                    crate::tasks::activate(w);
                    self.hide_popup();
                }
            }
            (Some(PopupKind::Previews { windows, .. }), PopupSpot::Close(w)) => {
                if let Some(n) = windows.iter().position(|(h, _)| *h == w) {
                    crate::log(&format!("action close-window {n}"));
                    crate::tasks::close(w);
                }
            }
            (Some(PopupKind::Overflow), PopupSpot::Tray(id)) => {
                if let Some(icon) = self.tray_icon(id).cloned() {
                    let r = self.popup.hits.iter().find(|(s, _)| *s == spot).map_or(Rect::default(), |(_, r)| *r);
                    let (x, y) = (self.popup.x + (r.x + r.w / 2.0) as i32, self.popup.y + (r.y + r.h / 2.0) as i32);
                    tray::click(&icon, press, x, y);
                    self.hide_popup();
                }
            }
            (Some(_), PopupSpot::Tile(t)) => self.panel_tile(t),
            (Some(PopupKind::Calendar { month }), PopupSpot::Month(d)) => {
                self.popup.kind = Some(PopupKind::Calendar { month: month + d });
            }
            (Some(PopupKind::Sound), PopupSpot::Output(n)) => {
                if let Some(o) = self.mixer.outputs.get(n).cloned()
                    && self.mixer.default.as_deref() != Some(&o.id)
                {
                    crate::log(&format!("action output {}", o.name));
                    if self.qa {
                        self.mixer.default = Some(o.id);
                    } else {
                        crate::mixer::set_output(&o.id);
                        // The new output's apps come with `WM_MIXER`, its volume with `WM_STATUS`.
                        self.take_mixer();
                    }
                }
            }
            (Some(PopupKind::Power { .. }), PopupSpot::Power(n)) => {
                use crate::platform::Power;
                if let Some(p) = [Power::Lock, Power::SignOut, Power::Sleep, Power::Restart, Power::ShutDown].get(n).copied() {
                    self.put_everything_away();
                    crate::platform::power(p);
                }
            }
            (Some(PopupKind::Sound), PopupSpot::AppMute(n)) => {
                if let Some(a) = self.mixer.apps.get_mut(n) {
                    a.muted = !a.muted;
                    crate::log(&format!("action app-mute {} {}", a.name, if a.muted { "on" } else { "off" }));
                    if !self.qa {
                        crate::mixer::set_app_mute(&a.key, a.muted);
                    }
                }
            }
            _ => {}
        }
        self.popup.dirty = true;
    }

    /// Whether the pointer is off the dock it belongs to and off the pop-up.
    pub fn pointer_left(&self) -> bool {
        let mut p = POINT::default();
        // SAFETY: reads the pointer position into a local.
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        // With the gap between the pop-up and the dock.
        let (above, below) = match crate::view::edge(self) {
            Edge::Bottom => (0, 14),
            Edge::Top => (14, 0),
        };
        let on_popup = p.x >= self.popup.x && p.x < self.popup.x + self.popup.w && p.y >= self.popup.y - above && p.y < self.popup.y + self.popup.h + below;
        !on_popup && !self.on_dock(self.popup.bar, p)
    }

    pub fn launcher_menu(&mut self, r: usize, x: i32, y: i32) {
        let Some(f) = self.launcher.rows.get(r).cloned() else { return };
        let mut m = vec![with_icon(cmd::ADMIN, "Run as administrator", "shield")];
        if let Some(e) = f.entry {
            let pinned = self.pins.iter().any(|p| p.app_id.as_deref() == Some(self.entries[e].app_id.as_str()));
            m.insert(0, if pinned { with_icon(cmd::PIN, "Unpin from dock", "pinOff") } else { with_icon(cmd::PIN, "Pin to dock", "pin") });
            if self.entries[e].exe.is_some() {
                m.push(with_icon(cmd::LOCATION, "Open file location", "folderOpen"));
            }
        }
        let s = self.launcher.scale;
        self.open_menu(x, y, None, s, m, MenuOn::LauncherRow(r));
    }

    /// The launcher's power button: the power panel just above it, its right edge on the
    /// button's (`x`, `y`: the button's top right corner on the screen).
    pub fn power_menu(&mut self, x: i32, y: i32) {
        if self.popup.kind == Some(PopupKind::Power { back: false }) {
            self.hide_popup();
            return;
        }
        let s = self.launcher.scale;
        let kind = PopupKind::Power { back: false };
        let (w, h) = crate::view::popup_size(self, &kind, s);
        let (w, h) = (w.ceil() as i32, h.ceil() as i32);
        crate::log("panel Power");
        self.popup.kind = Some(kind);
        self.popup.scale = s;
        self.popup.hover = None;
        (self.popup.x, self.popup.y, self.popup.w, self.popup.h) = (x - w, y - h - (8.0 * s) as i32, w, h);
        self.popup.from_dock = 0.0;
        self.move_popup();
        crate::start_panel_timer(self.main);
    }
}

fn line(cmd: u32, text: &str) -> MenuLine {
    MenuLine { cmd, text: text.into(), checked: false, icon: None, image: None, toggle: false, keys: "" }
}

fn with_icon(cmd: u32, text: &str, icon: &'static str) -> MenuLine {
    MenuLine { icon: Some(icon), ..line(cmd, text) }
}

fn toggle(cmd: u32, text: &str, icon: &'static str, on: bool) -> MenuLine {
    MenuLine { checked: on, toggle: true, ..with_icon(cmd, text, icon) }
}

fn sep() -> MenuLine {
    line(0, "")
}

/// Which way a pop-up of a dock on this edge comes in (`Popup::from_dock`).
fn from_dock(edge: Edge) -> f32 {
    match edge {
        Edge::Bottom => 1.0,
        Edge::Top => -1.0,
    }
}

/// The mini player's program, if it is in the folder of the running one.
fn mini_player() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    logic::beside(&exe, "liquid-mini.exe", |p| p.is_file())?.into_os_string().into_string().ok()
}

/// The full date, as Windows writes it for this user ("Tuesday, December 15, 2026").
fn long_date() -> String {
    use windows::Win32::Globalization::{DATE_LONGDATE, GetDateFormatEx};
    let mut d = [0u16; 128];
    // SAFETY: writes into a local buffer of the given size.
    let n = unsafe { GetDateFormatEx(None, DATE_LONGDATE, None, None, Some(&mut d), None) };
    String::from_utf16_lossy(&d[..(n.max(1) - 1) as usize])
}

/// Opens Explorer with a program's file selected.
fn open_location(exe: &str) {
    crate::log(&format!("action location {exe}"));
    if !crate::qa() {
        crate::platform::shell("explorer.exe", Some(&format!("/select,\"{exe}\"")), false);
    }
}

/// The work area (the screen less app bars) of the screen a point is on.
fn work_area_at(x: i32, y: i32) -> RECT {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: fills a local struct of the size it is given.
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(m, &mut info);
    }
    info.rcWork
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: (i32, i32, i32, i32) = (10, 20, 300, 400);
    const ELSEWHERE: (i32, i32, i32, i32) = (500, 20, 300, 400);

    fn closing(kind: PopupKind, until: f64) -> PopupWindow {
        PopupWindow::Closing { kind, win: WIN, until }
    }

    fn still() -> [PopupKind; 2] {
        [PopupKind::Label("x".into()), PopupKind::Previews { item: ButtonId::Window(1), windows: Vec::new() }]
    }

    #[test]
    fn a_hidden_pop_up_comes_in_from_the_start() {
        assert_eq!(entrance(&PopupWindow::Hidden, &PopupKind::Control, WIN, 0.0, true), (false, Entrance::Play(0.0)));
        assert_eq!(entrance(&PopupWindow::Hidden, &PopupKind::Menu, WIN, 0.0, true), (false, Entrance::Play(0.0)));
    }

    #[test]
    fn an_open_pop_up_keeps_its_motion_and_names_and_previews_rest() {
        assert_eq!(entrance(&PopupWindow::Open, &PopupKind::Sound, ELSEWHERE, 0.5, true), (false, Entrance::Keep));
        for kind in still() {
            assert_eq!(entrance(&PopupWindow::Open, &kind, WIN, 0.5, true), (false, Entrance::Rest), "{kind:?}");
        }
    }

    #[test]
    fn reopening_while_closing_goes_on_only_for_the_same_pop_up_in_the_same_place() {
        let was = closing(PopupKind::Control, 100.0);
        assert_eq!(entrance(&was, &PopupKind::Control, WIN, 0.4, true), (false, Entrance::Play(0.4)));
        assert_eq!(entrance(&was, &PopupKind::Control, ELSEWHERE, 0.4, true), (true, Entrance::Play(0.0)));
        assert_eq!(entrance(&was, &PopupKind::Network, WIN, 0.4, true), (true, Entrance::Play(0.0)));
        for kind in still() {
            assert_eq!(entrance(&was, &kind, WIN, 0.4, true), (true, Entrance::Rest), "{kind:?}");
        }
    }

    #[test]
    fn without_motion_every_pop_up_is_shown_and_hidden_at_once() {
        assert_eq!(entrance(&PopupWindow::Hidden, &PopupKind::Control, WIN, 0.0, false), (false, Entrance::Rest));
        assert_eq!(entrance(&closing(PopupKind::Control, 100.0), &PopupKind::Control, WIN, 0.4, false), (true, Entrance::Rest));
        assert!(!leaves(&PopupWindow::Open, &PopupKind::Control, false, false, false));
    }

    #[test]
    fn closing_moves_only_an_open_pop_up_on_an_uncovered_screen() {
        assert!(leaves(&PopupWindow::Open, &PopupKind::Calendar { month: 0 }, true, false, false));
        assert!(!leaves(&PopupWindow::Open, &PopupKind::Control, true, true, false), "at once");
        assert!(!leaves(&PopupWindow::Open, &PopupKind::Control, true, false, true), "covered");
        assert!(!leaves(&PopupWindow::Hidden, &PopupKind::Control, true, false, false));
        assert!(!leaves(&closing(PopupKind::Control, 1.0), &PopupKind::Control, true, false, false));
        for kind in still() {
            assert!(!leaves(&PopupWindow::Open, &kind, true, false, false), "{kind:?}");
        }
    }

    #[test]
    fn a_timer_left_over_never_hides_a_later_pop_up() {
        assert!(!gone(&PopupWindow::Open, 1e9));
        assert!(!gone(&PopupWindow::Hidden, 1e9));
        // A later closing: the earlier one's tick comes before its time.
        assert!(!gone(&closing(PopupKind::Menu, 500.0), 400.0));
        assert!(gone(&closing(PopupKind::Menu, 500.0), 500.0));
    }

    #[test]
    fn the_rise_never_exceeds_the_gap_to_the_dock() {
        for n in 100..=350 {
            let s = n as f32 / 100.0;
            assert!(rise_px(s) <= ((MENU_GAP * s) as i32) as f32, "menu at {s}");
            assert!(rise_px(s) <= ((PANEL_GAP * s) as i32) as f32, "panel at {s}");
        }
    }

    #[test]
    fn the_pose_ends_in_place_and_starts_towards_the_dock() {
        assert_eq!(pose(1.0, 8.0), (1.0, 0.0));
        assert_eq!(pose(0.0, 8.0), (0.0, 8.0));
        assert_eq!(pose(0.0, -8.0), (0.0, -8.0));
        assert_eq!(pose(0.5, 8.0), (0.5, 4.0));
        assert_eq!((from_dock(Edge::Bottom), from_dock(Edge::Top)), (1.0, -1.0));
    }
}
