//! Dragging on the shelf, with the decor page open: from the page's grid to a dock, and along it.
//! The picture under the pointer is a small layered window of its own (`garden::ghost`): the page
//! and the dock are two windows, and neither covers the way between them.

use std::time::SystemTime;

use liquid_look::sprites;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;

use super::{App, PopupKind};
use crate::layout::CLICKABLE;

pub struct ShelfDrag {
    pub name: &'static str,
    /// The place of the entry taken from a dock; None from the page's grid.
    pub from: Option<u32>,
    /// Where the button went down and where the pointer is, on the screen.
    start: (i32, i32),
    pointer: (i32, i32),
    /// How far the pointer may stray and it is still a click: by the pressed window's scale.
    slack: f32,
    moved: bool,
    /// Esc: the button is still held, and letting it go does nothing.
    dead: bool,
    /// Where letting go puts it: the dock, the place for `shelf_items`, the rect in dock pixels.
    pub target: Option<(usize, u32, crate::draw::Rect)>,
    /// The picture under the pointer, and its size.
    ghost: Option<(HWND, i32, i32)>,
}

impl ShelfDrag {
    /// Whether the item is off the dock and under the pointer.
    pub fn lifted(&self) -> bool {
        self.moved && !self.dead
    }
}

impl App {
    /// The button went down: whatever a lost release left behind is over.
    pub fn shelf_new_press(&mut self) {
        self.shelf_cancel();
        self.shelf_swallow = false;
    }

    /// For the QA run: the drag as it is, the target in dock pixels.
    pub(super) fn shelf_drag_state(&self) -> serde_json::Value {
        let Some(d) = &self.shelf_drag else { return serde_json::Value::Null };
        serde_json::json!({
            "name": d.name,
            "from": if d.from.is_some() { "dock" } else { "page" },
            "lifted": d.lifted(),
            "picture": d.ghost.is_some(),
            "target": d.target.map(|(i, at, r)| serde_json::json!([i, at, r.x, r.y, r.w, r.h])),
        })
    }

    /// The button went down on the page's `n`-th tile, at `at` on the screen.
    pub fn shelf_press_tile(&mut self, n: usize, at: (i32, i32)) -> bool {
        let Some(&(name, _)) = sprites::SHELF.get(n) else { return false };
        self.shelf_press(name, None, self.popup.bar, at)
    }

    /// The button went down at `x`, `y` of dock `i` (dock pixels). With the decor page open any
    /// item is taken, to be dragged; else only one that a click changes.
    pub fn shelf_press_dock(&mut self, i: usize, x: i32, y: i32) -> bool {
        let l = crate::view::bar_layout(self, i);
        let Some((name, from)) = crate::view::shelf_entry(self, i, &l, x as f32, y as f32) else { return false };
        if self.popup.kind != Some(PopupKind::Decor) && !CLICKABLE.contains(&name) {
            return false;
        }
        let at = self.dock_point(i, x, y);
        self.shelf_press(name, Some(from), i, at)
    }

    fn shelf_press(&mut self, name: &'static str, from: Option<u32>, bar: usize, at: (i32, i32)) -> bool {
        if from.is_none() && self.popup.kind != Some(PopupKind::Decor) {
            return false;
        }
        self.shelf_new_press();
        self.shelf_drag = Some(ShelfDrag { name, from, start: at, pointer: at, slack: 6.0 * self.scale(bar), moved: false, dead: false, target: None, ghost: None });
        true
    }

    /// A point of dock `i` (dock pixels) on the screen.
    pub fn dock_point(&self, i: usize, x: i32, y: i32) -> (i32, i32) {
        self.bars.get(i).map_or((x, y), |b| (b.x + x, b.y + b.slide_y + y))
    }

    /// The pointer moved to `p` on the screen with the button held.
    pub fn shelf_move(&mut self, p: (i32, i32)) {
        let Some(d) = &mut self.shelf_drag else { return };
        if d.dead || d.pointer == p || (!d.moved && (p.0 - d.start.0).abs().max((p.1 - d.start.1).abs()) as f32 <= d.slack) {
            return;
        }
        if self.popup.kind != Some(PopupKind::Decor) {
            // No dragging with the page closed: the press is just no click any more.
            (d.moved, d.dead) = (true, true);
            return;
        }
        let (name, came, before) = (d.name, !d.moved, d.target);
        (d.moved, d.pointer) = (true, p);
        if came {
            let ghost = self.shelf_ghost(name);
            if let Some(d) = &mut self.shelf_drag {
                d.ghost = ghost;
            }
        }
        let target = self.shelf_target_at(name, p);
        let Some(d) = &mut self.shelf_drag else { return };
        d.target = target;
        if let Some((window, w, h)) = d.ghost {
            crate::garden::move_ghost(window, ghost_at(p, w, h));
        }
        if came || target != before {
            self.dirty_bars();
        }
    }

