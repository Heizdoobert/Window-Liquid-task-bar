//! Badges and progress on the dock's buttons: what `liquid_taskband` hears from programs, kept
//! per window until it is drawn.
//!
//! `Table` is the logic, without Windows. `Badges` connects it: a thread of its own (`badges`)
//! takes the events and posts `WM_TASKBAND` to the UI thread, once until the UI thread has looked.
//! A button asks with `Badges::of(its windows)`.

use liquid_taskband::Event;
pub use liquid_taskband::Progress;
use std::cmp::Ordering;
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Badge {
    #[default]
    None,
    /// The renderer's key of its picture (`Gfx::raw`).
    Picture(String),
    /// Set, but its picture can't be read.
    Dot,
}

/// Premultiplied BGRA, top row first.
#[derive(Clone, Debug, PartialEq)]
struct Picture {
    w: u32,
    h: u32,
    px: Vec<u8>,
}

#[derive(Default)]
struct Window {
    progress: Progress,
    /// When it was set (a later one is higher), and its picture if that could be read.
    badge: Option<(u64, Option<Picture>)>,
}

/// (`pub` so that it is no unused code where `Badges` is not built.)
#[derive(Default)]
pub struct Table {
    /// By the low 32 bits of the handle, which is all of it.
    windows: HashMap<u32, Window>,
    badges_set: u64,
    /// The UI thread was told and has not looked yet.
    told: bool,
}

fn key(badge: u64) -> String {
    format!("badge:{badge}")
}

impl Table {
    /// Takes an event in. True when the UI thread is to be told.
    pub fn apply(&mut self, e: Event) -> bool {
        let changed = match e {
            Event::Progress { window, progress } => {
                let w = self.windows.entry(window as u32).or_default();
                std::mem::replace(&mut w.progress, progress) != progress
            }
            Event::Badge { window, badge } => {
                let picture = match badge {
                    liquid_taskband::Badge::Cleared => None,
                    liquid_taskband::Badge::Unreadable => Some(None),
                    liquid_taskband::Badge::Image(i) => Some(Some(Picture { w: i.width, h: i.height, px: premultiplied(i.pixels) })),
                };
                self.badges_set += 1;
                let badge = picture.map(|p| (self.badges_set, p));
                let w = self.windows.entry(window as u32).or_default();
                std::mem::replace(&mut w.badge, badge).is_some() || w.badge.is_some()
            }
            Event::Closed { window } => self.windows.remove(&(window as u32)).is_some(),
        };
        self.windows.retain(|_, w| w.progress != Progress::None || w.badge.is_some());
        changed && !std::mem::replace(&mut self.told, true)
    }

    /// What a button with these windows shows. Of several, the progress Windows documents for a
    /// group (`ITaskbarList3::SetProgressState`), and the badge set last.
    pub fn of(&self, windows: &[isize]) -> (Progress, Badge) {
        let found = || windows.iter().filter_map(|&w| self.windows.get(&(w as u32)));
        let progress = found().map(|w| w.progress).min_by(|&a, &b| first(a, b)).unwrap_or_default();
        let badge = match found().filter_map(|w| w.badge.as_ref()).max_by_key(|b| b.0) {
            None => Badge::None,
            Some((n, Some(_))) => Badge::Picture(key(*n)),
            Some((_, None)) => Badge::Dot,
        };
        (progress, badge)
    }
}

/// Error, paused, normal, busy; of two alike, the one with less done.
fn first(a: Progress, b: Progress) -> Ordering {
    let rank = |p| match p {
        Progress::Error(f) => (0, f),
        Progress::Paused(f) => (1, f),
        Progress::Normal(f) => (2, f),
        Progress::Busy => (3, 0.0),
        Progress::None => (4, 0.0),
    };
    let (a, b) = (rank(a), rank(b));
    a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
}

