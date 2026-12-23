//! Glassbar: a fast glass dock that replaces the Windows taskbar.
//!
//! One executable, several modes: the dock itself; `Glassbar-Setup-*.exe` (any name with
//! "setup") installs; `--uninstall`, `--restore` (gives Windows' taskbar back), `--guard <pid>`
//! (gives it back if the dock ends without doing so, or starts it again after a crash),
//! `--recover` (at the sign-in after a power loss: gives it back unless the dock is up),
//! `--signin` (a start with Windows: ends quietly if the dock is already up), `--scan <cache>`
//! (the Start menu, in a child process), and for QA runs `--qa` and `--standin <name>` (a made-up program window).

#![windows_subsystem = "windows"]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    glassbar::main()
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Glassbar runs on Windows only.");
}
