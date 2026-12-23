//! What the three programs share: JSON lines, `key=value` options, and a message loop fed by
//! stdin that always ends (on EOF, on `quit`, or when the maximum lifetime runs out).
//!
//! On real Windows the programs run without run.sh: start each in its own terminal and type
//! commands. Use `test-app` and `probe` with Explorer's own taskbar. `fake-shell` is for Wine:
//! on Windows it goes in front of Explorer's tray and takes other programs' icons, which only
//! come back when Explorer restarts. `probe hide` and `probe autohide on` change the real
//! taskbar; undo them with `probe show class=Shell_TrayWnd` and `probe autohide off`.

use std::io::BufRead;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Exit code when the maximum lifetime ran out (EOF and `quit` exit 0).
pub const EXIT_LIFETIME: i32 = 3;
const DEFAULT_LIFE_SECS: u64 = 120;

/// A JSON string literal.
pub fn js(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => o.extend(['\\', c]),
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o + "\""
}

/// Prints one JSON line: `event`, then `rest` (`"key":value,...`, may be empty).
pub fn log(event: &str, rest: &str) {
    let sep = if rest.is_empty() { "" } else { "," };
    println!("{{\"event\":{}{sep}{rest}}}", js(event));
}

/// Logs a command's outcome.
pub fn done(cmd: &str, r: Result<()>) {
    match r {
        Ok(()) => log("done", &format!("\"cmd\":{}", js(cmd))),
        Err(e) => log("failed", &format!("\"cmd\":{},\"hresult\":\"{:#010x}\",\"error\":{}", js(cmd), e.code().0, js(&e.message()))),
    }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// The values given for `--name value`, in order. Exits 2 when a value is missing.
pub fn options(name: &str) -> Vec<String> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().enumerate().filter(|(_, a)| *a == name);
    at.map(|(i, _)| args.get(i + 1).cloned().unwrap_or_else(|| usage(&format!("{name} needs a value")))).collect()
}

/// A numeric option, or `default`.
pub fn number(name: &str, default: u64) -> u64 {
    match options(name).last() {
        Some(v) => v.parse().unwrap_or_else(|_| usage(&format!("{name}: not a number: {v}"))),
        None => default,
    }
}

pub fn usage(why: &str) -> ! {
    log("usage", &format!("\"error\":{}", js(why)));
    std::process::exit(2)
}

/// Ends the process after `--life` seconds, whatever its other threads are doing.
pub fn limit_life() {
    let secs = number("--life", DEFAULT_LIFE_SECS);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(secs));
        log("lifetime_over", "");
        std::process::exit(EXIT_LIFETIME);
    });
}

/// Calls `f` for each line of stdin until EOF or `quit`.
pub fn each_line(mut f: impl FnMut(String)) {
    for line in std::io::stdin().lock().split(b'\n').map_while(|l| l.ok()) {
        let line = String::from_utf8_lossy(&line).trim().to_string();
        match line.as_str() {
            "" => {}
            "quit" => return,
            _ => f(line),
        }
    }
}

pub fn register_class(name: PCWSTR, proc: WNDPROC) {
    // SAFETY: a class with a static name and procedure.
    unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: proc,
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: name,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(6 as _), // COLOR_WINDOW + 1
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            panic!("RegisterClassW: {}", Error::from_thread());
        }
    }
}

/// Runs the message loop on this thread, handing it each stdin line.
pub fn run(mut command: impl FnMut(&str)) {
    limit_life();
    let mut msg = MSG::default();
    // SAFETY: the pointer in WM_APP is a Box this process leaked for this one message. Only
    // thread messages (no window) are read as such, so other programs' WM_APP is not.
    unsafe {
        let _ = PeekMessageW(&mut msg, None, WM_USER, WM_USER, PM_NOREMOVE); // makes the queue
        let main = GetCurrentThreadId();
        std::thread::spawn(move || {
            each_line(|l| {
                let p = Box::into_raw(Box::new(l));
                let _ = PostThreadMessageW(main, WM_APP, WPARAM(p as usize), LPARAM(0));
            });
            let _ = PostThreadMessageW(main, WM_QUIT, WPARAM(0), LPARAM(0));
        });
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            if msg.hwnd.is_invalid() && msg.message == WM_APP {
                command(&Box::from_raw(msg.wParam.0 as *mut String));
            } else {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    log("exit", "");
}
