//! A fake catalog and a fake capture port of one camera that deliver
//! synthetic BGRA frames, for the tests of the video device sessions and
//! of what shows them. No real device is opened.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

use crate::ports::video_devices::capture::{VideoDeviceCapture, VideoDeviceStream};
use crate::ports::video_devices::{
    DevicePixelFormat, VideoDeviceCatalog, VideoDeviceError, VideoDeviceId, VideoDeviceInfo,
    VideoDeviceMode,
};

/// The camera's stable id.
pub(crate) const CAMERA: &str = "usb#vid_0000&pid_0000#cam";

pub(crate) fn mode(width: u32, height: u32, format: DevicePixelFormat) -> VideoDeviceMode {
    VideoDeviceMode {
        width,
        height,
        frame_rate: FrameRate::FPS_30,
        format,
    }
}

pub(crate) fn camera() -> VideoDeviceInfo {
    VideoDeviceInfo {
        id: VideoDeviceId::new(CAMERA),
        name: "Camera".to_owned(),
    }
}

/// A synthetic 4×2 BGRA picture whose first byte is `n`.
pub(crate) fn frame(n: u8) -> VideoFrame {
    let mut data = vec![0x40_u8; 4 * 2 * 4];
    data[0] = n;
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 4,
        height: 2,
        stride: 16,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::from_nanos(0),
    }
}

/// The devices and modes the test sets.
#[derive(Debug)]
pub(crate) struct FakeCatalog {
    pub(crate) devices: Mutex<Vec<VideoDeviceInfo>>,
    pub(crate) modes: Mutex<Result<Vec<VideoDeviceMode>, VideoDeviceError>>,
    pub(crate) calls: AtomicUsize,
    pub(crate) mode_reads: AtomicUsize,
}

impl FakeCatalog {
    pub(crate) fn with_camera() -> Arc<Self> {
        Arc::new(Self {
            devices: Mutex::new(vec![camera()]),
            modes: Mutex::new(Ok(vec![
                mode(640, 480, DevicePixelFormat::Yuy2),
                mode(1920, 1080, DevicePixelFormat::Mjpeg),
                mode(1920, 1080, DevicePixelFormat::Nv12),
            ])),
            calls: AtomicUsize::new(0),
            mode_reads: AtomicUsize::new(0),
        })
    }

    pub(crate) fn unplug(&self) {
        self.devices.lock().unwrap().clear();
    }

    pub(crate) fn plug(&self) {
        *self.devices.lock().unwrap() = vec![camera()];
    }
}

impl VideoDeviceCatalog for FakeCatalog {
    fn backend_id(&self) -> &'static str {
        "fake"
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.devices.lock().unwrap().clone())
    }

    fn modes(&self, id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.mode_reads.fetch_add(1, Ordering::SeqCst);
        if !self.devices.lock().unwrap().iter().any(|d| d.id == *id) {
            return Err(VideoDeviceError::NotFound);
        }
        self.modes.lock().unwrap().clone()
    }
}

/// What the fake device does, shared with its streams.
#[derive(Debug, Default)]
pub(crate) struct Device {
    /// Refuse opens with this error.
    pub(crate) refuse: Option<VideoDeviceError>,
    /// Refuse only the opens in this mode, with [`VideoDeviceError::Busy`].
    pub(crate) refuse_mode: Option<VideoDeviceMode>,
    /// The running stream fails with this error at its next read.
    pub(crate) fail: Option<VideoDeviceError>,
    /// The streams deliver nothing and do not fail.
    pub(crate) silent: bool,
    /// How long each read takes, besides 2 ms.
    pub(crate) read_time: Duration,
    /// Streams alive now.
    pub(crate) held: usize,
    /// Most streams alive at once.
    pub(crate) most_held: usize,
    /// Modes opened, in order.
    pub(crate) opened: Vec<VideoDeviceMode>,
    /// Frames read.
    pub(crate) reads: u8,
}

#[derive(Debug, Default)]
pub(crate) struct FakeCapture {
    device: Arc<Mutex<Device>>,
}

impl FakeCapture {
    pub(crate) fn device(&self) -> MutexGuard<'_, Device> {
        self.device.lock().unwrap()
    }
}

impl VideoDeviceCapture for FakeCapture {
    fn backend_id(&self) -> &'static str {
        "fake"
    }

    fn open(
        &self,
        id: &VideoDeviceId,
        mode: VideoDeviceMode,
    ) -> Result<Box<dyn VideoDeviceStream>, VideoDeviceError> {
        assert_eq!(id.as_str(), CAMERA);
        let mut device = self.device();
        device.opened.push(mode);
        if let Some(error) = device.refuse.clone() {
            return Err(error);
        }
        if device.refuse_mode == Some(mode) {
            return Err(VideoDeviceError::Busy);
        }
        // An exclusive device: a second open while a stream holds it is
        // refused, as Windows may.
        if device.held > 0 {
            return Err(VideoDeviceError::Busy);
        }
        device.held += 1;
        device.most_held = device.most_held.max(device.held);
        Ok(Box::new(FakeStream {
            device: Arc::clone(&self.device),
        }))
    }
}

struct FakeStream {
    device: Arc<Mutex<Device>>,
}

impl VideoDeviceStream for FakeStream {
    fn next_frame(&mut self) -> Result<Option<VideoFrame>, VideoDeviceError> {
        let read_time = self.device.lock().unwrap().read_time;
        std::thread::sleep(Duration::from_millis(2) + read_time);
        let mut device = self.device.lock().unwrap();
        if let Some(error) = device.fail.take() {
            return Err(error);
        }
        if device.silent {
            return Ok(None);
        }
        device.reads = device.reads.wrapping_add(1);
        Ok(Some(frame(device.reads)))
    }
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        self.device.lock().unwrap().held -= 1;
    }
}

/// Feeds over `catalog` and `capture` that poll every 5 ms.
pub(crate) fn feeds_of(
    catalog: &Arc<FakeCatalog>,
    capture: &Arc<FakeCapture>,
) -> crate::services::video_devices::VideoDeviceFeeds {
    crate::services::video_devices::VideoDeviceFeeds::new(
        Arc::clone(catalog) as Arc<dyn VideoDeviceCatalog>,
        Arc::clone(capture) as Arc<dyn VideoDeviceCapture>,
    )
    .with_poll_interval(Duration::from_millis(5))
}
