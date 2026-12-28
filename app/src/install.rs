//! Installing, starting with Windows and uninstalling (from Sofa). Glassbar is one
//! executable: running `Glassbar-Setup-<version>.exe` copies it to
//! `%LOCALAPPDATA%\Programs\Glassbar\Glassbar.exe`, adds a Start menu shortcut and an entry in
//! Installed apps, and starts it. `Glassbar.exe --uninstall` undoes it all except the settings,
//! and gives Windows' taskbar back.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::*;

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_ONCE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\RunOnce";
const APPROVED: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";
const UNINSTALL: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Glassbar";
const NO_WINDOW: u32 = 0x0800_0000;

pub fn install_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default().join("Programs").join("Glassbar")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join("Glassbar.exe")
}

fn this_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

/// Why installing or uninstalling stopped.
pub enum Failure {
    /// A Glassbar that could not be stopped is still open: most likely one started as
    /// administrator, which Windows does not let a program that is not stop. Nothing changed.
    StillOpen,
    Error(String),
}

/// Whether a running program holds `file`: a program's own file cannot be opened for writing
/// while it runs. False when there is no such file.
fn held(file: &Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(file).is_err_and(|e| e.raw_os_error() == Some(32))
}

/// Stops every other running Glassbar, then waits up to three seconds for `gone` to say so. False
/// when one is still there: it was started as administrator, and this program was not. A
/// running Glassbar is asked to quit first, so it gives the taskbar back itself; what is left
/// (its guard process, one that does not answer) is ended.
fn stop_others(gone: impl Fn() -> bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, WM_CLOSE};
    // SAFETY: a lookup and a message to Glassbar's own main window.
    unsafe {
        if let Ok(h) = FindWindowW(crate::MAIN_CLASS, None)
            && !h.is_invalid()
        {
            let _ = PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default());
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if FindWindowW(crate::MAIN_CLASS, None).is_err() {
                    break;
                }
            }
        }
    }
    let _ = system("taskkill.exe").args(["/F", "/IM", "Glassbar.exe", "/FI", &format!("PID ne {}", std::process::id())]).status();
    let mut stopped = gone();
    for _ in 0..15 {
        if stopped {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        stopped = gone();
    }
    // One that did not answer left the taskbar hidden, and its guard may be gone with it. Not
    // while a Glassbar is still open: it has the taskbar.
    // SAFETY: a plain lookup.
    if unsafe { FindWindowW(crate::MAIN_CLASS, None) }.is_err() {
        crate::taskbar::restore(&crate::store::data_dir());
    }
    stopped
}

/// Started as the setup file (its name contains "setup"), not as the installed app.
pub fn is_setup() -> bool {
    this_exe().file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup"))
}

fn set_string(key: HKEY, name: &str, value: &str) -> bool {
    let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the byte slice covers the whole NUL-terminated string.
    unsafe {
        let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
        RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(bytes)).is_ok()
    }
}

fn set_dword(key: HKEY, name: &str, value: u32) {
    // SAFETY: four bytes for a DWORD.
    unsafe {
        let _ = RegSetValueExW(key, &HSTRING::from(name), None, REG_DWORD, Some(&value.to_le_bytes()));
    }
}

fn open_key(path: &str, write: bool) -> Option<HKEY> {
    let mut key = HKEY::default();
    // SAFETY: creates or opens a key under the current user; the caller closes it.
    let r = unsafe {
        if write {
            RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE | KEY_READ, None, &mut key, None)
        } else {
            RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, KEY_READ, &mut key)
        }
    };
    r.is_ok().then_some(key)
}

fn close(key: HKEY) {
    // SAFETY: closing a key we opened.
    unsafe {
        let _ = RegCloseKey(key);
    }
}

/// Start Glassbar with Windows, or not: the Run key under the current user, nothing else. Task
/// Manager and Settings list it, and what the person switched off there stays off. Also removes
/// the sign-in task Glassbar 1.0 used. Runs a program: not for the UI thread.
pub fn set_autostart(on: bool) {
    set_run_key(on);
    let task = format!("Glassbar ({})", std::env::var("USERNAME").unwrap_or_default());
    let _ = system("schtasks.exe").args(["/Delete", "/F", "/TN", &task]).status();
}

/// A program of Windows' own, by its full path, without a console window.
fn system(name: &str) -> Command {
    let mut c = Command::new(system_dir().join(name));
    c.creation_flags(NO_WINDOW).current_dir(system_dir());
    c
}

fn system_dir() -> PathBuf {
    let mut buf = [0u16; 260];
    // SAFETY: writes into a local buffer of the given size.
    let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut buf)) } as usize;
    match buf.get(..n) {
        Some(p) if n > 0 => PathBuf::from(String::from_utf16_lossy(p)),
        _ => PathBuf::from(r"C:\Windows\System32"),
    }
}

