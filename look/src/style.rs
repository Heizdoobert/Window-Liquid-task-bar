//! The look in force: theme, light or dark, glass mode, or the system's high-contrast colours.
//! Drawing code takes every colour from here.

use crate::frame;
use crate::mode::GlassMode;
use crate::sprites::Phase;
use crate::theme::{Color, Paint, Palette, Theme};

/// Core tint from which secondary text may use its own, weaker colour.
const DIM_TINT: f32 = 0.78;

/// Strength of the text colour for what is there but not current: days outside the month.
pub const MUTED: f32 = 0.70;

/// What is drawn under a text or mark, on top of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    None,
    Hover,
    /// The active window's button, an open panel's button, a selected row.
    Active,
}

/// The system's high-contrast colours; nothing else is used while it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contrast {
    pub window: Color,
    pub text: Color,
    pub highlight: Color,
    pub highlight_text: Color,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub theme: Theme,
    pub dark: bool,
    pub mode: GlassMode,
    /// Most redraws a second caused by what is behind the bar.
    pub max_fps: u32,
    contrast: Option<(Contrast, Palette)>,
}

impl Style {
    pub fn new(
        theme: Theme,
        dark: bool,
        mode: GlassMode,
        max_fps: u32,
        contrast: Option<Contrast>,
    ) -> Self {
        let contrast = contrast.map(|c| {
            let paint = |color, opacity| Paint { color, opacity };
            let palette = Palette {
                tint: paint(c.window, 1.0),
                text_primary: c.text,
                text_secondary: c.text,
                hover: paint(c.highlight, 1.0),
                active: paint(c.highlight, 1.0),
                accent: c.text,
                paused: c.text,
                error: c.text,
                highlight: paint(c.window, 0.0),
                edge: paint(c.text, 1.0),
                shadow: paint(c.window, 0.0),
            };
            (c, palette)
        });
        // High contrast never shows what is behind the bar, whatever the caller chose.
        let mode = if contrast.is_some() {
            GlassMode::Solid
        } else {
            mode
        };
        Self {
            theme,
            dark,
            mode,
            max_fps: max_fps.clamp(1, 240),
            contrast,
        }
    }

    /// The bar's look on the wooden frame's parchment (`frame.rs`) at `phase`: both palettes
    /// replaced, by ink on an opaque bar. Panels, menus and the launcher keep `self`. Not for high contrast,
    /// whose system colours stay.
    pub fn framed(&self, phase: Phase) -> Style {
        let c = frame::colours(phase);
        let rgb = |v: u32| {
            let [_, r, g, b] = v.to_be_bytes();
            Color { r, g, b }
        };
        let paint = |v: u32, opacity: f32| Paint { color: rgb(v), opacity };
        let mut s = self.clone();
        s.mode = GlassMode::Solid;
        for p in [&mut s.theme.light, &mut s.theme.dark] {
            p.tint = paint(c.parchment, 1.0);
            p.text_primary = rgb(c.ink);
            p.text_secondary = rgb(c.ink_second);
            p.hover = paint(c.ink, 0.10);
            p.active = paint(c.ink, 0.20);
            p.accent = rgb(c.ink);
            p.paused = rgb(c.paused);
            p.error = rgb(c.error);
        }
        s
    }

    /// Windows' high contrast is on: nothing is drawn for decoration.
    pub fn high_contrast(&self) -> bool {
        self.contrast.is_some()
    }

    pub fn palette(&self) -> &Palette {
        match &self.contrast {
            Some((_, p)) => p,
            None if self.dark => &self.theme.dark,
            None => &self.theme.light,
        }
    }

    pub fn fill(&self, fill: Fill) -> Option<Paint> {
        match fill {
            Fill::None => None,
            Fill::Hover => Some(self.palette().hover),
            Fill::Active => Some(self.palette().active),
        }
    }

    /// Primary text and icons.
    pub fn text(&self, on: Fill) -> Color {
        self.on(self.palette().text_primary, on)
    }

    /// Secondary text: the primary colour wherever the weaker one could get unreadable.
    pub fn text_dim(&self, on: Fill) -> Color {
        let p = self.palette();
        let opacity = if self.mode == GlassMode::Solid {
            1.0
        } else {
            p.tint.opacity
        };
        let dim = on == Fill::None && opacity >= DIM_TINT;
        self.on(if dim { p.text_secondary } else { p.text_primary }, on)
    }

    /// Running and progress marks.
    pub fn accent(&self, on: Fill) -> Color {
        self.on(self.palette().accent, on)
    }

