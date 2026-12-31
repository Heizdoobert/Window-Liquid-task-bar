//! All of Glassbar. What needs Windows is compiled only there; the rest is plain logic whose
//! tests run on any system with `cargo test`. A module belongs in the first list when neither it
//! nor what it uses touches Windows. (All `pub`: other modules' helpers without a caller yet are
//! no warning, as in a program.)

pub mod badges;
pub mod config;
pub mod draw;
pub mod keys;
pub mod layout;
pub mod logic;
pub mod messages;
pub mod perf;
pub mod pins;
pub mod rescue;
pub mod search;
pub mod setup;
pub mod store;
pub mod taskgroup;
pub mod traydata;

#[cfg(windows)]
pub mod apps;
#[cfg(windows)]
pub mod controls;
#[cfg(windows)]
pub mod garden;
#[cfg(windows)]
pub mod gfx;
#[cfg(windows)]
pub mod glass;
#[cfg(windows)]
pub mod host;
#[cfg(windows)]
pub mod icons;
#[cfg(windows)]
pub mod install;
#[cfg(windows)]
pub mod jumplist;
#[cfg(windows)]
pub mod liquid;
#[cfg(windows)]
pub mod media;
#[cfg(windows)]
pub mod mixer;
#[cfg(windows)]
pub mod pad;
#[cfg(windows)]
pub mod panels;
#[cfg(windows)]
pub mod platform;
#[cfg(windows)]
pub mod startmenu;
#[cfg(windows)]
pub mod startwatch;
#[cfg(windows)]
pub mod status;
#[cfg(windows)]
pub mod taskbar;
#[cfg(windows)]
pub mod tasks;
#[cfg(windows)]
pub mod tray;
#[cfg(windows)]
pub mod ui;
#[cfg(windows)]
pub mod uia;
#[cfg(windows)]
pub mod view;
#[cfg(windows)]
pub mod winkey;

#[cfg(windows)]
use host::*;
#[cfg(windows)]
pub use host::main;

/// `search` needs these two types of `apps`, which is Windows' own otherwise.
// ponytail: a copy for the tests; goes once apps.rs keeps them in a plain module.
#[cfg(not(windows))]
pub mod apps {
    #[derive(Clone, Debug, PartialEq)]
    pub struct Entry {
        pub name: String,
        pub app_id: String,
        pub icon: Option<std::path::PathBuf>,
        pub exe: Option<String>,
    }

    #[derive(Clone, Debug, PartialEq)]
    pub enum Launch {
        Open(String),
        AppId(String),
    }
}
