//! What setup decides and how it puts its files in place, without Windows' API, so it is tested
//! on any system. The registry, processes and boxes are `install`'s and `host`'s.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A file of the program folder itself: no path, no drive, not a staging name.
pub fn plain_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', ':']) && !name.ends_with(".new")
}

fn new_name(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.new"))
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    // Not `fs::copy`: that takes the "from the internet" mark of the download along.
    let mut file = std::fs::File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Writes every file as `<name>.new` in `dir`: all of them, or none is left. The files there now
/// are not touched.
pub fn stage(dir: &Path, files: &[(&str, &[u8])]) -> io::Result<()> {
    let written = std::fs::create_dir_all(dir).and_then(|_| {
        files.iter().try_for_each(|(name, bytes)| {
            if !plain_name(name) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("not a file name: {name}")));
            }
            write_new(&new_name(dir, name), bytes)
        })
    });
    if written.is_err() {
        discard(dir, &files.iter().map(|f| f.0).collect::<Vec<_>>());
    }
    written
}

/// Renames each staged file over the old one, in the order given (the program itself goes last),
/// trying each up to `tries` times. A failure names the file and removes what is still staged.
pub fn commit(dir: &Path, names: &[&str], tries: u32, wait: Duration) -> Result<(), (String, io::Error)> {
    for (i, name) in names.iter().enumerate() {
        let rename = || std::fs::rename(new_name(dir, name), dir.join(name));
        let mut done = rename();
        for _ in 1..tries {
            if done.is_ok() {
                break;
            }
            std::thread::sleep(wait);
            done = rename();
        }
        if let Err(e) = done {
            discard(dir, &names[i..]);
            return Err((name.to_string(), e));
        }
    }
    Ok(())
}

/// Removes what `stage` wrote.
pub fn discard(dir: &Path, names: &[&str]) {
    for name in names.iter().filter(|n| plain_name(n)) {
        // A folder of that name is not ours: `remove_file` leaves it.
        let _ = std::fs::remove_file(new_name(dir, name));
    }
}

/// "Start with Windows" after an install: a first install has what was answered to "Start it
/// now?" (false before the question), an update keeps the person's choice.
pub fn autostart(fresh: bool, was_on: bool, start_now: bool) -> bool {
    if fresh { start_now } else { was_on }
}

/// What setup does once the files are in place.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// `--quiet`: no box, no dock.
    Nothing,
    /// A first install: "Start it now?"
    Ask,
    /// An update: start the new dock.
    Start,
}

pub fn next(fresh: bool, quiet: bool) -> Next {
    match (quiet, fresh) {
        (true, _) => Next::Nothing,
        (false, true) => Next::Ask,
        (false, false) => Next::Start,
    }
}

/// What uninstall says at the end. `dir`, the program folder, should be gone by now; when it is
/// not, the message says where it is and what is left in it.
pub fn removed(dir: &Path) -> String {
    const KEPT: &str = "Windows' taskbar is back. Your settings and the mini player's sign-in were kept.";
    if !dir.is_dir() {
        return format!("Glassbar was removed. {KEPT}");
    }
    let mut left: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    let what = if left.is_empty() { "nothing".into() } else { left.join(", ") };
    format!("Glassbar was removed, but its program folder is still there:\n{}\nLeft in it: {what}. Delete the folder after closing the programs that use it, or after signing out.\n\n{KEPT}", dir.display())
}

/// How the started dock was when the watch ended.
#[derive(Debug, PartialEq)]
pub enum Watched {
    /// Still running: it has proved itself.
    Running,
    /// Ended without an error: the person quit it, or used the rescue key.
    Quit,
    /// Ended with an error.
    Failed,
}

