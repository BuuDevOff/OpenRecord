//! Per-application audio, free of platform code so it is unit-tested
//! everywhere (ADR-0137).
//!
//! On Windows an application that plays sound owns one audio session per
//! render endpoint. The backend lists those sessions as [`SessionRow`]s;
//! [`group_sessions`] turns them into one [`ApplicationAudio`] per
//! process, which [`application_source`] describes as a capture source.
//! Capturing it is a process loopback: an audio client activated on the
//! virtual device `VAD\Process_Loopback` with the parameters
//! [`ProcessLoopbackTarget::activation_params`] lays out, which mixes the
//! render streams of the process and its children on every endpoint.
//!
//! A process id does not survive a restart of the application, so a
//! saved source names the executable and [`find_application`] finds the
//! running process again.
//!
//! References:
//! <https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nn-audiopolicy-iaudiosessionmanager2>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nf-audiopolicy-iaudiosessioncontrol2-getprocessid>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclientactivationparams/ns-audioclientactivationparams-audioclient_activation_params>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclientactivationparams/ns-audioclientactivationparams-audioclient_process_loopback_params>.

use std::cmp::Ordering;

use openrecord_application::ports::audio::AudioEndpointId;
use openrecord_application::ports::capture::{
    AudioCaptureSourceDescriptor, AudioSourceKind, CaptureSourceId,
};

/// The first Windows build Microsoft documents for process loopback
/// (`AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS`: "Windows 10 Build 20348").
pub const PROCESS_LOOPBACK_MIN_BUILD: u32 = 20_348;

/// Frames per second asked of a process loopback stream. Such a stream
/// has no mix format of its own: the client chooses the format.
pub const PROCESS_LOOPBACK_SAMPLE_RATE: u32 = 48_000;

/// Channels asked of a process loopback stream.
pub const PROCESS_LOOPBACK_CHANNELS: u8 = 2;

/// Prefix of the capture source id of an application.
const SOURCE_ID_PREFIX: &str = "wasapi-process";

/// State of an audio session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    /// The session has no stream playing.
    Inactive,
    /// At least one stream of the session is playing.
    Active,
    /// Every stream is closed and the session is about to go away.
    Expired,
}

/// One audio session on one render endpoint, as the device system
/// reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    /// The render endpoint the session plays on.
    pub endpoint: AudioEndpointId,
    /// The process that owns the session (0 for the system sounds).
    pub process_id: u32,
    /// Whether the session spans several processes; `process_id` is then
    /// the one that created it.
    pub spans_processes: bool,
    /// Whether this is the system sounds session.
    pub is_system_sounds: bool,
    /// State.
    pub state: SessionState,
    /// The name the application gave the session; often empty, or an
    /// indirect resource string starting with `@`.
    pub display_name: String,
}

/// An application that has audio sessions: one process, all endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationAudio {
    /// The process.
    pub process_id: u32,
    /// The executable's file name (`app.exe`), never its folder; `None`
    /// when the process could not be queried.
    pub executable: Option<String>,
    /// The name to show.
    pub display_name: String,
    /// Whether a session of the process is playing now.
    pub active: bool,
    /// Whether a session of the process spans other processes too.
    pub spans_processes: bool,
    /// The render endpoints the process has sessions on, sorted.
    pub endpoints: Vec<AudioEndpointId>,
}

/// The file name of an executable path, with either separator. The
/// folder is dropped so no user path is kept. `None` for an empty name.
#[must_use]
pub fn executable_file_name(path: &str) -> Option<String> {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path).trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// `name` without a trailing `.exe` (any case).
fn without_exe(name: &str) -> &str {
    let len = name.len();
    if len > 4 && name.is_char_boundary(len - 4) && name[len - 4..].eq_ignore_ascii_case(".exe") {
        &name[..len - 4]
    } else {
        name
    }
}

/// Whether a session name can be shown as is: not empty and not an
/// indirect resource string (`@%SystemRoot%\...,-1234`).
fn showable(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && !name.starts_with('@')
}

