//! The notification area: the icons programs add with `Shell_NotifyIcon`.
//!
//! `Shell_NotifyIcon` finds the window of class `Shell_TrayWnd` and sends it the icon in a
//! WM_COPYDATA. Glassbar makes a window of that class, above Explorer's, so the first one found
//! is Glassbar's (the way RetroBar and Cairo do). Then it broadcasts "TaskbarCreated", and
//! every running program adds its icons again, to Glassbar. Each message is passed on to
//! Explorer as well, so Explorer stays in step (it keeps the icons' shown/hidden settings, and
//! has them back the moment Glassbar quits). Everything else sent to `Shell_TrayWnd` (app bars,
//! `Shell_NotifyIconGetRect`, commands) goes to Explorer as it would have.
//!
//! `Shell_NotifyIcon` waits for the answer, so the window lives on a thread of its own (`tray`)
//! that answers from what it knows, and a second one (`tray-forward`) passes the calls on, in
//! order: neither a busy dock nor a stuck Explorer holds a program up.
//!
//! A QA run makes a window of its own class (`GlassbarQATray`), takes nothing from Explorer,
//! and its stand-in programs send their icons straight to it.

pub use crate::traydata::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, channel, sync_channel};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// The host's timer for icons whose program ended without removing them, and how often.
const T_GONE: usize = 1;
const GONE_MS: u32 = 3000;
/// Calls waiting for Explorer.
// ponytail: past this many new ones are dropped, so an Explorer stuck that long misses changes
// until it restarts (every program then adds its icons again).
const WAITING: usize = 1024;
/// Longer than any `SHELLTRAYDATA`; more is not one, and is not copied.
const LONGEST: usize = 4096;
const NIN_SELECT: u32 = WM_USER;
const NIN_POPUPOPEN: u32 = WM_USER + 6;
const NIN_POPUPCLOSE: u32 = WM_USER + 7;

/// An icon in the notification area.
#[derive(Clone, Debug)]
pub struct Icon {
    pub owner: isize,
    pub uid: u32,
    pub guid: Option<u128>,
    pub callback: u32,
    pub version: u32,
    pub tip: String,
    /// Glassbar's own copy of the icon (the program may destroy its handle).
    pub hicon: isize,
    /// Changes with each new picture, so the drawn copy is replaced.
    pub picture: u32,
    pub hidden: bool,
    pub show_tip: bool,
    pub pid: u32,
    pub exe: String,
    /// Shown in the dock; otherwise behind the overflow button (Windows' own setting).
    pub promoted: bool,
    /// Keeps `hicon` valid while any copy of this lives (the `tray` thread changes icons while
    /// the dock draws them).
    picture_owner: Option<Arc<OwnIcon>>,
}

#[derive(Debug)]
struct OwnIcon(isize);

impl Drop for OwnIcon {
    fn drop(&mut self) {
        // SAFETY: a copy Glassbar made (`copy_icon`), and this was its last user.
        unsafe {
            let _ = DestroyIcon(HICON(self.0 as *mut _));
        }
    }
}

impl Icon {
    /// The key its picture is kept under in the renderer.
    pub fn picture_key(&self) -> String {
        format!("tray:{}:{}:{}", self.owner, self.uid, self.picture)
    }
    fn same(&self, n: &Notify) -> bool {
        match (self.guid, n.guid) {
            (Some(a), Some(b)) => a == b,
            _ => self.owner == n.owner as isize && self.uid == n.uid,
        }
    }
}

#[derive(Default)]
struct Tray {
    host: isize,
    /// Explorer's own `Shell_TrayWnd`, which everything is passed on to.
    explorer: isize,
    notify: isize,
    notify_msg: u32,
    /// To the `tray-forward` thread: a call's sender and bytes.
    forward: Option<SyncSender<(usize, Vec<u8>)>>,
    thread: u32,
    /// Closes when both threads ended.
    ended: Option<Receiver<()>>,
    icons: Vec<Icon>,
    picture: u32,
    /// A QA run: nothing is passed on to Explorer.
    qa: bool,
}

