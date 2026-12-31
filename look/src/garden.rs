//! The garden on the bar's top edge, composed to a plain picture: no window needed to see it.
//! A place along the bar is kept as on the approved drawing (pixels of a 1920 wide picture with
//! the bar from 6 to 1914 and 2 px cells): up to 300 counts from the left end, from 1590 from the
//! right end, and what lies between is a share of the width.

use crate::sprites::{picture, shade, tinted, Moment, Phase, Picture, Season};

/// Rows above the bar's top edge, and rows of a picture: the 6 below lie over the bar.
pub const ABOVE: i32 = 28;
pub const ROWS: u32 = 34;

/// The drawing's bar, in cells.
const DRAWN: i32 = 954;

const SPRING: &[(&str, i32)] = &[
    ("tree", 38), ("bluebell", 74), ("tulip", 96), ("lantern", 134), ("hen", 182), ("sprout", 220),
    ("tree", 434), ("tallbloom", 468), ("bluebell", 488), ("pot", 710), ("tulip", 742),
    ("tallbloom", 942), ("tree", 962), ("bluebell", 996), ("tree", 1214), ("tulip", 1250), ("daisy", 1268),
    ("bluebell", 1458), ("tallbloom", 1480), ("grass", 1622), ("cat", 1678), ("daisy", 1710),
    ("fence", 1738), ("tulip", 1778), ("bluebell", 1818), ("tree", 1850),
];
const SUMMER: &[(&str, i32)] = &[
    ("sunflower", 38), ("sunflower", 62), ("melon", 86), ("lantern", 134), ("hen", 182), ("pot", 220),
    ("sunflower", 434), ("grass2", 458), ("berry", 482), ("scarecrow", 706), ("melon", 748),
    ("berry", 942), ("bluebell", 976), ("pot", 998), ("sunflower", 1214), ("melon", 1240),
    ("berry", 1450), ("sunflower", 1484), ("pot", 1622), ("cat", 1678), ("melon", 1708),
    ("fence", 1750), ("sunflower", 1798), ("grass", 1820), ("berry", 1854),
];
const AUTUMN: &[(&str, i32)] = &[
    ("maple", 38), ("pumpkin", 76), ("lantern", 134), ("hen", 182), ("mushroom", 220),
    ("scarecrow", 434), ("sheaf", 476), ("grass", 504), ("maple", 718), ("mushroom", 754),
    ("mushroom", 938), ("maple", 966), ("sheaf", 1004), ("pumpkin", 1214), ("mushroom", 1246),
    ("maple", 1450), ("sheaf", 1488), ("grass2", 1622), ("cat", 1678), ("mushroom", 1710),
    ("fence", 1746), ("pumpkin", 1792), ("maple", 1842),
];
const WINTER: &[(&str, i32)] = &[
    ("pine", 40), ("snowman", 82), ("lantern_on", 134), ("pine", 188), ("pine", 450), ("snowman", 690),
    ("pine", 722), ("pine", 1190), ("snowman", 1370), ("pine", 1626), ("catsleep", 1676), ("fence", 1762),
    ("lantern_on", 1800), ("pine", 1846),
];

/// Fallen petals: place along the bar, and how far above the edge in the drawing's pixels.
const PETALS: &[(i32, i32)] = &[
    (1298, 0), (1542, 0), (1652, 30), (82, 14), (1612, 0), (1352, 0), (1868, 0), (254, 0), (984, 0),
    (802, 30), (232, 30), (534, 0), (1520, 0), (858, 0), (396, 14), (350, 0), (308, 30), (1288, 14), (282, 0),
    (26, 0), (452, 0), (362, 0), (616, 0), (430, 30), (1818, 0), (396, 0), (1854, 14), (634, 0), (762, 14),
    (362, 0), (564, 0), (702, 0), (1698, 30), (1224, 0), (1244, 0), (158, 0), (750, 0), (1008, 0), (402, 14),
    (990, 0), (140, 0), (70, 0), (1754, 14), (60, 30), (1636, 14), (772, 14),
];
const LEAVES: &[(&str, i32)] = &[
    ("leafr", 1298), ("leaf", 1652), ("leaf", 1612), ("leaf", 1868), ("leaf", 984), ("leaf", 232),
    ("leafr", 466), ("leafr", 1800), ("leaf", 1656), ("leafr", 1288), ("leaf", 26), ("leaf", 464),
    ("leafr", 616), ("leaf", 1818), ("leafr", 426), ("leafr", 762),
];

