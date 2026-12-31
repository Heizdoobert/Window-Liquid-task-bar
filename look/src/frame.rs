//! The wooden frame the bar may wear instead of its glass: parchment between two rails and two
//! posts with iron corners. The project's own art, in cells like the sprites.

use crate::sprites::Picture;

/// The parchment, and the shade along its top and left.
pub const PARCHMENT: u32 = 0xeed5a0;
pub const PARCHMENT_SHADE: u32 = 0xe7cb94;
/// Cells of each rail: the outline, lit wood, the body.
pub const RAIL: u32 = 3;
/// Cells from each end to where the buttons may start: past the post and its iron corners.
pub const POST: u32 = 11;

const OUTLINE: u32 = 0x3b2018;
/// The rails' and posts' wood, and the plate behind a tray icon.
pub const WOOD: u32 = 0xab6c34;
const LIT: u32 = 0xd99a55;
const DARK: u32 = 0x8a5226;
const PALE: u32 = 0xeab572;
const IRON_LIT: u32 = 0xcfd0cc;
const IRON: u32 = 0x96979b;
const IRON_DARK: u32 = 0x5f6070;

/// An iron corner, moved (not mirrored) to the four corners so the light stays top left.
const PLATE: [&str; 9] = [
    "..oooooo..",
    ".oMMMMMMo.",
    "oMMmmmmmno",
    "oMmmXnmmno",
    "oMmmnommno",
    "oMmmmmmmno",
    "oMmmmmmmno",
    ".onnnnnno.",
    "..oooooo..",
];

/// Cells from one grain stroke to the next, and the strokes' lengths, taken in turn.
const GAPS: [i32; 7] = [23, 17, 34, 14, 29, 40, 19];
const LENGTHS: [i32; 5] = [9, 6, 14, 11, 7];

struct Cells {
    w: i32,
    h: i32,
    at: Vec<Option<u32>>,
}

impl Cells {
    fn set(&mut self, x: i32, y: i32, c: Option<u32>) {
        if x >= 0 && y >= 0 && x < self.w && y < self.h {
            self.at[(y * self.w + x) as usize] = c;
        }
    }

    /// A filled rectangle from (`x0`, `y0`) to (`x1`, `y1`), both inside it.
    fn fill(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: u32) {
        for y in y0.max(0)..=y1.min(self.h - 1) {
            for x in x0.max(0)..=x1.min(self.w - 1) {
                self.set(x, y, Some(c));
            }
        }
    }
}

/// Grain, knots and plank joints along the rail whose two wooden rows start at `y`. All come
/// from fixed steps, so any width has them; `turn` keeps the two rails from matching.
fn rail(c: &mut Cells, y: i32, turn: usize) {
    c.fill(1, y, c.w - 2, y, LIT);
    let (mut x, mut n) = (14, turn * 3);
    while x < c.w - 30 {
        let row = y + (n % 2) as i32;
        c.fill(x, row, x + LENGTHS[n % LENGTHS.len()] - 1, row, DARK);
        x += GAPS[n % GAPS.len()];
        n += 1;
    }
    for x in (90 + 131 * turn as i32..c.w - 60).step_by(262) {
        c.fill(x + 1, y, x + 3, y, DARK);
        c.fill(x, y + 1, x + 4, y + 1, DARK);
        c.fill(x + 1, y + 1, x + 3, y + 1, OUTLINE);
    }
    for x in (190..c.w - 60).step_by(190) {
        c.fill(x, y, x, y + 1, OUTLINE);
        c.fill(x + 1, y, x + 1, y + 1, PALE);
        for nail in [x - 6, x + 6] {
            c.fill(nail, y, nail + 1, y + 1, IRON_DARK);
            c.set(nail, y, Some(IRON_LIT));
        }
    }
}

fn cells(w: u32, h: u32) -> Cells {
    let (w, h) = (w as i32, h as i32);
    let mut c = Cells { w, h, at: vec![None; (w * h) as usize] };
    c.fill(0, 0, w - 1, h - 1, OUTLINE);
    c.fill(1, 1, w - 2, h - 2, WOOD);
    rail(&mut c, 1, 0);
    rail(&mut c, h - RAIL as i32, 1);

    let (top, bottom) = (RAIL as i32, h - 1 - RAIL as i32);
    // The posts, with their grain upright.
    for x0 in [1, w - 9] {
        c.fill(x0, top, x0 + 7, bottom, WOOD);
        c.fill(x0, top, x0, bottom, LIT);
        for x in [2, 4, 6] {
            c.fill(x0 + x, top + 1, x0 + x, bottom - 1, DARK);
        }
    }
    // The parchment, cut out of the wood with its corners rounded.
    let (left, right) = (10, w - 11);
    c.fill(left - 1, top, right + 1, bottom, OUTLINE);
    c.fill(left, top, right, bottom, PARCHMENT);
    c.fill(left, top, right, top, PARCHMENT_SHADE);
    c.fill(left, top, left, bottom, PARCHMENT_SHADE);
    for (x, dx) in [(left, 1), (right, -1)] {
        for (y, dy) in [(top, 1), (bottom, -1)] {
            c.set(x, y, Some(OUTLINE));
            c.set(x + dx, y, Some(WOOD));
            c.set(x, y + dy, Some(OUTLINE));
        }
    }

    for x0 in [0, w - PLATE[0].len() as i32] {
        for y0 in [0, h - PLATE.len() as i32] {
            for (y, row) in PLATE.iter().enumerate() {
                for (x, letter) in row.bytes().enumerate() {
                    let colour = match letter {
                        b'o' => OUTLINE,
                        b'M' => IRON_LIT,
                        b'm' => IRON,
                        b'n' => IRON_DARK,
                        b'X' => 0xffffff,
                        _ => continue,
                    };
                    c.set(x0 + x as i32, y0 + y as i32, Some(colour));
                }
            }
        }
    }
    // The outer corners, cut in steps.
    for (x, dx) in [(0, 1), (w - 1, -1)] {
        for (y, dy) in [(0, 1), (h - 1, -1)] {
            c.set(x, y, None);
            c.set(x + dx, y, None);
            c.set(x, y + dy, None);
        }
    }
    c
}

