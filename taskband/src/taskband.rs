//! The Win32 side: a window in Explorer's taskband role.
//!
//! Approach and parts of the code are from lumbak (MIT, Copyright (c) 2026 Joansitoh and lumbak
//! contributors; see LICENSE-lumbak).

use crate::decode::{self, Change, Decoder, Progress};
use std::cell::RefCell;
use std::sync::mpsc::{Sender, sync_channel};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{ERROR_INVALID_WINDOW_HANDLE, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, Error, PCWSTR, Result, w};

const PROPERTY: PCWSTR = w!("TaskbandHWND");
const CLASS: PCWSTR = w!("LiquidTaskband");
/// Longest one call waits on Explorer. Windows gives up at once on a window already marked hung.
const FORWARD_TIMEOUT_MS: u32 = 500;
/// Thread message: Explorer restarted.
const REFRESH: u32 = WM_APP;
/// Badges are 16 to 64 px; anything past this is not worth copying.
const MAX_ICON: i32 = 256;

/// Top-down rows, 4 bytes per pixel in B, G, R, A order, alpha not premultiplied.
#[derive(Clone, Debug, PartialEq)]
pub struct BgraImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Badge {
    Cleared,
    Image(BgraImage),
    /// A badge is set but its icon could not be read: draw a dot.
    Unreadable,
}

/// `window` is sign-extended from 32 bits: compare the low 32 bits.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Progress { window: isize, progress: Progress },
    Badge { window: isize, badge: Badge },
    /// A window that had progress or a badge was destroyed.
    Closed { window: isize },
}

/// Holds the taskband role until dropped. It runs on its own thread, so a busy UI thread cannot
/// delay applications and a hung Explorer cannot block the UI.
pub struct Taskband {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Taskband {
    /// `tray` is the host's own `Shell_TrayWnd` (an `HWND` as `isize`), if it has one:
    /// applications look at whichever is first. Drop the `Taskband` before destroying it.
    ///
    /// Events are sent from another thread. A closed receiver is ignored; forwarding goes on.
    pub fn install(tray: Option<isize>, events: Sender<Event>) -> Result<Self> {
        let (ready, started) = sync_channel(1);
        let thread = std::thread::Builder::new().name("taskband".into()).spawn(move || run(tray, events, &ready))?;
        match started.recv() {
            Ok(Ok(thread_id)) => Ok(Self { thread_id, thread: Some(thread) }),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(Error::from_hresult(windows::Win32::Foundation::E_FAIL)),
        }
    }

    /// Call on "TaskbarCreated": takes the role on Explorer's new taskbar and asks applications
    /// to send their state again. Harmless if Explorer did not in fact restart.
    pub fn explorer_restarted(&self) {
        self.post(REFRESH);
    }

