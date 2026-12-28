//! AVFoundation catalog of video devices: webcams and capture cards
//! (ADR-0385).
//!
//! Neither the list nor the modes open a device or need the camera
//! permission. Capture cards that speak the USB video class, virtual
//! cameras and an iPhone used as a camera come with the webcams. Device
//! names and identifiers are never logged or put in errors.

use std::ffi::CStr;

use objc2::rc::{autoreleasepool, Retained};
use objc2_av_foundation::{
    AVCaptureDevice, AVCaptureDeviceDiscoverySession, AVCaptureDeviceFormat,
    AVCaptureDevicePosition, AVCaptureDeviceType, AVCaptureDeviceTypeBuiltInWideAngleCamera,
    AVError, AVFrameRateRange, AVMediaTypeVideo,
};
use objc2_core_media::{CMTime, CMVideoFormatDescriptionGetDimensions};
use objc2_foundation::{NSArray, NSString};
use openrecord_application::ports::video_devices::{
    DevicePixelFormat, VideoDeviceCatalog, VideoDeviceError, VideoDeviceId, VideoDeviceInfo,
    VideoDeviceMode,
};
use openrecord_media_core::FrameRate;

/// Backend identifier.
pub(super) const BACKEND: &str = "avfoundation";

/// Video devices through AVFoundation.
#[derive(Debug, Default, Clone, Copy)]
pub struct AvFoundationVideoDevices;

impl AvFoundationVideoDevices {
    /// A catalog. Nothing is kept between two calls.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl VideoDeviceCatalog for AvFoundationVideoDevices {
    fn backend_id(&self) -> &'static str {
        BACKEND
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        Ok(autoreleasepool(|_| {
            connected()
                .iter()
                .map(|device| {
                    // SAFETY: reads of a live device.
                    let (id, name) = unsafe { (device.uniqueID(), device.localizedName()) };
                    VideoDeviceInfo {
                        id: VideoDeviceId(id.to_string()),
                        name: name.to_string(),
                    }
                })
                .collect()
        }))
    }

    fn modes(&self, id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        autoreleasepool(|_| {
            let device = find(id)?;
            let mut modes = Vec::new();
            for offered in offered(&device) {
                if !modes.contains(&offered.mode) {
                    modes.push(offered.mode);
                }
            }
            Ok(modes)
        })
    }
}

/// The connected device `id`.
pub(super) fn find(id: &VideoDeviceId) -> Result<Retained<AVCaptureDevice>, VideoDeviceError> {
    connected()
        .iter()
        // SAFETY: a read of a live device.
        .find(|device| unsafe { device.uniqueID() }.to_string() == id.as_str())
        .ok_or(VideoDeviceError::NotFound)
}

/// The cameras and capture cards connected now.
fn connected() -> Retained<NSArray<AVCaptureDevice>> {
    // SAFETY: a constant string of AVFoundation.
    let built_in = unsafe { AVCaptureDeviceTypeBuiltInWideAngleCamera };
    let mut kinds: Vec<&AVCaptureDeviceType> = vec![built_in];
    kinds.extend(external_type());
    // SAFETY: device types and a media type the call accepts.
    unsafe {
        AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &NSArray::from_slice(&kinds),
            AVMediaTypeVideo,
            AVCaptureDevicePosition::Unspecified,
        )
        .devices()
    }
}

/// The type of the devices plugged in. macOS 14 renamed it: linked by its
/// new name, the app would not start on macOS 13, so the name the system has
/// is looked up.
fn external_type() -> Option<&'static AVCaptureDeviceType> {
    [
        c"AVCaptureDeviceTypeExternal",
        c"AVCaptureDeviceTypeExternalUnknown",
    ]
    .into_iter()
    .find_map(constant)
}

/// The constant string `name` of a loaded framework.
fn constant(name: &CStr) -> Option<&'static NSString> {
    // SAFETY: a null-ended name, looked up among what is loaded.
    let symbol =
        unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) }.cast::<*const NSString>();
    // SAFETY: the address of a constant pointer to a string that is never
    // released; both are checked for null.
    unsafe { symbol.as_ref().and_then(|string| string.as_ref()) }
}

