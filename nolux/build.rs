//! Embeds the Nolux application icon (`assets/nolux.ico`) into the Windows executable.
//!
//! Generates the `.rc` file in `OUT_DIR` with an absolute icon path using forward slashes so
//! both Windows MSVC `rc.exe` (which resolves relative paths against CWD) and Linux MinGW
//! `windres` find the icon reliably. The `asInvoker` execution-level manifest is embedded by
//! `gpui` (`windows-manifest` feature via `gpui_platform`).

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/nolux.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let icon = std::path::absolute(manifest_dir.join("assets/nolux.ico")).unwrap();
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let rc = out_dir.join("nolux.rc");

    let icon_path = icon.display().to_string().replace('\\', "/");
    std::fs::write(&rc, format!("1 ICON \"{icon_path}\"\n")).unwrap();

    embed_resource::compile(Path::new(&rc), embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