    /// Paused progress and requests for attention.
    pub fn paused(&self, on: Fill) -> Color {
        self.on(self.palette().paused, on)
    }

    pub fn error(&self, on: Fill) -> Color {
        self.on(self.palette().error, on)
    }

    /// High contrast fills are opaque highlight, which has its own text colour.
    fn on(&self, color: Color, on: Fill) -> Color {
        match &self.contrast {
            Some((c, _)) if on != Fill::None => c.highlight_text,
            _ => color,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::WOOD;
    use crate::theme::MIN_TINT;

    fn channels(c: Color) -> [f32; 3] {
        [c.r, c.g, c.b].map(|v| f32::from(v) / 255.0)
    }

    /// `paint` over an sRGB backdrop, blended in gamma space like a UNORM swap chain.
    fn over(paint: Paint, back: [f32; 3]) -> [f32; 3] {
        let c = channels(paint.color);
        std::array::from_fn(|i| c[i] * paint.opacity + back[i] * (1.0 - paint.opacity))
    }

    /// WCAG 2 contrast ratio.
    fn ratio(a: [f32; 3], b: [f32; 3]) -> f32 {
        let lum = |c: [f32; 3]| {
            let l = c.map(|v| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2] + 0.05
        };
        let (a, b) = (lum(a), lum(b));
        a.max(b) / a.min(b)
    }

    /// The worst ratio of `color` on `fill`, over black and over white behind the glass.
    fn worst(s: &Style, color: Color, fill: Fill) -> f32 {
        [[0.0; 3], [1.0; 3]]
            .map(|back| {
                let bar = over(s.palette().tint, back);
                ratio(
                    channels(color),
                    s.fill(fill).map_or(bar, |f| over(f, bar)),
                )
            })
            .into_iter()
            .fold(f32::MAX, f32::min)
    }

    #[test]
    fn white_and_near_black_tray_icons_show_on_the_frames_wood() {
        let rgb = |v: u32| {
            let [_, r, g, b] = v.to_be_bytes();
            channels(Color { r, g, b })
        };
        for icon in [0xffffff, 0x1a1a1a] {
            assert!(ratio(rgb(icon), rgb(WOOD)) >= 3.0, "{icon:06x}: {}", ratio(rgb(icon), rgb(WOOD)));
        }
    }

    #[test]
    fn text_is_readable_at_every_allowed_tint() {
        for dark in [false, true] {
            for percent in (MIN_TINT * 100.0).round() as u32..=100 {
                let mut t = Theme::default();
                let opacity = (percent as f32 / 100.0).max(MIN_TINT);
                t.dark.tint.opacity = opacity;
                t.light.tint.opacity = opacity;
                t.validate().unwrap();
                let s = Style::new(t, dark, GlassMode::Live, 30, None);
                for fill in [Fill::None, Fill::Hover, Fill::Active] {
                    for color in [s.text(fill), s.text_dim(fill)] {
                        let r = worst(&s, color, fill);
                        assert!(r >= 4.5, "dark {dark}, tint {percent}%, {fill:?}: {r:.2}");
                    }
                }
            }
        }
    }

    #[test]
    fn marks_stand_out_on_the_default_bar() {
        for dark in [false, true] {
            let s = Style::new(Theme::default(), dark, GlassMode::Live, 30, None);
            for color in [s.accent(Fill::None), s.paused(Fill::None), s.error(Fill::None)] {
                let r = worst(&s, color, Fill::None);
                assert!(r >= 3.0, "dark {dark} {color:?}: {r:.2}");
            }
        }
        let s = Style::new(Theme::default(), false, GlassMode::Live, 30, None);
        assert!(worst(&s, s.paused(Fill::None), Fill::None) > 3.3);
    }

    /// Under a pop-up's white sheen at its strongest, muted text stays readable and clearly
    /// weaker than primary text, and primary text keeps its floors.
    #[test]
    fn muted_and_sheen_stay_readable() {
        for dark in [false, true] {
            let s = Style::new(Theme::default(), dark, GlassMode::Live, 30, None);
            for sheen in [0.0, 0.10] {
                for back in [[0.0; 3], [1.0; 3]] {
                    let white = Color { r: 255, g: 255, b: 255 };
                    let bar = over(s.palette().tint, back);
                    let bar = over(Paint { color: white, opacity: sheen }, bar);
                    let primary = ratio(channels(s.text(Fill::None)), bar);
                    let color = s.text(Fill::None);
                    let muted = ratio(over(Paint { color, opacity: MUTED }, bar), bar);
                    assert!(muted >= 3.0, "dark {dark}, sheen {sheen}: {muted:.2}");
                    assert!(primary >= muted * 1.3, "dark {dark}: {primary:.2}, {muted:.2}");
                    assert!(primary >= 4.5, "dark {dark}, sheen {sheen}: {primary:.2}");
                    for fill in [Fill::Hover, Fill::Active] {
                        let under = over(s.fill(fill).unwrap(), bar);
                        let r = ratio(channels(s.text(fill)), under);
                        assert!(r >= 3.7, "dark {dark}, sheen {sheen}, {fill:?}: {r:.2}");
                    }
                }
            }
        }
    }

    #[test]
    fn ink_is_readable_on_the_parchment() {
        for (dark, phase) in [false, true].into_iter().flat_map(|d| [Phase::Morning, Phase::Day, Phase::Dusk, Phase::Night].map(|p| (d, p))) {
            let s = Style::new(Theme::default(), dark, GlassMode::Live, 30, None).framed(phase);
            for parchment in [frame::colours(phase).parchment, frame::colours(phase).shade] {
                let [_, r, g, b] = parchment.to_be_bytes();
                let back = channels(Color { r, g, b });
                for fill in [Fill::None, Fill::Hover, Fill::Active] {
                    let under = s.fill(fill).map_or(back, |f| over(f, back));
                    // The secondary colour too, on a button, whatever `text_dim` picks there.
                    for color in [s.text(fill), s.text_dim(fill), s.palette().text_secondary] {
                        let r = ratio(channels(color), under);
                        assert!(r >= 4.5, "{phase:?}, dark {dark}, {fill:?}, {color:?}: {r:.2}");
                    }
                    for color in [s.accent(fill), s.paused(fill), s.error(fill)] {
                        let r = ratio(channels(color), under);
                        assert!(r >= 3.0, "{phase:?}, dark {dark}, {fill:?}, {color:?}: {r:.2}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_frames_look_is_the_bars_alone() {
        for dark in [false, true] {
            let panels = Style::new(Theme::default(), dark, GlassMode::Wallpaper, 30, None);
            let before = panels.clone();
            let bar = panels.framed(Phase::Night);
            assert_eq!(panels, before);
            assert_ne!(bar.palette(), panels.palette());
            // Only the palettes and the mode differ: sizes, radii and motion are the theme's.
            let mut back = bar.clone();
            (back.theme.light, back.theme.dark, back.mode) = (before.theme.light.clone(), before.theme.dark.clone(), before.mode);
            assert_eq!(back, before);
            assert_eq!(bar.text_dim(Fill::None), bar.palette().text_secondary);
        }
    }

    #[test]
    fn secondary_text_gives_way() {
        let style = |opacity, mode| {
            let mut t = Theme::default();
            t.dark.tint.opacity = opacity;
            Style::new(t, true, mode, 30, None)
        };
        let s = style(0.78, GlassMode::Live);
        let (primary, secondary) = (s.theme.dark.text_primary, s.theme.dark.text_secondary);
        assert_eq!(s.text_dim(Fill::None), secondary);
        assert_eq!(s.text_dim(Fill::Hover), primary);
        assert_eq!(s.text_dim(Fill::Active), primary);
        assert_eq!(style(0.77, GlassMode::Live).text_dim(Fill::None), primary);
        // A solid bar is opaque whatever the tint setting.
        assert_eq!(style(0.77, GlassMode::Solid).text_dim(Fill::None), secondary);
    }

    #[test]
    fn high_contrast_uses_system_colours_only() {
        let color = |v| Color { r: v, g: v, b: v };
        let c = Contrast {
            window: color(1),
            text: color(2),
            highlight: color(3),
            highlight_text: color(4),
        };
        let s = Style::new(Theme::default(), true, GlassMode::Live, 30, Some(c));
        assert_eq!(s.mode, GlassMode::Solid);
        assert!(s.high_contrast());
        for (f, want) in [(Fill::None, 2), (Fill::Hover, 4), (Fill::Active, 4)] {
            for got in [s.text(f), s.text_dim(f), s.accent(f), s.paused(f), s.error(f)] {
                assert_eq!(got, color(want));
            }
        }
        let p = s.palette();
        assert_eq!((p.tint.color, p.tint.opacity), (color(1), 1.0));
        assert_eq!((p.highlight.opacity, p.shadow.opacity), (0.0, 0.0));
    }
}
