//! Which kind of glass to draw.

use serde::Deserialize;

/// Ordered from cheapest to most expensive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GlassMode {
    /// Opaque fill, no backdrop.
    Solid,
    /// Blurred wallpaper, redrawn only when it changes.
    Wallpaper,
    /// Live capture of what is behind the bar.
    Live,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModeConfig {
    pub mode: GlassMode,
    pub on_battery: GlassMode,
}

impl Default for ModeConfig {
    fn default() -> Self {
        Self {
            mode: GlassMode::Live,
            on_battery: GlassMode::Wallpaper,
        }
    }
}

/// System state; the default is a healthy desktop on mains power.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Environment {
    pub high_contrast: bool,
    pub no_gpu: bool,
    pub reduced_transparency: bool,
    pub battery_saver: bool,
    pub on_battery: bool,
    pub remote_session: bool,
    pub capture_lost: bool,
}

/// Each condition can only lower the mode, never raise it: a user who chose solid keeps
/// solid on battery, and `on_battery = "live"` cannot revive a lost capture.
pub fn choose(config: ModeConfig, env: Environment) -> GlassMode {
    if env.high_contrast || env.no_gpu || env.reduced_transparency || env.battery_saver {
        return GlassMode::Solid;
    }
    let mut mode = config.mode;
    if env.on_battery {
        mode = mode.min(config.on_battery);
    }
    if env.remote_session || env.capture_lost {
        mode = mode.min(GlassMode::Wallpaper);
    }
    mode
}

#[cfg(test)]
mod tests {
    use super::{GlassMode::*, *};

    #[test]
    fn every_branch() {
        let env = Environment::default();
        let on_battery = Environment {
            on_battery: true,
            ..env
        };
        let remote = Environment {
            remote_session: true,
            ..env
        };
        let lost = Environment {
            capture_lost: true,
            ..env
        };
        let cfg = |mode, on_battery| ModeConfig { mode, on_battery };
        let default = ModeConfig::default();

        for solid in [
            Environment {
                high_contrast: true,
                ..env
            },
            Environment {
                no_gpu: true,
                ..env
            },
            Environment {
                reduced_transparency: true,
                ..env
            },
            Environment {
                battery_saver: true,
                ..env
            },
            // Solid conditions win over the wallpaper ones.
            Environment {
                battery_saver: true,
                on_battery: true,
                remote_session: true,
                ..env
            },
        ] {
            assert_eq!(choose(cfg(Live, Live), solid), Solid, "{solid:?}");
        }
        for mode in [Live, Wallpaper, Solid] {
            assert_eq!(choose(cfg(mode, Wallpaper), env), mode);
            assert_eq!(choose(cfg(Live, mode), on_battery), mode);
        }
        assert_eq!(choose(default, on_battery), Wallpaper);
        assert_eq!(choose(default, remote), Wallpaper);
        assert_eq!(choose(default, lost), Wallpaper);
        // Never raised.
        for e in [on_battery, remote, lost] {
            assert_eq!(choose(cfg(Solid, Wallpaper), e), Solid);
        }
        assert_eq!(
            choose(
                cfg(Live, Live),
                Environment {
                    capture_lost: true,
                    ..on_battery
                }
            ),
            Wallpaper
        );
    }

    #[test]
    fn config_from_toml() {
        let c: ModeConfig = toml::from_str("mode = \"solid\"").unwrap();
        assert_eq!(
            c,
            ModeConfig {
                mode: Solid,
                on_battery: Wallpaper
            }
        );
        assert!(toml::from_str::<ModeConfig>("mod = \"solid\"").is_err());
    }
}
