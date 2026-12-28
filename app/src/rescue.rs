//! The rules that keep Windows' own taskbar recoverable, free of Win32 so they can be tested
//! anywhere. `taskbar.rs` supplies the real taskbar and process.

use std::io::Write;
use std::path::Path;

/// What the guard does once Glassbar's process has ended.
#[derive(Debug, PartialEq, Eq)]
pub enum AfterExit {
    /// Start Glassbar again, the taskbar still hidden.
    Restart,
    /// Give Windows' taskbar back.
    Restore,
}

/// Decides from how the process ended (exit code, seconds lived), or `None` when it was gone
/// before the guard could open it. `restarted`: the guard had already started it again once.
pub fn after_exit(ended: Option<(u32, u64)>, restarted: bool) -> AfterExit {
    match ended {
        Some((code, lived)) if crashed(code) && lived >= 60 && !restarted => AfterExit::Restart,
        _ => AfterExit::Restore,
    }
}

/// Whether a program that ended with this code crashed, rather than quit (0), failed to start (1)
/// or was ended by someone: Task Manager and taskkill give 1, Stop-Process gives -1.
fn crashed(code: u32) -> bool {
    // 101: a Rust panic. 0xC...: Windows' own errors, but not Ctrl+C, signing out, or being
    // closed because it did not respond.
    code == 101 || (code >= 0xC000_0000 && !matches!(code, 0xFFFF_FFFF | 0xC000_013A | 0xC000_0142 | 0xCFFF_FFFF))
}

/// Explorer's taskbar, or a test's stand-in.
pub trait Stock {
    fn present(&self) -> bool;
    /// Its auto-hide setting (`ABM_GETSTATE`).
    fn state(&self) -> u32;
    fn visible(&self) -> bool;
    fn hide(&self);
    /// Shows it with this setting; true once it is seen to be so.
    fn show(&self, state: u32) -> bool;
    /// Has Windows run `--recover` once at the next sign-in, or no longer. A help only: when it
    /// fails, hiding and giving back go on without it.
    fn recover_at_sign_in(&self, on: bool);
}

#[derive(Debug, PartialEq, Eq)]
pub enum Restored {
    /// No saved setting: never hidden, or given back already.
    NotHidden,
    Done,
    /// Explorer has no taskbar now; the saved setting is kept.
    NoTaskbar,
    /// Asked, but it does not show yet, or the saved setting cannot be read now; it is kept.
    NotYet,
    /// The taskbar is back, but the saved setting could not be removed.
    FileStuck,
}

fn parse(text: &str) -> Option<u32> {
    text.trim().parse().ok().filter(|s| *s <= 3)
}

