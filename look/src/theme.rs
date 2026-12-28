//! Typed theme loaded from TOML. `default.toml` is the only source of default values;
//! a user theme is merged over it, so it may hold just the keys it changes.

use crate::motion::Curve;
use serde::Deserialize;
use std::fmt;
use toml::{Table, Value};

/// Below this, primary text on an active button drops under 4.5:1 over a white backdrop in
/// the dark palette (checked in `style.rs`).
pub const MIN_TINT: f32 = 0.68;

const DEFAULT: &str = include_str!("default.toml");

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub size: Sizes,
    pub layout: Layout,
    pub radius: Radius,
    pub glass: Glass,
    pub motion: Motion,
    pub light: Palette,
    pub dark: Palette,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sizes {
    pub standard: Size,
    pub compact: Size,
    pub touch: Size,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Size {
    pub bar: f32,
    pub button: f32,
    pub icon: f32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub margin_floating: f32,
    pub margin_docked: f32,
    pub button_gap: f32,
    pub zone_gap: f32,
    pub end_art: EndArt,
}

/// The pixel art at both ends of the dock (`decor.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EndArt {
    None,
    Homestead,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Radius {
    pub bar: f32,
    pub bar_docked: f32,
    pub button: f32,
    pub flyout: f32,
    pub thumbnail: f32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glass {
    /// Gaussian sigma behind the body of the glass.
    pub blur_core: f32,
    /// Gaussian sigma in the refraction band.
    pub blur_rim: f32,
    /// Width of the refraction band; also the glass thickness used for bending.
    pub band: f32,
    pub index: f32,
    /// How far outside the bar the outermost pixel looks. A capture needs this much margin.
    pub max_shift: f32,
    pub tint_edge: f32,
    pub tint_ramp: f32,
    /// `tint_ramp` for panes marked as panels.
    pub panel_tint_ramp: f32,
    pub highlight_width: f32,
    pub highlight_opposite: f32,
    pub edge_width: f32,
    pub shadow_y: f32,
    pub shadow_blur: f32,
}

/// Curves, and durations in milliseconds.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    pub entrance: Curve,
    pub r#move: Curve,
    pub hover: f32,
    pub press_down: f32,
    pub press_up: f32,
    pub lens: f32,
    /// Largest stretch of the active lens while it travels, as a fraction.
    pub lens_stretch: f32,
    pub flyout_in: f32,
    pub flyout_out: f32,
    pub reorder: f32,
    pub auto_hide_in: f32,
    pub auto_hide_out: f32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Palette {
    pub tint: Paint,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub hover: Paint,
    pub active: Paint,
    pub accent: Color,
    pub paused: Color,
    pub error: Color,
    pub highlight: Paint,
    pub edge: Paint,
    pub shadow: Paint,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Paint {
    pub color: Color,
    pub opacity: f32,
}

/// sRGB colour, written `#RRGGBB` in TOML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl TryFrom<String> for Color {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        s.strip_prefix('#')
            .filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|h| u32::from_str_radix(h, 16).ok())
            .map(|v| Color {
                r: (v >> 16) as u8,
                g: (v >> 8) as u8,
                b: v as u8,
            })
            .ok_or_else(|| format!("`{s}` is not a #RRGGBB colour"))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ThemeError {
    /// Not valid TOML, or a value of the wrong type.
    Parse(String),
    UnknownKey(String),
    OutOfRange {
        key: String,
        value: f32,
        min: f32,
        max: f32,
    },
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Parse(msg) => f.write_str(msg.trim_end()),
            Self::UnknownKey(key) => write!(f, "unknown theme key `{key}`"),
            Self::OutOfRange {
                key,
                value,
                min,
                max,
            } => {
                write!(f, "`{key}` is {value}, expected {min} to {max}")
            }
        }
    }
}

impl std::error::Error for ThemeError {}

impl Default for Theme {
    fn default() -> Self {
        toml::from_str(DEFAULT).expect("default.toml is checked by tests")
    }
}

impl Theme {
    /// Parses a user theme over the defaults and validates the result.
    pub fn from_toml(text: &str) -> Result<Self, ThemeError> {
        let parse = |e: toml::de::Error| ThemeError::Parse(e.to_string());
        let user: Table = text.parse().map_err(parse)?;
        let mut merged: Table = DEFAULT.parse().map_err(parse)?;
        merge(&mut merged, user, "")?;
        let theme: Theme = merged.try_into().map_err(parse)?;
        theme.validate()?;
        Ok(theme)
    }