/// A mode of a device and what AVFoundation calls it.
pub(super) struct Offered {
    pub mode: VideoDeviceMode,
    pub format: Retained<AVCaptureDeviceFormat>,
    /// The time of one frame, exactly as the device gives it.
    pub frame: CMTime,
}

/// The modes of `device`, in its order: each format at the fastest rate of
/// each of its ranges, and at 30 frames a second inside a wider one.
pub(super) fn offered(device: &AVCaptureDevice) -> Vec<Offered> {
    let mut offered = Vec::new();
    // SAFETY: reads of a live device and of its formats.
    for format in unsafe { device.formats() } {
        // SAFETY: as above; the description of a video device's format is
        // a video one.
        let (code, size, ranges) = unsafe {
            let description = format.formatDescription();
            (
                description.media_sub_type(),
                CMVideoFormatDescriptionGetDimensions(&description),
                format.videoSupportedFrameRateRanges(),
            )
        };
        let (Ok(width), Ok(height)) = (u32::try_from(size.width), u32::try_from(size.height))
        else {
            continue;
        };
        for frame in ranges.iter().flat_map(|range| frame_times(&range)) {
            let mode = VideoDeviceMode {
                width,
                height,
                frame_rate: rate_of(frame.value, frame.timescale),
                format: format_from_code(code),
            };
            if mode.is_valid() {
                offered.push(Offered {
                    mode,
                    format: format.clone(),
                    frame,
                });
            }
        }
    }
    offered
}

/// The frame times offered of a range.
fn frame_times(range: &AVFrameRateRange) -> Vec<CMTime> {
    // SAFETY: reads of a live range; plain values for the time.
    let (fastest, least, most, thirtieth) = unsafe {
        (
            range.minFrameDuration(),
            range.minFrameRate(),
            range.maxFrameRate(),
            CMTime::new(1, 30),
        )
    };
    if least < 29.9 && most > 30.1 {
        vec![fastest, thirtieth]
    } else {
        vec![fastest]
    }
}

/// The rate of frames that last `value / timescale` seconds. Devices count
/// in 100 ns or in microseconds, which no usual rate is a whole number of:
/// one that close to a usual rate is that rate.
fn rate_of(value: i64, timescale: i32) -> FrameRate {
    const NONE: FrameRate = FrameRate { num: 0, den: 0 };
    let (Ok(value), Ok(timescale)) = (u64::try_from(value), u64::try_from(timescale)) else {
        return NONE;
    };
    if value == 0 || timescale == 0 {
        return NONE;
    }
    // rate = timescale / value, within 1/4000 of num / den.
    let close = |num: u64, den: u64| {
        let (given, usual) = (timescale * den, num * value);
        given.abs_diff(usual) * 4_000 <= usual
    };
    for whole in [
        5_u32, 10, 15, 20, 24, 25, 30, 48, 50, 60, 90, 100, 120, 144, 240,
    ] {
        if close(u64::from(whole), 1) {
            return FrameRate { num: whole, den: 1 };
        }
        if close(u64::from(whole) * 1_000, 1_001) {
            return FrameRate {
                num: whole * 1_000,
                den: 1_001,
            };
        }
    }
    let (mut a, mut b) = (timescale, value);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    match (u32::try_from(timescale / a), u32::try_from(value / a)) {
        (Ok(num), Ok(den)) => FrameRate { num, den },
        _ => NONE,
    }
}

/// The pixel format of a Core Media code.
fn format_from_code(code: u32) -> DevicePixelFormat {
    /// `k24RGB`: the numbers of the RGB formats are their depth.
    const RGB_24: u32 = 24;
    match &code.to_be_bytes() {
        // Two planes, video or full range.
        b"420v" | b"420f" => DevicePixelFormat::Nv12,
        b"yuvs" | b"yuvf" => DevicePixelFormat::Yuy2,
        b"2vuy" => DevicePixelFormat::Uyvy,
        b"y420" | b"f420" => DevicePixelFormat::I420,
        b"x420" | b"xf20" => DevicePixelFormat::P010,
        b"BGRA" => DevicePixelFormat::Rgb32,
        b"dmb1" | b"mjpg" | b"jpeg" | b"mjpa" | b"mjpb" => DevicePixelFormat::Mjpeg,
        b"avc1" => DevicePixelFormat::H264,
        _ if code == RGB_24 => DevicePixelFormat::Rgb24,
        _ => DevicePixelFormat::Other(code),
    }
}

