//! Media Foundation catalog of video devices: webcams and capture cards
//! (ADR-0108).
//!
//! [`MediaFoundationVideoDevices::devices`] lists the video capture
//! sources with `MFEnumDeviceSources` and reads two attributes of each
//! activation object, the friendly name and the symbolic link (the stable
//! id). No device is activated, so the list can be polled.
//!
//! [`MediaFoundationVideoDevices::modes`] has to activate the device's
//! media source: Media Foundation lists media types nowhere else. It reads
//! the native media types of every stream, then shuts the source down. No
//! stream is selected or started, but Windows may still count the
//! activation as camera access in its privacy settings.
//!
//! Device names and symbolic links are never logged or put in errors.

use std::ptr;

use openrecord_application::ports::video_devices::{
    DevicePixelFormat, VideoDeviceCatalog, VideoDeviceError, VideoDeviceId, VideoDeviceInfo,
    VideoDeviceMode,
};
use openrecord_media_core::FrameRate;
use windows::core::{BOOL, GUID, HRESULT, PWSTR};
use windows::Win32::Foundation::{
    ERROR_DEVICE_NOT_CONNECTED, ERROR_DEVICE_REMOVED, ERROR_FILE_NOT_FOUND, E_ACCESSDENIED,
};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFStreamDescriptor,
    MFCreateAttributes, MFEnumDeviceSources, MFMediaType_Video, MFShutdown, MFStartup,
    MFSTARTUP_LITE, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
    MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_VERSION,
};
use windows::Win32::System::Com::{
    CoDecrementMTAUsage, CoIncrementMTAUsage, CoTaskMemFree, CO_MTA_USAGE_COOKIE,
};

/// Backend identifier.
pub(super) const BACKEND: &str = "media-foundation";

/// Tail shared by every FOURCC-based Media Foundation subtype:
/// `XXXXXXXX-0000-0010-8000-00AA00389B71`.
const FOURCC_BASE_DATA2: u16 = 0x0000;
const FOURCC_BASE_DATA3: u16 = 0x0010;
const FOURCC_BASE_DATA4: [u8; 8] = [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71];

/// Video devices through Media Foundation.
#[derive(Debug, Default, Clone, Copy)]
pub struct MediaFoundationVideoDevices;

impl MediaFoundationVideoDevices {
    /// A catalog. Media Foundation is started for each call and shut down
    /// after it.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl VideoDeviceCatalog for MediaFoundationVideoDevices {
    fn backend_id(&self) -> &'static str {
        BACKEND
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        let _runtime = MfRuntime::acquire()?;
        let sources = DeviceSources::enumerate()?;
        let mut devices = Vec::with_capacity(sources.as_slice().len());
        for activate in sources.as_slice().iter().flatten() {
            let Some(id) = read_string(
                activate,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
            ) else {
                continue;
            };
            let name =
                read_string(activate, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME).unwrap_or_default();
            devices.push(VideoDeviceInfo {
                id: VideoDeviceId(id),
                name,
            });
        }
        Ok(devices)
    }

    fn modes(&self, id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        let _runtime = MfRuntime::acquire()?;
        let sources = DeviceSources::enumerate()?;
        let activate = sources
            .as_slice()
            .iter()
            .flatten()
            .find(|activate| {
                read_string(
                    activate,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                )
                .is_some_and(|link| link.eq_ignore_ascii_case(id.as_str()))
            })
            .ok_or(VideoDeviceError::NotFound)?;
        // SAFETY: a valid activation object from `MFEnumDeviceSources`;
        // the source it creates is shut down below.
        let source: IMFMediaSource = unsafe { activate.ActivateObject() }
            .map_err(|error| device_error("activating the device", error.code()))?;
        let modes = read_modes(&source);
        // SAFETY: the source created above, shut down once; the activation
        // object releases what it holds for it. Failures leave nothing to
        // undo.
        unsafe {
            let _ = source.Shutdown();
            let _ = activate.ShutdownObject();
        }
        modes
    }
}

