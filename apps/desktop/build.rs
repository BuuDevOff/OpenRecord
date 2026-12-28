//! Gives the Windows executable the Open Record icon and its version
//! information (ADR-0035).
//!
//! The icon is resource 1, the one GPUI loads for its windows, so the same
//! icon shows in Explorer, on the taskbar and in the title bar. Other
//! platforms carry the icon outside the program: `Open Record.app` on
//! macOS, `fr.buudevoff.openrecord.desktop` on Linux (see the release workflow).

const ICON: &str = "assets/openrecord.ico";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(ICON)
        .set("ProductName", "Open Record")
        .set("FileDescription", "Open Record")
        .set("InternalName", "openrecord")
        .set("OriginalFilename", "openrecord.exe")
        .set("CompanyName", "BuuDevOff")
        .set("LegalCopyright", "Copyright (c) 2026 BuuDevOff");
    if let Err(error) = resource.compile() {
        panic!("cannot embed the icon and version resource: {error}");
    }
}
