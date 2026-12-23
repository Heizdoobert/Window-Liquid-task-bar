//! Taskbar badges and progress for a taskbar replacement.
//!
//! Applications call `ITaskbarList3`. Its in-process object finds `Shell_TrayWnd`, reads that
//! window's `TaskbandHWND` property and sends undocumented messages to the window named there.
//! [`Taskband`] puts a window of ours in that property, decodes the messages, and passes every one
//! on to Explorer's own taskband.
//!
//! # Messages
//!
//! | Message | Call | wParam | lParam | Standing |
//! |---|---|---|---|---|
//! | `WM_USER+64` | SetProgressValue | window | 0..=65534 | number: ManagedShell and lumbak; scale: RetroBar and lumbak |
//! | `WM_USER+65` | SetProgressState | window | `TBPFLAG` | ManagedShell and lumbak; flag values are documented by Microsoft |
//! | `WM_USER+79` | SetOverlayIcon (icon) | window | `HICON`, 0 clears | ManagedShell and lumbak |
//! | `WM_USER+85` | SetOverlayIcon (description) | window | shared-memory handle | ManagedShell only; forwarded, not decoded |
//! | `WM_USER+50`, `60`, `67`, `68`, `71`, `72`, `75`..`78`, `80`, `81`, `87` | tabs, fullscreen, thumbnails | | | ManagedShell only; forwarded, not decoded |
//!
//! "Confirmed" here means read in the source of those programs. Nobody publishes a specification,
//! and this crate has not been run against real Explorer. Inferred by us, with no source:
//! - a progress value of 65535 is full, and anything outside 0..=65535 is malformed;
//! - a state that is not exactly one `TBPFLAG` value is malformed;
//! - handles are 32 bits wide, zero- or sign-extended (Microsoft documents this for handles in
//!   general, not for these messages);
//! - `WM_COPYDATA` sent to the taskband is meant for Explorer, so it is forwarded too.
//!
//! # Known limits
//!
//! - An application's `ITaskbarList` looks the taskband up once and keeps it (lumbak's finding).
//!   One that did so before [`Taskband::install`] stays bound to Explorer and may be missed until
//!   it restarts. `install` sends "TaskbarButtonCreated" to application windows, which reaches only
//!   the ones that then make a new `ITaskbarList`.
//! - If the host dies without dropping [`Taskband`] (a crash, or `panic = "abort"`), Explorer's
//!   property keeps naming a dead window. Call [`restore_explorer`] from the next run or a watchdog.
//! - An icon that cannot be read, including a monochrome one, arrives as `Badge::Unreadable`.

#![deny(unsafe_code)]

pub mod decode;
#[cfg(windows)]
#[allow(unsafe_code)]
mod taskband;

pub use decode::Progress;
#[cfg(windows)]
pub use taskband::{Taskband, restore_explorer};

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
