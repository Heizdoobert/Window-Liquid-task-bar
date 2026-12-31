//! Sprites for the decor, and the season and time of day that colour them. The art is this
//! project's own: cosy farm pixel art as character grids, one letter a cell, `.` clear.

/// The time of day: 5-7, 8-16, 17-18, and the night from 19 to 4.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Morning,
    Day,
    Dusk,
    Night,
}

/// The week of the month: days 1-7, 8-14, 15-21, and 22 to the end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub phase: Phase,
    pub season: Season,
}

impl Moment {
    /// `hour` 0-23, `day` of the month 1-31. Any other hour is Night, any other day Winter.
    pub fn at(hour: u32, day: u32) -> Moment {
        let phase = match hour {
            5..=7 => Phase::Morning,
            8..=16 => Phase::Day,
            17..=18 => Phase::Dusk,
            _ => Phase::Night,
        };
        let season = match day {
            1..=7 => Season::Spring,
            8..=14 => Season::Summer,
            15..=21 => Season::Autumn,
            _ => Season::Winter,
        };
        Moment { phase, season }
    }

    /// `"22-9"` is hour 22, day 9.
    pub fn parse(text: &str) -> Option<Moment> {
        let (hour, day) = text.split_once('-')?;
        let (hour, day) = (hour.parse().ok()?, day.parse().ok()?);
        (hour <= 23 && (1..=31).contains(&day)).then(|| Moment::at(hour, day))
    }
}

/// A sprite's picture: `w` by `h` cells, premultiplied BGRA, one pixel a cell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// A letter's colour at noon in summer. `1` to `4` are light sources.
fn colour(c: u8) -> Option<u32> {
    Some(match c {
        b'o' => 0x3b2018,
        b'G' => 0xb4de4e,
        b'g' => 0x6fae34,
        b'h' => 0x3d7a2c,
        b'R' => 0xf7765a,
        b'r' => 0xd5402f,
        b's' => 0x962624,
        b'Y' | b'1' => 0xffe57a,
        b'y' | b'3' => 0xf5bd30,
        b'z' | b'Z' | b'4' => 0xc87f1c,
        b'W' => 0xd99a55,
        b'w' => 0xab6c34,
        b'v' => 0x74431f,
        b'C' | b'2' => 0xfff6e0,
        b'c' => 0xead8b4,
        b'd' => 0xbfa57e,
        b'M' => 0xcfd0cc,
        b'm' => 0x96979b,
        b'n' | b'N' => 0x5f6070,
        b'B' => 0xb6e8f2,
        b'b' => 0x5cb8dc,
        b'q' => 0x3079ae,
        b'P' => 0xffc0c8,
        b'p' => 0xee7f9c,
        b'O' => 0xffad45,
        b'e' => 0xea7420,
        b'f' => 0xad4a16,
        b'k' => 0x2a1614,
        b'X' => 0xffffff,
        _ => return None,
    })
}

/// A letter's colour at `moment`: the season changes the three leaf greens, then the time of day
/// shades everything but the light sources. `bright` lifts the night for what would get lost in it.
pub(crate) fn shade(c: u8, moment: Moment, bright: bool) -> Option<[u8; 3]> {
    let leaf = match moment.season {
        Season::Spring => Some([0xc4ea60, 0x7cbc3c, 0x468a30]),
        Season::Summer => None,
        Season::Autumn => Some([0xe8b53c, 0xc4772a, 0x8c4a22]),
        Season::Winter => Some([0x9cc2a8, 0x5f8f80, 0x3c6462]),
    };
    let rgb = match (leaf, c) {
        (Some(l), b'G') => l[0],
        (Some(l), b'g') => l[1],
        (Some(l), b'h') => l[2],
        _ => colour(c)?,
    };
    let lit = (b'1'..=b'4').contains(&c);
    Some(tinted(rgb, if lit { Phase::Day } else { moment.phase }, bright))
}

/// `rgb` as the time of day shades it.
pub(crate) fn tinted(rgb: u32, phase: Phase, bright: bool) -> [u8; 3] {
    let [_, r, g, b] = u32::to_be_bytes(rgb);
    let tint: Option<([u32; 3], [u32; 3])> = match phase {
        Phase::Morning => Some(([100, 95, 95], [6, 2, 6])),
        Phase::Day => None,
        Phase::Dusk => Some(([104, 84, 68], [8, 0, 0])),
        Phase::Night if bright => Some(([78, 86, 100], [22, 26, 40])),
        Phase::Night => Some(([60, 72, 96], [8, 16, 34])),
    };
    let Some((mul, add)) = tint else { return [r, g, b] };
    let of = |v: u8, i: usize| (u32::from(v) * mul[i] / 100 + add[i]).min(255) as u8;
    [of(r, 0), of(g, 1), of(b, 2)]
}

