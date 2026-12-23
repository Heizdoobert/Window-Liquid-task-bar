//! Where Linux keeps a program's data (XDG base directory rules).

use std::ffi::OsString;
use std::path::PathBuf;

/// `XDG_DATA_HOME` when it is an absolute path, else `~/.local/share`.
pub fn data_home(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let absolute = |v: Option<OsString>| v.map(PathBuf::from).filter(|p| p.has_root());
    absolute(xdg).or_else(|| Some(absolute(home)?.join(".local").join("share")))
}

/// Makes `dir` a folder of user `uid` that no one else can enter, or says why it cannot be
/// one: a link, a file or another user's folder is not used.
#[cfg(unix)]
pub fn private_dir(dir: &std::path::Path, uid: u32) -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, PermissionsExt as _};

    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    // Of the name itself, not of what a link there points to.
    let found = std::fs::symlink_metadata(dir)?;
    if !found.is_dir() || found.uid() != uid {
        return Err(Error::other(format!("{} is not a folder of this user's", dir.display())));
    }
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn only_a_folder_of_our_own_is_used() {
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};

        let base = std::env::temp_dir().join(format!("liquid-mini-test-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let uid = std::fs::metadata(&base).unwrap().uid();
        let dir = base.join("dir");
        private_dir(&dir, uid).unwrap();
        private_dir(&dir, uid).unwrap();
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert!(private_dir(&dir, uid + 1).is_err());
        symlink(&dir, base.join("link")).unwrap();
        assert!(private_dir(&base.join("link"), uid).is_err());
        std::fs::write(base.join("file"), "").unwrap();
        assert!(private_dir(&base.join("file"), uid).is_err());
        std::fs::remove_dir_all(&base).unwrap();
    }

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