/// One [`ApplicationAudio`] per process among `rows`. The system sounds
/// session, process 0, expired sessions and `own_process` (this
/// application, whose capture would feed back) are left out.
/// `executable_of` names a process's executable; it is called once per
/// process.
///
/// The display name is the first showable session name, else the
/// executable without `.exe`, else `Process <id>`. Playing applications
/// come first, then by name (case-insensitive), then by id.
pub fn group_sessions(
    rows: &[SessionRow],
    own_process: u32,
    mut executable_of: impl FnMut(u32) -> Option<String>,
) -> Vec<ApplicationAudio> {
    let mut applications: Vec<ApplicationAudio> = Vec::new();
    let mut session_names: Vec<Option<String>> = Vec::new();
    for row in rows {
        if row.is_system_sounds
            || row.process_id == 0
            || row.process_id == own_process
            || row.state == SessionState::Expired
        {
            continue;
        }
        let index = if let Some(index) = applications
            .iter()
            .position(|a| a.process_id == row.process_id)
        {
            index
        } else {
            applications.push(ApplicationAudio {
                process_id: row.process_id,
                executable: None,
                display_name: String::new(),
                active: false,
                spans_processes: false,
                endpoints: Vec::new(),
            });
            session_names.push(None);
            applications.len() - 1
        };
        let application = &mut applications[index];
        application.active |= row.state == SessionState::Active;
        application.spans_processes |= row.spans_processes;
        if !application.endpoints.contains(&row.endpoint) {
            application.endpoints.push(row.endpoint.clone());
        }
        if session_names[index].is_none() && showable(&row.display_name) {
            session_names[index] = Some(row.display_name.trim().to_owned());
        }
    }
    for (application, session_name) in applications.iter_mut().zip(session_names) {
        application.endpoints.sort();
        application.executable = executable_of(application.process_id)
            .as_deref()
            .and_then(executable_file_name);
        application.display_name = session_name
            .or_else(|| {
                application
                    .executable
                    .as_deref()
                    .map(|e| without_exe(e).to_owned())
            })
            .unwrap_or_else(|| format!("Process {}", application.process_id));
    }
    applications.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| compare_names(&a.display_name, &b.display_name))
            .then_with(|| a.process_id.cmp(&b.process_id))
    });
    applications
}

fn compare_names(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase())
}

/// The running application whose executable is `executable` (compared
/// case-insensitively, `.exe` optional), a playing one first, then the
/// lowest process id. Used to find a saved source again after the
/// application restarted.
#[must_use]
pub fn find_application<'a>(
    applications: &'a [ApplicationAudio],
    executable: &str,
) -> Option<&'a ApplicationAudio> {
    let wanted = without_exe(executable.trim());
    applications
        .iter()
        .filter(|a| {
            a.executable
                .as_deref()
                .is_some_and(|e| without_exe(e).eq_ignore_ascii_case(wanted))
        })
        .min_by(|a, b| {
            b.active
                .cmp(&a.active)
                .then_with(|| a.process_id.cmp(&b.process_id))
        })
}

/// Which render streams a process loopback mixes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LoopbackMode {
    /// The process and its child processes only.
    IncludeProcessTree,
    /// Everything except the process and its child processes.
    ExcludeProcessTree,
}

impl LoopbackMode {
    /// `PROCESS_LOOPBACK_MODE` value.
    #[must_use]
    pub const fn raw(self) -> i32 {
        match self {
            Self::IncludeProcessTree => 0,
            Self::ExcludeProcessTree => 1,
        }
    }

    fn token(self) -> &'static str {
        match self {
            Self::IncludeProcessTree => "include",
            Self::ExcludeProcessTree => "exclude",
        }
    }
}

/// What a process loopback captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProcessLoopbackTarget {
    /// The process.
    pub process_id: u32,
    /// Its tree included or excluded.
    pub mode: LoopbackMode,
}

/// `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`.
pub const ACTIVATION_TYPE_PROCESS_LOOPBACK: i32 = 1;

impl ProcessLoopbackTarget {
    /// The bytes of the `AUDIOCLIENT_ACTIVATION_PARAMS` passed, as a
    /// `VT_BLOB`, to `ActivateAudioInterfaceAsync`: the activation type,
    /// the target process id and the loopback mode, each 4 bytes,
    /// little-endian.
    #[must_use]
    pub fn activation_params(&self) -> [u8; 12] {
        let mut bytes = [0; 12];
        bytes[0..4].copy_from_slice(&ACTIVATION_TYPE_PROCESS_LOOPBACK.to_le_bytes());
        bytes[4..8].copy_from_slice(&self.process_id.to_le_bytes());
        bytes[8..12].copy_from_slice(&self.mode.raw().to_le_bytes());
        bytes
    }

    /// The capture source id: `wasapi-process:<mode>:<pid>`.
    #[must_use]
    pub fn source_id(&self) -> CaptureSourceId {
        CaptureSourceId::new(format!(
            "{SOURCE_ID_PREFIX}:{}:{}",
            self.mode.token(),
            self.process_id
        ))
    }

