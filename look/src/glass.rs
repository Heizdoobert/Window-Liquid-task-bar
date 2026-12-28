//! The Meniscus material: two pictures per pane, made from a rounded-rectangle distance field.
//!
//! - `bend_map`: where each pixel looks through the glass, and how much of the rim it shows.
//! - `light`: everything on top of the refracted picture (shadow, tint, dark line, highlight),
//!   premultiplied.
//!
//! The rim is a meniscus: a concave edge that looks *outward*, so it shows a squeezed copy of
//! what lies just outside the bar. Bending inward would only repeat the bar's own frosted
//! interior and reads as a flat strip.
//!
//! # Map encoding
//!
//! BGRA8, A = 255 so premultiplied and straight alpha agree. R is the x shift, G the y shift, B
//! the rim's weight over the frosted core. Upload as `B8G8R8A8_UNORM`, not `_SRGB`: these are
//! numbers, not colours.
//!
//! Direct2D's displacement map computes `C'(x,y) = C(x + scale*(X-0.5), y + scale*(Y-0.5))`,
//! bilinear, with `scale` in the device context's units (pixels at 96 dpi). Eight bits cannot
//! hold 0.5 (code 127.5), so "no shift" is code 128 and a shift `d` in -1..1 is
//! `128 + round(127 * d)`. Every sample then lands `scale / 510` too far right and down; move
//! the source by `Bend::bias` first to undo it.

use crate::theme::{Glass, Paint, Palette};
use std::ops::Range;

/// A pane inside its window, all in physical pixels. The window can
/// be larger than the pane; the shadow fills what room there is.
///
/// `radius` 0 is a docked bar: it spans the screen, so only its inner edge is glass (the top one,
/// or with `edge_below` the bottom one). Bending at
/// the other edges would show as diagonal seams in square corners.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pane {
    /// The window's width and height.
    pub window: (usize, usize),
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub radius: f32,
    /// A docked bar at the top of the screen: its glass edge is the bottom one.
    pub edge_below: bool,
    /// A panel: full tint comes at `panel_tint_ramp`, not `tint_ramp`.
    pub panel: bool,
    /// Pixels per DIP.
    pub scale: f32,
}

/// Effect scale for the displacement map, and what to move the source by first (see above).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bend {
    pub scale: f32,
    pub bias: f32,
}

/// The displacement for the theme's largest shift at `scale` pixels per DIP.
pub fn bend(glass: &Glass, scale: f32) -> Bend {
    let s = glass.max_shift * scale * 255.0 / 127.0;
    Bend {
        scale: s,
        bias: s / 510.0,
    }
}

impl Pane {
    /// Depth inside the outline (negative outside) and the outward normal of the nearest edge.
    fn at(&self, x: f32, y: f32) -> (f32, [f32; 2]) {
        if self.radius <= 0.0 {
            return match self.edge_below {
                false => (y - self.y, [0.0, -1.0]),
                true => (self.y + self.h - y, [0.0, 1.0]),
            };
        }
        let half = [self.w / 2.0, self.h / 2.0];
        let r = self.radius.min(half[0]).min(half[1]);
        let p = [x - self.x - half[0], y - self.y - half[1]];
        let q = [p[0].abs() - half[0] + r, p[1].abs() - half[1] + r];
        let (dist, n) = if q[0] > 0.0 && q[1] > 0.0 {
            let len = q[0].hypot(q[1]);
            (len - r, [q[0] / len, q[1] / len])
        } else if q[0] > q[1] {
            (q[0] - r, [1.0, 0.0])
        } else {
            (q[1] - r, [0.0, 1.0])
        };
        (-dist, [n[0] * p[0].signum(), n[1] * p[1].signum()])
    }