fn bgra(c: Option<u32>) -> [u8; 4] {
    // Cells are solid or clear, so premultiplying changes nothing.
    c.map_or([0; 4], |rgb| {
        let [_, r, g, b] = rgb.to_be_bytes();
        [b, g, r, 255]
    })
}

/// The frame `w` by `h` cells, clear outside its corners.
pub fn frame(w: u32, h: u32) -> Picture {
    Picture { w, h, px: cells(w, h).at.into_iter().flat_map(bgra).collect() }
}

/// The frame as a `w` by `h` pixel picture (premultiplied BGRA) with cells of `k` pixels. What
/// is left over goes to the middle column and row, so the parchment takes it.
pub fn pixels(w: u32, h: u32, k: u32) -> Vec<u8> {
    let k = k.max(1);
    let c = cells(w / k, h / k);
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    if c.w > 0 && c.h > 0 {
        let side = |i: usize, n: i32, total: u32| (if i == n as usize / 2 { k + total % k } else { k }) as usize;
        for (y, row) in c.at.chunks(c.w as usize).enumerate() {
            let line: Vec<u8> = row.iter().enumerate().flat_map(|(x, &p)| bgra(p).repeat(side(x, c.w, w))).collect();
            for _ in 0..side(y, c.h, h) {
                out.extend_from_slice(&line);
            }
        }
    }
    // Too small for one cell: all clear.
    out.resize(w as usize * h as usize * 4, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(p: &Picture, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * p.w + x) * 4) as usize;
        p.px[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn corners_are_clear_and_the_rails_are_three_cells() {
        for (w, h) in [(954, 24), (1908, 36), (954, 28), (400, 27), (60, 24)] {
            let p = frame(w, h);
            assert_eq!((p.w, p.h, p.px.len()), (w, h, (w * h * 4) as usize));
            for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
                assert_eq!(at(&p, x, y), [0; 4], "{w}x{h} corner {x},{y}");
            }
            assert!(p.px.chunks(4).all(|c| c[3] == 255 || c == [0; 4]));
            let mid = w / 2;
            assert_eq!(at(&p, mid, 0), bgra(Some(OUTLINE)));
            assert_eq!(at(&p, mid, h - 1), bgra(Some(OUTLINE)));
            for y in RAIL..h - RAIL {
                assert!([bgra(Some(PARCHMENT)), bgra(Some(PARCHMENT_SHADE))].contains(&at(&p, mid, y)), "{w}x{h} row {y}");
            }
            for y in [RAIL - 1, h - RAIL] {
                assert!(![bgra(Some(PARCHMENT)), bgra(Some(PARCHMENT_SHADE))].contains(&at(&p, mid, y)), "{w}x{h} row {y}");
            }
            // Everything inside the posts is clear of them.
            assert_eq!(at(&p, POST, h / 2), bgra(Some(PARCHMENT)));
        }
    }

    #[test]
    fn any_size_gives_a_picture() {
        for w in [0, 1, 2, 5, 9, 10, 11, 20, 21, 23, 331] {
            for h in [0, 1, 3, 6, 9, 18, 25] {
                assert_eq!(frame(w, h).px.len(), (w * h * 4) as usize);
                for k in [0, 1, 2, 3] {
                    assert_eq!(pixels(w, h, k).len(), (w * h * 4) as usize, "{w}x{h} k {k}");
                }
            }
        }
    }

    #[test]
    fn the_parchment_takes_what_is_left_over() {
        let cells = frame(100, 24);
        assert_eq!(pixels(100, 24, 1), cells.px);
        // 203 x 50 pixels in cells of 2: one column and two rows over, both in the middle.
        let px = pixels(203, 49, 2);
        let pixel = |x: usize, y: usize| <[u8; 4]>::try_from(&px[(y * 203 + x) * 4..][..4]).unwrap();
        let cell = |x: u32, y: u32| at(&frame(101, 24), x, y);
        assert_eq!(pixel(0, 0), cell(0, 0));
        assert_eq!(pixel(202, 48), cell(100, 23));
        assert_eq!(pixel(2 * 50 + 2, 2 * 12 + 2), cell(50, 12));
    }
}
