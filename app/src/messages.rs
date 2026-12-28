//! Every message Glassbar posts to itself, in one list so no two can share a number.
//! Free of Win32; the test runs anywhere.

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

    // QA only (`WM_QA_WIN..=WM_QA_POINT` is ignored outside a QA run). qa.ps1 has these numbers.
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

    /// Stand-in programs: their tray icon's callback, and "flash now".
    WM_STANDIN_TRAY = 80;
    WM_STANDIN_FLASH = 81;
}

// ---------- The wallpaper read ahead (`WM_WALLPAPER`) ----------

/// A screen as a read names it: its handle, area (left, top, right, bottom) and the bits of its
/// scale. A dock that went, or whose screen or scale changed, matches no earlier answer.
pub type ScreenKey = (isize, [i32; 4], u32);

/// What is asked of the `wallpaper` thread and what it answered, shared between it and the UI
/// thread. At most one request per screen, the newest, and one thread.
pub struct Reads<J, A> {
    /// Per screen, the request no answer was collected for: its number, the job, and whether the
    /// thread has it.
    asked: Vec<(ScreenKey, u64, J, bool)>,
    /// Answers not collected yet. None: the read failed.
    answers: Vec<(ScreenKey, u64, Option<A>)>,
    last: u64,
    busy: bool,
}

impl<J: Clone, A> Reads<J, A> {
    pub const fn new() -> Self {
        Reads { asked: Vec::new(), answers: Vec::new(), last: 0, busy: false }
    }

    /// Asks for `job`, in place of what was asked for that screen before. True when no thread is
    /// running: the caller starts one, or calls `clear` and `idle` if it cannot.
    pub fn ask(&mut self, key: ScreenKey, job: J) -> bool {
        self.last += 1;
        self.asked.retain(|a| a.0 != key);
        self.asked.push((key, self.last, job, false));
        !std::mem::replace(&mut self.busy, true)
    }

    /// What is asked for a screen and not collected yet.
    pub fn asked(&self, key: ScreenKey) -> Option<&J> {
        self.asked.iter().find(|a| a.0 == key).map(|a| &a.2)
    }

    /// The thread's next job. None: it is to end (a later `ask` starts another).
    pub fn take(&mut self) -> Option<(ScreenKey, u64, J)> {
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

    fn current(&self, key: ScreenKey, n: u64) -> bool {
        self.asked.iter().any(|a| a.0 == key && a.1 == n)
    }

    /// The thread's answer to request `n`. False when it is out of date, and dropped.
    pub fn answer(&mut self, key: ScreenKey, n: u64, answer: Option<A>) -> bool {
        let current = self.current(key, n);
        if current {
            self.answers.retain(|a| a.0 != key);
            self.answers.push((key, n, answer));
        }
        current
    }

    /// The UI thread could not be told of the answer to `n`: the request is forgotten, to be
    /// asked again when it is next needed.
    pub fn give_up(&mut self, key: ScreenKey, n: u64) {
        self.asked.retain(|a| (a.0, a.1) != (key, n));
        self.answers.retain(|a| (a.0, a.1) != (key, n));
    }

    /// The answers that are still wanted; their requests are done.
    pub fn collect(&mut self) -> Vec<(ScreenKey, Option<A>)> {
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

impl<J: Clone, A> Default for Reads<J, A> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
            assert_eq!((WM_QA_WIN..=WM_QA_POINT).contains(n), name.starts_with("WM_QA_"), "{name}");
            for (other, m) in &ALL[i + 1..] {
                assert_ne!(n, m, "{name} and {other}");
            }
        }
    }
}
