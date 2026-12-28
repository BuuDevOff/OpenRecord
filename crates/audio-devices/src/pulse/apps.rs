//! The applications that play sound (ADR-0384).
//!
//! Each stream an application plays (a "sink input") names its process
//! and its program. The streams of one process make one application, as
//! audio sessions do on Windows, and [`crate::app_audio`] groups them the
//! same way.
//!
//! An application in a sandbox (Flatpak) gives the process id it has
//! inside, which means nothing outside. An id is therefore trusted only
//! when that process runs the program named; otherwise the application is
//! known by its streams and by its connection alone.

use std::path::Path;

use openrecord_application::ports::audio::{find_running, AudioFlow, RunningApplication};
use openrecord_application::ports::capture::{
    AudioCaptureSourceDescriptor, AudioSourceKind, CaptureSourceId,
};
use pulseaudio::protocol::{
    ClientInfo, ClientInfoList, Command, Props, SinkInfoList, SinkInputInfo, SinkInputInfoList,
};

use super::connection::{Connection, Failure};
use super::devices::endpoint_id;
use crate::app_audio::{
    executable_file_name, find_application, group_sessions, ApplicationAudio, SessionRow,
    SessionState,
};

/// What an application stream delivers, whatever its application plays:
/// the server converts.
pub(super) const APPLICATION_RATE: u32 = 48_000;
pub(super) const APPLICATION_CHANNELS: u8 = 2;

/// Prefix of the capture source id of an application.
const SOURCE_ID_PREFIX: &str = "pulse-process";

/// Longest chain of parents followed.
const MAX_PARENTS: usize = 64;

/// The process and program a stream or a connection belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Owner {
    pub(super) process_id: u32,
    /// The program's file name.
    pub(super) program: String,
}

/// One stream an application plays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Playing {
    /// The server's number of the stream.
    pub(super) index: u32,
    /// The output it plays on.
    pub(super) sink: u32,
    pub(super) owner: Owner,
    /// The name the application gives itself.
    name: String,
    paused: bool,
}

/// What plays, and which programs are connected.
#[derive(Debug, Default)]
pub(super) struct Listing {
    pub(super) playing: Vec<Playing>,
    pub(super) connected: Vec<Owner>,
}

