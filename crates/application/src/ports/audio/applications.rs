//! The audio of one application as a source of the engine (ADR-0323).
//!
//! An input of the routing names an application by its executable
//! (`InputKind::Application`), which outlives the process. The plan gives
//! it a pseudo-endpoint, [`application_endpoint`], read in capture mode;
//! behind the device port that endpoint resolves to the running process
//! through [`AudioDeviceBackend::running_applications`] and opens with
//! [`AudioDeviceBackend::open_application`]. While the application plays
//! nothing it is a device that is not there: the engine tries again.
//!
//! The pseudo-endpoint carries a hash of the executable's name, never the
//! name: endpoint identifiers reach logs and metrics. The name travels in
//! the reference's `name_hint`, which neither does.
//!
//! [`AudioDeviceBackend::running_applications`]: super::AudioDeviceBackend::running_applications
//! [`AudioDeviceBackend::open_application`]: super::AudioDeviceBackend::open_application

use std::fmt;

use super::{AudioEndpointId, AudioFlow, DeviceRef};
use crate::ports::capture::CaptureSourceId;

/// Prefix of every application pseudo-endpoint. No device backend uses it.
pub const APPLICATION_ENDPOINT_PREFIX: &str = "openrecord-application:";

/// An application whose audio can be captured now.
#[derive(Clone, PartialEq, Eq)]
pub struct RunningApplication {
    /// The executable's file name, such as `game.exe`, never its folder.
    pub executable: String,
    /// The name to show. Never logged.
    pub name: String,
    /// What [`AudioDeviceBackend::open_application`] opens.
    ///
    /// [`AudioDeviceBackend::open_application`]: super::AudioDeviceBackend::open_application
    pub source: CaptureSourceId,
}

impl fmt::Debug for RunningApplication {
    // What the user runs is theirs: left out, so a log cannot leak it.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunningApplication").finish_non_exhaustive()
    }
}

/// `executable` as two names of the same program compare equal: without
/// `.exe`, in lower case, trimmed.
fn same_name(executable: &str) -> String {
    let name = executable.trim().to_lowercase();
    name.strip_suffix(".exe")
        .filter(|stem| !stem.is_empty())
        .map_or_else(|| name.clone(), str::to_owned)
}

/// The application of `running` whose executable is `executable`
/// (compared without case, `.exe` optional), the first when several are.
#[must_use]
pub fn find_running<'a>(
    running: &'a [RunningApplication],
    executable: &str,
) -> Option<&'a RunningApplication> {
    let wanted = same_name(executable);
    running
        .iter()
        .find(|application| same_name(&application.executable) == wanted)
}

/// The pseudo-endpoint of the application `executable`: the prefix and a
/// 64-bit FNV-1a hash of its name.
#[must_use]
pub fn application_endpoint(executable: &str) -> AudioEndpointId {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in same_name(executable).bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    AudioEndpointId::new(format!("{APPLICATION_ENDPOINT_PREFIX}{hash:016x}"))
}

/// The reference a plan names the application `executable` by.
#[must_use]
pub fn application_device(executable: &str) -> DeviceRef {
    DeviceRef {
        flow: AudioFlow::Capture,
        id: application_endpoint(executable),
        name_hint: Some(executable.to_owned()),
    }
}

/// Whether `id` names an application rather than a device.
#[must_use]
pub fn is_application_endpoint(id: &AudioEndpointId) -> bool {
    id.as_str().starts_with(APPLICATION_ENDPOINT_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn running(executable: &str, source: &str) -> RunningApplication {
        RunningApplication {
            executable: executable.to_owned(),
            name: "A Game".to_owned(),
            source: CaptureSourceId::new(source),
        }
    }

    #[test]
    fn an_application_is_found_by_its_executable_whatever_the_case_or_suffix() {
        let list = [
            running("Music.exe", "a"),
            running("Game.exe", "b"),
            running("game", "c"),
        ];
        for name in ["game.exe", "GAME", " Game.EXE "] {
            let found = find_running(&list, name).expect("it runs");
            assert_eq!(found.source, CaptureSourceId::new("b"), "{name}");
        }
        assert_eq!(find_running(&list, "gam"), None);
        assert_eq!(find_running(&list, ".exe"), None);
    }

    #[test]
    fn the_endpoint_names_the_program_and_never_says_it() {
        let id = application_endpoint("Game.exe");
        assert_eq!(id, application_endpoint("game"));
        assert_ne!(id, application_endpoint("music.exe"));
        assert!(is_application_endpoint(&id));
        assert!(!is_application_endpoint(&AudioEndpointId::new("{0.0.1}")));
        assert!(!id.as_str().to_lowercase().contains("game"));
        let device = application_device("Game.exe");
        assert_eq!(device.id, id);
        assert_eq!(device.name_hint.as_deref(), Some("Game.exe"));
        let shown = format!("{:?}", running("Game.exe", "wasapi-process:1:Game.exe"));
        assert!(!shown.contains("Game"), "{shown}");
    }
}
