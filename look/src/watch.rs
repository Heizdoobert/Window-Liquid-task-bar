//! Decisions of the thread that watches a screen for the live glass: whether a new frame is
//! worth taking, and how long to wait before trying again.

use crate::screen::Edges;
use std::hash::Hasher;
use std::time::Duration;

/// How long one wait for a frame lasts. The wait cannot be cancelled, so this is also how long
/// a dropped watcher keeps the screen's only duplication; a still screen wakes it this often.
pub const FRAME_WAIT: Duration = Duration::from_secs(1);

/// After a failure: the pause before the next try, and the failure in a row that is the last.
/// Together they outlast `FRAME_WAIT` and the longest pause between frames (one second), so a
/// new watcher gets its turn after the one it replaces.
pub const RETRY: Duration = Duration::from_millis(300);
pub const GIVE_UP: u32 = 8;

/// The pause after the `n`th refusal in a row (from 0) while the lock screen or an
/// administrator prompt is up. Each try makes a graphics device, so they get rarer.
pub fn denied(n: u32) -> Duration {
    backoff(Duration::from_secs(1), n, Duration::from_secs(8))
}

/// The pause before the `n`th try (from 0) to get the graphics hardware back while the
/// processor draws. Some PCs have none, so the tries get rare.
pub fn hardware(n: u32) -> Duration {
    backoff(Duration::from_secs(30), n, Duration::from_secs(3600))
}

/// The pause before the next try after the `n`th failure in a row (from 0) to open the live glass
/// or to take the taskband: soon at first, as what was in the way is often gone in seconds.
pub fn again(n: u32) -> Duration {
    backoff(Duration::from_secs(2), n, Duration::from_secs(60))
}

/// The failures in a row of the live glass after it is lost, `lasted` after it was opened, with
/// `n` before. Only one that held for more than a minute starts over: a screen that gives a
/// picture and drops it again keeps backing off.
pub fn lost_again(n: u32, lasted: Duration) -> u32 {
    if lasted > Duration::from_secs(60) {
        1
    } else {
        n.saturating_add(1)
    }
}

/// `first`, doubled `n` times, at most `most`.
fn backoff(first: Duration, n: u32, most: Duration) -> Duration {
    first.saturating_mul(2u32.saturating_pow(n)).min(most)
}

/// Whether nobody can see the desktop after a WM_WTSSESSION_CHANGE `event`: locked or
/// disconnected (true), unlocked or connected (false). None for other events.
pub fn session_away(event: usize) -> Option<bool> {
    match event {
        // WTS_CONSOLE_DISCONNECT, WTS_REMOTE_DISCONNECT, WTS_SESSION_LOCK
        2 | 4 | 7 => Some(true),
        // WTS_CONSOLE_CONNECT, WTS_REMOTE_CONNECT, WTS_SESSION_UNLOCK
        1 | 3 | 8 => Some(false),
        _ => None,
    }
}

/// What a new frame did to the watched strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    None,
    /// Only where our own windows are, which the picture leaves out: drawing the glass may be
    /// all that happened. Publishing that would draw it again, forever, so compare the pixels.
    Ours,
    Theirs,
}

/// Pixels a changed rectangle may stick out of our window and still count as ours. A wrong
/// guess costs one comparison, never a missed picture.
const SLACK: i32 = 16;

/// `changed`: the frame's rectangles; None when Windows did not say. `own`: our visible
/// windows, asked for only when needed. All in the duplicated picture's pixels.
pub fn judge(changed: Option<&[Edges]>, strip: Edges, own: impl FnOnce() -> Vec<Edges>) -> Change {
    let Some(changed) = changed else {
        return Change::Ours;
    };
    let hits: Vec<Edges> = changed
        .iter()
        .map(|r| common(*r, strip))
        .filter(|r| !empty(*r))
        .collect();
    if hits.is_empty() {
        return Change::None;
    }
    let own: Vec<Edges> = own()
        .into_iter()
        .map(|[l, t, r, b]| [l - SLACK, t - SLACK, r + SLACK, b + SLACK])
        .collect();
    if hits.into_iter().all(|r| covered(r, &own)) {
        Change::Ours
    } else {
        Change::Theirs
    }
}

fn empty([l, t, r, b]: Edges) -> bool {
    l >= r || t >= b
}

