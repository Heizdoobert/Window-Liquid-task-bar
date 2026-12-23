//! Stands in for ordinary programs.
//!
//! Options: `--title TEXT` (repeat for more windows; default one, "Test window"),
//! `--aumid ID` (AppUserModelID, for the process and each window), `--life SECS`.
//! Commands on stdin (N counts windows from 0, in opening order; closing one keeps the others' N):
//! `open TEXT`, `close N`, `title N TEXT`, `flash N`, `minimise N`, `fullscreen N`, `restore N`
//! (from minimised or fullscreen), `icon-add TIP`, `icon-change TIP`, `icon-remove`,
//! `progress N 0-100|off|busy|error|paused`, `overlay N on|off`, `quit`.
//! Events: opened, ready, closed, icon_message, taskbar_created, taskbar_button_created, done,
//! failed, exit.

use liquid_harness::*;
use std::cell::Cell;
use std::mem::{ManuallyDrop, size_of};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const CLASS: PCWSTR = w!("LiquidHarnessApp");
const ICON_MESSAGE: u32 = WM_USER + 1;
const ICON_ID: u32 = 7;

thread_local! {
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static BUTTON_CREATED: Cell<u32> = const { Cell::new(0) };
}

fn bad(why: &str) -> Error {
    Error::new(E_INVALIDARG, why)
}

extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let hwnd = format!("\"hwnd\":{}", h.0 as usize);
    match msg {
        ICON_MESSAGE => {
            let mouse = match l.0 as u32 & 0xffff {
                WM_MOUSEMOVE => "move",
                WM_LBUTTONDOWN => "left_down",
                WM_LBUTTONUP => "left_up",
                WM_LBUTTONDBLCLK => "left_double",
                WM_RBUTTONDOWN => "right_down",
                WM_RBUTTONUP => "right_up",
                WM_CONTEXTMENU => "context_menu",
                _ => "other",
            };
            log("icon_message", &format!("\"mouse\":\"{mouse}\",\"wparam\":{},\"lparam\":{}", w.0, l.0));
        }
        WM_DESTROY => log("closed", &hwnd),
        _ if msg != 0 && msg == TASKBAR_CREATED.get() => log("taskbar_created", &hwnd),
        _ if msg != 0 && msg == BUTTON_CREATED.get() => log("taskbar_button_created", &hwnd),
        _ => {}
    }
    // SAFETY: default handling for our own window.
    unsafe { DefWindowProcW(h, msg, w, l) }
}

struct App {
    /// Every window ever opened, so that numbers stay the same after a close.
    windows: Vec<HWND>,
    aumid: Option<String>,
    /// The window that owns the notification icon, while there is one.
    icon: Option<HWND>,
}

impl App {
    fn open(&mut self, title: &str) -> Result<()> {
        let n = self.windows.len() as i32;
        let t = wide(title);
        // SAFETY: plain window creation; the title outlives the call.
        let h = unsafe {
            let h = CreateWindowExW(WS_EX_APPWINDOW, CLASS, PCWSTR(t.as_ptr()), WS_OVERLAPPEDWINDOW, 80 + n * 40, 80 + n * 40, 480, 320, None, None, None, None)?;
            if let Some(id) = &self.aumid {
                done("aumid-window", set_aumid(h, id));
            }
            let _ = ShowWindow(h, SW_SHOW);
            h
        };
        self.windows.push(h);
        log("opened", &format!("\"n\":{n},\"hwnd\":{},\"title\":{}", h.0 as usize, js(title)));
        Ok(())
    }

