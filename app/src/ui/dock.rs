//! The dock: its buttons (pinned and open apps), where each dock is and when it hides, and what
//! a click, a wheel turn or a controller does on it.

use super::*;
use crate::config;
use crate::layout::{self, Edge};
use crate::messages::{slid, slide_clock};
use crate::taskgroup::{self, Button};
use crate::tasks::Task;
use std::ops::Range;
use std::path::Path;

/// A place on the dock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    Launcher,
    TaskView,
    Item(usize),
    Chevron,
    /// A shown notification icon: the list may change before the click.
    Tray(tray::TrayId),
    Net,
    Volume,
    Battery,
    Clock,
    /// What is playing: its art and title (opens the control center).
    Media,
    /// Play or pause what is playing.
    MediaPlay,
    /// Sofa, the couch home screen (when it is installed): opens it or brings it forward.
    Sofa,
    /// The control center's own button (the network and speaker open their pages).
    Control,
    Search,
    /// The menu of what did not fit.
    More,
    Input,
    Notifications,
    ShowDesktop,
}

impl Spot {
    /// The number a QA run names it by: a notification icon by its place among the shown ones of
    /// `icons` (2999 when it is gone).
    pub fn code(self, icons: &[tray::Icon]) -> usize {
        match self {
            Spot::Item(i) => i,
            Spot::Launcher => 1000,
            Spot::TaskView => 1001,
            Spot::Chevron => 1002,
            Spot::Net => 1003,
            Spot::Volume => 1004,
            Spot::Battery => 1005,
            Spot::Clock => 1006,
            Spot::Media => 1007,
            Spot::MediaPlay => 1008,
            Spot::Sofa => 1009,
            Spot::Control => 1010,
            Spot::Search => 1011,
            Spot::More => 1012,
            Spot::Input => 1013,
            Spot::Notifications => 1014,
            Spot::ShowDesktop => 1015,
            Spot::Tray(id) => 2000 + icons.iter().filter(|t| t.promoted).position(|t| t.id() == id).unwrap_or(999),
        }
    }
    pub fn from_code(c: usize, icons: &[tray::Icon]) -> Option<Spot> {
        Some(match c {
            0..=999 => Spot::Item(c),
            1000 => Spot::Launcher,
            1001 => Spot::TaskView,
            1002 => Spot::Chevron,
            1003 => Spot::Net,
            1004 => Spot::Volume,
            1005 => Spot::Battery,
            1006 => Spot::Clock,
            1007 => Spot::Media,
            1008 => Spot::MediaPlay,
            1009 => Spot::Sofa,
            1010 => Spot::Control,
            1011 => Spot::Search,
            1012 => Spot::More,
            1013 => Spot::Input,
            1014 => Spot::Notifications,
            1015 => Spot::ShowDesktop,
            2000..=2999 => Spot::Tray(icons.iter().filter(|t| t.promoted).nth(c - 2000)?.id()),
            _ => return None,
        })
    }
}

/// Windows' own flyouts, by their keys: quick settings (Win+A), and notifications with the
/// calendar (Win+N).
const QUICK_SETTINGS: [VIRTUAL_KEY; 2] = [VK_LWIN, VIRTUAL_KEY(0x41)];
const NOTIFICATIONS: [VIRTUAL_KEY; 2] = [VK_LWIN, VIRTUAL_KEY(0x4E)];

pub struct Bar {
    pub hwnd: HWND,
    pub surface: Option<Surface>,
    pub screen: Screen,
    /// The window's place on the screen, in pixels.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Where each button was drawn (window pixels).
    pub hits: Vec<(Spot, Rect)>,
    pub appbar: bool,
    /// A program covers this screen (a game, a video): the dock steps aside.
    pub covered: bool,
    /// Auto-hide: the dock is out (the pointer reached its screen edge).
    pub out: bool,
    /// The invisible window at the screen's edge: under the dock and its margin while it is up, so
    /// that clicks there are the dock's; a thin strip that brings it out while it is hidden.
    pub edge: Option<HWND>,
    pub garden: crate::garden::Garden,
    pub dirty: bool,
    /// The blurred wallpaper behind the dock's strip, and where the glass picture made from
    /// it was last made for (x, y, w, h).
    pub backdrop: Option<crate::liquid::Backdrop>,
    /// `backdrop` is of an older wallpaper or look: it serves until the new one is read.
    pub backdrop_old: bool,
    pub glass_at: (i32, i32, i32, i32),
    /// The same for the part of the screen a pop-up needs that `backdrop` does not reach.
    pub popup_backdrop: Option<crate::liquid::Backdrop>,
    /// Auto-hide's slide: 0 down out of sight, 1 up; how far down the window is now (pixels),
    /// and when the slide last stepped.
    pub shown: f32,
    pub slide_y: i32,
    pub slid_at: f64,
    /// The live picture of what is behind the dock (desktop duplication), when Windows gives
    /// one (it also holds the launcher's and the panel's part of the screen while they are
    /// open); when it was last tried or lost, and the failures in a row (from 1 again
    /// once one held for over a minute); the shape its glass maps were made for.
    pub behind: Option<crate::gfx::Behind>,
    pub behind_tried: f64,
    pub behind_failures: u32,
    pub maps_for: Option<crate::liquid::Shape>,
    /// Whether the live glass has had a picture yet (logged once).
    pub glass_seen: bool,
    /// The room above the pane (pixels) kept for its shadow: the window is that much taller
    /// than the dock, which sits at its bottom.
    pub room: i32,
    /// Which of `App::items` (and `App::buttons`) are this dock's.
    pub items: Range<usize>,
    /// How many app buttons it had room for when they were arranged (`combine = "when-full"`
    /// only, else 0).
    pub fits: usize,
}

/// A dock button: a pinned app, an open app, or both.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub name: String,
    pub pin: Option<usize>,
    pub entry: Option<usize>,
    pub windows: Vec<isize>,
    pub exe: Option<String>,
    pub aumid: Option<String>,
    pub icon_key: String,
}

impl App {
    // ---------- Dock buttons ----------

