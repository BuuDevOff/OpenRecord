//! The owner's install scripts (`tools/virtual-camera`) write the registry
//! values the app and the camera source read. PowerShell cannot import
//! the Rust constants, so this test keeps the copies in step. It reads
//! text only and runs on every platform.

use std::path::PathBuf;

use openrecord_virtual_camera::shared::ids;

fn script(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tools/virtual-camera")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The value of the first `$Name = '...'` or `$Name = 123` line.
fn assignment<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let prefix = format!("${name} = ");
    text.lines().find_map(|line| {
        let value = line.trim().strip_prefix(&prefix)?;
        Some(value.trim_matches(|c| c == '\'' || c == '"'))
    })
}

const SCRIPTS: [&str; 3] = ["install.ps1", "uninstall.ps1", "status.ps1"];

#[test]
fn every_script_uses_the_source_clsid_and_the_settings_key() {
    for name in SCRIPTS {
        let text = script(name);
        assert_eq!(
            assignment(&text, "Clsid"),
            Some(ids::SOURCE_CLSID),
            "{name}"
        );
        assert_eq!(
            assignment(&text, "ClassKey"),
            Some("SOFTWARE\\Classes\\CLSID\\$Clsid"),
            "{name}"
        );
        assert_eq!(
            assignment(&text, "SettingsKey"),
            Some(ids::SETTINGS_KEY),
            "{name}"
        );
    }
}

#[test]
fn the_class_key_and_the_inproc_server_key_agree() {
    let class_key = format!("SOFTWARE\\Classes\\CLSID\\{}", ids::SOURCE_CLSID);
    assert_eq!(
        ids::INPROC_SERVER_KEY,
        format!("{class_key}\\InprocServer32")
    );
}

#[test]
fn install_and_status_write_and_expect_the_protocol_values() {
    let version = ids::PROTOCOL_VERSION.to_string();
    for name in ["install.ps1", "status.ps1"] {
        let text = script(name);
        assert_eq!(
            assignment(&text, "ProtocolVersion"),
            Some(version.as_str()),
            "{name}"
        );
        for value in [ids::ALLOWED_USERS_VALUE, ids::PROTOCOL_VERSION_VALUE] {
            assert!(text.contains(&format!("'{value}'")), "{name}: {value}");
        }
    }
    let install = script("install.ps1");
    assert!(install.contains("'InprocServer32'"));
    assert!(install.contains("'ThreadingModel', 'Both'"));
    assert!(install.contains("MultiString"));
    assert!(install.contains("#Requires -RunAsAdministrator"));
    assert_eq!(
        assignment(&script("status.ps1"), "RingName"),
        Some(ids::RING_NAME)
    );
}

#[test]
fn install_and_uninstall_name_the_same_dll() {
    let install = script("install.ps1");
    let uninstall = script("uninstall.ps1");
    let name = assignment(&install, "DllName").expect("install names the DLL");
    assert_eq!(name, "openrecord_virtual_camera_source.dll");
    assert_eq!(assignment(&uninstall, "DllName"), Some(name));
    assert!(uninstall.contains("#Requires -RunAsAdministrator"));
}
