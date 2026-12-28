//! The timing lines of the log (`perf ...`): the flag, the limits and the arithmetic. Free of
//! Win32. The lines hold times, message numbers, timer ids and fixed names, nothing a person typed
//! and no window's title.

use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

/// The log is open (`--log`, `--qa`). Looked at before anything is timed or formatted.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn enable() {
    ON.store(true, Ordering::Relaxed);
}

/// A message that takes this long (ms) is a stall.
pub const STALL_MS: f64 = 8.0;
/// A button or key message this late (ms) is logged: `GetMessageTime` is coarse.
pub const LATE_MS: u32 = 16;
/// Parts shorter than this (ms) are not logged.
pub const PART_MS: f64 = 2.0;

/// A key or mouse button message (WM_KEYDOWN..WM_UNICHAR, WM_LBUTTONDOWN..WM_MBUTTONDBLCLK,
/// WM_XBUTTONDOWN..WM_XBUTTONDBLCLK).
pub fn input(msg: u32) -> bool {
    matches!(msg, 0x100..=0x109 | 0x201..=0x209 | 0x20B..=0x20D)
}

/// How long (ms) a message put in the queue at `queued` waited until `now`. Both are Windows'
/// 32-bit millisecond counts, which start over after 49.7 days. 0 for a time still to come.
pub fn waited(now: u32, queued: u32) -> u32 {
    (now.wrapping_sub(queued) as i32).max(0) as u32
}

/// The times at which the frames of a motion that we make were handed on.
#[derive(Default)]
pub struct Frames(Vec<f64>);

impl Frames {
    pub fn frame(&mut self, now: f64) {
        self.0.push(now);
    }

    /// Ends the motion: `frames <n> median <ms> p95 <ms> max <ms>` of the intervals between its
    /// frames, or nothing for fewer than two.
    pub fn finish(&mut self) -> Option<String> {
        let at = std::mem::take(&mut self.0);
        let mut gaps: Vec<f64> = at.windows(2).map(|w| w[1] - w[0]).collect();
        let (median, p95, max) = stats(&mut gaps)?;
        Some(format!("frames {} median {median:.1} p95 {p95:.1} max {max:.1}", at.len()))
    }
}

/// The median, the 95th percentile (nearest rank) and the maximum. Sorts `v`.
pub fn stats(v: &mut [f64]) -> Option<(f64, f64, f64)> {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    let max = *v.last()?;
    let median = (v[(n - 1) / 2] + v[n / 2]) / 2.0;
    Some((median, v[(n * 95).div_ceil(100) - 1], max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_p95_max() {
        assert_eq!(stats(&mut []), None);
        assert_eq!(stats(&mut [7.0]), Some((7.0, 7.0, 7.0)));
        assert_eq!(stats(&mut [3.0, 1.0, 2.0]), Some((2.0, 3.0, 3.0)));
        assert_eq!(stats(&mut [4.0, 1.0, 3.0, 2.0]), Some((2.5, 4.0, 4.0)));
        let mut hundred: Vec<f64> = (1..=100).rev().map(f64::from).collect();
        assert_eq!(stats(&mut hundred), Some((50.5, 95.0, 100.0)));
    }

    #[test]
    fn a_message_waits_across_the_wrap_of_the_count() {
        assert_eq!(waited(1_000, 960), 40);
        assert_eq!(waited(10, u32::MAX - 9), 20);
        assert_eq!(waited(960, 1_000), 0);
    }

    #[test]
    fn frames_report_the_intervals_and_start_over() {
        let mut f = Frames::default();
        f.frame(100.0);
        assert_eq!(f.finish(), None);
        for t in [100.0, 116.0, 132.0, 182.0] {
            f.frame(t);
        }
        assert_eq!(f.finish().as_deref(), Some("frames 4 median 16.0 p95 50.0 max 50.0"));
        assert_eq!(f.finish(), None);
    }
}