    /// Builds each dock's buttons from the pins and the open windows. Returns true when they
    /// changed.
    pub fn rebuild(&mut self) -> bool {
        let fits: Vec<usize> = (0..self.bars.len()).map(|i| self.room_for_apps(i)).collect();
        // Sofa's windows belong to its own button, not to a button of their own.
        self.sofa_windows = self.tracker.tasks.iter().filter(|t| self.sofa.is_some() && apps::is_sofa(&t.exe)).map(|t| t.hwnd).collect();
        let pins: Vec<String> = self.pins.iter().map(|p| taskgroup::pin_key(p.app_id.as_deref(), p.exe.as_deref(), p.link.as_deref())).collect();
        // Several pins can match one program's window (each with its own app ID): the best
        // match wins, the window's own app ID first, then a pin that names only the program.
        let rank = |pi: usize, t: &Task| -> Option<u8> {
            let p = &self.pins[pi];
            if !apps::belongs(p.app_id.as_deref(), p.exe.as_deref(), t) {
                return None;
            }
            Some(match (p.app_id.as_deref(), t.aumid.as_deref()) {
                (Some(a), Some(w)) if a.eq_ignore_ascii_case(w) => 0,
                (None, _) => 1,
                (Some(a), _) if apps::path_like(a) => 1,
                _ => 2,
            })
        };
        let (combine, windows_on) = (self.store.config().combine, self.store.config().windows_on);
        // The main screen comes first (`glass::screens`).
        let screens: Vec<isize> = self.bars.iter().map(|b| b.screen.handle).collect();
        let (mut buttons, mut items, mut docks) = (Vec::new(), Vec::new(), Vec::new());
        for (screen, fits) in screens.iter().zip(&fits) {
            let from = buttons.len();
            let mut dock = self.tracker.buttons(&pins, |t| !self.sofa_windows.contains(&t.hwnd), rank, layout::showing(windows_on, *screen, &screens), layout::combining(combine, *fits));
            // Running apps in the order they were dragged into, the others after, as they opened.
            dock.sort_by_key(|b| (b.pin.is_none(), if b.pin.is_none() { logic::place(&self.loose, &b.group) } else { 0 }));
            for b in dock {
                if let Some(it) = self.item_of(&b) {
                    buttons.push(b);
                    items.push(it);
                }
            }
            docks.push(from..buttons.len());
        }
        // Once for each icon: the docks share most of them.
        let mut asked = HashSet::new();
        for it in &items {
            if asked.insert(it.icon_key.as_str()) {
                self.want_icon(it);
            }
        }
        // A window on another screen now may leave the lists as they were: only whose is what.
        let changed = items != self.items || buttons != self.buttons || !self.bars.iter().map(|b| &b.items).eq(&docks);
        // The keyboard's row (the first dock), laid out from the old buttons and ranges: `hits` is
        // from the last draw, which a rebuild before this one may have outrun.
        let row: Vec<Spot> = if changed && self.pad.is_some() { crate::view::bar_layout(self, 0).places.iter().map(|p| crate::view::spot_of(p.target)).collect() } else { Vec::new() };
        self.items = items;
        for ((b, dock), fits) in self.bars.iter_mut().zip(docks).zip(fits) {
            (b.items, b.fits) = (dock, fits);
        }
        let old = std::mem::replace(&mut self.buttons, buttons);
        if changed {
            self.follow_items(&old, &row);
        }
        self.fit_overflow();
        changed
    }

    /// What the dock shows for a button.
    fn item_of(&self, b: &Button) -> Option<Item> {
        if let Some(i) = b.pin {
            let p = self.pins.get(i)?;
            let entry = self.entries.iter().position(|e| p.app_id.as_deref().is_some_and(|a| a.eq_ignore_ascii_case(&e.app_id)) || (p.app_id.is_none() && p.exe.is_some() && e.exe == p.exe));
            return Some(Item { key: b.group.clone(), name: p.name.clone(), pin: Some(i), entry, windows: b.windows.clone(), exe: p.exe.clone(), aumid: p.app_id.clone(), icon_key: format!("pin:{}", Launch::of_pin(p).map(|l| l.describe()).unwrap_or_default()) });
        }
        let t = self.tracker.tasks.iter().find(|t| b.windows.first() == Some(&t.hwnd))?;
        let entry = self.entries.iter().position(|e| apps::belongs(Some(&e.app_id), e.exe.as_deref(), t));
        let name = entry.map(|e| self.entries[e].name.clone()).unwrap_or_else(|| if t.exe.is_empty() || self.qa { t.title.clone() } else { apps::program_name(&t.exe) });
        Some(Item { key: b.group.clone(), name, pin: None, entry, windows: b.windows.clone(), exe: (!t.exe.is_empty()).then(|| t.exe.clone()), aumid: t.aumid.clone(), icon_key: b.group.clone() })
    }

    /// How many app buttons dock `i` has room for, when that decides which windows combine.
    fn room_for_apps(&mut self, i: usize) -> usize {
        if self.store.config().combine == config::Combine::WhenFull { crate::view::app_room(self, i) } else { 0 }
    }

    /// The tray, the status or the scale changed: a dock with room for more or fewer apps now
    /// gets its buttons again. Not here: this can be in the middle of a draw.
    pub fn check_room(&mut self) {
        if (0..self.bars.len()).any(|i| self.room_for_apps(i) != self.bars[i].fits) {
            crate::post(self.main.0 as isize, crate::messages::WM_REFRESH, 0);
        }
    }

    /// Which of `items` are dock `bar`'s.
    pub fn dock(&self, bar: usize) -> Range<usize> {
        self.bars.get(bar).map_or(0..0, |b| b.items.clone())
    }

    /// Where a button of dock `bar` is now. None when it is gone from that dock.
    pub fn item(&self, bar: usize, id: &ButtonId) -> Option<usize> {
        taskgroup::find_on(&self.buttons, &self.dock(bar), id)
    }

    fn dock_buttons(&self, bar: usize) -> &[Button] {
        self.buttons.get(self.dock(bar)).unwrap_or_default()
    }

    /// What the button at `i` is called: its app, or its window's title when it has a button of
    /// its own (`Item::name` stays the app's).
    pub fn caption(&self, i: usize) -> String {
        let (Some(b), Some(it)) = (self.buttons.get(i), self.items.get(i)) else { return String::new() };
        let title = b.windows.first().and_then(|w| self.tracker.tasks.iter().find(|t| t.hwnd == *w)).map_or("", |t| t.title.as_str());
        b.id.caption(title, &it.name).to_owned()
    }