static TRAY: LazyLock<Mutex<Tray>> = LazyLock::new(Mutex::default);
/// `stop` asked every program to add its icons to Explorer's tray: once is enough.
static GIVEN_BACK: AtomicBool = AtomicBool::new(false);

/// Held only for a moment, never while waiting on another program.
fn tray() -> MutexGuard<'static, Tray> {
    TRAY.lock().unwrap_or_else(|e| e.into_inner())
}

fn copy_icon(h: u32) -> Option<Arc<OwnIcon>> {
    if h == 0 {
        return None;
    }
    // SAFETY: icons are shared by every program in the session; CopyIcon makes our own.
    unsafe { CopyIcon(HICON(h as usize as *mut _)).ok().map(|c| Arc::new(OwnIcon(c.0 as isize))) }
}

/// The process a window belongs to (0 when it is gone).
fn pid_of(owner: isize) -> u32 {
    let mut pid = 0u32;
    // SAFETY: writes a process ID into a local.
    unsafe { GetWindowThreadProcessId(HWND(owner as *mut _), Some(&mut pid)) };
    pid
}

/// Drops the icons whose window is gone, or is another program's now (Windows uses handles
/// again). True when there were any.
fn drop_gone(t: &mut Tray, pid_of: impl Fn(isize) -> u32) -> bool {
    let before = t.icons.len();
    t.icons.retain(|i| i.pid != 0 && pid_of(i.owner) == i.pid);
    t.icons.len() != before
}

/// Applies one call. Returns what Windows would answer.
fn apply(t: &mut Tray, n: &Notify) -> bool {
    let at = t.icons.iter().position(|i| i.same(n));
    match n.message {
        NIM_ADD | NIM_MODIFY => {
            if n.message == NIM_ADD && at.is_some() {
                return false;
            }
            let Some(i) = (match at {
                Some(i) => Some(i),
                None if n.message == NIM_ADD => {
                    let pid = pid_of(n.owner as isize);
                    // A program run as administrator hides its path: its file name still finds
                    // its setting.
                    let exe = crate::tasks::exe_of(pid);
                    let exe = if exe.is_empty() { crate::platform::file_name_of(pid) } else { exe };
                    let promoted = promoted(&exe);
                    t.icons.push(Icon { owner: n.owner as isize, uid: n.uid, guid: n.guid, callback: 0, version: 0, tip: String::new(), hicon: 0, picture: 0, hidden: false, show_tip: true, pid, exe, promoted, picture_owner: None });
                    Some(t.icons.len() - 1)
                }
                None => None,
            }) else {
                return false;
            };
            let icon = &mut t.icons[i];
            if n.flags & NIF_MESSAGE != 0 {
                icon.callback = n.callback;
            }
            if n.flags & NIF_ICON != 0 {
                icon.picture_owner = copy_icon(n.icon);
                icon.hicon = icon.picture_owner.as_ref().map_or(0, |o| o.0);
                t.picture += 1;
                icon.picture = t.picture;
            }
            if n.flags & NIF_TIP != 0 {
                icon.tip = n.tip.clone();
            }
            if n.flags & NIF_STATE != 0 && n.state_mask & NIS_HIDDEN != 0 {
                icon.hidden = n.state & NIS_HIDDEN != 0;
            }
            icon.show_tip = icon.version < 4 || n.flags & NIF_SHOWTIP != 0;
            true
        }
        NIM_DELETE => match at {
            Some(i) => {
                t.icons.remove(i);
                true
            }
            None => false,
        },
        NIM_SETVERSION => match at {
            Some(i) => {
                t.icons[i].version = n.version;
                true
            }
            None => false,
        },
        NIM_SETFOCUS => at.is_some(),
        _ => false,
    }
}

/// Reads Windows' setting of which icons show on the taskbar again (it may have been changed
/// in Settings since each icon came). The registry is read once for all the icons.
pub fn refresh_promoted() {
    let shown = shown_programs();
    for i in &mut tray().icons {
        i.promoted = is_promoted(&i.exe, &shown);
    }
}

/// Whether Windows shows this program's icons on the taskbar rather than behind the overflow
/// button (`shown_programs`). As in Windows 11, an icon is shown only when that setting is on:
/// without one (a new program, or a setting never touched) it waits behind the arrow.
fn promoted(exe: &str) -> bool {
    exe.is_empty() || is_promoted(exe, &shown_programs())
}

