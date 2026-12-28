//! Endpoints and processes, listed (macOS).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use objc2_core_audio::{
    kAudioDevicePropertyBufferFrameSize, kAudioDevicePropertyBufferFrameSizeRange,
    kAudioDevicePropertyDeviceUID, kAudioDevicePropertyIsHidden,
    kAudioDevicePropertyNominalSampleRate, kAudioDevicePropertyRelatedDevices,
    kAudioDevicePropertyStreamConfiguration, kAudioHardwarePropertyDefaultInputDevice,
    kAudioHardwarePropertyDefaultOutputDevice, kAudioHardwarePropertyDevices,
    kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyName,
    kAudioProcessPropertyIsRunningOutput, kAudioProcessPropertyPID, AudioObjectID,
};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioEndpointInfo, AudioFlow, BufferSizeRange, DeviceFormat,
    EndpointDetails, EndpointState, PhysicalDeviceId, SampleEncoding,
};

use super::property::{get, global, list, scoped, string, Status, SYSTEM};
use super::tap::AGGREGATE_PREFIX;
use crate::format::default_channel_mask;
use crate::mac_audio::{endpoint_id, parse_endpoint, AudioProcess};

const FLOWS: [AudioFlow; 2] = [AudioFlow::Render, AudioFlow::Capture];

/// The channels of each buffer an I/O procedure gets for one direction of
/// a device, from the `AudioBufferList` of its stream configuration read
/// as 64-bit words: a count, then for each buffer its channels, its size
/// and a pointer.
fn buffer_channels(words: &[u64]) -> Vec<u32> {
    let low = |word: u64| u32::try_from(word & u64::from(u32::MAX)).unwrap_or(0);
    let count = words.first().map_or(0, |word| low(*word)) as usize;
    words
        .get(1..)
        .unwrap_or_default()
        .as_chunks::<2>()
        .0
        .iter()
        .take(count)
        .map(|buffer| low(buffer[0]))
        .collect()
}

/// The channels of one direction of a device, 0 when it has none.
pub fn channels(device: AudioObjectID, flow: AudioFlow) -> Result<u16, Status> {
    let words: Vec<u64> = list(
        device,
        scoped(kAudioDevicePropertyStreamConfiguration, flow),
    )?;
    Ok(u16::try_from(buffer_channels(&words).iter().sum::<u32>()).unwrap_or(u16::MAX))
}

/// The rate a device runs at.
pub fn sample_rate(device: AudioObjectID) -> Result<u32, Status> {
    let rate: f64 = get(device, global(kAudioDevicePropertyNominalSampleRate))?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    Ok(rate.round() as u32)
}

pub fn uid(device: AudioObjectID) -> Result<String, Status> {
    Ok(string(device, global(kAudioDevicePropertyDeviceUID))?.to_string())
}

/// The devices a user may choose, with their identifiers. Left out: the
/// hidden ones and those this application makes to read taps.
fn devices() -> Result<Vec<(AudioObjectID, String)>, Status> {
    let all: Vec<AudioObjectID> = list(SYSTEM, global(kAudioHardwarePropertyDevices))?;
    Ok(all
        .into_iter()
        // A device can go away between the two calls.
        .filter_map(|device| Some((device, uid(device).ok()?)))
        .filter(|(device, uid)| {
            !uid.starts_with(AGGREGATE_PREFIX)
                && get::<u32>(*device, global(kAudioDevicePropertyIsHidden)).unwrap_or(0) == 0
        })
        .collect())
}

/// The default device of a direction.
pub fn default_device(flow: AudioFlow) -> Option<AudioObjectID> {
    let selector = match flow {
        AudioFlow::Render => kAudioHardwarePropertyDefaultOutputDevice,
        AudioFlow::Capture => kAudioHardwarePropertyDefaultInputDevice,
    };
    get(SYSTEM, global(selector))
        .ok()
        .filter(|device: &AudioObjectID| *device != 0)
}

pub fn default_output_rate() -> Option<u32> {
    sample_rate(default_device(AudioFlow::Render)?).ok()
}

/// Every endpoint: one per direction a device has. macOS lists only what
/// is there, so all are active.
pub fn endpoints() -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
    let defaults = FLOWS.map(default_device);
    let mut found = Vec::new();
    for (device, uid) in devices().map_err(|status| status.during("list the audio devices"))? {
        let name = string(device, global(kAudioObjectPropertyName))
            .map_or_else(|_| uid.clone(), |name| name.to_string());
        for (flow, default) in FLOWS.into_iter().zip(defaults) {
            let count = channels(device, flow).unwrap_or(0);
            if count == 0 {
                continue;
            }
            let is_default = default == Some(device);
            found.push(AudioEndpointInfo {
                id: endpoint_id(&uid, flow),
                name: name.clone(),
                flow,
                state: EndpointState::Active,
                is_default_console: is_default,
                // macOS has one default for both.
                is_default_communications: is_default,
                device_format: sample_rate(device).ok().map(|sample_rate| DeviceFormat {
                    sample_rate,
                    channels: count,
                    channel_mask: default_channel_mask(count),
                    encoding: SampleEncoding::Float32,
                }),
            });
        }
    }
    Ok(found)
}