/// Whether Glassbar was switched off in Task Manager's or Settings' list of start-up apps.
pub fn switched_off() -> bool {
    let Some(key) = open_key(APPROVED, false) else { return false };
    let mut v = [0u8; 12];
    let mut size = v.len() as u32;
    // SAFETY: reads into a local buffer of the given size.
    let ok = unsafe { RegQueryValueExW(key, w!("Glassbar"), None, None, Some(v.as_mut_ptr()), Some(&mut size)) }.is_ok();
    close(key);
    // The first byte is odd when it is off.
    ok && v[0] & 1 == 1
}

fn set_run_key(on: bool) {
    // A development build never registers itself; it may still remove the entry.
    // ponytail: known by debug assertions only, a release build run from `target` is not told apart.
    if on && cfg!(debug_assertions) {
        return;
    }
    let Some(key) = open_key(RUN, true) else { return };
    if on {
        let exe = if installed_exe().exists() { installed_exe() } else { this_exe() };
        set_string(key, "Glassbar", &format!("\"{}\" --signin", exe.display()));
    } else {
        // SAFETY: deleting our own value.
        unsafe {
            let _ = RegDeleteValueW(key, w!("Glassbar"));
        }
    }
    close(key);
}

/// Has Windows run this program with `--recover` once at the next sign-in, or no longer
/// (`taskbar::recover`).
pub fn recover_at_sign_in(on: bool) -> std::result::Result<(), String> {
    if crate::host::qa() {
        return Ok(());
    }
    let line = if on { Some(crate::rescue::recover_command(&this_exe()).ok_or("this program's path is too long")?) } else { None };
    let key = open_key(RUN_ONCE, true).ok_or("the RunOnce key does not open")?;
    // SAFETY: our own value, in a key open until `close`.
    let ok = unsafe {
        match &line {
            // On disk before the taskbar is hidden: this is for power loss.
            Some(line) => set_string(key, "Glassbar", line) && RegFlushKey(key).is_ok(),
            None => {
                let r = RegDeleteValueW(key, w!("Glassbar"));
                r.is_ok() || r == ERROR_FILE_NOT_FOUND
            }
        }
    };
    close(key);
    if ok { Ok(()) } else { Err("the RunOnce key cannot be changed".into()) }
}

/// Whether Windows starts Glassbar at sign-in: this is the setting itself, there is no copy.
pub fn autostart() -> bool {
    let Some(key) = open_key(RUN, false) else { return false };
    let mut size = 0u32;
    // SAFETY: a size query.
    let ok = unsafe { RegQueryValueExW(key, w!("Glassbar"), None, None, None, Some(&mut size)) }.is_ok();
    close(key);
    ok && !switched_off()
}

fn shortcut(target: &Path, link: &Path) -> Result<()> {
    // SAFETY: COM shell link creation; objects released on drop.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        sl.SetPath(&HSTRING::from(target.as_os_str()))?;
        sl.SetDescription(w!("Glassbar: a fast glass dock for Windows"))?;
        sl.SetIconLocation(&HSTRING::from(target.as_os_str()), 0)?;
        if let Some(dir) = target.parent() {
            sl.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
        }
        let file: IPersistFile = sl.cast()?;
        file.Save(&HSTRING::from(link.as_os_str()), true)
    }
}

fn start_menu_link() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join(r"Microsoft\Windows\Start Menu\Programs\Glassbar.lnk")
}

/// Whether an install leaves "Start with Windows" on: a first install does, unless it was switched
/// off in Task Manager; an update keeps what the person had.
fn starts_with_windows(fresh: bool, was_on: bool, switched_off: bool) -> bool {
    was_on || (fresh && !switched_off)
}

/// Installs this executable and returns the installed copy's path. `autostart` is what
/// `autostart()` says now: an update keeps it, a first install does not need it.
pub fn install(version: &str, autostart: bool) -> std::result::Result<PathBuf, Failure> {
    let dir = install_dir();
    let target = installed_exe();
    // Asked before the copy below makes the file.
    let autostart = starts_with_windows(!target.exists(), autostart, switched_off());
    // A running Glassbar holds its file: stop it first. One started as administrator cannot be
    // stopped from here; the person quits it and tries again.
    if !stop_others(|| !held(&target)) {
        return Err(Failure::StillOpen);
    }
    // The old uninstaller may still be removing its folder: try a few times.
    let mut copied = Err(String::new());
    for _ in 0..10 {
        copied = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(this_exe(), &target)).map(|_| ()).map_err(|e| format!("Couldn't copy Glassbar: {e}"));
        if copied.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
    }
    copied.map_err(Failure::Error)?;
    let _ = shortcut(&target, &start_menu_link());
    if let Some(key) = open_key(UNINSTALL, true) {
        set_string(key, "DisplayName", "Glassbar");
        set_string(key, "DisplayVersion", version);
        set_string(key, "Publisher", "AGregDev");
        set_string(key, "DisplayIcon", &target.display().to_string());
        set_string(key, "InstallLocation", &dir.display().to_string());
        set_string(key, "UninstallString", &format!("\"{}\" --uninstall", target.display()));
        set_string(key, "URLInfoAbout", "https://github.com/AGregDev/glassbar");
        let size = std::fs::metadata(&target).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
        set_dword(key, "EstimatedSize", size);
        set_dword(key, "NoModify", 1);
        set_dword(key, "NoRepair", 1);
        close(key);
    }
    set_autostart(autostart);
    Ok(target)
}

