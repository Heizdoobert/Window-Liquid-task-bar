//! Glassbar's state and behaviour: the dock on each screen, its buttons (pinned and open apps),
//! the launcher, the pop-ups (window previews, names, hidden tray icons), the menus, and what
//! each click, key and Windows event does. Drawing is in `view.rs`.
//!
//! `App` and what every part shares is here; `ui/dock.rs`, `ui/popup.rs` and `ui/launcher.rs`
//! hold the parts, each with its own types and its own `impl App`.

mod dock;
mod launcher;
mod popup;
mod reach;
mod shelfdrag;

use crate::apps::{self, Entry, IconSource, Icons, Launch, Pin};
use crate::draw::Rect;
use crate::gfx::{Gfx, Surface};
use crate::glass::{self, Screen};
use crate::logic;
use crate::search::{self, Found, Kind};
use crate::status::{self, Status};
use crate::store::Store;
use crate::taskgroup::{Button, ButtonId};
use crate::tasks::Tracker;
use crate::tray::{self, Press};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub use dock::*;
pub use launcher::*;
pub use popup::*;

/// Measures (the dock's own: `layout::Metrics`) in device-independent pixels (scaled by each screen's DPI).
pub mod size {
    /// The room for the dock's shadow, on its side away from the screen's edge.
    pub const ROOM: f32 = 20.0;
    pub const LAUNCHER_W: f32 = 620.0;
    pub const LAUNCHER_H: f32 = 600.0;
    pub const ROW_H: f32 = 42.0;
    pub const HEADER_H: f32 = 30.0;
    pub const THUMB_W: f32 = 220.0;
    pub const THUMB_H: f32 = 132.0;
}

#[derive(Clone, Debug, PartialEq)]
pub enum IconState {
    Pending,
    Ready(PathBuf),
    Failed,
}

pub struct App {
    pub qa: bool,
    pub data: PathBuf,
    pub cache: PathBuf,
    pub store: Store,
    pub gfx: Gfx,
    pub main: HWND,
    pub bars: Vec<Bar>,
    pub launcher: Launcher,
    pub popup: Popup,
    pub tracker: Tracker,
    pub entries: Vec<Entry>,
    pub pins: Vec<Pin>,
    /// The pins whose program is not there now (`look_for_pins`): drawn dim.
    pub missing: Arc<Mutex<Vec<Pin>>>,
    /// Every dock's buttons, one dock after another (`Bar::items`: which are whose).
    pub items: Vec<Item>,
    /// What each of `items` is, in the same order (`App::item` finds one again).
    pub buttons: Vec<Button>,
    pub icons: Icons,
    pub icon_files: HashMap<String, IconState>,
    /// Icon files that are there but could not be loaded.
    pub bad_icons: HashSet<PathBuf>,
    pub status: Status,
    pub tray: Vec<tray::Icon>,
    /// The spot under the pointer, and on which dock.
    pub hover: Option<(usize, Spot)>,
    /// A press on a dock button, waiting to become a click or a drag: (dock, spot, x).
    pub press: Option<(usize, Spot, i32)>,
    /// The button being dragged, and on which dock.
    pub drag: Option<(usize, ButtonId)>,
    /// A shelf item pressed or dragged, with the decor page open.
    pub shelf_drag: Option<shelfdrag::ShelfDrag>,
    /// The shelf's items a click changed, each with the phase and time of the click: until the
    /// next time of day (`logic::flip_over`). Not saved.
    pub shelf_flipped: Vec<(&'static str, liquid_look::sprites::Phase, SystemTime)>,
    /// A shelf drag was cancelled with the button down: the next release does nothing.
    pub shelf_swallow: bool,
    /// The order running unpinned apps were dragged into, by `Item::key`. Kept until Glassbar quits.
    pub loose: Vec<String>,
    pub menu: Vec<MenuLine>,
    pub menu_on: Option<MenuOn>,
    /// When each window was last in front (cycling through an app's windows).
    pub last_active: HashMap<isize, f64>,
    /// The recent files in the open button menu, and the thread that reads them.
    pub recent_docs: Vec<crate::jumplist::Recent>,
    pub jumplists: crate::jumplist::JumpLists,
    pub quit: bool,
    pub frames: u64,
    /// Something is still moving: draw again next frame.
    pub animating: bool,
    pub media: crate::media::Media,
    pub playing: Option<crate::media::NowPlaying>,
    pub controls: crate::controls::Controls,
    /// The sound page's outputs and apps, read while it is open.
    pub mixer: crate::mixer::Mixer,
    /// A controller is driving the dock: the spot its focus ring is on (`pad_button`).
    pub pad: Option<Spot>,
    /// The window that had the keyboard before the dock took it (Win+T, Win+B); 0: none.
    pub keys_from: isize,
    pub mixer_at: std::time::Instant,
    /// The wheel's small steps not yet a notch, and the dock it last turned on.
    pub notches: logic::Notches<WheelOn>,
    pub wheeled: usize,
    /// Sofa's program, when it is installed (QA: a made-up path), and its open windows.
    pub sofa: Option<std::path::PathBuf>,
    pub sofa_windows: Vec<isize>,
    /// The dock button that opened the control center's page in view (it alone shows as on).
    pub page_spot: Option<Spot>,
    /// What programs show on their buttons: progress and badges.
    pub badges: crate::badges::Badges,
    /// The theme in force: the settings' one, or the last that could be read.
    pub themes: liquid_look::themes::Themes,
}

pub fn now() -> f64 {
    crate::now()
}

impl App {
    pub fn scale(&self, bar: usize) -> f32 {
        self.bars.get(bar).map_or(1.0, |b| b.screen.scale)
    }

