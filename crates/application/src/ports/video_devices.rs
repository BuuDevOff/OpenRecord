//! Video device port: cameras and capture cards (ADR-0108).
//!
//! Webcams and capture cards are one device class in Media Foundation,
//! V4L2 and AVFoundation (ADR-0026), so one port lists both. Listing is
//! split in two because the two halves cost differently:
//!
//! - [`VideoDeviceCatalog::devices`] reads the devices' attributes only
//!   (name and stable id). No device is activated, so it can be polled to
//!   notice hotplug.
//! - [`VideoDeviceCatalog::modes`] reads the modes of one device. Media
//!   Foundation can only list them through the device's media source, so
//!   the backend creates that source, reads its media types and shuts it
//!   down again without starting a stream.
//!
//! [`VideoDeviceCatalog::known_modes`] costs neither: it tells the modes
//! something that has the device open read already.
//!
//! Choosing a mode for a request, and following a device that is unplugged
//! and plugged back, are pure logic in
//! [`crate::services::video_devices`]. Capturing a device's frames is the
//! [`capture`] port (ADR-0271).

use std::fmt;

use openrecord_media_core::FrameRate;
use thiserror::Error;

pub mod capture;

/// Stable, backend-specific identifier of a video device.
///
/// On Windows it is the device's symbolic link, which stays the same
/// while the device is unplugged and plugged back into the same port. A
/// USB device without a serial number can get a new identifier on another
/// port; it is then a new device.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VideoDeviceId(pub String);

impl VideoDeviceId {
    /// Build an identifier.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The identifier as a string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for VideoDeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Pixel format a video device delivers in one of its modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DevicePixelFormat {
    /// NV12, 4:2:0 with interleaved chroma, 8-bit.
    Nv12,
    /// YUY2 (YUYV), packed 4:2:2, 8-bit.
    Yuy2,
    /// UYVY, packed 4:2:2, 8-bit.
    Uyvy,
    /// I420 (IYUV), planar 4:2:0, 8-bit.
    I420,
    /// P010, 4:2:0 with interleaved chroma, 10-bit.
    P010,
    /// 32-bit RGB (BGRX in memory).
    Rgb32,
    /// 24-bit RGB (BGR in memory).
    Rgb24,
    /// Motion JPEG: each frame is a JPEG image to decode.
    Mjpeg,
    /// H.264 elementary stream from the device's own encoder.
    H264,
    /// Any other format, by its FOURCC (or the backend's numeric code).
    Other(u32),
}

impl DevicePixelFormat {
    /// Whether frames arrive compressed and need a decoder.
    #[must_use]
    pub const fn is_compressed(self) -> bool {
        matches!(self, Self::Mjpeg | Self::H264)
    }

    /// Rank of the format when the caller has no preference, lower is
    /// better: uncompressed formats the GPU converts cheaply first, then
    /// RGB, then Motion JPEG. `None` for formats Open Record does not read
    /// unless asked for by name (H.264 from the device, unknown formats).
    #[must_use]
    pub const fn preference_rank(self) -> Option<u8> {
        match self {
            Self::Nv12 => Some(0),
            Self::Yuy2 => Some(1),
            Self::Uyvy => Some(2),
            Self::I420 => Some(3),
            Self::P010 => Some(4),
            Self::Rgb32 => Some(5),
            Self::Rgb24 => Some(6),
            Self::Mjpeg => Some(7),
            Self::H264 | Self::Other(_) => None,
        }
    }
}

impl fmt::Display for DevicePixelFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nv12 => f.write_str("NV12"),
            Self::Yuy2 => f.write_str("YUY2"),
            Self::Uyvy => f.write_str("UYVY"),
            Self::I420 => f.write_str("I420"),
            Self::P010 => f.write_str("P010"),
            Self::Rgb32 => f.write_str("RGB32"),
            Self::Rgb24 => f.write_str("RGB24"),
            Self::Mjpeg => f.write_str("MJPEG"),
            Self::H264 => f.write_str("H.264"),
            Self::Other(code) => write!(f, "format {code:#010x}"),
        }
    }
}

/// One mode a video device offers: a size, a frame rate and a format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VideoDeviceMode {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Nominal frame rate.
    pub frame_rate: FrameRate,
    /// Pixel format.
    pub format: DevicePixelFormat,
}

impl VideoDeviceMode {
    /// Whether the mode has a non-zero size and a valid frame rate.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.width != 0 && self.height != 0 && self.frame_rate.is_valid()
    }
}

