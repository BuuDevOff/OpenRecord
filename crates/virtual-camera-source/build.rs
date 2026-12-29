//! Gives the camera component its version information: signing refuses a
//! file without the product's name and version (ADR-0434).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut resource = winresource::WindowsResource::new();
    resource
        .set("ProductName", "Open Record")
        .set("FileDescription", "Open Record virtual camera")
        .set("InternalName", "openrecord_virtual_camera_source")
        .set("OriginalFilename", "openrecord_virtual_camera_source.dll")
        .set("CompanyName", "BuuDevOff")
        .set("LegalCopyright", "Copyright (c) 2026 BuuDevOff");
    if let Err(error) = resource.compile() {
        panic!("cannot embed the version resource: {error}");
    }
}
