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
//! A process id does not survive a restart of the application, so the
//! source id ([`ApplicationSourceId`]) also names the executable, and
//! [`ApplicationSourceId::resolve`] finds the running process again.
//!
//! References:
//! <https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nn-audiopolicy-iaudiosessionmanager2>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nf-audiopolicy-iaudiosessioncontrol2-getprocessid>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclientactivationparams/ns-audioclientactivationparams-audioclient_activation_params>,
//! <https://learn.microsoft.com/en-us/windows/win32/api/audioclientactivationparams/ns-audioclientactivationparams-audioclient_process_loopback_params>.

use std::cmp::Ordering;

use openrecord_application::ports::audio::{
    find_running, AudioDeviceError, AudioEndpointId, RunningApplication,
};
use openrecord_application::ports::capture::{
    AudioCaptureSourceDescriptor, AudioSourceKind, CaptureSourceId,
};

use crate::format::{WAVEFORMATEX_SIZE, WAVE_FORMAT_PCM};

/// The first Windows build Microsoft documents for process loopback
/// (`AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS`: "Windows 10 Build 20348").
pub const PROCESS_LOOPBACK_MIN_BUILD: u32 = 20_348;

/// Frames per second this crate will ask of a process loopback stream.
/// The client passes its own format to `Initialize` (Microsoft's sample
/// asks for 44.1 kHz 16-bit stereo with `AUTOCONVERTPCM` and notes that
/// `GetMixFormat` may be used instead); which formats the engine accepts
/// here is not verified.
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
}

/// The capture source id of an application:
/// `wasapi-process:<include|exclude>:<pid>[:<executable>]`.
///
/// The process id names the process while it runs; the executable name
/// survives a restart. [`resolve`](Self::resolve) uses the id only when
/// the process with that id still runs the same executable, so a reused
/// process id never captures another application.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ApplicationSourceId {
    /// The process and its tree included or excluded.
    pub target: ProcessLoopbackTarget,
    /// The executable's file name, when it was known.
    pub executable: Option<String>,
}

impl ApplicationSourceId {
    /// The id of `application`'s audio and its children's.
    #[must_use]
    pub fn of(application: &ApplicationAudio) -> Self {
        Self {
            target: ProcessLoopbackTarget {
                process_id: application.process_id,
                mode: LoopbackMode::IncludeProcessTree,
            },
            executable: application.executable.clone(),
        }
    }

    /// As a capture source id.
    #[must_use]
    pub fn to_source_id(&self) -> CaptureSourceId {
        let mut id = format!(
            "{SOURCE_ID_PREFIX}:{}:{}",
            self.target.mode.token(),
            self.target.process_id
        );
        if let Some(executable) = &self.executable {
            id.push(':');
            id.push_str(executable);
        }
        CaptureSourceId::new(id)
    }

    /// The id a [`to_source_id`](Self::to_source_id) wrote, `None` for
    /// any other id. Everything after the process id is the executable.
    #[must_use]
    pub fn parse(id: &CaptureSourceId) -> Option<Self> {
        let mut parts = id.as_str().splitn(4, ':');
        if parts.next()? != SOURCE_ID_PREFIX {
            return None;
        }
        let mode = match parts.next()? {
            "include" => LoopbackMode::IncludeProcessTree,
            "exclude" => LoopbackMode::ExcludeProcessTree,
            _ => return None,
        };
        let pid = parts.next()?;
        if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let process_id = pid.parse().ok().filter(|&p| p != 0)?;
        let executable = match parts.next() {
            None => None,
            Some(name) if name.trim().is_empty() => return None,
            Some(name) => Some(name.to_owned()),
        };
        Some(Self {
            target: ProcessLoopbackTarget { process_id, mode },
            executable,
        })
    }

    /// The process to capture among the running `applications`: the
    /// saved process when it still runs the saved executable, else the
    /// application [`find_application`] picks for that executable. An id
    /// without an executable is used only while its process is listed.
    #[must_use]
    pub fn resolve(&self, applications: &[ApplicationAudio]) -> Option<ProcessLoopbackTarget> {
        let same_executable = |application: &ApplicationAudio| match &self.executable {
            None => true,
            Some(saved) => application
                .executable
                .as_deref()
                .is_some_and(|e| without_exe(e).eq_ignore_ascii_case(without_exe(saved))),
        };
        let process_id = applications
            .iter()
            .find(|a| a.process_id == self.target.process_id && same_executable(a))
            .or_else(|| {
                self.executable
                    .as_deref()
                    .and_then(|saved| find_application(applications, saved))
            })?
            .process_id;
        Some(ProcessLoopbackTarget {
            process_id,
            mode: self.target.mode,
        })
    }
}

