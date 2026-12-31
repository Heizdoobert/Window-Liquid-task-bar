//! Decisions that need nothing from Windows, so their tests run on any system.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use liquid_look::sprites::Phase;

use liquid_look::motion::{Animated, Curve};

/// `v` kept between `lo` and `hi`. When they cross (a pop-up wider than its screen), `lo` wins:
/// the left or top edge stays in view. (`clamp` panics then.)
pub fn fit(v: i32, lo: i32, hi: i32) -> i32 {
    v.min(hi).max(lo)
}

/// A window that may decide whether a screen's garden shows.
#[derive(Clone, Copy, Debug)]
pub struct Front {
    pub screen: isize,
    /// Maximized or filling its screen, itself or the window that owns it.
    pub blocks: bool,
    /// Kept on top without being in front: a small player, say.
    pub pinned: bool,
}

/// For each of `screens`, whether its garden hides. `windows` go from front to back, the one in
/// front of all first: the first on a screen decides for it, but a pinned one only when it
/// blocks.
pub fn garden_hidden(screens: &[isize], windows: &[Front]) -> Vec<bool> {
    let decides = |s: isize| windows.iter().find(|w| w.screen == s && (w.blocks || !w.pinned));
    screens.iter().map(|&s| decides(s).is_some_and(|w| w.blocks)).collect()
}

/// The garden's fade, ms: in, and out a little faster.
pub const GARDEN_IN_MS: f32 = 160.0;
pub const GARDEN_OUT_MS: f32 = 120.0;

/// Aims a garden's strength (0 away, 1 full) at `shown`, from wherever it is; `at_once` ends
/// there now. Asking again for where it already heads changes nothing. Linear: an easing
/// curve covers most of the way in the first frames, which looks like a pop.
pub fn fade(strength: &mut Animated, now_ms: f64, shown: bool, at_once: bool) {
    let to = if shown { 1.0 } else { 0.0 };
    if at_once {
        *strength = Animated::new(to, false);
    } else {
        let linear = Curve::from([0.0, 0.0, 1.0, 1.0]);
        strength.retarget(now_ms, to, if shown { GARDEN_IN_MS } else { GARDEN_OUT_MS }, linear);
    }
}

/// Moves `from` to where `to` is in `order`, the order running apps were dragged into. `shown`
/// is what the dock shows now, in order: apps not dragged before join `order` first. Apps
/// closed since keep their places for when they open again.
pub fn reorder(order: &mut Vec<String>, shown: &[String], from: &str, to: &str) {
    for k in shown {
        if !order.contains(k) {
            order.push(k.clone());
        }
    }
    let at = |k: &str| order.iter().position(|o| o == k);
    if let (Some(f), Some(t)) = (at(from), at(to)) {
        let k = order.remove(f);
        order.insert(t, k);
    }
}

/// Where `key` comes in `order`; one never dragged comes after all that were.
pub fn place(order: &[String], key: &str) -> usize {
    order.iter().position(|o| o == key).unwrap_or(usize::MAX)
}

/// Whether a click on a shelf item, made at `then` in phase `was`, is over at `now` in phase
/// `is`. The hour decides again with the next phase; the time covers a sleep or a hidden dock
/// that ends in the same phase of a later day (a phase lasts 10 hours at most, and 14 lie between
/// two of a kind). A clock set back counts the same way, so a small correction drops nothing.
pub fn flip_over(was: Phase, is: Phase, then: SystemTime, now: SystemTime) -> bool {
    let apart = now.duration_since(then).unwrap_or_else(|e| e.duration());
    was != is || apart >= Duration::from_secs(10 * 3600)
}

/// The file `name` in the folder of the program `exe`, if it is there.
pub fn beside(exe: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    Some(exe.parent()?.join(name)).filter(|p| exists(p))
}

