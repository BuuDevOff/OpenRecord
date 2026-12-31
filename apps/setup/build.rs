//! Packs the files the installer carries, and gives the program its icon,
//! its version information and its library search order (ADR-0371).
//!
//! `OPENRECORD_SETUP_STAGE` names the folder of files to carry. Without
//! it the pack is empty, and the program is the uninstaller.

#[path = "src/pack.rs"]
#[allow(dead_code)]
mod pack;

use std::path::{Path, PathBuf};

const ICON: &str = "../desktop/assets/openrecord.ico";
const STAGE: &str = "OPENRECORD_SETUP_STAGE";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/pack.rs");
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-env-changed={STAGE}");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let stage = std::env::var_os(STAGE).filter(|folder| !folder.is_empty());
    let (packed, size) = stage.as_deref().map_or_else(Default::default, |folder| {
        println!("cargo:rerun-if-changed={}", folder.to_string_lossy());
        pack_folder(Path::new(folder))
    });
    std::fs::write(out.join("files.pack"), &packed).expect("cannot write the pack");
    // What the window says the program takes on the disk (ADR-0469).
    std::fs::write(out.join("files.size"), format!("{size}_u64")).expect("cannot write the size");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Libraries come from the system folder only: an installer runs
        // from the download folder, where anyone may have put a DLL, and
        // it is started with administrator rights.
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }
    let (description, file) = if packed.is_empty() {
        ("Open Record uninstaller", "unins000.exe")
    } else {
        ("Open Record installer", "openrecord-setup.exe")
    };
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(ICON)
        .set("ProductName", "Open Record")
        .set("FileDescription", description)
        .set("InternalName", "openrecord-setup")
        .set("OriginalFilename", file)
        .set("CompanyName", "BuuDevOff")
        .set("LegalCopyright", "Copyright (c) 2026 BuuDevOff");
    if let Err(error) = resource.compile() {
        panic!("cannot embed the icon and version resource: {error}");
    }
}

/// Every file of `folder`, by name, so that the same files give the same
/// installer, and the bytes they take unpacked.
fn pack_folder(folder: &Path) -> (Vec<u8>, u64) {
    let mut files: Vec<pack::File> = std::fs::read_dir(folder)
        .unwrap_or_else(|error| panic!("cannot read {STAGE}: {error}"))
        .map(|entry| {
            let path = entry.expect("a folder entry").path();
            println!("cargo:rerun-if-changed={}", path.display());
            pack::File {
                name: path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .expect("a file name")
                    .to_owned(),
                bytes: std::fs::read(&path)
                    .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display())),
            }
        })
        .collect();
    files.sort_by(|a, b| a.name.cmp(&b.name));
    let size = files.iter().map(|file| file.bytes.len() as u64).sum();
    (pack::write(&files).expect("cannot pack the files"), size)
}
