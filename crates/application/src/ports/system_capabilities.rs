//! What this machine offers the capture and GPU pipeline (`TASK.md` 3.2,
//! ADR-0167): the operating system's version, the graphics adapters and
//! the Direct3D 11 device they give, the two ways to capture a display
//! (Windows.Graphics.Capture and DXGI Desktop Duplication), whether the
//! NVIDIA encoder's driver is installed, and whether windows can be
//! translucent.
//!
//! Each fact comes from the adapter crate that already talks to that part
//! of the system: [`PlatformCapabilities`] from the platform crate,
//! [`CaptureCapabilities`] from the capture crate (it holds the Direct3D
//! 11 and DXGI calls), [`EncoderCapabilities`] from the NVENC crate. No
//! probe starts a capture, an encoder or a GPU device the pipeline keeps;
//! each may block for a few milliseconds while a driver loads, so callers
//! ask off the UI thread. What to do with the facts is decided in
//! [`crate::services::capabilities`], by pure functions.
//!
//! The adapter names are shown to the user on the Advanced page and are
//! never logged.

use std::fmt;

/// Whether a feature can be used, as a probe found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Availability {
    /// The probe found it working.
    Available,
    /// The probe found it missing.
    Unavailable,
    /// Not probed: the platform has no such feature or no probe for it
    /// yet, or the probe could not run.
    #[default]
    Unknown,
}

impl Availability {
    /// `Available` when `found`, `Unavailable` otherwise.
    #[must_use]
    pub const fn from_found(found: bool) -> Self {
        if found {
            Self::Available
        } else {
            Self::Unavailable
        }
    }

    /// Whether the probe found it working.
    #[must_use]
    pub const fn is_available(self) -> bool {
        matches!(self, Self::Available)
    }
}

/// An operating system family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OsFamily {
    /// Microsoft Windows.
    Windows,
    /// A Linux system; its version is the kernel's.
    Linux,
    /// Apple macOS.
    Macos,
}

/// The version of the running operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OsVersion {
    /// Which system.
    pub family: OsFamily,
    /// Major version: 10 for Windows 10 and 11.
    pub major: u32,
    /// Minor version.
    pub minor: u32,
    /// Build number on Windows (22000 and later are Windows 11), the
    /// patch level elsewhere.
    pub build: u32,
}

/// First Windows build that is Windows 11.
pub const WINDOWS_11_BUILD: u32 = 22_000;

impl fmt::Display for OsVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            major,
            minor,
            build,
            ..
        } = *self;
        match self.family {
            OsFamily::Windows if major == 10 && build >= WINDOWS_11_BUILD => {
                write!(f, "Windows 11 (build {build})")
            }
            OsFamily::Windows if major == 10 => write!(f, "Windows 10 (build {build})"),
            OsFamily::Windows => write!(f, "Windows {major}.{minor} (build {build})"),
            OsFamily::Linux => write!(f, "Linux, kernel {major}.{minor}.{build}"),
            OsFamily::Macos => write!(f, "macOS {major}.{minor}.{build}"),
        }
    }
}

/// PCI vendor id of NVIDIA, the only vendor NVENC runs on.
pub const NVIDIA_VENDOR: u32 = 0x10DE;

/// One graphics adapter, as DXGI (or the platform's API) lists it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GpuAdapter {
    /// The adapter's name, such as "NVIDIA GeForce RTX 3090 Ti". Shown,
    /// never logged.
    pub name: String,
    /// PCI vendor id.
    pub vendor_id: u32,
    /// Video memory not shared with the CPU, in bytes.
    pub dedicated_video_memory: u64,
    /// Whether it is a software adapter (WARP, the Basic Render Driver).
    pub software: bool,
}

impl GpuAdapter {
    /// Whether this is a hardware NVIDIA adapter, one NVENC can run on.
    #[must_use]
    pub fn is_nvidia_hardware(&self) -> bool {
        self.vendor_id == NVIDIA_VENDOR && !self.software
    }
}

/// A Direct3D feature level, such as 11_1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FeatureLevel {
    /// Major part: 11 for 11_1.
    pub major: u8,
    /// Minor part: 1 for 11_1.
    pub minor: u8,
}

impl FeatureLevel {
    /// Feature level `major`_`minor`.
    #[must_use]
    pub const fn new(major: u8, minor: u8) -> Self {
        Self { major, minor }
    }
}

impl fmt::Display for FeatureLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}_{}", self.major, self.minor)
    }
}

/// What Direct3D 11 offers on this machine: the device the pipeline would
/// create (BGRA support, feature level 11_1 or 11_0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Direct3d11Facts {
    /// The feature level of a device on the default hardware adapter, or
    /// `None` when no such device can be created.
    pub hardware: Option<FeatureLevel>,
    /// Whether a device on WARP, the software rasterizer, can be created.
    pub warp: Availability,
}

/// The ways to capture a display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ScreenCaptureFacts {
    /// Windows.Graphics.Capture (ADR-0008), which also captures windows.
    pub windows_graphics_capture: Availability,
    /// DXGI Desktop Duplication (ADR-0077), displays only: available when
    /// at least one display output of an adapter supports it.
    pub desktop_duplication: Availability,
}

/// Whether the NVIDIA encoder's driver library is installed, as its loader
/// found it. Finding it starts no encoder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum NvencPresence {
    /// The driver library loads and supports the API version Open Record
    /// needs; `api` is the newest version it supports, `(major, minor)`.
    Present {
        /// The newest NVENC API version of the driver.
        api: (u32, u32),
    },
    /// The library loads but the driver is older than Open Record needs.
    DriverTooOld {
        /// The newest NVENC API version of the driver.
        api: (u32, u32),
    },
    /// No NVIDIA driver library, or it lacks an entry point or fails.
    Absent,
    /// Not probed: no NVENC for this system, or no probe wired.
    #[default]
    Unknown,
}

