//! Pixel art for the two ends of the dock: sprites as character grids over a small palette,
//! scaled by whole numbers so every pixel stays a sharp square. The art is this project's own.

/// A sprite's size in cells.
pub const W: u32 = 24;
pub const H: u32 = 18;

/// One row of cells per string; `.` is clear, every other letter is in `colour`.
pub type Sprite = [&'static str; H as usize];

/// A lantern on a fence post, beside a bed of ripening crops.
pub const LEFT: Sprite = [
    "..##....................",
    ".#oo#...................",
    ".#ow##########..........",
    ".#owpppppppppp#.........",
    ".#ow######t###..........",
    ".#ow#..#######..........",
    ".#ow#..#yyyyy#..........",
    ".#ow#..#ycccy#..........",
    ".#ow#..#yyOyy#.......R..",
    ".#ow#..#######.....mgg..",
    ".#ow#.......gg...g.mRRg.",
    ".#ow#...g..gmg..gmgmRRm.",
    ".#ow#..gmg.RRm...gmggmg.",
    ".#ow#g..m..RRm.g..mmm...",
    ".#owgmg.mg..m.gmg..m....",
    ".#owmmmgmmggmmmmmgmmmgg.",
    "ssssssssssssssssssssssss",
    ".ffffsffffsffffsffffsff.",
];

/// A barrel, and sunflowers behind it.
pub const RIGHT: Sprite = [
    "..............yy........",
    ".............yyyy.......",
    "............yybbyy......",
    "............yybbyy..yy..",
    ".............yyyy..yyyy.",
    "..............yy..yybbyy",
    "..###########.m...yybbyy",
    ".#ooopppwwwbb#mgg..yyyy.",
    ".#ttttttttttt#mg....yy..",
    "#oopppppwwwwbb#m....m...",
    "#oopppppwwwwbb#m..ggm...",
    "#oopppppwwwwbb#mgg.gm...",
    ".#ttttttttttt#.m....m...",
    ".#ooopppwwwbb#.m.ggm....",
    "..###########..mg..m....",
    ".g.m..g....gmgmmmgmmgmg.",
    "ssssssssssssssssssssssss",
    ".ffsffffsffffsffffsffff.",
];

/// A letter's colour; None for a clear cell.
fn colour(c: u8) -> Option<[u8; 3]> {
    let rgb: u32 = match c {
        b'#' => 0x3a2116, // ink
        b'b' => 0x5b3420, // bark
        b'w' => 0x8f5530, // wood
        b'p' => 0xa9693a, // plank
        b'o' => 0xc98a4e, // oak
        b'c' => 0xfff6dc, // cream
        b's' => 0x6e452c, // soil
        b'f' => 0x54331f, // furrow
        b'g' => 0x7fae4a, // grass
        b'm' => 0x578a42, // moss
        b'R' => 0xc94f3f, // red
        b'O' => 0xe08a3c, // orange
        b'y' => 0xffdd69, // sun
        b't' => 0x8d8a86, // stone
        _ => return None,
    };
    let [_, r, g, b] = rgb.to_be_bytes();
    Some([r, g, b])
}

/// The largest whole number of pixels a cell can be in a dock `bar_h` pixels high with `pad`
/// pixels left above and below. 0: there is no room for the art.
pub fn scale(bar_h: f32, pad: f32) -> u32 {
    ((bar_h - 2.0 * pad) / H as f32).max(0.0) as u32
}

/// The sprite as premultiplied BGRA rows, `W * k` by `H * k` pixels.
pub fn render(sprite: &Sprite, k: u32) -> Vec<u8> {
    let mut px = Vec::with_capacity((W * H * k * k * 4) as usize);
    for row in sprite {
        let line: Vec<u8> = row
            .bytes()
            .flat_map(|c| {
                // Cells are solid or clear, so premultiplying changes nothing.
                let bgra = colour(c).map_or([0; 4], |[r, g, b]| [b, g, r, 255]);
                (0..k).flat_map(move |_| bgra)
            })
            .collect();
        for _ in 0..k {
            px.extend_from_slice(&line);
        }
    }
    px
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprites_are_whole_and_use_known_letters() {
        for sprite in [&LEFT, &RIGHT] {
            for row in sprite {
                assert_eq!(row.len(), W as usize, "{row}");
                assert!(row.bytes().all(|c| c == b'.' || colour(c).is_some()), "{row}");
            }
        }
        assert_ne!(LEFT, RIGHT);
        assert_ne!(render(&LEFT, 1), render(&RIGHT, 1));
    }

    #[test]
    fn scaled_by_whole_pixels_with_solid_or_clear_alpha() {
        for sprite in [&LEFT, &RIGHT] {
            let one = render(sprite, 1);
            for k in 1..=4usize {
                let px = render(sprite, k as u32);
                let (w, h) = (W as usize * k, H as usize * k);
                assert_eq!(px.len(), w * h * 4);
                for y in 0..h {
                    for x in 0..w {
                        let at = &px[(y * w + x) * 4..][..4];
                        let cell = (y / k * W as usize + x / k) * 4;
                        assert_eq!(at, &one[cell..][..4]);
                        assert!(at[3] == 255 || at == [0; 4]);
                    }
                }
            }
            assert!(one.chunks(4).any(|p| p[3] == 0) && one.chunks(4).any(|p| p[3] == 255));
        }
        // Blue first: the top of the post is ink.
        assert_eq!(&render(&LEFT, 1)[8..12], &[0x16, 0x21, 0x3a, 255]);
    }

    #[test]
    fn the_scale_follows_the_dock() {
        assert_eq!(scale(48.0, 5.0), 2);
        assert_eq!(scale(36.0, 5.0), 1);
        assert_eq!(scale(96.0, 10.0), 4);
        assert_eq!((scale(24.0, 4.0), scale(0.0, 4.0)), (0, 0));
    }
}