/// `exe` is among the programs shown. A program can have several entries (one per icon it
/// ever showed): any one shown shows it. `exe` is a bare file name when the program runs as
/// administrator.
fn is_promoted(exe: &str, shown: &[String]) -> bool {
    exe.is_empty() || shown.iter().any(|p| p == exe || (!exe.contains('\\') && p.rsplit('\\').next() == Some(exe)))
}

/// The programs whose icons Windows shows on the taskbar: Settings, Personalization, Taskbar,
/// "Other system tray icons" (`HKCU\Control Panel\NotifyIconSettings\*`, `IsPromoted` on),
/// as lower-case paths.
fn shown_programs() -> Vec<String> {
    use windows::Win32::System::Registry::*;
    let mut out = Vec::new();
    let mut root = HKEY::default();
    // SAFETY: registry reads into local buffers of the given sizes; every key opened is closed.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Control Panel\\NotifyIconSettings"), None, KEY_READ, &mut root).is_err() {
            return out;
        }
        let mut i = 0u32;
        loop {
            let mut name = [0u16; 64];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            i += 1;
            let mut key = HKEY::default();
            if RegOpenKeyExW(root, PCWSTR(name.as_ptr()), None, KEY_READ, &mut key).is_err() {
                continue;
            }
            let (mut v, mut vs) = (0u32, 4u32);
            let on = RegQueryValueExW(key, w!("IsPromoted"), None, None, Some((&mut v as *mut u32).cast()), Some(&mut vs)).is_ok() && v != 0;
            let mut path = [0u16; 520];
            let mut size = (path.len() * 2) as u32;
            if on && RegQueryValueExW(key, w!("ExecutablePath"), None, None, Some(path.as_mut_ptr().cast()), Some(&mut size)).is_ok() {
                let n = path.iter().position(|&c| c == 0).unwrap_or(path.len());
                let p = String::from_utf16_lossy(&path[..n]);
                out.push(crate::apps::path_of_app_id(&p).unwrap_or_else(|| p.to_lowercase()));
            }
            let _ = RegCloseKey(key);
        }
        let _ = RegCloseKey(root);
    }
    out
}

/// Takes WM_COPYDATA sent to the host by `from`. Some(answer) when it was a `Shell_NotifyIcon`
/// call; Explorer gets it from the `tray-forward` thread.
fn on_copydata(from: usize, cds: &COPYDATASTRUCT) -> Option<bool> {
    if cds.dwData != 1 || cds.lpData.is_null() || cds.cbData as usize > LONGEST {
        return None;
    }
    // SAFETY: Windows hands the sender's bytes over for the duration of the message.
    let bytes = unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
    let n = parse(bytes)?;
    let mut t = tray();
    if n.message == NIM_ADD {
        // A program started again adds the icon it had: the old one must not refuse it.
        drop_gone(&mut t, pid_of);
    }
    let answer = apply(&mut t, &n);
    if let Some(f) = &t.forward
        && f.try_send((from, bytes.to_vec())).is_err()
    {
        crate::log("tray: Explorer is stuck, a call was not passed on");
    }
    crate::post(t.notify, t.notify_msg, 0);
    Some(answer)
}

/// Passes a message on to Explorer's `Shell_TrayWnd`, waiting at most a second. Messages sent
/// to this thread's windows are still answered meanwhile (no SMTO_BLOCK), so on the `tray`
/// thread this does not hold up `Shell_NotifyIcon`.
fn to_explorer(msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    // Explorer's window is looked up again when it is not known yet (messages can come before
    // `start`, from Glassbar's own `taskbar::hide`) or Explorer restarted.
    let explorer = {
        let mut t = tray();
        if t.qa {
            return None;
        }
        // SAFETY: a plain check of a window handle.
        if t.explorer == 0 || !unsafe { IsWindow(Some(HWND(t.explorer as *mut _))) }.as_bool() {
            t.explorer = explorer_tray();
        }
        t.explorer
    };
    if explorer == 0 {
        return None;
    }
    let mut r = 0usize;
    // SAFETY: the same message, sent on; WM_COPYDATA's data is copied by Windows again.
    let ok = unsafe { SendMessageTimeoutW(HWND(explorer as *mut _), msg, w, l, SMTO_ABORTIFHUNG, 1000, Some(&mut r)) };
    (ok.0 != 0).then_some(LRESULT(r as isize))
}

