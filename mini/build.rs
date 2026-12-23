//! Puts WebView2Loader.dll beside the executable. With the GNU toolchain `webview2-com-sys`
//! links the loader dynamically, so `liquid-mini.exe` does not start without it.

use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../Cargo.lock");
    let var = |name: &str| env::var(name).unwrap_or_else(|_| panic!("{name} is not set"));
    if var("CARGO_CFG_TARGET_OS") != "windows" || var("CARGO_CFG_TARGET_ENV") == "msvc" {
        return;
    }
    let arch = match var("CARGO_CFG_TARGET_ARCH").as_str() {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        other => panic!("no WebView2 loader for {other}"),
    };

    // The DLL comes from the very crate version that is linked.
    let out = Command::new(var("CARGO"))
        .args(["metadata", "--locked", "--format-version", "1", "--filter-platform", &var("TARGET")])
        .arg("--manifest-path")
        .arg(Path::new(&var("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
        .output()
        .expect("cargo metadata did not run");
    assert!(out.status.success(), "cargo metadata failed: {}", String::from_utf8_lossy(&out.stderr));
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).expect("cargo metadata is not JSON");
    let manifest = meta["packages"]
        .as_array()
        .and_then(|all| all.iter().find(|p| p["name"] == "webview2-com-sys"))
        .and_then(|p| p["manifest_path"].as_str())
        .expect("webview2-com-sys is not in the dependency graph");
    let dll = Path::new(manifest).with_file_name(arch).join("WebView2Loader.dll");

    // OUT_DIR is somewhere under <target>/<profile>/build/.
    let out_dir = PathBuf::from(var("OUT_DIR"));
    let profile = out_dir
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(Path::parent)
        .expect("OUT_DIR has no build directory above it");
    let dest = profile.join("WebView2Loader.dll");
    std::fs::copy(&dll, &dest).unwrap_or_else(|e| panic!("copy {} to {}: {e}", dll.display(), dest.display()));
    println!("cargo:rerun-if-changed={}", dest.display());
}
