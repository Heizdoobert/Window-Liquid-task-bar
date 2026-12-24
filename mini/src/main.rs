//! liquid-mini: the official YouTube Music page in a small window above the dock. Closing the
//! window hides it and the music goes on; the tray icon's Quit ends it.
//!
//! Flags: `--quit` ends the running copy. On Linux, `--background` starts with the window
//! hidden, and `--search <query>` and `--play <id>` ask the running copy without showing it. `--qa` uses a temporary data folder, its own
//! instance name and a local page with a silent clip, and logs to `liquid-mini-qa/qa.log`
//! in the temporary folder (on Linux, in `XDG_RUNTIME_DIR` when there is one).

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "linux"))]
#[cfg_attr(target_os = "linux", path = "platform_linux.rs")]
mod platform;
#[cfg(any(windows, target_os = "linux"))]
mod window;
#[cfg(target_os = "linux")]
use liquid_mini::search::Request;

#[cfg(any(windows, target_os = "linux"))]
fn main() {
    #[cfg_attr(windows, allow(unused_mut))]
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    // Taken out first: a query such as `--quit` is not a flag.
    #[cfg(target_os = "linux")]
    let request = take_request(&mut args);
    let flag = |name: &str| args.iter().any(|a| a == name);
    #[cfg(target_os = "linux")]
    if let Some(request) = request {
        match platform::request(flag("--qa"), &request) {
            Ok(line) => {
                if !line.is_empty() {
                    println!("{line}");
                }
                return;
            }
            Err(e) => {
                eprintln!("liquid-mini: {e}");
                std::process::exit(1);
            }
        }
    }
    let ask = if flag("--quit") { platform::Ask::Quit } else { platform::Ask::Show };
    #[cfg(target_os = "linux")]
    let ask = if !flag("--quit") && flag("--background") { platform::Ask::Background } else { ask };
    #[cfg(target_os = "linux")]
    let quiet = matches!(ask, platform::Ask::Background);
    #[cfg(windows)]
    let quiet = false;
    if let Err(e) = window::run(flag("--qa"), ask) {
        let text = format!("YouTube Music could not start.\n\n{e}");
        // A background start shows no window, not even this one.
        if quiet {
            eprintln!("liquid-mini: {text}");
        } else {
            platform::error_box(&text);
        }
        std::process::exit(1);
    }
}

/// `--search <query>` or `--play <id>`, removed from `args`. A missing or unreadable value
/// stays empty, which `platform::request` refuses.
#[cfg(target_os = "linux")]
fn take_request(args: &mut Vec<std::ffi::OsString>) -> Option<Request> {
    let at = args.iter().position(|a| a == "--search" || a == "--play")?;
    let search = args[at] == "--search";
    let value = args.drain(at..(at + 2).min(args.len())).nth(1);
    let value = value.and_then(|v| v.into_string().ok()).unwrap_or_default();
    Some(if search { Request::Search(value) } else { Request::Play(value) })
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!("liquid-mini runs on Windows and Linux only");
    std::process::exit(1);
}