fn text(properties: &Props, key: &str) -> Option<String> {
    let mut name = key.as_bytes().to_vec();
    name.push(0);
    let key = std::ffi::CStr::from_bytes_with_nul(&name).ok()?;
    let bytes = properties.get_bytes(key)?;
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_end_matches('\0').trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The program, as the user knows it. Windows programs all run in Wine's
/// loader, and give their own file name as the application's.
fn program_of(properties: &[&Props]) -> Option<String> {
    let first = |key| properties.iter().find_map(|props| text(props, key));
    let binary = executable_file_name(&first("application.process.binary")?)?;
    if binary.starts_with("wine") {
        if let Some(name) = first("application.name")
            .and_then(|name| executable_file_name(&name))
            .filter(|name| name.to_lowercase().ends_with(".exe"))
        {
            return Some(name);
        }
    }
    Some(binary)
}

fn owner_of(properties: &[&Props]) -> Option<Owner> {
    let process_id = properties
        .iter()
        .find_map(|props| text(props, "application.process.id"))?
        .parse()
        .ok()
        .filter(|&id| id != 0)?;
    Some(Owner {
        process_id,
        program: program_of(properties)?,
    })
}

fn playing(input: &SinkInputInfo, clients: &[ClientInfo]) -> Option<Playing> {
    let client = input
        .client_index
        .and_then(|index| clients.iter().find(|client| client.index == index));
    // The stream's own words first, then its connection's.
    let mut properties = vec![&input.props];
    properties.extend(client.map(|client| &client.props));
    Some(Playing {
        index: input.index,
        sink: input.sink_index,
        owner: owner_of(&properties)?,
        name: properties
            .iter()
            .find_map(|props| text(props, "application.name"))
            .unwrap_or_default(),
        paused: input.corked,
    })
}

/// What plays now. Streams that name no process (those of the server's
/// own modules) are left out.
pub(super) fn list(connection: &mut Connection) -> Result<Listing, Failure> {
    let inputs: SinkInputInfoList = connection.request(&Command::GetSinkInputInfoList)?;
    let clients: ClientInfoList = connection.request(&Command::GetClientInfoList)?;
    Ok(Listing {
        playing: inputs
            .iter()
            .filter_map(|input| playing(input, &clients))
            .collect(),
        connected: clients
            .iter()
            .filter_map(|client| owner_of(&[&client.props]))
            .collect(),
    })
}

/// The applications of `listing`, this program left out.
pub(super) fn applications(
    connection: &mut Connection,
    listing: &Listing,
) -> Result<Vec<ApplicationAudio>, Failure> {
    let sinks: SinkInfoList = connection.request(&Command::GetSinkInfoList)?;
    let own = own_process();
    // Two sandboxed applications may give the same process id: they are
    // grouped by place in this list instead, counted from 1.
    let mut owners: Vec<&Owner> = Vec::new();
    let mut rows = Vec::new();
    for stream in &listing.playing {
        let Some(sink) = sinks.iter().find(|sink| sink.index == stream.sink) else {
            continue;
        };
        if Some(&stream.owner) == own.as_ref() {
            continue;
        }
        let place = owners
            .iter()
            .position(|owner| **owner == stream.owner)
            .unwrap_or_else(|| {
                owners.push(&stream.owner);
                owners.len() - 1
            });
        rows.push(SessionRow {
            endpoint: endpoint_id(AudioFlow::Render, &sink.name),
            process_id: u32::try_from(place + 1).unwrap_or(u32::MAX),
            spans_processes: false,
            is_system_sounds: false,
            state: if stream.paused {
                SessionState::Inactive
            } else {
                SessionState::Active
            },
            display_name: stream.name.clone(),
        });
    }
    let owner_at = |place: u32| owners.get(usize::try_from(place).ok()?.checked_sub(1)?);
    let mut applications = group_sessions(&rows, 0, |place| {
        owner_at(place).map(|owner| owner.program.clone())
    });
    for application in &mut applications {
        if let Some(owner) = owner_at(application.process_id) {
            application.process_id = owner.process_id;
        }
    }
    Ok(applications)
}

/// This program, whose sound would feed back.
pub(super) fn own_process() -> Option<Owner> {
    let program = std::env::current_exe().ok()?;
    Some(Owner {
        process_id: std::process::id(),
        program: executable_file_name(&program.to_string_lossy())?,
    })
}

/// The capture source id of `application`:
/// `pulse-process:<process id>:<program>`. The process id finds it while
/// it runs, the program after it was started again.
fn source_id(application: &ApplicationAudio) -> Option<CaptureSourceId> {
    let program = application.executable.as_deref()?;
    Some(CaptureSourceId::new(format!(
        "{SOURCE_ID_PREFIX}:{}:{program}",
        application.process_id
    )))
}

/// The owner in an id [`source_id`] wrote.
pub(super) fn parse_source(id: &CaptureSourceId) -> Option<Owner> {
    let mut parts = id.as_str().splitn(3, ':');
    if parts.next()? != SOURCE_ID_PREFIX {
        return None;
    }
    let process_id = parts.next()?.parse().ok().filter(|&id| id != 0)?;
    let program = parts.next().filter(|name| !name.trim().is_empty())?;
    Some(Owner {
        process_id,
        program: program.to_owned(),
    })
}

/// The running application `saved` names: its process while it runs the
/// same program, else the one that runs it now.
pub(super) fn resolve(saved: &Owner, applications: &[ApplicationAudio]) -> Option<Owner> {
    let found = applications
        .iter()
        .find(|application| {
            application.process_id == saved.process_id
                && application.executable.as_deref() == Some(&saved.program)
        })
        .or_else(|| find_application(applications, &saved.program))?;
    Some(Owner {
        process_id: found.process_id,
        program: found.executable.clone()?,
    })
}

/// `applications` as capture sources.
pub(super) fn sources(applications: &[ApplicationAudio]) -> Vec<AudioCaptureSourceDescriptor> {
    applications
        .iter()
        .filter_map(|application| {
            Some(AudioCaptureSourceDescriptor {
                id: source_id(application)?,
                kind: AudioSourceKind::Application,
                display_name: application.display_name.clone(),
                default_sample_rate: APPLICATION_RATE,
                max_channels: APPLICATION_CHANNELS,
                supports_loopback: true,
            })
        })
        .collect()
}

/// `applications` an input can name, one per program (ADR-0323).
pub(super) fn running(applications: &[ApplicationAudio]) -> Vec<RunningApplication> {
    let mut running: Vec<RunningApplication> = Vec::new();
    for listed in applications {
        let Some(program) = &listed.executable else {
            continue;
        };
        if find_running(&running, program).is_some() {
            continue;
        }
        let picked = find_application(applications, program).unwrap_or(listed);
        if let Some(source) = source_id(picked) {
            running.push(RunningApplication {
                executable: program.clone(),
                name: picked.display_name.clone(),
                source,
            });
        }
    }
    running
}

/// The processes of this computer, read under `/proc`.
#[derive(Debug, Clone, Copy)]
pub(super) struct Processes<'a>(pub(super) &'a Path);