/// The native modes of every stream of `source`, without duplicates, in
/// the source's order.
fn read_modes(source: &IMFMediaSource) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
    // SAFETY: a live media source; the descriptor is only read.
    let presentation = unsafe { source.CreatePresentationDescriptor() }
        .map_err(|error| device_error("reading the presentation descriptor", error.code()))?;
    // SAFETY: as above.
    let streams = unsafe { presentation.GetStreamDescriptorCount() }
        .map_err(|error| device_error("counting the streams", error.code()))?;
    let mut modes = Vec::new();
    for index in 0..streams {
        let mut selected = BOOL::default();
        let mut stream: Option<IMFStreamDescriptor> = None;
        // SAFETY: `index` is below the count; both out pointers point to
        // locals that outlive the call.
        unsafe {
            presentation.GetStreamDescriptorByIndex(index, &raw mut selected, &raw mut stream)
        }
        .map_err(|error| device_error("reading a stream", error.code()))?;
        let Some(stream) = stream else {
            continue;
        };
        // SAFETY: a live stream descriptor; the handler is only read.
        let handler = unsafe { stream.GetMediaTypeHandler() }
            .map_err(|error| device_error("reading the media types", error.code()))?;
        // SAFETY: as above.
        let count = unsafe { handler.GetMediaTypeCount() }
            .map_err(|error| device_error("counting the media types", error.code()))?;
        for type_index in 0..count {
            // SAFETY: `type_index` is below the count.
            let Ok(media_type) = (unsafe { handler.GetMediaTypeByIndex(type_index) }) else {
                continue;
            };
            if let Some(mode) = mode_of(&media_type) {
                if !modes.contains(&mode) {
                    modes.push(mode);
                }
            }
        }
    }
    Ok(modes)
}

/// The mode a video media type describes, or `None` for another major
/// type, a subtype that is not a FOURCC, or a missing size or rate.
pub(super) fn mode_of(media_type: &IMFMediaType) -> Option<VideoDeviceMode> {
    // SAFETY: reads of attributes of a live media type, with valid keys.
    let (major, subtype, size, rate) = unsafe {
        (
            media_type.GetGUID(&MF_MT_MAJOR_TYPE).ok()?,
            media_type.GetGUID(&MF_MT_SUBTYPE).ok()?,
            media_type.GetUINT64(&MF_MT_FRAME_SIZE).ok()?,
            media_type.GetUINT64(&MF_MT_FRAME_RATE).ok()?,
        )
    };
    if major != MFMediaType_Video {
        return None;
    }
    let (width, height) = unpack_pair(size);
    let (num, den) = unpack_pair(rate);
    let mode = VideoDeviceMode {
        width,
        height,
        frame_rate: FrameRate { num, den },
        format: format_from_subtype(subtype)?,
    };
    mode.is_valid().then_some(mode)
}

/// The two 32-bit halves Media Foundation packs into one attribute, high
/// first: width and height, or numerator and denominator.
fn unpack_pair(packed: u64) -> (u32, u32) {
    let high = u32::try_from(packed >> 32).unwrap_or(0);
    let low = u32::try_from(packed & 0xFFFF_FFFF).unwrap_or(0);
    (high, low)
}

/// The pixel format of a FOURCC-based video subtype, or `None` for a
/// subtype built otherwise.
fn format_from_subtype(subtype: GUID) -> Option<DevicePixelFormat> {
    let fourcc_based = subtype.data2 == FOURCC_BASE_DATA2
        && subtype.data3 == FOURCC_BASE_DATA3
        && subtype.data4 == FOURCC_BASE_DATA4;
    fourcc_based.then(|| format_from_fourcc(subtype.data1))
}

/// The pixel format of a FOURCC (or a Direct3D format number, as the RGB
/// subtypes use).
fn format_from_fourcc(code: u32) -> DevicePixelFormat {
    const fn fourcc(text: [u8; 4]) -> u32 {
        u32::from_le_bytes(text)
    }
    // Direct3D format numbers of the RGB subtypes.
    const D3DFMT_R8G8B8: u32 = 20;
    const D3DFMT_A8R8G8B8: u32 = 21;
    const D3DFMT_X8R8G8B8: u32 = 22;
    match code {
        c if c == fourcc(*b"NV12") => DevicePixelFormat::Nv12,
        c if c == fourcc(*b"YUY2") || c == fourcc(*b"YUYV") => DevicePixelFormat::Yuy2,
        c if c == fourcc(*b"UYVY") => DevicePixelFormat::Uyvy,
        c if c == fourcc(*b"I420") || c == fourcc(*b"IYUV") => DevicePixelFormat::I420,
        c if c == fourcc(*b"P010") => DevicePixelFormat::P010,
        c if c == fourcc(*b"MJPG") => DevicePixelFormat::Mjpeg,
        c if c == fourcc(*b"H264") => DevicePixelFormat::H264,
        D3DFMT_X8R8G8B8 | D3DFMT_A8R8G8B8 => DevicePixelFormat::Rgb32,
        D3DFMT_R8G8B8 => DevicePixelFormat::Rgb24,
        other => DevicePixelFormat::Other(other),
    }
}