/// The capture source of `application`'s audio and its children's. Its
/// rate and channels are the format this crate will ask of a process
/// loopback stream ([`PROCESS_LOOPBACK_SAMPLE_RATE`],
/// [`PROCESS_LOOPBACK_CHANNELS`]), not a format read from a device.
#[must_use]
pub fn application_source(application: &ApplicationAudio) -> AudioCaptureSourceDescriptor {
    AudioCaptureSourceDescriptor {
        id: ApplicationSourceId::of(application).to_source_id(),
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

/// Whether per-application audio may be offered on Windows build `build`
/// (`None` when it could not be read): only from the build Microsoft
/// documents process loopback for ([`process_loopback_documented`]),
/// never on a build that cannot be told (ADR-0201).
///
/// # Errors
///
/// [`AudioDeviceError::Unsupported`] saying which build is needed.
pub fn process_loopback_gate(build: Option<u32>) -> Result<(), AudioDeviceError> {
    match build {
        Some(build) if process_loopback_documented(build) => Ok(()),
        Some(build) => Err(AudioDeviceError::Unsupported(format!(
            "per-application audio needs Windows build {PROCESS_LOOPBACK_MIN_BUILD} or later; \
             this is build {build}"
        ))),
        None => Err(AudioDeviceError::Unsupported(
            "per-application audio needs a Windows build that could not be read".into(),
        )),
    }
}

/// The capture sources of `applications` that may be offered on Windows
/// build `build`: one per application, in their order, once
/// [`process_loopback_gate`] lets them through.
///
/// # Errors
///
/// What [`process_loopback_gate`] refuses; no source is offered then.
pub fn offerable_application_sources(
    build: Option<u32>,
    applications: &[ApplicationAudio],
) -> Result<Vec<AudioCaptureSourceDescriptor>, AudioDeviceError> {
    process_loopback_gate(build)?;
    Ok(applications.iter().map(application_source).collect())
}

/// The running applications of `applications` that an input can name by
/// executable (ADR-0323), one per executable in their order: the process
/// [`find_application`] picks among several of the same. One whose
/// executable could not be read is left out.
///
/// # Errors
///
/// What [`process_loopback_gate`] refuses on Windows build `build`.
pub fn running_applications(
    build: Option<u32>,
    applications: &[ApplicationAudio],
) -> Result<Vec<RunningApplication>, AudioDeviceError> {
    process_loopback_gate(build)?;
    let mut running: Vec<RunningApplication> = Vec::new();
    for listed in applications {
        let Some(executable) = &listed.executable else {
            continue;
        };
        if find_running(&running, executable).is_some() {
            continue;
        }
        let picked = find_application(applications, executable).unwrap_or(listed);
        running.push(RunningApplication {
            executable: executable.clone(),
            name: picked.display_name.clone(),
            source: ApplicationSourceId::of(picked).to_source_id(),
        });
    }
    Ok(running)
}

/// Bits per sample asked of a process loopback stream: 16-bit PCM, as in
/// Microsoft's application loopback sample, converted by the engine
/// (`AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM`).
pub const PROCESS_LOOPBACK_BITS: u16 = 16;

/// The `WAVEFORMATEX` bytes passed to `Initialize` for a process
/// loopback stream: PCM, [`PROCESS_LOOPBACK_CHANNELS`] channels at
/// [`PROCESS_LOOPBACK_SAMPLE_RATE`], [`PROCESS_LOOPBACK_BITS`] bits, no
/// extra bytes. The virtual device has no mix format to read, so the
/// client names its own; which formats the engine accepts beyond the
/// sample's 44.1 kHz is not verified.
#[must_use]
pub fn process_loopback_wave_format() -> [u8; WAVEFORMATEX_SIZE] {
    let channels = u16::from(PROCESS_LOOPBACK_CHANNELS);
    let block_align = channels * PROCESS_LOOPBACK_BITS / 8;
    let bytes_per_second = PROCESS_LOOPBACK_SAMPLE_RATE * u32::from(block_align);
    let mut bytes = [0; WAVEFORMATEX_SIZE];
    bytes[0..2].copy_from_slice(&WAVE_FORMAT_PCM.to_le_bytes());
    bytes[2..4].copy_from_slice(&channels.to_le_bytes());
    bytes[4..8].copy_from_slice(&PROCESS_LOOPBACK_SAMPLE_RATE.to_le_bytes());
    bytes[8..12].copy_from_slice(&bytes_per_second.to_le_bytes());
    bytes[12..14].copy_from_slice(&block_align.to_le_bytes());
    bytes[14..16].copy_from_slice(&PROCESS_LOOPBACK_BITS.to_le_bytes());
    // `cbSize` stays 0.
    bytes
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
            for executable in [None, Some("Game.exe"), Some("odd:name.exe")] {
                let id = ApplicationSourceId {
                    target: ProcessLoopbackTarget {
                        process_id: 4242,
                        mode,
                    },
                    executable: executable.map(str::to_owned),
                };
                assert_eq!(ApplicationSourceId::parse(&id.to_source_id()), Some(id));
            }
        }
        let id = ApplicationSourceId {
            target: ProcessLoopbackTarget {
                process_id: 7,
                mode: LoopbackMode::IncludeProcessTree,
            },
            executable: Some("Game.exe".into()),
        };
        assert_eq!(
            id.to_source_id().as_str(),
            "wasapi-process:include:7:Game.exe"
        );
        for bad in [
            "",
            "wasapi-process",
            "wasapi-process:include",
            "wasapi-process:include:",
            "wasapi-process:include:0",
            "wasapi-process:include:+7",
            "wasapi-process:include:7:",
            "wasapi-process:include:7: ",
            "wasapi-process:all:7",
            "wasapi-process:include:99999999999",
            "other:include:7",
        ] {
            assert_eq!(
                ApplicationSourceId::parse(&CaptureSourceId::new(bad)),
                None,
                "{bad}"
            );
        }
    }

    #[test]
    fn a_saved_source_never_captures_another_process_that_reused_its_id() {
        let saved = ApplicationSourceId {
            target: ProcessLoopbackTarget {
                process_id: 20,
                mode: LoopbackMode::IncludeProcessTree,
            },
            executable: Some("game.EXE".into()),
        };
        let running = group_sessions(
            &[
                row("speakers", 20, SessionState::Active, ""),
                row("speakers", 30, SessionState::Active, ""),
            ],
            0,
            executables,
        );
        assert_eq!(saved.resolve(&running).unwrap().process_id, 20);
        // After a restart: pid 20 now runs another program, the game runs
        // as 55.
        let restarted = group_sessions(
            &[
                row("speakers", 20, SessionState::Active, ""),
                row("speakers", 55, SessionState::Inactive, ""),
            ],
            0,
            |pid| match pid {
                20 => Some("other.exe".into()),
                55 => Some("Game.exe".into()),
                _ => None,
            },
        );
        assert_eq!(saved.resolve(&restarted).unwrap().process_id, 55);
        // Not running at all.
        let gone = group_sessions(&[row("speakers", 20, SessionState::Active, "")], 0, |_| {
            Some("other.exe".into())
        });
        assert_eq!(saved.resolve(&gone), None);
        // Without an executable, only the same process id is used.
        let bare = ApplicationSourceId {
            executable: None,
            ..saved.clone()
        };
        assert_eq!(bare.resolve(&gone).unwrap().process_id, 20);
        assert_eq!(bare.resolve(&restarted[1..]), None);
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
        assert_eq!(source.id.as_str(), "wasapi-process:include:20:Game.exe");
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

    #[test]
    fn the_gate_lets_documented_builds_through_and_refuses_the_rest() {
        assert_eq!(process_loopback_gate(Some(20_348)), Ok(()));
        assert_eq!(process_loopback_gate(Some(26_100)), Ok(()));
        let Err(AudioDeviceError::Unsupported(old)) = process_loopback_gate(Some(19_045)) else {
            panic!("build 19045 is refused");
        };
        assert_eq!(
            old,
            "per-application audio needs Windows build 20348 or later; this is build 19045"
        );
        assert!(matches!(
            process_loopback_gate(None),
            Err(AudioDeviceError::Unsupported(_))
        ));
    }

    #[test]
    fn applications_are_offered_only_where_the_gate_lets_them_through() {
        let apps = group_sessions(
            &[
                row("speakers", 20, SessionState::Active, ""),
                row("speakers", 10, SessionState::Inactive, ""),
            ],
            0,
            executables,
        );
        let offered = offerable_application_sources(Some(22_631), &apps).unwrap();
        let ids: Vec<&str> = offered.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "wasapi-process:include:20:Game.exe",
                "wasapi-process:include:10:player.EXE"
            ]
        );
        assert!(offerable_application_sources(Some(19_045), &apps).is_err());
        assert!(offerable_application_sources(None, &apps).is_err());
    }

    #[test]
    fn an_input_can_name_each_running_executable_once() {
        // Two processes of the same player: the one playing is captured.
        let apps = group_sessions(
            &[
                row("speakers", 20, SessionState::Active, ""),
                row("speakers", 10, SessionState::Inactive, ""),
                row("speakers", 11, SessionState::Active, ""),
                row("speakers", 99, SessionState::Active, ""),
            ],
            0,
            |pid| match pid {
                20 => Some("Game.exe".into()),
                10 => Some("player.EXE".into()),
                11 => Some("Player.exe".into()),
                _ => None,
            },
        );
        let running = running_applications(Some(22_631), &apps).unwrap();
        let listed: Vec<(&str, &str)> = running
            .iter()
            .map(|a| (a.executable.as_str(), a.source.as_str()))
            .collect();
        assert_eq!(
            listed,
            [
                ("Game.exe", "wasapi-process:include:20:Game.exe"),
                ("Player.exe", "wasapi-process:include:11:Player.exe"),
            ]
        );
        assert!(running_applications(Some(19_045), &apps).is_err());
    }

    #[test]
    fn the_process_loopback_format_is_48_khz_stereo_16_bit_pcm() {
        let bytes = process_loopback_wave_format();
        let wave = crate::format::parse_wave_format(&bytes).unwrap();
        assert_eq!(wave.sample_rate, 48_000);
        assert_eq!(wave.channels, 2);
        assert_eq!(
            wave.encoding,
            openrecord_application::ports::audio::SampleEncoding::Int16
        );
        assert_eq!(wave.block_align, 4);
        assert_eq!(bytes[8..12], 192_000_u32.to_le_bytes(), "bytes per second");
        assert_eq!(bytes[16..18], [0, 0], "no extra bytes");
    }
}