fn premultiplied(mut px: Vec<u8>) -> Vec<u8> {
    for p in px.as_chunks_mut::<4>().0 {
        let a = u16::from(p[3]);
        for c in &mut p[..3] {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
    px
}

#[cfg(windows)]
pub use connected::Badges;

#[cfg(windows)]
mod connected {
    use super::*;
    use crate::gfx::Gfx;
    use crate::messages::WM_TASKBAND;
    use liquid_taskband::Taskband;
    use std::sync::{Arc, Mutex, MutexGuard};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    use windows::core::w;

    #[derive(Default)]
    pub struct Badges {
        table: Arc<Mutex<Table>>,
        band: Option<Taskband>,
        /// Given back for good: the tray window is about to go.
        stopped: bool,
        /// The pictures the renderer holds, by key.
        drawn: Vec<String>,
    }

    fn lock(t: &Mutex<Table>) -> MutexGuard<'_, Table> {
        t.lock().unwrap_or_else(|e| e.into_inner())
    }

    impl Badges {
        /// Takes the taskband's place, telling `main` (`WM_TASKBAND`) about changes. Once the tray
        /// window is there, on whichever thread; never in a QA run. If it fails the dock only
        /// goes without badges and progress. True when they are on; safe to call again, and does
        /// nothing after `stop`.
        pub fn start(&mut self, main: isize) -> bool {
            if self.stopped || self.band.is_some() {
                return self.band.is_some();
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let table = self.table.clone();
            // Ends when the taskband, which has the only sender, does.
            let relay = std::thread::Builder::new().name("badges".into()).spawn(move || {
                for e in rx {
                    if lock(&table).apply(e) {
                        crate::post(main, WM_TASKBAND, 0);
                    }
                }
            });
            match relay.map_err(Into::into).and_then(|_| Taskband::install(own_tray(), tx)) {
                Ok(b) => self.band = Some(b),
                Err(e) => crate::log(&format!("badges: {e}")),
            }
            self.band.is_some()
        }

        /// There is a new Explorer. Not for every "TaskbarCreated": the tray sends that too.
        pub fn explorer_restarted(&self) {
            if let Some(b) = &self.band {
                b.explorer_restarted();
            }
        }

        /// Gives the taskband back to Explorer. Before the tray window is destroyed.
        pub fn stop(&mut self) {
            self.stopped = true;
            self.band = None;
        }

        /// On `WM_TASKBAND`, and after the renderer lost its pictures: hands it the badges it
        /// lacks and drops the old ones.
        pub fn sync(&mut self, gfx: &mut Gfx) {
            let mut t = lock(&self.table);
            t.told = false;
            let now: HashMap<String, &Picture> = t.windows.values().filter_map(|w| w.badge.as_ref()).filter_map(|(n, p)| Some((key(*n), p.as_ref()?))).collect();
            for old in self.drawn.iter().filter(|k| !now.contains_key(*k)) {
                gfx.drop_raw(old);
            }
            for (k, p) in &now {
                if !gfx.has_raw(k) {
                    gfx.put_raw(k, p.w, p.h, &p.px);
                }
            }
            self.drawn = now.into_keys().collect();
        }

        /// The progress and badge of a button with these windows (one, or an app's several).
        pub fn of(&self, windows: &[isize]) -> (Progress, Badge) {
            lock(&self.table).of(windows)
        }
    }

    /// Glassbar's own `Shell_TrayWnd`, whichever thread made it.
    fn own_tray() -> Option<isize> {
        let me = std::process::id();
        let mut after = None;
        // SAFETY: walks top-level windows of that class; plain reads.
        unsafe {
            while let Ok(h) = FindWindowExW(None, after, w!("Shell_TrayWnd"), None) {
                if h.is_invalid() {
                    break;
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid == me {
                    return Some(h.0 as isize);
                }
                after = Some(h);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use liquid_taskband::{Badge as Sent, BgraImage};

    fn progress(window: isize, progress: Progress) -> Event {
        Event::Progress { window, progress }
    }

    fn badge(window: isize, badge: Sent) -> Event {
        Event::Badge { window, badge }
    }

    #[test]
    fn the_ui_is_told_once_until_it_looks_and_only_of_changes() {
        let mut t = Table::default();
        assert!(t.apply(progress(1, Progress::Busy)));
        assert!(!t.apply(progress(1, Progress::Normal(0.5))));
        t.told = false;
        assert!(!t.apply(progress(1, Progress::Normal(0.5))));
        assert!(!t.apply(badge(1, Sent::Cleared)));
        assert!(!t.apply(Event::Closed { window: 2 }));
        assert!(t.apply(Event::Closed { window: 1 }));
        assert!(t.windows.is_empty());
    }

    #[test]
    fn progress_and_badge_are_separate_and_leave_nothing_behind() {
        let mut t = Table::default();
        t.apply(progress(1, Progress::Paused(0.2)));
        t.apply(badge(1, Sent::Unreadable));
        assert_eq!(t.of(&[1]), (Progress::Paused(0.2), Badge::Dot));
        t.apply(progress(1, Progress::None));
        assert_eq!(t.of(&[1]), (Progress::None, Badge::Dot));
        t.apply(badge(1, Sent::Cleared));
        assert_eq!(t.of(&[1]), (Progress::None, Badge::None));
        assert!(t.windows.is_empty());
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn handles_are_compared_by_their_low_32_bits() {
        let mut t = Table::default();
        t.apply(progress(0x8000_0001u32 as i32 as isize, Progress::Busy));
        assert_eq!(t.of(&[0x8000_0001]).0, Progress::Busy);
        assert_eq!(t.of(&[1]).0, Progress::None);
        t.apply(Event::Closed { window: 0x8000_0001 });
        assert!(t.windows.is_empty());
    }

    #[test]
    fn a_group_shows_the_most_urgent_progress_and_the_newest_badge() {
        let mut t = Table::default();
        let all = [1, 2, 3, 4, 5];
        t.apply(progress(1, Progress::Busy));
        assert_eq!(t.of(&all).0, Progress::Busy);
        t.apply(progress(2, Progress::Normal(0.9)));
        t.apply(progress(3, Progress::Normal(0.1)));
        assert_eq!(t.of(&all).0, Progress::Normal(0.1));
        t.apply(progress(4, Progress::Paused(0.8)));
        assert_eq!(t.of(&all).0, Progress::Paused(0.8));
        t.apply(progress(2, Progress::Error(1.0)));
        assert_eq!(t.of(&all).0, Progress::Error(1.0));

        let image = BgraImage { width: 1, height: 1, pixels: vec![255, 100, 0, 128] };
        t.apply(badge(3, Sent::Image(image.clone())));
        let Badge::Picture(old) = t.of(&all).1 else { panic!() };
        t.apply(badge(1, Sent::Unreadable));
        assert_eq!(t.of(&all).1, Badge::Dot);
        // A new picture has a new key, so the drawn copy is replaced.
        t.apply(badge(3, Sent::Image(image)));
        assert_ne!(t.of(&all).1, Badge::Picture(old));
        assert_eq!(t.windows[&3].badge.as_ref().unwrap().1.as_ref().unwrap().px, [128, 50, 0, 128]);
    }
}
