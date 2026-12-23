//! Which theme is in force. `default` is built in; any other name is a file in the themes
//! folder. A file that cannot be read or has a mistake leaves the last good theme in use.
//! The caller reads the file, so nothing here touches the disk.

use crate::theme::Theme;

/// The file name a theme's name stands for; None for `default`, which is built in.
pub fn file_of(name: &str) -> Option<String> {
    let stem = match name.rsplit_once('.') {
        Some((stem, ext)) if ext.eq_ignore_ascii_case("toml") => stem,
        _ => name,
    };
    // Windows file names ignore case.
    (!stem.eq_ignore_ascii_case("default")).then(|| format!("{stem}.toml"))
}

/// The last theme that loaded; the built-in one until then.
#[derive(Debug, Clone, Default)]
pub struct Themes {
    good: Theme,
}

impl Themes {
    pub fn current(&self) -> &Theme {
        &self.good
    }

    /// Takes the theme called `name` (a plain file name, as the settings check it). `read` gets
    /// the file name and gives its text, or why it cannot; it is not called for `default`.
    /// Returns what to tell the user when the theme could not be taken.
    pub fn load(
        &mut self,
        name: &str,
        read: impl FnOnce(&str) -> Result<String, String>,
    ) -> Option<String> {
        let Some(file) = file_of(name) else {
            self.good = Theme::default();
            return None;
        };
        let loaded = read(&file).and_then(|text| {
            // Notepad may put a byte order mark first.
            Theme::from_toml(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())
        });
        match loaded {
            Ok(theme) => {
                self.good = theme;
                None
            }
            Err(why) => Some(format!(
                "The theme {file} was not loaded: {why}. The last good theme stays in use."
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: &str = "[size.standard]\nbar = 52";

    fn bar(t: &Themes) -> f32 {
        t.current().size.standard.bar
    }

    #[test]
    fn names_become_file_names() {
        for built_in in ["default", "Default", "default.toml", "DEFAULT.TOML"] {
            assert_eq!(file_of(built_in), None, "{built_in}");
        }
        for (name, file) in [
            ("deep-sea", "deep-sea.toml"),
            ("Deep Sea.toml", "Deep Sea.toml"),
            ("Deep Sea.TOML", "Deep Sea.toml"),
            ("my.v2", "my.v2.toml"),
            ("kính", "kính.toml"),
        ] {
            assert_eq!(file_of(name).as_deref(), Some(file), "{name}");
        }
    }

    #[test]
    fn default_is_built_in_and_reads_nothing() {
        let mut t = Themes::default();
        assert_eq!(t.current(), &Theme::default());
        assert_eq!(t.load("wide", |_| Ok(WIDE.into())), None);
        assert_eq!(t.load("default", |_| panic!("read")), None);
        assert_eq!(t.current(), &Theme::default());
    }

    #[test]
    fn a_bad_theme_keeps_the_last_good_one() {
        let mut t = Themes::default();
        let why = t.load("gone", |_| Err("not found".into())).unwrap();
        assert!(why.contains("gone.toml") && why.contains("not found"), "{why}");
        assert_eq!(t.current(), &Theme::default());

        let with_mark = format!("\u{feff}{WIDE}");
        assert_eq!(t.load("wide", |f| {
            assert_eq!(f, "wide.toml");
            Ok(with_mark)
        }), None);
        assert_eq!(bar(&t), 52.0);

        for text in ["[size", "[size.standard]\nbar = 5", "nope = 1"] {
            assert!(t.load("wide", |_| Ok(text.into())).is_some(), "{text}");
            assert_eq!(bar(&t), 52.0, "{text}");
        }
    }
}