/// The snowman's white and its shaded side from dusk on: soft blue-white, as the snow is, and
/// not the night's tint, which turns white into a water blue.
fn snowman(c: u8, phase: Phase) -> Option<[u8; 3]> {
    let rgb = match (phase, c) {
        (Phase::Dusk, b'X') => 0xfbf2f2,
        (Phase::Dusk, b'c') => 0xd2cce0,
        (Phase::Night, b'X') => 0xdde6f8,
        (Phase::Night, b'c') => 0xacbbe0,
        _ => return None,
    };
    let [_, r, g, b] = u32::to_be_bytes(rgb);
    Some([r, g, b])
}

/// `rgb` by night with its hue kept.
fn dim(rgb: u32) -> [u8; 3] {
    let [_, r, g, b] = rgb.to_be_bytes();
    let of = |v: u8, mul: u32, add: u32| (u32::from(v) * mul / 100 + add).min(255) as u8;
    [of(r, 84, 12), of(g, 80, 10), of(b, 76, 16)]
}

/// The sprite called `name` at `moment`, outlined and cut to what shows.
pub fn picture(name: &str, moment: Moment) -> Option<Picture> {
    let grid = SPRITES.iter().find(|s| s.0 == name)?.1;
    let bright = matches!(name, "tulipshut" | "daisyshut" | "sunshut" | "catsleep");
    // One cell of room all round for the outline.
    let (w, h) = (grid[0].len() + 2, grid.len() + 2);
    let mut cells = vec![None; w * h];
    for (y, row) in grid.iter().enumerate() {
        for (x, c) in row.bytes().enumerate() {
            // The snowman takes the soft colours of the snow he stands on. The awake cat and the
            // unlit lantern have nothing lit and little that is pale: the night's blue would
            // leave them a dull blue-grey, so they keep their own hues, only dimmer.
            let own = match name {
                "snowman" => snowman(c, moment.phase),
                "cat" | "lantern_off" if moment.phase == Phase::Night => colour(c).map(dim),
                _ => None,
            };
            cells[(y + 1) * w + x + 1] = own.or_else(|| shade(c, moment, bright));
        }
    }
    let outline = match name {
        "grass" | "grass2" | "sprout" => Some([0x2f, 0x3f, 0x1e]),
        _ => shade(b'o', moment, false),
    };
    let filled = cells.clone();
    let is = |x: usize, y: usize| x < w && y < h && filled[y * w + x].is_some();
    for y in 0..h {
        for x in 0..w {
            if !is(x, y) && (is(x.wrapping_sub(1), y) || is(x + 1, y) || is(x, y.wrapping_sub(1)) || is(x, y + 1)) {
                cells[y * w + x] = outline;
            }
        }
    }
    let shown = || (0..w * h).filter(|&i| cells[i].is_some());
    let (left, right) = (shown().map(|i| i % w).min()?, shown().map(|i| i % w).max()?);
    let (top, bottom) = (shown().next()? / w, shown().next_back()? / w);
    let mut px = Vec::with_capacity((right - left + 1) * (bottom - top + 1) * 4);
    for y in top..=bottom {
        for x in left..=right {
            // Cells are solid or clear, so premultiplying changes nothing.
            px.extend_from_slice(&cells[y * w + x].map_or([0; 4], |[r, g, b]| [b, g, r, 255]));
        }
    }
    Some(Picture { w: (right - left + 1) as u32, h: (bottom - top + 1) as u32, px })
}

/// `picture`'s pixels with each cell a `k` by `k` square. Empty for `k` 0 or no width.
pub fn enlarge(picture: &Picture, k: u32) -> Vec<u8> {
    let k = k as usize;
    let mut out = Vec::with_capacity(picture.px.len() * k * k);
    if k == 0 || picture.w == 0 {
        return out;
    }
    for row in picture.px.chunks(picture.w as usize * 4) {
        let line: Vec<u8> = row.chunks(4).flat_map(|p| p.repeat(k)).collect();
        for _ in 0..k {
            out.extend_from_slice(&line);
        }
    }
    out
}

/// The side of a cell in pixels on a bar `bar_px` pixels high. All the decor uses it.
pub fn cell(bar_px: f32) -> u32 {
    ((bar_px / 24.0) as u32).max(1)
}

/// What can stand on the shelf: the sprite's name (as `config.toml` has it) and its label.
pub const SHELF: [(&str, &str); 12] = [
    ("pot", "Plant pot"),
    ("cactus", "Cactus"),
    ("chest", "Chest"),
    ("tank", "Fish tank"),
    ("crops", "Vegetables"),
    ("scarecrow", "Scarecrow"),
    ("lantern", "Lantern"),
    ("cat", "Cat"),
    ("hen", "Hen"),
    ("can", "Watering can"),
    ("mushroom", "Mushroom"),
    ("pumpkin", "Pumpkin"),
];

