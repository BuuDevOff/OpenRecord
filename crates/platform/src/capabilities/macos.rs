//! The version of macOS (ADR-0398).

use objc2_foundation::NSProcessInfo;
use openrecord_application::ports::system_capabilities::{OsFamily, OsVersion};

/// The running version, as Foundation tells it.
pub(super) fn os_version() -> Option<OsVersion> {
    let version = NSProcessInfo::processInfo().operatingSystemVersion();
    let part = |value: isize| u32::try_from(value).ok();
    Some(OsVersion {
        family: OsFamily::Macos,
        major: part(version.majorVersion)?,
        minor: part(version.minorVersion)?,
        build: part(version.patchVersion)?,
    })
}
