//! Gives Glassbar.exe its icon, version details and manifest: a Windows resource compiled with
//! `zig rc` (there when cross-building with cargo-zigbuild), or else windres. With neither the
//! build still works, with a warning and Windows' default icon.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=glassbar.manifest");
    println!("cargo:rerun-if-changed=../assets/icon.ico");
    println!("cargo:rerun-if-env-changed=ZIG");
    // Only Windows executables carry a resource (Linux gets its icon from the desktop entry).
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os != "windows") {
        return;
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap_or_default());
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut parts: Vec<u32> = version.split(['.', '-']).filter_map(|p| p.parse().ok()).collect();
    parts.resize(4, 0);
    let nums = format!("{},{},{},{}", parts[0], parts[1], parts[2], parts[3]);
    let rc = format!(
        r#"1 ICON "glassbar.ico"
1 24 "glassbar.manifest"
1 VERSIONINFO
FILEVERSION {nums}
PRODUCTVERSION {nums}
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "AGregDev"
      VALUE "FileDescription", "Glassbar"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "Glassbar"
      VALUE "LegalCopyright", "MIT License"
      VALUE "OriginalFilename", "Glassbar.exe"
      VALUE "ProductName", "Glassbar"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    // windres runs the C preprocessor, which mishandles paths with spaces: work inside OUT_DIR
    // with relative names only.
    let ready = std::fs::copy(here.join("../assets/icon.ico"), out.join("glassbar.ico")).is_ok()
        && std::fs::copy(here.join("glassbar.manifest"), out.join("glassbar.manifest")).is_ok()
        && std::fs::write(out.join("glassbar.rc"), rc).is_ok();
    if !ready {
        println!("cargo:warning=could not prepare the icon and manifest resource");
        return;
    }
    let zig = std::env::var("ZIG").unwrap_or_else(|_| "zig".into());
    let run = |program: &str, args: &[&str]| Command::new(program).current_dir(&out).args(args).status().is_ok_and(|s| s.success());
    let made = if run(&zig, &["rc", "--", "glassbar.rc", "glassbar.res"]) {
        "glassbar.res"
    } else if run("windres", &["glassbar.rc", "-O", "coff", "-o", "glassbar-res.o"]) {
        "glassbar-res.o"
    } else {
        println!("cargo:warning=zig rc and windres both missing or failed: Glassbar.exe gets no icon and no manifest");
        return;
    };
    println!("cargo:rustc-link-arg-bins={}", out.join(made).display());
}
