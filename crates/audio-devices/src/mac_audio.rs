//! What the Core Audio backend decides, free of platform code so it is
//! unit-tested everywhere (ADR-0387).
//!
//! - A Mac device with both directions, such as a USB headset, is one
//!   device with one identifier: an endpoint is that identifier and a
//!   direction ([`endpoint_id`], [`parse_endpoint`]).
//! - What the computer plays, and what one application plays, are Core
//!   Audio process taps, documented from macOS 14.4 ([`tap_gate`]).
//! - An application may play through helper processes, as browsers do: its
//!   processes are those whose executable is inside its bundle
//!   ([`group_processes`]), and a capture source names it, not one of its
//!   processes ([`application_source_id`]).
//!
//! References:
//! <https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps>,
//! <https://developer.apple.com/documentation/coreaudio/audiohardwarecreateprocesstap(_:_:)>.

use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioFlow, RunningApplication,
};
use openrecord_application::ports::capture::{
    AudioCaptureSourceDescriptor, AudioSourceKind, CaptureSourceId,
};

const OUTPUT_PREFIX: &str = "coreaudio-output:";
const INPUT_PREFIX: &str = "coreaudio-input:";
const APPLICATION_PREFIX: &str = "coreaudio-process:";

/// The first macOS whose process taps are used.
pub const TAP_MIN_VERSION: (u32, u32) = (14, 4);

/// The endpoint of the device `uid` in direction `flow`.
#[must_use]
pub fn endpoint_id(uid: &str, flow: AudioFlow) -> AudioEndpointId {
    let prefix = match flow {
        AudioFlow::Render => OUTPUT_PREFIX,
        AudioFlow::Capture => INPUT_PREFIX,
    };
    AudioEndpointId::new(format!("{prefix}{uid}"))
}

/// The device and direction of an [`endpoint_id`], `None` for any other
/// identifier.
#[must_use]
pub fn parse_endpoint(id: &AudioEndpointId) -> Option<(&str, AudioFlow)> {
    let id = id.as_str();
    id.strip_prefix(OUTPUT_PREFIX)
        .map(|uid| (uid, AudioFlow::Render))
        .or_else(|| {
            id.strip_prefix(INPUT_PREFIX)
                .map(|uid| (uid, AudioFlow::Capture))
        })
        .filter(|(uid, _)| !uid.is_empty())
}

/// Major and minor numbers of a macOS version such as `14.4.1`.
#[must_use]
pub fn parse_version(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.trim().split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().map_or(Some(0), |part| part.parse().ok())?;
    Some((major, minor))
}

/// Whether process taps may be used on macOS `version` (`None` when it
/// could not be read), where the system has their functions or not
/// (`present`).
///
/// # Errors
///
/// [`AudioDeviceError::Unsupported`] saying which macOS is needed.
pub fn tap_gate(version: Option<(u32, u32)>, present: bool) -> Result<(), AudioDeviceError> {
    let (major, minor) = TAP_MIN_VERSION;
    let what = format!(
        "recording what the computer or an application plays needs macOS {major}.{minor} or later"
    );
    match version {
        Some(version) if version >= TAP_MIN_VERSION && present => Ok(()),
        Some(version) if version >= TAP_MIN_VERSION => Err(AudioDeviceError::Unsupported(format!(
            "{what}, and this one does not have its functions"
        ))),
        Some((major, minor)) => Err(AudioDeviceError::Unsupported(format!(
            "{what}; this is macOS {major}.{minor}"
        ))),
        None => Err(AudioDeviceError::Unsupported(format!(
            "{what}, and the version of this one could not be read"
        ))),
    }
}

/// A process Core Audio knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioProcess {
    /// Its Core Audio object, which a tap names it by.
    pub object: u32,
    /// Its process id.
    pub process_id: u32,
    /// Its executable's path, never logged; `None` when it could not be
    /// read.
    pub path: Option<String>,
    /// Whether it plays now.
    pub playing: bool,
}

/// An application and its processes that use Core Audio.
#[derive(Clone, PartialEq, Eq)]
pub struct AudioApplication {
    /// Its name: that of its bundle without `.app`, or its executable's.
    pub name: String,
    /// The Core Audio objects of its processes, sorted.
    pub objects: Vec<u32>,
    /// Whether one of them plays now.
    pub playing: bool,
}

impl std::fmt::Debug for AudioApplication {
    // What the user runs is theirs: left out, so a log cannot leak it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioApplication")
            .field("objects", &self.objects.len())
            .field("playing", &self.playing)
            .finish_non_exhaustive()
    }
}

/// The name of the application an executable belongs to, and whether it
/// has a bundle: the outermost `.app` of its path, or the executable
/// itself.
#[must_use]
pub fn application_name(path: &str) -> Option<(String, bool)> {
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    if let Some(bundle) = parts
        .clone()
        .find_map(|part| part.strip_suffix(".app").filter(|name| !name.is_empty()))
    {
        return Some((bundle.to_owned(), true));
    }
    parts.next_back().map(|name| (name.to_owned(), false))
}