    /// The pixels of the row centred at `y` that are surely `depth` or more inside, found
    /// without the distance field. It may leave some out; they are then worked out one by one.
    pub(crate) fn deep(&self, y: f32, depth: f32) -> Range<usize> {
        let w = self.window.0;
        let depth = depth + 1.0; // room for rounding
        if self.radius <= 0.0 {
            // A docked bar: the depth is the same all along the row.
            return if self.at(0.0, y).0 >= depth { 0..w } else { 0..0 };
        }
        // Far from any screen's size, rounding could be more than that room.
        if [self.x, self.y, self.w, self.h].iter().any(|v| v.abs() > 1e6) {
            return 0..0;
        }
        let r = self.radius.min(self.w / 2.0).min(self.h / 2.0);
        // In the rows of the corners, stay clear of the arcs.
        let inset = if (y - self.y).min(self.y + self.h - y) < r {
            depth.max(r)
        } else {
            depth
        };
        // Pixel `k` has its centre at `k + 0.5`. (A NaN ends up as 0 here.)
        let from = ((self.x + inset - 0.5).ceil() as usize).min(w);
        let to = (((self.x + self.w - inset - 0.5).floor() + 1.0) as usize).min(w);
        // The inside is convex: if both ends are deep enough, so is all between them.
        let ok = |k: usize| self.at(k as f32 + 0.5, y).0 >= depth;
        if from < to && ok(from) && ok(to - 1) {
            from..to
        } else {
            0..0
        }
    }

    /// From this depth on `light` is one colour: all tint, clear of the highlight and the line.
    pub(crate) fn lit_depth(&self, glass: &Glass) -> f32 {
        let highlight_end = glass.highlight_width * self.scale;
        let edge_end = highlight_end + glass.edge_width * self.scale;
        self.ramp(glass)
            .max(highlight_end + 0.5)
            .max(edge_end + 0.5)
            .max(0.5)
    }

    fn ramp(&self, glass: &Glass) -> f32 {
        let ramp = if self.panel {
            glass.panel_tint_ramp
        } else {
            glass.tint_ramp
        };
        (ramp * self.scale).max(f32::MIN_POSITIVE)
    }

    /// Every pixel of the window, row by row, at its centre.
    #[cfg(test)]
    fn pixels(&self) -> impl Iterator<Item = (f32, f32)> {
        let (w, h) = self.window;
        (0..h).flat_map(move |y| (0..w).map(move |x| (x as f32 + 0.5, y as f32 + 0.5)))
    }

    /// How much of the pixel centred at (`x`, `y`) the pane covers.
    pub(crate) fn cover(&self, x: f32, y: f32) -> f32 {
        (self.at(x, y).0 + 0.5).clamp(0.0, 1.0)
    }

    pub(crate) fn band(&self, glass: &Glass) -> f32 {
        (glass.band * self.scale)
            .min(self.w.min(self.h) / 2.0)
            .max(0.0)
    }
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from).max(f32::MIN_POSITIVE)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far out a pixel looks at `t` (0 at the edge, 1 at the inner end of the band), as a
/// fraction of the largest shift. The surface goes from upright to flat across the band and the
/// ray bends by Snell's law.
fn shift(t: f32, index: f32) -> f32 {
    if t >= 1.0 || index <= 1.0 {
        return 0.0;
    }
    let sin = 1.0 - t.max(0.0); // antialiased pixels just outside bend like the edge
    let deviation = |s: f32| (s.asin() - (s / index).asin()).tan();
    deviation(sin) / deviation(1.0)
}

pub fn bend_map(pane: &Pane, glass: &Glass) -> Vec<u8> {
    let band = pane.band(glass);
    let (w, h) = pane.window;
    // Neutral everywhere; only the pixels near the edge are worked out.
    let mut out = [0, 128, 128, 255].repeat(w * h);
    if band <= 0.0 || glass.max_shift <= 0.0 {
        return out;
    }
    for row in 0..h {
        let y = row as f32 + 0.5;
        let deep = pane.deep(y, band);
        for col in (0..deep.start).chain(deep.end..w) {
            let (depth, n) = pane.at(col as f32 + 0.5, y);
            // One pixel of room outside for antialiasing; beyond it nothing is drawn.
            if depth >= band || depth < -1.0 {
                continue;
            }
            let d = shift(depth / band, glass.index);
            let code = |n: f32| (128.0 + (127.0 * d * n).round()) as u8;
            let rim = 1.0 - smoothstep(band * 0.45, band, depth);
            out[(row * w + col) * 4..][..4].copy_from_slice(&[
                (rim * 255.0).round() as u8,
                code(n[1]),
                code(n[0]),
                255,
            ]);
        }
    }
    out
}

