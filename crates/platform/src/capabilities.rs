//! The platform's capability facts (ADR-0167): the running system's
//! version and whether its windows can be translucent.
//!
//! | | Version | Transparency |
//! |---|---|---|
//! | Windows | `RtlGetVersion` (the real one, whatever the manifest says) | whether the desktop window manager composes windows |
//! | Linux | the kernel's release, `/proc/sys/kernel/osrelease` | always on Wayland; on X11, whether a compositor owns `_NET_WM_CM_S<screen>` |
//! | macOS | `NSProcessInfo.operatingSystemVersion` | always: the window server composes every window |
//!
//! Without a session of either kind, Linux answers unknown (ADR-0398).

use openrecord_application::ports::system_capabilities::{
    Availability, OsVersion, PlatformCapabilities,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod win32;

/// The running system's capability facts.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemPlatformCapabilities;

impl PlatformCapabilities for SystemPlatformCapabilities {
    fn os_version(&self) -> Option<OsVersion> {
        #[cfg(windows)]
        {
            win32::os_version()
        }
        #[cfg(target_os = "linux")]
        {
            let release = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok()?;
            parse_kernel_release(&release)
        }
        #[cfg(target_os = "macos")]
        {
            macos::os_version()
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            None
        }
    }

    fn window_transparency(&self) -> Availability {
        #[cfg(windows)]
        {
            win32::composition_enabled().map_or(Availability::Unknown, Availability::from_found)
        }
        #[cfg(target_os = "linux")]
        {
            linux::composited().map_or(Availability::Unknown, Availability::from_found)
        }
        #[cfg(target_os = "macos")]
        {
            Availability::Available
        }
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        {
            Availability::Unknown
        }
    }
}

/// The version in a Linux kernel release such as `6.8.0-45-generic`:
/// major, minor and patch, the patch `0` when missing.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_kernel_release(release: &str) -> Option<OsVersion> {
    let numbers = release
        .trim()
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .next()?;
    let mut parts = numbers.split('.').filter(|part| !part.is_empty());
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let build = parts.next().map_or(Some(0), |part| part.parse().ok())?;
    Some(OsVersion {
        family: openrecord_application::ports::system_capabilities::OsFamily::Linux,
        major,
        minor,
        build,
    })
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::system_capabilities::OsFamily;

    use super::*;

    #[test]
    fn kernel_releases_keep_their_three_numbers() {
        let parsed = parse_kernel_release("6.8.0-45-generic\n").unwrap();
        assert_eq!(parsed.family, OsFamily::Linux);
        assert_eq!((parsed.major, parsed.minor, parsed.build), (6, 8, 0));
        let short = parse_kernel_release("5.15").unwrap();
        assert_eq!((short.major, short.minor, short.build), (5, 15, 0));
        let rc = parse_kernel_release("6.12.1-rc3+").unwrap();
        assert_eq!((rc.major, rc.minor, rc.build), (6, 12, 1));
        assert_eq!(parse_kernel_release(""), None);
        assert_eq!(parse_kernel_release("linux"), None);
        assert_eq!(parse_kernel_release("6"), None);
    }

    #[test]
    fn the_running_system_answers_without_failing() {
        let probe: &dyn PlatformCapabilities = &SystemPlatformCapabilities;
        let version = probe.os_version();
        assert_eq!(version, probe.os_version());
        #[cfg(windows)]
        {
            let version = version.expect("RtlGetVersion answers on Windows");
            assert_eq!(version.family, OsFamily::Windows);
            // Open Record's test machines run Windows 10 or 11; the real
            // version is read even without a compatibility manifest,
            // which would make GetVersionExW say 6.2.
            assert_eq!(version.major, 10);
            assert!(version.build >= 10_240, "{version}");
            // What the session composes is not known (a service session
            // may differ); asking twice gives the same answer.
            assert_eq!(probe.window_transparency(), probe.window_transparency());
        }
        #[cfg(target_os = "linux")]
        assert_eq!(version.expect("the kernel's").family, OsFamily::Linux);
        #[cfg(target_os = "macos")]
        {
            let version = version.expect("macOS answers");
            assert_eq!(version.family, OsFamily::Macos);
            assert!(version.major >= 11, "{version}");
            assert_eq!(probe.window_transparency(), Availability::Available);
        }
    }
}
