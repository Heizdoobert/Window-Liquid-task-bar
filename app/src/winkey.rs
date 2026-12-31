//! The keyboard. A low-level keyboard hook on its own thread; `keys.rs` decides, with tests:
//!
//! - Win, Win+S and Ctrl+Esc are Windows' own Start and search. With `set_own_launcher(true)`
//!   they open Glassbar's launcher instead: just before the key-up of Win passes, the hook
//!   sends an unassigned key (0xE8), so Windows sees "Win + something" and keeps the Start menu
//!   shut (the way AutoHotkey masks it).
//! - Win + a number, alone or with Shift, Ctrl, Alt or Ctrl+Shift, is for that dock button; Win+T
//!   and Win+B move the keyboard to the dock. They never reach Windows, whose hidden taskbar
//!   would act on them.
//! - Win+A and Win+N are Windows' own quick settings and calendar. With `set_panels(true)` they
//!   open Glassbar's panels instead.
//! - Esc alone, while a panel or menu is open, closes it and goes no further: those windows never
//!   take the keyboard, so it would reach the program behind.
//! - Ctrl+Alt+Shift+R (the left Alt) gives Windows' taskbar back and quits, without the UI thread. It is a
//!   registered hotkey as well, in case Windows dropped the hook.
//! - Every other key passes through untouched, and none is ever recorded.
//!
//! The hook only posts messages to the UI thread: it must answer Windows within a few hundred
//! milliseconds, whatever the UI is doing. Input Glassbar sends itself (`GLASSBAR_MARK`) passes
//! untouched. Windows does not call the hook for keys going to a program run as administrator;
//! there the Start menu opens, and `startwatch` puts the launcher in its place when it is on, and
//! Esc closes no panel.

use crate::keys::{Action, Keys, Mods};
use crate::messages::{WM_DOCKFOCUS, WM_ESCAPE, WM_PANELS, WM_REARM, WM_WINKEY, WM_WINNUM};
use crate::platform::GLASSBAR_MARK;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Win+T: the first (or next) button.
pub const FOCUS_BUTTONS: usize = 0;
/// Win+Shift+T: the last (or previous) button.
pub const FOCUS_BUTTONS_BACK: usize = 1;
/// Win+B: the tray.
pub const FOCUS_TRAY: usize = 2;

const MASK_KEY: u16 = 0xE8;

static TARGET: AtomicIsize = AtomicIsize::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
static OWN_LAUNCHER: AtomicBool = AtomicBool::new(false);
static PANELS: AtomicBool = AtomicBool::new(false);
static STICKY: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// The hook runs on one thread only.
    static KEYS: Cell<Keys> = const { Cell::new(Keys::NEW) };
}

/// Whether Win, Win+S and Ctrl+Esc open Glassbar's launcher rather than Windows' Start and
/// search. Off until set.
pub fn set_own_launcher(on: bool) {
    OWN_LAUNCHER.store(on, Ordering::SeqCst);
}

pub fn own_launcher() -> bool {
    OWN_LAUNCHER.load(Ordering::SeqCst)
}

/// Whether Win+A and Win+N open Glassbar's panels rather than Windows'. Off until set.
pub fn set_panels(on: bool) {
    PANELS.store(on, Ordering::SeqCst);
}

/// Whether a panel or menu that stays until put away is open: then plain Esc is for it. The UI
/// thread says so after every message; the hook takes it back when it takes an Esc, so a UI
/// thread that hangs costs the other programs one Esc at most.
pub fn set_sticky(on: bool) {
    STICKY.store(on, Ordering::SeqCst);
}

fn post(msg: u32, w: usize) {
    crate::post(TARGET.load(Ordering::SeqCst), msg, w);
}

