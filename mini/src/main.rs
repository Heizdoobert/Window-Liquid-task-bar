//! liquid-mini: the official YouTube Music page in a small window above the dock. Closing the
//! window hides it and the music goes on; the tray icon's Quit ends it.
//!
//! Flags: `--quit` ends the running copy. `--qa` uses a temporary data folder, its own
//! instance name and a local page with a silent clip, and logs to
//! `%TEMP%\liquid-mini-qa\qa.log`.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod platform;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    let flag = |name: &str| std::env::args().skip(1).any(|a| a == name);
    let ask = if flag("--quit") { platform::Ask::Quit } else { platform::Ask::Show };
    if let Err(e) = window::run(flag("--qa"), ask) {
        platform::error_box(&format!("YouTube Music could not start.\n\n{e}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("liquid-mini runs on Windows only");
    std::process::exit(1);
}