    fn shelf_ghost(&mut self, name: &str) -> Option<(HWND, i32, i32)> {
        let d = self.shelf_drag.as_ref()?;
        let p = d.pointer;
        // As on the dock, and centred like it in the width it takes there.
        let picture = crate::view::shelf_picture(self, name)?;
        let k = sprites::cell(self.bars.get(self.popup.bar)?.h as f32);
        let (w, h) = ((picture.w * k) as i32, (picture.h * k) as i32);
        let window = crate::garden::ghost(crate::garden_class(self.qa), ghost_at(p, w, h), (w, h), &sprites::enlarge(&picture, k))?;
        // As the other windows: the live glass must not see it.
        if self.bars.iter().any(|b| b.behind.is_some()) {
            crate::glass::hide_from_capture(&[window], true);
        }
        Some((window, w, h))
    }

    /// The free place for `name` under the pointer, if it is on a dock.
    fn shelf_target_at(&mut self, name: &str, p: (i32, i32)) -> Option<(usize, u32, crate::draw::Rect)> {
        let i = self.bars.iter().position(|b| {
            let y = b.y + b.slide_y;
            // A hidden dock's rectangle can lie on the screen below it.
            b.shown > 0.0 && p.0 >= b.x && p.0 < b.x + b.w && p.1 >= y && p.1 < y + b.h
        })?;
        let l = crate::view::bar_layout(self, i);
        let (at, r) = crate::view::shelf_drop(self, i, &l, name, (p.0 - self.bars[i].x) as f32)?;
        Some((i, at, r))
    }

    /// Wakes the cat or puts it to sleep, lights the lantern or puts it out.
    pub fn shelf_flip(&mut self, name: &'static str) {
        if !CLICKABLE.contains(&name) {
            return;
        }
        match self.shelf_flipped.iter().position(|f| f.0 == name) {
            Some(n) => {
                self.shelf_flipped.remove(n);
            }
            None => self.shelf_flipped.push((name, self.status.moment.phase, SystemTime::now())),
        }
        crate::log(&format!("action shelf click {name}"));
        // The page's tile shows the same.
        self.popup.dirty |= self.popup.kind == Some(PopupKind::Decor);
        self.dirty_bars();
    }

    /// The button was let go at `p`. False when the pointer never moved: that press is a click.
    pub fn shelf_release(&mut self, p: (i32, i32)) -> bool {
        self.shelf_move(p);
        // Looked at again: the docks may have changed since the pointer last moved.
        let target = match &self.shelf_drag {
            Some(d) if d.lifted() => self.shelf_target_at(d.name, p),
            _ => None,
        };
        let Some(d) = self.shelf_drag.take() else { return false };
        if !d.moved {
            // A click on an item of a dock; the page's tiles have their own.
            if d.from.is_some() {
                self.shelf_flip(d.name);
            }
            return false;
        }
        drop_ghost(&d);
        if let Some((_, at, _)) = target {
            // In place, so that a hand-written list keeps its order and comments. (The target is
            // clear of all the others, so where the entry stands in the list hides none.)
            let mut items = self.store.config().shelf_items.clone();
            match items.iter().position(|(n, a)| n == d.name && d.from.is_none_or(|from| *a == from)) {
                Some(n) => items[n].1 = at,
                None => items.push((d.name.to_owned(), at)),
            }
            crate::log(&format!("action shelf move {} {at}", d.name));
            self.store.set("shelf_items", crate::config::shelf_entries(&items).into());
            self.store.flush();
            self.popup.dirty = true;
        }
        // A press that went nowhere with the page closed changed nothing.
        if d.lifted() {
            self.dirty_bars();
        }
        true
    }

    /// Esc: the arrangement stays. False when nothing was being dragged.
    pub fn shelf_escape(&mut self) -> bool {
        let Some(d) = self.shelf_drag.as_mut().filter(|d| d.lifted()) else { return false };
        drop_ghost(d);
        (d.ghost, d.target, d.dead) = (None, None, true);
        self.dirty_bars();
        true
    }

    /// Ends a press or a drag with nothing changed: the capture was lost, or the page, the docks
    /// or the screens go.
    pub fn shelf_cancel(&mut self) {
        let Some(d) = self.shelf_drag.take() else { return };
        // The button may still be down: its release must not click what is under it.
        self.shelf_swallow |= d.moved;
        drop_ghost(&d);
        // SAFETY: lets go of a capture of this thread's.
        unsafe {
            let _ = ReleaseCapture();
        }
        if d.lifted() {
            self.dirty_bars();
        }
    }
}

/// The picture hangs from the pointer, most of it above, so that the dashed target shows.
fn ghost_at(p: (i32, i32), w: i32, h: i32) -> (i32, i32) {
    (p.0 - w / 2, p.1 - h * 3 / 4)
}

fn drop_ghost(d: &ShelfDrag) {
    if let Some((window, ..)) = d.ghost {
        crate::garden::drop_ghost(window);
    }
}