    /// What to keep of the button at `i` beyond this message.
    pub fn id_of(&self, i: usize) -> Option<ButtonId> {
        self.buttons.get(i).map(|b| b.id.clone())
    }

    /// The buttons changed: whatever names one by its place (the pointer, a press, where it was
    /// drawn) stays with that app wherever it is now on the same dock, and goes when the app is
    /// gone. So does a menu, previews or a drag of a button that is gone.
    fn follow_items(&mut self, old: &[Button], row: &[Spot]) {
        let is = &self.buttons;
        let docks: Vec<Range<usize>> = self.bars.iter().map(|b| b.items.clone()).collect();
        let spot = |bar: usize, s: Spot| match s {
            Spot::Item(i) => taskgroup::follow(old, i, is, docks.get(bar)?).map(Spot::Item),
            s => Some(s),
        };
        self.hover = self.hover.and_then(|(b, s)| Some((b, spot(b, s)?)));
        self.press = self.press.and_then(|(b, s, x)| Some((b, spot(b, s)?, x)));
        // The keyboard's row (the first dock's) as it was, by today's names.
        let focus = self.pad.and_then(|p| row.iter().position(|s| *s == p));
        let row: Vec<Option<Spot>> = row.iter().map(|s| spot(0, *s)).collect();
        self.pad = self.pad.map(|s| spot(0, s).unwrap_or(Spot::Launcher));
        for (n, b) in self.bars.iter_mut().enumerate() {
            b.hits = b.hits.iter().filter_map(|(s, r)| Some((spot(n, *s)?, *r))).collect();
        }
        if self.drag.as_ref().is_some_and(|(bar, id)| self.item(*bar, id).is_none()) {
            self.drag = None;
        }
        let gone = match (&self.menu_on, &self.popup.kind) {
            (Some(MenuOn::Item(id)), _) | (_, Some(PopupKind::Previews { item: id, .. })) => self.item(self.popup.bar, id).is_none(),
            _ => false,
        };
        if gone {
            self.hide_popup();
        }
        // The focused button may be gone or no longer on the dock.
        if let Some(at) = focus {
            let new: Vec<Spot> = crate::view::bar_layout(self, 0).places.iter().map(|p| crate::view::spot_of(p.target)).collect();
            self.pad = crate::layout::after_rebuild(&row, at, &new, Spot::More).or(self.pad);
        }
    }

    /// Asks the `icons` thread for a button's icon if it has none yet.
    fn want_icon(&mut self, it: &Item) {
        if let Some(e) = it.entry.and_then(|e| self.entries.get(e))
            && let Some(png) = &e.icon
        {
            // Found once: the disk is not asked again at each rebuild.
            if matches!(self.icon_files.get(&it.icon_key), Some(IconState::Ready(p)) if p == png) {
                return;
            }
            if !self.bad_icons.contains(png) && png.exists() {
                self.icon_files.insert(it.icon_key.clone(), IconState::Ready(png.clone()));
                // The rebuild alone may change no button, and so draw none.
                self.dirty_bars();
                return;
            }
        }
        if self.icon_files.contains_key(&it.icon_key) {
            return;
        }
        let saved = apps::icon_file(&self.cache, &it.icon_key);
        // One saved for a process number may be another program's, from an earlier run.
        if !self.bad_icons.contains(&saved) && saved.exists() && !it.icon_key.starts_with("pid:") {
            self.icon_files.insert(it.icon_key.clone(), IconState::Ready(saved));
            self.dirty_bars();
            return;
        }
        let mut sources = Vec::new();
        if let Some(pi) = it.pin {
            let p = &self.pins[pi];
            if let Some(l) = &p.link {
                sources.push(IconSource::Shell(l.clone()));
            }
            if let Some(a) = &p.app_id {
                sources.push(IconSource::Shell(format!("shell:AppsFolder\\{a}")));
            }
        } else if let Some(a) = &it.aumid {
            sources.push(IconSource::Shell(format!("shell:AppsFolder\\{a}")));
        }
        // QA's stand-ins are all glassbar.exe; the icon they were given is on the window.
        if self.qa
            && let Some(&w) = it.windows.first()
        {
            sources.push(IconSource::Window(w));
        }
        if let Some(e) = &it.exe {
            sources.push(IconSource::Exe(e.clone()));
            sources.push(IconSource::Shell(e.clone()));
        }
        if let Some(&w) = it.windows.first() {
            sources.push(IconSource::Window(w));
        }
        self.icon_files.insert(it.icon_key.clone(), IconState::Pending);
        self.icons.ask(&it.icon_key, sources);
    }

    /// Icons the `icons` thread saved.
    pub fn icons_ready(&mut self) {
        for s in self.icons.take() {
            if s.window_gone {
                // Asked again with a window that is there: the closed one is not listed by then.
                self.icon_files.remove(&s.key);
                crate::post(self.main.0 as isize, crate::messages::WM_REFRESH, 0);
                continue;
            }
            if s.file.is_some() {
                // The file may have been saved again where one could not be read.
                self.gfx.retry_failed();
            }
            self.icon_files.insert(s.key, s.file.map_or(IconState::Failed, IconState::Ready));
        }
        self.dirty_bars();
    }

    /// A button's icon file could not be loaded. A deleted one is fetched again; one that is
    /// there but unreadable is passed over once, then left to the app glyph.
    pub fn icon_load_failed(&mut self, key: &str, path: &Path) {
        crate::log(&format!("icon not loaded {key}"));
        if !path.exists() || self.bad_icons.insert(path.to_path_buf()) {
            self.icon_files.remove(key);
            crate::post(self.main.0 as isize, crate::messages::WM_REFRESH, 0);
        } else {
            self.icon_files.insert(key.to_owned(), IconState::Failed);
        }
    }

    pub fn icon_of(&self, key: &str) -> Option<&PathBuf> {
        match self.icon_files.get(key) {
            Some(IconState::Ready(p)) => Some(p),
            _ => None,
        }
    }

    /// The window of an item that is in front, if any.
    pub fn active_window(&self, i: usize) -> Option<isize> {
        self.items.get(i)?.windows.iter().copied().find(|w| *w == self.tracker.foreground)
    }

    pub fn flashing(&self, i: usize) -> bool {
        self.items.get(i).is_some_and(|it| it.windows.iter().any(|w| self.tracker.flashing.contains(w)))
    }

