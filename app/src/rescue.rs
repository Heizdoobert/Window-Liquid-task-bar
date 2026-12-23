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
    fn hide(&self);
    /// Shows it with this setting; true once it is seen to be so.
    fn show(&self, state: u32) -> bool;
}

#[derive(Debug, PartialEq, Eq)]
pub enum Restored {
    /// No saved setting: never hidden, or given back already.
    NotHidden,
    Done,
    /// Explorer has no taskbar now; the saved setting is kept.
    NoTaskbar,
    /// Asked, but it does not show yet; the saved setting is kept.
    NotYet,
}

fn parse(text: &str) -> Option<u32> {
    text.trim().parse().ok().filter(|s| *s <= 3)
}

/// The setting from before Glassbar. A file that is there but cannot be read counts as
/// "always shown": the taskbar comes back either way.
pub fn saved(file: &Path) -> Option<u32> {
    match std::fs::read_to_string(file) {
        Ok(t) => Some(parse(&t).unwrap_or(0)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => Some(0),
    }
}

/// Makes sure the setting is on disk; one already there is from before Glassbar and stays.
fn save(file: &Path, state: impl FnOnce() -> u32) -> bool {
    let on_disk = || std::fs::read_to_string(file).ok().and_then(|t| parse(&t));
    if on_disk().is_some() {
        return true;
    }
    let state = state();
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
    write().is_ok() && on_disk() == Some(state)
}

/// Hides the taskbar, only once its setting is saved. False when it was left alone.
pub fn hide(bar: &impl Stock, file: &Path) -> bool {
    if !bar.present() || !save(file, || bar.state()) {
        return false;
    }
    bar.hide();
    true
}

/// Gives the taskbar back; the saved setting goes only when that is seen to have worked.
pub fn restore(bar: &impl Stock, file: &Path) -> Restored {
    let Some(before) = saved(file) else { return Restored::NotHidden };
    if !bar.present() {
        return Restored::NoTaskbar;
    }
    if !bar.show(before) {
        return Restored::NotYet;
    }
    let _ = std::fs::remove_file(file);
    Restored::Done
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
    }
    impl Stock for Fake {
        fn present(&self) -> bool {
            self.present.get()
        }
        fn state(&self) -> u32 {
            self.state.get()
        }
        fn hide(&self) {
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
    }
    fn bar(state: u32) -> Fake {
        Fake { present: Cell::new(true), state: Cell::new(state), visible: Cell::new(true), answers: Cell::new(true) }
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
}
