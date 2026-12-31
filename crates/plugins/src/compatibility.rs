//! Whether a plugin runs on this host: its host API range and its entry
//! for this system (ADR-0064, step 3 of reading a package).

use openrecord_application::ports::plugin_host::PluginHostError;
use openrecord_domain::plugin::{PluginVersion, VersionRange};
use thiserror::Error;

use crate::manifest::{ManifestFile, PackagePath, Target};

/// The host API this build offers (ADR-0064, ADR-0306, ADR-0342,
/// ADR-0449, ADR-0450, ADR-0451). A plugin built for 0.1.0 to 0.1.3 runs here.
pub const HOST_API_VERSION: PluginVersion = PluginVersion::new(0, 1, 4);

/// The host API that first carried pictures, sound and streams
/// (ADR-0306). A plugin built for an earlier one is sent none.
pub const MEDIA_HOST_API: PluginVersion = PluginVersion::new(0, 1, 1);

/// The host API that first asked an audio source for its sound
/// (ADR-0342). A plugin built for an earlier one is asked for none.
pub const SOUND_HOST_API: PluginVersion = PluginVersion::new(0, 1, 2);

/// The host API that first told an audio effect which of its places a
/// block is for (ADR-0449). The mixer offers no plugin built for an
/// earlier one: it would mix up the sounds of two places.
pub const EFFECT_HOST_API: PluginVersion = PluginVersion::new(0, 1, 3);

/// The host API that first gave each source of a plugin settings of its
/// own, and told the viewers (ADR-0450).
pub const SETTINGS_HOST_API: PluginVersion = PluginVersion::new(0, 1, 3);

/// The host API that first offered numbers, colors, texts, files, sounds and
/// conditions among the settings of a source, and that tells the settings of
/// a picture again when they change (ADR-0468).
pub const CONTROLS_HOST_API: PluginVersion = PluginVersion::new(0, 1, 4);

/// The host API that first handed over the pictures of a source to filter
/// (ADR-0451). A plugin built for an earlier one is offered nowhere.
pub const FILTER_HOST_API: PluginVersion = PluginVersion::new(0, 1, 3);

/// The host API that first told a plugin what is heard of a sound
/// (ADR-0459). A plugin built for an earlier one would not know the
/// message.
pub const ANALYSIS_HOST_API: PluginVersion = PluginVersion::new(0, 1, 4);
/// The host API that first told a plugin what plays and the scenes, and let
/// it offer actions (ADR-0460, ADR-0462). A plugin built for an earlier one
/// is told nothing, and its actions are refused.
pub const TELLING_HOST_API: PluginVersion = PluginVersion::new(0, 1, 4);
/// The host API that first told a plugin what the user does with the
/// keyboard, the mouse and the gamepads (ADR-0461).
pub const INPUT_HOST_API: PluginVersion = PluginVersion::new(0, 1, 4);

/// Why a plugin does not run on this host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Error)]
pub enum CompatibilityError {
    /// The plugin needs a host API newer than this build's.
    #[error(
        "the plugin needs host API {needs} or a compatible later one; this build offers {host}"
    )]
    HostTooOld {
        /// The oldest host API the plugin runs on.
        needs: PluginVersion,
        /// This build's host API.
        host: PluginVersion,
    },
    /// The plugin was built for an older host API that this build no
    /// longer offers.
    #[error("the plugin was built for a host API before {until}; this build offers {host}")]
    HostTooNew {
        /// The first host API the plugin does not run on.
        until: PluginVersion,
        /// This build's host API.
        host: PluginVersion,
    },
    /// The plugin has no entry for this operating system and processor,
    /// or a manifest cannot name this system.
    #[error("the plugin does not run on this operating system and processor")]
    WrongSystem,
}

impl CompatibilityError {
    /// What the plugin host port reports.
    #[must_use]
    pub const fn host_error(self) -> PluginHostError {
        match self {
            Self::HostTooOld { .. } | Self::HostTooNew { .. } => PluginHostError::Incompatible,
            Self::WrongSystem => PluginHostError::WrongSystem,
        }
    }
}

/// Whether a plugin built for `range` runs on host API `host`.
pub fn check_host_api(range: VersionRange, host: PluginVersion) -> Result<(), CompatibilityError> {
    if host < range.min() {
        Err(CompatibilityError::HostTooOld {
            needs: range.min(),
            host,
        })
    } else if range.contains(host) {
        Ok(())
    } else {
        Err(CompatibilityError::HostTooNew {
            until: range.max(),
            host,
        })
    }
}