/// The sprite a shelf item is drawn with at `phase`: the lantern is lit from dusk and the cat
/// sleeps at night.
pub fn shelf_sprite(name: &str, phase: Phase) -> &str {
    match (name, phase) {
        ("lantern", Phase::Dusk | Phase::Night) => "lantern_on",
        ("lantern", _) => "lantern_off",
        ("cat", Phase::Night) => "catsleep",
        _ => name,
    }
}

/// A shelf item at `moment`: the time of day shades it, but its greens stay summer's all year.
pub fn shelf_picture(name: &str, moment: Moment) -> Option<Picture> {
    picture(shelf_sprite(name, moment.phase), Moment { season: Season::Summer, ..moment })
}

/// The cells `name` takes on the shelf: the widest and tallest of its forms in any phase, so
/// that it keeps its place when its sprite changes.
pub fn shelf_cells(name: &str) -> Option<(u32, u32)> {
    [Phase::Morning, Phase::Day, Phase::Dusk, Phase::Night]
        .into_iter()
        .filter_map(|phase| shelf_picture(name, Moment { phase, season: Season::Summer }))
        .map(|p| (p.w, p.h))
        .reduce(|a, b| (a.0.max(b.0), a.1.max(b.1)))
}

/// Every sprite by name.
pub const SPRITES: &[(&str, &[&str])] = &[
    ("grass", &[
        ".....G......",
        "..G..G...g..",
        "..G..gh..g..",
        "G..g.gh.gh..",
        ".g.gGgh.g.G.",
        ".gGggghggGg.",
        "ghgghghghghh",
    ]),
    ("grass2", &[
        "...G....",
        ".G.g..G.",
        ".g.gG.g.",
        ".gGggGh.",
        "ggghghhh",
    ]),
    ("tulip", &[
        ".R..R..r.",
        ".RR.Rr.r.",
        ".RRRRrrrs",
        ".RRrrrrss",
        "..Rrrrss.",
        "...rrss..",
        "....g....",
        ".G..g....",
        ".GG.g..h.",
        "..Gggg.hh",
        "..gggghh.",
        "....ghh..",
        "....g....",
    ]),
    ("daisy", &[
        "...CC....",
        ".C.CC.C..",
        ".CCcccCC.",
        "CCcYYycCC",
        "CCcYyzcCd",
        ".CCcccCd.",
        ".C.Cc.d..",
        "....g....",
        "..G.g....",
        "..GggG...",
        "...gghh..",
        "....g....",
    ]),
    ("bluebell", &[
        ".bb....bb.",
        "bBBq..bBBq",
        "bBYq..bBYq",
        ".qq.bb.qq.",
        "..gbBBqg..",
        "..gbBYqg..",
        "..g.qq.g..",
        ".Gg.g..gG.",
        ".GGgg.gGh.",
        "..Gghgghh.",
        "....gg....",
    ]),
    ("fence", &[
        ".WW.......WW....",
        ".Wwv......Wwv...",
        ".Wwv......Wwv...",
        "WWwwWWWWWWWwwWWW",
        "wwwwwwwwwwwwwwww",
        ".Wwv......Wwv...",
        ".Wwv......Wwv...",
        "WWwwWWWWWWWwwWWW",
        "vvvvvvvvvvvvvvvv",
        ".Wwv......Wwv...",
        ".Wwv......Wwv...",
        ".wvv......wvv...",
    ]),
    ("lantern", &[
        ".....nn.....",
        "....n..n....",
        "...MMmmnn...",
        "..MMmmmmnn..",
        "..nnnnnnnn..",
        "...mYYYYn...",
        "...mYCCyn...",
        "...mYCYyn...",
        "...mYYyzn...",
        "...myyzzn...",
        "..MmmmmmnN..",
        "..nnnnnnnn..",
        ".....Wv.....",
        ".....Wv.....",
        ".....Wv.....",
        ".....Wv.....",
        ".....Wv.....",
        "....WWvv....",
    ]),
    ("mushroom", &[
        "....RRRr.....",
        "..RRCCrrrr...",
        ".RRRCCrrCCr..",
        ".RCRrrrrCcrr.",
        "RCCrrrrrrrrrs",
        "Rrrrrrrrrssss",
        ".sssddddssss.",
        "....CCccd....",
        "....CCccd....",
        "...CCCccdd...",
        "...CCcccdd...",
    ]),
    ("hen", &[
        "..........rr....",
        ".........rrrs...",
        ".........CCCc...",
        ".C.......CCkCc..",
        ".CC......CCCCyz.",
        ".CCC....CCCCcr..",
        ".CCCCCCCCCCCcr..",
        ".CCCCCCCCCCccc..",
        "..CCCccccCCcc...",
        "..CCCCccccccd...",
        "...cCCCCcccdd...",
        "....ccccdddd....",
        "......y...y.....",
        "......y...y.....",
        ".....yz..yz.....",
    ]),
    ("cat", &[
        "..O.....O.....",
        "..OO...OO.....",
        "..OPOOOPe.....",
        "..OOOOOOe.....",
        "..OkOOOke.....",
        "..OOCpCee.....",
        "...OCCCe......",
        "...OOOOee.....",
        "..OOCCOOee....",
        "..OOCCCOOe....",
        "..OOCCCOeef...",
        "..OOOCCOeef...",
        "..OOeOOeeef.ff",
        "..OOeOOeeef..e",
        "..CCeCCeefffee",
    ]),
    ("catsleep", &[
        "...O...O...........",
        "...OO.OO...........",
        "..OPOOOPOOOOOee....",
        "..OOOOOOOfOOfOeee..",
        ".OOkkOkkOfOOfOOee..",
        ".OOOCpCOOOfOOfOeef.",
        ".OOCCCCOOOOOOOOeef.",
        "..OCCCOOOOOOOOeeef.",
        "..CCeeeeeeOOOOOOef.",
        "...CCfffffffeeeff..",
    ]),
    ("sunflower", &[
        "....Y.Y.Y....",
        "..Y.YyYyY.Y..",
        "..YYyyyyyYY..",
        ".YYyvvvvvyYz.",
        "..yvwvwvvvyz.",
        ".YyvvwvvvvyZ.",
        "..yvwvvvvvyz.",
        ".Yyyvvvvvyyz.",
        "..zzyyyyyzz..",
        "..z.zzgzz.z..",
        "......g......",
        ".GG...g......",
        ".GGGg.g......",
        "..Gggggg.....",
        "......g..GG..",
        "......gGGGh..",
        "......ggghh..",
        "......g......",
        "......g......",
    ]),
    ("pot", &[
        "......G.......",
        ".....GGg......",
        "..G..Ggg..G...",
        ".GGg.Ggh.Ggg..",
        ".Gggg.g.Gggh..",
        "..gggghggghh..",
        "G..gghgghh..g.",
        "GGg..ggh..Ggg.",
        ".gggg.g.Ggghh.",
        "..hhhhghhhhh..",
        "..WWWWWWWwww..",
        "..OOOeeeeefv..",
        "...OOeeeeff...",
        "...OOeeeeff...",
        "....Oeeeff....",
        "....eefffv....",
    ]),
    ("cactus", &[
        ".....GG.....",
        "....GGgh....",
        "....GCgh....",
        "....Gggh....",
        ".GG.Gggh....",
        ".Ggh.Cgh.GG.",
        ".Ggh.Gghhggh",
        ".GgggGggh.gh",
        "..hhhGCghGgh",
        "....GgghGgh.",
        "....Gggghh..",
        "..CCcccccd..",
        "..BBbbbbqq..",
        "...Bbbbbq...",
        "...Bbbbqq...",
        "....bbqq....",
    ]),
    ("chest", &[
        "...WWWWWWWWWWww...",
        "..WYWWWWWWWWwYww..",
        ".WWYwwwwwwwwwYwwv.",
        ".WwYwwwwwwwwwYwvv.",
        ".wwYvvvvvvvvvYvvv.",
        ".zzzzzzYYYzzzzzzz.",
        ".WWYwwwYnYwwwYwvv.",
        ".WwYwwwyyzwwwYwvv.",
        ".wwYwwwwwwwwwYwvv.",
        ".WwYwwwwwwwwvYvvv.",
        ".wvYvvvvvvvvvYvvv.",
        ".zzz.........zzz..",
    ]),
    ("crops", &[
        "....G.........GG..........G.G.....",
        "..G.Gg.......GGGg.........GGg.....",
        "..Gggg......GGgggh.....G..Gg.g....",
        "...Ggh.....GGgGgghh.....GgggG.....",
        "....gh.....Ggggghhh......ggh......",
        "....Oe......gghhhh.......Rrs......",
        "...OOef......hhhh.......RRrrs.....",
        ".WWWWWWWWWWWWWWWWWWWWWWWWWWWWwwww.",
        ".wvwvwvvwwwvwvwwvwwwvvwwwvwwwvwvv.",
        ".WWwwwwwwwwwwvwwwwwwwwwvwwwwwwvvv.",
        ".wwwwvwwwwwwwwwwwwvwwwwwwwwwwwvvv.",
        ".vvvvvvvvvvvvvvvvvvvvvvvvvvvvvvvv.",
    ]),
    ("tank", &[
        ".MMMMMMMMMMMMMMMMMMMMMMmm.",
        ".nnnnnnnnnnnnnnnnnnnnnnnn.",
        ".XBBBBBBBBBBBBBBBBBBBBBBb.",
        ".XBbbbbbbbbbbbbBbbbbbbbbq.",
        ".XBbbbbbOOebbbbbbbbbbbbbq.",
        ".XbbebbOOkOebbbbbbbbgbbbq.",
        ".BbbeeOOOOeebbbBbbbbGbbbq.",
        ".BbbebbOeeebbbbbbbbbgbbbq.",
        ".BbbbbbbbbbbbbbbbRrbGgbbq.",
        ".Bbbgbbbbbbbbbrrkrbrbgbbq.",
        ".bbGgbbbbbbbbbbbRrrrbGbbq.",
        ".bbbgGbbbbbbbbbbbbbbgbbbq.",
        ".bggbgbbMMbbbbbbbbbbggbbq.",
        ".CcdCcccMmncCdcccCccdcCcd.",
        ".cCcdccdmnndccCcdccCccdcc.",
        ".WWWWWWWWWWWWWWWWWWWWwwww.",
        ".wvvvvvvvvvvvvvvvvvvvvvvv.",
    ]),
    ("scarecrow", &[
        ".......yyyz.......",
        "......YYyyyz......",
        "......rrrrrs......",
        "...YYYYyyyyyyzz...",
        "......CCccc.......",
        ".....CCkcckd......",
        ".....CCcccdd......",
        "......cfffd.......",
        "y.....rrrrs.....y.",
        "yybbbbRrrrrbqqqqzz",
        "y.bbbbrRrrsqqqq.z.",
        "......rrRrs.......",
        "......rRrrs.......",
        "......bbbqq.......",
        "......bq.bq.......",
        "......yz.yz.......",
        "........Wv........",
        ".......WWvv.......",
    ]),
    ("can", &[
        ".....MMMm........",
        "....M....m.......",
        "MM..M....m.......",
        ".MmMMMMMMMmn.....",
        "..mMMBbbbbqnMMm..",
        "...MBbbbbbqn...m.",
        "....BbbbbbqqbbqM.",
        "....BbbbbbqqMm.m.",
        "....BbbbbbqqMmmm.",
        "....bbbbbqqq.....",
        ".....qqqqqq......",
    ]),
    ("pumpkin", &[
        ".......gh.......",
        ".......g........",
        "...OOOfgfOOee...",
        ".OOOeOOOOefOeef.",
        ".OYOeOOOOefOeef.",
        "OOOefOOOeefOeeff",
        "OOOefOOOeefeefff",
        "OOeefOOeeefeefff",
        ".Oeefeeeeefefff.",
        "..eeffeeefffff..",
        "....ffffffff....",
    ]),
    ("snowman", &[
        ".....nnnn.....",
        ".....nnnn.....",
        "...nnnnnnnn...",
        ".....XXXc.....",
        "....XXkXkc....",
        "....XXXOOeff..",
        "....cXXXcc....",
        "....rrrrrs....",
        "...XXXXXrscc..",
        "..XXXXkXXccc..",
        "..XXXXXXXcccd.",
        "..XXXXkXccccd.",
        "..XXXXXXccccd.",
        "...cXXcccdd...",
        "....ccddd.....",
    ]),
    ("sheaf", &[
        "..Y...Y..y....",
        ".Y.Y..Y.y..y..",
        "..Y.Y.y.y.y.z.",
        "..yY.Yyyy.yz..",
        "...yYYyyyyz...",
        "....YYyyzz....",
        "....rrrrrs....",
        "....YYyyzz....",
        "...YYzyyzzz...",
        "...Yyzyyzyz...",
        "..YYyzyyzyzz..",
        "..Yyzyyzyyzz..",
        ".YyyzyyzyyzZz.",
    ]),
    ("sprout", &[
        ".GG....GG.",
        "GGGg..GGGg",
        ".gggh.ggh.",
        "....gggh..",
        ".....g....",
        ".....g....",
    ]),
    ("leaf", &[
        "..Oe.",
        "OOeef",
        ".ff..",
    ]),
    ("leafr", &[
        ".rR..",
        "rrRRs",
        "..ss.",
    ]),
    ("tree", &[
        "......PPPP.......",
        "....PPCPPPPp.....",
        "..PPPPPPPPPPpp...",
        ".PCPPPPPPpPPPPp..",
        ".PPPPpPPPPPPCPpp.",
        "PPPPPPPPPPPPPPPpp",
        "PPpPPPCPPPpPPPppp",
        ".PPPPPPPPPPPPppp.",
        ".ppPPpPPvPPppppp.",
        "..ppppppWvppppp..",
        "....ppp.Wv.pp....",
        "......v.Wv.v.....",
        ".......vWvv......",
        "........Wv.......",
        "........Wv.......",
        ".......WWvv......",
    ]),
    ("berry", &[
        "......GGG......",
        "...GGGGGggg....",
        "..GGRGGGGgggg..",
        ".GGRrsGggRgggg.",
        ".GGGsGgggrsgRg.",
        "GGgggggRggggrsg",
        "GgRgggRrsggggg.",
        "gGrsgggsggRgggh",
        ".gsggRggggrsghh",
        "..gggrsghgghhh.",
        "...hggshhhhhh..",
        "....hhhhhhhh...",
        ".....Wv..Wv....",
        ".....Wv..Wv....",
    ]),
    ("melon", &[
        ".....hg..............",
        "....h................",
        "..GGhGgg.............",
        ".GGhgghGgh....r......",
        "GGghgghGghh..rRr.....",
        "GGghgghGghh..rRr.....",
        "GghGgghgGhh.rRkRr....",
        "GghGgghgGhh.RRRRRr...",
        "ghghgghghhh.rRkRkRr..",
        ".hhghhghhh.CCrrrrrrC.",
        "..hhhhhhh..gGGGGGGgh.",
        ".............gggghh..",
    ]),
    ("pine", &[
        ".......G.......",
        "......GGg......",
        ".....GGggh.....",
        "....GCGgghh....",
        "......Ggg......",
        ".....GGggh.....",
        "...GGGggghhh...",
        "..CCGgggghhCC..",
        ".....GGggh.....",
        "....GGggghh....",
        "..GGGgggghhhh..",
        ".CCCggggghhCCC.",
        ".......Wv......",
        ".......Wv......",
        "......WWvv.....",
    ]),
    ("owl", &[
        ".w........v.",
        ".wW......wv.",
        ".wwWWWWWwwv.",
        ".wCCCwwCCCv.",
        ".C1kCCCC1kC.",
        ".CkkCyzCkkC.",
        ".wCCCzzCCCv.",
        ".wwwcccccvv.",
        ".vwcwcwcwcv.",
        ".vwcccccccv.",
        "..vwcwcwcv..",
        "...vvvvvv...",
        "....y..y....",
    ]),
    ("butterfly", &[
        ".OO.....OO.",
        "OOYe...eYOf",
        "OeOOe.eOOef",
        ".eOOOkOOef.",
        "..OeOkOef..",
        ".PPeOkOeff.",
        ".Pp..k..pf.",
    ]),
    ("tulipshut", &[
        "....r.....",
        "...RRs....",
        "..RRrrs...",
        "..RRrrs...",
        "..RRrrs...",
        "...rrs....",
        "....g.....",
        "....g..h..",
        ".G..g.gh..",
        ".GG.g.gh..",
        "..GGggh...",
        "...ggh....",
        "....g.....",
    ]),
    ("daisyshut", &[
        "....c....",
        "...CCd...",
        "..cCCcd..",
        "..gCcgd..",
        "...ggg...",
        "....g....",
        "....g....",
        "..G.g....",
        "..GggG...",
        "...gghh..",
        "....g....",
    ]),
    ("sunshut", &[
        ".......gg....",
        "......g..g...",
        "....zz...g...",
        "...gggz..g...",
        "..ggyggz.g...",
        "..gzyyzg.g...",
        "...zzzz..g...",
        ".........g...",
        ".GG.....g....",
        ".GGGg..g.....",
        "..Gggggg.....",
        "......g..GG..",
        "......gGGGh..",
        "......ggghh..",
        "......g......",
        "......g......",
    ]),
    ("tallbloom", &[
        ".R..R..r.",
        ".RR.Rr.r.",
        ".RRRRrrrs",
        ".RRrrrrss",
        "..Rrrrss.",
        "...rrss..",
        "....g....",
        ".G..g....",
        ".GG.g..h.",
        "..Gggg.hh",
        "..gggghh.",
        "....ghh..",
        "....g....",
        "....g....",
        "....g....",
    ]),
    ("maple", &[
        "......OOOO.......",
        "....OOYOOOOe.....",
        "..OOOOOOOOOOee...",
        ".OYOOOOOOeOOOOe..",
        ".OOOOeOOOOOOYOee.",
        "OOOOOOOOOOOOOOOee",
        "OOeOOOYOOOeOOOeee",
        ".OOOOOOOOOOOOeee.",
        ".eeOOeOOvOOeeeee.",
        "..eeeeeeWveeeee..",
        "....eee.Wv.ee....",
        "......v.Wv.v.....",
        ".......vWvv......",
        "........Wv.......",
        "........Wv.......",
        ".......WWvv......",
    ]),
    ("lantern_off", &[
        ".....nn.....",
        "....n..n....",
        "...MMmmnn...",
        "..MMmmmmnn..",
        "..nnnnnnnn..",
        "...mmmmmn...",
        "...mmMMnn...",
        "...mmMmnn...",
        "...mmmnnn...",
        "...mnnnnn...",
        "..MmmmmmnN..",
        "..nnnnnnnn..",
        ".....Wv.....",
        ".....Wv.....",
        ".....Wv.....",
        ".....Wv.....",
        ".....Wv.....",
        "....WWvv....",
    ]),
    ("lantern_on", &[
        ".....nn.....",
        "....n..n....",
        "...MMmmnn...",
        "..MMmmmmnn..",
        "..nnnnnnnn..",
        "...m1111n...",
        "...m1223n...",
        "...m1213n...",
        "...m1134n...",
        "...m3344n...",
        "..MmmmmmnN..",
        "..nnnnnnnn..",
        ".....Wv.....",
        ".....Wv.....",
        ".....Wv.....",
        ".....Wv.....",
        ".....Wv.....",
        "....WWvv....",
    ]),
];

