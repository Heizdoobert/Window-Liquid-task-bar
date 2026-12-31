//! Which keys Glassbar takes from Windows, free of Win32 so it can be tested anywhere.
//! `winkey.rs` holds the hook that asks. Nothing about other keys is kept, only that one was
//! pressed while the Windows key was down.

const ESC: u16 = 0x1B;
const A: u16 = 0x41;
const B: u16 = 0x42;
const N: u16 = 0x4E;
const R: u16 = 0x52;
const S: u16 = 0x53;
const T: u16 = 0x54;

/// The modifier keys held now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    /// Either Alt.
    pub alt: bool,
    /// The right Alt: AltGr on many layouts, where it types characters.
    pub right_alt: bool,
    pub win: bool,
}

/// Win + a number, by its modifiers, as on Windows' taskbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberKey {
    /// Start or switch to it.
    Activate,
    /// Shift: another window of it.
    NewWindow,
    /// Ctrl: its last active window.
    LastWindow,
    /// Alt: its menu (jump list).
    Menu,
    /// Ctrl+Shift: another one, as administrator.
    NewAsAdmin,
}

impl NumberKey {
    fn of(m: Mods) -> Option<NumberKey> {
        match (m.shift, m.ctrl, m.alt) {
            (false, false, false) => Some(NumberKey::Activate),
            (true, false, false) => Some(NumberKey::NewWindow),
            (false, true, false) => Some(NumberKey::LastWindow),
            (false, false, true) => Some(NumberKey::Menu),
            (true, true, false) => Some(NumberKey::NewAsAdmin),
            _ => None,
        }
    }

    /// In a message's wparam: the number (1 to 10), and above it what to do. A plain Win + number
    /// is just the number.
    pub fn encode(self, n: usize) -> usize {
        n | ((self as usize) << 8)
    }

    pub fn decode(w: usize) -> Option<(usize, NumberKey)> {
        use NumberKey::*;
        let what = *[Activate, NewWindow, LastWindow, Menu, NewAsAdmin].get(w >> 8)?;
        let n = w & 0xFF;
        (1..=10).contains(&n).then_some((n, what))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Windows gets the key.
    Pass,
    /// Windows gets the key-up of Win, masked so Start stays shut; the launcher opens or not.
    Mask { launcher: bool },
    /// Every other action keeps the key from Windows. This one does nothing more.
    Drop,
    Launcher,
    Number(usize, NumberKey),
    /// Win+T: keyboard focus to the dock's buttons (from the last one with Shift).
    FocusButtons { back: bool },
    /// Win+B: keyboard focus to the tray.
    FocusTray,
    /// Win+A: the control center; Win+N: the calendar.
    Panel { calendar: bool },
    /// Ctrl+Alt+Shift+R: give Windows' taskbar back and quit.
    Panic,
    /// Esc alone: close the panel or menu that is open.
    ClosePanel,
}

/// A held key repeats within this time (ms): Windows' longest delay, with Filter Keys.
const REPEATS_WITHIN: u32 = 2000;

#[derive(Clone, Copy, Debug, Default)]
pub struct Keys {
    win: bool,
    /// While Win was down, a key reached Windows (one of its shortcuts).
    passed: bool,
    /// While Win was down, Glassbar took a key.
    used: bool,
    /// Glassbar's keys whose key-up it must take as well: a bit each, from Esc (0x1B) to Z (0x5A).
    taken: u64,
    /// When one of those was last seen down (ms, wraps).
    taken_at: u32,
}

impl Keys {
    pub const NEW: Keys = Keys { win: false, passed: false, used: false, taken: 0, taken_at: 0 };

