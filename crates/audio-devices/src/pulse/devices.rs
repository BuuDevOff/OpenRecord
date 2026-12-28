//! Endpoints: the outputs ("sinks") and inputs ("sources") of the server.
//!
//! An endpoint id is the direction and the server's name of the device,
//! `sink:alsa_output.pci-0000_00_1f.3.analog-stereo`. The name comes from
//! where the device is plugged, so it survives a restart. The direction
//! is part of the id because PipeWire may give one name to an input and
//! an output.
//!
//! The monitor of an output, which carries what it plays, is not an input
//! of its own here: it is what a loopback stream of the output reads.

use std::ffi::{CStr, CString};

use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioEndpointInfo, AudioFlow, BufferSizeRange,
    EndpointDetails, EndpointState, PhysicalDeviceId,
};
use pulseaudio::protocol::port_info::{PortAvailable, PortInfo};
use pulseaudio::protocol::{
    CardInfo, CardInfoList, Command, GetCardInfo, GetSinkInfo, GetSourceInfo, ServerInfo, SinkInfo,
    SinkInfoList, SourceInfo, SourceInfoList,
};

use super::connection::{Connection, Failure};
use super::layout::device_format;

/// Prefixes of the endpoint ids.
const SINK: &str = "sink:";
const SOURCE: &str = "source:";

/// The shortest and longest period offered for an input, in frames, and
/// their step. The server takes any number of bytes and hands the sound
/// over in pieces of that size, so the limits are this program's: below,
/// a desktop server hands pieces over late; above, monitoring is useless.
const MIN_PERIOD: u32 = 128;
const MAX_PERIOD: u32 = 4096;
const PERIOD_STEP: u32 = 32;

/// The period of a stream that asks for none, in frames: the power of two
/// from 10 ms on, 512 at the usual rates. PipeWire runs its whole graph at the power of two
/// below what is asked, so 10 ms exactly would make every program of the
/// computer wake up twice as often. The engine mixes 30 ms behind the
/// clock, which leaves no room for a longer one.
pub(super) fn default_period(rate: u32) -> u32 {
    (rate / 100)
        .min(MAX_PERIOD)
        .next_power_of_two()
        .clamp(MIN_PERIOD, MAX_PERIOD)
}

/// The id of the device called `name`.
pub(super) fn endpoint_id(flow: AudioFlow, name: &CStr) -> AudioEndpointId {
    let prefix = match flow {
        AudioFlow::Render => SINK,
        AudioFlow::Capture => SOURCE,
    };
    AudioEndpointId::new(format!("{prefix}{}", name.to_string_lossy()))
}

/// The direction and name in an id this module wrote.
pub(super) fn parse_id(id: &AudioEndpointId) -> Option<(AudioFlow, CString)> {
    let (flow, name) = match id.as_str().strip_prefix(SINK) {
        Some(name) => (AudioFlow::Render, name),
        None => (AudioFlow::Capture, id.as_str().strip_prefix(SOURCE)?),
    };
    let name = CString::new(name).ok()?;
    (!name.is_empty()).then_some((flow, name))
}

/// The name in `id`, which must be an endpoint of direction `expected`.
pub(super) fn name_of(
    id: &AudioEndpointId,
    expected: AudioFlow,
) -> Result<CString, AudioDeviceError> {
    let (actual, name) = parse_id(id).ok_or(AudioDeviceError::NotFound)?;
    if actual == expected {
        Ok(name)
    } else {
        Err(AudioDeviceError::WrongFlow { expected, actual })
    }
}

/// The output called `name`.
pub(super) fn sink(connection: &mut Connection, name: CString) -> Result<SinkInfo, Failure> {
    connection.request(&Command::GetSinkInfo(GetSinkInfo {
        index: None,
        name: Some(name),
    }))
}

/// The input called `name`.
pub(super) fn source(connection: &mut Connection, name: CString) -> Result<SourceInfo, Failure> {
    connection.request(&Command::GetSourceInfo(GetSourceInfo {
        index: None,
        name: Some(name),
    }))
}

/// Whether something is plugged where the device plays or records. A
/// device without jack detection counts as active, and so does the
/// default one: the server sends sound there whatever the jack says, and
/// its monitor carries it.
fn state_of(ports: &[PortInfo], active: usize, is_default: bool) -> EndpointState {
    let unplugged = ports
        .get(active)
        .is_some_and(|port| port.available == PortAvailable::No);
    if unplugged && !is_default {
        EndpointState::Unplugged
    } else {
        EndpointState::Active
    }
}

fn shown_name(description: Option<&CString>, name: &CString) -> String {
    description
        .filter(|text| !text.is_empty())
        .unwrap_or(name)
        .to_string_lossy()
        .into_owned()
}

fn sink_endpoint(sink: &SinkInfo, server: &ServerInfo) -> AudioEndpointInfo {
    let is_default = server.default_sink_name.as_ref() == Some(&sink.name);
    AudioEndpointInfo {
        id: endpoint_id(AudioFlow::Render, &sink.name),
        name: shown_name(sink.description.as_ref(), &sink.name),
        flow: AudioFlow::Render,
        state: state_of(&sink.ports, sink.active_port, is_default),
        is_default_console: is_default,
        is_default_communications: is_default,
        device_format: device_format(sink.sample_spec, &sink.channel_map),
    }
}