/// The applications of `processes`, playing ones first, then by name.
/// Left out: this process (`own_process`), processes whose executable
/// could not be read, and system services that play nothing.
#[must_use]
pub fn group_processes(processes: &[AudioProcess], own_process: u32) -> Vec<AudioApplication> {
    let mut applications: Vec<(AudioApplication, bool)> = Vec::new();
    for process in processes {
        if process.process_id == own_process {
            continue;
        }
        let Some((name, bundled)) = process.path.as_deref().and_then(application_name) else {
            continue;
        };
        let at = applications
            .iter()
            .position(|(application, _)| application.name == name)
            .unwrap_or_else(|| {
                let application = AudioApplication {
                    name,
                    objects: Vec::new(),
                    playing: false,
                };
                applications.push((application, false));
                applications.len() - 1
            });
        let (application, has_bundle) = &mut applications[at];
        application.objects.push(process.object);
        application.playing |= process.playing;
        *has_bundle |= bundled;
    }
    let mut kept: Vec<AudioApplication> = applications
        .into_iter()
        .filter(|(application, bundled)| *bundled || application.playing)
        .map(|(mut application, _)| {
            application.objects.sort_unstable();
            application
        })
        .collect();
    kept.sort_by_cached_key(|a| (!a.playing, a.name.to_lowercase()));
    kept
}

/// The capture source id of the application `name`.
#[must_use]
pub fn application_source_id(name: &str) -> CaptureSourceId {
    CaptureSourceId::new(format!("{APPLICATION_PREFIX}{name}"))
}

/// The application an [`application_source_id`] names, `None` for any
/// other id.
#[must_use]
pub fn parse_application_source(id: &CaptureSourceId) -> Option<&str> {
    id.as_str()
        .strip_prefix(APPLICATION_PREFIX)
        .filter(|name| !name.trim().is_empty())
}

/// `application` as a capture source, mixed down to stereo at `rate`.
#[must_use]
pub fn application_source(
    application: &AudioApplication,
    rate: u32,
) -> AudioCaptureSourceDescriptor {
    AudioCaptureSourceDescriptor {
        id: application_source_id(&application.name),
        kind: AudioSourceKind::Application,
        display_name: application.name.clone(),
        default_sample_rate: rate,
        max_channels: 2,
        supports_loopback: true,
    }
}

/// `application` as an input names it (ADR-0323).
#[must_use]
pub fn running_application(application: &AudioApplication) -> RunningApplication {
    RunningApplication {
        executable: application.name.clone(),
        name: application.name.clone(),
        source: application_source_id(&application.name),
    }
}

/// -3 dB.
const HALF_POWER: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// What channel `channel` of `channels`, in the order of the WAVE masks,
/// gives to the left and to the right of a stereo pair.
fn stereo_gains(channel: usize, channels: usize) -> (f32, f32) {
    match (channel, channels) {
        (0, 1) => (1.0, 1.0),
        (0, _) => (1.0, 0.0),
        (1, _) => (0.0, 1.0),
        (2, 3 | 5..) => (HALF_POWER, HALF_POWER),
        // The LFE of 5.1 and 7.1 is left out, as in the usual downmix.
        (3, 6 | 8) => (0.0, 0.0),
        (channel, _) if channel.is_multiple_of(2) => (HALF_POWER, 0.0),
        _ => (0.0, HALF_POWER),
    }
}

/// Write `from`, interleaved frames of `channels` channels, into `to`,
/// interleaved frames of `out` channels: as they are when the counts are
/// equal, mono on both sides of a pair, and more channels folded down to
/// stereo or mono. Real time: no allocation.
pub fn remix(from: &[f32], channels: usize, to: &mut [f32], out: usize) {
    if channels == 0 || out == 0 {
        return;
    }
    if channels == out {
        let count = from.len().min(to.len());
        to[..count].copy_from_slice(&from[..count]);
        return;
    }
    for (frame, target) in from.chunks_exact(channels).zip(to.chunks_exact_mut(out)) {
        let (mut left, mut right) = (0.0, 0.0);
        for (channel, sample) in frame.iter().enumerate() {
            let gains = stereo_gains(channel, channels);
            left += gains.0 * sample;
            right += gains.1 * sample;
        }
        target.fill(0.0);
        if let [first, second, ..] = target {
            (*first, *second) = (left, right);
        } else {
            target[0] = f32::midpoint(left, right);
        }
    }
}

