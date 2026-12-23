//! Stands in for Explorer's taskbar.
//!
//! Options: `--secondary N` (Shell_SecondaryTrayWnd windows, default 1), `--life SECS`.
//! Commands on stdin: `show`, `hide`, `raise` (above every other tray window), `restart`
//! (new windows, shown, then TaskbarCreated broadcast, as when Explorer restarts),
//! `icon-click left|right` (sends the last icon's owner its mouse messages), `quit`.
//! Events: ready, shown, hidden, copydata, shellhook, clicked, done, failed, exit.

use liquid_harness::*;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const PRIMARY: PCWSTR = w!("Shell_TrayWnd");
const SECONDARY: PCWSTR = w!("Shell_SecondaryTrayWnd");
const HEIGHT: i32 = 48;

/// Who added the last icon: its window, id and callback message.
#[derive(Clone, Copy)]
struct Icon {
    owner: u32,
    id: u32,
    callback: u32,
}

thread_local! {
    static ICON: Cell<Option<Icon>> = const { Cell::new(None) };
    static SHELLHOOK: Cell<u32> = const { Cell::new(0) };
    static WINDOWS: RefCell<Vec<HWND>> = const { RefCell::new(Vec::new()) };
}

fn class_name(h: HWND) -> String {
    let mut b = [0u16; 64];
    // SAFETY: a buffer with its length.
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

/// Reads Shell_NotifyIcon's bytes in Windows' layout or in Wine's. Gives the layout's name,
/// the NIM_ message, and the icon.
fn parse(data_id: usize, b: &[u8]) -> Option<(&'static str, u32, Icon)> {
    let u = |i: usize| b.get(i * 4..i * 4 + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    if data_id == 1 && u(0)? == 0x3475_3423 {
        // signature, NIM_, then NOTIFYICONDATA32: cbSize, hWnd, uID, uFlags, uCallbackMessage
        return Some(("windows", u(1)?, Icon { owner: u(3)?, id: u(4)?, callback: u(6)? }));
    }
    // Wine: dwData is the NIM_; the bytes start hWnd, uID, uFlags, uCallbackMessage
    (data_id <= 4 && b.len() > 256).then_some(("wine", data_id as u32, Icon { owner: u(0)?, id: u(1)?, callback: u(3)? }))
}

fn on_copydata(h: HWND, from: usize, cds: &COPYDATASTRUCT) -> bool {
    let bytes = if cds.lpData.is_null() {
        &[][..]
    } else {
        // SAFETY: the sender's bytes, valid while the message is handled.
        unsafe { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) }
    };
    let head: String = bytes.iter().take(32).map(|b| format!("{b:02x}")).collect();
    let mut rest = format!("\"class\":{},\"from\":{from},\"dwData\":{},\"cbData\":{},\"head\":\"{head}\"", js(&class_name(h)), cds.dwData, cds.cbData);
    let icon = parse(cds.dwData, bytes);
    if let Some((layout, nim, i)) = icon {
        rest += &format!(",\"layout\":\"{layout}\",\"nim\":{nim},\"icon_owner\":{},\"icon_id\":{},\"callback\":{}", i.owner, i.id, i.callback);
        match nim {
            0 => ICON.set(Some(i)),
            2 => ICON.set(None),
            _ => {}
        }
    }
    log("copydata", &rest);
    icon.is_some()
}

extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: each lParam is the struct its message documents, valid while it is handled.
    unsafe {
        match msg {
            WM_WINDOWPOSCHANGED => {
                // Sent for ShowWindow and for SetWindowPos alike, unlike WM_SHOWWINDOW.
                let f = (*(l.0 as *const WINDOWPOS)).flags;
                let what = [(SWP_SHOWWINDOW, "shown"), (SWP_HIDEWINDOW, "hidden")];
                for (_, event) in what.iter().filter(|(bit, _)| f.contains(*bit)) {
                    log(event, &format!("\"class\":{},\"hwnd\":{}", js(&class_name(h)), h.0 as usize));
                }
            }
            WM_COPYDATA if l.0 != 0 => return LRESULT(on_copydata(h, w.0, &*(l.0 as *const COPYDATASTRUCT)) as isize),
            _ if msg != 0 && msg == SHELLHOOK.get() => log("shellhook", &format!("\"code\":{},\"hwnd\":{}", w.0, l.0)),
            _ => {}
        }
        DefWindowProcW(h, msg, w, l)
    }
}