/// The groups of the middle: the places each starts and ends at.
const GROUPS: [(i32, i32); 5] = [(434, 504), (706, 754), (938, 1004), (1214, 1268), (1450, 1488)];

/// A sprite in the scene: name, left column and the row just under it.
#[derive(Debug, PartialEq, Eq)]
struct Piece {
    name: &'static str,
    x: i32,
    floor: i32,
    picture: Picture,
}

/// The column of a piece drawn at `x`: its group's share of the width, and its own place in the
/// group at every width.
fn standing(x: i32, w: i32) -> i32 {
    match GROUPS.iter().find(|g| (g.0..=g.1).contains(&x)) {
        Some(&(first, _)) => column(first, w) + (x - first) / 2,
        None => column(x, w),
    }
}

/// The column of the drawing's place `x` on a bar `w` cells wide.
fn column(x: i32, w: i32) -> i32 {
    match x {
        ..=300 => x / 2 - 3,
        1590.. => w - (DRAWN + 3 - x / 2),
        _ => (x / 2 - 3) * w / DRAWN,
    }
}

/// What stands at a place at this moment.
fn stands(name: &'static str, x: i32, moment: Moment) -> Option<&'static str> {
    use Phase::*;
    let dim = matches!(moment.phase, Morning | Night);
    let night = moment.phase == Night;
    // The watering can is left right of the hen on spring and summer mornings.
    if moment.phase == Morning && x == 220 && matches!(moment.season, Season::Spring | Season::Summer) {
        return Some("can");
    }
    Some(match name {
        "hen" if night => return None,
        "tulip" | "tallbloom" if dim => "tulipshut",
        "daisy" if dim => "daisyshut",
        "sunflower" if night => "sunshut",
        "cat" if night => "catsleep",
        "lantern" if matches!(moment.phase, Dusk | Night) => "lantern_on",
        "lantern" => "lantern_off",
        _ => name,
    })
}

/// The pieces that find room on a bar `w` cells wide: the two ends first, then what fits
/// between them.
fn pieces(moment: Moment, w: i32) -> Vec<Piece> {
    let list = match moment.season {
        Season::Spring => SPRING,
        Season::Summer => SUMMER,
        Season::Autumn => AUTUMN,
        Season::Winter => WINTER,
    };
    // A piece overlaps the bar by one row; in winter it stands on the snow.
    let floor = if moment.season == Season::Winter { ABOVE - 1 } else { ABOVE + 1 };
    let piece = |&(name, at): &(&'static str, i32)| {
        let name = stands(name, at, moment)?;
        let picture = picture(name, moment)?;
        let x = standing(at, w);
        (x >= 0 && x + picture.w as i32 <= w).then_some((at, Piece { name, x, floor, picture }))
    };
    let mut out = Vec::new();
    let (mut left_end, mut right_start) = (-2, w + 2);
    for (_, p) in list.iter().filter(|p| p.1 <= 300).filter_map(piece) {
        left_end = left_end.max(p.x + p.picture.w as i32);
        out.push(p);
    }
    for (_, p) in list.iter().filter(|p| p.1 >= 1590).filter_map(piece) {
        if p.x >= left_end {
            right_start = right_start.min(p.x);
            out.push(p);
        }
    }
    // Neighbours in the middle may touch by two cells, as drawn, and no more on a narrow bar.
    let mut mid_end = 0;
    for (_, p) in list.iter().filter(|p| p.1 > 300 && p.1 < 1590).filter_map(piece) {
        let end = p.x + p.picture.w as i32;
        if p.x >= left_end + 2 && end <= right_start - 2 && p.x >= mid_end - 2 {
            mid_end = end;
            out.push(p);
        }
    }
    // The owl perches on the right fence at night.
    let fence = out.iter().find(|p| p.name == "fence").map(|p| (p.x + 6, p.floor - 12));
    if let (Phase::Night, Some((x, floor)), Some(picture)) = (moment.phase, fence, picture("owl", moment)) {
        out.push(Piece { name: "owl", x, floor, picture });
    }
    out
}

struct Canvas {
    w: i32,
    px: Vec<u8>,
}

impl Canvas {
    /// Lays a premultiplied BGRA pixel over the one at `x`, `y`, if that is on the picture.
    fn over(&mut self, x: i32, y: i32, top: [u8; 4]) {
        if x < 0 || y < 0 || x >= self.w || y >= ROWS as i32 {
            return;
        }
        let at = (y * self.w + x) as usize * 4;
        let rest = 255 - u32::from(top[3]);
        for (under, top) in self.px[at..at + 4].iter_mut().zip(top) {
            *under = (u32::from(top) + (u32::from(*under) * rest + 127) / 255).min(255) as u8;
        }
    }

    fn dot(&mut self, x: i32, y: i32, [r, g, b]: [u8; 3], a: u8) {
        let part = |v: u8| ((u32::from(v) * u32::from(a) + 127) / 255) as u8;
        self.over(x, y, [part(b), part(g), part(r), a]);
    }

    fn put(&mut self, picture: &Picture, x: i32, floor: i32) {
        let y = floor - picture.h as i32;
        for (i, &p) in picture.px.as_chunks::<4>().0.iter().enumerate() {
            let i = i as i32;
            if p[3] != 0 {
                self.over(x + i % picture.w as i32, y + i / picture.w as i32, p);
            }
        }
    }
}

/// Three rings of lamp light round the point where four cells meet.
fn glow(canvas: &mut Canvas, cx: i32, cy: i32) {
    for y in -14..14 {
        for x in -14..14 {
            // Twice the distance from the point to the cell's middle, squared.
            let d = (2 * x + 1) * (2 * x + 1) + (2 * y + 1) * (2 * y + 1);
            let a = match d {
                ..144 => 105,
                144..400 => 62,
                400..784 => 30,
                _ => continue,
            };
            canvas.dot(cx + x, cy + y, [0xff, 0xd0, 0x60], a);
        }
    }
}

/// Cells to lower column `c` of a picture `w` wide, so that it follows the bar's rounded ends.
fn curve(c: i32, w: i32) -> i32 {
    let end = (2 * c + 1).min(2 * w - 2 * c - 1) as f32;
    if end >= 15.0 { 0 } else { ((15.0 - (225.0 - (15.0 - end).powi(2)).sqrt()) / 2.0).round() as i32 }
}

/// Snow along the top edge, lower at the rounded ends and over the bar in drips.
fn snow(canvas: &mut Canvas, phase: Phase) {
    for c in 1..canvas.w - 1 {
        let x = (c + 3) as f32;
        let curve = curve(c, canvas.w);
        let up = 2 + ((x / 9.0).sin() + (x / 23.0 + 1.0).sin()).round() as i32;
        let drip = if (c + 3) % 29 < 2 { 2 } else { 0 };
        let down = 2 + i32::from((x / 7.0).sin() > 0.55) + drip;
        let (top, bottom) = (ABOVE - up.max(1) + curve, ABOVE + down + curve);
        for y in top..bottom {
            // Under side, lit top and body: by day and morning, at dusk and at night. Dusk and
            // night have their own, soft blue-white, instead of the tint.
            let (day, dusk, night) = match y {
                _ if y == bottom - 1 => (0xa9c2e6, 0xa9a8c8, 0x8292bc),
                _ if y < top + 2 => (0xffffff, 0xfbf2f2, 0xdde6f8),
                _ => (0xe4eefb, 0xded9ea, 0xbccaea),
            };
            let own = |rgb: u32| {
                let [_, r, g, b] = rgb.to_be_bytes();
                [r, g, b]
            };
            let rgb = match phase {
                Phase::Dusk => own(dusk),
                Phase::Night => own(night),
                _ => tinted(day, phase, false),
            };
            canvas.dot(c, y, rgb, 255);
        }
    }
}

/// Cells of grass above the soil row at a column: 0 to 2, from fixed waves.
fn grass_up(c: i32) -> i32 {
    let x = (c + 3) as f32;
    if (c + 3) % 17 == 0 || (c + 3) % 23 == 5 {
        return 2;
    }
    let jag = ((c * 7 + c / 3) % 5 - 2) as f32 * 0.3;
    (0.8 + 0.6 * (x / 11.0).sin() + 0.4 * (x / 3.1 + 2.0).sin() + jag).round().clamp(0.0, 2.0) as i32
}

/// Grass and soil on the top edge, 1 to 3 cells: only the soil row lies on the bar. On a bar with
/// `rounded` ends it goes down with them.
fn ground(canvas: &mut Canvas, moment: Moment, rounded: bool) {
    let [tip, blade, soil] = match moment.season {
        Season::Spring => [0xb6dc58, 0x6fa536, 0x6b4527],
        Season::Summer => [0x86c23e, 0x4a8a2e, 0x5e3b22],
        Season::Autumn => [0xecc055, 0xbc8430, 0x6b4224],
        Season::Winter => return,
    };
    for c in 3..canvas.w - 3 {
        let up = grass_up(c);
        let drop = if rounded { curve(c, canvas.w) } else { 0 };
        for y in ABOVE - up..=ABOVE {
            let rgb = match y {
                ABOVE if up > 0 => soil,
                _ if y == ABOVE - up && (up > 0 || c % 3 == 0) => tip,
                _ => blade,
            };
            canvas.dot(c, y + drop, tinted(rgb, moment.phase, false), 255);
        }
    }
}

/// One cell of morning dew on a plant: its first leaf green from the top, or for one with no
/// green (the autumn plants and the blossom trees) its first cell inside the outline.
fn dew(canvas: &mut Canvas, p: &Piece, moment: Moment) {
    const PLANTS: [&str; 14] = [
        "grass", "grass2", "sprout", "sunflower", "tulipshut", "daisyshut", "tree", "berry", "melon", "maple",
        "pumpkin", "mushroom", "bluebell", "sheaf",
    ];
    if !PLANTS.contains(&p.name) {
        return;
    }
    let bgra = |c| shade(c, moment, false).map(|[r, g, b]| [b, g, r, 255]);
    let (green, outline) = (bgra(b'G'), bgra(b'o'));
    let cells = || p.picture.px.as_chunks::<4>().0.iter();
    let found = cells()
        .position(|c| green.is_some_and(|g| *c == g))
        .or_else(|| cells().position(|&c| c[3] != 0 && outline != Some(c)));
    if let Some(i) = found {
        let (i, w) = (i as i32, p.picture.w as i32);
        canvas.dot(p.x + i % w, p.floor - p.picture.h as i32 + i / w, [0xe8, 0xfa, 0xff], 255);
    }
}

/// A round firefly, three cells across.
fn firefly(canvas: &mut Canvas, x: i32, y: i32) {
    canvas.dot(x, y, [0xff, 0xff, 0xd2], 255);
    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        canvas.dot(x + dx, y + dy, [0xd6, 0xff, 0x6e], 110);
    }
}

