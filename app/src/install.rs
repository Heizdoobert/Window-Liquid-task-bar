//! Installing, starting with Windows and uninstalling (from Sofa). Glassbar is one
//! executable: running `Glassbar-Setup-<version>.exe` copies it to
//! `%LOCALAPPDATA%\Programs\Glassbar\Glassbar.exe`, with the files built into it (the mini
//! player, `LIQUID_BUNDLE` in `build.rs`), and adds a Start menu shortcut and an entry in Installed
//! apps. `Glassbar.exe --uninstall` undoes it all except the settings and the mini player's
//! sign-in, and gives Windows' taskbar back.

use crate::setup;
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
const MINI: &str = "liquid-mini.exe";

include!(concat!(env!("OUT_DIR"), "/bundle.rs"));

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

/// Stops the mini player installed in `dir`, which holds its files while it runs: asks it to
/// quit, then ends it. False when its file is still held.
fn stop_mini(dir: &Path) -> bool {
    let mini = dir.join(MINI);
    let free = |tries: u32| {
        (0..tries).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            !held(&mini)
        })
    };
    if !held(&mini) {
        return true;
    }
    // Not waited for: a copy that does not answer must not stop setup.
    let _ = Command::new(&mini).arg("--quit").creation_flags(NO_WINDOW).spawn();
    if free(15) {
        return true;
    }
    let _ = system("taskkill.exe").args(["/F", "/IM", MINI]).status();
    free(15)
}

/// What `install` did.
pub struct Installed {
    pub target: PathBuf,
    /// No Glassbar was installed here before. "Start with Windows" is then off.
    pub fresh: bool,
    /// Installed, but something the person has to know about did not work.
    pub warning: Option<String>,
}

/// Writes the Installed apps entry, without which there is no uninstall button. `size` in KiB.
fn add_uninstall_entry(version: &str, target: &Path, size: u32) -> bool {
    let Some(key) = open_key(UNINSTALL, true) else { return false };
    let ok = set_string(key, "DisplayName", "Glassbar")
        && set_string(key, "UninstallString", &format!("\"{}\" --uninstall", target.display()));
    set_string(key, "DisplayVersion", version);
    set_string(key, "Publisher", "Heizdoobert");
    set_string(key, "DisplayIcon", &target.display().to_string());
    set_string(key, "InstallLocation", &install_dir().display().to_string());
    set_string(key, "URLInfoAbout", "https://github.com/Heizdoobert/Window-Liquid-task-bar");
    set_dword(key, "EstimatedSize", size);
    set_dword(key, "NoModify", 1);
    set_dword(key, "NoRepair", 1);
    close(key);
    ok
}

/// Installs this executable and what is built into it. `autostart` is what `autostart()` says
/// now: an update keeps it. Everything is written beside the old files first, so a failure there
/// leaves the running Glassbar as it was.
pub fn install(version: &str, autostart: bool) -> std::result::Result<Installed, Failure> {
    let dir = install_dir();
    let target = installed_exe();
    // Asked before the files are put there.
    let fresh = !target.exists();
    let program = std::fs::read(this_exe()).map_err(|e| Failure::Error(format!("Couldn't copy Glassbar: {e}. Nothing was changed.")))?;
    // The program last: until it is replaced, the old one still works.
    let mut files = BUNDLE.to_vec();
    files.push(("Glassbar.exe", program.as_slice()));
    let names: Vec<&str> = files.iter().map(|f| f.0).collect();
    // The old uninstaller may still be removing its folder: try a few times.
    let mut staged = setup::stage(&dir, &files);
    for _ in 0..9 {
        if staged.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(700));
        staged = setup::stage(&dir, &files);
    }
    staged.map_err(|e| Failure::Error(format!("Couldn't copy Glassbar: {e}. Nothing was changed.")))?;
    // Before the dock is stopped: a mini player that stays open holds files that are to be replaced.
    if !stop_mini(&dir) {
        setup::discard(&dir, &names);
        return Err(Failure::Error("The mini player is still open, and this setup can't stop it. Close the mini player, then run setup again. Nothing was changed.".into()));
    }
    // A running Glassbar holds its file: stop it. One started as administrator cannot be
    // stopped from here; the person quits it and tries again.
    if !stop_others(|| !held(&target)) {
        setup::discard(&dir, &names);
        return Err(Failure::StillOpen);
    }
    setup::commit(&dir, &names, 10, std::time::Duration::from_millis(700))
        .map_err(|(name, e)| Failure::Error(format!("Couldn't replace {name}: {e}. Windows' taskbar is on screen. Run setup again.")))?;
    if let Err(e) = shortcut(&target, &start_menu_link()) {
        crate::log(&format!("setup: no Start menu shortcut: {e}"));
    }
    let size = files.iter().map(|f| f.1.len()).sum::<usize>() / 1024;
    let warning = (!add_uninstall_entry(version, &target, size as u32)).then(|| {
        format!("Glassbar is installed, but it could not be added to Installed apps. To remove it, run \"{}\" --uninstall.", target.display())
    });
    // A first install starts with Windows only after a yes (`setup::next`).
    set_autostart(setup::autostart(fresh, autostart, false));
    Ok(Installed { target, fresh, warning })
}

/// A shell of its own, without a window, that removes a folder, trying every two seconds. It goes on
/// after this program has ended.
fn remove_later(dir: &Path, tries: u32) {
    // cmd.exe does not understand the `\"` quoting Rust gives arguments, so the line goes in as
    // written. /D: no AutoRun commands. `timeout` needs a console; ping waits without one.
    let (ping, dir) = (system_dir().join("ping.exe"), dir.display());
    let _ = system("cmd.exe")
        .raw_arg(format!("/D /S /C \"for /L %i in (1,1,{tries}) do @(\"{}\" -n 3 127.0.0.1 >nul & rmdir /s /q \"{dir}\" 2>nul & if not exist \"{dir}\" exit)\"", ping.display()))
        // Not DETACHED_PROCESS too: Windows then ignores NO_WINDOW, and ping opens a console.
        .creation_flags(NO_WINDOW)
        .spawn();
}

/// Gives Windows' taskbar back, then removes Glassbar: shortcut, start with Windows, Installed apps entry, the program
/// folder and the icon cache. Settings in `%APPDATA%\glassbar` and the mini player's sign-in
/// (`%LOCALAPPDATA%\liquid-taskbar\mini`) stay, so a reinstall picks up where it left off.
pub fn uninstall() -> std::result::Result<(), Failure> {
    // Its files are in the folder removed below. One that stays open keeps only its own.
    stop_mini(&install_dir());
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
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute()) {
        let data = local.join("glassbar");
        let _ = std::fs::remove_dir_all(data.join("cache"));
        // Only when nothing else is in it.
        let _ = std::fs::remove_dir(data);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::OpenOptionsExt;

    #[test]
    fn bundled_names_are_plain_file_names() {
        assert!(BUNDLE.iter().all(|(name, _)| setup::plain_name(name) && !name.eq_ignore_ascii_case("Glassbar.exe")));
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