#[cfg(test)]
mod tests {
    use super::*;

    const HOURS: [u32; 4] = [6, 13, 18, 22];
    const DAYS: [u32; 4] = [1, 8, 15, 22];

    /// `#rrggbb` of a letter at an hour in summer.
    fn hex(c: u8, hour: u32) -> String {
        let [r, g, b] = shade(c, Moment::at(hour, 8), false).unwrap();
        format!("{r:02x}{g:02x}{b:02x}")
    }

    #[test]
    fn every_shelf_item_has_a_picture_at_every_moment_no_taller_than_the_shelf() {
        for (name, _) in SHELF {
            for hour in HOURS {
                let m = Moment::at(hour, 1);
                let p = picture(shelf_sprite(name, m.phase), m).unwrap();
                assert!(p.h <= 21, "{name}: {}", p.h);
            }
        }
        assert_eq!(shelf_sprite("cat", Phase::Night), "catsleep");
        assert_eq!((shelf_sprite("lantern", Phase::Dusk), shelf_sprite("lantern", Phase::Day)), ("lantern_on", "lantern_off"));
    }

    #[test]
    fn grids_are_whole_named_once_and_use_known_letters() {
        for (i, (name, grid)) in SPRITES.iter().enumerate() {
            assert!(!grid.is_empty(), "{name}");
            for row in *grid {
                assert_eq!(row.len(), grid[0].len(), "{name}: {row}");
                assert!(row.bytes().all(|c| c == b'.' || colour(c).is_some()), "{name}: {row}");
            }
            assert!(SPRITES[..i].iter().all(|s| s.0 != *name), "{name}");
        }
        assert_eq!(SPRITES.len(), 38);
    }

