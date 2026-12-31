//! The wooden frame the bar may wear instead of its glass: parchment between two rails and two
//! posts with iron corners. The project's own art, in cells like the sprites.

use crate::sprites::{Phase, Picture};

/// Cells of each rail: the outline, lit wood, the body.
pub const RAIL: u32 = 3;
/// Cells from each end to where the buttons may start: past the post and its iron corners.
pub const POST: u32 = 11;

const OUTLINE: u32 = 0x3b2018;
/// The plate behind a tray icon: the day's wood at every hour, so that near-black icons show.
pub const WOOD: u32 = DAY.wood;

/// What the frame is painted with at one time of day, and what is written on its parchment.
#[derive(Debug)]
pub struct Colours {
    /// The parchment, and the shade along its top and left.
    pub parchment: u32,
    pub shade: u32,
    /// The rails' and posts' wood: its body, lit edge, grain and pale joint.
    pub wood: u32,
    lit: u32,
    dark: u32,
    pale: u32,
    iron_lit: u32,
    iron: u32,
    iron_dark: u32,
    pub ink: u32,
    pub ink_second: u32,
    /// Attention and paused progress (amber), and failed progress.
    pub paused: u32,
    pub error: u32,
}

const DAY: Colours = Colours {
    parchment: 0xeed5a0,
    shade: 0xe7cb94,
    wood: 0xab6c34,
    lit: 0xd99a55,
    dark: 0x8a5226,
    pale: 0xeab572,
    iron_lit: 0xcfd0cc,
    iron: 0x96979b,
    iron_dark: 0x5f6070,
    ink: OUTLINE,
    ink_second: 0x5b3420,
    paused: 0x8a3d00,
    error: 0x962624,
};

const DUSK: Colours = Colours {
    parchment: 0xe8c38a,
    shade: 0xdfb77f,
    wood: 0xa35c2a,
    lit: 0xd28844,
    dark: 0x813f1c,
    pale: 0xe2a45e,
    iron_lit: 0xd6c4b0,
    iron: 0x9c8a82,
    iron_dark: 0x66545c,
    ink_second: 0x522d1b,
    paused: 0x7a3400,
    ..DAY
};

const NIGHT: Colours = Colours {
    parchment: 0xd0b68c,
    shade: 0xc6ac83,
    wood: 0x87603f,
    lit: 0xaa8058,
    dark: 0x684730,
    pale: 0xbb9268,
    iron_lit: 0xb4bbcc,
    iron: 0x7f869c,
    iron_dark: 0x4e5370,
    ink_second: 0x432416,
    paused: 0x6a2e00,
    error: 0x7e1c1c,
    ..DAY
};

/// The frame's colours at `phase`. Morning has the day's.
pub fn colours(phase: Phase) -> &'static Colours {
    match phase {
        Phase::Morning | Phase::Day => &DAY,
        Phase::Dusk => &DUSK,
        Phase::Night => &NIGHT,
    }
}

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
fn rail(c: &mut Cells, col: &Colours, y: i32, turn: usize) {
    c.fill(1, y, c.w - 2, y, col.lit);
    let (mut x, mut n) = (14, turn * 3);
    while x < c.w - 30 {
        let row = y + (n % 2) as i32;
        c.fill(x, row, x + LENGTHS[n % LENGTHS.len()] - 1, row, col.dark);
        x += GAPS[n % GAPS.len()];
        n += 1;
    }
    for x in (90 + 131 * turn as i32..c.w - 60).step_by(262) {
        c.fill(x + 1, y, x + 3, y, col.dark);
        c.fill(x, y + 1, x + 4, y + 1, col.dark);
        c.fill(x + 1, y + 1, x + 3, y + 1, OUTLINE);
    }
    for x in (190..c.w - 60).step_by(190) {
        c.fill(x, y, x, y + 1, OUTLINE);
        c.fill(x + 1, y, x + 1, y + 1, col.pale);
        for nail in [x - 6, x + 6] {
            c.fill(nail, y, nail + 1, y + 1, col.iron_dark);
            c.set(nail, y, Some(col.iron_lit));
        }
    }
}

