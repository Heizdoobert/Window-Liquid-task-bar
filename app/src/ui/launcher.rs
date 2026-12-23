//! The launcher: opening it in Start's place, searching, its keys and rows.

use super::*;
use crate::layout::Edge;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LSpot {
    Row(usize),
    Power,
}

pub struct Launcher {
    pub hwnd: HWND,
    pub surface: Option<Surface>,
    pub open: bool,
    pub query: String,
    pub rows: Vec<Found>,
    /// Where each section starts, and its title (the empty launcher: Recent, All apps).
    pub sections: Vec<(usize, &'static str)>,
    pub sel: usize,
    pub scroll: f32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f32,
    pub hits: Vec<(LSpot, Rect)>,
    pub hover: Option<LSpot>,
    pub dirty: bool,
    pub opened_at: f64,
    /// The window in front before the launcher opened: it gets the keyboard back when the
    /// launcher closes with the keyboard still in it (Esc, Win again), instead of whichever
    /// window Windows picks next.
    pub before: isize,
    /// When the Windows key last opened or closed it (ms).
    pub toggled_at: f64,
}

impl App {
    pub fn toggle_launcher(&mut self, bar: Option<usize>) {
        // Presses quicker than anyone means them (the key held down, or mashed) are dropped:
        // each one would move the keyboard and make the glass again for a frame.
        let t = now();
        if t - self.launcher.toggled_at < 150.0 {
            return;
        }
        self.launcher.toggled_at = t;
        // A panel or menu of the dock is open: Start puts all of it away, as Windows' Start
        // closes its flyouts, instead of opening the search over them.
        let panel = self.popup.kind.as_ref().is_some_and(PopupKind::sticky);
        if !self.launcher.open && (panel || self.menu_on.is_some()) {
            self.put_everything_away();
            return;
        }
        if self.launcher.open {
            self.close_launcher();
        } else {
            self.open_launcher(bar);
        }
    }

    /// Windows' Start menu opened all the same (`startwatch`): the launcher takes its place.
    /// Windows lets nothing come in front of Start while it opens, so Start gets Esc and the
    /// launcher asks for the keyboard until it has it (`start_step`). False when that is not
    /// needed: this press already closed the launcher, and only Start is left to close.
    pub fn start_shown(&mut self) -> bool {
        crate::log("Windows' Start opened: the launcher takes its place");
        let closing = !self.launcher.open && now() - self.launcher.toggled_at < 1000.0;
        self.close_start();
        if !self.launcher.open && !closing {
            self.launcher.toggled_at = now();
            self.open_launcher(None);
        }
        !closing
    }

    /// Esc to Windows' Start, only while it (or another of Windows' own overlays) is in front.
    fn close_start(&self) {
        // SAFETY: reads which window is in front.
        let front = unsafe { GetForegroundWindow() };
        if front != self.launcher.hwnd && shell_overlay(front) {
            self.press_keys(&[VK_ESCAPE]);
        }
    }

    /// Step `n` (every 40 ms) of putting the launcher in Start's place. True while not done.
    pub fn start_step(&mut self, n: u32, start_up: bool) -> bool {
        if !self.launcher.open || n > 25 {
            return false;
        }
        // SAFETY: reads which window is in front.
        let ours = unsafe { GetForegroundWindow() } == self.launcher.hwnd;
        if ours && !start_up {
            crate::log(&format!("the launcher has Start's place after {n} steps"));
            return false;
        }
        if start_up && n.is_multiple_of(5) {
            self.close_start();
        } else if !ours {
            crate::platform::focus(self.launcher.hwnd);
        }
        true
    }

