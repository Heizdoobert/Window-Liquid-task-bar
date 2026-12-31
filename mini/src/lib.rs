//! The parts of liquid-mini that need neither a window nor a web view, so their tests run
//! without WebView2Loader.dll.

pub mod memory;
pub mod place;
pub mod policy;
pub mod qa;
pub mod search;
pub mod track;
pub mod xdg;