/// The drive or network share a path is on: `D:\`, `\\server\share\`.
fn root(path: &str) -> Option<String> {
    if let Some(unc) = path.strip_prefix(r"\\") {
        let mut parts = unc.split('\\').filter(|p| !p.is_empty());
        return Some(format!(r"\\{}\{}\", parts.next()?, parts.next()?));
    }
    let b = path.as_bytes();
    (b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\').then(|| path[..3].to_owned())
}

/// Whether a program was removed. One on a drive that is not there now (unplugged, locked, a
/// share out of reach) was not: it comes back with the drive.
pub fn removed(path: &str, exists: impl Fn(&str) -> bool) -> bool {
    !exists(path) && root(path).is_none_or(|r| exists(&r))
}

/// Whether bringing a window forward may join our input to the front window's thread: only when
/// Windows refused without that (`in_front` false), there is another thread to join, no mouse
/// button is down, it is not switched off (`off`), and never in a QA run.
pub fn joins_input(qa: bool, in_front: bool, front_thread: u32, me: u32, button_down: bool, off: bool) -> bool {
    !qa && !in_front && front_thread != 0 && front_thread != me && !button_down && !off
}

/// What the dock keeps free for the clock's time, so that its column does not change width (and
/// shift the icons beside it) as the time passes: every digit as Figtree's widest, 0, a two-digit
/// hour, and AM, which is wider than PM.
pub fn clock_room(time: &str) -> String {
    let mut room: String = time.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    if let Some(hour) = room.find('0')
        && !room[hour + 1..].starts_with('0')
    {
        room.insert(hour, '0');
    }
    room.replace("PM", "AM")
}

/// An event asks for the windows to be read. Some(when the first pending event came): start the
/// timer over; None: leave it running, so that a stream of events can't put the read off without
/// end. `first`: None with no read pending. Times in ms.
pub fn refresh_since(first: Option<f64>, now: f64) -> Option<f64> {
    let since = first.unwrap_or(now);
    (now - since < 100.0).then_some(since)
}

/// Whether the active mark can move to the window now in front before the windows are read
/// again: only to another window, and only to one that is listed.
pub fn moves_mark(front: isize, marked: isize, listed: impl IntoIterator<Item = isize>) -> bool {
    front != marked && listed.into_iter().any(|w| w == front)
}

/// A Wi-Fi network clicked on the network page: being joined, or not joined at the last look.
#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    pub ssid: String,
    /// Which click: a look left over from an earlier one says nothing about this one.
    pub seq: u32,
    pub failed: bool,
}

/// The networks were looked at after click `seq`: a joined one is done with, and at the `last`
/// look any other is called failed.
pub fn settle(join: &mut Option<Join>, connected: impl Fn(&str) -> bool, seq: u32, last: bool) {
    let Some(j) = join.as_mut().filter(|j| j.seq == seq) else { return };
    if connected(&j.ssid) {
        *join = None;
    } else if last {
        j.failed = true;
    }
}

/// A turn down of something muted, which is ignored: setting a level unmutes, and turning down
/// must never make sound.
pub fn hushed(muted: bool, step: i32) -> bool {
    muted && step < 0
}

/// Wheel turns made into whole notches (120 each): the many small ones of a precise touchpad
/// add up, and another target or direction starts the sum over.
pub struct Notches<T> {
    on: Option<T>,
    sum: i32,
}

impl<T> Default for Notches<T> {
    fn default() -> Self {
        Notches { on: None, sum: 0 }
    }
}

impl<T: PartialEq> Notches<T> {
    /// `delta` on `on`: the notches it completes, up positive.
    pub fn add(&mut self, on: T, delta: i32) -> i32 {
        if self.on.as_ref() != Some(&on) || self.sum.signum() * delta.signum() < 0 {
            self.sum = 0;
        }
        self.on = Some(on);
        self.sum += delta;
        let n = self.sum / 120;
        self.sum %= 120;
        n
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_click_on_the_shelf_lasts_its_phase_only() {
        use super::{Duration, Phase, SystemTime, flip_over};
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let hours = |h: u64| Duration::from_secs(h * 3600);
        let over = |is, now| flip_over(Phase::Day, is, then, now);
        assert!(!over(Phase::Day, then));
        assert!(over(Phase::Dusk, then + hours(1)));
        assert!(!over(Phase::Day, then + hours(9)));
        assert!(over(Phase::Day, then + hours(10)));
        // 16:00, and awake again at 09:00 the next day.
        assert!(over(Phase::Day, then + hours(17)));
        // The clock set back: a little keeps the click, a day does not.
        assert!(!over(Phase::Day, then - Duration::from_secs(2)));
        assert!(over(Phase::Day, then - hours(24)));
    }

    use super::*;

    #[test]
    fn the_clocks_room_is_the_same_all_day() {
        for time in ["9:59 AM", "10:00 AM", "12:59 PM", "1:00 PM"] {
            assert_eq!(clock_room(time), "00:00 AM", "{time}");
        }
        // 24 hours: the same length, no wider than it has to be.
        assert_eq!(clock_room("21:47"), "00:00");
        assert_eq!(clock_room("9:05:07"), "00:00:00");
        assert_eq!(clock_room(""), "");
    }

    #[test]
    fn a_join_fails_only_at_its_last_look() {
        let mut j = Some(Join { ssid: "Cafe".into(), seq: 2, failed: false });
        settle(&mut j, |_| false, 2, false);
        settle(&mut j, |_| false, 1, true);
        assert!(j.as_ref().is_some_and(|j| !j.failed), "not the last look, nor this click's");
        settle(&mut j, |_| false, 2, true);
        assert!(j.as_ref().is_some_and(|j| j.failed));
        // A late join.
        settle(&mut j, |n| n == "Cafe", 2, true);
        assert_eq!(j, None);
    }

    #[test]
    fn only_a_turn_down_of_something_muted_is_ignored() {
        assert!(hushed(true, -2));
        assert!(!hushed(true, 2) && !hushed(false, -2) && !hushed(false, 2));
    }

    #[test]
    fn small_wheel_steps_add_up_to_a_notch() {
        let mut w = Notches::default();
        assert_eq!((w.add('a', 120), w.add('a', -240)), (1, -2));
        assert_eq!((w.add('a', 50), w.add('a', 50), w.add('a', 50)), (0, 0, 1));
        // 30 are left over; the other way, or another target, starts from nothing.
        assert_eq!((w.add('a', -100), w.add('a', -20)), (0, -1));
        assert_eq!((w.add('a', 100), w.add('b', 100), w.add('b', 20)), (0, 0, 1));
    }

    #[test]
    fn a_program_beside_ours_is_offered_only_when_it_is_there() {
        let there = Path::new("apps").join("liquid-mini.exe");
        let exe = Path::new("apps").join("glassbar.exe");
        assert_eq!(beside(&exe, "liquid-mini.exe", |p| p == there), Some(there.clone()));
        assert_eq!(beside(&exe, "liquid-mini.exe", |_| false), None);
        assert_eq!(beside(Path::new(""), "liquid-mini.exe", |_| true), None);
    }

    #[test]
    fn a_popup_wider_than_its_screen_keeps_its_left_edge() {
        assert_eq!(fit(500, 8, 900), 500);
        assert_eq!(fit(-40, 8, 900), 8);
        assert_eq!(fit(1000, 8, 900), 900);
        // 1080 wide screen, 1400 wide previews: the limits cross.
        assert_eq!(fit(-160, 8, 1080 - 8 - 1400), 8);
        assert_eq!(fit(-2000, -1920 + 8, -8 - 2500), -1912, "a screen left of the main one");
    }

    #[test]
    fn dragged_apps_keep_their_order() {
        let keys = |s: &str| s.chars().map(String::from).collect::<Vec<_>>();
        let mut order = Vec::new();
        let sorted = |order: &[String], now: &str| {
            let mut v = keys(now);
            v.sort_by_key(|k| place(order, k));
            v.concat()
        };
        assert_eq!(sorted(&order, "abc"), "abc", "nothing dragged");
        reorder(&mut order, &keys("abc"), "c", "a");
        assert_eq!(sorted(&order, "abc"), "cab");
        reorder(&mut order, &keys("cab"), "c", "b");
        assert_eq!(sorted(&order, "abc"), "abc", "to the right");
        reorder(&mut order, &keys("abc"), "c", "a");
        assert_eq!(sorted(&order, "abde"), "abde", "new apps go last, as they opened");
        assert_eq!(sorted(&order, "abdec"), "cabde", "one opened again takes its place back");
        reorder(&mut order, &keys("abde"), "e", "a");
        assert_eq!(sorted(&order, "abde"), "eabd");
        reorder(&mut order, &keys("abde"), "e", "zz");
        assert_eq!(sorted(&order, "abde"), "eabd", "nowhere to go");
        // Apps with a button for each window: their keys come more than once.
        let mut order = Vec::new();
        reorder(&mut order, &keys("aabbbc"), "a", "b");
        assert_eq!(order, keys("bac"));
        reorder(&mut order, &keys("bbbaac"), "b", "b");
        assert_eq!(order, keys("bac"));
    }

    #[test]
    fn a_screens_front_window_decides_for_its_garden() {
        let at = |screen, blocks, pinned| Front { screen, blocks, pinned };
        let hidden = |w: &[Front]| garden_hidden(&[1, 2], w);
        assert_eq!(hidden(&[]), [false, false]);
        assert_eq!(hidden(&[at(1, true, false)]), [true, false]);
        // A normal window over a maximized one; the other screen has its own.
        assert_eq!(hidden(&[at(1, false, false), at(1, true, false), at(2, true, false)]), [false, true]);
        // A small window kept on top is passed over, a filling one is not.
        assert_eq!(hidden(&[at(2, false, true), at(2, true, false), at(1, true, true)]), [true, true]);
    }

    #[test]
    fn a_garden_fades_reverses_from_the_middle_and_finishes() {
        let mut a = Animated::new(0.0, false);
        fade(&mut a, 1000.0, true, false);
        assert!((a.value(1040.0) - 0.25).abs() < 0.01, "a quarter of the time, a quarter of the way");
        // Asked again on every sync: no new start.
        fade(&mut a, 1080.0, true, false);
        assert!((a.value(1080.0) - 0.5).abs() < 1e-3);
        assert!(!a.settled(1159.0) && a.settled(1160.0));
        let before = a.value(1080.0);
        fade(&mut a, 1080.0, false, false);
        assert_eq!(a.value(1080.0), before, "no jump");
        assert!((a.value(1110.0) - before * 0.75).abs() < 0.01, "and on the way out");
        assert!(!a.settled(1199.0) && a.settled(1200.0));
        assert_eq!(a.value(1200.0), 0.0);
    }

    #[test]
    fn a_garden_without_motion_or_under_full_screen_changes_at_once() {
        let mut a = Animated::new(0.0, false);
        fade(&mut a, 0.0, true, true);
        assert!(a.settled(0.0) && a.value(0.0) == 1.0);
        // Cuts a fade already on its way out.
        fade(&mut a, 10.0, false, false);
        fade(&mut a, 20.0, false, true);
        assert!(a.settled(20.0) && a.value(20.0) == 0.0);
    }

    #[test]
    fn only_a_program_missing_from_a_present_drive_was_removed() {
        let there = |have: &'static [&'static str]| move |p: &str| have.contains(&p);
        assert!(!removed(r"C:\a.exe", there(&[r"C:\", r"C:\a.exe"])));
        assert!(removed(r"C:\a.exe", there(&[r"C:\"])));
        assert!(!removed(r"E:\games\a.exe", there(&[r"C:\"])), "unplugged");
        assert!(!removed(r"\\nas\apps\a.exe", there(&[r"C:\"])), "share out of reach");
        assert!(removed(r"\\nas\apps\a.exe", there(&[r"\\nas\apps\"])));
        assert!(removed("a.exe", there(&[r"C:\"])));
        assert!(removed("é:", there(&[])), "odd text does not panic");
    }

    #[test]
    fn input_is_joined_only_when_refused_and_never_in_qa() {
        assert!(joins_input(false, false, 7, 8, false, false));
        assert!(!joins_input(true, false, 7, 8, false, false), "QA run");
        assert!(!joins_input(false, true, 7, 8, false, false), "already in front");
        assert!(!joins_input(false, false, 0, 8, false, false), "nothing in front");
        assert!(!joins_input(false, false, 8, 8, false, false), "our own thread");
        assert!(!joins_input(false, false, 7, 8, true, false), "mouse button down");
        assert!(!joins_input(false, false, 7, 8, false, true), "switched off");
    }

    #[test]
    fn only_a_listed_window_takes_the_mark_at_once() {
        assert!(moves_mark(2, 1, [1, 2]));
        assert!(!moves_mark(3, 1, [1, 2]), "not listed: the full read decides");
        assert!(!moves_mark(1, 1, [1, 2]), "marked already");
        assert!(!moves_mark(0, 1, [1, 2]), "nothing in front");
    }

    #[test]
    fn a_stream_of_events_restarts_the_read_only_for_a_while() {
        assert_eq!(refresh_since(None, 500.0), Some(500.0), "the first event");
        assert_eq!(refresh_since(Some(500.0), 529.0), Some(500.0), "started over, to settle");
        assert_eq!(refresh_since(Some(500.0), 599.0), Some(500.0));
        assert_eq!(refresh_since(Some(500.0), 600.0), None, "left to run out");
    }
}