    fn post(&self, msg: u32) -> bool {
        // SAFETY: plain values; an ended thread makes the call fail.
        unsafe { PostThreadMessageW(self.thread_id, msg, WPARAM(0), LPARAM(0)) }.is_ok()
    }
}

impl Drop for Taskband {
    fn drop(&mut self) {
        if self.post(WM_QUIT)
            && let Some(t) = self.thread.take()
        {
            _ = t.join();
        }
    }
}

/// Repairs Explorer's property after a host that died without dropping its [`Taskband`].
/// Does nothing while the property names a live window.
pub fn restore_explorer() {
    if let Some(e) = Explorer::find() {
        // SAFETY: reads a property of another window.
        if !alive(HWND(unsafe { GetPropW(e.tray, PROPERTY) }.0)) {
            e.give_back();
        }
    }
}

fn alive(h: HWND) -> bool {
    // SAFETY: accepts any value.
    !h.is_invalid() && unsafe { IsWindow(Some(h)) }.as_bool()
}

fn process_of(h: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: `pid` outlives the call; a dead window leaves it 0.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

fn child(parent: Option<HWND>, after: Option<HWND>, class: PCWSTR) -> Option<HWND> {
    // SAFETY: `class` is a static string; stale handles make the call fail.
    unsafe { FindWindowExW(parent, after, class, None) }.ok().filter(|h| !h.is_invalid())
}

fn set_property(on: HWND, band: HWND) -> Result<()> {
    // SAFETY: stores a plain value under a static name.
    unsafe { SetPropW(on, PROPERTY, Some(HANDLE(band.0))) }
}

#[derive(Clone, Copy)]
struct Explorer {
    tray: HWND,
    /// Explorer's taskband. None while it is still starting.
    band: Option<HWND>,
}

impl Explorer {
    /// The `Shell_TrayWnd` of another process that has a taskband inside, else the first one.
    fn find() -> Option<Self> {
        // SAFETY: no arguments.
        let me = unsafe { GetCurrentProcessId() };
        let mut first = None;
        let mut after = None;
        while let Some(tray) = child(None, after, w!("Shell_TrayWnd")) {
            after = Some(tray);
            let pid = process_of(tray);
            if pid == me {
                continue;
            }
            // SAFETY: reads a property of another window.
            let named = HWND(unsafe { GetPropW(tray, PROPERTY) }.0);
            // Its place in the tree first: the property may still name a dead or foreign window.
            let band = child(Some(tray), None, w!("ReBarWindow32"))
                .and_then(|r| child(Some(r), None, w!("MSTaskSwWClass")))
                .or((alive(named) && process_of(named) == pid).then_some(named));
            if band.is_some() {
                return Some(Self { tray, band });
            }
            first = first.or(Some(Self { tray, band }));
        }
        first
    }

    fn give_back(self) {
        match self.band {
            Some(band) => drop(set_property(self.tray, band)),
            // SAFETY: removes a plain value by its static name.
            None => drop(unsafe { RemovePropW(self.tray, PROPERTY) }),
        }
    }
}

struct State {
    ours: HWND,
    host_tray: Option<HWND>,
    explorer: Option<Explorer>,
    decoder: Decoder,
    events: Sender<Event>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Runs `f` on this thread's state. `f` must not pump or send messages: they re-enter here.
fn with_state<T>(f: impl FnOnce(&mut State) -> T) -> Option<T> {
    STATE.with_borrow_mut(|s| s.as_mut().map(f))
}

impl State {
    /// Explorer now. Once its property names us, only our own record may still know its taskband.
    fn find_explorer(&self) -> Option<Explorer> {
        let mut now = Explorer::find()?;
        if let Some(old) = self.explorer.filter(|old| old.tray == now.tray) {
            now.band = now.band.or(old.band.filter(|&b| alive(b)));
        }
        Some(now)
    }

    /// Finds Explorer and points both trays at our window.
    fn claim(&mut self) -> Result<()> {
        self.explorer = self.find_explorer();
        for tray in self.host_tray.into_iter().chain(self.explorer.map(|e| e.tray)) {
            set_property(tray, self.ours)?;
        }
        Ok(())
    }

    fn release(&self) {
        // Looked up again: Explorer may have restarted since.
        let explorer = self.find_explorer();
        if let Some(e) = explorer {
            // SAFETY: reads a property of another window.
            let named = HWND(unsafe { GetPropW(e.tray, PROPERTY) }.0);
            // Another program that took the role after us keeps it.
            if named == self.ours || !alive(named) {
                e.give_back();
            }
        }
        if let Some(tray) = self.host_tray {
            // Until the host destroys its tray, applications still find that one first.
            Explorer { tray, band: explorer.and_then(|e| e.band) }.give_back();
        }
    }

    fn receive(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) {
        // A destroyed (or made up) window would never be cleaned up.
        if !decode::handle(wp.0 as isize).is_some_and(|h| alive(HWND(h as _))) {
            return;
        }
        let Some(update) = self.decoder.decode(msg, wp.0, lp.0) else { return };
        let window = update.window;
        let event = match update.change {
            Change::Progress(progress) => Event::Progress { window, progress },
            Change::BadgeCleared => Event::Badge { window, badge: Badge::Cleared },
            Change::BadgeSet(icon) => {
                Event::Badge { window, badge: read_icon(HICON(icon as _)).map_or(Badge::Unreadable, Badge::Image) }
            }
        };
        _ = self.events.send(event);
    }

    /// Explorer's taskband now, taking the role again if Explorer restarted unannounced.
    fn forward_target(&mut self) -> Option<HWND> {
        let band = |s: &Self| s.explorer.and_then(|e| e.band).filter(|&b| alive(b));
        band(self).or_else(|| {
            _ = self.claim();
            band(self)
        })
    }
}

fn run(tray: Option<isize>, events: Sender<Event>, ready: &std::sync::mpsc::SyncSender<Result<u32>>) {
    let (ours, hook) = match start(tray.map(|t| HWND(t as _)), events) {
        Ok(started) => started,
        Err(e) => {
            _ = ready.send(Err(e));
            return;
        }
    };
    // SAFETY: no arguments.
    _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    nudge();

    let mut m = MSG::default();
    // SAFETY: `m` outlives the call; -1 (an error) also ends the loop.
    while unsafe { GetMessageW(&mut m, None, 0, 0) }.0 > 0 {
        if m.hwnd.is_invalid() && m.message == REFRESH {
            _ = with_state(State::claim);
            nudge();
            continue;
        }
        // SAFETY: `m` was filled in by GetMessageW.
        unsafe { DispatchMessageW(&m) };
    }

    // Give the role back first, so applications never look up a window that is going away.
    _ = with_state(|s| s.release());
    STATE.set(None);
    // SAFETY: both were made on this thread.
    unsafe {
        _ = UnhookWinEvent(hook);
        _ = DestroyWindow(ours);
    }
    nudge();
}

fn start(host_tray: Option<HWND>, events: Sender<Event>) -> Result<(HWND, HWINEVENTHOOK)> {
    // SAFETY: `class` outlives the call and names a static procedure and string. Registering it a
    // second time fails, which leaves the first registration in place.
    let ours = unsafe {
        let instance = GetModuleHandleW(None)?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(window_proc), hInstance: instance, lpszClassName: CLASS, ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(Default::default(), CLASS, None, Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(instance), None)?
    };
    // If the host is elevated, Windows would drop what ordinary applications send. Only what we
    // read is let through: the rest would reach Explorer with more privilege than its sender has.
    for msg in [decode::SET_PROGRESS_VALUE, decode::SET_PROGRESS_STATE, decode::SET_OVERLAY_ICON] {
        // SAFETY: our own window, plain values.
        _ = unsafe { ChangeWindowMessageFilterEx(ours, msg, MSGFLT_ALLOW, None) };
    }
    // SAFETY: a static callback, called on this thread from its message loop.
    let hook = unsafe { SetWinEventHook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY, None, Some(on_destroy), 0, 0, WINEVENT_OUTOFCONTEXT) };
    let mut state = State { ours, host_tray, explorer: None, decoder: Decoder::default(), events };
    let claimed = if hook.is_invalid() { Err(Error::from(ERROR_INVALID_WINDOW_HANDLE)) } else { state.claim() };
    if let Err(e) = claimed {
        state.release();
        // SAFETY: both were made on this thread; a null hook is refused.
        unsafe {
            _ = UnhookWinEvent(hook);
            _ = DestroyWindow(ours);
        }
        return Err(e);
    }
    STATE.set(Some(state));
    Ok((ours, hook))
}

extern "system" fn window_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Everything a program can mean for a taskband. Window management messages concern only our
    // window, and registered ones (0xC000 up) are broadcasts Explorer receives by itself.
    if !(WM_USER..0xC000).contains(&msg) && msg != WM_COPYDATA {
        // SAFETY: default handling for our own window.
        return unsafe { DefWindowProcW(h, msg, wp, lp) };
    }
    // Read before forwarding: the sender's icon is only sure to live while it waits.
    let target = with_state(|s| {
        s.receive(msg, wp, lp);
        s.forward_target()
    });
    let Some(Some(band)) = target else { return LRESULT(0) };
    let mut result = 0usize;
    // SAFETY: the sender's values passed on unread; Windows copies WM_COPYDATA's block again.
    // `result` outlives the call.
    unsafe { SendMessageTimeoutW(band, msg, wp, lp, SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT, FORWARD_TIMEOUT_MS, Some(&mut result)) };
    LRESULT(result as isize)
}

extern "system" fn on_destroy(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == OBJID_WINDOW.0 && child == 0 {
        with_state(|s| {
            if let Some(window) = decode::handle(h.0 as isize).filter(|&w| s.decoder.forget(w)) {
                _ = s.events.send(Event::Closed { window });
            }
        });
    }
}

/// Tells application windows their taskbar button was made, as Explorer does when it restarts:
/// those that follow the documentation then set their progress and badge again.
fn nudge() {
    extern "system" fn each(h: HWND, msg: LPARAM) -> BOOL {
        // SAFETY: plain reads of a window that may be gone, and a send that does not wait.
        unsafe {
            let style = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
            if IsWindowVisible(h).as_bool() && style & WS_EX_TOOLWINDOW.0 == 0 && (!owned || style & WS_EX_APPWINDOW.0 != 0) {
                _ = SendNotifyMessageW(h, msg.0 as u32, WPARAM(0), LPARAM(0));
            }
        }
        true.into()
    }
    // SAFETY: a static string and callback; the callback runs only during the call.
    unsafe {
        let msg = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
        if msg != 0 {
            _ = EnumWindows(Some(each), LPARAM(msg as isize));
        }
    }
}

fn read_icon(icon: HICON) -> Option<BgraImage> {
    let mut info = ICONINFO::default();
    // SAFETY: `info` outlives the call; a bad handle makes it fail.
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let color = read_bitmap(info.hbmColor);
    let mask = read_bitmap(info.hbmMask);
    // SAFETY: GetIconInfo made these copies for us; a null one is refused.
    unsafe {
        _ = DeleteObject(info.hbmColor.into());
        _ = DeleteObject(info.hbmMask.into());
    }
    let mut image = color?;
    // Old icons have no alpha: white in the mask is see-through.
    if image.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        let mask = mask.filter(|m| (m.width, m.height) == (image.width, image.height));
        for (i, p) in image.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p[3] = if mask.as_ref().is_some_and(|m| m.pixels[i * 4] != 0) { 0 } else { 255 };
        }
    }
    Some(image)
}

fn read_bitmap(bitmap: HBITMAP) -> Option<BgraImage> {
    if bitmap.is_invalid() {
        return None;
    }
    let mut size = BITMAP::default();
    // SAFETY: the buffer is a BITMAP of the size given.
    unsafe { GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut size).cast())) };
    let (width, height) = (size.bmWidth, size.bmHeight);
    if !(1..=MAX_ICON).contains(&width) || !(1..=MAX_ICON).contains(&height) {
        return None;
    }
    let mut format = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top-down
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: `pixels` holds exactly `height` rows of `width` 32-bit pixels, as `format` says; the
    // screen DC is released on the same thread.
    let rows = unsafe {
        let dc = GetDC(None);
        let rows = GetDIBits(dc, bitmap, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &mut format, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        rows
    };
    (rows == height).then_some(BgraImage { width: width as u32, height: height as u32, pixels })
}