    pub fn open_launcher(&mut self, bar: Option<usize>) {
        self.hide_popup();
        let bar = bar.unwrap_or_else(|| self.bar_under_pointer());
        let Some(b) = self.bars.get(bar) else { return };
        let s = b.screen.scale;
        let (w, h) = ((size::LAUNCHER_W * s) as i32, (size::LAUNCHER_H * s) as i32);
        let area = b.screen.area;
        let x = area.left + (area.right - area.left - w) / 2;
        let gap = (12.0 * s) as i32;
        let y = match crate::view::edge(self) {
            Edge::Bottom => b.y - h - gap,
            Edge::Top => (b.y + b.h + gap).min(area.bottom - 8 - h),
        }
        .max(area.top + 8);
        self.launcher.query.clear();
        self.launcher.scroll = 0.0;
        self.launcher.sel = 0;
        self.launcher.scale = s;
        (self.launcher.x, self.launcher.y, self.launcher.w, self.launcher.h) = (x, y, w, h);
        self.launcher.open = true;
        self.launcher.opened_at = now();
        // SAFETY: reads which window is in front.
        let fg = unsafe { GetForegroundWindow() };
        if fg != self.launcher.hwnd && !self.bars.iter().any(|b| b.hwnd == fg) && fg != self.popup.hwnd {
            // Opened in Start's place: back to the program in front before it, not to Start.
            self.launcher.before = if shell_overlay(fg) {
                let real = self.last_active.iter().filter(|(w, _)| !shell_overlay(HWND(**w as *mut _)));
                real.max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |(w, _)| *w)
            } else {
                fg.0 as isize
            };
        }
        self.search();
        for i in 0..self.bars.len() {
            self.place_bar(i);
        }
        crate::log("launcher open");
        // Drawn before it shows: never a frame of the last search.
        crate::draw_launcher_now(self);
        // SAFETY: shows our own window and gives it the keyboard.
        unsafe {
            let _ = SetWindowPos(self.launcher.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_SHOWWINDOW);
        }
        crate::platform::focus(self.launcher.hwnd);
        // In front is not enough: with no window holding the keyboard focus, keys arrive as
        // system keys (Alt+key) and the search box gets nothing.
        // SAFETY: our own window, on this thread.
        unsafe {
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(self.launcher.hwnd));
        }
        self.launcher.dirty = true;
        crate::refresh_scan(self);
    }

    pub fn close_launcher(&mut self) {
        if !self.launcher.open {
            return;
        }
        self.launcher.open = false;
        crate::log("launcher closed");
        if matches!(self.menu_on, Some(MenuOn::LauncherRow(_))) {
            self.hide_popup();
        }
        // SAFETY: reads which window is in front, then hides our own window.
        unsafe {
            if GetForegroundWindow() == self.launcher.hwnd && self.launcher.before != 0 && !self.qa {
                let before = HWND(self.launcher.before as *mut _);
                if IsWindowVisible(before).as_bool() && !IsIconic(before).as_bool() {
                    crate::platform::focus(before);
                }
            }
            self.launcher.before = 0;
            let _ = ShowWindow(self.launcher.hwnd, SW_HIDE);
        }
        for i in 0..self.bars.len() {
            self.place_bar(i);
        }
        crate::trim_soon(self.main);
    }

    /// The launcher's rows for what is typed: search results, or (nothing typed) the apps
    /// opened lately and then every app.
    pub fn search(&mut self) {
        let q = self.launcher.query.clone();
        let menu_row = match self.menu_on {
            Some(MenuOn::LauncherRow(r)) => self.launcher.rows.get(r).map(|f| f.launch.clone()),
            _ => None,
        };
        self.launcher.sections.clear();
        if q.trim().is_empty() {
            let mut rows = Vec::new();
            let recent = self.recent();
            for id in &recent {
                if let Some(i) = self.entries.iter().position(|e| &e.app_id == id) {
                    rows.push(app_row(&self.entries, i));
                }
                if rows.len() >= 6 {
                    break;
                }
            }
            if !rows.is_empty() {
                self.launcher.sections.push((0, "Recent"));
            }
            self.launcher.sections.push((rows.len(), "All apps"));
            for i in 0..self.entries.len() {
                rows.push(app_row(&self.entries, i));
            }
            self.launcher.rows = rows;
        } else {
            let mut rows = search::find(&q, &self.entries, &self.recent(), &self.web_search());
            // Tools open by full path, here so that Enter, a click and the row menu's "Run as
            // administrator" all get it. One that is not on this PC has no row.
            rows.retain_mut(|f| match &mut f.launch {
                Launch::Open(t) if f.kind == Kind::Tool && !t.starts_with("shell:") => crate::platform::tool_path(t).map(|p| *t = p).is_some(),
                _ => true,
            });
            self.launcher.rows = rows;
        }
        // An open row menu stays with its row, or goes with it.
        if let Some(MenuOn::LauncherRow(r)) = &mut self.menu_on {
            match self.launcher.rows.iter().position(|f| Some(&f.launch) == menu_row.as_ref()) {
                Some(n) => *r = n,
                None => self.hide_popup(),
            }
        }
        self.launcher.sel = 0;
        self.launcher.scroll = 0.0;
        self.launcher.dirty = true;
    }

    pub fn type_text(&mut self, c: char) {
        if c.is_control() {
            return;
        }
        self.launcher.query.push(c);
        self.search();
    }

    /// A key in the launcher. True when it was the launcher's.
    pub fn launcher_key(&mut self, vk: u16, ctrl: bool) -> bool {
        // A row's menu is open: the keys move through it.
        if self.popup.kind == Some(PopupKind::Menu) && matches!(vk, 0x1B | 0x0D | 0x26 | 0x28 | 0x09) {
            self.menu_key(vk);
            return true;
        }
        let n = self.launcher.rows.len();
        match vk {
            0x1B => self.close_launcher(),
            0x0D => self.run_row(self.launcher.sel, false),
            0x26 => {
                if self.launcher.sel > 0 {
                    self.launcher.sel -= 1;
                } else if n > 0 {
                    self.launcher.sel = n - 1;
                }
                self.keep_selection_in_view();
            }
            0x28 | 0x09 => {
                if n > 0 {
                    self.launcher.sel = (self.launcher.sel + 1) % n;
                }
                self.keep_selection_in_view();
            }
            0x08 => {
                if ctrl {
                    let t = self.launcher.query.trim_end().to_owned();
                    let cut = t.rfind(' ').map_or(0, |i| i + 1);
                    self.launcher.query.truncate(cut);
                } else {
                    self.launcher.query.pop();
                }
                self.search();
            }
            0x56 if ctrl => {
                let text = crate::platform::clipboard_text();
                let line = text.lines().next().unwrap_or("").to_owned();
                self.launcher.query.push_str(&line);
                self.search();
            }
            _ => return false,
        }
        self.launcher.dirty = true;
        true
    }

    fn keep_selection_in_view(&mut self) {
        let s = self.launcher.scale;
        let (top, bottom) = crate::view::row_span(&self.launcher, self.launcher.sel, s);
        let list_h = crate::view::list_height(&self.launcher, s);
        if top < self.launcher.scroll {
            self.launcher.scroll = top;
        } else if bottom > self.launcher.scroll + list_h {
            self.launcher.scroll = bottom - list_h;
        }
    }

    pub fn scroll_launcher(&mut self, delta: f32) {
        let s = self.launcher.scale;
        let max = (crate::view::content_height(&self.launcher, s) - crate::view::list_height(&self.launcher, s)).max(0.0);
        self.launcher.scroll = (self.launcher.scroll - delta * 0.6 * s).clamp(0.0, max);
        self.launcher.dirty = true;
    }

    /// Opens a launcher row (Enter or a click).
    pub fn run_row(&mut self, r: usize, admin: bool) {
        let Some(f) = self.launcher.rows.get(r).cloned() else { return };
        crate::log(&format!("launcher run {} ({})", f.name, f.kind.label()));
        if f.kind == Kind::Sum {
            let value = f.name.rsplit("= ").next().unwrap_or("").to_owned();
            crate::log(&format!("action copy {value}"));
            if !self.qa {
                crate::platform::set_clipboard_text(&value);
            }
            self.close_launcher();
            return;
        }
        self.close_launcher();
        if f.kind == Kind::App
            && let Launch::AppId(id) = &f.launch
        {
            self.remember(id);
        }
        apps::launch(&f.launch, admin);
    }
}

fn app_row(entries: &[Entry], i: usize) -> Found {
    Found { name: entries[i].name.clone(), kind: Kind::App, launch: Launch::AppId(entries[i].app_id.clone()), entry: Some(i), glyph: "app" }
}