/// The port error for a failed Media Foundation call.
pub(super) fn device_error(action: &str, code: HRESULT) -> VideoDeviceError {
    if code == E_ACCESSDENIED {
        return VideoDeviceError::AccessDenied;
    }
    if code == MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED {
        return VideoDeviceError::Busy;
    }
    let gone = [
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
        ERROR_DEVICE_REMOVED.to_hresult(),
        ERROR_DEVICE_NOT_CONNECTED.to_hresult(),
        ERROR_FILE_NOT_FOUND.to_hresult(),
    ];
    if gone.contains(&code) {
        return VideoDeviceError::NotFound;
    }
    VideoDeviceError::Backend {
        backend: BACKEND,
        // The HRESULT bits, printed as the unsigned code Windows documents.
        message: format!(
            "{action} failed with HRESULT {:#010x}",
            code.0.cast_unsigned()
        ),
    }
}

/// Read a string attribute, or `None` when it is missing.
pub(super) fn read_string(attributes: &IMFAttributes, key: &GUID) -> Option<String> {
    let mut value = PWSTR::null();
    let mut length = 0_u32;
    // SAFETY: both out pointers point to locals; on success `value` is a
    // CoTaskMem string of `length` UTF-16 units, freed below.
    unsafe { attributes.GetAllocatedString(key, &raw mut value, &raw mut length) }.ok()?;
    if value.is_null() {
        return None;
    }
    // SAFETY: `value` holds `length` units, as the call reported.
    let units = unsafe { std::slice::from_raw_parts(value.0, length as usize) };
    let text = String::from_utf16_lossy(units);
    // SAFETY: the string the call allocated, freed once.
    unsafe { CoTaskMemFree(Some(value.0.cast_const().cast())) };
    Some(text)
}

/// The array of activation objects `MFEnumDeviceSources` returns, released
/// on drop.
pub(super) struct DeviceSources {
    items: *mut Option<IMFActivate>,
    count: u32,
}

impl DeviceSources {
    /// Every video capture source.
    pub(super) fn enumerate() -> Result<Self, VideoDeviceError> {
        let mut attributes: Option<IMFAttributes> = None;
        // SAFETY: the out pointer points to a local.
        unsafe { MFCreateAttributes(&raw mut attributes, 1) }
            .map_err(|error| device_error("creating attributes", error.code()))?;
        let attributes =
            attributes.ok_or_else(|| device_error("creating attributes", HRESULT(0)))?;
        // SAFETY: valid keys and values on a live attribute store.
        unsafe {
            attributes.SetGUID(
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
            )
        }
        .map_err(|error| device_error("filtering video sources", error.code()))?;
        let mut items: *mut Option<IMFActivate> = ptr::null_mut();
        let mut count = 0_u32;
        // SAFETY: both out pointers point to locals; the array is owned by
        // the returned value and released in its drop.
        unsafe { MFEnumDeviceSources(&attributes, &raw mut items, &raw mut count) }
            .map_err(|error| device_error("listing video devices", error.code()))?;
        Ok(Self { items, count })
    }

    pub(super) fn as_slice(&self) -> &[Option<IMFActivate>] {
        if self.items.is_null() {
            return &[];
        }
        // SAFETY: `MFEnumDeviceSources` returned `count` initialised
        // entries at `items`, alive until drop.
        unsafe { std::slice::from_raw_parts(self.items, self.count as usize) }
    }
}

impl Drop for DeviceSources {
    fn drop(&mut self) {
        if self.items.is_null() {
            return;
        }
        for index in 0..self.count as usize {
            // SAFETY: each entry is initialised and dropped once, which
            // releases its reference.
            unsafe { ptr::drop_in_place(self.items.add(index)) };
        }
        // SAFETY: the CoTaskMem array `MFEnumDeviceSources` allocated,
        // freed once after its entries were released.
        unsafe { CoTaskMemFree(Some(self.items.cast_const().cast())) };
    }
}

/// A share of Media Foundation and of the process MTA, released on drop.
pub(super) struct MfRuntime {
    cookie: CO_MTA_USAGE_COOKIE,
}

