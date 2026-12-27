fn main() {
    println!("cargo:rerun-if-changed=assets/icons/icon.ico");
    println!("cargo:rerun-if-changed=assets/icons/tray-light.ico");
    println!("cargo:rerun-if-changed=assets/icons/tray-dark.ico");
    println!("cargo:rerun-if-changed=assets/name.txt");
    println!("cargo:rerun-if-changed=assets/windows.manifest");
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
