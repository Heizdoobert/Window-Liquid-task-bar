//! Where the window goes: the bottom right of the screen's free area, above the dock.

/// Device-independent pixels.
pub const WIDTH: f64 = 420.0;
pub const HEIGHT: f64 = 640.0;
const GAP: f64 = 8.0;
/// Kept free at the bottom when nothing is reserved there, as with a dock that hides itself.
const HIDDEN_DOCK: f64 = 96.0;

/// Physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// The top left corner for a window of `size` on a screen with this `work` area and whole
/// `screen` rectangle.
pub fn corner(work: Rect, screen: Rect, size: (i32, i32), scale: f64) -> (i32, i32) {
    let px = |v: f64| (v * scale).round() as i32;
    let bottom = if work.bottom >= screen.bottom { work.bottom - px(HIDDEN_DOCK) } else { work.bottom - px(GAP) };
    ((work.right - px(GAP) - size.0).max(work.left), (bottom - size.1).max(work.top))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };

    #[test]
    fn sits_above_a_reserved_strip() {
        let work = Rect { bottom: 1000, ..SCREEN };
        assert_eq!(corner(work, SCREEN, (420, 640), 1.0), (1492, 352));
    }

    #[test]
    fn leaves_room_for_a_dock_that_hides() {
        assert_eq!(corner(SCREEN, SCREEN, (420, 640), 1.0), (1492, 344));
    }

    #[test]
    fn scales_the_gap_and_stays_on_screen() {
        let work = Rect { bottom: 1000, ..SCREEN };
        assert_eq!(corner(work, SCREEN, (630, 960), 1.5), (1278, 28));
        assert_eq!(corner(work, SCREEN, (3000, 3000), 1.0), (0, 0));
    }
}