/// The channels a playback unit is fed for a stream of `asked` channels
/// on a device of `device`: the same when the device has as many, a pair
/// or one channel otherwise. Mono goes out as a pair.
#[must_use]
pub fn fed_channels(asked: u16, device: u16) -> u16 {
    if asked > 1 && device >= asked {
        asked
    } else {
        device.clamp(1, 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_with_two_directions_is_two_endpoints() {
        let uid = "AppleUSBAudioEngine:Maker:Headset:1:2,1";
        let output = endpoint_id(uid, AudioFlow::Render);
        let input = endpoint_id(uid, AudioFlow::Capture);
        assert_ne!(output, input);
        assert_eq!(parse_endpoint(&output), Some((uid, AudioFlow::Render)));
        assert_eq!(parse_endpoint(&input), Some((uid, AudioFlow::Capture)));
        for other in ["", "coreaudio-input:", "{0.0.1.00000000}.{x}"] {
            assert_eq!(parse_endpoint(&AudioEndpointId::new(other)), None);
        }
    }

    #[test]
    fn taps_need_macos_14_4_and_the_refusal_says_so() {
        assert_eq!(parse_version("14.4.1"), Some((14, 4)));
        assert_eq!(parse_version("26.7.3\n"), Some((26, 7)));
        assert_eq!(parse_version("15"), Some((15, 0)));
        assert_eq!(parse_version("x.1"), None);
        assert!(tap_gate(Some((14, 4)), true).is_ok());
        assert!(tap_gate(Some((26, 0)), true).is_ok());
        for (version, present, said) in [
            (Some((14, 3)), true, "this is macOS 14.3"),
            (Some((11, 7)), false, "this is macOS 11.7"),
            (Some((15, 0)), false, "does not have its functions"),
            (None, true, "could not be read"),
        ] {
            let Err(AudioDeviceError::Unsupported(why)) = tap_gate(version, present) else {
                panic!("{version:?} is refused");
            };
            assert!(
                why.contains("needs macOS 14.4") && why.contains(said),
                "{why}"
            );
        }
    }

    fn process(object: u32, process_id: u32, path: &str, playing: bool) -> AudioProcess {
        AudioProcess {
            object,
            process_id,
            path: (!path.is_empty()).then(|| path.to_owned()),
            playing,
        }
    }

    #[test]
    fn helpers_count_with_their_application() {
        let browser = "/Applications/A Browser.app/Contents";
        let processes = [
            process(12, 100, &format!("{browser}/MacOS/A Browser"), false),
            process(
                9,
                101,
                &format!(
                    "{browser}/Frameworks/X.framework/Helpers/Helper.app/Contents/MacOS/Helper"
                ),
                true,
            ),
            process(3, 5, "/usr/sbin/systemsoundserverd", false),
            process(
                4,
                6,
                "/Users/someone/Games/Quiet Game.app/Contents/MacOS/game",
                false,
            ),
            process(5, 7, "/opt/bin/player", true),
            process(6, 8, "", true),
            process(
                7,
                99,
                "/Applications/Open Record.app/Contents/MacOS/openrecord",
                true,
            ),
        ];
        let found = group_processes(&processes, 99);
        let names: Vec<(&str, &[u32], bool)> = found
            .iter()
            .map(|a| (a.name.as_str(), a.objects.as_slice(), a.playing))
            .collect();
        assert_eq!(
            names,
            [
                ("A Browser", &[9, 12][..], true),
                ("player", &[5], true),
                ("Quiet Game", &[4], false),
            ]
        );
        let shown = format!("{found:?}");
        assert!(!shown.contains("Browser"), "{shown}");
    }

    #[test]
    fn a_source_names_its_application() {
        let application = AudioApplication {
            name: "A: Browser".to_owned(),
            objects: vec![1],
            playing: true,
        };
        let source = application_source(&application, 44_100);
        assert_eq!(parse_application_source(&source.id), Some("A: Browser"));
        assert_eq!(source.default_sample_rate, 44_100);
        assert_eq!(running_application(&application).source, source.id);
        for other in ["coreaudio-process: ", "wasapi-process:include:7:a.exe"] {
            assert_eq!(parse_application_source(&CaptureSourceId::new(other)), None);
        }
    }

    #[test]
    fn channels_are_folded_to_what_the_device_has() {
        assert_eq!(fed_channels(2, 2), 2);
        assert_eq!(fed_channels(6, 8), 6);
        assert_eq!(fed_channels(6, 2), 2);
        assert_eq!(fed_channels(1, 2), 2);
        assert_eq!(fed_channels(2, 1), 1);
        assert_eq!(fed_channels(8, 6), 2);

        let mut pair = [9.0; 4];
        remix(&[0.5, -0.25], 1, &mut pair, 2);
        assert_eq!(pair, [0.5, 0.5, -0.25, -0.25]);
        remix(&[0.1, 0.2, 0.3, 0.4], 2, &mut pair, 2);
        assert_eq!(pair, [0.1, 0.2, 0.3, 0.4]);
        let mut one = [9.0; 1];
        remix(&[0.5, 0.25], 2, &mut one, 1);
        assert_eq!(one, [0.375]);
        // Centre on both sides, LFE dropped, surrounds each on its own.
        let mut stereo = [0.0; 2];
        remix(&[0.0, 0.0, 1.0, 1.0, 0.0, 0.0], 6, &mut stereo, 2);
        assert_eq!(stereo, [HALF_POWER, HALF_POWER]);
        remix(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0], 6, &mut stereo, 2);
        assert_eq!(stereo, [HALF_POWER, 0.0]);
        remix(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0], 8, &mut stereo, 2);
        assert_eq!(stereo, [0.0, HALF_POWER]);
        // Four channels are front and back pairs: no centre.
        remix(&[0.0, 0.0, 1.0, 0.0], 4, &mut stereo, 2);
        assert_eq!(stereo, [HALF_POWER, 0.0]);
    }
}