/// A detached shell that removes a folder, trying every two seconds.
fn remove_later(dir: &Path, tries: u32) {
    // cmd.exe does not understand the `\"` quoting Rust gives arguments, so the line goes in as
    // written. /D: no AutoRun commands. `timeout` needs a console; ping waits without one.
    let (ping, dir) = (system_dir().join("ping.exe"), dir.display());
    let _ = system("cmd.exe")
        .raw_arg(format!("/D /S /C \"for /L %i in (1,1,{tries}) do @(\"{}\" -n 3 127.0.0.1 >nul & rmdir /s /q \"{dir}\" 2>nul & if not exist \"{dir}\" exit)\"", ping.display()))
        .creation_flags(NO_WINDOW | 0x0000_0008)
        .spawn();
}

/// Gives Windows' taskbar back, then removes Glassbar: shortcut, start with Windows, Installed apps entry and the program
/// folder. Settings in `%APPDATA%\glassbar` stay, so a reinstall picks up where it left off.
pub fn uninstall() -> std::result::Result<(), Failure> {
    // A running Glassbar holds its file: stop it (not this process). Nothing is removed while one
    // started as administrator stays open.
    if !stop_others(|| !crate::platform::running_except("Glassbar.exe", std::process::id())) {
        return Err(Failure::StillOpen);
    }
    if !crate::taskbar::restore_within(&crate::store::data_dir(), std::time::Duration::from_secs(10)) {
        return Err(Failure::Error("Windows' taskbar did not come back, so nothing was removed. Close any other program that hides it, or restart Windows Explorer from Task Manager, then try again.".into()));
    }
    set_autostart(false);
    let _ = recover_at_sign_in(false);
    if let Some(key) = open_key(APPROVED, true) {
        // SAFETY: deleting our own value.
        unsafe {
            let _ = RegDeleteValueW(key, w!("Glassbar"));
        }
        close(key);
    }
    let _ = std::fs::remove_file(start_menu_link());
    // SAFETY: deleting our own key.
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(UNINSTALL));
    }
    // The running file cannot delete itself, but it can be moved. The program folder then goes at
    // once, and a detached shell removes the moved file when this program has ended (it may show
    // a message first). A folder of its own, so a Glassbar installed meanwhile is not touched.
    let dir = install_dir();
    if dir.is_absolute() {
        let old = dir.with_file_name(format!("Glassbar-removed-{}", std::process::id()));
        let moved = std::fs::create_dir_all(&old).and_then(|_| std::fs::rename(installed_exe(), old.join("Glassbar.exe")));
        let _ = std::fs::remove_dir_all(&dir);
        if let Err(e) = moved {
            crate::log(&format!("uninstall: the program file could not be moved: {e}"));
            // Without it, a few tries at the folder itself.
            let _ = std::fs::remove_dir(&old);
            remove_later(&dir, 3);
        } else {
            remove_later(&old, 300);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn starts_with_windows_rule() {
        // (fresh, was_on, switched_off) -> on
        for (fresh, was_on, off, on) in [
            (true, false, false, true),
            (true, false, true, false),
            (true, true, false, true),
            (true, true, true, true),
            (false, false, false, false),
            (false, false, true, false),
            (false, true, false, true),
            (false, true, true, true),
        ] {
            assert_eq!(starts_with_windows(fresh, was_on, off), on, "{fresh} {was_on} {off}");
        }
    }

    #[test]
    fn a_running_program_holds_its_file() {
        assert!(held(&this_exe()), "this test's own executable");
        let file = std::env::temp_dir().join(format!("glassbar-held-{}.bin", std::process::id()));
        std::fs::write(&file, b"glassbar").unwrap();
        assert!(!held(&file), "a file nothing has open");
        // As Windows keeps a running program's file: readable, not writable.
        let open = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        assert!(held(&file));
        drop(open);
        assert!(!held(&file));
        std::fs::remove_file(&file).unwrap();
        assert!(!held(&file), "no file at all (a first install)");
    }
}