/// The host window's procedure.
pub extern "system" fn host_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && l.0 != 0 {
        // SAFETY: WM_COPYDATA's lParam is a COPYDATASTRUCT for the message's duration.
        let cds = unsafe { &*(l.0 as *const COPYDATASTRUCT) };
        if let Some(answer) = on_copydata(w.0, cds) {
            return LRESULT(isize::from(answer));
        }
        return to_explorer(msg, w, l).unwrap_or(LRESULT(0));
    }
    if msg == WM_TIMER && w.0 == T_GONE {
        let mut t = tray();
        if drop_gone(&mut t, pid_of) {
            crate::post(t.notify, t.notify_msg, 0);
        }
        return LRESULT(0);
    }
    if msg == WM_CLOSE {
        // Any program can send it; only `stop` ends the host.
        return LRESULT(0);
    }
    if (msg == WM_COMMAND || msg >= WM_USER) && msg < 0xC000 {
        return to_explorer(msg, w, l).unwrap_or(LRESULT(0));
    }
    // SAFETY: default handling for our own window.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

/// Explorer's `Shell_TrayWnd` (not Glassbar's).
pub fn explorer_tray() -> isize {
    let me = std::process::id();
    let mut found = 0isize;
    let mut after: Option<HWND> = None;
    // SAFETY: walks top-level windows of that class; plain reads.
    unsafe {
        while let Ok(h) = FindWindowExW(None, after, w!("Shell_TrayWnd"), None) {
            if h.is_invalid() {
                break;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid != me {
                found = h.0 as isize;
                break;
            }
            after = Some(h);
        }
    }
    found
}

/// Starts hosting the icons, telling `notify` (`msg`) when they change: makes the host window,
/// of the registered `class` (`Shell_TrayWnd`, or `GlassbarQATray` in a QA run, with `host_proc`)
/// on a thread of its own. Outside QA runs, puts it above Explorer's and asks every program to
/// add its icons again. False when the window could not be made.
pub fn host(class: PCWSTR, notify: isize, msg: u32, qa: bool) -> bool {
    let explorer = if qa { 0 } else { explorer_tray() };
    let (ended, on_end) = channel::<()>();
    let forward = if qa { None } else { forwarder(ended.clone()) };
    {
        let mut t = tray();
        t.explorer = explorer;
        t.notify = notify;
        t.notify_msg = msg;
        t.qa = qa;
        t.forward = forward;
        t.ended = Some(on_end);
    }
    // SAFETY: a class name: a static string, alive for good.
    let class = unsafe { class.to_hstring() };
    let (made, on_made) = channel::<(isize, u32)>();
    let _ = std::thread::Builder::new().name("tray".into()).spawn(move || {
        let _ended = ended;
        // SAFETY: a window of a registered class, used, pumped and destroyed on this thread.
        unsafe {
            let inst = GetModuleHandleW(None).unwrap_or_default();
            let Ok(h) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, &class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(inst.into()), None) else { return };
            SetTimer(Some(h), T_GONE, GONE_MS, None);
            let _ = made.send((h.0 as isize, GetCurrentThreadId()));
            let mut m = MSG::default();
            // Until `stop` posts WM_QUIT.
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                DispatchMessageW(&m);
            }
            let _ = DestroyWindow(h);
        }
    });
    let Ok((window, thread)) = on_made.recv() else {
        crate::log("tray: no host window");
        return false;
    };
    {
        let mut t = tray();
        t.host = window;
        t.thread = thread;
    }
    if !qa {
        raise();
        announce();
    }
    true
}