    // ---------- Settings ----------

    pub fn web_search(&self) -> String {
        self.store.setting("webSearch").and_then(Value::as_str).unwrap_or("").to_owned()
    }

    pub fn recent(&self) -> Vec<String> {
        self.store.list("recent").iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()
    }

    pub(super) fn remember(&mut self, app_id: &str) {
        let mut r = self.recent();
        r.retain(|x| x != app_id);
        r.insert(0, app_id.to_owned());
        r.truncate(12);
        self.store.set_list("recent", r.into_iter().map(Value::from).collect());
        self.store.flush();
    }

    pub fn save_pins(&mut self) {
        let list = self.pins.iter().map(Pin::to_json).collect();
        self.store.set_list("pins", list);
        self.store.flush();
        self.look_for_pins();
    }

    /// Finds the pins whose program is not there, on a thread (a network drive that is away takes
    /// long to say so); `icons_ready` then draws the docks again. Called when the pins, the drives
    /// or the Start menu change. Not in a QA run, whose made-up programs have no files.
    pub fn look_for_pins(&self) {
        static LAST: AtomicU32 = AtomicU32::new(0);
        if self.qa {
            return;
        }
        let me = LAST.fetch_add(1, Ordering::SeqCst) + 1;
        let (mut pins, out, main) = (self.pins.clone(), self.missing.clone(), self.main.0 as isize);
        std::thread::spawn(move || {
            pins.retain(|p| !p.available());
            if let Ok(mut m) = out.lock()
                // One that took longer than a later one is out of date.
                && LAST.load(Ordering::SeqCst) == me
                && *m != pins
            {
                *m = pins;
                crate::post(main, crate::messages::WM_ICONS, 0);
            }
        });
    }

    /// Whether button `i` can't start its app now: a pin whose program is away, with no window.
    pub fn is_missing(&self, i: usize) -> bool {
        self.items.get(i).is_some_and(|it| it.windows.is_empty() && it.pin.and_then(|p| self.pins.get(p)).is_some_and(|p| self.missing.lock().is_ok_and(|m| m.contains(p))))
    }

    // ---------- Notification area and status ----------

    /// The icon `id` names, wherever it is in the list now. None when it is gone.
    pub fn tray_icon(&self, id: tray::TrayId) -> Option<&tray::Icon> {
        self.tray.iter().find(|t| t.id() == id)
    }

    pub fn tray_changed(&mut self) {
        self.keep_focus(Self::read_tray);
        self.check_room();
    }

    fn read_tray(&mut self) {
        self.tray = tray::icons();
        // `tray.show_all`: none waits behind the arrow. These are copies, so turning it off
        // brings Windows' own choice back with the next read.
        if self.store.config().tray_show_all {
            self.tray.iter_mut().for_each(|t| t.promoted = true);
        }
        for icon in &self.tray {
            let key = icon.picture_key();
            if !self.gfx.has_raw(&key)
                && let Some((w, h, px)) = tray::pixels(icon.hicon)
            {
                self.gfx.put_raw(&key, w, h, &px);
            }
        }
        self.dirty_bars();
        self.fit_overflow();
    }

    /// An open overflow menu lists what the dock has no room for now: it grows, shrinks or,
    /// with nothing left to list, closes. Called when the tray or the dock's row may have changed.
    fn fit_overflow(&mut self) {
        if self.popup.kind == Some(PopupKind::Overflow) {
            // A dock just made or rescaled has no place on screen yet, and may be gone.
            let drawn = self.bars.get(self.popup.bar).is_some_and(|b| b.w > 0);
            if !drawn || crate::view::overflow_icons(self, self.popup.bar).is_empty() {
                self.hide_popup();
            } else {
                self.set_popup(Some(PopupKind::Overflow), Some(Spot::Chevron));
            }
        }
    }