/// The port error for an error of AVFoundation, by its code alone: its
/// words name the device.
pub(super) fn device_error(action: &str, code: isize) -> VideoDeviceError {
    let is = |known: AVError| known.0 == code;
    if is(AVError::ApplicationIsNotAuthorizedToUseDevice) {
        VideoDeviceError::AccessDenied
    } else if is(AVError::DeviceInUseByAnotherApplication)
        || is(AVError::DeviceLockedForConfigurationByAnotherProcess)
        || is(AVError::DeviceAlreadyUsedByAnotherSession)
    {
        VideoDeviceError::Busy
    } else if is(AVError::DeviceNotConnected) || is(AVError::DeviceWasDisconnected) {
        VideoDeviceError::NotFound
    } else {
        VideoDeviceError::Backend {
            backend: BACKEND,
            message: format!("{action} failed with error {code}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_times_of_devices_read_as_usual_rates() {
        // A webcam's 30 frames a second, in 100 ns; a capture card's 60 and
        // 59.94.
        assert_eq!(rate_of(333_333, 10_000_000), FrameRate::FPS_30);
        assert_eq!(rate_of(1_000_000, 30_000_030), FrameRate::FPS_30);
        assert_eq!(rate_of(166_667, 10_000_000), FrameRate::FPS_60);
        assert_eq!(
            rate_of(166_833, 10_000_000),
            FrameRate {
                num: 60_000,
                den: 1_001
            }
        );
        assert_eq!(
            rate_of(1_001, 24_000),
            FrameRate {
                num: 24_000,
                den: 1_001
            }
        );
        assert_eq!(rate_of(2, 15), FrameRate { num: 15, den: 2 });
        assert!(!rate_of(0, 30).is_valid());
        assert!(!rate_of(1, 0).is_valid());
        assert!(!rate_of(-1, 30).is_valid());
    }

    #[test]
    fn core_media_codes_map_to_device_formats() {
        for (code, format) in [
            (*b"420v", DevicePixelFormat::Nv12),
            (*b"420f", DevicePixelFormat::Nv12),
            (*b"yuvs", DevicePixelFormat::Yuy2),
            (*b"2vuy", DevicePixelFormat::Uyvy),
            (*b"x420", DevicePixelFormat::P010),
            (*b"BGRA", DevicePixelFormat::Rgb32),
            (*b"dmb1", DevicePixelFormat::Mjpeg),
        ] {
            assert_eq!(format_from_code(u32::from_be_bytes(code)), format);
        }
        assert_eq!(format_from_code(24), DevicePixelFormat::Rgb24);
        let other = u32::from_be_bytes(*b"v210");
        assert_eq!(format_from_code(other), DevicePixelFormat::Other(other));
    }

    #[test]
    fn failures_map_to_port_errors_without_user_content() {
        assert_eq!(device_error("x", -11852), VideoDeviceError::AccessDenied);
        assert_eq!(device_error("x", -11815), VideoDeviceError::Busy);
        assert_eq!(device_error("x", -11808), VideoDeviceError::NotFound);
        assert_eq!(
            device_error("opening the device", -11800).to_string(),
            "avfoundation failed: opening the device failed with error -11800"
        );
    }

    /// Asks the real system, whatever is plugged in: opens nothing.
    #[test]
    fn devices_are_listed_without_the_permission() {
        assert!(external_type().is_some());
        let catalog = AvFoundationVideoDevices::new();
        assert_eq!(catalog.backend_id(), "avfoundation");
        for device in catalog.devices().unwrap() {
            assert!(catalog
                .modes(&device.id)
                .unwrap()
                .iter()
                .all(VideoDeviceMode::is_valid));
        }
        assert_eq!(
            catalog.modes(&VideoDeviceId::new("nothing")),
            Err(VideoDeviceError::NotFound)
        );
    }
}