    /// Checks every number against its allowed range. Call it again after changing a
    /// field in code, for example from a settings slider.
    pub fn validate(&self) -> Result<(), ThemeError> {
        macro_rules! check {
            ($($first:ident $(. $rest:ident)* : $min:expr, $max:expr;)+) => {$(
                in_range(
                    concat!(stringify!($first) $(, ".", stringify!($rest))*),
                    self.$first$(.$rest)*, $min, $max,
                )?;
            )+};
        }
        check! {
            size.standard.bar: 24.0, 96.0;
            size.standard.button: 16.0, self.size.standard.bar;
            size.standard.icon: 8.0, self.size.standard.button;
            size.compact.bar: 24.0, 96.0;
            size.compact.button: 16.0, self.size.compact.bar;
            size.compact.icon: 8.0, self.size.compact.button;
            size.touch.bar: 24.0, 96.0;
            size.touch.button: 16.0, self.size.touch.bar;
            size.touch.icon: 8.0, self.size.touch.button;
            layout.margin_floating: 0.0, 48.0;
            layout.margin_docked: 0.0, 48.0;
            layout.button_gap: 0.0, 48.0;
            layout.zone_gap: 0.0, 96.0;
            radius.bar: 0.0, 48.0;
            radius.bar_docked: 0.0, 48.0;
            radius.button: 0.0, 48.0;
            radius.flyout: 0.0, 48.0;
            radius.thumbnail: 0.0, 48.0;
            glass.blur_core: 0.0, 64.0;
            glass.blur_rim: 0.0, 64.0;
            glass.band: 0.0, 48.0;
            glass.index: 1.0, 2.5;
            glass.max_shift: 0.0, 32.0;
            glass.tint_edge: 0.0, MIN_TINT;
            glass.tint_ramp: 0.0, 5.0;
            glass.panel_tint_ramp: 0.0, 16.0;
            glass.highlight_width: 0.0, 8.0;
            glass.highlight_opposite: 0.0, 1.0;
            glass.edge_width: 0.0, 8.0;
            glass.shadow_y: 0.0, 32.0;
            glass.shadow_blur: 0.0, 64.0;
            motion.hover: 0.0, 2000.0;
            motion.press_down: 0.0, 2000.0;
            motion.press_up: 0.0, 2000.0;
            motion.lens: 0.0, 2000.0;
            motion.lens_stretch: 0.0, 0.06;
            motion.flyout_in: 0.0, 2000.0;
            motion.flyout_out: 0.0, 2000.0;
            motion.reorder: 0.0, 2000.0;
            motion.auto_hide_in: 0.0, 2000.0;
            motion.auto_hide_out: 0.0, 2000.0;
            light.tint.opacity: MIN_TINT, 1.0;
            light.hover.opacity: 0.0, 1.0;
            light.active.opacity: 0.0, 1.0;
            light.highlight.opacity: 0.0, 1.0;
            light.edge.opacity: 0.0, 1.0;
            light.shadow.opacity: 0.0, 1.0;
            dark.tint.opacity: MIN_TINT, 1.0;
            dark.hover.opacity: 0.0, 1.0;
            dark.active.opacity: 0.0, 1.0;
            dark.highlight.opacity: 0.0, 1.0;
            dark.edge.opacity: 0.0, 1.0;
            dark.shadow.opacity: 0.0, 1.0;
        }
        // y is limited to 0..1 as well: that is what makes every curve monotonic.
        for (key, curve) in [
            ("motion.entrance", self.motion.entrance),
            ("motion.move", self.motion.r#move),
        ] {
            for v in [curve.x1, curve.y1, curve.x2, curve.y2] {
                in_range(key, v, 0.0, 1.0)?;
            }
        }
        Ok(())
    }
}

fn in_range(key: &str, value: f32, min: f32, max: f32) -> Result<(), ThemeError> {
    // `contains` is false for NaN, which TOML can express.
    if (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(ThemeError::OutOfRange {
            key: key.into(),
            value,
            min,
            max,
        })
    }
}

fn merge(base: &mut Table, user: Table, prefix: &str) -> Result<(), ThemeError> {
    for (key, value) in user {
        let path = format!("{prefix}{key}");
        match (base.get_mut(&key), value) {
            (None, _) => return Err(ThemeError::UnknownKey(path)),
            (Some(Value::Table(b)), Value::Table(u)) => merge(b, u, &format!("{path}."))?,
            (Some(slot), value) if slot.is_table() || value.is_table() => {
                let (want, got) = (slot.type_str(), value.type_str());
                return Err(ThemeError::Parse(format!(
                    "`{path}` is a {got}, expected a {want}"
                )));
            }
            (Some(slot), value) => *slot = value,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_valid_and_empty_input_equals_it() {
        Theme::default().validate().unwrap();
        assert_eq!(Theme::from_toml("").unwrap(), Theme::default());
    }

    #[test]
    fn partial_override_keeps_siblings() {
        let t = Theme::from_toml("[dark]\ntint.opacity = 0.9\n[size.standard]\nbar = 52").unwrap();
        assert_eq!((t.dark.tint.opacity, t.light.tint.opacity), (0.9, 0.68));
        assert_eq!(
            t.dark.tint.color,
            Color {
                r: 0x12,
                g: 0x15,
                b: 0x1B
            }
        );
        assert_eq!((t.size.standard.bar, t.size.standard.button), (52.0, 40.0));
    }

    #[test]
    fn bad_values_name_their_key() {
        Theme::from_toml("[glass]\npanel_tint_ramp = 16").unwrap();
        for (text, key) in [
            ("glas = 1", "glas"),
            ("[glass]\nindx = 1.4", "glass.indx"),
            ("[dark.tint]\nalpha = 1.0", "dark.tint.alpha"),
            ("[light]\ntint.opacity = 0.67", "light.tint.opacity"),
            ("[glass]\nindex = 0.9", "glass.index"),
            ("[glass]\ntint_ramp = 5.1", "glass.tint_ramp"),
            ("[glass]\npanel_tint_ramp = 16.1", "glass.panel_tint_ramp"),
            ("[glass]\nband = nan", "glass.band"),
            ("[size.compact]\nbutton = 40", "size.compact.button"),
            ("[motion]\nmove = [0, 0, 1.2, 1]", "motion.move"),
            ("[motion]\nhover = -1", "motion.hover"),
            // Wrong types and malformed colours.
            ("glass = 3", "glass"),
            ("[glass]\nindex = \"x\"", "glass.index"),
            ("[dark]\naccent = \"#12345\"", "dark.accent"),
            ("[layout]\nend_art = \"castle\"", "layout.end_art"),
            ("[motion]\nentrance = [0, 1]", "motion.entrance"),
        ] {
            let msg = Theme::from_toml(text).unwrap_err().to_string();
            assert!(msg.contains(&format!("`{key}`")), "{text:?} gave: {msg}");
        }
        assert!(matches!(
            Theme::from_toml("[glass"),
            Err(ThemeError::Parse(_))
        ));
    }
}