/// Shadow, tint, dark line and highlight as one premultiplied BGRA picture. `solid` makes the
/// tint opaque right to the edge.
pub fn light(pane: &Pane, glass: &Glass, palette: &Palette, solid: bool) -> Vec<u8> {
    let s = pane.scale;
    let highlight_end = glass.highlight_width * s;
    let edge_end = highlight_end + glass.edge_width * s;
    let ramp = pane.ramp(glass);
    let spread = glass.shadow_blur * s;
    let pixel = |x: f32, y: f32| {
        let (depth, n) = pane.at(x, y);
        // The part of this pixel deeper than `from`.
        let inside = |from: f32| (depth - from + 0.5).clamp(0.0, 1.0);
        let cover = inside(0.0);
        let mut px = [0.0f32; 4]; // premultiplied B, G, R, A
        if cover < 1.0 {
            let (depth, _) = pane.at(x, y - glass.shadow_y * s);
            let a = smoothstep(-spread, spread, depth) * (1.0 - cover);
            over(&mut px, palette.shadow, palette.shadow.opacity * a);
        }
        if cover > 0.0 {
            let rise = (depth / ramp).clamp(0.0, 1.0);
            let tint = if solid {
                1.0
            } else {
                glass.tint_edge + (palette.tint.opacity - glass.tint_edge) * rise
            };
            over(&mut px, palette.tint, tint * cover);
            // The dark line sits just inside the highlight.
            let line = inside(highlight_end) - inside(edge_end);
            over(&mut px, palette.edge, palette.edge.opacity * line);
            // Light from the top left: full on the top and left edges, `highlight_opposite` on
            // the bottom and right, blending around the other two corners.
            let lit = (1.0 - n[0] - n[1]).clamp(0.0, 2.0) / 2.0;
            let strength = glass.highlight_opposite + (1.0 - glass.highlight_opposite) * lit;
            let rim = cover - inside(highlight_end);
            over(
                &mut px,
                palette.highlight,
                palette.highlight.opacity * strength * rim,
            );
        }
        px.map(|v| (v * 255.0).round() as u8)
    };
    let (w, h) = pane.window;
    let full = pane.lit_depth(glass);
    let mut out = vec![0; w * h * 4];
    for row in 0..h {
        let y = row as f32 + 0.5;
        let line = &mut out[row * w * 4..][..w * 4];
        let deep = pane.deep(y, full);
        // One colour all through: work it out once.
        if !deep.is_empty() {
            let px = pixel(deep.start as f32 + 0.5, y);
            line[deep.start * 4..deep.end * 4]
                .as_chunks_mut::<4>()
                .0
                .fill(px);
        }
        for col in (0..deep.start).chain(deep.end..w) {
            line[col * 4..][..4].copy_from_slice(&pixel(col as f32 + 0.5, y));
        }
    }
    out
}

fn over(px: &mut [f32; 4], paint: Paint, alpha: f32) {
    let c = paint.color;
    for (v, c) in px.iter_mut().zip([c.b, c.g, c.r, 255]) {
        *v = *v * (1.0 - alpha) + f32::from(c) / 255.0 * alpha;
    }
}

/// The maps as they were first written, one pixel at a time: the new ones must equal them.
#[cfg(test)]
pub(crate) mod reference {
    use super::*;

    pub(crate) fn bend_map(pane: &Pane, glass: &Glass) -> Vec<u8> {
        let band = pane.band(glass);
        let mut out = Vec::with_capacity(pane.window.0 * pane.window.1 * 4);
        for (x, y) in pane.pixels() {
            let (depth, n) = pane.at(x, y);
            // One pixel of room outside for antialiasing; beyond it nothing is drawn.
            if depth >= band || depth < -1.0 || band <= 0.0 || glass.max_shift <= 0.0 {
                out.extend([0, 128, 128, 255]);
                continue;
            }
            let d = shift(depth / band, glass.index);
            let code = |n: f32| (128.0 + (127.0 * d * n).round()) as u8;
            let rim = 1.0 - smoothstep(band * 0.45, band, depth);
            out.extend([(rim * 255.0).round() as u8, code(n[1]), code(n[0]), 255]);
        }
        out
    }