    pub fn status_tick(&mut self) {
        // QA: the made-up status keeps the volume and mute the run set (C5, C7).
        let mut s = if self.qa { Status { volume: self.status.volume, ..Status::qa() } } else { Status::read() };
        // Under a held volume slider the knob stays with the pointer (`end_slide` looks again).
        if self.popup.slide == Some(slider::VOLUME) {
            s.volume = self.status.volume;
        }
        // The hour decides again.
        let (flips, now) = (self.shelf_flipped.len(), SystemTime::now());
        self.shelf_flipped.retain(|&(_, was, then)| !logic::flip_over(was, s.moment.phase, then, now));
        if s != self.status || self.shelf_flipped.len() != flips {
            if s.moment != self.status.moment {
                crate::log(&format!("decor {:?} {:?}", s.moment.phase, s.moment.season));
                // Or every phase of every season stays in graphics memory.
                self.gfx.drop_raws("shelf:");
                if s.moment.phase != self.status.moment.phase {
                    self.gfx.drop_raws("frame:");
                }
            }
            // The open panel shows the volume, which another program may have changed.
            self.popup.dirty = true;
            let tip = self.status.tip();
            // The battery's and the input language's buttons come and go with it.
            self.keep_focus(|app| app.status = s);
            // A status tooltip that is up says the new values.
            if matches!(&self.popup.kind, Some(PopupKind::Label(t)) if *t == tip)
                && let Some((bar, spot @ (Spot::Net | Spot::Volume | Spot::Battery))) = self.hover
            {
                self.hover_popup(bar, spot);
            }
            self.dirty_bars();
            self.check_room();
            self.fit_overflow();
        }
    }

    /// Closes the pop-up, the menu and the launcher, and puts auto-hidden docks away.
    pub fn put_everything_away(&mut self) {
        crate::log("put everything away");
        self.menu.clear();
        self.menu_on = None;
        self.pad = None;
        self.dirty_bars();
        self.hide_popup();
        if self.launcher.open {
            self.close_launcher();
        }
        for i in 0..self.bars.len() {
            if self.bars[i].out {
                self.bars[i].out = false;
                self.place_bar(i);
            }
        }
    }

    // ---------- QA ----------

