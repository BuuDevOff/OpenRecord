//! Whether NVENC's driver library is installed, for the capability report
//! (ADR-0167).
//!
//! [`NvencDriverProbe`] asks the library loader ([`crate::library`]): it
//! loads the NVENC library of the driver and reads the newest API version it
//! supports. On Linux the sessions also need the driver's CUDA library, so
//! NVENC is absent without it (ADR-0401). It opens no encode session and
//! starts no encoder; whether a codec is usable on a given adapter stays the
//! encoder probe's question (ADR-0018).

use openrecord_application::ports::system_capabilities::{EncoderCapabilities, NvencPresence};

use crate::library::{library, ApiVersion, Library, LoadError};

/// The NVENC driver probe.
#[derive(Debug, Clone, Copy, Default)]
pub struct NvencDriverProbe;

impl EncoderCapabilities for NvencDriverProbe {
    fn nvenc(&self) -> NvencPresence {
        #[cfg(target_os = "linux")]
        if let Err(error) = crate::cuda::library() {
            tracing::info!(%error, "NVENC cannot be used");
            return NvencPresence::Absent;
        }
        presence(&library().map(Library::max_supported_version))
    }
}

/// What the loader's answer says about the driver.
fn presence(loaded: &Result<ApiVersion, LoadError>) -> NvencPresence {
    match loaded {
        Ok(version) => NvencPresence::Present {
            api: (version.major, version.minor),
        },
        Err(LoadError::DriverTooOld { supported }) => NvencPresence::DriverTooOld {
            api: (supported.major, supported.minor),
        },
        Err(
            LoadError::NotFound { .. }
            | LoadError::MissingEntryPoint(_)
            | LoadError::VersionQuery(_),
        ) => NvencPresence::Absent,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loaded_driver_reports_its_api_version() {
        let found = presence(&Ok(ApiVersion {
            major: 13,
            minor: 0,
        }));
        assert_eq!(found, NvencPresence::Present { api: (13, 0) });
    }

    #[test]
    fn an_old_driver_is_told_apart_from_a_missing_one() {
        let old = presence(&Err(LoadError::DriverTooOld {
            supported: ApiVersion {
                major: 12,
                minor: 2,
            },
        }));
        assert_eq!(old, NvencPresence::DriverTooOld { api: (12, 2) });
        for missing in [
            LoadError::NotFound {
                name: "nvEncodeAPI64.dll".to_owned(),
                reason: "not found".to_owned(),
            },
            LoadError::MissingEntryPoint("NvEncodeAPICreateInstance"),
            LoadError::VersionQuery(-1),
        ] {
            assert_eq!(presence(&Err(missing)), NvencPresence::Absent);
        }
    }
}
