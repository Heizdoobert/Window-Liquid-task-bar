//! Looks at the desktop from another process, as a test's eyes (and hands: `hide`, `show`).
//!
//! One command as arguments (`probe wait 5000 hidden class=Shell_TrayWnd pid=264`; exit code
//! 0, or 1 when it failed or timed out), or many as lines on stdin until EOF (exit code 1 when
//! any failed). In both, FILTER is any of `class=C`, `pid=N`, `hwnd=N`, and `title=TEXT`, which
//! comes last and takes the rest of the line. At most `--life SECS` (default 120), given first.
//!
//! - `snapshot [FILTER]`: windows, front to back, with the work area and app bar state.
//! - `wait MS exists|gone|visible|hidden [FILTER]`: `visible` and `hidden` need at least one
//!   matching window, and every one of them to be so.
//! - `hide FILTER`, `show FILTER`: ShowWindow on the matches, as a taskbar replacement does.
//! - `close FILTER`: posts WM_CLOSE to the matches, which asks a program to quit.
//! - `autohide on|off`: ABM_SETSTATE on the taskbar; prints the state before and after.

use liquid_harness::*;
use std::ffi::c_void;
use std::mem::size_of;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

struct Win {
    hwnd: HWND,
    class: String,
    title: String,
    visible: bool,
    minimised: bool,
    rect: RECT,
    pid: u32,
}

impl Win {
    fn json(&self) -> String {
        let r = self.rect;
        format!(
            "{{\"hwnd\":{},\"class\":{},\"title\":{},\"visible\":{},\"minimised\":{},\"rect\":[{},{},{},{}],\"pid\":{}}}",
            self.hwnd.0 as usize, js(&self.class), js(&self.title), self.visible, self.minimised, r.left, r.top, r.right, r.bottom, self.pid
        )
    }
}

#[derive(Default)]
struct Filter {
    class: Option<String>,
    title: Option<String>,
    pid: Option<u32>,
    hwnd: Option<usize>,
}

impl Filter {
    fn parse(s: &str) -> std::result::Result<Self, String> {
        let mut f = Self::default();
        let s = match s.find("title=") {
            Some(i) => {
                f.title = Some(s[i + 6..].to_string());
                &s[..i]
            }
            None => s,
        };
        for t in s.split_whitespace() {
            match t.split_once('=') {
                Some(("class", v)) => f.class = Some(v.into()),
                Some(("pid", v)) => f.pid = Some(v.parse().map_err(|_| format!("bad {t}"))?),
                Some(("hwnd", v)) => f.hwnd = Some(v.parse().map_err(|_| format!("bad {t}"))?),
                _ => return Err(format!("unknown filter {t}")),
            }
        }
        Ok(f)
    }

    fn windows(&self) -> Vec<Win> {
        let mut all = windows();
        all.retain(|w| {
            self.class.as_ref().is_none_or(|c| *c == w.class)
                && self.title.as_ref().is_none_or(|t| *t == w.title)
                && self.pid.is_none_or(|p| p == w.pid)
                && self.hwnd.is_none_or(|h| h == w.hwnd.0 as usize)
        });
        all
    }
}

/// Every top-level window, front to back.
fn windows() -> Vec<Win> {
    extern "system" fn add(h: HWND, l: LPARAM) -> BOOL {
        let mut class = [0u16; 256];
        let mut title = [0u16; 512];
        let mut rect = RECT::default();
        let mut pid = 0;
        // SAFETY: lParam is the Vec below, alive during EnumWindows. InternalGetWindowText does
        // not send a message, so a hung program cannot hang the probe.
        unsafe {
            let c = GetClassNameW(h, &mut class).max(0) as usize;
            let t = InternalGetWindowText(h, &mut title).max(0) as usize;
            let _ = GetWindowRect(h, &mut rect);
            GetWindowThreadProcessId(h, Some(&mut pid));
            (*(l.0 as *mut Vec<Win>)).push(Win {
                hwnd: h,
                class: String::from_utf16_lossy(&class[..c]),
                title: String::from_utf16_lossy(&title[..t]),
                visible: IsWindowVisible(h).as_bool(),
                minimised: IsIconic(h).as_bool(),
                rect,
                pid,
            });
        }
        true.into()
    }
    let mut out: Vec<Win> = Vec::new();
    // SAFETY: the callback only runs during this call.
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

fn list(w: &[Win]) -> String {
    format!("\"windows\":[{}]", w.iter().map(Win::json).collect::<Vec<_>>().join(","))
}

fn appbar(message: u32, state: u32) -> usize {
    let mut d = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, lParam: LPARAM(state as isize), ..Default::default() };
    // SAFETY: a struct of the size it is given; a missing taskbar leaves hWnd null.
    unsafe {
        d.hWnd = FindWindowExW(None, None, w!("Shell_TrayWnd"), None).unwrap_or_default();
        SHAppBarMessage(message, &mut d)
    }
}