fn cells(w: u32, h: u32, col: &Colours) -> Cells {
    let (w, h) = (w as i32, h as i32);
    let mut c = Cells { w, h, at: vec![None; (w * h) as usize] };
    c.fill(0, 0, w - 1, h - 1, OUTLINE);
    c.fill(1, 1, w - 2, h - 2, col.wood);
    rail(&mut c, col, 1, 0);
    rail(&mut c, col, h - RAIL as i32, 1);

    let (top, bottom) = (RAIL as i32, h - 1 - RAIL as i32);
    // The posts, with their grain upright.
    for x0 in [1, w - 9] {
        c.fill(x0, top, x0 + 7, bottom, col.wood);
        c.fill(x0, top, x0, bottom, col.lit);
        for x in [2, 4, 6] {
            c.fill(x0 + x, top + 1, x0 + x, bottom - 1, col.dark);
        }
    }
    // The parchment, cut out of the wood with its corners rounded.
    let (left, right) = (10, w - 11);
    c.fill(left - 1, top, right + 1, bottom, OUTLINE);
    c.fill(left, top, right, bottom, col.parchment);
    c.fill(left, top, right, top, col.shade);
    c.fill(left, top, left, bottom, col.shade);
    for (x, dx) in [(left, 1), (right, -1)] {
        for (y, dy) in [(top, 1), (bottom, -1)] {
            c.set(x, y, Some(OUTLINE));
            c.set(x + dx, y, Some(col.wood));
            c.set(x, y + dy, Some(OUTLINE));
        }
    }

    for x0 in [0, w - PLATE[0].len() as i32] {
        for y0 in [0, h - PLATE.len() as i32] {
            for (y, row) in PLATE.iter().enumerate() {
                for (x, letter) in row.bytes().enumerate() {
                    let colour = match letter {
                        b'o' => OUTLINE,
                        b'M' => col.iron_lit,
                        b'm' => col.iron,
                        b'n' => col.iron_dark,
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

/// The frame `w` by `h` cells at `phase`, clear outside its corners.
pub fn frame(w: u32, h: u32, phase: Phase) -> Picture {
    Picture { w, h, px: cells(w, h, colours(phase)).at.into_iter().flat_map(bgra).collect() }
}

/// The frame as a `w` by `h` pixel picture (premultiplied BGRA) with cells of `k` pixels. What
/// is left over goes to the middle column and row, so the parchment takes it.
pub fn pixels(w: u32, h: u32, k: u32, phase: Phase) -> Vec<u8> {
    let k = k.max(1);
    let c = cells(w / k, h / k, colours(phase));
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
            let p = frame(w, h, Phase::Day);
            assert_eq!((p.w, p.h, p.px.len()), (w, h, (w * h * 4) as usize));
            for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
                assert_eq!(at(&p, x, y), [0; 4], "{w}x{h} corner {x},{y}");
            }
            assert!(p.px.chunks(4).all(|c| c[3] == 255 || c == [0; 4]));
            let mid = w / 2;
            assert_eq!(at(&p, mid, 0), bgra(Some(OUTLINE)));
            assert_eq!(at(&p, mid, h - 1), bgra(Some(OUTLINE)));
            for y in RAIL..h - RAIL {
                assert!([bgra(Some(DAY.parchment)), bgra(Some(DAY.shade))].contains(&at(&p, mid, y)), "{w}x{h} row {y}");
            }
            for y in [RAIL - 1, h - RAIL] {
                assert!(![bgra(Some(DAY.parchment)), bgra(Some(DAY.shade))].contains(&at(&p, mid, y)), "{w}x{h} row {y}");
            }
            // Everything inside the posts is clear of them.
            assert_eq!(at(&p, POST, h / 2), bgra(Some(DAY.parchment)));
        }
    }

    #[test]
    fn any_size_gives_a_picture() {
        for w in [0, 1, 2, 5, 9, 10, 11, 20, 21, 23, 331] {
            for h in [0, 1, 3, 6, 9, 18, 25] {
                assert_eq!(frame(w, h, Phase::Day).px.len(), (w * h * 4) as usize);
                for k in [0, 1, 2, 3] {
                    assert_eq!(pixels(w, h, k, Phase::Day).len(), (w * h * 4) as usize, "{w}x{h} k {k}");
                }
            }
        }
    }

    #[test]
    fn the_parchment_takes_what_is_left_over() {
        let cells = frame(100, 24, Phase::Day);
        assert_eq!(pixels(100, 24, 1, Phase::Day), cells.px);
        // 203 x 50 pixels in cells of 2: one column and two rows over, both in the middle.
        let px = pixels(203, 49, 2, Phase::Day);
        let pixel = |x: usize, y: usize| <[u8; 4]>::try_from(&px[(y * 203 + x) * 4..][..4]).unwrap();
        let cell = |x: u32, y: u32| at(&frame(101, 24, Phase::Day), x, y);
        assert_eq!(pixel(0, 0), cell(0, 0));
        assert_eq!(pixel(202, 48), cell(100, 23));
        assert_eq!(pixel(2 * 50 + 2, 2 * 12 + 2), cell(50, 12));
    }

    #[test]
    fn the_frame_follows_the_phase_but_morning_is_day() {
        let at = |phase| frame(200, 24, phase).px;
        assert_eq!(at(Phase::Morning), at(Phase::Day));
        assert_ne!(at(Phase::Dusk), at(Phase::Day));
        assert_ne!(at(Phase::Night), at(Phase::Dusk));
    }
}