    /// Reads the open windows and builds the buttons again. True when either changed.
    pub fn read_windows(&mut self) -> bool {
        let fg_before = self.tracker.foreground;
        let changed = self.tracker.refresh();
        if self.tracker.foreground != fg_before {
            self.last_active.insert(self.tracker.foreground, now());
        }
        let rebuilt = self.rebuild();
        changed || rebuilt
    }

    /// Another window is in front: one already listed is marked active and drawn at once. The
    /// full read follows on its timer and asks Windows the same question, so the two agree.
    pub fn mark_front(&mut self) {
        // SAFETY: reads which window is in front.
        let fg = unsafe { GetForegroundWindow() }.0 as isize;
        if !logic::moves_mark(fg, self.tracker.foreground, self.tracker.tasks.iter().map(|t| t.hwnd)) {
            return;
        }
        crate::log(&format!("front {fg}"));
        self.tracker.foreground = fg;
        self.tracker.flashing.retain(|w| *w != fg);
        self.last_active.insert(fg, now());
        self.dirty_bars();
        // Open previews mark the window in front too.
        self.popup.dirty = true;
    }

    /// Windows changed (the shell hook, a foreground or minimize event).
    pub fn windows_changed(&mut self) {
        if self.read_windows() {
            self.dirty_bars();
            if let Some(PopupKind::Previews { item, .. }) = &self.popup.kind
                && let Some(i) = self.item(self.popup.bar, item)
            {
                self.show_previews(i);
            }
        }
        self.check_covered();
    }

    /// The pointer is on another spot: only the dock it left and the one it came to look
    /// different. False when it is where it was.
    pub fn set_hover(&mut self, on: Option<(usize, Spot)>) -> bool {
        if on == self.hover {
            return false;
        }
        for (bar, _) in self.hover.into_iter().chain(on) {
            if let Some(b) = self.bars.get_mut(bar) {
                b.dirty = true;
            }
        }
        self.hover = on;
        true
    }

    pub fn dirty_bars(&mut self) {
        for b in &mut self.bars {
            b.dirty = true;
        }
    }

    // ---------- Screens ----------