    /// What the QA run reads after each step.
    pub fn state(&mut self) -> Value {
        let overflow = if self.popup.kind == Some(PopupKind::Overflow) { crate::view::overflow_icons(self, self.popup.bar).len() } else { 0 };
        // The first dock's.
        let items: Vec<Value> = self
            .dock(0)
            .filter_map(|i| Some((i, self.items.get(i)?)))
            .map(|(i, it)| json!({ "name": it.name, "pinned": it.pin.is_some(), "windows": it.windows.len(), "active": self.active_window(i).is_some(), "flashing": self.flashing(i), "icon": self.icon_of(&it.icon_key).is_some() }))
            .collect();
        let tray: Vec<Value> = self.tray.iter().map(|t| json!({ "tip": t.tip, "shown": t.promoted })).collect();
        let moment = self.status.moment;
        let decor = json!({
            "phase": format!("{:?}", moment.phase).to_lowercase(),
            "season": format!("{:?}", moment.season).to_lowercase(),
            "garden": self.bars.first().is_some_and(|b| b.garden.shown),
            "gardenAlpha": self.bars.first().map_or(0, |b| if b.garden.shown { b.garden.alpha } else { 0 }),
        });
        let rows: Vec<Value> = self.launcher.rows.iter().take(12).map(|r| json!({ "name": r.name, "kind": r.kind.label() })).collect();
        let mut popup = match &self.popup.kind {
            None => Value::Null,
            Some(PopupKind::Label(t)) => json!({ "label": t }),
            Some(PopupKind::Previews { windows, .. }) => json!({ "previews": windows.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>() }),
            Some(PopupKind::Overflow) => json!({ "overflow": overflow }),
            Some(PopupKind::Control) => json!({ "control": {
                "wifi": self.controls.wifi, "bluetooth": self.controls.bluetooth, "network": self.controls.network,
                "brightness": self.controls.brightness, "volume": self.status.volume.map(|v| v.0), "muted": self.status.volume.map(|v| v.1),
                "tiles": self.popup.hits.iter().filter_map(|(s, _)| match s { PopupSpot::Tile(t) => Some(*t), _ => None }).collect::<Vec<_>>(),
            } }),
            Some(PopupKind::Calendar { month }) => json!({ "calendar": { "month": month, "title": crate::panels::month_title(*month) } }),
            Some(PopupKind::Power { back }) => json!({ "power": { "back": back, "rows": self.popup.hits.iter().filter(|(s, _)| matches!(s, PopupSpot::Power(_))).count() } }),
            Some(PopupKind::Menu) => json!({ "menu": self.menu.iter().map(|m| m.text.clone()).collect::<Vec<_>>() }),
            Some(PopupKind::Dock) => json!({ "dock": {
                "switches": self.popup.hits.iter().filter(|(s, _)| matches!(s, PopupSpot::Setting(_))).count(),
                "engines": self.popup.hits.iter().filter(|(s, _)| matches!(s, PopupSpot::Engine(_))).count(),
            } }),
            Some(PopupKind::Decor) => json!({ "decor": {
                "switches": self.popup.hits.iter().filter(|(s, _)| matches!(s, PopupSpot::Setting(_))).count(),
                "items": self.popup.hits.iter().filter(|(s, _)| matches!(s, PopupSpot::Item(_))).count(),
            } }),
            Some(PopupKind::Network) => json!({ "network": {
                "wifi": self.controls.wifi,
                "wired": self.controls.wired.iter().map(|w| json!({ "name": w.name, "enabled": w.enabled, "connected": w.connected })).collect::<Vec<_>>(),
                "wlans": self.controls.wlans.iter().map(|w| json!({ "ssid": w.ssid, "connected": w.connected, "saved": w.saved, "secure": w.secure })).collect::<Vec<_>>(),
                "join": self.controls.join.as_ref().map(|j| json!({ "ssid": j.ssid, "failed": j.failed })),
                "refused": self.controls.refused,
            } }),
            Some(PopupKind::Sound) => json!({ "sound": {
                "volume": self.status.volume.map(|v| v.0), "muted": self.status.volume.map(|v| v.1),
                "outputs": self.mixer.outputs.iter().map(|o| o.name.clone()).collect::<Vec<_>>(),
                "default": self.mixer.outputs.iter().find(|o| self.mixer.default.as_deref() == Some(&o.id)).map(|o| o.name.clone()),
                "apps": self.mixer.apps.iter().map(|a| json!({ "name": a.name, "volume": a.volume, "muted": a.muted })).collect::<Vec<_>>(),
            } }),
        };
        // Where the panel and its window are, in screen pixels: x, y, width, height.
        if let Value::Object(o) = &mut popup {
            let p = &self.popup;
            o.insert("panel".into(), json!([p.x, p.y, p.w, p.h]));
            o.insert("window".into(), json!(p.win));
        }
        let playing = self.playing.as_ref().map(|p| json!({ "title": p.title, "artist": p.artist, "playing": p.playing }));
        let menu: Vec<Value> = self.menu.iter().map(|m| json!({ "cmd": m.cmd, "text": m.text, "checked": m.checked })).collect();
        // The shelf's items standing on the first dock: name and rect.
        let shelf: Vec<Value> = if self.bars.is_empty() { Vec::new() } else {
            let l = crate::view::bar_layout(self, 0);
            crate::view::shelf_spots(self, 0, &l).into_iter().map(|(name, r)| json!([name, r.x, r.y, r.w, r.h])).collect()
        };
        json!({
            "shelf": shelf,
            "shelfDrag": self.shelf_drag_state(),
            "shelfFlipped": self.shelf_flipped.iter().map(|f| f.0).collect::<Vec<_>>(),
            "spots": self.bars.first().map(|b| b.hits.iter().map(|(s, _)| s.code(&self.tray)).collect::<Vec<_>>()).unwrap_or_default(),
            "popupBack": self.popup.hits.iter().any(|(s, _)| *s == PopupSpot::Tile(tile::BACK)),
            "pageSpot": self.page_spot.filter(|_| self.popup.kind.as_ref().is_some_and(PopupKind::page)).map(|s| s.code(&self.tray)),
            "docks": self.bars.iter().map(|b| json!({ "shown": b.shown > 0.0 })).collect::<Vec<_>>(),
            "items": items,
            "tray": tray,
            "launcher": { "open": self.launcher.open, "query": self.launcher.query, "sel": self.launcher.sel, "rows": rows, "sections": self.launcher.sections.iter().map(|(_, t)| *t).collect::<Vec<_>>() },
            "decor": decor,
            "popup": popup,
            "playing": playing,
            "menu": menu,
            "bars": self.bars.len(),
            "sofa": { "shown": self.sofa.is_some(), "windows": self.sofa_windows.len() },
            "frames": self.frames,
            "moment": [format!("{:?}", self.status.moment.phase).to_lowercase(), format!("{:?}", self.status.moment.season).to_lowercase()],
            "pad": self.pad.map(|s| s.code(&self.tray)),
            "settings": self.store.data.get("settings").cloned().unwrap_or(Value::Null),
        })
    }
}
