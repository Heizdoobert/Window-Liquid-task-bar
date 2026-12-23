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

/// Where a window goes and how large it may be, both counting its title bar and frame:
/// `wanted`, cut to the room between the top of the `work` area and what is kept free at the
/// bottom. `screen` is the whole screen.
pub fn fit(work: Rect, screen: Rect, wanted: (i32, i32), scale: f64) -> Rect {
    let px = |v: f64| (v * scale).round() as i32;
    let right = work.right - px(GAP);
    let bottom = if work.bottom >= screen.bottom { work.bottom - px(HIDDEN_DOCK) } else { work.bottom - px(GAP) };
    let width = wanted.0.min(right - work.left).max(0);
    let height = wanted.1.min(bottom - work.top).max(0);
    Rect { left: right - width, top: bottom - height, right, bottom }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Rect = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };

    #[test]
    fn sits_above_a_reserved_strip() {
        let work = Rect { bottom: 1000, ..SCREEN };
        assert_eq!(fit(work, SCREEN, (420, 640), 1.0), Rect { left: 1492, top: 352, right: 1912, bottom: 992 });
    }

    #[test]
    fn leaves_room_for_a_dock_that_hides() {
        assert_eq!(fit(SCREEN, SCREEN, (420, 640), 1.0), Rect { left: 1492, top: 344, right: 1912, bottom: 984 });
    }

    /// 1080p at 150%: the window at its full size is taller than the room there is.
    #[test]
    fn is_cut_short_rather_than_covering_the_dock() {
        let wanted = (654, 1019);
        let reserved = Rect { bottom: 984, ..SCREEN };
        assert_eq!(fit(reserved, SCREEN, wanted, 1.5), Rect { left: 1254, top: 0, right: 1908, bottom: 972 });
        assert_eq!(fit(SCREEN, SCREEN, wanted, 1.5), Rect { left: 1254, top: 0, right: 1908, bottom: 936 });
    }

    #[test]
    fn never_leaves_the_screen() {
        let work = Rect { bottom: 1000, ..SCREEN };
        assert_eq!(fit(work, SCREEN, (3000, 3000), 1.0), Rect { left: 0, top: 0, right: 1912, bottom: 992 });
    }
}
