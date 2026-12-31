//! Endpoint enumeration through the MMDevice API. Read-only: properties
//! are opened with `STGM_READ`, nothing is activated.

use ::windows::core::{Interface, PCWSTR, PWSTR};
use ::windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use ::windows::Win32::Foundation::PROPERTYKEY;
use ::windows::Win32::Media::Audio::{
    eAll, eCapture, eCommunications, eConsole, eRender, EDataFlow, ERole, IMMDevice,
    IMMDeviceEnumerator, IMMEndpoint, MMDeviceEnumerator, PKEY_AudioEngine_DeviceFormat,
    DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED, DEVICE_STATE_UNPLUGGED,
};
use ::windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use ::windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use ::windows::Win32::System::Variant::{VT_BLOB, VT_CLSID, VT_LPWSTR};
use ::windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use openrecord_application::ports::audio::{
    AudioDeviceError, AudioEndpointId, AudioEndpointInfo, AudioFlow, EndpointState, StreamMode,
};

use super::backend_error;
use crate::format::parse_wave_format;

/// A new device enumerator. Call inside the MTA.
pub(crate) fn create_enumerator() -> Result<IMMDeviceEnumerator, AudioDeviceError> {
    // SAFETY: well-known CLSID, no aggregation; the MTA is joined by the
    // caller.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
        .map_err(|e| backend_error("create the device enumerator", &e))
}

/// Every render and capture endpoint that is active, disabled or
/// unplugged (endpoints no longer present are left out).
pub(crate) fn list() -> Result<Vec<AudioEndpointInfo>, AudioDeviceError> {
    let enumerator = create_enumerator()?;
    let default = |flow: EDataFlow, role: ERole| -> Option<String> {
        // SAFETY: valid enumerator; fails when there is no default.
        let device = unsafe { enumerator.GetDefaultAudioEndpoint(flow, role) }.ok()?;
        device_id(&device).ok()
    };
    let defaults = [
        (
            AudioFlow::Render,
            default(eRender, eConsole),
            default(eRender, eCommunications),
        ),
        (
            AudioFlow::Capture,
            default(eCapture, eConsole),
            default(eCapture, eCommunications),
        ),
    ];
    let mask =
        DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_DISABLED.0 | DEVICE_STATE_UNPLUGGED.0);
    // SAFETY: valid enumerator and state mask.
    let collection = unsafe { enumerator.EnumAudioEndpoints(eAll, mask) }
        .map_err(|e| backend_error("enumerate endpoints", &e))?;
    // SAFETY: valid collection.
    let count =
        unsafe { collection.GetCount() }.map_err(|e| backend_error("count endpoints", &e))?;
    let mut endpoints = Vec::with_capacity(count as usize);
    for index in 0..count {
        // SAFETY: `index < count`.
        let Ok(device) = (unsafe { collection.Item(index) }) else {
            continue;
        };
        // An endpoint that vanishes while being listed is skipped.
        let Ok(info) = describe(&device, &defaults) else {
            continue;
        };
        endpoints.push(info);
    }
    Ok(endpoints)
}

fn describe(
    device: &IMMDevice,
    defaults: &[(AudioFlow, Option<String>, Option<String>); 2],
) -> Result<AudioEndpointInfo, AudioDeviceError> {
    let id = device_id(device)?;
    let flow = device_flow(device)?;
    let state = device_state(device)?;
    // SAFETY: valid device; read-only access.
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }
        .map_err(|e| backend_error("open the endpoint properties", &e))?;
    let name = read_property(&store, &PKEY_Device_FriendlyName)
        .and_then(|value| value.string())
        .unwrap_or_else(|| id.clone());
    let device_format = read_property(&store, &PKEY_AudioEngine_DeviceFormat)
        .and_then(|value| value.blob())
        .and_then(|bytes| parse_wave_format(&bytes).ok())
        .map(|format| format.device_format());
    let (is_default_console, is_default_communications) = defaults
        .iter()
        .find(|(f, _, _)| *f == flow)
        .map_or((false, false), |(_, console, communications)| {
            (
                console.as_deref() == Some(id.as_str()),
                communications.as_deref() == Some(id.as_str()),
            )
        });
    Ok(AudioEndpointInfo {
        id: AudioEndpointId::new(id),
        name,
        flow,
        state,
        is_default_console,
        is_default_communications,
        device_format,
    })
}

/// The endpoint id string of `device`.
pub(crate) fn device_id(device: &IMMDevice) -> Result<String, AudioDeviceError> {
    // SAFETY: valid device; the returned string is freed below.
    let raw: PWSTR =
        unsafe { device.GetId() }.map_err(|e| backend_error("read the endpoint id", &e))?;
    // SAFETY: `GetId` returns a NUL-terminated string.
    let id = unsafe { raw.to_string() };
    // SAFETY: allocated by COM for the caller, freed exactly once.
    unsafe { CoTaskMemFree(Some(raw.0.cast_const().cast())) };
    id.map_err(|_| AudioDeviceError::Backend {
        backend: super::BACKEND_ID,
        message: "endpoint id is not valid UTF-16".into(),
    })
}