/// The setting from before Glassbar; `None` when there is no file. A damaged file counts as
/// "always shown". An error when the file is there but cannot be read now.
fn read(file: &Path) -> std::io::Result<Option<u32>> {
    match std::fs::read(file) {
        Ok(b) => Ok(Some(std::str::from_utf8(&b).ok().and_then(parse).unwrap_or(0))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// `read`, where one that cannot be read counts as none.
pub fn saved(file: &Path) -> Option<u32> {
    read(file).ok().flatten()
}

/// Makes sure the setting is on disk; one already there is from before Glassbar and stays.
fn save(file: &Path, state: impl FnOnce() -> u32) -> bool {
    let state = match read(file) {
        // Written again only when damaged: the taskbar's state now may be our own auto-hide.
        Ok(Some(s)) if std::fs::read_to_string(file).ok().and_then(|t| parse(&t)) == Some(s) => return true,
        Ok(Some(s)) => s,
        Ok(None) => state(),
        Err(_) => return false,
    };
    let tmp = file.with_extension("tmp");
    let write = || -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut f = std::fs::File::create(&tmp)?;
        write!(f, "{state}")?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, file)
    };
    write().is_ok() && saved(file) == Some(state)
}

/// Hides the taskbar, only once its setting is saved. False when it was left alone.
pub fn hide(bar: &impl Stock, file: &Path) -> bool {
    if !bar.present() || !save(file, || bar.state()) {
        return false;
    }
    // Each time: Windows removes the entry before it runs it.
    bar.recover_at_sign_in(true);
    bar.hide();
    true
}

/// `hide`, unless the taskbar was given back: looked at before, and again after, as the panic
/// hotkey and the end of the session wait for no hide under way. One that came meanwhile is undone.
pub fn hide_unless_given_back(bar: &impl Stock, file: &Path, given_back: impl Fn() -> bool) -> bool {
    if given_back() {
        return false;
    }
    // Read first: whoever gives it back may have removed the file by the time we look again.
    let before = saved(file).unwrap_or_else(|| bar.state());
    if !hide(bar, file) {
        return false;
    }
    if given_back() {
        bar.show(before);
        return false;
    }
    true
}

/// Whether the taskbar, on screen again, may be hidden again: not when someone gave it back, nor
/// when nothing would give it back after us.
pub fn may_hide_again(given_back: bool, guarded: bool, file: &Path) -> bool {
    !given_back && guarded && saved(file).is_some()
}

/// Gives the taskbar back; the saved setting goes only when that is seen to have worked.
pub fn restore(bar: &impl Stock, file: &Path) -> Restored {
    let before = match read(file) {
        Ok(None) if unhide(bar) => {
            bar.recover_at_sign_in(false);
            return Restored::NotHidden;
        }
        Ok(None) => return Restored::NotYet,
        Ok(Some(s)) => Some(s),
        Err(_) => None,
    };
    if !bar.present() {
        return Restored::NoTaskbar;
    }
    let Some(before) = before else {
        // On screen at least; the setting once the file can be read.
        unhide(bar);
        return Restored::NotYet;
    };
    if !bar.show(before) {
        return Restored::NotYet;
    }
    bar.recover_at_sign_in(false);
    if remove(file) { Restored::Done } else { Restored::FileStuck }
}

/// Shows a hidden taskbar with the setting it has. True when none is hidden.
fn unhide(bar: &impl Stock) -> bool {
    !bar.present() || bar.visible() || bar.show(bar.state())
}

/// Removes the saved setting; true when it is gone.
pub fn remove(file: &Path) -> bool {
    std::fs::remove_file(file).is_ok() || matches!(file.try_exists(), Ok(false))
}

/// Whether a taskbar may still have to be given back: there is a saved setting, readable or not.
pub fn pending(file: &Path) -> bool {
    !matches!(read(file), Ok(None))
}

/// The command line Windows runs at the next sign-in. `None` when it cannot be written down: a
/// path that is not Unicode, or a line over the 260 characters Windows allows.
pub fn recover_command(exe: &Path) -> Option<String> {
    let line = format!("\"{}\" --recover", exe.to_str().filter(|p| !p.is_empty())?);
    (line.encode_utf16().count() < 260).then_some(line)
}

/// How long the guard waits before it tries again. After a minute of the taskbar not staying it
/// slows down (another program may be hiding it), but it never gives up.
pub fn retry_secs(failed: u32) -> u64 {
    if failed < 60 { 1 } else { 30 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::path::PathBuf;

    struct Fake {
        present: Cell<bool>,
        state: Cell<u32>,
        visible: Cell<bool>,
        answers: Cell<bool>,
        /// Entry for the next sign-in.
        entry: Cell<bool>,
    }
    impl Stock for Fake {
        fn present(&self) -> bool {
            self.present.get()
        }
        fn state(&self) -> u32 {
            self.state.get()
        }
        fn visible(&self) -> bool {
            self.visible.get()
        }
        fn hide(&self) {
            assert!(self.entry.get(), "the entry comes first");
            self.state.set(1);
            self.visible.set(false);
        }
        fn show(&self, state: u32) -> bool {
            if self.answers.get() {
                self.state.set(state);
                self.visible.set(true);
            }
            self.answers.get()
        }
        fn recover_at_sign_in(&self, on: bool) {
            self.entry.set(on);
        }
    }
    fn bar(state: u32) -> Fake {
        Fake { present: Cell::new(true), state: Cell::new(state), visible: Cell::new(true), answers: Cell::new(true), entry: Cell::new(false) }
    }
    fn file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glassbar-rescue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("taskbar.txt")
    }

    #[test]
    fn only_the_first_crash_after_a_minute_starts_glassbar_again() {
        for code in [101, 0xC000_0005, 0xC000_0409] {
            assert_eq!(after_exit(Some((code, 60)), false), AfterExit::Restart, "{code:#x}");
            assert_eq!(after_exit(Some((code, 59)), false), AfterExit::Restore, "{code:#x}: crashed at once");
            assert_eq!(after_exit(Some((code, 600)), true), AfterExit::Restore, "{code:#x}: a second time");
        }
        for code in [0, 1, 0xFFFF_FFFF, 0xC000_013A, 0xC000_0142, 0xCFFF_FFFF, 0x4001_0004] {
            assert_eq!(after_exit(Some((code, 600)), false), AfterExit::Restore, "{code:#x}");
        }
        assert_eq!(after_exit(None, false), AfterExit::Restore, "gone before the guard opened it");
    }

    #[test]
    fn the_first_setting_survives_and_restoring_twice_is_harmless() {
        let f = file("twice");
        let b = bar(0);
        assert!(hide(&b, &f));
        assert!(hide(&b, &f), "again: Explorer restarted, or a new Glassbar after a crash");
        assert_eq!(saved(&f), Some(0), "not our own auto-hide");
        assert_eq!(restore(&b, &f), Restored::Done);
        assert_eq!((b.state.get(), b.visible.get()), (0, true));
        b.state.set(1); // the person's own change since
        assert_eq!(restore(&b, &f), Restored::NotHidden);
        assert_eq!(b.state.get(), 1);
    }

    #[test]
    fn the_file_stays_until_the_taskbar_is_back() {
        let f = file("later");
        let b = bar(2);
        assert!(hide(&b, &f));
        b.present.set(false);
        assert_eq!(restore(&b, &f), Restored::NoTaskbar);
        b.present.set(true);
        b.answers.set(false);
        assert_eq!(restore(&b, &f), Restored::NotYet);
        assert_eq!(saved(&f), Some(2));
        b.answers.set(true);
        assert_eq!(restore(&b, &f), Restored::Done);
        assert_eq!((b.state.get(), saved(&f)), (2, None));
    }

    #[test]
    fn never_hidden_when_the_setting_cannot_be_saved() {
        let f = file("unsaved");
        // The data folder's name is taken by a file.
        std::fs::write(f.parent().unwrap(), "").unwrap();
        let b = bar(0);
        assert!(!hide(&b, &f));
        assert!(b.visible.get());
        std::fs::remove_file(f.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_damaged_file_still_gives_the_taskbar_back() {
        let f = file("damaged");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(&f, "").unwrap();
        let b = bar(1);
        b.visible.set(false);
        assert_eq!(restore(&b, &f), Restored::Done);
        assert_eq!((b.state.get(), b.visible.get()), (0, true));
    }

    #[test]
    fn hiding_after_a_damaged_file_does_not_save_our_own_auto_hide() {
        let f = file("damaged-hide");
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        for damaged in [&b""[..], b"7", b"\xFF\xFE"] {
            std::fs::write(&f, damaged).unwrap();
            let b = bar(1);
            b.visible.set(false); // as we left it, before a crash
            assert!(hide(&b, &f));
            assert_eq!(std::fs::read_to_string(&f).unwrap(), "0");
            assert_eq!(restore(&b, &f), Restored::Done);
            assert_eq!(b.state.get(), 0);
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_alone_and_nothing_is_hidden() {
        let f = file("unreadable");
        std::fs::create_dir_all(&f).unwrap(); // a folder: there, but no reading or removing it
        let b = bar(0);
        assert!(!hide(&b, &f));
        assert!(b.visible.get() && f.exists());
        assert!(!may_hide_again(false, true, &f));
        b.visible.set(false);
        assert_eq!(restore(&b, &f), Restored::NotYet);
        assert!(b.visible.get(), "on screen at least");
        assert!(!remove(&f));
    }

    #[test]
    fn hidden_with_the_file_lost_it_is_shown_and_checked() {
        let f = file("lost");
        let b = bar(1);
        b.visible.set(false);
        b.answers.set(false);
        assert_eq!(restore(&b, &f), Restored::NotYet);
        b.answers.set(true);
        assert_eq!(restore(&b, &f), Restored::NotHidden);
        assert!(b.visible.get());
    }

    #[test]
    fn a_hide_never_outlasts_giving_the_taskbar_back() {
        let f = file("given-back");
        let b = bar(2);
        assert!(!hide_unless_given_back(&b, &f, || true));
        assert!(b.visible.get() && !pending(&f) && !b.entry.get(), "given back before: untouched");
        // Given back while hiding: the second look says so.
        let looks = Cell::new(0);
        assert!(!hide_unless_given_back(&b, &f, || looks.replace(looks.get() + 1) > 0));
        assert_eq!((b.visible.get(), b.state.get()), (true, 2), "undone, with the setting from before");
        assert_eq!(saved(&f), Some(2), "kept for whoever finishes giving it back");
        // The same while the other side has already removed the file.
        std::fs::remove_file(&f).unwrap();
        let looks = Cell::new(0);
        assert!(!hide_unless_given_back(&b, &f, || {
            let again = looks.replace(looks.get() + 1) > 0;
            if again {
                remove(&f);
            }
            again
        }));
        assert_eq!((b.visible.get(), b.state.get()), (true, 2));
        assert!(hide_unless_given_back(&b, &f, || false));
        assert!(!b.visible.get());
        assert!(remove(&f));
    }

    #[test]
    fn hidden_again_only_with_a_guard_and_a_saved_setting() {
        let f = file("again");
        assert!(!may_hide_again(false, true, &f), "given back by --restore");
        assert!(hide(&bar(0), &f));
        assert!(may_hide_again(false, true, &f));
        assert!(!may_hide_again(false, false, &f));
        assert!(!may_hide_again(true, true, &f));
        assert!(remove(&f) && remove(&f));
    }

    #[test]
    fn the_sign_in_entry_is_there_while_the_taskbar_is_hidden() {
        let f = file("entry");
        let b = bar(0);
        assert!(!pending(&f));
        b.present.set(false);
        assert!(!hide(&b, &f) && !b.entry.get(), "nothing hidden, no entry");
        b.present.set(true);
        assert!(hide(&b, &f) && b.entry.get() && pending(&f));
        // Signed in after a power cut: Windows took the entry away, and Glassbar came first.
        b.entry.set(false);
        assert!(hide(&b, &f) && b.entry.get(), "written again");
        assert_eq!(saved(&f), Some(0), "the setting from before Glassbar");
        b.answers.set(false);
        assert_eq!(restore(&b, &f), Restored::NotYet);
        assert!(b.entry.get(), "kept until the taskbar is seen to be back");
        b.answers.set(true);
        assert_eq!(restore(&b, &f), Restored::Done);
        assert!(!b.entry.get() && !pending(&f));
        // The other order: given back first, then a new Glassbar hides it.
        assert!(hide(&b, &f) && b.entry.get());
        assert_eq!(saved(&f), Some(0));
        std::fs::remove_file(&f).unwrap();
        assert_eq!(restore(&b, &f), Restored::NotHidden);
        assert!(!b.entry.get(), "no entry left behind when the file is lost");
    }

    #[test]
    fn the_sign_in_command_is_quoted_and_short_enough() {
        let line = recover_command(Path::new("C:\\My Programs\\Glassbar.exe"));
        assert_eq!(line.as_deref(), Some("\"C:\\My Programs\\Glassbar.exe\" --recover"));
        let extra = "\"\" --recover".len();
        assert!(recover_command(Path::new(&"\u{1ea1}".repeat(259 - extra))).is_some(), "characters, not bytes");
        assert!(recover_command(Path::new(&"a".repeat(260 - extra))).is_none());
        assert!(recover_command(Path::new("")).is_none());
    }

    #[test]
    fn the_guard_slows_down_but_never_gives_up() {
        assert_eq!((retry_secs(0), retry_secs(60), retry_secs(u32::MAX)), (1, 30, 30));
    }
}
