//! The NVENC library of the NVIDIA driver, loaded at run time (ADR-0018,
//! ADR-0401).
//!
//! It ships with the display driver: `nvEncodeAPI64.dll` in System32 on
//! Windows, `libnvidia-encode.so.1` on Linux. It is loaded on first use and
//! never linked at build time, so a machine without an NVIDIA driver runs
//! the rest of the application and gets a clear error here instead of a
//! process that fails to start. The library is never unloaded: its entry
//! points stay valid for the life of the process.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::fmt;
use std::sync::OnceLock;

use openrecord_application::ports::encoding::EncoderError;

use crate::error::{status, status_name};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(windows)]
use windows as system;

#[cfg(target_os = "linux")]
pub(crate) use linux::Module;

/// File name of the NVENC library of the NVIDIA driver.
pub const LIBRARY_NAME: &str = if cfg!(windows) {
    "nvEncodeAPI64.dll"
} else {
    "libnvidia-encode.so.1"
};

/// The NVENC API version this crate speaks: 13.0.
pub const API_VERSION: ApiVersion = ApiVersion {
    major: 13,
    minor: 0,
};

/// The oldest NVIDIA driver branch that supports [`API_VERSION`]
/// (Video Codec SDK 13.0 Read Me).
pub const MINIMUM_DRIVER: u32 = 570;

/// An NVENC API version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ApiVersion {
    /// Major version.
    pub major: u32,
    /// Minor version.
    pub minor: u32,
}

impl ApiVersion {
    /// The version `NvEncodeAPIGetMaxSupportedVersion` reports as
    /// `(major << 4) | minor`.
    #[must_use]
    pub fn from_packed(packed: u32) -> Self {
        Self {
            major: packed >> 4,
            minor: packed & 0xF,
        }
    }

    /// `(major << 4) | minor`.
    #[must_use]
    pub fn packed(self) -> u32 {
        (self.major << 4) | self.minor
    }
}

impl fmt::Display for ApiVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// `NvEncodeAPIGetMaxSupportedVersion(uint32_t*)`.
type GetMaxSupportedVersionFn = unsafe extern "system" fn(version: *mut u32) -> i32;

use crate::sys::CreateInstanceFn;

/// Why NVENC cannot be used on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// The library is not where the system keeps its own: no NVIDIA driver.
    NotFound {
        /// The library looked for.
        name: String,
        /// The system's message.
        reason: String,
    },
    /// The library lacks an entry point.
    MissingEntryPoint(&'static str),
    /// `NvEncodeAPIGetMaxSupportedVersion` failed.
    VersionQuery(i32),
    /// The driver is older than [`API_VERSION`] needs.
    DriverTooOld {
        /// The newest API version the driver supports.
        supported: ApiVersion,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound { name, reason } => write!(
                f,
                "NVENC is not available: {name} was not found {} (an NVIDIA driver \
                 {MINIMUM_DRIVER} or newer is required): {reason}",
                system::WHERE
            ),
            Self::MissingEntryPoint(entry) => {
                write!(f, "NVENC is not available: {LIBRARY_NAME} has no {entry}")
            }
            Self::VersionQuery(code) => write!(
                f,
                "NVENC is not available: NvEncodeAPIGetMaxSupportedVersion failed with {} ({code})",
                status_name(*code)
            ),
            Self::DriverTooOld { supported } => write!(
                f,
                "NVENC is not available: the NVIDIA driver supports NVENC API {supported}, \
                 Open Record needs {API_VERSION} (driver {MINIMUM_DRIVER} or newer)"
            ),
        }
    }
}

impl std::error::Error for LoadError {}

impl From<LoadError> for EncoderError {
    fn from(error: LoadError) -> Self {
        EncoderError::InitializationFailed(error.to_string())
    }
}

/// The loaded library's entry points.
#[derive(Debug, Clone, Copy)]
pub struct Library {
    create_instance: CreateInstanceFn,
    max_supported: ApiVersion,
}

impl Library {
    /// The newest API version the installed driver supports.
    #[must_use]
    pub fn max_supported_version(&self) -> ApiVersion {
        self.max_supported
    }

    /// `NvEncodeAPICreateInstance`.
    pub(crate) fn create_instance_fn(&self) -> CreateInstanceFn {
        self.create_instance
    }
}

/// The NVENC library of this machine. A successful load is kept for the
/// process; a failed one is retried on the next call, so a driver installed
/// or updated meanwhile is found.
pub fn library() -> Result<&'static Library, LoadError> {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    if let Some(library) = LIBRARY.get() {
        return Ok(library);
    }
    let loaded = load(LIBRARY_NAME)?;
    Ok(LIBRARY.get_or_init(|| loaded))
}