/// The device of `endpoint`, which must have the direction `flow`.
pub fn find(
    endpoint: &AudioEndpointId,
    flow: AudioFlow,
) -> Result<AudioObjectID, AudioDeviceError> {
    let (wanted, actual) = parse_endpoint(endpoint).ok_or(AudioDeviceError::NotFound)?;
    let device = devices()
        .map_err(|status| status.during("list the audio devices"))?
        .into_iter()
        .find(|(_, uid)| uid == wanted)
        .map(|(device, _)| device)
        .filter(|device| channels(*device, actual).unwrap_or(0) > 0)
        .ok_or(AudioDeviceError::NotFound)?;
    if actual == flow {
        Ok(device)
    } else {
        Err(AudioDeviceError::WrongFlow {
            expected: flow,
            actual,
        })
    }
}

/// The I/O buffer sizes a device takes, and the one it runs at.
pub fn buffer_range(device: AudioObjectID) -> Option<BufferSizeRange> {
    let [min, max]: [f64; 2] =
        get(device, global(kAudioDevicePropertyBufferFrameSizeRange)).ok()?;
    let default_frames = get(device, global(kAudioDevicePropertyBufferFrameSize)).ok()?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let range = BufferSizeRange {
        sample_rate: sample_rate(device).ok()?,
        min_frames: (min.ceil() as u32).max(1),
        max_frames: max.floor() as u32,
        step_frames: 1,
        default_frames,
    };
    range.is_well_formed().then_some(range)
}

/// What is known of an endpoint besides its description. An output has no
/// buffer range: playback runs at the device's own size.
pub fn details(id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
    let (_, flow) = parse_endpoint(id).ok_or(AudioDeviceError::NotFound)?;
    let device = find(id, flow)?;
    let mut related: Vec<String> =
        list::<AudioObjectID>(device, scoped(kAudioDevicePropertyRelatedDevices, flow))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|device| uid(device).ok())
            .chain(uid(device).ok())
            .collect();
    // The devices of one piece of hardware list each other: the first of
    // their identifiers names it, whichever is asked.
    related.sort_unstable();
    Ok(EndpointDetails {
        buffer: match flow {
            AudioFlow::Capture => buffer_range(device),
            AudioFlow::Render => None,
        },
        physical_device: related.into_iter().next().map(PhysicalDeviceId::new),
    })
}

/// The path of a process's executable.
fn executable(process_id: u32) -> Option<String> {
    let mut path = vec![0_u8; usize::try_from(libc::PROC_PIDPATHINFO_MAXSIZE).ok()?];
    // SAFETY: writes at most the length given into the buffer.
    let written = unsafe {
        libc::proc_pidpath(
            i32::try_from(process_id).ok()?,
            path.as_mut_ptr().cast(),
            u32::try_from(path.len()).ok()?,
        )
    };
    path.truncate(usize::try_from(written).ok().filter(|length| *length > 0)?);
    String::from_utf8(path).ok()
}

/// The processes that use Core Audio (macOS 14.2).
pub fn processes() -> Result<Vec<AudioProcess>, AudioDeviceError> {
    let objects: Vec<AudioObjectID> = list(SYSTEM, global(kAudioHardwarePropertyProcessObjectList))
        .map_err(|status| status.during("list the applications with sound"))?;
    Ok(objects
        .into_iter()
        .filter_map(|object| {
            let process_id =
                u32::try_from(get::<i32>(object, global(kAudioProcessPropertyPID)).ok()?).ok()?;
            Some(AudioProcess {
                object,
                process_id,
                path: executable(process_id),
                playing: get::<u32>(object, global(kAudioProcessPropertyIsRunningOutput))
                    .is_ok_and(|playing| playing != 0),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_configuration_is_read() {
        // Two buffers, of 2 and 1 channels; sizes and pointers ignored.
        let words = [2, 2 | (4096 << 32), 7, 1, 9];
        assert_eq!(buffer_channels(&words), [2, 1]);
        assert_eq!(buffer_channels(&[1, 2]), Vec::<u32>::new());
        assert_eq!(buffer_channels(&[]), Vec::<u32>::new());
    }

    #[test]
    fn this_process_has_an_executable() {
        let path = executable(std::process::id()).unwrap();
        assert!(path.starts_with('/'));
        assert_eq!(executable(u32::MAX), None);
    }
}