fn source_endpoint(source: &SourceInfo, server: &ServerInfo) -> AudioEndpointInfo {
    let is_default = server.default_source_name.as_ref() == Some(&source.name);
    AudioEndpointInfo {
        id: endpoint_id(AudioFlow::Capture, &source.name),
        name: shown_name(source.description.as_ref(), &source.name),
        flow: AudioFlow::Capture,
        state: state_of(&source.ports, source.active_port, is_default),
        is_default_console: is_default,
        is_default_communications: is_default,
        device_format: device_format(source.sample_spec, &source.channel_map),
    }
}

fn is_monitor(source: &SourceInfo) -> bool {
    source.monitor_of_sink_index.is_some() || source.monitor_of_sink_name.is_some()
}

/// Every output and input, outputs first. Reads only: a microphone is
/// not touched.
pub(super) fn list(connection: &mut Connection) -> Result<Vec<AudioEndpointInfo>, Failure> {
    let server: ServerInfo = connection.request(&Command::GetServerInfo)?;
    let sinks: SinkInfoList = connection.request(&Command::GetSinkInfoList)?;
    let sources: SourceInfoList = connection.request(&Command::GetSourceInfoList)?;
    Ok(sinks
        .iter()
        .map(|sink| sink_endpoint(sink, &server))
        .chain(
            sources
                .iter()
                .filter(|source| !is_monitor(source))
                .map(|source| source_endpoint(source, &server)),
        )
        .collect())
}

/// The periods an input at `rate` may be asked for.
pub(super) fn periods(rate: u32) -> Option<BufferSizeRange> {
    let range = BufferSizeRange {
        sample_rate: rate,
        min_frames: MIN_PERIOD,
        max_frames: MAX_PERIOD,
        step_frames: PERIOD_STEP,
        default_frames: default_period(rate),
    };
    range.is_well_formed().then_some(range)
}

/// The periods `id` takes and the sound card it is on. A card is one
/// physical device, named after where it is plugged; a virtual device has
/// none.
pub(super) fn details(
    connection: &mut Connection,
    id: &AudioEndpointId,
) -> Result<EndpointDetails, Failure> {
    let not_found = || Failure::Server(pulseaudio::protocol::PulseError::NoEntity);
    let (flow, name) = parse_id(id).ok_or_else(not_found)?;
    let (rate, card) = match flow {
        AudioFlow::Render => {
            let sink = sink(connection, name)?;
            (sink.sample_spec.sample_rate, sink.card_index)
        }
        AudioFlow::Capture => {
            let source = source(connection, name)?;
            (source.sample_spec.sample_rate, source.card_index)
        }
    };
    let physical_device = card.and_then(|index| card_name(connection, index));
    Ok(EndpointDetails {
        buffer: periods(rate),
        physical_device,
    })
}

/// The stable name of card `index`. Some servers only answer the list.
fn card_name(connection: &mut Connection, index: u32) -> Option<PhysicalDeviceId> {
    let card = connection
        .request::<CardInfo>(&Command::GetCardInfo(GetCardInfo {
            index: Some(index),
            name: None,
        }))
        .ok()
        .or_else(|| {
            connection
                .request::<CardInfoList>(&Command::GetCardInfoList)
                .ok()?
                .into_iter()
                .find(|card| card.index == index)
        })?;
    Some(PhysicalDeviceId::new(card.name.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use pulseaudio::protocol::port_info::{PortDirection, PortType};

    use super::*;

    fn port(available: PortAvailable) -> PortInfo {
        PortInfo {
            name: c"headphones".into(),
            port_type: PortType::Headphones,
            description: None,
            dir: PortDirection::Input,
            priority: 0,
            available,
            availability_group: None,
        }
    }

    #[test]
    fn an_id_carries_the_direction_and_the_name() {
        let id = endpoint_id(AudioFlow::Render, c"card.analog");
        assert_eq!(id.as_str(), "sink:card.analog");
        assert_eq!(
            parse_id(&id),
            Some((AudioFlow::Render, c"card.analog".into()))
        );
        assert_eq!(
            name_of(&id, AudioFlow::Capture),
            Err(AudioDeviceError::WrongFlow {
                expected: AudioFlow::Capture,
                actual: AudioFlow::Render,
            })
        );
        for foreign in ["", "sink:", "card.analog", "{0.0.0.00000000}.{x}"] {
            assert_eq!(
                name_of(&AudioEndpointId::new(foreign), AudioFlow::Render),
                Err(AudioDeviceError::NotFound),
                "{foreign}"
            );
        }
    }

    #[test]
    fn an_empty_jack_is_unplugged_unless_the_server_plays_there_anyway() {
        let ports = [port(PortAvailable::No), port(PortAvailable::Unknown)];
        assert_eq!(state_of(&ports, 0, false), EndpointState::Unplugged);
        assert_eq!(state_of(&ports, 0, true), EndpointState::Active);
        assert_eq!(state_of(&ports, 1, false), EndpointState::Active);
        assert_eq!(state_of(&[], 0, false), EndpointState::Active);
    }

    #[test]
    fn the_periods_offered_hold_the_default_at_the_usual_rates() {
        for rate in [8_000, 16_000, 44_100, 48_000, 96_000, 192_000] {
            let range = periods(rate).expect("a range");
            assert!(range.check(range.default_frames).is_ok(), "{rate}");
        }
        for (rate, frames) in [(16_000, 256), (44_100, 512), (48_000, 512), (96_000, 1_024)] {
            assert_eq!(periods(rate).unwrap().default_frames, frames);
        }
        assert_eq!(periods(0), None);
    }
}