    #[test]
    fn hours_give_phases_and_days_give_seasons() {
        use Phase::*;
        use Season::*;
        for (hour, phase) in [(0, Night), (4, Night), (5, Morning), (7, Morning), (8, Day), (16, Day), (17, Dusk), (18, Dusk), (19, Night), (23, Night), (24, Night), (u32::MAX, Night)] {
            assert_eq!(Moment::at(hour, 1).phase, phase, "{hour}");
        }
        for (day, season) in [(1, Spring), (7, Spring), (8, Summer), (14, Summer), (15, Autumn), (21, Autumn), (22, Winter), (28, Winter), (31, Winter), (0, Winter), (32, Winter), (u32::MAX, Winter)] {
            assert_eq!(Moment::at(12, day).season, season, "{day}");
        }
    }

    #[test]
    fn the_week_turns_at_midnight() {
        assert_eq!(Moment::at(23, 7), Moment { phase: Phase::Night, season: Season::Spring });
        assert_eq!(Moment::at(0, 8), Moment { phase: Phase::Night, season: Season::Summer });
    }

    #[test]
    fn cell_is_a_twenty_fourth_of_the_bar() {
        for (px, k) in [(48.0, 2), (60.0, 2), (72.0, 3), (96.0, 4), (36.0, 1), (56.0, 2), (10.0, 1)] {
            assert_eq!(cell(px), k, "{px}");
        }
    }

