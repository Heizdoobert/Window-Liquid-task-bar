//! Glass made from the wallpaper, on the CPU. It is made once per place and wallpaper and then
//! only blitted, so it costs nothing while the desktop is busy and works without a GPU. It uses
//! the same maps as the live glass.

use crate::glass::{bend, bend_map, light, Pane};
use crate::mode::GlassMode;
use crate::style::Style;

/// How Windows fits a wallpaper to a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Fill,
    Fit,
    Stretch,
    Center,
    Tile,
    /// One picture across all screens.
    Span,
}

/// Left, top, width, height.
pub type Area = (i32, i32, u32, u32);

/// Where a picture of `size` goes on `screen`, relative to the screen's corner. `desktop` is
/// the rectangle around all screens. A tile gives its first copy.
pub fn place(fit: Fit, size: (u32, u32), screen: Area, desktop: Area) -> Area {
    let area = if fit == Fit::Span { desktop } else { screen };
    let (iw, ih) = (size.0.max(1) as f32, size.1.max(1) as f32);
    let (fw, fh) = (area.2 as f32 / iw, area.3 as f32 / ih);
    let (w, h) = match fit {
        Fit::Fill | Fit::Span => (iw * fw.max(fh), ih * fw.max(fh)),
        Fit::Fit => (iw * fw.min(fh), ih * fw.min(fh)),
        Fit::Stretch => (area.2 as f32, area.3 as f32),
        Fit::Center | Fit::Tile => (iw, ih),
    };
    let (w, h) = ((w.round() as u32).max(1), (h.round() as u32).max(1));
    if fit == Fit::Tile {
        return (0, 0, w, h);
    }
    let x = area.0 - screen.0 + (area.2 as i32 - w as i32) / 2;
    let y = area.1 - screen.1 + (area.3 as i32 - h as i32) / 2;
    (x, y, w, h)
}

/// The wallpaper behind a band of the screen, blurred for the rim and for the core. Rows of
/// opaque BGRA; (`x`, `y`) is its corner on the desktop.
#[derive(Debug, Clone, PartialEq)]
pub struct Backdrop {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    rim: Vec<u8>,
    core: Vec<u8>,
}

impl Backdrop {
    /// `px`: `w * h` opaque BGRA pixels. `scale`: pixels per DIP.
    pub fn new(x: i32, y: i32, w: usize, h: usize, px: Vec<u8>, style: &Style, scale: f32) -> Self {
        assert_eq!(px.len(), w * h * 4);
        let glass = &style.theme.glass;
        let mut rim = px;
        let mut core = rim.clone();
        blur(&mut rim, w, h, glass.blur_rim * scale);
        blur(&mut core, w, h, glass.blur_core * scale);
        Self {
            x,
            y,
            w,
            h,
            rim,
            core,
        }
    }

    /// The band without its picture, for solid glass, which does not show it.
    pub fn unread(x: i32, y: i32, w: usize, h: usize) -> Self {
        let (rim, core) = (Vec::new(), Vec::new());
        Self {
            x,
            y,
            w,
            h,
            rim,
            core,
        }
    }