/// Watches the started dock for `tries` times `wait`. `ended` says whether it has ended, and if so
/// whether without an error.
pub fn watch(tries: u32, wait: Duration, mut ended: impl FnMut() -> Option<bool>) -> Watched {
    let how = |ok| if ok { Watched::Quit } else { Watched::Failed };
    for _ in 0..tries {
        if let Some(ok) = ended() {
            return how(ok);
        }
        std::thread::sleep(wait);
    }
    ended().map_or(Watched::Running, how)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glassbar-setup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn listing(dir: &Path) -> Vec<String> {
        let mut all: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    const NOW: Duration = Duration::ZERO;

    #[test]
    fn only_plain_file_names() {
        assert!(plain_name("WebView2Loader.dll"));
        for bad in ["", ".", "..", "a/b", r"a\b", "c:x", "x.new"] {
            assert!(!plain_name(bad), "{bad}");
        }
    }

    #[test]
    fn staged_files_leave_the_old_ones_alone_then_replace_them() {
        let dir = scratch("replace").join("Programs");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.exe"), b"old").unwrap();
        stage(&dir, &[("a.dll", b"one"), ("b.exe", b"two")]).unwrap();
        assert_eq!(std::fs::read(dir.join("b.exe")).unwrap(), b"old");
        assert_eq!(listing(&dir), ["a.dll.new", "b.exe", "b.exe.new"]);
        commit(&dir, &["a.dll", "b.exe"], 1, NOW).unwrap();
        assert_eq!(listing(&dir), ["a.dll", "b.exe"]);
        assert_eq!(std::fs::read(dir.join("b.exe")).unwrap(), b"two");
    }

    #[test]
    fn staging_is_all_or_nothing() {
        let dir = scratch("nothing");
        // A folder where the second file is to be written.
        std::fs::create_dir(dir.join("b.exe.new")).unwrap();
        std::fs::write(dir.join("b.exe"), b"old").unwrap();
        assert!(stage(&dir, &[("a.dll", b"one"), ("b.exe", b"two")]).is_err());
        assert_eq!(listing(&dir), ["b.exe", "b.exe.new"]);
        assert!(stage(&dir, &[("a.dll", b"one"), ("../out", b"x")]).is_err());
        assert_eq!(listing(&dir), ["b.exe", "b.exe.new"]);
    }

    #[test]
    fn a_failed_replace_names_the_file_keeps_the_last_and_leaves_no_new_files() {
        let dir = scratch("commit");
        std::fs::write(dir.join("c.exe"), b"old").unwrap();
        stage(&dir, &[("a.dll", b"1"), ("b.txt", b"2"), ("c.exe", b"3")]).unwrap();
        // A folder that is not empty cannot be replaced by a file.
        std::fs::create_dir_all(dir.join("b.txt").join("in")).unwrap();
        let (name, _) = commit(&dir, &["a.dll", "b.txt", "c.exe"], 2, NOW).unwrap_err();
        assert_eq!(name, "b.txt");
        assert_eq!(listing(&dir), ["a.dll", "b.txt", "c.exe"]);
        assert_eq!(std::fs::read(dir.join("c.exe")).unwrap(), b"old");
    }

    #[test]
    fn autostart_is_the_answer_on_a_first_install_and_the_old_choice_on_an_update() {
        // (fresh, was_on, start_now) -> on
        for (fresh, was_on, start_now, on) in [
            (true, false, false, false),
            (true, true, false, false),
            (true, false, true, true),
            (false, false, false, false),
            (false, false, true, false),
            (false, true, false, true),
        ] {
            assert_eq!(autostart(fresh, was_on, start_now), on, "{fresh} {was_on} {start_now}");
        }
    }

    #[test]
    fn only_a_first_install_asks_and_quiet_does_nothing() {
        assert_eq!(next(true, false), Next::Ask);
        assert_eq!(next(false, false), Next::Start);
        assert_eq!(next(true, true), Next::Nothing);
        assert_eq!(next(false, true), Next::Nothing);
    }

    #[test]
    fn a_dock_still_running_after_the_watch() {
        assert_eq!(watch(3, NOW, || None), Watched::Running);
    }

    #[test]
    fn a_dock_that_quit_during_the_watch() {
        assert_eq!(watch(3, NOW, || Some(true)), Watched::Quit);
        // At the very end of the watch, too.
        let mut polls = 0;
        let ends_last = || {
            polls += 1;
            (polls == 4).then_some(true)
        };
        assert_eq!(watch(3, NOW, ends_last), Watched::Quit);
    }

    #[test]
    fn a_dock_that_ended_with_an_error() {
        let mut polls = 0;
        let ends_late = || {
            polls += 1;
            (polls == 3).then_some(false)
        };
        assert_eq!(watch(3, NOW, ends_late), Watched::Failed);
    }

    #[test]
    fn the_uninstall_message_names_what_is_left() {
        let dir = scratch("removed");
        let gone = removed(&dir.join("not-there"));
        assert!(gone.starts_with("Glassbar was removed. "), "{gone}");
        std::fs::write(dir.join("b.dll"), b"1").unwrap();
        std::fs::write(dir.join("a.exe"), b"1").unwrap();
        let left = removed(&dir);
        assert!(left.contains(&dir.display().to_string()) && left.contains("a.exe, b.dll"), "{left}");
    }
}