/// The garden at `moment` for a bar `w` cells wide: `w` by [`ROWS`] cells. `rounded` says that the
/// bar's ends are round, as they are without the wooden frame.
pub fn scene(moment: Moment, w: u32, rounded: bool) -> Picture {
    let wide = w as i32;
    let mut canvas = Canvas { w: wide, px: vec![0; (w * ROWS * 4) as usize] };
    let pieces = pieces(moment, wide);
    let Moment { phase, season } = moment;
    if matches!(phase, Phase::Dusk | Phase::Night) {
        for p in pieces.iter().filter(|p| p.name == "lantern_on") {
            glow(&mut canvas, p.x + p.picture.w as i32 / 2, p.floor - 14);
        }
    }
    if season == Season::Winter {
        snow(&mut canvas, phase);
    }
    ground(&mut canvas, moment, rounded);
    // Petals fall on everything; fallen leaves lie behind what stands there.
    if season == Season::Autumn {
        for &(name, at) in LEAVES {
            if let Some(leaf) = picture(name, moment) {
                canvas.put(&leaf, column(at, wide), ABOVE + 1);
            }
        }
    }
    for p in &pieces {
        canvas.put(&p.picture, p.x, p.floor);
        if phase == Phase::Morning {
            dew(&mut canvas, p, moment);
        }
    }
    if let (Season::Spring, Some(light), Some(dark)) = (season, shade(b'P', moment, false), shade(b'p', moment, false)) {
        // Most petals lie on the grass; a few of the high ones are still falling.
        for (n, &(at, up)) in PETALS.iter().enumerate() {
            let falling = up > 0 && n % 6 == 2;
            let c = column(at, wide);
            let (x, y) = (c, if falling { ABOVE - up / 2 } else { ABOVE - grass_up(c) });
            canvas.dot(x, y, light, 255);
            canvas.dot(x + 1, y, light, 255);
            canvas.dot(x, y + 1, dark, 255);
        }
    }
    // Butterflies by day: place, and height above the edge in the drawing's pixels.
    let butterflies: &[(i32, i32)] = match (phase, season) {
        (Phase::Day, Season::Spring) => &[(300, 20), (1500, 16)],
        (Phase::Day, Season::Summer) => &[(300, 22), (636, 30)],
        _ => &[],
    };
    if let Some(butterfly) = picture("butterfly", moment) {
        for &(at, up) in butterflies {
            let x = column(at, wide);
            if x >= 0 && x + butterfly.w as i32 <= wide {
                canvas.put(&butterfly, x, ABOVE - up / 2);
            }
        }
    }
    let fireflies: &[(i32, i32)] = match (phase, season) {
        (_, Season::Winter) => &[],
        (Phase::Dusk, _) => &[(300, 26), (640, 34), (1590, 30)],
        (Phase::Night, _) => &[(196, 30), (232, 14), (290, 38), (470, 22), (660, 34), (1240, 26), (1590, 36)],
        _ => &[],
    };
    for &(at, up) in fireflies {
        let x = column(at, wide);
        if x >= 1 && x + 1 < wide {
            firefly(&mut canvas, x, ABOVE - up / 2);
        }
    }
    Picture { w, h: ROWS, px: canvas.px }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOURS: [u32; 4] = [6, 13, 18, 22];
    const DAYS: [u32; 4] = [1, 8, 15, 22];

    fn moments() -> impl Iterator<Item = Moment> {
        DAYS.into_iter().flat_map(|d| HOURS.map(|h| Moment::at(h, d)))
    }

    fn names(hour: u32, day: u32) -> Vec<&'static str> {
        pieces(Moment::at(hour, day), DRAWN).iter().map(|p| p.name).collect()
    }

    #[test]
    fn a_scene_is_34_rows_of_the_asked_width() {
        for moment in moments() {
            for w in [0, 1, 2, 40, 330, DRAWN as u32, 1900] {
                let p = scene(moment, w, false);
                assert_eq!((p.w, p.h), (w, ROWS));
                assert_eq!(p.px.len(), (w * ROWS * 4) as usize);
                assert!(p.px.chunks(4).all(|c| c[..3].iter().all(|&v| v <= c[3])), "premultiplied");
            }
            assert_eq!(scene(moment, 954, false), scene(moment, 954, false));
        }
    }

    #[test]
    fn the_drawn_width_keeps_every_piece() {
        for (day, list) in DAYS.into_iter().zip([SPRING, SUMMER, AUTUMN, WINTER]) {
            assert_eq!(names(13, day).len(), list.len(), "{day}");
        }
    }

    #[test]
    fn a_group_keeps_its_spacing_at_any_width() {
        for w in [700, DRAWN, 1700, 2560] {
            for (first, last) in GROUPS {
                assert_eq!(standing(last, w) - standing(first, w), (last - first) / 2, "{w}");
            }
        }
    }

    #[test]
    fn grass_lies_along_the_edge_except_in_winter() {
        for (day, green) in [(1, true), (8, true), (15, true), (22, false)] {
            let p = scene(Moment::at(13, day), 954, false);
            // The soil row is on the bar's first row, between any two pieces.
            let soil = (3..951).all(|x| p.px[(ABOVE as usize * 954 + x) * 4 + 3] == 255);
            if green {
                assert!(soil, "{day}");
            } else {
                // (BGRA.) The tips, blades and soil of the other three seasons.
                let grass = [0xb6dc58, 0x6fa536, 0x6b4527, 0x86c23e, 0x4a8a2e, 0x5e3b22, 0xecc055, 0xbc8430, 0x6b4224]
                    .map(|rgb: u32| {
                        let [_, r, g, b] = rgb.to_be_bytes();
                        [b, g, r, 255]
                    });
                assert!(!p.px.as_chunks::<4>().0.iter().any(|c| grass.contains(c)), "{day}");
            }
        }
    }

    #[test]
    fn grass_and_soil_follow_rounded_ends() {
        for day in [1, 8, 15] {
            let moment = Moment::at(13, day);
            let (square, round) = (scene(moment, 954, false), scene(moment, 954, true));
            let alpha = |p: &Picture, x: i32, y: i32| p.px[(y * 954 + x) as usize * 4 + 3];
            for x in [3, 4, 949, 950] {
                let top = ABOVE - grass_up(x);
                assert_eq!((alpha(&square, x, top), alpha(&round, x, top)), (255, 0), "{day} {x}");
                assert_eq!((alpha(&square, x, ABOVE + 1), alpha(&round, x, ABOVE + 1)), (0, 255), "{day} {x}");
            }
        }
    }

    #[test]
    fn narrow_bars_drop_pieces_and_keep_the_ends_apart() {
        for moment in moments() {
            for w in [0, 40, 120, 200, 330, 640] {
                let all = pieces(moment, w);
                assert!(all.iter().all(|p| p.x >= 0 && p.x + p.picture.w as i32 <= w), "{w}");
                assert!(w > 330 || all.len() < pieces(moment, DRAWN).len());
            }
        }
    }

    #[test]
    fn the_night_puts_the_hen_away_and_wakes_the_owl() {
        for day in DAYS {
            let night = names(22, day);
            assert!(night.contains(&"owl") && night.contains(&"catsleep") && night.contains(&"lantern_on"), "{day}");
            assert!(!night.contains(&"hen") && !night.contains(&"cat"), "{day}");
            assert!(!names(13, day).contains(&"owl"));
        }
        assert!(names(13, 1).contains(&"hen") && names(13, 1).contains(&"lantern_off"));
        assert!(names(6, 1).contains(&"can") && names(6, 8).contains(&"can") && !names(6, 15).contains(&"can"));
        assert!(names(6, 1).contains(&"tulipshut") && !names(6, 1).contains(&"tulip"));
        assert!(names(22, 8).contains(&"sunshut") && names(6, 8).contains(&"sunflower"));
    }

    #[test]
    fn morning_leaves_dew_on_the_plants() {
        let dew = [0xff, 0xfa, 0xe8, 255];
        for day in [1, 8, 15] {
            assert!(scene(Moment::at(6, day), 954, false).px.chunks(4).any(|c| c == dew), "{day}");
            assert!(!scene(Moment::at(13, day), 954, false).px.chunks(4).any(|c| c == dew), "{day}");
        }
    }

    #[test]
    fn snow_stays_white_after_dark() {
        // (BGRA.) The lit tops of the snow at dusk and night, on the ground and on the snowman.
        for (hour, lit) in [(18, [0xf2, 0xf2, 0xfb, 255]), (22, [0xf8, 0xe6, 0xdd, 255])] {
            let moment = Moment::at(hour, 22);
            assert!(scene(moment, 954, false).px.chunks(4).any(|c| c == lit), "{hour}");
            assert!(picture("snowman", moment).unwrap().px.chunks(4).any(|c| c == lit), "{hour}");
        }
    }

    #[test]
    fn a_lit_lamp_glows_only_at_dusk_and_night() {
        // The glow is the only warm see-through light: half-clear pixels near the left lantern.
        let glows = |moment| {
            let p = scene(moment, DRAWN as u32, false);
            (0..ROWS as usize).any(|y| (50..80).any(|x| p.px[(y * DRAWN as usize + x) * 4 + 3] == 105))
        };
        for moment in moments() {
            assert_eq!(glows(moment), matches!(moment.phase, Phase::Dusk | Phase::Night), "{moment:?}");
        }
    }
}