    /// The target a [`source_id`](Self::source_id) names, `None` for any
    /// other id.
    #[must_use]
    pub fn from_source_id(id: &CaptureSourceId) -> Option<Self> {
        let mut parts = id.as_str().split(':');
        if parts.next()? != SOURCE_ID_PREFIX {
            return None;
        }
        let mode = match parts.next()? {
            "include" => LoopbackMode::IncludeProcessTree,
            "exclude" => LoopbackMode::ExcludeProcessTree,
            _ => return None,
        };
        let pid = parts.next()?;
        if parts.next().is_some() || pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let process_id = pid.parse().ok().filter(|&p| p != 0)?;
        Some(Self { process_id, mode })
    }
}

/// The capture source of `application`'s audio and its children's. Its
/// rate and channels are what a process loopback stream is asked for
/// ([`PROCESS_LOOPBACK_SAMPLE_RATE`], [`PROCESS_LOOPBACK_CHANNELS`]), not
/// a format read from a device.
#[must_use]
pub fn application_source(application: &ApplicationAudio) -> AudioCaptureSourceDescriptor {
    let target = ProcessLoopbackTarget {
        process_id: application.process_id,
        mode: LoopbackMode::IncludeProcessTree,
    };
    AudioCaptureSourceDescriptor {
        id: target.source_id(),
        kind: AudioSourceKind::Application,
        display_name: application.display_name.clone(),
        default_sample_rate: PROCESS_LOOPBACK_SAMPLE_RATE,
        max_channels: PROCESS_LOOPBACK_CHANNELS,
        supports_loopback: true,
    }
}