    pub(crate) fn light(pane: &Pane, glass: &Glass, palette: &Palette, solid: bool) -> Vec<u8> {
        let s = pane.scale;
        let highlight_end = glass.highlight_width * s;
        let edge_end = highlight_end + glass.edge_width * s;
        let ramp = if pane.panel {
            glass.panel_tint_ramp
        } else {
            glass.tint_ramp
        };
        let ramp = (ramp * s).max(f32::MIN_POSITIVE);
        let spread = glass.shadow_blur * s;
        let mut out = Vec::with_capacity(pane.window.0 * pane.window.1 * 4);
        for (x, y) in pane.pixels() {
            let (depth, n) = pane.at(x, y);
            // The part of this pixel deeper than `from`.
            let inside = |from: f32| (depth - from + 0.5).clamp(0.0, 1.0);
            let cover = inside(0.0);
            let mut px = [0.0f32; 4]; // premultiplied B, G, R, A
            if cover < 1.0 {
                let (depth, _) = pane.at(x, y - glass.shadow_y * s);
                let a = smoothstep(-spread, spread, depth) * (1.0 - cover);
                over(&mut px, palette.shadow, palette.shadow.opacity * a);
            }
            if cover > 0.0 {
                let rise = (depth / ramp).clamp(0.0, 1.0);
                let tint = if solid {
                    1.0
                } else {
                    glass.tint_edge + (palette.tint.opacity - glass.tint_edge) * rise
                };
                over(&mut px, palette.tint, tint * cover);
                // The dark line sits just inside the highlight.
                let line = inside(highlight_end) - inside(edge_end);
                over(&mut px, palette.edge, palette.edge.opacity * line);
                // Light from the top left: full on the top and left edges, `highlight_opposite` on
                // the bottom and right, blending around the other two corners.
                let lit = (1.0 - n[0] - n[1]).clamp(0.0, 2.0) / 2.0;
                let strength = glass.highlight_opposite + (1.0 - glass.highlight_opposite) * lit;
                let rim = cover - inside(highlight_end);
                over(
                    &mut px,
                    palette.highlight,
                    palette.highlight.opacity * strength * rim,
                );
            }
            out.extend(px.map(|v| (v * 255.0).round() as u8));
        }
        out
    }

    /// Scales 1 to 2; dock, panel, docked bars, panes smaller than twice the band, windows that
    /// do not match their pane, and nonsense.
    pub(crate) fn panes() -> Vec<Pane> {
        let mut all = Vec::new();
        for s in [1.0f32, 1.25, 1.5, 2.0] {
            let base = |w: f32, h: f32, radius: f32, panel: bool| Pane {
                window: ((w * s) as usize, (h * s) as usize),
                x: 0.0,
                y: 0.0,
                w: (w * s).floor(),
                h: (h * s).floor(),
                radius: radius * s,
                edge_below: false,
                panel,
                scale: s,
            };
            let dock = base(121.0, 48.0, 16.0, false);
            let panel = base(73.0, 81.0, 16.0, true);
            // Room for the shadow, at a fractional place.
            let roomy = Pane {
                window: (panel.window.0 + 41, panel.window.1 + 37),
                x: 20.3,
                y: 17.5,
                ..panel
            };
            let bar = Pane { radius: 0.0, y: 7.0, ..dock };
            all.extend([
                dock,
                panel,
                roomy,
                bar,
                Pane { edge_below: true, ..bar },
                Pane { edge_below: true, y: 0.0, panel: true, ..bar },
                base(31.0, 23.0, 16.0, false),
                base(33.0, 70.0, 48.0, true),
                base(60.0, 50.0, 2.0, true),
                // Wider than its window, and starting outside it.
                Pane { x: -30.0, y: -11.25, w: panel.w + 80.0, ..panel },
                Pane { window: (50, 40), ..panel },
            ]);
        }
        let p = Pane { window: (44, 52), w: 44.0, h: 52.0, radius: 7.0, ..all[1] };
        for (w, h) in [(0, 0), (0, 5), (5, 0), (1, 1), (3, 200)] {
            for radius in [0.0, 48.0] {
                all.push(Pane { window: (w, h), w: w as f32, h: h as f32, radius, ..p });
            }
        }
        for bad in [f32::NAN, f32::INFINITY, -50.0, 3.0e7, f32::MIN_POSITIVE / 2.0] {
            all.extend([
                Pane { x: bad, ..p },
                Pane { y: bad, ..p },
                Pane { w: bad, ..p },
                Pane { h: bad, ..p },
                Pane { radius: bad, ..p },
                Pane { x: -bad, w: 2.0 * bad, ..p },
            ]);
        }
        all
    }

