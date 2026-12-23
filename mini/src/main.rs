//! liquid-mini: the official YouTube Music page in a small window above the dock. Closing the
//! window hides it and the music goes on; the tray icon's Quit ends it.
//!
//! Flags: `--quit` ends the running copy. `--qa` uses a temporary data folder, its own
//! instance name and a local page with a silent clip, and logs to `liquid-mini-qa/qa.log`
//! in the temporary folder (on Linux, in `XDG_RUNTIME_DIR` when there is one).

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(any(windows, target_os = "linux"))]
#[cfg_attr(target_os = "linux", path = "platform_linux.rs")]
mod platform;
#[cfg(any(windows, target_os = "linux"))]
mod window;

#[cfg(any(windows, target_os = "linux"))]
fn main() {
    let flag = |name: &str| std::env::args().skip(1).any(|a| a == name);
    let ask = if flag("--quit") { platform::Ask::Quit } else { platform::Ask::Show };
    if let Err(e) = window::run(flag("--qa"), ask) {
        platform::error_box(&format!("YouTube Music could not start.\n\n{e}"));
        std::process::exit(1);
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn main() {
    eprintln!("liquid-mini runs on Windows and Linux only");
    std::process::exit(1);
}
