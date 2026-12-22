//! Endpoint details (ADR-0113, ADR-0137): the physical device from the
//! property store and the shared-mode periods from an activated audio
//! client. Nothing is initialised or started: `Activate` creates the
//! client object, `GetMixFormat`, `GetSharedModeEnginePeriod` and
//! `GetDevicePeriod` only read, and the client is released unused.
//!
//! An endpoint that is not active, or whose client cannot report its
//! periods, still gets its physical device; only an endpoint the system
//! no longer knows is `NotFound`.

use ::windows::core::{Interface, PCWSTR};
use ::windows::Win32::Devices::FunctionDiscovery::PKEY_Device_ContainerId;
use ::windows::Win32::Media::Audio::{IAudioClient, IAudioClient3, IMMDevice, IMMDeviceEnumerator};
use ::windows::Win32::System::Com::{CLSCTX_ALL, STGM_READ};
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, BufferSizeRange, EndpointDetails, EndpointState,
};

use super::backend_error;
use super::enumerate::{create_enumerator, device_state, read_property};
use super::stream::MixFormat;
use crate::details::{
    default_period_range, physical_device_from_container, shared_mode_range, EnginePeriods,
};
use crate::format::parse_wave_format;

/// The details of endpoint `id`. Call inside the MTA.
pub(crate) fn read(id: &AudioEndpointId) -> Result<EndpointDetails, AudioDeviceError> {
    let enumerator = create_enumerator()?;
    let device = find(&enumerator, id)?;
    let state = device_state(&device)?;
    if state == EndpointState::NotPresent {
        return Err(AudioDeviceError::NotFound);
    }
    // SAFETY: valid device; read-only access.
    let physical_device = unsafe { device.OpenPropertyStore(STGM_READ) }
        .ok()
        .and_then(|store| read_property(&store, &PKEY_Device_ContainerId))
        .and_then(|value| value.guid())
        .and_then(physical_device_from_container);
    let buffer = if state == EndpointState::Active {
        buffer_range(&device)
    } else {
        None
    };
    Ok(EndpointDetails {
        buffer,
        physical_device,
    })
}

/// The endpoint `id`, in any state.
fn find(
    enumerator: &IMMDeviceEnumerator,
    id: &AudioEndpointId,
) -> Result<IMMDevice, AudioDeviceError> {
    let wide: Vec<u16> = id
        .as_str()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) }.map_err(|e| {
        match backend_error("find the endpoint", &e) {
            // An id that names nothing is not a lost stream.
            AudioDeviceError::DeviceLost => AudioDeviceError::NotFound,
            other => other,
        }
    })
}

/// The shared-mode periods of an active endpoint, at its mix format.
/// `None` when the client cannot be activated or reports nothing usable.
fn buffer_range(device: &IMMDevice) -> Option<BufferSizeRange> {
    // SAFETY: valid device, no activation parameters. The client is
    // never initialised.
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }.ok()?;
    let mix = MixFormat::get(&client).ok()?;
    let sample_rate = parse_wave_format(&mix.bytes()).ok()?.sample_rate;
    engine_range(&client, &mix, sample_rate).or_else(|| {
        let mut default_hns = 0_i64;
        // SAFETY: valid out pointer; allowed before `Initialize`.
        unsafe { client.GetDevicePeriod(Some(&raw mut default_hns), None) }.ok()?;
        default_period_range(sample_rate, default_hns)
    })
}

/// The range `IAudioClient3` reports, when the client has it.
fn engine_range(
    client: &IAudioClient,
    mix: &MixFormat,
    sample_rate: u32,
) -> Option<BufferSizeRange> {
    shared_mode_range(sample_rate, engine_periods(client, mix)?)
}

/// The engine periods `IAudioClient3` reports at `mix`, when the client
/// has it. Reads only; allowed before `Initialize`.
pub(super) fn engine_periods(client: &IAudioClient, mix: &MixFormat) -> Option<EnginePeriods> {
    let client3: IAudioClient3 = client.cast().ok()?;
    let mut periods = EnginePeriods::default();
    // SAFETY: `mix.0` is the format the engine proposed, alive for the
    // call; the out pointers are valid.
    unsafe {
        client3.GetSharedModeEnginePeriod(
            mix.0,
            &raw mut periods.default_frames,
            &raw mut periods.fundamental_frames,
            &raw mut periods.min_frames,
            &raw mut periods.max_frames,
        )
    }
    .ok()?;
    Some(periods)
}