impl Processes<'_> {
    /// Whether process `owner.process_id` runs `owner.program`. Wine's
    /// loader runs any Windows program.
    pub(super) fn runs(self, owner: &Owner) -> bool {
        let folder = self.0.join(owner.process_id.to_string());
        // Another user's process hides its program, not its short name.
        let name = std::fs::read_link(folder.join("exe"))
            .ok()
            .and_then(|path| executable_file_name(&path.to_string_lossy()))
            .map(|name| name.trim_end_matches(" (deleted)").to_owned())
            .or_else(|| {
                let short = std::fs::read_to_string(folder.join("comm")).ok()?;
                Some(short.trim_end().to_owned())
            });
        name.is_some_and(|name| {
            // The kernel cuts the short name after 15 bytes.
            name == owner.program
                || (name.len() == 15 && owner.program.starts_with(&name))
                || name.starts_with("wine")
        })
    }

    fn parent(self, process_id: u32) -> Option<u32> {
        let stat =
            std::fs::read_to_string(self.0.join(process_id.to_string()).join("stat")).ok()?;
        // `pid (name) state parent …`, and the name may hold anything.
        stat.rsplit_once(')')?
            .1
            .split_whitespace()
            .nth(1)?
            .parse()
            .ok()
            .filter(|&parent| parent != 0)
    }

    /// Whether `process_id` is `ancestor` or was started by it, directly
    /// or not.
    fn descends(self, process_id: u32, ancestor: u32) -> bool {
        std::iter::successors(Some(process_id), |&process| self.parent(process))
            .take(MAX_PARENTS)
            .any(|process| process == ancestor)
    }

    /// Whether `stream` belongs to `target`, or to a process it started
    /// when its process id is `trusted`.
    pub(super) fn belongs(self, stream: &Owner, target: &Owner, trusted: bool) -> bool {
        stream == target
            || (trusted && self.runs(stream) && self.descends(stream.process_id, target.process_id))
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;

    use super::*;

    fn properties(entries: &[(&CStr, &CStr)]) -> Props {
        let mut properties = Props::new();
        for (key, value) in entries {
            properties.set_bytes(*key, value.to_bytes_with_nul());
        }
        properties
    }

    fn application(process_id: u32, program: &str, active: bool) -> ApplicationAudio {
        ApplicationAudio {
            process_id,
            executable: Some(program.into()),
            display_name: format!("{program} {process_id}"),
            active,
            spans_processes: false,
            endpoints: Vec::new(),
        }
    }

    #[test]
    fn a_stream_is_named_by_itself_or_by_its_connection() {
        let clients = [ClientInfo {
            index: 9,
            name: c"player".into(),
            owner_module_index: None,
            driver: None,
            props: properties(&[
                (c"application.process.id", c"42"),
                (c"application.process.binary", c"/opt/player"),
                (c"application.name", c"The Player"),
            ]),
        }];
        let input = SinkInputInfo {
            index: 3,
            client_index: Some(9),
            sink_index: 1,
            corked: true,
            ..SinkInputInfo::default()
        };
        let stream = playing(&input, &clients).expect("named by its connection");
        assert_eq!(
            stream.owner,
            Owner {
                process_id: 42,
                program: "player".into()
            }
        );
        assert_eq!((stream.name.as_str(), stream.paused), ("The Player", true));
        assert_eq!(playing(&input, &[]), None, "a module of the server");
    }

    #[test]
    fn a_windows_program_goes_by_its_own_name() {
        let wine = properties(&[
            (c"application.process.binary", c"wine64-preloader"),
            (c"application.name", c"Game.exe"),
        ]);
        assert_eq!(program_of(&[&wine]).as_deref(), Some("Game.exe"));
        let tool = properties(&[(c"application.process.binary", c"wine")]);
        assert_eq!(program_of(&[&tool]).as_deref(), Some("wine"));
    }

    #[test]
    fn a_saved_source_finds_its_program_again() {
        let applications = [
            application(5, "game", true),
            application(6, "browser", false),
            application(7, "browser", true),
        ];
        let id = source_id(&applications[1]).unwrap();
        assert_eq!(id.as_str(), "pulse-process:6:browser");
        let saved = parse_source(&id).unwrap();
        assert_eq!(resolve(&saved, &applications).unwrap().process_id, 6);
        // Its process id now runs something else, or nothing.
        let restarted = Owner {
            process_id: 5,
            program: "browser".into(),
        };
        assert_eq!(resolve(&restarted, &applications).unwrap().process_id, 7);
        assert_eq!(resolve(&saved, &applications[..1]), None);
        for foreign in [
            "pulse-process",
            "pulse-process:0:x",
            "pulse-process:5:",
            "pulse-process:x:y",
            "wasapi-process:include:5:x.exe",
        ] {
            assert_eq!(parse_source(&CaptureSourceId::new(foreign)), None);
        }
    }

    #[test]
    fn one_input_per_program_the_one_that_plays() {
        let applications = [
            application(6, "browser", false),
            application(7, "browser", true),
        ];
        let running = running(&applications);
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].source.as_str(), "pulse-process:7:browser");
        assert_eq!(sources(&applications).len(), 2);
    }

    #[test]
    fn a_child_process_belongs_to_its_application() {
        let processes = Processes(Path::new("/proc"));
        let own = std::process::id();
        let program = std::env::current_exe().unwrap();
        let target = Owner {
            process_id: own,
            program: executable_file_name(&program.to_string_lossy()).unwrap(),
        };
        assert!(processes.runs(&target));
        assert!(!processes.runs(&Owner {
            process_id: own,
            program: "something-else".into()
        }));
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("a child process");
        let stream = Owner {
            process_id: child.id(),
            program: "sleep".into(),
        };
        // The child runs its program once `exec` is done.
        while !processes.runs(&stream) {
            std::thread::yield_now();
        }
        assert!(processes.belongs(&stream, &target, true));
        assert!(!processes.belongs(&stream, &target, false));
        assert!(!processes.belongs(&target, &stream, true));
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