    /// Whether the program in front covers a whole screen (a game, a video): the dock on that
    /// screen steps aside until it does not.
    pub fn check_covered(&mut self) {
        // The window in front now (the tracker's may lag behind a game taking the screen).
        // SAFETY: reads which window is in front.
        let now_fg = unsafe { GetForegroundWindow() }.0 as isize;
        let fg = if now_fg != 0 { now_fg } else { self.tracker.foreground };
        // Full screen as Windows sees it too (a game, a presentation), as the taskbar does.
        // (Not for Sofa, which Windows may also count as full screen: see covers_screen.)
        let sofa = fg != 0 && crate::tasks::class_of(HWND(fg as *mut _)) == "SofaNative";
        // Windows' own overlays (the input experience behind the emoji panel and the touch
        // keyboard, Start, search) can be in front as a screen-sized window that shows nothing:
        // Windows then reports full screen too, but no program is. The dock stays usable.
        let overlay = fg != 0 && shell_overlay(HWND(fg as *mut _));
        let busy = !self.qa && !sofa && !overlay && crate::platform::full_screen_busy();
        // With "Show over full-screen windows", only a game (or a presentation) puts the dock
        // away: a video or an app filling the screen keeps it, as if it were not full screen.
        let over = self.store.flag("overFullScreen");
        let full = fg != 0 && !self.qa && (busy || (covers_screen(HWND(fg as *mut _)) && !(over && !game_window(HWND(fg as *mut _)))));
        let on = if full { glass::screen_of_window(HWND(fg as *mut _)).map(|s| s.handle) } else { None };
        if !self.qa {
            crate::garden::front_changed(self, fg);
        }
        crate::watch_edge(self.main, self.hides());
        for i in 0..self.bars.len() {
            // A program that came forward may have put its topmost window over the edge strip.
            if let Some(e) = self.bars[i].edge.filter(|_| !self.bar_wanted(i)) {
                // SAFETY: restacks our own window without moving or activating it.
                unsafe {
                    let _ = SetWindowPos(e, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
                }
            }
            let covered = on == Some(self.bars[i].screen.handle);
            if covered != self.bars[i].covered {
                self.bars[i].covered = covered;
                self.place_bar(i);
            }
            // For what `front_changed` noted; `place_bar` has done it for a newly covered screen.
            crate::garden::sync(self, i);
        }
    }

    /// Whether the docks hide until the pointer brings them out (auto-hide).
    pub fn hides(&self) -> bool {
        self.store.flag("autoHide") && !self.qa
    }

    /// Whether a dock should be up: always, or with auto-hide while the pointer brought it out,
    /// the launcher is open, or a panel or menu of it is. The launcher, a panel or a menu bring
    /// it up even over a full-screen program: they belong to it and would float alone.
    pub fn bar_wanted(&self, i: usize) -> bool {
        let auto = self.hides();
        let b = &self.bars[i];
        let panel = self.popup.bar == i && self.popup.kind.as_ref().is_some_and(PopupKind::sticky);
        let asked = self.launcher.open || panel || self.menu_on.is_some() || (i == 0 && self.pad.is_some());
        asked || (!b.covered && (!auto || b.out))
    }

    /// Puts a dock where it belongs and shows or hides it. With auto-hide it slides out from the
    /// screen's edge and back (`slide_step`); otherwise it just shows.
    pub fn place_bar(&mut self, i: usize) {
        let auto = self.hides();
        let show = self.bar_wanted(i);
        let b = &mut self.bars[i];
        if !auto || b.covered {
            b.shown = if show { 1.0 } else { 0.0 };
        }
        let target = if show { 1.0 } else { 0.0 };
        let moving = (b.shown - target).abs() > 0.001;
        if moving || (b.shown > 0.0) != show {
            crate::log(&format!("dock {i} {} (launcher {}, covered {}, out {})", if show { "up" } else { "down" }, self.launcher.open, b.covered, b.out));
        }
        if !show {
            self.shelf_cancel();
        }
        let b = &self.bars[i];
        let r = crate::view::bar_frame(self, &b.screen).edge_window(show);
        // (A QA run's dock is not at the screen's edge.)
        let on = if show { !self.qa } else { auto && !b.covered };
        // SAFETY: moves and shows our own window without activating it.
        unsafe {
            if let Some(e) = b.edge {
                let _ = SetWindowPos(e, Some(if show { b.hwnd } else { HWND_TOPMOST }), r.x as i32, r.y as i32, r.w as i32, r.h as i32, SWP_NOACTIVATE);
                let _ = ShowWindow(e, if on { SW_SHOWNA } else { SW_HIDE });
            }
        }
        self.bars[i].dirty = true;
        if show && crate::watch_status(self.main, true) {
            self.status_tick();
        }
        self.bars[i].slid_at = slide_clock(self.bars[i].shown, self.bars[i].slid_at, crate::now());
        // No slide without motion or unseen (locked), nor without a thread to pace it.
        if moving && (self.gfx.away || !crate::glass::motion_allowed(self.gfx.software()) || !crate::start_slide(self.main)) {
            self.bars[i].shown = target;
        }
        self.move_bar(i);
    }

    /// Moves a dock window to where its slide has got to, showing or hiding it.
    fn move_bar(&mut self, i: usize) {
        let edge = crate::view::edge(self);
        let fall = crate::view::bar_frame(self, &self.bars[i].screen).window.h;
        let b = &mut self.bars[i];
        let t = b.shown.clamp(0.0, 1.0);
        // Ease out coming out, ease in going away.
        let drop = edge.slide(t, fall) as i32;
        b.slide_y = drop;
        let visible = t > 0.0;
        // SAFETY: moves and shows our own window without activating it.
        unsafe {
            let flags = SWP_NOACTIVATE | if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            let _ = SetWindowPos(b.hwnd, Some(HWND_TOPMOST), b.x, b.y + drop - edge.inset(b.room as f32) as i32, b.w, b.h + b.room, flags);
        }
        crate::garden::sync(self, i);
        crate::garden::under_popups(self, i);
        // Not one about to slide out either.
        if (0..self.bars.len()).all(|n| self.bars[n].shown <= 0.0 && !self.bar_wanted(n)) {
            crate::watch_status(self.main, false);
        }
        if !visible {
            // A hidden dock costs nothing: no screen duplication kept open (it can also keep a
            // full-screen game from going straight to the screen).
            if self.bars[i].behind.take().is_some() {
                crate::show_in_captures(self);
                crate::trim_soon(self.main);
            }
            let b = &mut self.bars[i];
            b.behind_tried = -1e9;
            b.maps_for = None;
        }
        if !visible {
            // Away: the strip at the screen's edge brings it out again (it was hidden while up).
            let auto = self.hides();
            if let Some(e) = self.bars[i].edge
                && auto
                && !self.bars[i].covered
            {
                // SAFETY: shows our own window without activating it.
                unsafe {
                    let _ = ShowWindow(e, SW_SHOWNA);
                }
            }
            // Its pop-up goes with it, unless the dock is about to slide up for that pop-up (a
            // panel open while the docks were made again).
            if self.popup.bar == i && self.popup.kind.is_some() && !self.bar_wanted(i) {
                self.hide_popup();
            }
        }
    }

    /// One step of the docks' slides (about 150 ms each way) and the gardens' fades. True while
    /// any still moves.
    pub fn slide_step(&mut self) -> bool {
        let t = now();
        let mut moving = false;
        let mut stepped = false;
        for i in 0..self.bars.len() {
            let target = if self.bar_wanted(i) { 1.0 } else { 0.0 };
            let b = &mut self.bars[i];
            let dt = (t - b.slid_at) as f32;
            b.slid_at = t;
            if b.shown == target {
                continue;
            }
            stepped = true;
            b.shown = slid(b.shown, target, dt);
            if b.shown == target {
                // Drawn once more where it came to rest: assistive programs are told where it is.
                b.dirty |= target > 0.0;
            }
            moving |= b.shown != target;
            self.move_bar(i);
        }
        if stepped {
            crate::perf_frame(crate::Motion::Slide);
        }
        for i in 0..self.bars.len() {
            if self.bars[i].garden.fading {
                crate::garden::sync(self, i);
            }
        }
        moving || self.bars.iter().any(|b| b.garden.fading)
    }

    /// Ends the docks' slides where they were going, each exactly shown or hidden: the session
    /// is locked, the PC goes to sleep, Glassbar quits, or a slide took too long.
    pub fn finish_slide(&mut self) {
        for i in 0..self.bars.len() {
            let target = if self.bar_wanted(i) { 1.0 } else { 0.0 };
            let b = &mut self.bars[i];
            if b.shown != target {
                b.shown = target;
                b.dirty |= target > 0.0;
                self.move_bar(i);
            }
        }
        // Before the fades: one of them may need the frames again.
        crate::stop_slide(self.main);
        for i in 0..self.bars.len() {
            crate::garden::finish_fade(self, i);
        }
    }

    /// The pointer reached the dock's edge of an auto-hidden dock's screen.
    pub fn bring_out(&mut self, i: usize) {
        // (Over something full screen the pointer at the edge belongs to it, as with the taskbar.)
        if i < self.bars.len() && !self.bars[i].out && !self.bars[i].covered {
            self.bars[i].out = true;
            self.place_bar(i);
        }
    }

    /// Auto-hide: puts docks away once the pointer is off them (and their pop-up).
    pub fn put_away_check(&mut self) -> bool {
        if !self.hides() || self.launcher.open {
            return self.bars.iter().any(|b| b.out);
        }
        let mut p = POINT::default();
        // SAFETY: reads the pointer position into a local.
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        let edge = crate::view::edge(self);
        let mut any = false;
        for i in 0..self.bars.len() {
            let b = &self.bars[i];
            if !b.out {
                continue;
            }
            let bar = Rect::new(b.x as f32, b.y as f32, b.w as f32, b.h as f32);
            let near = edge.keeps_out(bar, p.x as f32, p.y as f32, 8.0) || self.on_dock(i, p);
            let on_popup = self.popup.kind.is_some() && self.popup.bar == i && p.x >= self.popup.x && p.x < self.popup.x + self.popup.w && p.y >= self.popup.y && p.y < self.popup.y + self.popup.h;
            let panel = self.popup.bar == i && self.popup.kind.as_ref().is_some_and(PopupKind::sticky);
            if near || on_popup || panel || self.menu_on.is_some() || self.press.is_some() || self.shelf_drag.is_some() || (i == 0 && self.pad.is_some()) {
                any = true;
                continue;
            }
            self.bars[i].out = false;
            self.place_bar(i);
        }
        any
    }

    // ---------- Clicks on the dock ----------

    /// The spot at window point (`x`, `y`) of a dock (its window has room beside the dock).
    pub fn spot_at(&self, bar: usize, x: f32, y: f32) -> Option<Spot> {
        let b = self.bars.get(bar)?;
        let y = y - crate::view::edge(self).inset(b.room as f32);
        b.hits.iter().find(|(_, r)| x >= r.x && x < r.right() && y >= r.y && y < r.bottom()).map(|(s, _)| *s)
    }

    /// Whether a point on the screen is on a dock or in its margin.
    pub fn on_dock(&self, i: usize, p: POINT) -> bool {
        let Some(b) = self.bars.get(i) else { return false };
        let r = crate::view::bar_frame(self, &b.screen).reach;
        let margin = !self.qa && p.x as f32 >= r.x && (p.x as f32) < r.right() && p.y as f32 >= r.y && (p.y as f32) < r.bottom();
        margin || (p.x >= b.x && p.x < b.x + b.w && p.y >= b.y && p.y < b.y + b.h)
    }

    /// The middle of a spot along the dock, on the dock's inner side, on the screen (menus and
    /// tray icons open there). One that did not fit is behind the button of the menu it is in.
    pub fn spot_screen(&self, bar: usize, spot: Spot) -> (i32, i32) {
        let Some(b) = self.bars.get(bar) else { return (0, 0) };
        let at = |spot: Spot| b.hits.iter().find(|(s, _)| *s == spot);
        let r = at(spot).or_else(|| at(Spot::More)).map_or(Rect::default(), |(_, r)| *r);
        let y = match crate::view::edge(self) {
            Edge::Bottom => b.y + r.y as i32,
            Edge::Top => b.y + b.h,
        };
        (b.x + (r.x + r.w / 2.0) as i32, y)
    }

    /// A click on the dock. `shift`, `ctrl`: the keys held.
    pub fn click(&mut self, bar: usize, spot: Spot, press: Press, middle: bool, shift: bool, ctrl: bool) {
        crate::log(&format!("click {:?} {:?}{}", spot, press, if middle { " middle" } else { "" }));
        // A second click on what opened a panel closes it; another status button turns the
        // open control center to its own page in place.
        crate::perf_opening();
        let was = self.popup.kind.clone();
        if press != Press::Right
            && let Some(target) = self.page_of(spot)
            && was.as_ref().is_some_and(PopupKind::page)
            && was.as_ref() != Some(&target)
        {
            self.page_spot = Some(spot);
            self.go_page(target);
            self.dirty_bars();
            return;
        }
        let more_open = matches!(self.menu_on, Some(MenuOn::More(_))) && self.popup.bar == bar;
        self.hide_popup();
        match spot {
            Spot::Launcher => match press {
                Press::Right => self.press_keys(&[VK_LWIN, VIRTUAL_KEY(0x58)]),
                _ => self.toggle_launcher(Some(bar)),
            },
            // A right click is the dock's menu alone.
            Spot::TaskView if press == Press::Right => {}
            Spot::Sofa if press == Press::Right => {}
            Spot::TaskView => self.press_keys(&[VK_LWIN, VK_TAB]),
            Spot::Sofa => {
                // Sofa runs once: starting it again brings the running one forward.
                if let Some(exe) = &self.sofa {
                    apps::launch(&apps::Launch::Open(exe.to_string_lossy().into_owned()), false);
                }
            }
            Spot::Item(i) => {
                if press == Press::Right {
                    self.item_menu(bar, i);
                } else if middle || (shift && press == Press::Left) {
                    self.open_new(i, ctrl && shift);
                } else {
                    self.activate_item(i);
                }
            }
            Spot::Chevron => self.show_overflow(bar),
            Spot::Tray(id) => {
                if let Some(icon) = self.tray_icon(id).cloned() {
                    let (x, y) = self.spot_screen(bar, spot);
                    tray::click(&icon, press, x, y);
                }
            }
            Spot::Search | Spot::More | Spot::Input | Spot::Notifications | Spot::ShowDesktop if press == Press::Right => {}
            Spot::Search => self.toggle_launcher(Some(bar)),
            Spot::More if more_open => {}
            Spot::More => self.show_more(bar),
            // The next input language, with Windows' own switcher.
            Spot::Input => status::switch_input(),
            Spot::Notifications => self.press_keys(&NOTIFICATIONS),
            Spot::ShowDesktop => self.show_desktop(),
            Spot::Net | Spot::Volume | Spot::Battery | Spot::Media | Spot::Control => {
                // The network and the speaker open their own pages; the control center's
                // button, the battery and what is playing open the quick settings. The page
                // opens as itself: never a frame of the quick settings first.
                match self.page_of(spot) {
                    _ if press == Press::Right => {}
                    None => self.press_keys(&QUICK_SETTINGS),
                    Some(kind) if !was.is_some_and(|k| k.page()) => {
                        self.page_spot = Some(spot);
                        self.open_panel(bar, kind, spot);
                    }
                    Some(_) => {}
                }
            }
            Spot::Clock if press != Press::Right && !self.store.flag("glassPanels") => self.press_keys(&NOTIFICATIONS),
            Spot::Clock => {
                if press != Press::Right && !matches!(was, Some(PopupKind::Calendar { .. })) {
                    self.open_panel(bar, PopupKind::Calendar { month: 0 }, spot);
                }
            }
            Spot::MediaPlay => {
                if press != Press::Right {
                    self.media_command(crate::media::Cmd::Toggle);
                }
            }
        }
        if press == Press::Right && !matches!(spot, Spot::Item(_) | Spot::Tray(_) | Spot::Launcher) {
            self.bar_menu(bar, spot);
        }
        self.dirty_bars();
    }

    pub(super) fn press_keys(&self, keys: &[VIRTUAL_KEY]) {
        crate::log(&format!("action keys {:?}", keys.iter().map(|k| k.0).collect::<Vec<_>>()));
        if !self.qa {
            crate::platform::press(keys);
        }
    }

    /// Shows the desktop (Win+D), from the corner of the screen.
    pub fn show_desktop(&self) {
        self.press_keys(&[VK_LWIN, VIRTUAL_KEY(0x44)]);
    }

    /// Left click on a button: start the app, bring its window forward, minimize it when it is
    /// in front already, or go to its next window.
    pub fn activate_item(&mut self, i: usize) {
        let Some(it) = self.items.get(i).cloned() else { return };
        if it.windows.is_empty() {
            self.open_new(i, false);
            return;
        }
        let fg = self.tracker.foreground;
        if let Some(pos) = it.windows.iter().position(|w| *w == fg) {
            if it.windows.len() == 1 {
                crate::log(&format!("action minimize {}", it.name));
                crate::tasks::minimize(fg);
            } else {
                let next = it.windows[(pos + 1) % it.windows.len()];
                crate::log(&format!("action activate {} {}", it.name, (pos + 1) % it.windows.len()));
                crate::tasks::activate(next);
            }
        } else {
            self.activate_last(i);
        }
        self.tracker.flashing.retain(|w| !it.windows.contains(w));
    }

    /// Brings the window of a button's app that was used last forward.
    pub fn activate_last(&mut self, i: usize) {
        let Some(it) = self.items.get(i) else { return };
        if !it.windows.is_empty() {
            let w = it.windows.iter().copied().max_by(|a, b| self.last_active.get(a).unwrap_or(&0.0).total_cmp(self.last_active.get(b).unwrap_or(&0.0))).unwrap_or(it.windows[0]);
            let n = it.windows.iter().position(|x| *x == w).unwrap_or(0);
            crate::log(&format!("action activate {} {}", it.name, n));
            crate::tasks::activate(w);
        }
    }

    /// What starts a button's app again (a new window).
    pub fn launch_of(&self, i: usize) -> Option<Launch> {
        let it = self.items.get(i)?;
        if let Some(p) = it.pin.and_then(|p| self.pins.get(p)) {
            return Launch::of_pin(p);
        }
        if let Some(e) = it.entry.and_then(|e| self.entries.get(e)) {
            return Some(Launch::AppId(e.app_id.clone()));
        }
        it.exe.clone().map(Launch::Open)
    }

    pub fn open_new(&mut self, i: usize, admin: bool) {
        if let Some(l) = self.launch_of(i) {
            apps::launch(&l, admin);
        }
    }

    /// Pins a button's app, or unpins it.
    pub fn toggle_pin(&mut self, i: usize) {
        let Some(it) = self.items.get(i).cloned() else { return };
        match it.pin {
            Some(p) => {
                crate::log(&format!("action unpin {}", it.name));
                self.pins.remove(p);
            }
            None => {
                crate::log(&format!("action pin {}", it.name));
                let pin = match it.entry.and_then(|e| self.entries.get(e)) {
                    Some(e) => Pin::from_entry(e),
                    None => Pin { name: it.name.clone(), app_id: it.aumid.clone(), exe: it.exe.clone(), link: None },
                };
                self.pins.push(pin);
            }
        }
        self.save_pins();
        self.rebuild();
        self.dirty_bars();
    }

    /// Moves a button to another's place (dragging): a pinned one among the pins, a running
    /// unpinned one among those. An app moves with all its buttons.
    pub fn move_item(&mut self, from: usize, to: usize) {
        let (Some(f), Some(t), Some(dock)) = (self.items.get(from), self.items.get(to), self.bars.iter().map(|b| b.items.clone()).find(|d| d.contains(&from))) else { return };
        match (f.pin, t.pin) {
            (Some(f), Some(t)) if f != t => {
                let p = self.pins.remove(f);
                self.pins.insert(t, p);
            }
            (None, None) if f.key != t.key => {
                let shown: Vec<String> = self.items[dock].iter().filter(|it| it.pin.is_none()).map(|it| it.key.clone()).collect();
                logic::reorder(&mut self.loose, &shown, &f.key, &t.key);
            }
            _ => return,
        }
        let pin = t.pin;
        self.rebuild();
        if let Some((bar, id)) = self.drag.take() {
            self.drag = Some((bar, taskgroup::dragged(self.dock_buttons(bar), id, pin)));
        }
        self.dirty_bars();
    }

    /// Which button the dragged one takes the place of with the pointer at `x` on its dock
    /// (`taskgroup::drop_slot`).
    pub fn drag_slot_at(&self, x: f32) -> Option<usize> {
        let (bar, id) = self.drag.as_ref()?;
        let row = self.bars.get(*bar)?.hits.iter().filter_map(|(s, r)| if let Spot::Item(i) = s { Some((*i, r.x, r.x + r.w)) } else { None });
        taskgroup::drop_slot(&self.buttons, &row.collect::<Vec<_>>(), self.item(*bar, id)?, x)
    }

    /// Closes what the menu of a button on dock `bar` was made for (`taskgroup::windows_of`).
    pub fn close_item(&mut self, bar: usize, id: &ButtonId) {
        let Some(it) = self.item(bar, id).and_then(|i| self.items.get(i)) else { return };
        let windows = taskgroup::windows_of(self.dock_buttons(bar), id);
        crate::log(&format!("action close {} {}", it.name, windows.len()));
        for w in windows {
            crate::tasks::close(w);
        }
    }

    /// The wheel over dock `bar`'s `spot`: the volume, or that of what is playing, 2 points a
    /// notch, and the tooltip says what it is now.
    pub fn wheel(&mut self, bar: usize, spot: Spot, delta: i32) {
        let on = match spot {
            Spot::Volume => WheelOn::Volume,
            Spot::Media | Spot::MediaPlay => WheelOn::Media,
            _ => return,
        };
        // A slider being dragged wins.
        let step = 2 * self.notches.add(on, delta);
        if step == 0 || self.popup.slide.is_some() {
            return;
        }
        self.wheeled = bar;
        if spot == Spot::Volume {
            if let Some(v) = status::nudge_volume(step, self.status.volume) {
                self.status.volume = Some(v);
                self.popup.dirty = true;
                self.dirty_bars();
                // (A resting pointer's tooltip must not come over the answer.)
                crate::stop_hover_timer(self.main);
                self.hover_popup(bar, spot);
            }
        } else if let Some(p) = &self.playing {
            crate::mixer::nudge_app_volume(&p.app, step, self.main.0 as isize);
        }
    }

    /// The level of what is playing came back from the wheel (`WM_APP_VOLUME`).
    pub fn app_volume_stepped(&mut self) {
        // Only while the pointer is still on what is playing: elsewhere another tooltip or
        // previews may be up.
        if let Some((name, level)) = crate::mixer::take_stepped()
            && let Some((bar, spot @ (Spot::Media | Spot::MediaPlay))) = self.hover
            && bar == self.wheeled
            && self.tooltip_allowed()
        {
            crate::stop_hover_timer(self.main);
            let now = level.map_or_else(|| "Muted".to_owned(), |v| format!("Volume {v}%"));
            self.show_label(bar, spot, format!("{name}  ·  {now}"));
        }
    }

    /// A controller button (`pad::…`). The PS or Guide button brings the first dock out with a
    /// focus ring on its first button, or puts everything away; the d-pad moves the ring, ✕ / A
    /// presses what it is on, ○ / B goes back. The launcher and the panels answer first.
    pub fn pad_button(&mut self, b: u32) {
        use crate::pad::*;
        crate::log(&format!("pad {b}"));
        if self.launcher.open {
            match b {
                UP => {
                    self.launcher_key(0x26, false);
                }
                DOWN => {
                    self.launcher_key(0x28, false);
                }
                A => {
                    self.launcher_key(0x0D, false);
                }
                B => self.close_launcher(),
                GUIDE => self.put_everything_away(),
                _ => {}
            }
            return;
        }
        if self.popup.kind.as_ref().is_some_and(PopupKind::sticky) {
            match b {
                B => {
                    self.hide_popup();
                    self.dirty_bars();
                }
                GUIDE => self.put_everything_away(),
                _ => {}
            }
            return;
        }
        if b == GUIDE {
            if self.pad.is_some() {
                self.put_everything_away();
                return;
            }
            // Over a game or anything else full screen the button belongs to it.
            if self.bars.is_empty() || self.bars[0].covered {
                return;
            }
            self.pad = self.pad_spots().first().copied();
            self.bars[0].out = true;
            self.place_bar(0);
            self.dirty_bars();
            return;
        }
        let Some(at) = self.pad else {
            if b == MENU {
                self.open_launcher(Some(0));
            }
            return;
        };
        match b {
            LEFT | RIGHT => {
                let spots = self.pad_spots();
                let n = spots.iter().position(|s| *s == at).unwrap_or(0);
                let n = if b == LEFT { n.saturating_sub(1) } else { (n + 1).min(spots.len().saturating_sub(1)) };
                self.pad = spots.get(n).copied();
                self.dirty_bars();
            }
            A => {
                self.click(0, at, tray::Press::Left, false, false, false);
                // An app opened or came forward: the dock's work is done. A panel or the launcher
                // opened: the ring stays for when it closes.
                let opened = self.launcher.open || self.popup.kind.as_ref().is_some_and(PopupKind::sticky);
                if !opened {
                    self.put_everything_away();
                }
            }
            B => self.put_everything_away(),
            MENU => self.open_launcher(Some(0)),
            _ => {}
        }
    }

    /// The first dock's buttons, left to right: where the focus ring can go.
    fn pad_spots(&self) -> Vec<Spot> {
        let Some(b) = self.bars.first() else { return Vec::new() };
        let mut hits: Vec<(Spot, Rect)> = b.hits.clone();
        hits.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        hits.dedup_by_key(|h| h.0);
        hits.into_iter().map(|(s, _)| s).collect()
    }

    pub(super) fn bar_under_pointer(&self) -> usize {
        let mut p = POINT::default();
        // SAFETY: reads the pointer position into a local.
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        self.bars.iter().position(|b| p.x >= b.screen.area.left && p.x < b.screen.area.right && p.y >= b.screen.area.top && p.y < b.screen.area.bottom).unwrap_or(0)
    }
}

/// Whether a window covers its whole screen (a full-screen game or video).
/// A window that sits over the screen without being a program's: hidden or cloaked (DWM keeps
/// it, but nothing of it shows), or an overlay of Windows' own shell (the input experience
/// behind the emoji panel and touch keyboard, Start, search: system apps' CoreWindows). A
/// Store game's CoreWindow is not one: it comes from elsewhere.
pub(super) fn shell_overlay(h: HWND) -> bool {
    // SAFETY: reads a window's state.
    let visible = unsafe { IsWindowVisible(h) }.as_bool();
    if !visible || crate::tasks::cloaked(h) {
        return true;
    }
    if crate::tasks::class_of(h) != "Windows.UI.Core.CoreWindow" {
        return false;
    }
    let mut pid = 0u32;
    // SAFETY: writes the window's process ID into a local.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    crate::tasks::exe_of(pid).contains("\\windows\\systemapps\\")
}

/// Whether a full-screen window is a game's: one Windows' Game Bar knows, or a program from a
/// game library's folder. (A Direct3D game that takes the screen for itself is found by
/// `full_screen_busy` too.)
fn game_window(h: HWND) -> bool {
    const LIBRARIES: [&str; 8] = ["\\steamapps\\", "\\epic games\\", "\\xboxgames\\", "\\gog galaxy\\games\\", "\\riot games\\", "\\ea games\\", "\\ubisoft game launcher\\games\\", "\\battle.net\\"];
    let mut pid = 0u32;
    // SAFETY: writes the window's process ID into a local.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    let exe = crate::tasks::exe_of(pid);
    LIBRARIES.iter().any(|l| exe.contains(l)) || crate::platform::known_game(&exe)
}

pub fn covers_screen(h: HWND) -> bool {
    if shell_overlay(h) {
        return false;
    }
    let class = crate::tasks::class_of(h);
    // Sofa fills the screen but is a home screen, not a game: the dock comes out over it.
    if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "SofaNative") || class.starts_with("Glassbar") {
        return false;
    }
    // A maximized window with a title bar is not full screen, though it reaches past the
    // screen's edges (by its borders) when nothing reserves the bottom (auto-hide): the dock
    // still comes out over it. (Games maximize without one, and stay full screen.)
    // SAFETY: reads a window's state and style.
    let titled = unsafe { (GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION.0) == WS_CAPTION.0 };
    // SAFETY: reads a window's state.
    if titled && unsafe { IsZoomed(h) }.as_bool() {
        return false;
    }
    let mut r = RECT::default();
    // SAFETY: reads into a local.
    if unsafe { GetWindowRect(h, &mut r) }.is_err() {
        return false;
    }
    glass::screen_of_window(h).is_some_and(|s| r.left <= s.area.left && r.top <= s.area.top && r.right >= s.area.right && r.bottom >= s.area.bottom)
}
