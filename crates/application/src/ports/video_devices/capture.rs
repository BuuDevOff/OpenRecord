//! Capturing the frames of a camera or a capture card (ADR-0271).
//!
//! [`crate::ports::video_devices::VideoDeviceCatalog`] lists the devices
//! and their modes; this port opens one device in one mode and reads its
//! frames. Each frame arrives as an opaque BGRA picture on the CPU, the
//! way the compositor takes the other sources, so the backend converts
//! whatever the device delivers (NV12, YUY2, Motion JPEG...).
//!
//! A stream is read on the thread that opened it, by the session that
//! owns it ([`crate::services::video_devices::VideoDeviceFeeds`]):
//! reads block, for a fraction of a second at most when the device sends
//! nothing, so they never run on the preview's or the program's thread.
//! Dropping the stream closes the device.

use std::fmt;

use openrecord_media_core::VideoFrame;

use super::{VideoDeviceError, VideoDeviceId, VideoDeviceMode};

/// Opens video devices for capture.
pub trait VideoDeviceCapture: Send + Sync + fmt::Debug {
    /// Backend identifier used in logs and errors.
    fn backend_id(&self) -> &'static str;

    /// Open the device `id` in `mode` and start its stream.
    ///
    /// # Errors
    ///
    /// [`VideoDeviceError::NotFound`] when the device is not connected,
    /// [`VideoDeviceError::Busy`] when another application holds it
    /// exclusively, [`VideoDeviceError::AccessDenied`] when the system's
    /// privacy settings refuse camera access, and
    /// [`VideoDeviceError::Backend`] for any other failure.
    fn open(
        &self,
        id: &VideoDeviceId,
        mode: VideoDeviceMode,
    ) -> Result<Box<dyn VideoDeviceStream>, VideoDeviceError>;
}

/// The running stream of one opened device.
pub trait VideoDeviceStream: Send {
    /// Wait for the next frame of the device: a BGRA or RGBA picture on
    /// the CPU. `Ok(None)` when the device sent no picture this time (a
    /// gap in its stream, or a fraction of a second without one); the
    /// caller simply reads again, or gives the device up. A backend must
    /// not wait longer than that: the caller could neither notice a device
    /// that stalled nor close it.
    ///
    /// # Errors
    ///
    /// The device was unplugged ([`VideoDeviceError::NotFound`]), taken by
    /// another application ([`VideoDeviceError::Busy`]), or its stream
    /// failed or ended ([`VideoDeviceError::Backend`]). The stream is
    /// over; the caller drops it.
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoDeviceError>;
}

/// The capture of a build or platform without a video device backend:
/// every open is refused with [`VideoDeviceError::Unsupported`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NoVideoDeviceCapture;

impl VideoDeviceCapture for NoVideoDeviceCapture {
    fn backend_id(&self) -> &'static str {
        "none"
    }

    fn open(
        &self,
        _id: &VideoDeviceId,
        _mode: VideoDeviceMode,
    ) -> Result<Box<dyn VideoDeviceStream>, VideoDeviceError> {
        Err(VideoDeviceError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::FrameRate;

    use super::*;
    use crate::ports::video_devices::DevicePixelFormat;

    #[test]
    fn without_a_backend_nothing_opens() {
        let mode = VideoDeviceMode {
            width: 1280,
            height: 720,
            frame_rate: FrameRate::FPS_30,
            format: DevicePixelFormat::Nv12,
        };
        let opened = NoVideoDeviceCapture.open(&VideoDeviceId::new("cam"), mode);
        assert_eq!(opened.err(), Some(VideoDeviceError::Unsupported));
        assert_eq!(NoVideoDeviceCapture.backend_id(), "none");
    }
}