/// Whether `file`'s plugin runs on host API `host` and on `target` (from
/// [`Target::current`], `None` when a manifest cannot name this system),
/// and if so which file to start. The host API is checked first.
pub fn entry_to_run(
    file: &ManifestFile,
    host: PluginVersion,
    target: Option<Target>,
) -> Result<&PackagePath, CompatibilityError> {
    check_host_api(file.manifest().host_api, host)?;
    target
        .and_then(|target| file.entry().for_target(target))
        .ok_or(CompatibilityError::WrongSystem)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{decode, Arch, Os};

    const fn v(major: u32, minor: u32, patch: u32) -> PluginVersion {
        PluginVersion::new(major, minor, patch)
    }

    #[test]
    fn the_host_api_must_be_in_the_plugins_range() {
        let range = VersionRange::compatible_with(v(0, 1, 2));
        for (host, expected) in [
            (v(0, 1, 2), Ok(())),
            (v(0, 1, 3), Ok(())),
            (v(0, 1, u32::MAX), Ok(())),
            (
                v(0, 1, 1),
                Err(CompatibilityError::HostTooOld {
                    needs: v(0, 1, 2),
                    host: v(0, 1, 1),
                }),
            ),
            (
                v(0, 0, 9),
                Err(CompatibilityError::HostTooOld {
                    needs: v(0, 1, 2),
                    host: v(0, 0, 9),
                }),
            ),
            (
                v(0, 2, 0),
                Err(CompatibilityError::HostTooNew {
                    until: v(0, 2, 0),
                    host: v(0, 2, 0),
                }),
            ),
            (
                v(1, 0, 0),
                Err(CompatibilityError::HostTooNew {
                    until: v(0, 2, 0),
                    host: v(1, 0, 0),
                }),
            ),
        ] {
            assert_eq!(check_host_api(range, host), expected, "{host}");
        }

        let range = VersionRange::compatible_with(v(1, 4, 0));
        assert_eq!(check_host_api(range, v(1, 9, 9)), Ok(()));
        assert!(matches!(
            check_host_api(range, v(1, 3, 9)),
            Err(CompatibilityError::HostTooOld { .. })
        ));
        assert!(matches!(
            check_host_api(range, v(2, 0, 0)),
            Err(CompatibilityError::HostTooNew { .. })
        ));

        // A range that cannot be raised is empty, and says the host is
        // too new rather than accept it.
        let empty = VersionRange::compatible_with(v(0, 0, u32::MAX));
        assert!(matches!(
            check_host_api(empty, v(0, 0, u32::MAX)),
            Err(CompatibilityError::HostTooNew { .. })
        ));
    }

    #[test]
    fn errors_map_to_the_port() {
        assert_eq!(
            CompatibilityError::HostTooOld {
                needs: v(0, 2, 0),
                host: HOST_API_VERSION
            }
            .host_error(),
            PluginHostError::Incompatible
        );
        assert_eq!(
            CompatibilityError::HostTooNew {
                until: v(0, 1, 0),
                host: HOST_API_VERSION
            }
            .host_error(),
            PluginHostError::Incompatible
        );
        assert_eq!(
            CompatibilityError::WrongSystem.host_error(),
            PluginHostError::WrongSystem
        );
    }

    fn manifest(kind: &str, host_api: &str, entry: &str) -> ManifestFile {
        let text = format!(
            r#"{{"format": "openrecord.plugin", "version": 1,
              "id": "org.example.filter", "name": "Filter", "plugin_version": "1.0.0",
              "publisher": "Example", "license": "MIT", "kind": "{kind}",
              "host_api": "{host_api}", "capabilities": [], "entry": {entry},
              "files": [
                {{"path": "plugin.wasm", "size": 1, "sha256": "{zeros}"}},
                {{"path": "bin/filter.exe", "size": 1, "sha256": "{zeros}"}},
                {{"path": "bin/filter", "size": 1, "sha256": "{zeros}"}}
              ]}}"#,
            zeros = "0".repeat(64)
        );
        decode(text.as_bytes()).unwrap()
    }

    #[test]
    fn a_component_runs_everywhere_its_host_api_matches() {
        let component = manifest("component", "0.1.0", r#"{"any": "plugin.wasm"}"#);
        for os in [Os::Windows, Os::Linux, Os::MacOs] {
            for arch in [Arch::X86_64, Arch::Aarch64] {
                let path = entry_to_run(&component, HOST_API_VERSION, Some(Target { os, arch }));
                assert_eq!(path.map(PackagePath::as_str), Ok("plugin.wasm"));
            }
        }
        assert_eq!(
            entry_to_run(&component, HOST_API_VERSION, None),
            Err(CompatibilityError::WrongSystem)
        );
        let newer = manifest("component", "0.2.0", r#"{"any": "plugin.wasm"}"#);
        assert_eq!(
            entry_to_run(&newer, HOST_API_VERSION, None),
            Err(CompatibilityError::HostTooOld {
                needs: v(0, 2, 0),
                host: HOST_API_VERSION
            }),
            "the host API is checked first"
        );
    }

    #[test]
    fn a_media_plugin_runs_only_where_it_has_an_executable() {
        let media = manifest(
            "media-process",
            "0.1.0",
            r#"{"windows-x86_64": "bin/filter.exe", "linux-aarch64": "bin/filter"}"#,
        );
        let windows = Target {
            os: Os::Windows,
            arch: Arch::X86_64,
        };
        let linux_arm = Target {
            os: Os::Linux,
            arch: Arch::Aarch64,
        };
        let windows_arm = Target {
            os: Os::Windows,
            arch: Arch::Aarch64,
        };
        assert_eq!(
            entry_to_run(&media, HOST_API_VERSION, Some(windows)).map(PackagePath::as_str),
            Ok("bin/filter.exe")
        );
        assert_eq!(
            entry_to_run(&media, HOST_API_VERSION, Some(linux_arm)).map(PackagePath::as_str),
            Ok("bin/filter")
        );
        assert_eq!(
            entry_to_run(&media, HOST_API_VERSION, Some(windows_arm)),
            Err(CompatibilityError::WrongSystem)
        );
        assert_eq!(
            entry_to_run(&media, v(0, 2, 0), Some(windows)),
            Err(CompatibilityError::HostTooNew {
                until: v(0, 2, 0),
                host: v(0, 2, 0)
            })
        );
    }

    #[test]
    fn this_build_names_its_own_system() {
        let current = Target::current();
        if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
            assert_eq!(
                current,
                Some(Target {
                    os: Os::Windows,
                    arch: Arch::X86_64
                })
            );
            assert_eq!(current.unwrap().to_string(), "windows-x86_64");
        }
        if let Some(target) = current {
            // What is written is what is read.
            let media = manifest(
                "media-process",
                "0.1.0",
                &format!(r#"{{"{target}": "bin/filter"}}"#),
            );
            assert!(entry_to_run(&media, HOST_API_VERSION, current).is_ok());
        }
    }
}
