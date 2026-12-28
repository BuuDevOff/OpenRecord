//! Protected content and capture permissions are never worked around
//! (ADR-0132, `TASK.md` 4.9).
//!
//! The capture backends take what the platform's capture APIs give:
//! black or missing pixels for a window that asks not to be captured or a
//! surface holding DRM-protected video, and a refusal when the user did
//! not allow capture. This test reads every Rust source and manifest of
//! the workspace and fails when one names an API that changes a window's
//! capture protection, reads the screen around the capture APIs, reaches
//! into another process, or edits the system's record of what the user
//! allowed. Adding one of them takes a change to ADR-0132 first.

use std::fs;
use std::path::{Path, PathBuf};

/// Names that have no place in Open Record, and why.
const FORBIDDEN: &[(&str, &str)] = &[
    (
        "SetWindowDisplayAffinity",
        "changes a window's protection from capture",
    ),
    (
        "MagSetWindowFilterList",
        "reads the screen through the Magnification API instead of a capture API",
    ),
    (
        "MagSetImageScalingCallback",
        "reads the screen through the Magnification API instead of a capture API",
    ),
    (
        "Win32_UI_Magnification",
        "brings in the Magnification API, a way around the capture APIs",
    ),
    (
        "DwmGetDxSharedSurface",
        "reads another window's surface through an undocumented call",
    ),
    ("CreateRemoteThread", "runs code inside another process"),
    ("WriteProcessMemory", "writes into another process"),
    ("VirtualAllocEx", "allocates inside another process"),
    ("SetWindowsHookEx", "loads code into other processes"),
    ("TCC.db", "edits macOS's record of what the user allowed"),
    ("tccutil", "resets macOS's record of what the user allowed"),
    (
        "kmsgrab",
        "reads the display's scan-out buffers around the ScreenCast portal",
    ),
    (
        "drmModeGetFB",
        "reads the display's scan-out buffers around the ScreenCast portal",
    ),
    ("CAP_SYS_ADMIN", "asks for privileges a capture never needs"),
];

/// Files that may name one of [`FORBIDDEN`], and which: a test that protects
/// a window of its own to see what is captured of it (ADR-0132).
const ALLOWED: &[(&str, &str)] = &[(
    "crates/capture/tests/window_affinity.rs",
    "SetWindowDisplayAffinity",
)];

/// Top-level folders of the workspace that hold code or manifests.
const ROOTS: &[&str] = &["apps", "crates", "tests", "tools", "xtask"];

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("the capture crate sits two folders below the workspace")
        .to_path_buf()
}

/// Every `.rs` file and `Cargo.toml` under `dir`, build output left out.
fn collect(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if name.starts_with("target") || name.starts_with('.') || name == "node_modules" {
                continue;
            }
            collect(&path, found);
        } else if name.ends_with(".rs") || name == "Cargo.toml" {
            found.push(path);
        }
    }
}

#[test]
fn no_source_works_around_capture_protection_or_permissions() {
    let root = workspace();
    let this_file = Path::new(file!())
        .file_name()
        .expect("this test has a file name")
        .to_owned();
    let mut files = vec![root.join("Cargo.toml")];
    for top in ROOTS {
        collect(&root.join(top), &mut files);
    }
    assert!(
        files.len() > 100,
        "only {} files found under {}: the walk is broken",
        files.len(),
        root.display()
    );
    let mut offences = Vec::new();
    for file in &files {
        if file.file_name() == Some(this_file.as_os_str()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(file) else {
            continue;
        };
        for (name, why) in FORBIDDEN {
            let relative = file.strip_prefix(&root).unwrap_or(file);
            let allowed = ALLOWED
                .iter()
                .any(|(file, allowed)| relative == Path::new(file) && allowed == name);
            if text.contains(name) && !allowed {
                offences.push(format!("{}: `{name}` {why}", relative.display()));
            }
        }
    }
    assert_eq!(
        offences,
        Vec::<String>::new(),
        "see ADR-0132 before using these"
    );
}

#[test]
fn the_walk_finds_the_capture_backends() {
    let mut files = Vec::new();
    collect(&workspace().join("crates").join("capture"), &mut files);
    let names: Vec<String> = files
        .iter()
        .filter_map(|file| file.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    for expected in ["session.rs", "Cargo.toml", "protected_content_policy.rs"] {
        assert!(
            names.iter().any(|name| name == expected),
            "{expected} not found"
        );
    }
}