/// Direction of `device`.
pub(crate) fn device_flow(device: &IMMDevice) -> Result<AudioFlow, AudioDeviceError> {
    let endpoint: IMMEndpoint = device
        .cast()
        .map_err(|e| backend_error("query IMMEndpoint", &e))?;
    // SAFETY: valid endpoint interface.
    let flow =
        unsafe { endpoint.GetDataFlow() }.map_err(|e| backend_error("read the data flow", &e))?;
    if flow == eRender {
        Ok(AudioFlow::Render)
    } else if flow == eCapture {
        Ok(AudioFlow::Capture)
    } else {
        Err(AudioDeviceError::Backend {
            backend: super::BACKEND_ID,
            message: format!("unexpected data flow {}", flow.0),
        })
    }
}

/// State of `device`.
pub(crate) fn device_state(device: &IMMDevice) -> Result<EndpointState, AudioDeviceError> {
    // SAFETY: valid device.
    let state =
        unsafe { device.GetState() }.map_err(|e| backend_error("read the endpoint state", &e))?;
    Ok(endpoint_state(state))
}

pub(crate) fn endpoint_state(state: DEVICE_STATE) -> EndpointState {
    match state {
        DEVICE_STATE_ACTIVE => EndpointState::Active,
        DEVICE_STATE_DISABLED => EndpointState::Disabled,
        DEVICE_STATE_UNPLUGGED => EndpointState::Unplugged,
        _ => EndpointState::NotPresent,
    }
}

/// Look up `id` and check it suits `mode` and is active, before anything
/// is activated on it.
pub(crate) fn open_device(
    enumerator: &IMMDeviceEnumerator,
    id: &AudioEndpointId,
    mode: StreamMode,
) -> Result<IMMDevice, AudioDeviceError> {
    let wide: Vec<u16> = id
        .as_str()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated and outlives the call.
    let device = unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) }
        .map_err(|e| backend_error("find the endpoint", &e))?;
    let flow = device_flow(&device)?;
    if flow != mode.flow() {
        return Err(AudioDeviceError::WrongFlow {
            expected: mode.flow(),
            actual: flow,
        });
    }
    let state = device_state(&device)?;
    if state != EndpointState::Active {
        return Err(AudioDeviceError::NotActive(state));
    }
    Ok(device)
}

/// A property value. The variant clears itself when dropped, which frees
/// its string or its blob once: nothing here clears it a second time.
pub(super) struct PropertyValue(PROPVARIANT);

impl PropertyValue {
    fn vt(&self) -> u16 {
        // SAFETY: every PROPVARIANT starts with its type tag.
        unsafe { self.0.Anonymous.Anonymous.vt.0 }
    }

    fn string(&self) -> Option<String> {
        if self.vt() != VT_LPWSTR.0 {
            return None;
        }
        // SAFETY: the tag says the union holds a NUL-terminated wide
        // string owned by the variant.
        unsafe { self.0.Anonymous.Anonymous.Anonymous.pwszVal.to_string() }.ok()
    }

    /// A `VT_CLSID` value as a `u128` in the `GUID::from_u128` layout.
    pub(super) fn guid(&self) -> Option<u128> {
        if self.vt() != VT_CLSID.0 {
            return None;
        }
        // SAFETY: the tag says the union holds a GUID pointer owned by the
        // variant.
        let pointer = unsafe { self.0.Anonymous.Anonymous.Anonymous.puuid };
        if pointer.is_null() {
            return None;
        }
        // SAFETY: non-null and valid while the variant lives; the GUID is
        // copied out.
        Some(unsafe { pointer.read_unaligned() }.to_u128())
    }

    fn blob(&self) -> Option<Vec<u8>> {
        if self.vt() != VT_BLOB.0 {
            return None;
        }
        // SAFETY: the tag says the union holds a BLOB owned by the variant.
        let blob = unsafe { self.0.Anonymous.Anonymous.Anonymous.blob };
        if blob.pBlobData.is_null() {
            return None;
        }
        // SAFETY: the BLOB points to `cbSize` readable bytes while the
        // variant lives; they are copied out.
        let bytes = unsafe { std::slice::from_raw_parts(blob.pBlobData, blob.cbSize as usize) };
        Some(bytes.to_vec())
    }
}

pub(super) fn read_property(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<PropertyValue> {
    // SAFETY: valid store and key.
    unsafe { store.GetValue(key) }.ok().map(PropertyValue)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A value that owns memory is freed by the variant alone. Freed
    /// twice, it would end the test process with a heap corruption.
    #[test]
    fn a_property_value_frees_what_it_owns_once() {
        for _ in 0..1_000 {
            let value = PropertyValue(PROPVARIANT::from("Studio Mic"));
            // A string of COM's, not the wide string of a device's name.
            assert_ne!(value.vt(), 0);
            assert_eq!(value.string(), None);
            assert_eq!(value.blob(), None);
            drop(value);
        }
    }
}
