//! Every message Glassbar posts to itself, in one list so no two can share a number.
//! Free of Win32; the test runs anywhere.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

const APP: u32 = 0x8000; // WM_APP

macro_rules! messages {
    ($($(#[$doc:meta])* $name:ident = $n:literal;)*) => {
        $($(#[$doc])* pub const $name: u32 = APP + $n;)*
        #[cfg(test)]
        const ALL: &[(&str, u32)] = &[$((stringify!($name), $name)),*];
    };
}

messages! {
    /// A decoded image is ready.
    WM_IMAGE = 1;
    /// What is behind a dock changed.
    WM_BEHIND = 2;

    WM_REFRESH = 20;
    WM_DRAW = 21;
    WM_ICONS = 22;
    WM_TRAY = 23;
    WM_SCREENS = 24;
    WM_SCANNED = 25;
    WM_TASKBAR_SHOWN = 26;
    WM_APPBAR = 27;
    WM_SECOND = 28;
    /// Start pressed while a menu was open: the menu, pop-up and dock go away.
    WM_PUT_AWAY = 29;
    /// What is playing changed.
    WM_MEDIA = 30;
    /// The radios, the network name or the brightness changed.
    WM_CONTROLS = 31;
    /// A controller button was pressed (or a held direction repeats): wparam is one of `pad`'s
    /// bits. (qa.ps1 posts it by number.)
    WM_PAD = 32;
    /// A dock's screen may have a new scale.
    WM_DPI = 33;
    /// `config.toml` changed on disk.
    WM_CONFIG = 34;
    /// the network, the volume or the input language changed.
    WM_STATUS = 35;
    /// A jump list was read.
    WM_JUMPLIST = 36;
    /// A badge or progress changed.
    WM_TASKBAND = 37;
    /// The session was locked, unlocked, connected or disconnected (WM_WTSSESSION_CHANGE's wparam).
    WM_SESSION = 38;

    /// Open or close Glassbar's launcher.
    WM_WINKEY = 40;
    /// Win + a number; wparam for `keys::NumberKey::decode` (without modifiers just the number, 1
    /// to 10).
    WM_WINNUM = 41;
    /// Windows' Start menu is on screen.
    WM_START_SHOWN = 42;
    /// Keyboard focus to the dock; wparam one of `winkey::FOCUS_*`.
    WM_DOCKFOCUS = 43;
    /// UI Automation asks for an element.
    WM_UIA = 44;
    /// To the keyboard hook's thread: set the hook again.
    WM_REARM = 45;
    /// Win+A (wparam 0, the control center) or Win+N (1, the calendar).
    WM_PANELS = 46;
    /// The answer to the one-time question about Glassbar's panels.
    WM_PANELS_ANSWER = 47;
    /// The `wallpaper` thread has an answer in `Reads`. Carries nothing: any program can post it,
    /// and then nothing is found.
    WM_WALLPAPER = 48;
    /// The outputs or apps on the `status` thread changed. Carries nothing.
    WM_MIXER = 49;
    /// The `frames` thread: the compositor has a new frame, the docks' slide takes a step.
    /// Carries nothing; with no slide running it does nothing.
    WM_FRAME = 50;
    /// Esc with a panel or menu open. Carries nothing.
    WM_ESCAPE = 51;
    /// The wheel over what is playing changed that app's volume (`mixer::take_stepped`).
    /// Carries nothing.
    WM_APP_VOLUME = 52;

    // QA only (`WM_QA_WIN..=WM_QA_SHELF` is ignored outside a QA run). qa.ps1 has these numbers.
    WM_QA_WIN = 60;
    WM_QA_CLICK = 61;
    WM_QA_HOVER = 62;
    WM_QA_CMD = 63;
    WM_QA_DRAG = 64;
    WM_QA_POPUP = 65;
    WM_QA_STATE = 66;
    WM_QA_WHEEL = 67;
    WM_QA_ROW = 68;
    WM_QA_WINNUM = 69;
    WM_QA_DESKTOP = 70;
    /// A button held down on the first dock (w = 1) or let go (w = 0): the liquid drop squashes.
    WM_QA_POINT = 71;
    /// Dragging on the shelf: w = 0 press the page's l-th tile, 1 press the l-th item standing on
    /// the first dock, 2 move, 3 let go (l = x, y in that dock's pixels), 4 the capture is lost.
    WM_QA_SHELF = 72;

    /// Stand-in programs: their tray icon's callback, and "flash now".
    WM_STANDIN_TRAY = 80;
    WM_STANDIN_FLASH = 81;
}

// ---------- The wallpaper read ahead (`WM_WALLPAPER`) ----------

/// A screen as a read names it: its handle, area (left, top, right, bottom) and the bits of its
/// scale. A dock that went, or whose screen or scale changed, matches no earlier answer.
pub type ScreenKey = (isize, [i32; 4], u32);

/// Which of a screen's two wallpaper pictures a read is for: the strip along its dock, or the
/// part its pop-ups need beyond that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Strip {
    Dock,
    Panel,
}

/// What is asked of the `wallpaper` thread and what it answered, shared between it and the UI
/// thread. At most one request per screen, the newest, and one thread.
pub struct Reads<J, A, K = ScreenKey> {
    /// Per screen, the request no answer was collected for: its number, the job, and whether the
    /// thread has it.
    asked: Vec<(K, u64, J, bool)>,
    /// Answers not collected yet. None: the read failed.
    answers: Vec<(K, u64, Option<A>)>,
    last: u64,
    busy: bool,
}

impl<J: Clone, A, K: Copy + PartialEq> Reads<J, A, K> {
    pub const fn new() -> Self {
        Reads { asked: Vec::new(), answers: Vec::new(), last: 0, busy: false }
    }

    /// Asks for `job`, in place of what was asked for that screen before. True when no thread is
    /// running: the caller starts one, or calls `clear` and `idle` if it cannot.
    pub fn ask(&mut self, key: K, job: J) -> bool {
        self.last += 1;
        self.asked.retain(|a| a.0 != key);
        self.asked.push((key, self.last, job, false));
        !std::mem::replace(&mut self.busy, true)
    }

    /// What is asked for a screen and not collected yet.
    pub fn asked(&self, key: K) -> Option<&J> {
        self.asked.iter().find(|a| a.0 == key).map(|a| &a.2)
    }

    /// The thread's next job. None: it is to end (a later `ask` starts another).
    pub fn take(&mut self) -> Option<(K, u64, J)> {
        let next = self.asked.iter_mut().find(|a| !a.3);
        self.busy = next.is_some();
        next.map(|a| {
            a.3 = true;
            (a.0, a.1, a.2.clone())
        })
    }

    pub fn idle(&mut self) {
        self.busy = false;
    }

    fn current(&self, key: K, n: u64) -> bool {
        self.asked.iter().any(|a| a.0 == key && a.1 == n)
    }

    /// The thread's answer to request `n`. False when it is out of date, and dropped.
    pub fn answer(&mut self, key: K, n: u64, answer: Option<A>) -> bool {
        let current = self.current(key, n);
        if current {
            self.answers.retain(|a| a.0 != key);
            self.answers.push((key, n, answer));
        }
        current
    }

    /// The UI thread could not be told of the answer to `n`: the request is forgotten, to be
    /// asked again when it is next needed.
    pub fn give_up(&mut self, key: K, n: u64) {
        self.asked.retain(|a| (a.0, a.1) != (key, n));
        self.answers.retain(|a| (a.0, a.1) != (key, n));
    }

    /// The answers that are still wanted; their requests are done.
    pub fn collect(&mut self) -> Vec<(K, Option<A>)> {
        let mut out = Vec::new();
        for (key, n, answer) in std::mem::take(&mut self.answers) {
            if self.current(key, n) {
                self.asked.retain(|a| a.0 != key);
                out.push((key, answer));
            }
        }
        out
    }

    /// The wallpaper, look or mode changed: all that was asked and answered is out of date.
    pub fn clear(&mut self) {
        self.asked.clear();
        self.answers.clear();
    }
}

impl<J: Clone, A, K: Copy + PartialEq> Default for Reads<J, A, K> {
    fn default() -> Self {
        Self::new()
    }
}

/// Takes what an old dock held for the new one on the same screen, so it is not read again.
pub fn handed_on<T>(old: &mut Vec<(ScreenKey, T)>, key: ScreenKey) -> Option<T> {
    old.iter().position(|o| o.0 == key).map(|i| old.swap_remove(i).1)
}

/// Whether a screen's panel wallpaper is read before a panel asks for it: only for wallpaper
/// glass, and only with nothing held or on its way.
pub fn reads_ahead(wallpaper_glass: bool, held: bool, asked: bool) -> bool {
    wallpaper_glass && !held && !asked
}

// ---------- The dock's slide (`WM_FRAME`) ----------

/// A dock's whole way in or out.
const SLIDE_MS: f32 = 150.0;

/// A slide that has not ended after this long is ended by a timer: the compositor's wait did
/// not come back, or a frame was lost.
pub const SLIDE_LIMIT_MS: u32 = 500;

/// Where a dock's slide is `dt_ms` after it was at `shown`, on its way to `target` (0 hidden,
/// 1 out). Ends exactly at `target`: a dock left a hair above hidden stays a shown window just
/// off the screen, over the strip at the screen's edge, and the pointer can't bring it out.
/// A long pause counts as 40 ms, so a slide is still seen.
pub fn slid(shown: f32, target: f32, dt_ms: f32) -> f32 {
    let step = dt_ms.clamp(0.0, 40.0) / SLIDE_MS;
    let next = if target > shown { (shown + step).min(target) } else { (shown - step).max(target) };
    if (next - target).abs() <= 0.001 { target } else { next }
}

/// The time a dock's next step counts from, as its slide is about to run at `now`. A dock at
/// rest (exactly in or out) has an old one, which would be taken as a long pause; one half way
/// keeps its own.
pub fn slide_clock(shown: f32, slid_at: f64, now: f64) -> f64 {
    if shown == 0.0 || shown == 1.0 { now } else { slid_at }
}

/// Keeps the `frames` thread from spinning: counts the waits for the compositor in a row that
/// failed or did not wait.
#[derive(Default)]
pub struct Pace(u8);

impl Pace {
    /// After a wait that succeeded (`ok`) or not and took `ms`: how long to sleep as well (ms).
    /// From the third bad one in a row, until one waits again.
    pub fn after(&mut self, ok: bool, ms: f64) -> Option<u64> {
        self.0 = if ok && ms >= 1.0 { 0 } else { (self.0 + 1).min(3) };
        (self.0 == 3).then_some(8)
    }
}

/// What the UI thread and the `frames` thread share: which thread should run, and whether a
/// `WM_FRAME` is waiting. Only the UI thread starts and stops.
pub struct SlideRun {
    /// The number of the thread that is to run; 0: nothing moves.
    run: AtomicU64,
    started: AtomicU64,
    waiting: AtomicBool,
}

impl SlideRun {
    pub const fn new() -> Self {
        SlideRun { run: AtomicU64::new(0), started: AtomicU64::new(0), waiting: AtomicBool::new(false) }
    }

    /// Something moves. A number when no thread runs: the caller starts one with it.
    pub fn start(&self) -> Option<u64> {
        if self.run.load(SeqCst) != 0 {
            return None;
        }
        let n = self.started.fetch_add(1, SeqCst) + 1;
        self.run.store(n, SeqCst);
        Some(n)
    }

    /// All is still: the thread ends after its present wait.
    pub fn stop(&self) {
        self.run.store(0, SeqCst);
    }

    /// Thread `n` waited. None: it is to end. True: it is to post a `WM_FRAME`, none waits.
    pub fn due(&self, n: u64) -> Option<bool> {
        (self.run.load(SeqCst) == n).then(|| !self.waiting.swap(true, SeqCst))
    }

    /// No `WM_FRAME` waits after all: posting failed, or it never arrived.
    pub fn none_waiting(&self) {
        self.waiting.store(false, SeqCst);
    }

    /// The UI thread has the `WM_FRAME`. False when the slide is over: it is stale.
    pub fn taken(&self) -> bool {
        self.none_waiting();
        self.run.load(SeqCst) != 0
    }
}

impl Default for SlideRun {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slide_ends_exactly_shown_or_hidden_and_reverses_from_the_middle() {
        for (from, to) in [(0.0, 1.0), (1.0, 0.0)] {
            let (mut at, mut steps) = (from, 0);
            while at != to {
                at = slid(at, to, 1000.0 / 60.0);
                steps += 1;
                assert!((0.0..=1.0).contains(&at) && steps <= 10);
            }
            assert_eq!(steps, 9);
        }
        let half = slid(slid(0.0, 1.0, 40.0), 1.0, 35.0);
        assert!((half - 0.5).abs() < 1e-6);
        assert!(slid(half, 0.0, 15.0) < half);
        // A pause counts as 40 ms, a clock that went back as none.
        assert_eq!(slid(0.0, 1.0, 5000.0), slid(0.0, 1.0, 40.0));
        assert_eq!(slid(0.5, 1.0, -3.0), 0.5);
        assert_eq!(slid(0.9995, 1.0, 0.0), 1.0);
        assert_eq!(slid(1.0, 1.0, 16.0), 1.0);
    }

    #[test]
    fn a_slide_from_rest_starts_the_clock_and_a_reversal_keeps_it() {
        assert_eq!(slide_clock(0.0, 5.0, 900.0), 900.0);
        assert_eq!(slide_clock(1.0, 5.0, 900.0), 900.0);
        assert_eq!(slide_clock(0.5, 890.0, 900.0), 890.0);
    }

    #[test]
    fn a_wait_that_does_not_wait_is_slept_through() {
        let mut p = Pace::default();
        assert_eq!([p.after(true, 0.1), p.after(false, 20.0), p.after(true, 0.0)], [None, None, Some(8)]);
        // It stays so however long the trouble lasts.
        assert!((0..1000).all(|_| p.after(false, 0.0) == Some(8)));
        assert_eq!(p.after(true, 16.0), None);
        assert_eq!(p.after(true, 0.0), None);
    }

    #[test]
    fn one_thread_and_one_frame_at_a_time() {
        let f = SlideRun::new();
        let a = f.start().unwrap();
        assert_eq!(f.start(), None);
        assert_eq!(f.due(a), Some(true));
        assert_eq!(f.due(a), Some(false));
        assert!(f.taken());
        assert_eq!(f.due(a), Some(true));
        // Stopped with a frame on its way: it is stale, and the thread ends.
        f.stop();
        assert_eq!(f.due(a), None);
        assert!(!f.taken());
        // Started again before the old thread looked: only the new one goes on.
        let b = f.start().unwrap();
        assert_ne!(a, b);
        assert_eq!((f.due(a), f.due(b)), (None, Some(true)));
        f.none_waiting();
        assert_eq!(f.due(b), Some(true));
    }

    const A: ScreenKey = (1, [0, 0, 1920, 1080], 0x3f80_0000);
    const B: ScreenKey = (2, [1920, 0, 3840, 1080], 0x3f80_0000);

    #[test]
    fn requests_coalesce_and_one_thread_runs() {
        let mut r = Reads::<u8, u8>::new();
        assert!(r.ask(A, 1));
        assert!(!r.ask(A, 2));
        assert!(!r.ask(A, 3));
        assert!(!r.ask(B, 4));
        assert_eq!(r.asked(A), Some(&3));
        let (key, n, job) = r.take().unwrap();
        assert_eq!((key, job), (A, 3));
        assert!(r.answer(key, n, Some(30)));
        let (key, n, job) = r.take().unwrap();
        assert_eq!((key, job), (B, 4));
        assert!(r.answer(key, n, Some(40)));
        assert!(r.take().is_none());
        assert_eq!(r.collect(), [(A, Some(30)), (B, Some(40))]);
        assert!(r.asked(A).is_none() && r.asked(B).is_none());
        // The thread ended: the next request starts one.
        assert!(r.ask(A, 5));
    }

    #[test]
    fn out_of_date_answers_are_dropped() {
        let mut r = Reads::<u8, u8>::new();
        // Asked again while the thread reads.
        r.ask(A, 1);
        let (_, old, _) = r.take().unwrap();
        r.ask(A, 2);
        assert!(!r.answer(A, old, Some(10)));
        assert_eq!(r.asked(A), Some(&2));
        // Asked again between the answer and its collection.
        let (_, n, _) = r.take().unwrap();
        assert!(r.answer(A, n, Some(20)));
        r.ask(A, 3);
        assert!(r.collect().is_empty());
        assert_eq!(r.asked(A), Some(&3));
        // The wallpaper or look changed, while reading and after the answer.
        let (_, n, _) = r.take().unwrap();
        r.clear();
        assert!(!r.answer(A, n, Some(30)));
        r.ask(A, 4);
        let (_, n, _) = r.take().unwrap();
        assert!(r.answer(A, n, Some(40)));
        r.clear();
        assert!(r.collect().is_empty() && r.asked(A).is_none());
    }

    #[test]
    fn no_request_stays_pending() {
        let mut r = Reads::<u8, u8>::new();
        // A failed read.
        r.ask(A, 1);
        let (_, n, _) = r.take().unwrap();
        assert!(r.answer(A, n, None));
        assert_eq!(r.collect(), [(A, None)]);
        assert!(r.asked(A).is_none());
        // The UI thread could not be told.
        r.ask(A, 2);
        let (_, n, _) = r.take().unwrap();
        r.answer(A, n, Some(20));
        r.give_up(A, n);
        assert!(r.asked(A).is_none() && r.collect().is_empty());
        // The thread could not start.
        assert!(r.take().is_none());
        assert!(r.ask(A, 3));
        r.clear();
        r.idle();
        assert!(r.ask(A, 4));
    }

    #[test]
    fn a_dock_strip_and_a_panel_read_of_one_screen_do_not_replace_each_other() {
        let mut r = Reads::<u8, u8, (ScreenKey, Strip)>::new();
        r.ask((A, Strip::Dock), 1);
        r.ask((A, Strip::Panel), 2);
        r.ask((A, Strip::Dock), 3);
        assert_eq!((r.asked((A, Strip::Dock)), r.asked((A, Strip::Panel))), (Some(&3), Some(&2)));
        while let Some((key, n, job)) = r.take() {
            assert!(r.answer(key, n, Some(job * 10)));
        }
        assert_eq!(r.collect(), [((A, Strip::Panel), Some(20)), ((A, Strip::Dock), Some(30))]);
    }

    #[test]
    fn a_remade_dock_keeps_its_wallpaper_and_reads_nothing() {
        let mut old = vec![(A, 'a'), (B, 'b')];
        assert_eq!(handed_on(&mut old, B), Some('b'));
        assert_eq!(handed_on(&mut old, B), None);
        // Another scale, area or handle: read again.
        assert_eq!(handed_on(&mut old, (A.0, A.1, 0x3fc0_0000)), None);
        assert_eq!(handed_on(&mut old, (A.0, [0, 0, 1280, 720], A.2)), None);
        assert_eq!(handed_on(&mut old, (9, A.1, A.2)), None);
        assert!(!reads_ahead(true, true, false));
        assert!(!reads_ahead(true, false, true));
        assert!(!reads_ahead(false, false, false));
        assert!(reads_ahead(true, false, false));
    }

    #[test]
    fn no_two_messages_share_a_number() {
        for (i, (name, n)) in ALL.iter().enumerate() {
            assert!((APP..0xC000).contains(n), "{name} is outside WM_APP's range");
            assert_eq!((WM_QA_WIN..=WM_QA_SHELF).contains(n), name.starts_with("WM_QA_"), "{name}");
            for (other, m) in &ALL[i + 1..] {
                assert_ne!(n, m, "{name} and {other}");
            }
        }
    }
}