/// The facts the platform crate reads.
pub trait PlatformCapabilities: Send + Sync {
    /// The running operating system's version, `None` when it cannot be
    /// read.
    fn os_version(&self) -> Option<OsVersion>;

    /// Whether the system composes windows so they can be translucent.
    /// A reported fact only: the window's backdrop follows its own
    /// settings (ADR-0032).
    fn window_transparency(&self) -> Availability;
}

/// The graphics and display capture facts the capture crate reads.
pub trait CaptureCapabilities: Send + Sync {
    /// Every graphics adapter, the default one first. Empty when none can
    /// be listed.
    fn adapters(&self) -> Vec<GpuAdapter>;

    /// What Direct3D 11 offers, `None` on a platform without it.
    fn direct3d11(&self) -> Option<Direct3d11Facts>;

    /// The ways to capture a display.
    fn screen_capture(&self) -> ScreenCaptureFacts;
}

/// The hardware encoder facts the encoder crates read.
pub trait EncoderCapabilities: Send + Sync {
    /// Whether the NVIDIA encoder's driver library is installed.
    fn nvenc(&self) -> NvencPresence;
}

/// Facts fixed when built: every probe answers unknown by default, for a
/// build that cannot probe or a test that sets what it needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FixedCapabilities {
    /// What [`PlatformCapabilities::os_version`] answers.
    pub os: Option<OsVersion>,
    /// What [`PlatformCapabilities::window_transparency`] answers.
    pub transparency: Availability,
    /// What [`CaptureCapabilities::adapters`] answers.
    pub adapters: Vec<GpuAdapter>,
    /// What [`CaptureCapabilities::direct3d11`] answers.
    pub direct3d11: Option<Direct3d11Facts>,
    /// What [`CaptureCapabilities::screen_capture`] answers.
    pub screen_capture: ScreenCaptureFacts,
    /// What [`EncoderCapabilities::nvenc`] answers.
    pub nvenc: NvencPresence,
}

impl FixedCapabilities {
    /// A build that probes nothing.
    #[must_use]
    pub fn unknown() -> Self {
        Self::default()
    }
}

impl PlatformCapabilities for FixedCapabilities {
    fn os_version(&self) -> Option<OsVersion> {
        self.os
    }

    fn window_transparency(&self) -> Availability {
        self.transparency
    }
}

impl CaptureCapabilities for FixedCapabilities {
    fn adapters(&self) -> Vec<GpuAdapter> {
        self.adapters.clone()
    }

    fn direct3d11(&self) -> Option<Direct3d11Facts> {
        self.direct3d11
    }

    fn screen_capture(&self) -> ScreenCaptureFacts {
        self.screen_capture
    }
}

impl EncoderCapabilities for FixedCapabilities {
    fn nvenc(&self) -> NvencPresence {
        self.nvenc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows(build: u32) -> OsVersion {
        OsVersion {
            family: OsFamily::Windows,
            major: 10,
            minor: 0,
            build,
        }
    }

    #[test]
    fn windows_builds_from_22000_read_as_windows_11() {
        assert_eq!(windows(19_045).to_string(), "Windows 10 (build 19045)");
        assert_eq!(windows(22_000).to_string(), "Windows 11 (build 22000)");
        let old = OsVersion {
            family: OsFamily::Windows,
            major: 6,
            minor: 3,
            build: 9600,
        };
        assert_eq!(old.to_string(), "Windows 6.3 (build 9600)");
    }

    #[test]
    fn other_systems_say_what_their_numbers_are() {
        let linux = OsVersion {
            family: OsFamily::Linux,
            major: 6,
            minor: 8,
            build: 12,
        };
        assert_eq!(linux.to_string(), "Linux, kernel 6.8.12");
        let mac = OsVersion {
            family: OsFamily::Macos,
            major: 15,
            minor: 2,
            build: 0,
        };
        assert_eq!(mac.to_string(), "macOS 15.2.0");
    }

    #[test]
    fn feature_levels_order_and_print_as_direct3d_names_them() {
        assert!(FeatureLevel::new(11, 1) > FeatureLevel::new(11, 0));
        assert_eq!(FeatureLevel::new(11, 1).to_string(), "11_1");
    }

    #[test]
    fn only_a_hardware_nvidia_adapter_can_run_nvenc() {
        let mut adapter = GpuAdapter {
            name: "Card".to_owned(),
            vendor_id: NVIDIA_VENDOR,
            dedicated_video_memory: 1 << 30,
            software: false,
        };
        assert!(adapter.is_nvidia_hardware());
        adapter.software = true;
        assert!(!adapter.is_nvidia_hardware());
        adapter.software = false;
        adapter.vendor_id = 0x1002;
        assert!(!adapter.is_nvidia_hardware());
    }

    #[test]
    fn availability_reads_a_probe_result() {
        assert_eq!(Availability::from_found(true), Availability::Available);
        assert_eq!(Availability::from_found(false), Availability::Unavailable);
        assert!(!Availability::Unknown.is_available());
    }

    #[test]
    fn fixed_capabilities_answer_unknown_until_told() {
        let fixed = FixedCapabilities::unknown();
        assert_eq!(fixed.os_version(), None);
        assert_eq!(fixed.window_transparency(), Availability::Unknown);
        assert_eq!(fixed.adapters(), Vec::<GpuAdapter>::new());
        assert_eq!(fixed.direct3d11(), None);
        assert_eq!(fixed.screen_capture(), ScreenCaptureFacts::default());
        assert_eq!(fixed.nvenc(), NvencPresence::Unknown);
    }
}
