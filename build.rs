use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");
    println!("cargo:rerun-if-changed=assets/icons/tray-light.ico");
    println!("cargo:rerun-if-changed=assets/icons/tray-dark.ico");
    println!("cargo:rerun-if-changed=assets/name.txt");
    println!("cargo:rerun-if-changed=assets/windows.manifest");

    // Decompress embedded databases into OUT_DIR so the executable stores plain UTF-8 text instead of
    // high-entropy compressed blobs (same .zip download size, faster startup, lower AV false positives).
    let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR");
    for (src, dst) in [
        ("assets/data/saves.json.gz", "saves.json"),
        ("assets/data/catalog.json.gz", "catalog.json"),
        ("assets/data/switch.txt.gz", "switch.txt"),
        ("assets/data/wii.txt.gz", "wii.txt"),
        ("assets/data/registry-keys.txt.gz", "registry-keys.txt"),
    ] {
        println!("cargo:rerun-if-changed={src}");
        let file = File::open(src).unwrap_or_else(|e| panic!("failed to open {src}: {e}"));
        let mut decoder = flate2::read::GzDecoder::new(file);
        let mut raw = Vec::new();
        decoder.read_to_end(&mut raw).unwrap_or_else(|e| panic!("failed to decode {src}: {e}"));
        fs::write(Path::new(&out_dir).join(dst), raw).unwrap_or_else(|e| panic!("failed to write {dst}: {e}"));
    }

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut recursos = winresource::WindowsResource::new();
        recursos.set_icon("assets/icons/icon.ico");
        // The same numbers as in `src/app/tray.rs`.
        recursos.set_icon_with_id("assets/icons/tray-light.ico", "2");
        recursos.set_icon_with_id("assets/icons/tray-dark.ico", "3");
        recursos.set("ProductName", include_str!("assets/name.txt"));
        recursos.set("FileDescription", "SavePlus, backups for your game saves");
        recursos.set("CompanyName", "SavePlus");
        recursos.set("LegalCopyright", "SavePlus contributors. GPL-3.0 license.");
        recursos.set("OriginalFilename", "SavePlus.exe");
        recursos.set("InternalName", include_str!("assets/name.txt"));
        recursos.set_manifest_file("assets/windows.manifest");
        recursos.compile().expect("could not embed the icon");
    }
}