/// The `tray-forward` thread: sends Explorer the calls the host took, in order.
fn forwarder(ended: std::sync::mpsc::Sender<()>) -> Option<SyncSender<(usize, Vec<u8>)>> {
    let (tx, rx) = sync_channel::<(usize, Vec<u8>)>(WAITING);
    std::thread::Builder::new()
        .name("tray-forward".into())
        .spawn(move || {
            let _ended = ended;
            for (from, data) in rx {
                let cds = COPYDATASTRUCT { dwData: 1, cbData: data.len() as u32, lpData: data.as_ptr() as *mut _ };
                to_explorer(WM_COPYDATA, WPARAM(from), LPARAM(&cds as *const COPYDATASTRUCT as isize));
            }
        })
        .ok()?;
    Some(tx)
}

/// `host`, for a caller that made the window itself: that one is on the caller's thread, so it
/// is replaced. To be removed once `main` calls `host`.
pub fn start(window: isize, notify: isize, msg: u32, qa: bool) {
    let class = HSTRING::from(crate::tasks::class_of(HWND(window as *mut _)));
    // SAFETY: the caller's own window, on the caller's thread.
    unsafe {
        let _ = DestroyWindow(HWND(window as *mut _));
    }
    host(PCWSTR(class.as_ptr()), notify, msg, qa);
}

/// Keeps the host first among `Shell_TrayWnd` windows (Explorer raises its own now and then).
pub fn raise() {
    let host = tray().host;
    if host == 0 {
        return;
    }
    // Done when this returns, so programs asked right after it (`announce`) find the host first.
    // SAFETY: changes our own window's z-order; its thread answers even while it waits on Explorer.
    unsafe {
        let _ = SetWindowPos(HWND(host as *mut _), Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER);
    }
}

/// "TaskbarCreated", to every program: add your icons again (to whichever tray is first).
/// Nothing after `stop`, which did it.
pub fn announce() {
    if GIVEN_BACK.load(Ordering::SeqCst) {
        return;
    }
    // SAFETY: a registered message broadcast without waiting.
    unsafe {
        let m = RegisterWindowMessageW(w!("TaskbarCreated"));
        let _ = SendNotifyMessageW(HWND_BROADCAST, m, WPARAM(0), LPARAM(0));
    }
}

/// Explorer restarted: find its new tray window.
pub fn explorer_restarted() {
    let explorer = explorer_tray();
    tray().explorer = explorer;
    raise();
}

/// Stops hosting (quitting): takes the host window away, waiting at most 2 s for calls still on
/// their way to Explorer, then asks every program to add its icons to Explorer's tray.
pub fn stop() {
    let (thread, ended, qa) = {
        let mut t = tray();
        t.host = 0;
        t.forward = None;
        (std::mem::take(&mut t.thread), t.ended.take(), t.qa)
    };
    if thread != 0 {
        // SAFETY: ends the loop of our own thread.
        unsafe {
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    if let Some(e) = ended {
        let from = Instant::now();
        let _ = e.recv_timeout(Duration::from_secs(2));
        crate::log(&format!("tray given back in {} ms", from.elapsed().as_millis()));
    }
    tray().icons.clear();
    if !qa {
        announce();
        GIVEN_BACK.store(true, Ordering::SeqCst);
    }
}

/// The icons to show (programs' hidden ones left out), dropping those whose program is gone.
pub fn icons() -> Vec<Icon> {
    let mut t = tray();
    drop_gone(&mut t, pid_of);
    t.icons.iter().filter(|i| !i.hidden && i.hicon != 0).cloned().collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    Left,
    Double,
    Right,
}

/// Tells an icon's program it was clicked, as Explorer does, and lets it come forward (its
/// menu or window). `x`, `y`: where, on the screen.
pub fn click(icon: &Icon, press: Press, x: i32, y: i32) {
    crate::log(&format!("action tray {:?} {}", press, icon.tip));
    // SAFETY: lets the icon's program take the foreground (Glassbar got the click), then posts
    // the messages it expects to its window; nothing waits on it.
    unsafe {
        let _ = AllowSetForegroundWindow(icon.pid);
        let msgs: &[u32] = match press {
            Press::Left => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
            Press::Double => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP, NIN_SELECT],
            Press::Right => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        };
        for &m in msgs {
            if (m == NIN_SELECT || m == WM_CONTEXTMENU) && icon.version < 3 {
                continue;
            }
            send(icon, m, x, y);
        }
    }
}

/// The pointer moved over an icon, or left it.
pub fn hover(icon: &Icon, over: bool, x: i32, y: i32) {
    if over {
        send(icon, WM_MOUSEMOVE, x, y);
    }
    if icon.version >= 4 && !icon.show_tip {
        send(icon, if over { NIN_POPUPOPEN } else { NIN_POPUPCLOSE }, x, y);
    }
}

fn send(icon: &Icon, m: u32, x: i32, y: i32) {
    if icon.callback == 0 {
        return;
    }
    let (w, l) = if icon.version >= 4 { (((y as u32 & 0xffff) << 16 | (x as u32 & 0xffff)) as usize, ((icon.uid & 0xffff) << 16 | (m & 0xffff)) as isize) } else { (icon.uid as usize, m as isize) };
    // SAFETY: posted to the icon's own window; nothing waits on it.
    unsafe {
        let _ = SendNotifyMessageW(HWND(icon.owner as *mut _), icon.callback, WPARAM(w), LPARAM(l));
    }
}

/// An icon's picture as premultiplied BGRA (for the renderer).
pub fn pixels(hicon: isize) -> Option<(u32, u32, Vec<u8>)> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    // SAFETY: WIC objects created and released here; the buffer is sized from the reported size.
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let bmp = wic.CreateBitmapFromHICON(HICON(hicon as *mut _)).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&bmp, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h).ok()?;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut buf).ok()?;
        Some((w, h, buf))
    }
}

