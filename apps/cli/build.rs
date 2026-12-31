//! Gives `or.exe` the Open Record icon, its version information and its
//! library search order, as the installer's (ADR-0371), and puts the plugin
//! templates in `or`, so that `or plugin new` works offline.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

const ICON: &str = "../desktop/assets/openrecord.ico";
const TEMPLATES: &str = "../../templates/plugins";
/// The languages with a folder of their own there. Those in Rust, which the
/// tests of `openrecord-plugins` build, are beside them.
const LANGUAGES: [&str; 5] = ["js", "ts", "lua", "go", "wgsl"];
/// What tells an editor what Open Record offers, by language: each template
/// has a copy.
const TYPES: [(&str, &str); 3] = [
    ("js", "../../sdk/js/openrecord.d.ts"),
    ("ts", "../../sdk/js/openrecord.d.ts"),
    ("lua", "../../sdk/lua/openrecord.lua"),
];

/// Whether a file or folder of a template is part of it: not what a build,
/// a packaging or a key left there, nor what is said of the template itself.
fn is_part(name: &str) -> bool {
    let left = [".seed", ".orplugin", ".exe", ".lock"];
    !matches!(
        name,
        "target" | "build" | "package" | "node_modules" | "README.md"
    ) && !left.iter().any(|end| name.ends_with(end))
}

/// The files of `folder`, by their path in it, in order.
fn files_of(folder: &Path, inside: &str, found: &mut Vec<(String, PathBuf)>) {
    let entries = fs::read_dir(folder).expect("a template folder");
    let mut entries: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().unwrap().to_str().expect("a plain name");
        if !is_part(name) {
            continue;
        }
        if path.is_dir() {
            files_of(&path, &format!("{inside}{name}/"), found);
        } else {
            found.push((format!("{inside}{name}"), path));
        }
    }
}

/// Write the table of every template: language, kind, path and text.
fn embed_templates() {
    println!("cargo:rerun-if-changed={TEMPLATES}");
    let root = fs::canonicalize(TEMPLATES).expect("the templates");
    let mut table = "&[\n".to_owned();
    let mut add = |language: &str, kind: &Path| {
        let mut files = Vec::new();
        files_of(kind, "", &mut files);
        for (_, types) in TYPES.iter().filter(|(its, _)| *its == language) {
            println!("cargo:rerun-if-changed={types}");
            let path = fs::canonicalize(types).expect("the types of a script");
            let name = path.file_name().unwrap().to_str().unwrap().to_owned();
            files.push((name, path));
        }
        let kind = kind.file_name().unwrap().to_str().unwrap();
        for (name, path) in files {
            let path = path.to_str().expect("a plain path");
            writeln!(
                table,
                "({language:?}, {kind:?}, {name:?}, include_str!({path:?})),"
            )
            .unwrap();
        }
    };
    let folders = |folder: &Path| -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(folder) else {
            return Vec::new();
        };
        let mut folders: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
        folders.retain(|path| path.is_dir());
        folders.sort();
        folders
    };
    for kind in folders(&root) {
        let name = kind.file_name().unwrap().to_str().unwrap();
        if !LANGUAGES.contains(&name) {
            add("rust", &kind);
        }
    }
    for language in LANGUAGES {
        for kind in folders(&root.join(language)) {
            add(language, &kind);
        }
    }
    table.push(']');
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("templates.rs"), table).expect("the table of the templates");
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    embed_templates();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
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
