//! Windows' own taskbar: hidden while Glassbar runs, and always given back.
//!
//! Hiding: the taskbar is set to auto-hide (so it no longer keeps screen space for itself) and
//! its windows are hidden, but only once its earlier auto-hide setting is in `taskbar.txt` in
//! Glassbar's data folder and a guard process runs. Giving it back (`restore`) shows the
//! windows, puts that setting back and then removes the file: on quitting, from `--restore` and
//! Uninstall, from the panic hotkey (`panic_restore`), and from the `--guard` process, which
//! outlives a Glassbar that crashed or was ended from Task Manager. While the file is missing
//! nothing here hides the taskbar again: someone gave it back.
//! At sign-out too, even when Glassbar starts with Windows: another program can still stop the
//! sign-out, and the session then goes on without Glassbar.
//!
//! While it is hidden a RunOnce entry has Windows run `--recover` at the next sign-in, for when all
//! of that was cut short (power loss). Nothing else relies on that entry.
//!
//! Once this process has given it back by the hotkey, at sign-out or after a failed start
//! (`GIVEN_BACK`), it hides nothing more; a hide already under way undoes itself.
//!
//! The rules are in `rescue.rs`, with tests. A named mutex keeps one process from hiding while
//! another gives back.

use crate::rescue::{self, AfterExit, Restored, Stock};
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const STATE_FILE: &str = "taskbar.txt";
/// Set for a Glassbar its guard started again after a crash, and so for that one's guard.
const RESTARTED: &str = "GLASSBAR_RESTARTED";

/// The panic hotkey was pressed, the session is ending or the start failed: this process hides
/// nothing any more.
static GIVEN_BACK: AtomicBool = AtomicBool::new(false);
/// The state file, once `hide` was called.
static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Explorer's taskbar windows: the main one, and one per other screen. Not another program's
/// window of that class (Glassbar's own tray host, seen from the guard).
pub fn windows() -> Vec<HWND> {
    let me = std::process::id();
    let mut out = Vec::new();
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut after: Option<HWND> = None;
        // SAFETY: walks top-level windows of a class; plain reads.
        unsafe {
            while let Ok(h) = FindWindowExW(None, after, class, None) {
                if h.is_invalid() {
                    break;
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                if pid != me {
                    let name = crate::platform::file_name_of(pid);
                    if name.is_empty() || name.eq_ignore_ascii_case("explorer.exe") {
                        out.push(h);
                    }
                }
                after = Some(h);
            }
        }
    }
    out
}

fn state(tray: HWND) -> u32 {
    let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: tray, ..Default::default() };
    // SAFETY: a struct of the size it is given.
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 }
}

fn set_state(tray: HWND, s: u32) {
    let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: tray, lParam: LPARAM(s as isize), ..Default::default() };
    // SAFETY: a struct of the size it is given.
    unsafe {
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
}

fn visible(h: HWND) -> bool {
    // SAFETY: a plain read.
    unsafe { IsWindowVisible(h) }.as_bool()
}

