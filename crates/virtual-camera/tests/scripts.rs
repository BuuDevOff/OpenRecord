//! Copies of the Rust constants outside Rust: the read-only status script
//! (`tools/virtual-camera/status.ps1`) and the `camera-source` xtask that
//! puts the camera component next to the app (ADR-0033). Neither can
//! import the constants, so this test keeps the copies in step. It reads
//! text only and runs on every platform.

use std::path::PathBuf;

use openrecord_virtual_camera::shared::ids;

fn repository_file(path: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn status_script() -> String {
    repository_file("tools/virtual-camera/status.ps1")
}

/// The value of the first `$Name = '...'` or `$Name = 123` line.
fn assignment<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let prefix = format!("${name} = ");
    text.lines().find_map(|line| {
        let value = line.trim().strip_prefix(&prefix)?;
        Some(value.trim_matches(|c| c == '\'' || c == '"'))
    })
}

#[test]
fn the_status_script_reads_the_keys_the_app_writes() {
    let text = status_script();
    assert_eq!(assignment(&text, "Clsid"), Some(ids::SOURCE_CLSID));
    assert_eq!(
        assignment(&text, "ClassKey"),
        Some("SOFTWARE\\Classes\\CLSID\\$Clsid")
    );
    assert_eq!(assignment(&text, "SettingsKey"), Some(ids::SETTINGS_KEY));
    assert_eq!(
        assignment(&text, "ProtocolVersion"),
        Some(ids::PROTOCOL_VERSION.to_string().as_str())
    );
    assert_eq!(assignment(&text, "RingName"), Some(ids::RING_NAME));
    assert_eq!(assignment(&text, "DllName"), Some(ids::COMPONENT_FILE_NAME));
    for value in [ids::ALLOWED_USERS_VALUE, ids::PROTOCOL_VERSION_VALUE] {
        assert!(text.contains(&format!("'{value}'")), "{value}");
    }
}

#[test]
fn the_status_script_only_reads_and_points_at_the_app() {
    let text = status_script();
    assert!(!text.contains("#Requires -RunAsAdministrator"));
    for write in [
        "SetValue(",
        "CreateSubKey(",
        "DeleteSubKey",
        "Remove-Item",
        "Copy-Item",
    ] {
        assert!(!text.contains(write), "{write}");
    }
    assert!(!text.contains("install.ps1"));
    assert!(text.contains("click Virtual camera in Open Record"));
}

#[test]
fn the_install_scripts_are_gone() {
    let tools = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/virtual-camera");
    for name in ["install.ps1", "uninstall.ps1"] {
        assert!(!tools.join(name).exists(), "{name}");
    }
}

#[test]
fn the_xtask_builds_the_dll_the_app_looks_for() {
    let text = repository_file("xtask/src/camera_source.rs");
    let line = format!("pub const DLL: &str = \"{}\";", ids::COMPONENT_FILE_NAME);
    assert!(text.contains(&line), "{line}");
    assert!(text.contains("\"openrecord-virtual-camera-source\""));
    assert!(text.contains("+crt-static"));
}