    /// Bilinear sample at desktop point (`x`, `y`): B, G, R from 0 to 255.
    fn sample(&self, px: &[u8], x: f32, y: f32) -> [f32; 3] {
        let fx = (x - self.x as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let fy = (y - self.y as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        std::array::from_fn(|c| {
            let p = |x: usize, y: usize| f32::from(px[(y * self.w + x) * 4 + c]);
            let top = p(x0, y0) * (1.0 - tx) + p(x1, y0) * tx;
            let bottom = p(x0, y1) * (1.0 - tx) + p(x1, y1) * tx;
            top * (1.0 - ty) + bottom * ty
        })
    }
}

/// The finished glass for a window at desktop point `at`, premultiplied BGRA. A solid style
/// needs no backdrop.
pub fn compose(backdrop: &Backdrop, at: (i32, i32), pane: &Pane, style: &Style) -> Vec<u8> {
    let glass = &style.theme.glass;
    let solid = style.mode == GlassMode::Solid;
    let mut out = light(pane, glass, style.palette(), solid);
    if solid || backdrop.rim.is_empty() {
        return out;
    }
    let map = bend_map(pane, glass);
    let b = bend(glass, pane.scale);
    for (i, (px, m)) in out.chunks_mut(4).zip(map.chunks(4)).enumerate() {
        let (x, y) = ((i % pane.window.0) as f32 + 0.5, (i / pane.window.0) as f32 + 0.5);
        let cover = pane.cover(x, y);
        if cover == 0.0 {
            continue;
        }
        let (x, y) = (x + at.0 as f32, y + at.1 as f32);
        let shift = |c: u8| b.scale * (f32::from(c) / 255.0 - 0.5) - b.bias;
        let rim = f32::from(m[0]) / 255.0;
        let mut c = [0.0; 3];
        if rim < 1.0 {
            c = backdrop.sample(&backdrop.core, x, y);
        }
        if rim > 0.0 {
            let r = backdrop.sample(&backdrop.rim, x + shift(m[2]), y + shift(m[1]));
            for (c, r) in c.iter_mut().zip(r) {
                *c += (r - *c) * rim;
            }
        }
        // The refracted picture goes under the light.
        let under = cover * (1.0 - f32::from(px[3]) / 255.0);
        for (v, c) in px.iter_mut().zip([c[0], c[1], c[2], 255.0]) {
            *v = (f32::from(*v) + c * under).round().min(255.0) as u8;
        }
    }
    out
}

/// Three box blurs one after the other, across and then down: close to a Gaussian of `sigma`
/// pixels.
fn blur(px: &mut [u8], w: usize, h: usize, sigma: f32) {
    // Three boxes of radius r have variance r(r+1).
    let r = (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0).round() as usize;
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0u8; px.len()];
    for _ in 0..3 {
        box_pass(px, &mut tmp, w, h, r, 4, w * 4);
        box_pass(&tmp, px, h, w, r, w * 4, 4);
    }
}

/// One box blur along lines: `n` samples per line `step` bytes apart, lines `stride` apart.
fn box_pass(
    src: &[u8],
    dst: &mut [u8],
    n: usize,
    lines: usize,
    r: usize,
    step: usize,
    stride: usize,
) {
    let span = (2 * r + 1) as u32;
    for l in 0..lines {
        let base = l * stride;
        for c in 0..4 {
            let at = |i: isize| {
                u32::from(src[base + (i.clamp(0, n as isize - 1) as usize) * step + c])
            };
            let mut sum: u32 = (-(r as isize)..=r as isize).map(at).sum();
            for i in 0..n {
                dst[base + i * step + c] = ((sum + span / 2) / span) as u8;
                sum += at(i as isize + r as isize + 1);
                sum -= at(i as isize - r as isize);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Theme;

    fn style(mode: GlassMode) -> Style {
        Style::new(Theme::default(), true, mode, 30, None)
    }

    #[test]
    fn placement_follows_the_fit_setting() {
        let (screen, all) = ((1920, 0, 1000, 1000), (0, 0, 2920, 1080));
        let at = |fit, size| place(fit, size, screen, all);
        assert_eq!(at(Fit::Fill, (2000, 1000)), (-500, 0, 2000, 1000));
        assert_eq!(at(Fit::Fit, (2000, 1000)), (0, 250, 1000, 500));
        assert_eq!(at(Fit::Stretch, (2000, 1000)), (0, 0, 1000, 1000));
        assert_eq!(at(Fit::Center, (200, 100)), (400, 450, 200, 100));
        assert_eq!(at(Fit::Tile, (200, 100)), (0, 0, 200, 100));
        // A spanned picture starts at the leftmost screen.
        assert_eq!(at(Fit::Span, (2920, 1080)), (-1920, 0, 2920, 1080));
    }

    #[test]
    fn blur_has_the_requested_width_and_keeps_flat_colour() {
        let mut flat = vec![90u8; 64 * 32 * 4];
        blur(&mut flat, 64, 32, 5.0);
        assert!(flat.iter().all(|v| *v == 90));

        // A step edge blurred by sigma reaches 84% one sigma past it.
        let (w, sigma) = (200, 10.0f32);
        let mut step: Vec<u8> = (0..w * 4).map(|i| if i / 4 < w / 2 { 0 } else { 250 }).collect();
        blur(&mut step, w, 1, sigma);
        let v = f32::from(step[(w / 2 + 10) * 4]) / 250.0;
        assert!((0.80..0.88).contains(&v), "{v}");
    }

    #[test]
    fn rim_shows_what_is_outside_and_solid_shows_nothing() {
        // White above the bar, black behind it.
        let (w, h, top) = (200usize, 100usize, 40usize);
        let px: Vec<u8> = (0..w * h * 4)
            .map(|i| if i % 4 == 3 || i / 4 / w < top { 255 } else { 0 })
            .collect();
        let s = style(GlassMode::Wallpaper);
        let b = Backdrop::new(0, 0, w, h, px, &s, 1.0);
        let pane = Pane {
            window: (160, 48),
            x: 0.0,
            y: 0.0,
            w: 160.0,
            h: 48.0,
            radius: 16.0,
            edge_below: false,
            panel: false,
            scale: 1.0,
        };
        let glass = compose(&b, (20, top as i32), &pane, &s);
        let at = |y: usize| &glass[(y * 160 + 80) * 4..][..4];
        assert!(at(2)[1] > 120, "the white above shows in the rim: {:?}", at(2));
        assert!(at(24)[1] < 40, "the core stays dark: {:?}", at(24));
        // Opaque glass; outside the round corner only the shadow, nothing of the backdrop.
        assert_eq!(at(24)[3], 255);
        assert!(glass[..3] == [0; 3] && glass[3] < 40);

        let solid = compose(&b, (20, top as i32), &pane, &style(GlassMode::Solid));
        let t = s.palette().tint.color;
        assert_eq!(&solid[(24 * 160 + 80) * 4..][..4], [t.b, t.g, t.r, 255]);
        let unread = Backdrop::unread(0, 0, w, h);
        assert_eq!(compose(&unread, (20, 40), &pane, &style(GlassMode::Solid)), solid);
        // Kept by mistake after the mode changed: no backdrop, but no crash.
        compose(&unread, (20, 40), &pane, &s);
    }
}
