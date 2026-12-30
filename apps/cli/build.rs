//! Gives `or.exe` the Open Record icon, its version information and its
//! library search order, as the installer's (ADR-0371).

const ICON: &str = "../desktop/assets/openrecord.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // It is started from any folder: libraries come from the system's.
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(ICON)
        .set("ProductName", "Open Record")
        .set("FileDescription", "Open Record command line")
        .set("InternalName", "or")
        .set("OriginalFilename", "or.exe")
        .set("CompanyName", "BuuDevOff")
        .set("LegalCopyright", "Copyright (c) 2026 BuuDevOff");
    if let Err(error) = resource.compile() {
        panic!("cannot embed the icon and version resource: {error}");
    }
}