/// A stand-in program's icon (QA runs): sent straight to the QA host.
pub fn send_to(host: isize, data: &[u8]) -> bool {
    let cds = COPYDATASTRUCT { dwData: 1, cbData: data.len() as u32, lpData: data.as_ptr() as *mut _ };
    let mut r = 0usize;
    // SAFETY: the data lives until SendMessageTimeout returns.
    let ok = unsafe { SendMessageTimeoutW(HWND(host as *mut _), WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const COPYDATASTRUCT as isize), SMTO_ABORTIFHUNG, 2000, Some(&mut r)) };
    ok.0 != 0 && r != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_modify_hide_and_delete() {
        let mut t = Tray::default();
        let add = parse(&build(NIM_ADD, 0, 1, 5, 0, "One")).unwrap();
        assert!(apply(&mut t, &add));
        assert!(!apply(&mut t, &add), "adding the same icon twice fails, as in Explorer");
        let mut m = add.clone();
        m.message = NIM_MODIFY;
        m.tip = "Two".into();
        assert!(apply(&mut t, &m));
        assert_eq!(t.icons[0].tip, "Two");
        let mut hide = m.clone();
        hide.flags = NIF_STATE;
        hide.state = NIS_HIDDEN;
        hide.state_mask = NIS_HIDDEN;
        assert!(apply(&mut t, &hide));
        assert!(t.icons[0].hidden);
        let mut v = m.clone();
        v.message = NIM_SETVERSION;
        v.version = 4;
        assert!(apply(&mut t, &v));
        assert_eq!(t.icons[0].version, 4);
        let mut d = m.clone();
        d.message = NIM_DELETE;
        assert!(apply(&mut t, &d));
        assert!(t.icons.is_empty());
        assert!(!apply(&mut t, &d));
        let mut stray = m;
        stray.uid = 99;
        assert!(!apply(&mut t, &stray), "modifying an icon never added fails");
    }

    #[test]
    fn icons_of_programs_that_are_gone_are_dropped() {
        let mut t = Tray::default();
        for owner in 1..=4 {
            assert!(apply(&mut t, &parse(&build(NIM_ADD, owner, 1, 5, 0, "x")).unwrap()));
        }
        for (i, pid) in t.icons.iter_mut().zip([10, 20, 30, 0]) {
            i.pid = pid;
        }
        // 2 is closed, 3 is another program's window now, 4 was gone when it was added.
        let now = |owner| [0, 10, 0, 99, 0][owner as usize];
        assert!(drop_gone(&mut t, now));
        assert_eq!(t.icons.iter().map(|i| i.owner).collect::<Vec<_>>(), [1]);
        assert!(!drop_gone(&mut t, now));
    }
}