    /// The default glass, and ones that move every depth at which something changes.
    pub(crate) fn glasses() -> Vec<Glass> {
        let g = crate::theme::Theme::default().glass;
        vec![
            g.clone(),
            Glass { band: 48.0, panel_tint_ramp: 16.0, highlight_width: 8.0, edge_width: 4.0, ..g.clone() },
            Glass { band: 2.0, panel_tint_ramp: 0.0, tint_ramp: 0.0, ..g.clone() },
            Glass { highlight_width: 20.0, edge_width: -6.0, highlight_opposite: -1.0, ..g.clone() },
            Glass { tint_ramp: f32::NAN, edge_width: f32::INFINITY, ..g },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    const SCALES: [f32; 3] = [1.0, 1.5, 3.0];

    /// 401 DIPs gives an odd pixel width at 100% and 300%.
    fn pane(s: f32) -> Pane {
        let (w, h) = ((401.0 * s) as usize, (48.0 * s) as usize);
        Pane {
            window: (w, h),
            x: 0.0,
            y: 0.0,
            w: w as f32,
            h: h as f32,
            radius: 16.0 * s,
            edge_below: false,
            panel: false,
            scale: s,
        }
    }

    /// Shift in pixels after bias correction, as Direct2D applies it.
    fn decode(px: &[u8], b: Bend) -> [f32; 2] {
        [px[2], px[1]].map(|c| b.scale * (f32::from(c) / 255.0 - 0.5) - b.bias)
    }

    #[test]
    fn map_is_symmetric() {
        let glass = Theme::default().glass;
        for s in SCALES {
            let p = pane(s);
            let map = bend_map(&p, &glass);
            let (w, h) = p.window;
            assert_eq!(map.len(), w * h * 4);
            let at = |x: usize, y: usize| {
                let i = (y * w + x) * 4;
                (i32::from(map[i + 2]) - 128, i32::from(map[i + 1]) - 128)
            };
            for y in 0..h {
                for x in 0..w {
                    let (dx, dy) = at(x, y);
                    assert_eq!(at(w - 1 - x, y), (-dx, dy), "x mirror at {x},{y} scale {s}");
                    assert_eq!(at(x, h - 1 - y), (dx, -dy), "y mirror at {x},{y} scale {s}");
                }
            }
        }
    }

    #[test]
    fn rim_looks_outward_by_up_to_max_shift_and_the_core_is_neutral() {
        let glass = Theme::default().glass;
        for s in SCALES {
            let p = pane(s);
            let (map, b, max) = (bend_map(&p, &glass), bend(&glass, s), glass.max_shift * s);
            let mut largest = 0.0f32;
            for ((x, y), px) in p.pixels().zip(map.chunks(4)) {
                let (depth, n) = p.at(x, y);
                let d = decode(px, b);
                if depth >= glass.band * s {
                    assert_eq!(px, [0, 128, 128, 255]);
                    assert!(d.iter().all(|v| v.abs() < 1e-4));
                    continue;
                }
                assert!(d[0] * n[0] + d[1] * n[1] >= -1e-3, "inward at {x},{y}");
                let len = d[0].hypot(d[1]);
                // Rounding each axis can add half a code step, max/254, per axis.
                assert!(len <= max * (1.0 + 1.5 / 254.0), "{len} > {max}");
                largest = largest.max(len);
            }
            // The setting is really reached: it is not capped by the band's own thickness.
            assert!(largest > max * 0.7, "{largest} of {max}");
        }
        assert_eq!((shift(0.0, 1.4), shift(1.0, 1.4)), (1.0, 0.0));
        assert!((0..100)
            .all(|i| shift(i as f32 / 100.0, 1.4) > shift((i + 1) as f32 / 100.0, 1.4)));
    }

    #[test]
    fn a_docked_bar_bends_only_at_the_top() {
        let glass = Theme::default().glass;
        let t = Theme::default();
        for s in SCALES {
            let p = Pane {
                radius: 0.0,
                ..pane(s)
            };
            let map = bend_map(&p, &glass);
            let light = light(&p, &glass, &t.dark, false);
            let row = p.window.0 * 4;
            for (map, light) in map.chunks(row).zip(light.chunks(row)) {
                // Every row is the same all along: no seam in the corners, no lit sides.
                assert!(map.chunks(4).all(|px| px == &map[..4]));
                assert!(light.chunks(4).all(|px| px == &light[..4]));
                assert_eq!(map[2], 128);
            }
            assert!(map[1] < 128, "looks up");
            assert_eq!(map[map.len() - 4..], [0, 128, 128, 255]);
        }
    }

    #[test]
    fn a_docked_bar_at_the_top_bends_at_the_bottom() {
        let t = Theme::default();
        for s in SCALES {
            let mut floating = pane(s);
            let (map, lit) = (bend_map(&floating, &t.glass), light(&floating, &t.glass, &t.dark, false));
            floating.edge_below = true;
            // The flag is for docked bars only.
            assert!(bend_map(&floating, &t.glass) == map);
            assert!(light(&floating, &t.glass, &t.dark, false) == lit);

            let mut p = Pane { radius: 0.0, ..pane(s) };
            p.h = p.window.1 as f32;
            let top = bend_map(&p, &t.glass);
            p.edge_below = true;
            let bottom = bend_map(&p, &t.glass);
            let row = p.window.0 * 4;
            for (a, b) in top.chunks(row).rev().zip(bottom.chunks(row)) {
                for (a, b) in a.chunks(4).zip(b.chunks(4)) {
                    assert_eq!((a[0], a[2]), (b[0], b[2]));
                    assert!((i32::from(a[1]) + i32::from(b[1]) - 256).abs() <= 1);
                }
            }
            assert!(bottom[bottom.len() - 3] > 128, "looks down");
            assert_eq!(bottom[..4], [0, 128, 128, 255]);
        }
    }

    #[test]
    fn light_levels() {
        let t = Theme::default();
        for s in SCALES {
            // Room for the shadow all around.
            let m = (20.0 * s) as usize;
            let mut p = pane(s);
            p.window = (p.window.0 + 2 * m, p.window.1 + 2 * m);
            (p.x, p.y) = (m as f32, m as f32);
            let px = light(&p, &t.glass, &t.light, false);
            let (w, h) = (p.window.0, p.h as usize);
            let at = |x: usize, y: usize| &px[(y * w + x) * 4..][..4];
            let mid = w / 2;

            let full = (0.68f32 * 255.0).round() as u8;
            assert_eq!(at(mid, m + h / 2)[3], full);
            assert_eq!(at(mid, m + (5.0 * s) as usize)[3], full, "full tint at 5 DIP");
            assert!(at(mid, m + (3.5 * s) as usize)[3] < full);
            // The highlight is stronger on top than at the bottom.
            assert!(at(mid, m)[3] > at(mid, m + h - 1)[3]);
            // Shadow: black, strongest below, none far away.
            let (above, below) = (at(mid, m - 2), at(mid, m + h + 1));
            assert!(below[3] > above[3] && below[..3] == [0, 0, 0]);
            assert_eq!(at(0, 0)[3], 0);

            // Solid hides everything behind it, right to the edge.
            let px = light(&p, &t.glass, &t.light, true);
            for y in m..m + h {
                assert_eq!(px[(y * w + mid) * 4 + 3], 255);
            }
        }
    }

    #[test]
    fn panel_text_is_clear_of_the_rim() {
        let t = Theme::default();
        let full = (t.light.tint.opacity * 255.0).round() as u8;
        for s in SCALES {
            let side = (100.0 * s) as usize;
            // Half a pixel down, so row `k` is exactly `k` pixels deep.
            let panel = Pane {
                window: (side, side),
                y: 0.5,
                w: side as f32,
                h: side as f32,
                panel: true,
                ..pane(s)
            };
            let (map, lit) = (bend_map(&panel, &t.glass), light(&panel, &t.glass, &t.light, false));
            // The rim's weight and the tint's alpha `dip` deep, in the middle column.
            let at = |px: &[u8], dip: f32, c: usize| {
                px[((dip * s).ceil() as usize * side + side / 2) * 4 + c]
            };
            assert_eq!((at(&map, 16.0, 0), at(&lit, 16.0, 3)), (0, full), "scale {s}");
            assert_eq!(at(&lit, 14.0, 3), full, "scale {s}");
            assert!(f32::from(at(&map, 14.0, 0)) <= 0.15 * 255.0, "scale {s}");
            assert!(at(&lit, 5.0, 3) < full, "the panel ramp is the longer one");
            // The dock keeps its short ramp.
            let dock = Pane { panel: false, ..panel };
            assert_eq!(at(&light(&dock, &t.glass, &t.light, false), 5.0, 3), full, "scale {s}");
        }
    }

    #[test]
    fn degenerate_panes_do_not_panic() {
        let mut t = Theme::default();
        for (w, h) in [(0, 0), (0, 5), (1, 1), (3, 200)] {
            for radius in [0.0, 48.0] {
                let p = Pane {
                    window: (w, h),
                    x: 0.0,
                    y: 0.0,
                    w: w as f32,
                    h: h as f32,
                    radius,
                    edge_below: false,
                    panel: false,
                    scale: 3.0,
                };
                assert_eq!(bend_map(&p, &t.glass).len(), w * h * 4);
                assert_eq!(light(&p, &t.glass, &t.dark, false).len(), w * h * 4);
            }
        }
        let neutral = |g: &Glass| {
            bend_map(&pane(1.0), g)
                .chunks(4)
                .all(|px| px[1..] == [128, 128, 255])
        };
        t.glass.max_shift = 0.0;
        assert!(neutral(&t.glass));
        assert_eq!(bend(&t.glass, 1.0).scale, 0.0);
        t.glass.max_shift = 14.0;
        t.glass.band = 0.0;
        assert!(neutral(&t.glass));
        t.glass.band = 12.0;
        t.glass.index = 1.0;
        assert!(neutral(&t.glass));
    }

    #[test]
    fn maps_equal_the_reference() {
        let t = Theme::default();
        for (i, glass) in reference::glasses().iter().enumerate() {
            // All panes with the default glass, every third with the odd ones.
            for p in reference::panes().iter().step_by(if i == 0 { 1 } else { 5 }) {
                assert!(bend_map(p, glass) == reference::bend_map(p, glass), "bend {p:?} {glass:?}");
                for (palette, solid) in [(&t.dark, false), (&t.light, false), (&t.light, true)] {
                    assert!(
                        light(p, glass, palette, solid) == reference::light(p, glass, palette, solid),
                        "light solid {solid} {p:?} {glass:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn deep_spans_are_as_deep_as_asked_and_not_empty() {
        for p in reference::panes() {
            for depth in [0.5, 14.0, 32.0] {
                for y in 0..p.window.1 {
                    let y = y as f32 + 0.5;
                    let span = p.deep(y, depth);
                    assert!(span.end <= p.window.0);
                    for x in span {
                        assert!(p.at(x as f32 + 0.5, y).0 >= depth, "{x},{y} {depth} {p:?}");
                    }
                }
            }
        }
        // The point of it: most of a panel.
        let p = Pane { window: (400, 430), x: 0.0, y: 0.0, w: 400.0, h: 430.0, radius: 16.0, panel: true, ..pane(1.0) };
        let deep: usize = (0..430).map(|y| p.deep(y as f32 + 0.5, 16.0).len()).sum();
        assert!(deep > 400 * 430 * 8 / 10, "{deep}");
    }
}