/// Whether Windows build `build` documents process loopback.
#[must_use]
pub const fn process_loopback_documented(build: u32) -> bool {
    build >= PROCESS_LOOPBACK_MIN_BUILD
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(endpoint: &str, pid: u32, state: SessionState, name: &str) -> SessionRow {
        SessionRow {
            endpoint: AudioEndpointId::new(endpoint),
            process_id: pid,
            spans_processes: false,
            is_system_sounds: false,
            state,
            display_name: name.into(),
        }
    }

    fn executables(pid: u32) -> Option<String> {
        match pid {
            10 => Some(r"C:\Program Files\Player\player.EXE".into()),
            20 => Some("/opt/game/Game.exe".into()),
            30 => Some("browser.exe".into()),
            _ => None,
        }
    }

    #[test]
    fn sessions_of_one_process_on_several_endpoints_make_one_application() {
        let rows = [
            row("speakers", 10, SessionState::Inactive, ""),
            row(
                "headset",
                10,
                SessionState::Active,
                "@%SystemRoot%\\x.dll,-1",
            ),
            row("speakers", 10, SessionState::Inactive, ""),
            row("speakers", 30, SessionState::Inactive, "  Web Browser "),
            row("headset", 20, SessionState::Active, ""),
            row("speakers", 40, SessionState::Inactive, ""),
        ];
        let mut asked = Vec::new();
        let apps = group_sessions(&rows, 99, |pid| {
            asked.push(pid);
            executables(pid)
        });
        asked.sort_unstable();
        assert_eq!(asked, [10, 20, 30, 40], "one query per process");
        let summary: Vec<(u32, &str, bool, Option<&str>)> = apps
            .iter()
            .map(|a| {
                (
                    a.process_id,
                    a.display_name.as_str(),
                    a.active,
                    a.executable.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (20, "Game", true, Some("Game.exe")),
                (10, "player", true, Some("player.EXE")),
                (40, "Process 40", false, None),
                (30, "Web Browser", false, Some("browser.exe")),
            ]
        );
        assert_eq!(
            apps[1].endpoints,
            [
                AudioEndpointId::new("headset"),
                AudioEndpointId::new("speakers")
            ]
        );
    }

    #[test]
    fn system_sounds_expired_sessions_and_this_application_are_left_out() {
        let mut system = row("speakers", 0, SessionState::Active, "System Sounds");
        system.is_system_sounds = true;
        let mut system_with_pid = row("speakers", 4, SessionState::Active, "");
        system_with_pid.is_system_sounds = true;
        let mut shared = row("speakers", 30, SessionState::Inactive, "");
        shared.spans_processes = true;
        let rows = [
            system,
            system_with_pid,
            row("speakers", 0, SessionState::Active, ""),
            row("speakers", 10, SessionState::Expired, ""),
            row("speakers", 99, SessionState::Active, "Open Record"),
            shared,
        ];
        let apps = group_sessions(&rows, 99, executables);
        assert_eq!(apps.len(), 1);
        assert_eq!(apps[0].process_id, 30);
        assert!(apps[0].spans_processes);
    }

    #[test]
    fn only_the_file_name_of_an_executable_is_kept() {
        assert_eq!(
            executable_file_name(r"C:\Users\someone\AppData\Local\app\App.exe").as_deref(),
            Some("App.exe")
        );
        assert_eq!(executable_file_name("/usr/bin/app").as_deref(), Some("app"));
        assert_eq!(executable_file_name("app.exe").as_deref(), Some("app.exe"));
        assert_eq!(executable_file_name(r"C:\folder\"), None);
        assert_eq!(executable_file_name(""), None);
    }

    #[test]
    fn a_saved_executable_finds_the_running_process_again() {
        let rows = [
            row("speakers", 31, SessionState::Inactive, ""),
            row("speakers", 30, SessionState::Inactive, ""),
            row("speakers", 32, SessionState::Active, ""),
            row("speakers", 10, SessionState::Inactive, ""),
        ];
        let apps = group_sessions(&rows, 0, |pid| match pid {
            30..=32 => Some("Browser.exe".into()),
            _ => executables(pid),
        });
        assert_eq!(find_application(&apps, "browser").unwrap().process_id, 32);
        assert_eq!(
            find_application(&apps, "BROWSER.EXE").unwrap().process_id,
            32
        );
        let idle: Vec<ApplicationAudio> = apps.iter().filter(|a| !a.active).cloned().collect();
        assert_eq!(
            find_application(&idle, "browser.exe").unwrap().process_id,
            30
        );
        assert_eq!(
            find_application(&apps, "player.exe").unwrap().process_id,
            10
        );
        assert!(find_application(&apps, "missing.exe").is_none());
    }

    #[test]
    fn activation_params_lay_out_type_process_and_mode() {
        let target = ProcessLoopbackTarget {
            process_id: 0x0102_0304,
            mode: LoopbackMode::ExcludeProcessTree,
        };
        assert_eq!(
            target.activation_params(),
            [1, 0, 0, 0, 4, 3, 2, 1, 1, 0, 0, 0]
        );
        let include = ProcessLoopbackTarget {
            mode: LoopbackMode::IncludeProcessTree,
            ..target
        };
        assert_eq!(include.activation_params()[8..], [0, 0, 0, 0]);
    }

    #[test]
    fn source_ids_round_trip_and_reject_anything_else() {
        for mode in [
            LoopbackMode::IncludeProcessTree,
            LoopbackMode::ExcludeProcessTree,
        ] {
            let target = ProcessLoopbackTarget {
                process_id: 4242,
                mode,
            };
            let id = target.source_id();
            assert_eq!(ProcessLoopbackTarget::from_source_id(&id), Some(target));
        }
        assert_eq!(
            ProcessLoopbackTarget {
                process_id: 7,
                mode: LoopbackMode::IncludeProcessTree
            }
            .source_id()
            .as_str(),
            "wasapi-process:include:7"
        );
        for bad in [
            "",
            "wasapi-process",
            "wasapi-process:include",
            "wasapi-process:include:",
            "wasapi-process:include:0",
            "wasapi-process:include:+7",
            "wasapi-process:include:7:8",
            "wasapi-process:all:7",
            "wasapi-process:include:99999999999",
            "other:include:7",
        ] {
            assert_eq!(
                ProcessLoopbackTarget::from_source_id(&CaptureSourceId::new(bad)),
                None,
                "{bad}"
            );
        }
    }

    #[test]
    fn an_application_is_described_as_an_application_source() {
        let apps = group_sessions(
            &[row("speakers", 20, SessionState::Active, "")],
            0,
            executables,
        );
        let source = application_source(&apps[0]);
        assert_eq!(source.kind, AudioSourceKind::Application);
        assert_eq!(source.display_name, "Game");
        assert_eq!(source.id.as_str(), "wasapi-process:include:20");
        assert_eq!(source.default_sample_rate, 48_000);
        assert_eq!(source.max_channels, 2);
        assert!(source.supports_loopback);
    }

    #[test]
    fn process_loopback_is_documented_from_build_20348() {
        assert!(!process_loopback_documented(19_045));
        assert!(process_loopback_documented(20_348));
        assert!(process_loopback_documented(26_100));
    }
}