    #[test]
    fn parse_takes_hour_and_day_in_range() {
        assert_eq!(Moment::parse("22-30"), Some(Moment::at(22, 30)));
        assert_eq!(Moment::parse("22-9"), Some(Moment { phase: Phase::Night, season: Season::Summer }));
        assert_eq!(Moment::parse("0-31"), Some(Moment::at(0, 31)));
        for bad in ["", "24-1", "5-0", "5-32", "-1-5", "5", "x"] {
            assert_eq!(Moment::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn colours_follow_season_and_time_of_day() {
        assert_eq!(hex(b'o', 6), "41201c");
        assert_eq!(hex(b'o', 17), "451a10");
        assert_eq!(hex(b'o', 22), "2b2739");
        assert_eq!(hex(b'g', 22), "4a8d53");
        assert_eq!(hex(b'g', 13), "6fae34");
        assert_eq!(hex(b'X', 17), "ffd6ad");
        for hour in HOURS {
            assert_eq!(hex(b'1', hour), "ffe57a");
        }
        let greens = DAYS.map(|d| shade(b'G', Moment::at(13, d), false).unwrap());
        assert_eq!(greens, [[0xc4, 0xea, 0x60], [0xb4, 0xde, 0x4e], [0xe8, 0xb5, 0x3c], [0x9c, 0xc2, 0xa8]]);
    }

    #[test]
    fn shelf_items_keep_their_greens_and_their_place() {
        for (name, _) in SHELF {
            let (w, h) = shelf_cells(name).unwrap();
            for hour in [6, 13, 18, 23] {
                let summer = shelf_picture(name, Moment::at(hour, 8)).unwrap();
                assert!(summer.w <= w && summer.h <= h, "{name} at {hour}");
                for day in [1, 15, 22] {
                    assert_eq!(shelf_picture(name, Moment::at(hour, day)).unwrap(), summer, "{name} at {hour}-{day}");
                }
            }
        }
        let width = |hour| shelf_picture("cat", Moment::at(hour, 1)).unwrap().w;
        assert_eq!(shelf_cells("cat").unwrap().0, width(13).max(width(23)));
        assert!(width(13) != width(23));
    }

    #[test]
    fn the_awake_cat_and_the_unlit_lantern_keep_their_hues_at_night() {
        let has = |name, rgb: [u8; 3]| picture(name, Moment::at(22, 8)).unwrap().px.chunks(4).any(|c| c == [rgb[2], rgb[1], rgb[0], 255]);
        // The cat's orange and the lantern post's wood stay warm.
        for (name, c) in [("cat", 0xffad45), ("lantern_off", 0xd99a55)] {
            let [r, g, b] = dim(c);
            assert!(r > g && g > b, "{name}");
            assert!(has(name, [r, g, b]), "{name}");
        }
    }

    #[test]
    fn pictures_are_outlined_and_cut_to_what_shows() {
        let noon = Moment::at(13, 8);
        let lantern = picture("lantern", noon).unwrap();
        assert_eq!((lantern.w, lantern.h), (10, 20));
        let tank = picture("tank", noon).unwrap();
        assert_eq!((tank.w, tank.h), (26, 19));
        let outline = [0x18, 0x20, 0x3b, 255];
        assert!(lantern.px[..10 * 4].chunks(4).all(|p| p == outline || p == [0; 4]));
        // Grass has its own outline, the same at night.
        for hour in HOURS {
            let grass = picture("grass", Moment::at(hour, 8)).unwrap();
            assert!(grass.px.chunks(4).any(|p| p == [0x1e, 0x3f, 0x2f, 255]));
        }
        assert_eq!(picture("nothing", noon), None);
    }

    #[test]
    fn closed_flowers_and_the_sleeping_cat_are_brighter_at_night() {
        let night = Moment::at(22, 8);
        // (The awake cat and the unlit lantern are not tinted: see the test below.)
        for (name, _) in SPRITES.iter().filter(|s| !["cat", "lantern_off"].contains(&s.0)) {
            let bright = ["tulipshut", "daisyshut", "sunshut", "catsleep"].contains(name);
            let (grid, p) = (SPRITES.iter().find(|s| s.0 == *name).unwrap().1, picture(name, night).unwrap());
            let c = grid.iter().flat_map(|r| r.bytes()).find(|&c| c != b'.' && !b"1234".contains(&c)).unwrap();
            let [r, g, b] = shade(c, night, bright).unwrap();
            assert!(p.px.chunks(4).any(|px| px == [b, g, r, 255]), "{name}");
        }
        // Cream: 255 246 224.
        assert_eq!(shade(b'C', night, false), Some([161, 193, 249]));
        assert_eq!(shade(b'C', night, true), Some([220, 237, 255]));
    }

    #[test]
    fn every_picture_is_solid_or_clear_and_enlarges_by_whole_cells() {
        for (name, _) in SPRITES {
            for hour in HOURS {
                for day in DAYS {
                    let p = picture(name, Moment::at(hour, day)).unwrap();
                    assert_eq!(p.px.len(), (p.w * p.h * 4) as usize, "{name}");
                    assert!(p.px.chunks(4).all(|c| c[3] == 255 || c == [0; 4]), "{name}");
                }
            }
        }
        let one = picture("hen", Moment::at(13, 8)).unwrap();
        assert!(enlarge(&one, 0).is_empty());
        for k in 1..=4usize {
            let px = enlarge(&one, k as u32);
            let (w, h) = (one.w as usize, one.h as usize);
            assert_eq!(px.len(), w * h * k * k * 4);
            for y in 0..h * k {
                for x in 0..w * k {
                    assert_eq!(&px[(y * w * k + x) * 4..][..4], &one.px[(y / k * w + x / k) * 4..][..4]);
                }
            }
        }
    }
}