    /// The decision for a key going down or up at `time` (ms). `mods` is asked only for the few keys that
    /// need it. `launcher`: Glassbar's launcher stands in for Start and search. `panels`: Glassbar's
    /// panels stand in for Windows' on Win+A and Win+N. `sticky`: a panel or menu that stays until
    /// put away is open, and plain Esc is for it.
    #[allow(clippy::too_many_arguments)]
    pub fn decide(&mut self, vk: u16, down: bool, time: u32, launcher: bool, panels: bool, sticky: bool, mods: impl FnOnce() -> Mods) -> Action {
        if matches!(vk, 0x5B | 0x5C) {
            if down {
                // Windows counts it as held only from its second event on. Ours may be left over
                // from Win+L, whose key-up the lock screen got.
                if !self.win || !mods().win {
                    *self = Keys { win: true, taken: self.taken, taken_at: self.taken_at, ..Keys::NEW };
                }
                return Action::Pass;
            }
            if !std::mem::take(&mut self.win) || self.passed {
                return Action::Pass;
            }
            return match (self.used, launcher) {
                (true, _) => Action::Mask { launcher: false },
                (false, true) => Action::Mask { launcher: true },
                (false, false) => Action::Pass,
            };
        }
        if matches!(vk, 0x10..=0x12 | 0xA0..=0xA5) {
            return Action::Pass;
        }
        if !(matches!(vk, 0x30..=0x39 | ESC | B | R | S | T) || panels && matches!(vk, A | N)) {
            self.passed |= self.win && down;
            return Action::Pass;
        }
        let bit = 1u64 << (vk - ESC);
        if !down {
            let ours = self.taken & bit != 0;
            self.taken &= !bit;
            return if ours { Action::Drop } else { Action::Pass };
        }
        // Repeating while held; later than that, its key-up went to a program run as administrator,
        // for which Windows does not call the hook.
        if self.taken & bit != 0 && time.wrapping_sub(self.taken_at) <= REPEATS_WITHIN {
            self.taken_at = time;
            return Action::Drop;
        }
        self.taken &= !bit;
        let m = mods();
        // Win+L: the lock screen got the key-up of Win.
        self.win &= m.win;
        let plain = !m.shift && !m.ctrl && !m.alt;
        let action = match vk {
            0x30..=0x39 if self.win => {
                let n = if vk == 0x30 { 10 } else { usize::from(vk - 0x30) };
                NumberKey::of(m).map_or(Action::Pass, |k| Action::Number(n, k))
            }
            T if self.win && !m.ctrl && !m.alt => Action::FocusButtons { back: m.shift },
            B if self.win && plain => Action::FocusTray,
            A | N if self.win && plain => Action::Panel { calendar: vk == N },
            S if self.win && plain && launcher => Action::Launcher,
            R if m.ctrl && m.alt && m.shift && !m.right_alt && !m.win => Action::Panic,
            // Not with Shift: that is Task Manager.
            ESC if launcher && m.ctrl && !m.shift && !m.alt && !m.win => Action::Launcher,
            ESC if sticky && plain && !m.win => Action::ClosePanel,
            _ => Action::Pass,
        };
        if action == Action::Pass {
            self.passed |= self.win;
        } else {
            self.taken |= bit;
            self.taken_at = time;
            self.used |= self.win;
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIN: u16 = 0x5B;
    const E: u16 = 0x45;
    const THREE: u16 = 0x33;
    const NONE: Mods = Mods { shift: false, ctrl: false, alt: false, right_alt: false, win: false };
    const W: Mods = Mods { win: true, ..NONE };

    /// Win down, a key down and up, Win up: what each of the last three gave.
    fn chord(launcher: bool, vk: u16, m: Mods) -> [Action; 3] {
        let mut k = Keys::NEW;
        assert_eq!(k.decide(WIN, true, 0, launcher, false, false, || NONE), Action::Pass);
        [k.decide(vk, true, 0, launcher, false, false, || m), k.decide(vk, false, 0, launcher, false, false, || m), k.decide(WIN, false, 0, launcher, false, false, || NONE)]
    }
    fn alone(launcher: bool, vk: u16, m: Mods) -> Action {
        let mut k = Keys::NEW;
        k.decide(vk, true, 0, launcher, false, false, || m)
    }
    const PASSED: [Action; 3] = [Action::Pass; 3];

    #[test]
    fn start_and_search_are_windows_own_by_default() {
        let mut k = Keys::NEW;
        assert_eq!(k.decide(WIN, true, 0, false, false, false, || NONE), Action::Pass);
        assert_eq!(k.decide(WIN, false, 0, false, false, false, || NONE), Action::Pass);
        assert_eq!(chord(false, S, W), PASSED);
        assert_eq!(alone(false, ESC, Mods { ctrl: true, ..NONE }), Action::Pass);
    }

    #[test]
    fn the_launcher_takes_them_when_it_is_on() {
        let mut k = Keys::NEW;
        k.decide(WIN, true, 0, true, false, false, || NONE);
        k.decide(WIN, true, 0, true, false, false, || W); // repeating
        k.decide(0xA0, true, 0, true, false, false, || NONE); // a modifier alone changes nothing
        assert_eq!(k.decide(WIN, false, 0, true, false, false, || NONE), Action::Mask { launcher: true });
        assert_eq!(k.decide(WIN, false, 0, true, false, false, || NONE), Action::Pass, "a stray key-up");
        assert_eq!(chord(true, S, W), [Action::Launcher, Action::Drop, Action::Mask { launcher: false }]);
        assert_eq!(chord(true, S, Mods { shift: true, ..W }), PASSED, "the screenshot");
        assert_eq!(alone(true, ESC, Mods { ctrl: true, ..NONE }), Action::Launcher);
        assert_eq!(alone(true, ESC, Mods { ctrl: true, shift: true, ..NONE }), Action::Pass, "Task Manager");
        assert_eq!(alone(true, ESC, NONE), Action::Pass);
    }

    #[test]
    fn win_and_a_number_with_its_variants() {
        for (m, what) in [
            (W, NumberKey::Activate),
            (Mods { shift: true, ..W }, NumberKey::NewWindow),
            (Mods { ctrl: true, ..W }, NumberKey::LastWindow),
            (Mods { alt: true, ..W }, NumberKey::Menu),
            (Mods { ctrl: true, shift: true, ..W }, NumberKey::NewAsAdmin),
        ] {
            assert_eq!(chord(false, THREE, m), [Action::Number(3, what), Action::Drop, Action::Mask { launcher: false }]);
            assert_eq!(NumberKey::decode(what.encode(3)), Some((3, what)));
        }
        assert_eq!(chord(false, 0x30, W)[0], Action::Number(10, NumberKey::Activate));
        assert_eq!(NumberKey::Activate.encode(3), 3);
        assert_eq!((NumberKey::decode(0), NumberKey::decode(11), NumberKey::decode(0x501)), (None, None, None));
        assert_eq!(alone(false, THREE, NONE), Action::Pass);
    }

    #[test]
    fn a_held_number_acts_once() {
        let mut k = Keys::NEW;
        k.decide(WIN, true, 0, false, false, false, || NONE);
        k.decide(THREE, true, 0, false, false, false, || W);
        assert_eq!(k.decide(THREE, true, 0, false, false, false, || W), Action::Drop);
        // Win let go first: the number's key-up is still ours.
        k.decide(WIN, false, 0, false, false, false, || NONE);
        assert_eq!(k.decide(THREE, false, 0, false, false, false, || NONE), Action::Drop);
        assert_eq!(k.decide(THREE, true, 0, false, false, false, || NONE), Action::Pass);
    }

    #[test]
    fn focus_keys_and_the_windows_shortcuts_next_to_them() {
        assert_eq!(chord(false, T, W)[0], Action::FocusButtons { back: false });
        assert_eq!(chord(false, T, Mods { shift: true, ..W })[0], Action::FocusButtons { back: true });
        assert_eq!(chord(false, B, W)[0], Action::FocusTray);
        assert_eq!(chord(false, B, Mods { ctrl: true, shift: true, ..W }), PASSED, "restarts the graphics driver");
        assert_eq!(chord(true, E, W), PASSED);
        assert_eq!(chord(true, R, W), PASSED);
    }

    #[test]
    fn the_panic_hotkey() {
        let all = Mods { shift: true, ctrl: true, alt: true, right_alt: false, win: false };
        assert_eq!(alone(false, R, all), Action::Panic);
        assert_eq!(alone(false, R, Mods { shift: false, ..all }), Action::Pass);
        assert_eq!(alone(false, R, NONE), Action::Pass);
        assert_eq!(alone(false, R, Mods { right_alt: true, ..all }), Action::Pass, "AltGr+Shift+R types a character");
    }

    #[test]
    fn typing_after_the_lock_screen_is_not_taken() {
        let mut k = Keys::NEW;
        k.decide(WIN, true, 0, false, false, false, || NONE);
        k.decide(0x4C, true, 0, false, false, false, || W); // Win+L; its key-ups never come
        assert_eq!(k.decide(THREE, true, 0, false, false, false, || NONE), Action::Pass);
    }

    #[test]
    fn a_key_up_that_never_came_does_not_cost_a_keystroke() {
        let mut k = Keys::NEW;
        let start = u32::MAX - 100; // the clock wraps
        k.decide(WIN, true, start, false, false, false, || NONE);
        k.decide(THREE, true, start, false, false, false, || W); // an administrator's window opens: no key-ups
        let mut later = k;
        assert_eq!(k.decide(THREE, true, start.wrapping_add(1000), false, false, false, || W), Action::Drop, "the slowest repeat");
        assert_eq!(k.decide(THREE, true, start.wrapping_add(2900), false, false, false, || W), Action::Drop, "and the next");
        assert_eq!(later.decide(THREE, true, start.wrapping_add(2001), false, false, false, || NONE), Action::Pass);
        assert_eq!(later.decide(THREE, false, start.wrapping_add(2050), false, false, false, || NONE), Action::Pass);
    }

    #[test]
    fn win_alone_works_after_the_lock_screen() {
        let mut k = Keys::NEW;
        k.decide(WIN, true, 0, true, false, false, || NONE);
        k.decide(0x4C, true, 0, true, false, false, || W); // Win+L; its key-ups never come
        k.decide(WIN, true, 0, true, false, false, || NONE);
        assert_eq!(k.decide(WIN, false, 0, true, false, false, || W), Action::Mask { launcher: true });
    }

    const A: u16 = 0x41;
    const N: u16 = 0x4E;

    /// `chord`, with the panel keys taken.
    fn panel_chord(launcher: bool, vk: u16, m: Mods) -> [Action; 3] {
        let mut k = Keys::NEW;
        k.decide(WIN, true, 0, launcher, true, false, || NONE);
        [k.decide(vk, true, 0, launcher, true, false, || m), k.decide(vk, false, 0, launcher, true, false, || m), k.decide(WIN, false, 0, launcher, true, false, || NONE)]
    }

    #[test]
    fn win_a_and_win_n_open_the_panels_and_start_stays_shut() {
        for launcher in [false, true] {
            for (vk, calendar) in [(A, false), (N, true)] {
                assert_eq!(panel_chord(launcher, vk, W), [Action::Panel { calendar }, Action::Drop, Action::Mask { launcher: false }]);
            }
        }
    }

    #[test]
    fn with_panels_off_win_a_and_win_n_are_windows_own() {
        for vk in [A, N] {
            assert_eq!(chord(false, vk, W), PASSED);
            assert_eq!(chord(true, vk, W), PASSED);
            // Not even the modifiers are read, as before the panel keys existed.
            let mut k = Keys::NEW;
            k.decide(WIN, true, 0, false, false, false, || NONE);
            assert_eq!(k.decide(vk, true, 0, false, false, false, || unreachable!()), Action::Pass);
        }
    }

    #[test]
    fn panel_keys_need_win_and_nothing_else() {
        for vk in [A, N] {
            for m in [Mods { shift: true, ..W }, Mods { ctrl: true, ..W }, Mods { alt: true, ..W }] {
                assert_eq!(panel_chord(false, vk, m), PASSED);
            }
            let mut k = Keys::NEW;
            assert_eq!(k.decide(vk, true, 0, false, true, false, || NONE), Action::Pass, "typing");
        }
    }

    #[test]
    fn a_held_panel_key_acts_once() {
        let mut k = Keys::NEW;
        k.decide(WIN, true, 0, false, true, false, || NONE);
        k.decide(A, true, 0, false, true, false, || W);
        assert_eq!(k.decide(A, true, 30, false, true, false, || W), Action::Drop);
        k.decide(WIN, false, 40, false, true, false, || NONE);
        assert_eq!(k.decide(A, false, 50, false, true, false, || NONE), Action::Drop);
    }

    #[test]
    fn panel_keys_after_the_lock_screen_are_typing() {
        let mut k = Keys::NEW;
        k.decide(WIN, true, 0, false, true, false, || NONE);
        k.decide(0x4C, true, 0, false, true, false, || W); // Win+L; its key-ups never come
        assert_eq!(k.decide(A, true, 0, false, true, false, || NONE), Action::Pass);
        assert_eq!(k.decide(N, true, 0, false, true, false, || NONE), Action::Pass);
    }

    const CTRL: Mods = Mods { ctrl: true, ..NONE };

    #[test]
    fn esc_closes_an_open_panel_and_is_windows_own_without_one() {
        let mut k = Keys::NEW;
        assert_eq!(k.decide(ESC, true, 0, false, false, false, || NONE), Action::Pass);
        assert_eq!(k.decide(ESC, false, 10, false, false, false, || NONE), Action::Pass);
        assert_eq!(k.decide(ESC, true, 20, false, false, true, || NONE), Action::ClosePanel);
        // The panel is gone by now: the repeats and the key-up are still ours.
        assert_eq!(k.decide(ESC, true, 500, false, false, false, || NONE), Action::Drop);
        assert_eq!(k.decide(ESC, false, 510, false, false, false, || NONE), Action::Drop);
        assert_eq!(k.decide(ESC, true, 520, false, false, false, || NONE), Action::Pass);
    }

    #[test]
    fn esc_with_a_modifier_is_as_before_with_a_panel_open() {
        for launcher in [false, true] {
            for (m, what) in [
                (CTRL, if launcher { Action::Launcher } else { Action::Pass }),
                (Mods { shift: true, ..CTRL }, Action::Pass),
                (Mods { alt: true, ..NONE }, Action::Pass),
                (Mods { shift: true, ..NONE }, Action::Pass),
                (W, Action::Pass),
            ] {
                let mut k = Keys::NEW;
                assert_eq!(k.decide(ESC, true, 0, launcher, false, true, || m), what, "{m:?}");
            }
        }
    }
}