/// Load `name`, a bare file name, from where the system keeps its own
/// libraries and check its API version. [`library`] loads [`LIBRARY_NAME`];
/// other names are for tests. A path is refused: the system would load it
/// from anywhere.
pub(crate) fn load(name: &str) -> Result<Library, LoadError> {
    let not_found = |reason: String| LoadError::NotFound {
        name: name.to_owned(),
        reason,
    };
    if name.is_empty() || name.contains(['\\', '/', ':']) || name == "." || name == ".." {
        return Err(not_found(format!(
            "only a bare file name is looked up {}",
            system::WHERE
        )));
    }
    let module = system::Module::load(name).map_err(not_found)?;
    // SAFETY: both exports have exactly these signatures in the NVENC API
    // (`NVENCSTATUS NVENCAPI f(uint32_t*)` and `NVENCSTATUS NVENCAPI
    // f(NV_ENCODE_API_FUNCTION_LIST*)`, where NVENCAPI is stdcall on
    // Windows and nothing elsewhere: the "system" ABI).
    let (max_version, create_instance) = unsafe {
        (
            module.entry::<GetMaxSupportedVersionFn>(c"NvEncodeAPIGetMaxSupportedVersion"),
            module.entry::<CreateInstanceFn>(c"NvEncodeAPICreateInstance"),
        )
    };
    let max_version = max_version.ok_or(LoadError::MissingEntryPoint(
        "NvEncodeAPIGetMaxSupportedVersion",
    ))?;
    let create_instance =
        create_instance.ok_or(LoadError::MissingEntryPoint("NvEncodeAPICreateInstance"))?;
    let mut packed = 0_u32;
    // SAFETY: `packed` is a valid out-parameter for the version.
    let code = unsafe { max_version(&raw mut packed) };
    if code != status::SUCCESS {
        return Err(LoadError::VersionQuery(code));
    }
    let max_supported = ApiVersion::from_packed(packed);
    check_version(max_supported)?;
    tracing::info!(%max_supported, "NVENC library loaded");
    Ok(Library {
        create_instance,
        max_supported,
    })
}

/// [`LoadError::DriverTooOld`] unless the driver supports
/// [`API_VERSION`].
fn check_version(supported: ApiVersion) -> Result<(), LoadError> {
    if supported < API_VERSION {
        return Err(LoadError::DriverTooOld { supported });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_packed_as_major_shifted_by_four_plus_minor() {
        assert_eq!(API_VERSION.packed(), 0xD0, "(13 << 4) | 0");
        assert_eq!(
            ApiVersion::from_packed(0xD1),
            ApiVersion {
                major: 13,
                minor: 1
            }
        );
        assert_eq!(ApiVersion::from_packed(0xC2).to_string(), "12.2");
        assert!(ApiVersion::from_packed(0xC2) < API_VERSION);
        assert!(ApiVersion::from_packed(0xE0) > API_VERSION);
    }

    #[test]
    fn an_old_driver_is_refused_with_both_versions() {
        let error = check_version(ApiVersion::from_packed(0xC2)).unwrap_err();
        let message = EncoderError::from(error).to_string();
        assert!(message.contains("API 12.2"), "{message}");
        assert!(message.contains("needs 13.0"), "{message}");
        assert!(check_version(API_VERSION).is_ok());
        assert!(check_version(ApiVersion::from_packed(0xD1)).is_ok());
    }

    /// Passes on machines without NVENC too: it only reports what it
    /// finds, and fails if a present library is broken.
    #[test]
    fn the_installed_library_is_loaded_or_reported_absent() {
        match library() {
            Ok(library) => println!(
                "{LIBRARY_NAME}: NVENC API up to {}",
                library.max_supported_version()
            ),
            Err(error @ (LoadError::NotFound { .. } | LoadError::DriverTooOld { .. })) => {
                println!("SKIPPED: {error}");
            }
            Err(error) => panic!("{error}"),
        }
    }

    #[test]
    fn only_bare_file_names_are_loaded() {
        for name in [
            "",
            "..",
            r"C:\Windows\System32\nvEncodeAPI64.dll",
            r"..\nvEncodeAPI64.dll",
            "sub/nvEncodeAPI64.dll",
            r"\\server\share\nvEncodeAPI64.dll",
        ] {
            let error = load(name).unwrap_err();
            assert!(
                matches!(&error, LoadError::NotFound { reason, .. } if reason.contains("bare")),
                "{name}: {error:?}"
            );
        }
    }

    #[test]
    fn a_missing_library_gives_a_clear_initialization_error() {
        let error = load("openrecord-no-such-nvenc-library.dll").unwrap_err();
        assert!(matches!(error, LoadError::NotFound { .. }), "{error:?}");
        let message = EncoderError::from(error).to_string();
        println!("{message}");
        assert!(
            message.starts_with(
                "encoder init failed: NVENC is not available: \
                 openrecord-no-such-nvenc-library.dll was not found "
            ) && message.contains("(an NVIDIA driver 570 or newer is required)"),
            "{message}"
        );
    }
}