/// Shows or hides those windows that are not so already, without waiting for Explorer (a hung
/// one would hold us up; requests are carried out in the order they were made).
fn show_windows(on: bool) {
    for h in windows() {
        if on || visible(h) {
            // SAFETY: shows or hides Explorer's window; it can be undone the same way.
            unsafe {
                let _ = ShowWindowAsync(h, if on { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }
}

struct Explorer;

impl Stock for Explorer {
    fn present(&self) -> bool {
        !windows().is_empty()
    }
    fn state(&self) -> u32 {
        windows().first().map_or(0, |&h| state(h))
    }
    fn visible(&self) -> bool {
        windows().first().is_some_and(|&h| visible(h))
    }
    fn hide(&self) {
        if let Some(&main) = windows().first() {
            set_state(main, ABS_AUTOHIDE);
        }
        show_windows(false);
    }
    fn show(&self, before: u32) -> bool {
        // The windows first: that cannot block, the setting can.
        show_windows(true);
        let Some(&main) = windows().first() else { return false };
        set_state(main, before);
        let from = Instant::now();
        loop {
            if visible(main) && state(main) & ABS_AUTOHIDE == before & ABS_AUTOHIDE {
                return true;
            }
            if from.elapsed() > Duration::from_secs(1) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn recover_at_sign_in(&self, on: bool) {
        if let Err(e) = crate::install::recover_at_sign_in(on) {
            crate::log(&format!("the entry for the next sign-in: {e}"));
        }
    }
}

/// One process at a time hides or gives back.
struct Turn(HANDLE);

impl Turn {
    /// Waits at most two seconds; `None` when another process keeps it.
    fn take() -> Option<Turn> {
        // SAFETY: a named mutex, released and closed in `drop`, or closed here.
        unsafe {
            let h = CreateMutexW(None, false, w!("Local\\GlassbarTaskbar")).ok()?;
            let got = WaitForSingleObject(h, 2000);
            if got == WAIT_OBJECT_0 || got == WAIT_ABANDONED {
                return Some(Turn(h));
            }
            let _ = CloseHandle(h);
            None
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        // SAFETY: the mutex `take` got, on the same thread (a HANDLE is not Send).
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// Waits until Explorer's taskbar exists, at most `limit`: at sign-in Glassbar can start before
/// it. False when it never came, or the taskbar was given back meanwhile.
pub fn wait(limit: Duration) -> bool {
    let from = Instant::now();
    while windows().is_empty() {
        if GIVEN_BACK.load(Ordering::SeqCst) || from.elapsed() > limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    true
}

/// Hides the taskbar, keeping its auto-hide setting in `data\taskbar.txt` (only the first time:
/// a file already there holds the setting from before Glassbar). False when it stays as it is:
/// no taskbar yet, no guard, or the setting could not be saved.
pub fn hide(data: &Path) -> bool {
    let file = FILE.get_or_init(|| data.join(STATE_FILE));
    if !start_guard() {
        crate::log("no guard: Windows' taskbar stays");
        // It may still be hidden from before a crash.
        try_restore(data, Duration::ZERO);
        return false;
    }
    let turn = Turn::take();
    let done = turn.is_some() && rescue::hide_unless_given_back(&Explorer, file, || GIVEN_BACK.load(Ordering::SeqCst));
    if !done {
        // The same.
        show_windows(true);
    }
    crate::log(if done { "Windows' taskbar hidden" } else { "Windows' taskbar not hidden" });
    done
}

/// Hides the taskbar's windows again (Explorer shows them on some changes), unless the taskbar
/// was given back meanwhile or no guard can be had.
pub fn hide_again() {
    let Some(file) = FILE.get() else { return };
    if !windows().into_iter().any(visible) {
        return;
    }
    let guarded = start_guard();
    let Some(_turn) = Turn::take() else { return };
    if rescue::may_hide_again(GIVEN_BACK.load(Ordering::SeqCst), guarded, file) {
        show_windows(false);
        // The panic hotkey came in between.
        if GIVEN_BACK.load(Ordering::SeqCst) {
            show_windows(true);
        }
    }
}

/// The second try, for a first `hide` that failed (at sign-in Explorer may have no taskbar yet):
/// on its own thread, so that it hides as soon as there is one while the start goes on. `join`
/// it before the tray window is made. Dropped without that (the start failed), it stops the
/// thread and waits for it, so that nothing hides after the caller's `restore`.
pub struct EarlyHide {
    thread: Option<std::thread::JoinHandle<()>>,
    data: PathBuf,
}

fn hide_when_there(data: &Path) {
    crate::log(&format!("waited for Explorer's taskbar: {}", wait(Duration::from_secs(30))));
    hide(data);
}

impl EarlyHide {
    pub fn start(data: &Path) -> EarlyHide {
        let own = data.to_path_buf();
        let thread = std::thread::Builder::new().name("hide".into()).spawn(move || hide_when_there(&own)).ok();
        EarlyHide { thread, data: data.to_path_buf() }
    }

    pub fn join(mut self) {
        match self.thread.take() {
            Some(t) => join_answering(t),
            // No thread could be had: here and now.
            None => hide_when_there(&self.data),
        }
    }
}

impl Drop for EarlyHide {
    fn drop(&mut self) {
        if let Some(t) = self.thread.take() {
            GIVEN_BACK.store(true, Ordering::SeqCst);
            join_answering(t);
        }
    }
}

/// Joins the `EarlyHide` thread, answering meanwhile what is sent to this thread's windows:
/// Explorer may wait for such an answer inside that thread's `SHAppBarMessage`. Posted messages
/// stay queued.
fn join_answering(t: std::thread::JoinHandle<()>) {
    let thread = [HANDLE(t.as_raw_handle())];
    let mut msg = MSG::default();
    loop {
        // SAFETY: a peek that takes no message (sent ones reach their window procedures in it),
        // and a wait on a handle `t` keeps open.
        let woke = unsafe {
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE | PM_QS_SENDMESSAGE);
            MsgWaitForMultipleObjects(Some(&thread), false, INFINITE, QS_SENDMESSAGE)
        };
        // Anything but "a message was sent": the thread ended, or no wait can be had.
        if woke.0 != WAIT_OBJECT_0.0 + 1 {
            break;
        }
    }
    let _ = t.join();
}

/// The session is ending: gives the taskbar back before WM_ENDSESSION is answered, as Windows may
/// end the process right after. The caller then quits.
pub fn end_session(data: &Path) {
    GIVEN_BACK.store(true, Ordering::SeqCst);
    // Once: Windows waits five seconds at most. What is left is for the way out, the guard and
    // the next sign-in (`recover`).
    crate::log(&format!("session ending: {:?}", try_restore(data, Duration::ZERO)));
}

fn restore_once(data: &Path) -> Restored {
    // Whatever the file says: a Glassbar that crashed left Explorer's taskbar pointing at its window.
    liquid_taskband::restore_explorer();
    let r = rescue::restore(&Explorer, &data.join(STATE_FILE));
    if matches!(r, Restored::Done | Restored::FileStuck) {
        crate::tray::announce();
    }
    r
}

/// Gives the taskbar back as it was, trying for `limit` (at least once).
fn try_restore(data: &Path, limit: Duration) -> Restored {
    let from = Instant::now();
    loop {
        let r = {
            // Without the turn too: better twice than not at all.
            let _turn = Turn::take();
            restore_once(data)
        };
        if !matches!(r, Restored::NoTaskbar | Restored::NotYet) || from.elapsed() >= limit {
            return r;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Gives the taskbar back as it was, trying for `limit` (at least once). False when Explorer did
/// not show it; `taskbar.txt` is then kept.
pub fn restore_within(data: &Path, limit: Duration) -> bool {
    !matches!(try_restore(data, limit), Restored::NoTaskbar | Restored::NotYet)
}

/// Gives the taskbar back as it was. When that is not finished within a second (Explorer has none
/// now, the file is in use), a guard is left behind that goes on trying.
pub fn restore(data: &Path) {
    if !matches!(try_restore(data, Duration::from_secs(1)), Restored::Done | Restored::NotHidden) {
        let _ = spawn_guard(0);
    }
}

/// The panic hotkey (Ctrl+Alt+Shift+R): gives the taskbar back and ends Glassbar, whatever the UI
/// thread (`main`'s) is doing. Returns at once.
pub fn panic_restore(main: isize) {
    if GIVEN_BACK.swap(true, Ordering::SeqCst) {
        return;
    }
    fn end() -> ! {
        std::thread::sleep(Duration::from_secs(2));
        // SAFETY: ends this process without running anything a stuck thread could hold up.
        unsafe {
            let _ = TerminateProcess(GetCurrentProcess(), 0);
        }
        std::process::abort()
    }
    let work = move || {
        show_windows(true);
        // A fresh guard finishes the job (setting, file) when this process is gone; the
        // usual one may be too, and twice does no harm.
        let _ = spawn_guard(std::process::id());
        let _ = std::thread::Builder::new().spawn(|| end());
        // A UI thread that still answers quits properly before `end`.
        crate::post(main, WM_CLOSE, 0);
        // Can block on a stuck UI thread (its tray host is asked first).
        if let Some(before) = rescue::saved(&crate::store::data_dir().join(STATE_FILE)) {
            Explorer.show(before);
        }
        end()
    };
    if std::thread::Builder::new().name("panic".into()).spawn(work).is_err() {
        work();
    }
}

// ---------- The guard ----------

struct Guard {
    child: Option<Child>,
    /// A thread waits for it to end.
    watched: bool,
}

static GUARD: Mutex<Guard> = Mutex::new(Guard { child: None, watched: false });

fn guard_slot() -> MutexGuard<'static, Guard> {
    GUARD.lock().unwrap_or_else(|e| e.into_inner())
}

fn spawn_guard(pid: u32) -> std::io::Result<Child> {
    const NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED: u32 = 0x0000_0008;
    const BREAKAWAY: u32 = 0x0100_0000;
    let exe = std::env::current_exe()?;
    let start = |flags| Command::new(&exe).args(["--guard", &pid.to_string()]).creation_flags(flags).spawn();
    // Out of a job that would end it together with Glassbar, where the job allows that.
    start(NO_WINDOW | DETACHED | BREAKAWAY).or_else(|_| start(NO_WINDOW | DETACHED))
}

/// Makes sure the `--guard` process runs, and starts it again whenever it ends. False when it
/// could not be started. `hide` calls this.
pub fn start_guard() -> bool {
    let mut g = guard_slot();
    let ended = g.child.as_mut().and_then(|c| c.try_wait().ok()).map(|code| code.is_some());
    // Not known to run counts as ended.
    if ended != Some(false) {
        match spawn_guard(std::process::id()) {
            Ok(c) => g.child = Some(c),
            Err(e) => {
                crate::log(&format!("guard: {e}"));
                g.child = None;
                return false;
            }
        }
    }
    if !g.watched {
        g.watched = std::thread::Builder::new().name("guard".into()).spawn(watch_guard).is_ok();
    }
    true
}

fn watch_guard() {
    loop {
        let since = Instant::now();
        let handle = guard_slot().child.as_ref().and_then(|c| c.as_handle().try_clone_to_owned().ok());
        if let Some(h) = handle {
            // SAFETY: waits on a handle this thread owns.
            unsafe {
                WaitForSingleObject(HANDLE(h.as_raw_handle()), INFINITE);
            }
            // Nothing is hidden any more (signing out ends the guard too).
            if GIVEN_BACK.load(Ordering::SeqCst) {
                return;
            }
            crate::log("the guard ended: starting it again");
        }
        // Not in a tight loop when it cannot start or ends at once.
        if since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_secs(2));
        }
        if GIVEN_BACK.load(Ordering::SeqCst) {
            return;
        }
        start_guard();
    }
}

/// Waits for a process of this program to end: its exit code and how many seconds it lived.
/// `None` when it is gone already (another program may have its number by now).
fn wait_for_end(pid: u32) -> Option<(u32, u64)> {
    let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    // SAFETY: a handle to wait on and read from, closed after that. While it is open the
    // number is not given to another process.
    unsafe {
        let p = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let me = crate::platform::file_name_of(std::process::id());
        let mut ended = None;
        if crate::platform::file_name_of(pid).eq_ignore_ascii_case(&me) {
            WaitForSingleObject(p, INFINITE);
            let mut code = 0u32;
            let [mut made, mut gone, mut kernel, mut user] = [FILETIME::default(); 4];
            if GetExitCodeProcess(p, &mut code).is_ok() && GetProcessTimes(p, &mut made, &mut gone, &mut kernel, &mut user).is_ok() {
                ended = Some((code, ticks(gone).saturating_sub(ticks(made)) / 10_000_000));
            }
        }
        let _ = CloseHandle(p);
        ended
    }
}

/// `--guard <pid>`: waits for Glassbar's process to end. After a crash it starts Glassbar again,
/// once, with the taskbar still hidden (`rescue::after_exit`). Otherwise it gives the taskbar
/// back, waiting for Explorer if need be, unless a new Glassbar took over (an update, a restart).
pub fn guard(pid: u32, data: &Path, main_class: PCWSTR) {
    let ended = wait_for_end(pid);
    if rescue::after_exit(ended, std::env::var_os(RESTARTED).is_some()) == AfterExit::Restart
        && let Ok(exe) = std::env::current_exe()
        && Command::new(exe).env(RESTARTED, "1").spawn().is_ok()
    {
        // The new one has its own guard. This one looks once more, in case it could not start.
        std::thread::sleep(Duration::from_secs(5));
    }
    std::thread::sleep(Duration::from_millis(800));
    let mut failed = 0;
    let mut file_only = false;
    loop {
        {
            // The look and the giving back in one turn: a new Glassbar has its window before it
            // hides the taskbar.
            let _turn = Turn::take();
            // SAFETY: a plain lookup.
            if unsafe { FindWindowW(main_class, None) }.is_ok_and(|h| !h.is_invalid()) {
                return;
            }
            if file_only {
                // The setting was put back; the person may have changed it since.
                if rescue::remove(&data.join(STATE_FILE)) {
                    return;
                }
                failed += 1;
            } else {
                match restore_once(data) {
                    Restored::Done | Restored::NotHidden => return,
                    Restored::NoTaskbar => {}
                    Restored::NotYet => failed += 1,
                    Restored::FileStuck => file_only = true,
                }
            }
        }
        std::thread::sleep(Duration::from_secs(rescue::retry_secs(failed)));
    }
}

/// `--recover`, run by Windows once at sign-in when the last session ended with the taskbar hidden:
/// does the guard's work (nothing while a Glassbar runs).
pub fn recover(data: &Path, main_class: PCWSTR) {
    let file = data.join(STATE_FILE);
    if !rescue::pending(&file) {
        return;
    }
    if wait(Duration::from_secs(120)) {
        guard(0, data, main_class);
    }
    if !rescue::pending(&file) {
        return;
    }
    // Still hidden, by a Glassbar that started first (Windows may have removed the entry it wrote,
    // to run this), or there was no taskbar: the entry is needed again. Later, as a program run
    // from that key should not write to it while Windows is still going through it.
    std::thread::sleep(Duration::from_secs(30));
    let _turn = Turn::take();
    if rescue::pending(&file) {
        Explorer.recover_at_sign_in(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joining_answers_sent_messages_and_keeps_posted_ones() {
        // SAFETY: a message-only window of this thread, destroyed below.
        unsafe {
            let h = CreateWindowExW(Default::default(), w!("STATIC"), None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
            for n in [1, 2] {
                PostMessageW(Some(h), WM_APP, WPARAM(n), LPARAM(0)).unwrap();
            }
            let to = h.0 as isize;
            let answered = std::sync::Arc::new(AtomicBool::new(false));
            let seen = answered.clone();
            join_answering(std::thread::spawn(move || {
                // Timed, so that a join that answers nothing fails instead of hanging.
                let r = SendMessageTimeoutW(HWND(to as *mut _), WM_NULL, WPARAM(0), LPARAM(0), SMTO_NORMAL, 5000, None);
                seen.store(r.0 != 0, Ordering::SeqCst);
            }));
            assert!(answered.load(Ordering::SeqCst));
            let mut msg = MSG::default();
            for n in [1, 2] {
                assert!(PeekMessageW(&mut msg, Some(h), WM_APP, WM_APP, PM_REMOVE).as_bool());
                assert_eq!(msg.wParam.0, n);
            }
            DestroyWindow(h).unwrap();
        }
    }
}
