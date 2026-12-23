//! A rotated screen. Desktop duplication always hands over the panel's own, unrotated
//! orientation: the desktop lies turned inside that picture, and the changed rectangles are
//! given in it too.

/// Left, top, right, bottom.
pub type Edges = [i32; 4];

/// Where desktop rectangle `r` lies in the duplicated picture. `desk` is the desktop's size
/// as the user sees it, `turns` its rotation in clockwise quarter turns.
///
/// This is the inverse of the mapping in Microsoft's desktop duplication sample.
pub fn to_native(r: Edges, desk: (i32, i32), turns: u8) -> Edges {
    let ([l, t, r, b], (w, h)) = (r, desk);
    match turns {
        1 => [t, w - r, b, w - l],
        2 => [w - r, h - b, w - l, h - t],
        3 => [h - b, l, h - t, r],
        _ => [l, t, r, b],
    }
}

/// The matrix (`M11 M12 M21 M22 M31 M32`) that turns a strip cut out of the duplicated picture
/// upright. `size` is the strip's size as the user sees it.
pub fn upright(size: (f32, f32), turns: u8) -> [f32; 6] {
    let (w, h) = size;
    match turns {
        1 => [0.0, 1.0, -1.0, 0.0, w, 0.0],
        2 => [-1.0, 0.0, 0.0, -1.0, w, h],
        3 => [0.0, -1.0, 1.0, 0.0, 0.0, h],
        _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A native rectangle as the sample's `SetDirtyVert` puts it on the desktop.
    fn sample([l, t, r, b]: Edges, (w, h): (i32, i32), turns: u8) -> Edges {
        match turns {
            1 => [w - b, l, w - t, r],
            2 => [w - r, h - b, w - l, h - t],
            3 => [t, h - r, b, h - l],
            _ => [l, t, r, b],
        }
    }

    #[test]
    fn native_strip_comes_back_upright() {
        for (turns, desk) in [
            (0, (1920, 1080)),
            (1, (1080, 1920)),
            (2, (1920, 1080)),
            (3, (1080, 1920)),
        ] {
            let band = [100, desk.1 - 110, 900, desk.1 - 10];
            let native = to_native(band, desk, turns);
            assert_eq!(sample(native, desk, turns), band, "{turns}");

            // The matrix sends each corner of the strip to the matching corner of the band.
            let m = upright(
                ((band[2] - band[0]) as f32, (band[3] - band[1]) as f32),
                turns,
            );
            let at = |x: i32, y: i32| {
                let (x, y) = ((x - native[0]) as f32, (y - native[1]) as f32);
                (
                    (x * m[0] + y * m[2] + m[4]) as i32 + band[0],
                    (x * m[1] + y * m[3] + m[5]) as i32 + band[1],
                )
            };
            let (a, b) = (at(native[0], native[1]), at(native[2], native[3]));
            assert_eq!(
                [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)],
                band,
                "{turns}"
            );
        }
    }
}