fn open(secondary: u64) -> Result<()> {
    // SAFETY: plain window creation, on this thread.
    unsafe {
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let mut all = Vec::new();
        for i in 0..=secondary as i32 {
            let class = if i == 0 { PRIMARY } else { SECONDARY };
            // Wine has one screen here: the other screens' bars are stacked above the main one.
            let y = sh - HEIGHT * (i + 1);
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE;
            let h = CreateWindowExW(ex, class, None, WS_POPUP | WS_CLIPCHILDREN, 0, y, sw, HEIGHT, None, None, None, None)?;
            all.push(h);
        }
        for h in &all {
            let _ = ShowWindow(*h, SW_SHOWNOACTIVATE);
        }
        SHELLHOOK.set(RegisterWindowMessageW(w!("SHELLHOOK")));
        let hook = RegisterShellHookWindow(all[0]).as_bool();
        let hwnds: Vec<String> = all.iter().map(|h| (h.0 as usize).to_string()).collect();
        WINDOWS.set(all);
        raise()?;
        log("ready", &format!("\"pid\":{},\"hwnds\":[{}],\"shell_hook\":{hook}", std::process::id(), hwnds.join(",")));
    }
    Ok(())
}

fn each(f: impl Fn(HWND) -> Result<()>) -> Result<()> {
    // Copied first: `f` runs the window procedure.
    WINDOWS.with_borrow(|w| w.clone()).into_iter().try_for_each(f)
}

fn raise() -> Result<()> {
    // SAFETY: changes our own windows' z-order.
    each(|h| unsafe { SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) })
}

fn show(how: SHOW_WINDOW_CMD) -> Result<()> {
    // SAFETY: our own windows.
    each(|h| {
        let _ = unsafe { ShowWindow(h, how) };
        Ok(())
    })
}

fn restart(secondary: u64) -> Result<()> {
    // SAFETY: our own windows; a registered message broadcast without waiting.
    unsafe {
        each(|h| DestroyWindow(h))?;
        ICON.set(None);
        open(secondary)?;
        SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0))
    }
}

fn click(button: &str) -> Result<()> {
    let (down, up) = match button {
        "left" => (WM_LBUTTONDOWN, WM_LBUTTONUP),
        "right" => (WM_RBUTTONDOWN, WM_RBUTTONUP),
        _ => return Err(Error::new(E_INVALIDARG, "icon-click left|right")),
    };
    let i = ICON.get().ok_or_else(|| Error::new(E_FAIL, "no icon was added"))?;
    // ponytail: version 0 callbacks only (wParam = id, lParam = mouse message); add the
    // NOTIFYICON_VERSION_4 form when a scenario needs it.
    for m in [down, up] {
        // SAFETY: posts plain numbers to the window that asked for them.
        unsafe { PostMessageW(Some(HWND(i.owner as usize as *mut _)), i.callback, WPARAM(i.id as usize), LPARAM(m as isize))? };
    }
    log("clicked", &format!("\"icon_id\":{}", i.id));
    Ok(())
}

fn main() {
    let secondary = number("--secondary", 1);
    register_class(PRIMARY, Some(proc));
    register_class(SECONDARY, Some(proc));
    if let Err(e) = open(secondary) {
        done("open", Err(e));
        std::process::exit(1);
    }
    run(|line| {
        let (cmd, arg) = line.split_once(' ').unwrap_or((line, ""));
        let r = match cmd {
            "show" => show(SW_SHOWNOACTIVATE),
            "hide" => show(SW_HIDE),
            "raise" => raise(),
            "restart" => restart(secondary),
            "icon-click" => click(arg),
            _ => Err(Error::new(E_INVALIDARG, "unknown command")),
        };
        done(line, r);
    });
}
