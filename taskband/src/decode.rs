//! Decodes taskband messages. No Win32 types, so it runs and is tested anywhere.
//! See the crate documentation for where each message number comes from.

use std::collections::HashMap;

const WM_USER: u32 = 0x0400;
pub const SET_PROGRESS_VALUE: u32 = WM_USER + 64;
pub const SET_PROGRESS_STATE: u32 = WM_USER + 65;
pub const SET_OVERLAY_ICON: u32 = WM_USER + 79;
/// `SetProgressValue`'s completed/total arrives scaled to this.
const PROGRESS_MAX: f32 = 65534.0;

/// Fractions are within 0..=1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Progress {
    #[default]
    None,
    Busy,
    Normal(f32),
    Paused(f32),
    Error(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Progress(Progress),
    /// The sender's icon handle, only sure to live while the message is being handled.
    BadgeSet(isize),
    BadgeCleared,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Update {
    /// The application's window, sign-extended from 32 bits. Compare the low 32 bits.
    pub window: isize,
    pub change: Change,
}

#[derive(Default)]
struct Button {
    progress: Progress,
    /// Kept apart from `progress`, which has no fraction while busy.
    fraction: f32,
    badge: bool,
}

/// Holds each window's state, because value and state arrive in separate messages.
#[derive(Default)]
pub struct Decoder {
    buttons: HashMap<isize, Button>,
}

/// A window or icon handle: 32 significant bits, zero- or sign-extended.
pub fn handle(raw: isize) -> Option<isize> {
    let h = raw as i32 as isize;
    (raw == h || raw == raw as u32 as isize).then_some(h)
}

impl Decoder {
    /// `None`: not a message we read, or a malformed one. State is then unchanged.
    pub fn decode(&mut self, msg: u32, wparam: usize, lparam: isize) -> Option<Update> {
        if !matches!(msg, SET_PROGRESS_VALUE | SET_PROGRESS_STATE | SET_OVERLAY_ICON) {
            return None;
        }
        let window = handle(wparam as isize).filter(|&w| w != 0)?;
        let old = self.buttons.get(&window);
        let mut progress = old.map_or(Progress::None, |b| b.progress);
        let mut fraction = old.map_or(0.0, |b| b.fraction);
        let mut badge = old.is_some_and(|b| b.badge);

        let change = match msg {
            SET_PROGRESS_VALUE => {
                let v = u16::try_from(lparam).ok()?;
                fraction = (f32::from(v) / PROGRESS_MAX).min(1.0);
                // Documented: a value shows as normal unless the state is paused or error.
                progress = match progress {
                    Progress::Paused(_) => Progress::Paused(fraction),
                    Progress::Error(_) => Progress::Error(fraction),
                    _ => Progress::Normal(fraction),
                };
                Change::Progress(progress)
            }
            SET_PROGRESS_STATE => {
                // TBPFLAG.
                progress = match lparam {
                    0 => {
                        fraction = 0.0;
                        Progress::None
                    }
                    1 => Progress::Busy,
                    2 => Progress::Normal(fraction),
                    4 => Progress::Error(fraction),
                    8 => Progress::Paused(fraction),
                    _ => return None,
                };
                Change::Progress(progress)
            }
            _ => {
                let icon = handle(lparam)?;
                badge = icon != 0;
                if badge { Change::BadgeSet(icon) } else { Change::BadgeCleared }
            }
        };

        if progress == Progress::None && !badge {
            self.buttons.remove(&window);
        } else {
            self.buttons.insert(window, Button { progress, fraction, badge });
        }
        Some(Update { window, change })
    }

    /// Drops a destroyed window's state. True if it had progress or a badge.
    pub fn forget(&mut self, window: isize) -> bool {
        handle(window).is_some_and(|w| self.buttons.remove(&w).is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(d: &mut Decoder, msg: u32, l: isize) -> Progress {
        match d.decode(msg, 7, l) {
            Some(Update { window: 7, change: Change::Progress(p) }) => p,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn value_and_state_combine() {
        let mut d = Decoder::default();
        assert_eq!(progress(&mut d, SET_PROGRESS_VALUE, 32767), Progress::Normal(0.5));
        assert_eq!(progress(&mut d, SET_PROGRESS_STATE, 8), Progress::Paused(0.5));
        assert_eq!(progress(&mut d, SET_PROGRESS_VALUE, 65534), Progress::Paused(1.0));
        assert_eq!(progress(&mut d, SET_PROGRESS_STATE, 4), Progress::Error(1.0));
        assert_eq!(progress(&mut d, SET_PROGRESS_VALUE, 0), Progress::Error(0.0));
        assert_eq!(progress(&mut d, SET_PROGRESS_STATE, 1), Progress::Busy);
        assert_eq!(progress(&mut d, SET_PROGRESS_VALUE, 65535), Progress::Normal(1.0));
        assert_eq!(progress(&mut d, SET_PROGRESS_STATE, 0), Progress::None);
        assert!(d.buttons.is_empty());
        assert_eq!(progress(&mut d, SET_PROGRESS_STATE, 2), Progress::Normal(0.0));
    }

    #[test]
    fn badge_is_independent_of_progress() {
        let mut d = Decoder::default();
        let set = d.decode(SET_OVERLAY_ICON, 7, 0x1234).unwrap();
        assert_eq!(set.change, Change::BadgeSet(0x1234));
        progress(&mut d, SET_PROGRESS_STATE, 0);
        assert!(d.buttons[&7].badge);
        assert_eq!(d.decode(SET_OVERLAY_ICON, 7, 0).unwrap().change, Change::BadgeCleared);
        assert!(d.buttons.is_empty());
    }

    #[test]
    fn windows_are_separate_and_forgotten() {
        let mut d = Decoder::default();
        d.decode(SET_PROGRESS_VALUE, 1, 100);
        d.decode(SET_OVERLAY_ICON, 2, 9);
        assert!(d.forget(1) && !d.forget(1));
        assert!(d.buttons.contains_key(&2));
    }

    #[test]
    fn malformed_is_none_and_changes_nothing() {
        let mut d = Decoder::default();
        progress(&mut d, SET_PROGRESS_VALUE, 32767);
        for (m, w, l) in [
            (SET_PROGRESS_VALUE, 0, 5),
            (SET_PROGRESS_VALUE, 7, -1),
            (SET_PROGRESS_VALUE, 7, 65536),
            (SET_PROGRESS_STATE, 7, 3),
            (SET_PROGRESS_STATE, 7, 16),
            (WM_USER + 85, 7, 5),
        ] {
            assert_eq!(d.decode(m, w, l), None, "{m} {w} {l}");
        }
        assert_eq!(progress(&mut d, SET_PROGRESS_STATE, 8), Progress::Paused(0.5));
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn handles_are_32_bits() {
        assert_eq!(handle(0x8000_0001), handle(0x8000_0001u32 as i32 as isize));
        assert_eq!(handle(0x1_0000_0000), None);
        assert_eq!(Decoder::default().decode(SET_OVERLAY_ICON, 7, isize::MIN), None);
    }

    #[test]
    fn never_panics() {
        let edges = [0, 1, 2, 7, 65534, 65535, 65536, 0x7fff_ffff, 0xffff_ffff, usize::MAX / 2, usize::MAX];
        let mut d = Decoder::default();
        for m in (0..0x900).chain([0xc000, u32::MAX]) {
            for w in edges {
                for l in edges {
                    if let Some(Update { change: Change::Progress(Progress::Normal(f) | Progress::Paused(f) | Progress::Error(f)), .. }) = d.decode(m, w, l as isize) {
                        assert!((0.0..=1.0).contains(&f));
                    }
                }
            }
        }
    }
}
