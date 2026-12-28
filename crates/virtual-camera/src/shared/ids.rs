//! Identifiers shared by the app, its install step (ADR-0033) and the
//! media source.
//!
//! The CLSID and the ring name carry the protocol major version: an
//! incompatible protocol gets a new CLSID, so an old installation reports
//! "not installed" instead of streaming garbage.

/// Major version of the shared-memory protocol.
pub const PROTOCOL_VERSION: u32 = 1;

/// CLSID of the camera media source, as the registry spells it.
pub const SOURCE_CLSID: &str = "{36B988F6-2197-4FB4-A70F-292EBA0CE1CE}";

/// The same CLSID as a number, for `GUID::from_u128`.
pub const SOURCE_CLSID_U128: u128 = 0x36B9_88F6_2197_4FB4_A70F_292E_BA0C_E1CE;

/// File name of the camera media source DLL, next to the app and once
/// installed.
pub const COMPONENT_FILE_NAME: &str = "openrecord_virtual_camera_source.dll";

/// Description registered as the CLSID key's default value.
pub const SOURCE_DESCRIPTION: &str = "Open Record virtual camera source";

/// Card label the Linux instructions give v4l2loopback.
pub const LINUX_CARD_LABEL: &str = "Open Record";

/// Name of the frame ring. The media source creates it inside Session 0;
/// the app only opens it.
pub const RING_NAME: &str = "Global\\OpenRecord.VirtualCamera.v1";

/// Named mutex held by the one process allowed to write the ring.
pub const WRITER_MUTEX_NAME: &str = "Global\\OpenRecord.VirtualCamera.v1.Writer";

/// Prefix of the ring names tests may use instead of [`RING_NAME`]. Such
/// rings live in the creating process's session namespace and use default
/// security. The media source refuses them when it runs under a service
/// account (inside Frame Server, in Session 0, where services create
/// their objects in the global namespace by default).
pub const TEST_RING_PREFIX: &str = "Local\\OpenRecord.VirtualCamera.test.";

/// Private attribute of the media source's activation object that
/// redirects it to a test ring. Only names accepted by
/// [`is_valid_test_ring_name`] are honoured.
pub const TEST_RING_ATTRIBUTE_U128: u128 = 0x9C49_FFBD_DBF4_49DF_96A6_CD99_935D_6FD8;

/// Registry key (under HKLM) of the source's CLSID.
pub const CLASS_KEY: &str = "SOFTWARE\\Classes\\CLSID\\{36B988F6-2197-4FB4-A70F-292EBA0CE1CE}";

/// Registry key (under HKLM) holding the COM registration of the source.
pub const INPROC_SERVER_KEY: &str =
    "SOFTWARE\\Classes\\CLSID\\{36B988F6-2197-4FB4-A70F-292EBA0CE1CE}\\InprocServer32";

/// Registry key (under HKLM) of Open Record, removed with the settings
/// when nothing else is left in it.
pub const VENDOR_KEY: &str = "SOFTWARE\\OpenRecord";

/// Registry key (under HKLM) holding the installation settings.
pub const SETTINGS_KEY: &str = "SOFTWARE\\OpenRecord\\VirtualCamera";

/// `REG_MULTI_SZ` value listing the SIDs allowed to write the ring.
pub const ALLOWED_USERS_VALUE: &str = "AllowedUsers";

/// `REG_MULTI_SZ` value (under HKCU, same key) listing the names of this
/// account's cameras that stay in the system's list while Open Record is
/// closed (ADR-0415).
pub const KEPT_CAMERAS_VALUE: &str = "KeptCameras";

/// `REG_DWORD` value holding the installed [`PROTOCOL_VERSION`].
pub const PROTOCOL_VERSION_VALUE: &str = "ProtocolVersion";

/// Longest test ring suffix accepted.
const MAX_TEST_SUFFIX: usize = 64;

/// Whether `name` is an acceptable test ring name: [`TEST_RING_PREFIX`]
/// followed by 1 to 64 ASCII letters, digits, `.`, `_` or `-`.
#[must_use]
pub fn is_valid_test_ring_name(name: &str) -> bool {
    let Some(suffix) = name.strip_prefix(TEST_RING_PREFIX) else {
        return false;
    };
    !suffix.is_empty()
        && suffix.len() <= MAX_TEST_SUFFIX
        && suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Format a 128-bit GUID value as `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`.
#[must_use]
pub fn guid_string(value: u128) -> String {
    let hex = format!("{value:032X}");
    let part = |from: usize, to: usize| hex.get(from..to).unwrap_or_default().to_owned();
    format!(
        "{{{}-{}-{}-{}-{}}}",
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clsid_string_and_number_agree() {
        assert_eq!(guid_string(SOURCE_CLSID_U128), SOURCE_CLSID);
        assert_eq!(
            CLASS_KEY,
            format!("SOFTWARE\\Classes\\CLSID\\{SOURCE_CLSID}")
        );
        assert_eq!(INPROC_SERVER_KEY, format!("{CLASS_KEY}\\InprocServer32"));
        assert!(SETTINGS_KEY.starts_with(&format!("{VENDOR_KEY}\\")));
    }

    #[test]
    fn names_carry_the_protocol_version() {
        let tag = format!(".v{PROTOCOL_VERSION}");
        assert!(RING_NAME.ends_with(&tag));
        assert!(WRITER_MUTEX_NAME.starts_with(RING_NAME));
    }

    #[test]
    fn only_local_test_rings_are_accepted() {
        assert!(is_valid_test_ring_name(
            "Local\\OpenRecord.VirtualCamera.test.1234-a_b.c"
        ));
        for name in [
            RING_NAME,
            "Local\\OpenRecord.VirtualCamera.test.",
            "Global\\OpenRecord.VirtualCamera.test.x",
            "Local\\OpenRecord.VirtualCamera.test.a\\..\\b",
            "Local\\OpenRecord.VirtualCamera.test.a b",
            "Local\\OpenRecord.VirtualCamera.test.é",
        ] {
            assert!(!is_valid_test_ring_name(name), "{name}");
        }
        let long = format!("{TEST_RING_PREFIX}{}", "a".repeat(65));
        assert!(!is_valid_test_ring_name(&long));
    }
}