    fn icon(&mut self, what: NOTIFY_ICON_MESSAGE, tip: &str) -> Result<()> {
        // SAFETY: a plain check of our own handles, and a struct of the size it is given.
        unsafe {
            let live = || self.windows.iter().copied().find(|h| IsWindow(Some(*h)).as_bool());
            let owner = self.icon.or_else(live).ok_or_else(|| bad("no window is open"))?;
            let mut d = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: owner,
                uID: ICON_ID,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: ICON_MESSAGE,
                hIcon: LoadIconW(None, if what == NIM_ADD { IDI_APPLICATION } else { IDI_WARNING })?,
                ..Default::default()
            };
            // The last place stays 0.
            for (to, c) in d.szTip[..127].iter_mut().zip(tip.encode_utf16()) {
                *to = c;
            }
            if !Shell_NotifyIconW(what, &d).as_bool() {
                return Err(Error::new(E_FAIL, "Shell_NotifyIcon returned FALSE"));
            }
            self.icon = (what != NIM_DELETE).then_some(owner);
        }
        Ok(())
    }

    fn command(&mut self, line: &str) -> Result<()> {
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        match cmd {
            "open" => return self.open(rest),
            "icon-add" => return self.icon(NIM_ADD, rest),
            "icon-change" => return self.icon(NIM_MODIFY, rest),
            "icon-remove" => return self.icon(NIM_DELETE, ""),
            _ => {}
        }
        let (n, arg) = rest.split_once(' ').unwrap_or((rest, ""));
        let h = *n.parse().ok().and_then(|n: usize| self.windows.get(n)).ok_or_else(|| bad("unknown command or window number"))?;
        // SAFETY: calls on our own window; a closed one makes them fail, not misbehave.
        unsafe {
            if !IsWindow(Some(h)).as_bool() {
                return Err(bad("that window is closed"));
            }
            match cmd {
                "close" => DestroyWindow(h),
                "title" => SetWindowTextW(h, PCWSTR(wide(arg).as_ptr())),
                "flash" => {
                    let f = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: h, dwFlags: FLASHW_ALL, uCount: 3, dwTimeout: 100 };
                    let _ = FlashWindowEx(&f); // gives the earlier state, not success
                    Ok(())
                }
                "minimise" => {
                    let _ = ShowWindow(h, SW_MINIMIZE);
                    Ok(())
                }
                "fullscreen" => {
                    SetWindowLongPtrW(h, GWL_STYLE, (WS_POPUP | WS_VISIBLE).0 as isize);
                    SetWindowPos(h, Some(HWND_TOP), 0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), SWP_FRAMECHANGED)
                }
                "restore" if IsIconic(h).as_bool() => {
                    let _ = ShowWindow(h, SW_RESTORE);
                    Ok(())
                }
                "restore" => {
                    SetWindowLongPtrW(h, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE).0 as isize);
                    SetWindowPos(h, None, 80, 80, 480, 320, SWP_FRAMECHANGED | SWP_NOZORDER)
                }
                "progress" | "overlay" => {
                    let bar: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
                    bar.HrInit()?;
                    match (cmd, arg) {
                        ("overlay", "on") => bar.SetOverlayIcon(h, LoadIconW(None, IDI_WARNING)?, w!("harness overlay")),
                        ("overlay", "off") => bar.SetOverlayIcon(h, HICON::default(), None),
                        ("progress", "off") => bar.SetProgressState(h, TBPF_NOPROGRESS),
                        ("progress", "busy") => bar.SetProgressState(h, TBPF_INDETERMINATE),
                        ("progress", "error") => bar.SetProgressState(h, TBPF_ERROR),
                        ("progress", "paused") => bar.SetProgressState(h, TBPF_PAUSED),
                        ("progress", v) => bar.SetProgressValue(h, v.parse().ok().filter(|v| *v <= 100).ok_or_else(|| bad("progress N 0-100|off|busy|error|paused"))?, 100),
                        _ => Err(bad("overlay N on|off")),
                    }
                }
                _ => Err(bad("unknown command")),
            }
        }
    }
}

/// Sets the window's own AppUserModelID, which is what a taskbar in another process can read.
fn set_aumid(h: HWND, id: &str) -> Result<()> {
    let mut id = wide(id);
    let v = PROPVARIANT_0_0 { vt: VT_LPWSTR, Anonymous: PROPVARIANT_0_0_0 { pwszVal: PWSTR(id.as_mut_ptr()) }, ..Default::default() };
    let v = PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: ManuallyDrop::new(v) } };
    // SAFETY: SetValue copies the string, which outlives the call.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h)?;
        store.SetValue(&PKEY_AppUserModel_ID, &v)?;
        store.Commit()
    }
}

fn main() {
    let mut app = App { windows: Vec::new(), aumid: options("--aumid").pop(), icon: None };
    // SAFETY: process start-up calls with static or outliving strings.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        BUTTON_CREATED.set(RegisterWindowMessageW(w!("TaskbarButtonCreated")));
        if let Some(id) = &app.aumid {
            done("aumid-process", SetCurrentProcessExplicitAppUserModelID(PCWSTR(wide(id).as_ptr())));
        }
    }
    register_class(CLASS, Some(proc));
    let mut titles = options("--title");
    if titles.is_empty() {
        titles.push("Test window".into());
    }
    for t in &titles {
        if let Err(e) = app.open(t) {
            done("open", Err(e));
            std::process::exit(1);
        }
    }
    log("ready", &format!("\"pid\":{}", std::process::id()));
    run(|line| {
        let r = app.command(line);
        done(line, r);
    });
    if app.icon.is_some() {
        let _ = app.icon(NIM_DELETE, "");
    }
}