fn mask() {
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(MASK_KEY), wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: GLASSBAR_MARK } },
    };
    // SAFETY: the array lives on the stack for the call.
    unsafe {
        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
    }
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && l.0 != 0 {
        // SAFETY: for HC_ACTION, lParam points at the event's KBDLLHOOKSTRUCT.
        let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
        if k.dwExtraInfo != GLASSBAR_MARK {
            let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            // SAFETY: a plain read of the key state.
            let held = |v: VIRTUAL_KEY| unsafe { GetAsyncKeyState(v.0 as i32) } < 0;
            let mods = || Mods { shift: held(VK_SHIFT), ctrl: held(VK_CONTROL), alt: held(VK_MENU), right_alt: held(VK_RMENU), win: held(VK_LWIN) || held(VK_RWIN) };
            let mut keys = KEYS.get();
            let action = keys.decide(k.vkCode as u16, down, k.time, own_launcher(), PANELS.load(Ordering::SeqCst), STICKY.load(Ordering::SeqCst), mods);
            KEYS.set(keys);
            match action {
                Action::Pass => {}
                Action::Mask { launcher } => {
                    mask();
                    if launcher {
                        post(WM_WINKEY, 0);
                    }
                }
                taken => {
                    match taken {
                        Action::Launcher => post(WM_WINKEY, 0),
                        Action::Number(n, what) => post(WM_WINNUM, what.encode(n)),
                        Action::FocusButtons { back } => post(WM_DOCKFOCUS, if back { FOCUS_BUTTONS_BACK } else { FOCUS_BUTTONS }),
                        Action::FocusTray => post(WM_DOCKFOCUS, FOCUS_TRAY),
                        Action::Panel { calendar } => post(WM_PANELS, usize::from(calendar)),
                        Action::Panic => crate::taskbar::panic_restore(TARGET.load(Ordering::SeqCst)),
                        Action::ClosePanel => {
                            set_sticky(false);
                            post(WM_ESCAPE, 0);
                        }
                        Action::Pass | Action::Mask { .. } | Action::Drop => {}
                    }
                    return LRESULT(1);
                }
            }
        }
    }
    // SAFETY: hands the event to the next hook, as every hook must.
    unsafe { CallNextHookEx(None, code, w, l) }
}

/// Starts the hook's thread; it posts to `target`. The panic hotkey works from here on.
pub fn start(target: isize) -> Option<std::thread::JoinHandle<()>> {
    TARGET.store(target, Ordering::SeqCst);
    std::thread::Builder::new()
        .name("winkey".into())
        .spawn(|| {
            // SAFETY: the hook lives on this thread, which pumps messages until told to quit,
            // then removes it.
            unsafe {
                THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
                let module = GetModuleHandleW(None).ok().map(|m| HINSTANCE(m.0));
                // Windows drops a hook that answers late, so its thread goes ahead of others.
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                if RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, u32::from(b'R')).is_err() {
                    crate::log("winkey: another program has Ctrl+Alt+Shift+R; only the keyboard hook sees it");
                }
                let set = || {
                    let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), module, 0);
                    if h.is_err() {
                        crate::log("winkey: the keyboard hook could not be set");
                    }
                    h.ok()
                };
                let mut h = set();
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    match msg.message {
                        WM_REARM => {
                            if let Some(old) = h.take() {
                                let _ = UnhookWindowsHookEx(old);
                            }
                            KEYS.set(Keys::NEW);
                            h = set();
                        }
                        // Not for AltGr+Shift+R, which types a character on some layouts.
                        WM_HOTKEY if GetAsyncKeyState(VK_RMENU.0 as i32) >= 0 => crate::taskbar::panic_restore(TARGET.load(Ordering::SeqCst)),
                        _ => {
                            let _ = TranslateMessage(&msg);
                            DispatchMessageW(&msg);
                        }
                    }
                }
                if let Some(h) = h {
                    let _ = UnhookWindowsHookEx(h);
                }
            }
        })
        .ok()
}

/// Sets the hook again: Windows removes one that answered too late without saying so.
pub fn rearm() {
    let id = THREAD.load(Ordering::SeqCst);
    if id != 0 {
        // SAFETY: posting to the hook's own thread.
        unsafe {
            let _ = PostThreadMessageW(id, WM_REARM, WPARAM(0), LPARAM(0));
        }
    }
}

/// Ends the hook's thread.
pub fn stop() {
    let id = THREAD.load(Ordering::SeqCst);
    if id != 0 {
        // SAFETY: posting to the hook's own thread.
        unsafe {
            let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}
