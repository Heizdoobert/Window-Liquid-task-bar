//! Where Linux keeps a program's data (XDG base directory rules).

use std::ffi::OsString;
use std::path::PathBuf;

/// `XDG_DATA_HOME` when it is an absolute path, else `~/.local/share`.
pub fn data_home(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let absolute = |v: Option<OsString>| v.map(PathBuf::from).filter(|p| p.has_root());
    absolute(xdg).or_else(|| Some(absolute(home)?.join(".local").join("share")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_path_does_not_count() {
        let some = |v: &str| Some(OsString::from(v));
        let fallback = PathBuf::from("/home/a").join(".local").join("share");
        assert_eq!(data_home(some("/data"), some("/home/a")), Some(PathBuf::from("/data")));
        assert_eq!(data_home(some("data"), some("/home/a")), Some(fallback.clone()));
        assert_eq!(data_home(some(""), some("/home/a")), Some(fallback));
        assert_eq!(data_home(None, some("")), None);
    }
}