fn common(a: Edges, b: Edges) -> Edges {
    [
        a[0].max(b[0]),
        a[1].max(b[1]),
        a[2].min(b[2]),
        a[3].min(b[3]),
    ]
}

/// Whether the rectangles `by` together cover `r`.
fn covered(r: Edges, by: &[Edges]) -> bool {
    if empty(r) {
        return true;
    }
    let Some((first, rest)) = by.split_first() else {
        return false;
    };
    let c = common(r, *first);
    if empty(c) {
        return covered(r, rest);
    }
    // What sticks out above, below, left and right.
    [
        [r[0], r[1], r[2], c[1]],
        [r[0], c[3], r[2], r[3]],
        [r[0], c[1], c[0], c[3]],
        [c[2], c[1], r[2], c[3]],
    ]
    .into_iter()
    .all(|p| covered(p, rest))
}

/// A number for the picture in `px`: `rows` rows of `row` bytes, one every `pitch` bytes. What
/// lies between them is padding, and not looked at.
pub fn hash_rows(px: &[u8], pitch: usize, row: usize, rows: usize) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for y in 0..rows {
        h.write(&px[y * pitch..][..row]);
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STRIP: Edges = [0, 900, 1920, 1080];
    const DOCK: Edges = [600, 980, 1300, 1070];

    #[test]
    fn whose_change() {
        let own = || vec![DOCK, [1280, 700, 1700, 1000]];
        let judge = |r: &[Edges]| judge(Some(r), STRIP, own);
        assert_eq!(judge(&[]), Change::None);
        assert_eq!(judge(&[[0, 0, 1920, 900]]), Change::None);
        assert_eq!(judge(&[DOCK]), Change::Ours);
        // Rounded outward by the compositor.
        assert_eq!(judge(&[[592, 976, 1304, 1072]]), Change::Ours);
        // Across both windows, inside neither; and above the strip does not matter.
        assert_eq!(judge(&[[1200, 985, 1600, 999]]), Change::Ours);
        assert_eq!(judge(&[DOCK, [0, 0, 1920, 900]]), Change::Ours);
        // One stray rectangle, or one larger than the window, is somebody else's.
        assert_eq!(judge(&[DOCK, [100, 1000, 110, 1010]]), Change::Theirs);
        assert_eq!(judge(&[[500, 980, 1300, 1070]]), Change::Theirs);
        assert_eq!(judge(&[STRIP]), Change::Theirs);
        // Around the window but not under it.
        assert_eq!(judge(&[[590, 910, 1310, 1079]]), Change::Theirs);
    }

    #[test]
    fn unknown_or_untouched_frames_do_not_ask_for_windows() {
        let never = || -> Vec<Edges> { panic!("asked") };
        assert_eq!(judge(None, STRIP, never), Change::Ours);
        assert_eq!(judge(Some(&[]), STRIP, never), Change::None);
    }

    #[test]
    fn hash_sees_pixels_and_not_padding() {
        let mut px = vec![7u8; 3 * 16 - 4]; // 12 bytes used of 16; the last row has no padding
        let h = hash_rows(&px, 16, 12, 3);
        px[13] = 1;
        assert_eq!(hash_rows(&px, 16, 12, 3), h);
        px[43] = 1;
        assert_ne!(hash_rows(&px, 16, 12, 3), h);
    }

    #[test]
    fn waits() {
        let s = Duration::from_secs;
        assert_eq!([0, 1, 2, 3, 99].map(denied), [1, 2, 4, 8, 8].map(s));
        assert_eq!([0, 1, 99].map(hardware), [30, 60, 3600].map(s));
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 99].map(again),
            [2, 4, 8, 16, 32, 60, 60].map(s)
        );
        assert_eq!([0, 3].map(|n| lost_again(n, s(60))), [1, 4]);
        assert_eq!(lost_again(5, s(61)), 1);
        // The last failure is not followed by a pause.
        assert!(RETRY * (GIVE_UP - 1) > FRAME_WAIT + s(1));
    }

    #[test]
    fn session_events() {
        assert_eq!([7, 4, 2].map(session_away), [Some(true); 3]);
        assert_eq!([8, 3, 1].map(session_away), [Some(false); 3]);
        assert_eq!(session_away(5), None); // logon
    }
}
