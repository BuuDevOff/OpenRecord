//! Cameras and capture cards through the kernel's own interface, Video for
//! Linux 2 (ADR-0383).
//!
//! [`V4l2VideoDevices`] lists the devices and their modes,
//! [`V4l2VideoCapture`] opens one and reads its frames: YUYV, UYVY, NV12,
//! I420, RGB and Motion JPEG, converted to BGRA on the CPU as on Windows.
//! Devices that only have the multi-planar interface (the camera
//! processors of some boards) are not listed.

mod convert;
mod devices;
mod sys;
// The conversion video files and cameras use on Windows.
#[path = "../../video_file/yuv.rs"]
#[allow(unsafe_code)]
mod yuv;

use std::io::{self, ErrorKind};
use std::time::Duration;

use openrecord_application::ports::video_devices::capture::{
    VideoDeviceCapture, VideoDeviceStream,
};
use openrecord_application::ports::video_devices::{
    VideoDeviceCatalog, VideoDeviceError, VideoDeviceId, VideoDeviceInfo, VideoDeviceMode,
};
use openrecord_media_core::VideoFrame;

use super::pixels::frame;
use sys::{Device, Filled, PixelLayout, Stream};

/// Backend identifier.
const BACKEND: &str = "v4l2";

/// How long a read waits for a picture before it says there is none this
/// time.
const READ_WAIT: Duration = Duration::from_millis(250);

/// Pictures the driver may fill while one is converted.
const BUFFERS: u32 = 4;

/// Pictures in a row that cannot be read before the stream counts as
/// failed, as on Windows.
const MAX_UNREADABLE: u32 = 60;

/// The port error for a failed request to a device.
fn device_error(action: &str, error: &io::Error) -> VideoDeviceError {
    match error.raw_os_error() {
        Some(libc::ENODEV | libc::ENXIO | libc::ENOENT) => VideoDeviceError::NotFound,
        Some(libc::EBUSY) => VideoDeviceError::Busy,
        Some(libc::EACCES | libc::EPERM) => VideoDeviceError::AccessDenied,
        code => backend_error(match code {
            Some(code) => format!("{action} failed with error {code}"),
            None => format!("{action} failed"),
        }),
    }
}

fn backend_error(message: String) -> VideoDeviceError {
    VideoDeviceError::Backend {
        backend: BACKEND,
        message,
    }
}

fn open(id: &VideoDeviceId) -> Result<Device, VideoDeviceError> {
    Device::open(&devices::node_of(id)?).map_err(|error| device_error("opening the device", &error))
}

/// Lists cameras and capture cards.
#[derive(Debug, Default, Clone, Copy)]
pub struct V4l2VideoDevices;

impl V4l2VideoDevices {
    /// A catalog. Nothing is opened until it is asked.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl VideoDeviceCatalog for V4l2VideoDevices {
    fn backend_id(&self) -> &'static str {
        BACKEND
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        Ok(devices::list()
            .into_iter()
            .map(|found| found.info)
            .collect())
    }

    fn modes(&self, id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        devices::modes(&open(id)?)
    }
}

/// Opens cameras and capture cards.
#[derive(Debug, Default, Clone, Copy)]
pub struct V4l2VideoCapture;

impl V4l2VideoCapture {
    /// A capture backend. Nothing is started until a device is opened.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl VideoDeviceCapture for V4l2VideoCapture {
    fn backend_id(&self) -> &'static str {
        BACKEND
    }

    fn open(
        &self,
        id: &VideoDeviceId,
        mode: VideoDeviceMode,
    ) -> Result<Box<dyn VideoDeviceStream>, VideoDeviceError> {
        let device = open(id)?;
        let failed = |error| device_error("listing the formats", &error);
        let fourcc = device
            .formats()
            .map_err(failed)?
            .into_iter()
            .find(|&fourcc| convert::format_of(fourcc) == mode.format)
            .filter(|_| convert::is_read(mode.format))
            .ok_or_else(no_such_mode)?;
        let layout = device
            .set_layout(fourcc, (mode.width, mode.height))
            .map_err(|error| device_error("setting the mode", &error))?;
        // A device answers with the nearest it has.
        if (layout.fourcc, layout.width, layout.height) != (fourcc, mode.width, mode.height) {
            return Err(no_such_mode());
        }
        device
            .set_interval((mode.frame_rate.den, mode.frame_rate.num))
            .map_err(|error| device_error("setting the frame rate", &error))?;
        let stream = device
            .stream(BUFFERS)
            .map_err(|error| device_error("starting the device", &error))?;
        Ok(Box::new(V4l2Stream {
            stream,
            layout,
            unreadable: 0,
        }))
    }
}

fn no_such_mode() -> VideoDeviceError {
    backend_error("the device no longer offers the mode".to_owned())
}

/// The running stream of one device.
struct V4l2Stream {
    stream: Stream,
    layout: PixelLayout,
    /// Pictures in a row that could not be read.
    unreadable: u32,
}

impl V4l2Stream {
    /// The newest picture that is ready; those before it go back unread.
    fn newest(&self) -> io::Result<Option<Filled>> {
        let mut newest = None;
        // Never more than there are buffers, however fast the device is.
        for _ in 0..BUFFERS {
            let Some(filled) = self.stream.take()? else {
                break;
            };
            if let Some(older) = newest.replace(filled) {
                self.stream.give_back(older)?;
            }
        }
        Ok(newest)
    }
}

impl VideoDeviceStream for V4l2Stream {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoDeviceError> {
        let failed = |error: io::Error| {
            if error.kind() == ErrorKind::WouldBlock {
                return backend_error("the device's stream failed".to_owned());
            }
            device_error("reading the device", &error)
        };
        self.stream.wait(READ_WAIT).map_err(failed)?;
        let Some(filled) = self.newest().map_err(failed)? else {
            return Ok(None);
        };
        let picture = (!filled.damaged)
            .then(|| convert::to_bgra(self.stream.bytes(&filled), &self.layout))
            .flatten();
        let at = i64::try_from(filled.at.as_nanos()).unwrap_or(0);
        self.stream.give_back(filled).map_err(failed)?;
        // A picture that cannot be read is skipped, as a gap, unless no
        // picture can be.
        let Some((pixels, size)) = picture else {
            self.unreadable += 1;
            if self.unreadable >= MAX_UNREADABLE {
                return Err(backend_error(
                    "the device's pictures cannot be read".to_owned(),
                ));
            }
            return Ok(None);
        };
        self.unreadable = 0;
        Ok(Some(frame(pixels, size, at)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_of_the_kernel_become_the_port_s() {
        let of = |code| device_error("reading", &io::Error::from_raw_os_error(code));
        assert_eq!(of(libc::ENODEV), VideoDeviceError::NotFound);
        assert_eq!(of(libc::EBUSY), VideoDeviceError::Busy);
        assert_eq!(of(libc::EACCES), VideoDeviceError::AccessDenied);
        assert_eq!(
            of(libc::EIO),
            backend_error("reading failed with error 5".to_owned())
        );
    }

    #[test]
    fn a_device_that_is_not_there_is_not_found() {
        let id = VideoDeviceId::new("v4l2:none");
        assert_eq!(
            V4l2VideoDevices::new().modes(&id),
            Err(VideoDeviceError::NotFound)
        );
    }
}