/// A video device as listed, without its modes.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VideoDeviceInfo {
    /// Stable identifier.
    pub id: VideoDeviceId,
    /// Friendly name to show. Not unique: two identical webcams share it.
    pub name: String,
}

/// A change in the list of video devices.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum VideoDeviceEvent {
    /// A device appeared.
    Added(VideoDeviceId),
    /// A device disappeared.
    Removed(VideoDeviceId),
}

/// Errors of a video device backend.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VideoDeviceError {
    /// This platform has no video device backend yet.
    #[error("video devices are not supported on this platform yet")]
    Unsupported,
    /// No device has this identifier now.
    #[error("the video device is not connected")]
    NotFound,
    /// The system refused access to cameras (privacy settings).
    #[error("access to cameras is turned off in the system's privacy settings")]
    AccessDenied,
    /// Another application holds the device exclusively.
    #[error("another application is using the video device")]
    Busy,
    /// Any other backend failure.
    #[error("{backend} failed: {message}")]
    Backend {
        /// Backend identifier.
        backend: &'static str,
        /// What failed, without user content.
        message: String,
    },
}

/// Lists video devices and their modes.
pub trait VideoDeviceCatalog: Send + Sync + fmt::Debug {
    /// Backend identifier used in logs and errors.
    fn backend_id(&self) -> &'static str;

    /// List the connected video devices from their attributes only. No
    /// device is activated.
    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError>;

    /// List the modes of the device `id`, in the backend's order. The
    /// backend may create the device's source to read them, but never
    /// starts a stream.
    fn modes(&self, id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError>;

    /// The modes of the device `id` as whoever has it open now read them,
    /// and `None` when nobody has. No device is ever activated for it, so
    /// it can be asked each time the modes are shown.
    fn known_modes(&self, _id: &VideoDeviceId) -> Option<Vec<VideoDeviceMode>> {
        None
    }
}

/// The catalog of a build or platform without a video device backend:
/// it lists nothing and says so ([`VideoDeviceError::Unsupported`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoVideoDevices;

impl VideoDeviceCatalog for NoVideoDevices {
    fn backend_id(&self) -> &'static str {
        "none"
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        Err(VideoDeviceError::Unsupported)
    }

    fn modes(&self, _id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        Err(VideoDeviceError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_backend_nothing_is_listed() {
        let none = NoVideoDevices;
        assert_eq!(none.devices(), Err(VideoDeviceError::Unsupported));
        assert_eq!(
            none.modes(&VideoDeviceId::new("any")),
            Err(VideoDeviceError::Unsupported)
        );
    }

    #[test]
    fn compressed_formats_are_flagged() {
        assert!(DevicePixelFormat::Mjpeg.is_compressed());
        assert!(DevicePixelFormat::H264.is_compressed());
        assert!(!DevicePixelFormat::Nv12.is_compressed());
        assert!(!DevicePixelFormat::Other(0x1234).is_compressed());
    }

    #[test]
    fn ranks_put_raw_formats_before_motion_jpeg_and_skip_unknown_ones() {
        let nv12 = DevicePixelFormat::Nv12.preference_rank().unwrap();
        let yuy2 = DevicePixelFormat::Yuy2.preference_rank().unwrap();
        let mjpeg = DevicePixelFormat::Mjpeg.preference_rank().unwrap();
        assert!(nv12 < yuy2 && yuy2 < mjpeg);
        assert_eq!(DevicePixelFormat::H264.preference_rank(), None);
        assert_eq!(DevicePixelFormat::Other(7).preference_rank(), None);
    }

    #[test]
    fn modes_without_size_or_rate_are_invalid() {
        let mode = VideoDeviceMode {
            width: 1280,
            height: 720,
            frame_rate: FrameRate::FPS_30,
            format: DevicePixelFormat::Nv12,
        };
        assert!(mode.is_valid());
        assert!(!VideoDeviceMode { width: 0, ..mode }.is_valid());
        assert!(!VideoDeviceMode {
            frame_rate: FrameRate { num: 30, den: 0 },
            ..mode
        }
        .is_valid());
    }

    #[test]
    fn formats_have_short_names() {
        assert_eq!(DevicePixelFormat::Mjpeg.to_string(), "MJPEG");
        assert_eq!(
            DevicePixelFormat::Other(0x3032_4D59).to_string(),
            "format 0x30324d59"
        );
    }
}