/// Runs one command. `Ok(false)` is a wait that timed out.
fn command(line: &str) -> std::result::Result<bool, String> {
    let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
    match cmd {
        "snapshot" => {
            let w = Filter::parse(rest)?.windows();
            let mut a = RECT::default();
            // SAFETY: SPI_GETWORKAREA fills a RECT.
            let (sw, sh, front) = unsafe {
                SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut a as *mut RECT as *mut c_void), Default::default()).map_err(|e| e.to_string())?;
                (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN), GetForegroundWindow().0 as usize)
            };
            let area = format!("[{},{},{},{}]", a.left, a.top, a.right, a.bottom);
            log("snapshot", &format!("\"screen\":[{sw},{sh}],\"work_area\":{area},\"appbar_state\":{},\"foreground\":{front},{}", appbar(ABM_GETSTATE, 0), list(&w)));
            Ok(true)
        }
        "wait" => {
            let mut p = rest.splitn(3, ' ');
            let ms: u64 = p.next().and_then(|v| v.parse().ok()).ok_or("wait MS CONDITION [FILTER]")?;
            let want = p.next().unwrap_or("");
            let f = Filter::parse(p.next().unwrap_or(""))?;
            let test: fn(&[Win]) -> bool = match want {
                "exists" => |w| !w.is_empty(),
                "gone" => |w| w.is_empty(),
                "visible" => |w| !w.is_empty() && w.iter().all(|w| w.visible),
                "hidden" => |w| !w.is_empty() && w.iter().all(|w| !w.visible),
                _ => return Err(format!("unknown condition {want}")),
            };
            let from = Instant::now();
            loop {
                let w = f.windows();
                let ok = test(&w);
                if ok || from.elapsed() >= Duration::from_millis(ms) {
                    log("wait", &format!("\"ok\":{ok},\"for\":{},\"ms\":{},{}", js(rest), from.elapsed().as_millis(), list(&w)));
                    return Ok(ok);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        "hide" | "show" | "close" => {
            if rest.trim().is_empty() {
                return Err(format!("{cmd} needs a filter"));
            }
            let w = Filter::parse(rest)?.windows();
            for w in &w {
                // SAFETY: another program's window; hiding can be put back the same way.
                unsafe {
                    let _ = match cmd {
                        "close" => PostMessageW(Some(w.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok(),
                        _ => ShowWindow(w.hwnd, if cmd == "hide" { SW_HIDE } else { SW_SHOWNOACTIVATE }).as_bool(),
                    };
                }
            }
            log(cmd, &format!("\"count\":{}", w.len()));
            Ok(!w.is_empty())
        }
        "autohide" => {
            let to = match rest {
                "on" => ABS_AUTOHIDE,
                "off" => ABS_ALWAYSONTOP,
                _ => return Err("autohide on|off".into()),
            };
            let before = appbar(ABM_GETSTATE, 0);
            appbar(ABM_SETSTATE, to);
            log("autohide", &format!("\"asked\":{to},\"before\":{before},\"after\":{}", appbar(ABM_GETSTATE, 0)));
            Ok(true)
        }
        _ => Err("unknown command".into()),
    }
}

fn main() {
    limit_life();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--life") {
        args.drain(..2.min(args.len()));
    }
    let mut ok = true;
    let mut one = |line: &str| {
        ok &= command(line).unwrap_or_else(|e| {
            log("failed", &format!("\"cmd\":{},\"error\":{}", js(line), js(&e)));
            false
        });
    };
    if args.is_empty() {
        each_line(|l| one(&l));
    } else {
        one(&args.join(" "));
    }
    std::process::exit(!ok as i32);
}
