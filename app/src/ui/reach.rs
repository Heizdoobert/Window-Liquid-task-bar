//! Reaching the dock's buttons without pointing at them: the menu of what did not fit, the
//! keyboard (Win+T, Win+B, then the arrow keys) and assistive programs. The rules are in
//! `layout.rs`; both ends name a button by `layout::Target`.

use super::*;
use crate::layout::{self, Act, Key, Target};
use crate::uia;
use crate::view::{self, Pick};

impl App {
    // ---------- What did not fit ----------

    pub(super) fn show_more(&mut self, bar: usize) {
        let (lines, picks) = view::more_menu(self, bar);
        if !lines.is_empty() {
            self.show_menu(bar, Spot::More, lines, MenuOn::More(picks));
        }
    }

    /// A row of that menu was picked: as a click on what it stands for.
    pub(super) fn run_pick(&mut self, bar: usize, pick: &Pick) {
        match pick {
            Pick::Window(w) => {
                crate::tasks::activate(*w);
                self.tracker.flashing.retain(|f| f != w);
            }
            Pick::Item(id) => {
                if let Some(i) = self.item(bar, id) {
                    self.activate_item(i);
                }
            }
            Pick::Place(t) => self.click(bar, view::spot_of(*t), Press::Left, false, false, false),
        }
    }

    // ---------- Keyboard ----------

    /// The first dock's buttons, left to right, and the one the keyboard is on.
    fn key_order(&mut self) -> (Vec<Target>, Option<Target>) {
        let order: Vec<Target> = view::bar_layout(self, 0).places.iter().map(|p| p.target).collect();
        let on = self.pad.and_then(|s| order.iter().copied().find(|t| view::spot_of(*t) == s));
        (order, on)
    }

    /// Runs `change`, which may take buttons off the dock: the focus ring moves to a neighbour
    /// when its own button goes.
    pub(super) fn keep_focus(&mut self, change: impl FnOnce(&mut Self)) {
        if self.pad.is_none() {
            return change(self);
        }
        let (old, on) = self.key_order();
        change(self);
        let (new, _) = self.key_order();
        if let Some(t) = layout::refocus(&old, &new, on) {
            self.pad = Some(view::spot_of(t));
        }
    }

    /// Win+T: the keyboard goes to the first app's button, or on to the next (`back`: with Shift,
    /// the one before).
    pub fn focus_apps(&mut self, back: bool) {
        let (order, on) = self.key_order();
        self.focus_dock(layout::next_app(&order, on, back));
    }

    /// Win+B: the keyboard goes to the notification area.
    pub fn focus_tray(&mut self) {
        let (order, _) = self.key_order();
        self.focus_dock(layout::first_of_tray(&order));
    }

    fn focus_dock(&mut self, to: Option<Target>) {
        let (Some(to), false) = (to, self.bars.is_empty()) else { return };
        self.hide_popup();
        self.close_launcher();
        self.pad = Some(view::spot_of(to));
        // Up at once: a window that is still hidden can't be given the keyboard.
        self.bars[0].shown = 1.0;
        self.bars[0].out = true;
        self.place_bar(0);
        let dock = self.bars[0].hwnd;
        // SAFETY: reads which window is in front.
        let front = unsafe { GetForegroundWindow() };
        if self.qa || front == dock {
            return;
        }
        self.keys_from = front.0 as isize;
        crate::platform::focus(dock);
        // SAFETY: our own window, on this thread.
        unsafe {
            let _ = SetFocus(Some(dock));
        }
        // Windows may refuse: then no ring that no key moves.
        self.keys_check();
    }

    /// Esc on a panel or menu that stays until put away. False when none is open.
    pub fn close_sticky(&mut self) -> bool {
        let open = self.popup.kind.as_ref().is_some_and(PopupKind::sticky);
        if open {
            self.hide_popup();
            self.dirty_bars();
        }
        open
    }

    /// A key while the dock has the keyboard. True when it was the dock's. (`system`: held with
    /// Alt, or F10, which Windows sends the same way.)
    pub fn dock_key(&mut self, vk: u16, shift: bool, system: bool) -> bool {
        let key = match VIRTUAL_KEY(vk) {
            VK_F10 if shift => Key::Menu,
            _ if system => return false,
            VK_ESCAPE if self.close_sticky() => return true,
            VK_RETURN | VK_UP | VK_DOWN | VK_TAB if self.popup.kind == Some(PopupKind::Menu) => {
                self.menu_key(vk);
                self.keys_check();
                return true;
            }
            VK_LEFT | VK_UP => Key::Left,
            VK_TAB if shift => Key::Left,
            VK_RIGHT | VK_DOWN | VK_TAB => Key::Right,
            VK_HOME => Key::Home,
            VK_END => Key::End,
            VK_RETURN | VK_SPACE => Key::Enter,
            VK_APPS => Key::Menu,
            VK_ESCAPE => Key::Escape,
            _ => return false,
        };
        let (order, on) = self.key_order();
        match layout::key(&order, on, key) {
            Act::Focus(t) => {
                self.hide_popup();
                self.pad = Some(view::spot_of(t));
                self.dirty_bars();
            }
            Act::Invoke(t) => {
                self.click(0, view::spot_of(t), Press::Left, false, false, false);
                // Closed again, the launcher gives the keyboard to who had it before the dock.
                if self.launcher.open && self.launcher.before == 0 {
                    self.launcher.before = self.keys_from;
                }
            }
            Act::Menu(t) => self.click(0, view::spot_of(t), Press::Right, false, false, false),
            Act::Leave => {
                let back = self.keys_from;
                self.put_everything_away();
                if back != 0 {
                    crate::tasks::activate(back);
                }
            }
            Act::Nothing => {}
        }
        self.keys_check();
        true
    }

    /// After a key: Windows tells the dock it lost the keyboard while it is busy with the key, and
    /// that message is missed.
    fn keys_check(&mut self) {
        // SAFETY: reads which window is in front.
        if !self.qa && self.bars.first().is_some_and(|b| unsafe { GetForegroundWindow() } != b.hwnd) {
            self.keys_gone();
        }
    }

    /// Another window has the keyboard now.
    pub fn keys_gone(&mut self) {
        self.keys_from = 0;
        self.pad = None;
        self.dirty_bars();
        if self.hides() {
            crate::autohide_soon(self.main);
        }
    }

    // ---------- Assistive programs ----------

    /// `uia::WM_UIA`: element `id` of dock `bar` (None: of the pop-up) is to be pressed or given
    /// the keyboard. One that is gone meanwhile is nothing.
    pub fn element_asked(&mut self, bar: Option<usize>, id: i32, what: isize) {
        match bar {
            Some(i) => {
                let Some(t) = view::target_by_id(self, i, id) else {
                    if what == uia::INVOKE && let Some(name) = view::shelf_by_id(self, i, id) {
                        self.shelf_flip(name);
                    }
                    return;
                };
                match what {
                    uia::INVOKE => self.click(i, view::spot_of(t), Press::Left, false, false, false),
                    // The keyboard is only ever on the first dock.
                    uia::FOCUS if i == 0 => self.focus_dock(Some(t)),
                    _ => {}
                }
            }
            None => {
                let Some(spot) = view::popup_spot_by_id(self, id) else { return };
                match what {
                    uia::INVOKE => self.popup_click(spot, Press::Left),
                    uia::FOCUS => {
                        self.popup.hover = Some(spot);
                        self.popup.dirty = true;
                    }
                    _ => {}
                }
            }
        }
    }
}