impl MfRuntime {
    pub(super) fn acquire() -> Result<Self, VideoDeviceError> {
        // SAFETY: no arguments; balanced by `CoDecrementMTAUsage` in drop.
        let cookie = unsafe { CoIncrementMTAUsage() }
            .map_err(|error| device_error("joining the COM MTA", error.code()))?;
        // SAFETY: the SDK version constant and the lite flag (no sockets);
        // balanced by `MFShutdown` in drop.
        if let Err(error) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) } {
            // SAFETY: the cookie just returned, released once.
            let _ = unsafe { CoDecrementMTAUsage(cookie) };
            return Err(device_error("starting Media Foundation", error.code()));
        }
        Ok(Self { cookie })
    }
}

impl Drop for MfRuntime {
    fn drop(&mut self) {
        // SAFETY: balances the successful `MFStartup` of `acquire`.
        let _ = unsafe { MFShutdown() };
        // SAFETY: the cookie of `acquire`, released once.
        let _ = unsafe { CoDecrementMTAUsage(self.cookie) };
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Media::MediaFoundation::{
        MFVideoFormat_ARGB32, MFVideoFormat_H264, MFVideoFormat_I420, MFVideoFormat_IYUV,
        MFVideoFormat_MJPG, MFVideoFormat_NV12, MFVideoFormat_P010, MFVideoFormat_RGB24,
        MFVideoFormat_RGB32, MFVideoFormat_UYVY, MFVideoFormat_YUY2, MFVideoFormat_YV12,
    };

    use super::*;

    #[test]
    fn media_foundation_subtypes_map_to_device_formats() {
        let cases = [
            (MFVideoFormat_NV12, DevicePixelFormat::Nv12),
            (MFVideoFormat_YUY2, DevicePixelFormat::Yuy2),
            (MFVideoFormat_UYVY, DevicePixelFormat::Uyvy),
            (MFVideoFormat_I420, DevicePixelFormat::I420),
            (MFVideoFormat_IYUV, DevicePixelFormat::I420),
            (MFVideoFormat_P010, DevicePixelFormat::P010),
            (MFVideoFormat_RGB32, DevicePixelFormat::Rgb32),
            (MFVideoFormat_ARGB32, DevicePixelFormat::Rgb32),
            (MFVideoFormat_RGB24, DevicePixelFormat::Rgb24),
            (MFVideoFormat_MJPG, DevicePixelFormat::Mjpeg),
            (MFVideoFormat_H264, DevicePixelFormat::H264),
        ];
        for (subtype, format) in cases {
            assert_eq!(format_from_subtype(subtype), Some(format), "{subtype:?}");
        }
        assert_eq!(
            format_from_subtype(MFVideoFormat_YV12),
            Some(DevicePixelFormat::Other(MFVideoFormat_YV12.data1))
        );
    }

    #[test]
    fn subtypes_outside_the_fourcc_family_are_skipped() {
        // Any GUID without the FOURCC tail, such as an attribute key.
        assert_eq!(format_from_subtype(MF_MT_SUBTYPE), None);
        assert_eq!(format_from_subtype(GUID::zeroed()), None);
    }

    #[test]
    fn packed_attributes_put_the_first_value_high() {
        assert_eq!(unpack_pair((0x780_u64 << 32) | 0x438), (1920, 1080));
        assert_eq!(unpack_pair((0x7530_u64 << 32) | 0x3E9), (30_000, 1_001));
        assert_eq!(unpack_pair(0), (0, 0));
    }

    #[test]
    fn failures_map_to_port_errors_without_user_content() {
        assert_eq!(
            device_error("activating the device", E_ACCESSDENIED),
            VideoDeviceError::AccessDenied
        );
        assert_eq!(
            device_error(
                "activating the device",
                MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED
            ),
            VideoDeviceError::Busy
        );
        for gone in [
            MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
            ERROR_DEVICE_REMOVED.to_hresult(),
            ERROR_FILE_NOT_FOUND.to_hresult(),
        ] {
            assert_eq!(device_error("x", gone), VideoDeviceError::NotFound);
        }
        let other = device_error(
            "listing video devices",
            HRESULT(0x8000_4005_u32.cast_signed()),
        );
        assert_eq!(
            other.to_string(),
            "media-foundation failed: listing video devices failed with HRESULT 0x80004005"
        );
    }

    #[test]
    fn the_catalog_names_its_backend() {
        assert_eq!(
            MediaFoundationVideoDevices::new().backend_id(),
            "media-foundation"
        );
    }
}
