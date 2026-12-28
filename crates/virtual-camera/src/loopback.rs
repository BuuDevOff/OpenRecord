//! Linux virtual camera through the v4l2loopback kernel module.
//!
//! v4l2loopback (GPL-2.0, installed by the user, never linked) creates
//! `/dev/videoN` nodes: a program writes frames to the output side and
//! every camera application reads them from the capture side. This module
//! holds the OS-neutral logic, tested on every platform:
//!
//! - detection reads sysfs only (`/sys/module/v4l2loopback`, then the
//!   `video4linux` class entries carrying the driver's `max_openers`
//!   attribute, preferring the one named "Open Record"), with no side
//!   effect;
//! - [`LoopbackCamera`] opens the node, checks with `VIDIOC_QUERYCAP`
//!   that it is a loopback output, fixes the format on the first frame
//!   (`VIDIOC_S_FMT`: YUYV, even size up to 1920x1080, BT.709 limited
//!   range) and `write()`s each frame from the mailbox worker.
//!
//! The system calls live behind [`OutputDevice`]; `src/linux.rs` provides
//! the real one. Sources: <https://docs.kernel.org/userspace-api/media/v4l/dev-output.html>
//! and <https://github.com/umlaeute/v4l2loopback> (`v4l2loopback.c`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

use openrecord_application::ports::virtual_camera::{
    CameraName, VirtualCameraPort, VirtualCameraStatus,
};
use openrecord_application::ApplicationError;
use openrecord_media_core::VideoFrame;
use tracing::{info, warn};

use crate::convert::{check_frame, Converter, Source};
use crate::shared::formats::{Fourcc, MediaFormat};
use crate::shared::ids::LINUX_CARD_LABEL;
use crate::shared::placeholder;
use crate::v4l2_abi::{
    self, Capability, Format, CAP_READWRITE, CAP_VIDEO_OUTPUT, LOOPBACK_DRIVER, PIX_FMT_YUYV,
};
use crate::worker::{FrameSink, FrameWorker};

/// What to do when the module is missing.
pub const INSTALL_HINT: &str = "Install v4l2loopback, then load it with: \
     sudo modprobe v4l2loopback exclusive_caps=1 card_label=\"Open Record\"";

/// What to do when the module is loaded without a device.
const RELOAD_HINT: &str = "Unload it with: sudo modprobe -r v4l2loopback, then load it with: \
     sudo modprobe v4l2loopback exclusive_caps=1 card_label=\"Open Record\"";

/// Largest output size.
const MAX_SIZE: (u32, u32) = (1920, 1080);

/// One loopback device found in sysfs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackDevice {
    /// N in `/dev/videoN`.
    pub number: u32,
    /// The device node.
    pub node: PathBuf,
    /// Its card label.
    pub name: String,
}

/// Loopback devices under `sys_root` (normally `/sys`), by number.
#[must_use]
pub fn find_devices(sys_root: &Path) -> Vec<LoopbackDevice> {
    let Ok(entries) = fs::read_dir(sys_root.join("class").join("video4linux")) else {
        return Vec::new();
    };
    let mut devices: Vec<LoopbackDevice> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file_name = entry.file_name();
            let number: u32 = file_name.to_str()?.strip_prefix("video")?.parse().ok()?;
            let path = entry.path();
            // Only v4l2loopback devices have this attribute.
            if !path.join("max_openers").exists() {
                return None;
            }
            let name = fs::read_to_string(path.join("name"))
                .unwrap_or_default()
                .trim()
                .to_owned();
            Some(LoopbackDevice {
                number,
                node: PathBuf::from(format!("/dev/video{number}")),
                name,
            })
        })
        .collect();
    devices.sort_by_key(|device| device.number);
    devices
}

/// The device Open Record should write to, or why there is none.
pub fn detect(sys_root: &Path) -> Result<LoopbackDevice, String> {
    if !sys_root.join("module").join("v4l2loopback").is_dir() {
        return Err(format!(
            "The v4l2loopback module is not loaded. {INSTALL_HINT}"
        ));
    }
    let devices = find_devices(sys_root);
    devices
        .iter()
        .find(|device| device.name == LINUX_CARD_LABEL)
        .or_else(|| devices.first())
        .cloned()
        .ok_or_else(|| {
            format!("The v4l2loopback module is loaded but has no device. {RELOAD_HINT}")
        })
}

/// Output size for a `width`x`height` program: even, at most 1920x1080,
/// same aspect ratio.
#[must_use]
pub fn output_size(width: u32, height: u32) -> (u32, u32) {
    let (max_width, max_height) = MAX_SIZE;
    let (w, h) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let (fit_w, fit_h) = if w <= u64::from(max_width) && h <= u64::from(max_height) {
        (w, h)
    } else if w * u64::from(max_height) >= h * u64::from(max_width) {
        (u64::from(max_width), h * u64::from(max_width) / w)
    } else {
        (w * u64::from(max_height) / h, u64::from(max_height))
    };
    let even = |value: u64| u32::try_from(value & !1).unwrap_or(u32::MAX).max(2);
    (even(fit_w), even(fit_h))
}

/// A writable loopback node.
pub trait OutputDevice: Send + 'static {
    /// `VIDIOC_QUERYCAP`.
    fn query_capability(&mut self) -> io::Result<Capability>;
    /// `VIDIOC_S_FMT`; the driver may adjust `format`.
    fn set_format(&mut self, format: &mut Format) -> io::Result<()>;
    /// `write()` one whole frame.
    fn write_frame(&mut self, frame: &[u8]) -> io::Result<()>;
}

/// Opens device nodes.
pub trait DeviceOpener: Send + Sync + 'static {
    /// The device type.
    type Device: OutputDevice;
    /// Open `node` for writing.
    fn open(&self, node: &Path) -> io::Result<Self::Device>;
}

/// Converts frames and writes them to the device, on the worker thread.
struct LoopbackSink<D> {
    device: D,
    node: PathBuf,
    converter: Converter,
    buffer: Vec<u8>,
    /// Size of the pictures written.
    size: (u32, u32),
    /// Whether the first frame had its say in the size.
    fitted: bool,
    write_errors: u64,
}

impl<D: OutputDevice> LoopbackSink<D> {
    /// Ask for pictures of `width` by `height`, or the largest size of
    /// their shape, and keep the size the driver gives.
    fn fix_format(&mut self, width: u32, height: u32) -> Result<(), String> {
        let (width, height) = output_size(width, height);
        let mut format = v4l2_abi::yuyv_output_format(width, height);
        self.device
            .set_format(&mut format)
            .map_err(|error| format!("VIDIOC_S_FMT failed: {error}"))?;
        let pix = format.pix;
        if pix.pixelformat != PIX_FMT_YUYV
            || pix.width == 0
            || pix.height == 0
            || !pix.width.is_multiple_of(2)
            || !pix.height.is_multiple_of(2)
            || u64::from(pix.bytesperline) != u64::from(pix.width) * 2
        {
            return Err(format!(
                "the driver chose {}x{} with format {:#x} and {} bytes per line",
                pix.width, pix.height, pix.pixelformat, pix.bytesperline
            ));
        }
        self.size = (pix.width, pix.height);
        info!(node = %self.node.display(), size = ?self.size, "virtual camera format set");
        Ok(())
    }
}

impl<D: OutputDevice> LoopbackSink<D> {
    /// Write the Open Record picture at the size of the device, until the
    /// first program picture (ADR-0412).
    fn stand_by(&mut self) {
        let (width, height) = self.size;
        let format = MediaFormat::new(width, height, Fourcc::Yuy2, 30, 1);
        self.buffer.resize(format.frame_len().unwrap_or(0), 0);
        if placeholder::fill(&format, &mut self.buffer) {
            self.write();
        }
    }

    /// Write the buffer to the device.
    fn write(&mut self) {
        if let Err(error) = self.device.write_frame(&self.buffer) {
            if self.write_errors == 0 {
                warn!(node = %self.node.display(), "virtual camera write failed: {error}");
            }
            self.write_errors += 1;
        }
    }
}

impl<D: OutputDevice> FrameSink for LoopbackSink<D> {
    /// Before the first program picture, the Open Record one is written
    /// again: a program that opens the camera waits for the next write.
    fn idle(&mut self) {
        if !self.fitted {
            self.stand_by();
        }
    }

    fn deliver(&mut self, frame: &VideoFrame) {
        let Ok(source) = Source::new(frame) else {
            return;
        };
        let (width, height) = frame.size();
        if !std::mem::replace(&mut self.fitted, true) && output_size(width, height) != self.size {
            // A program that watches the camera already may hold its size:
            // the frames are then fitted into that one.
            if let Err(error) = self.fix_format(width, height) {
                info!(node = %self.node.display(), "virtual camera size kept: {error}");
            }
        }
        let (width, height) = self.size;
        if let Err(error) =
            self.converter
                .convert(&source, width, height, Fourcc::Yuy2, &mut self.buffer)
        {
            warn!("virtual camera: {error}");
            return;
        }
        self.write();
    }

    /// What a program that watches the camera keeps, once nothing writes.
    fn finish(&mut self) {
        self.stand_by();
        if self.write_errors > 0 {
            warn!(
                errors = self.write_errors,
                "virtual camera writes failed while running"
            );
        }
    }
}

/// [`VirtualCameraPort`] writing to a v4l2loopback device.
#[derive(Debug)]
pub struct LoopbackCamera<O> {
    sys_root: PathBuf,
    opener: O,
    worker: Mutex<Option<FrameWorker>>,
    gpu_warned: AtomicBool,
}

impl<O: DeviceOpener> LoopbackCamera<O> {
    /// A camera scanning `sys_root` (normally `/sys`) and opening nodes
    /// with `opener`.
    pub fn new(sys_root: impl Into<PathBuf>, opener: O) -> Self {
        Self {
            sys_root: sys_root.into(),
            opener,
            worker: Mutex::new(None),
            gpu_warned: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, Option<FrameWorker>>, ApplicationError> {
        self.worker
            .lock()
            .map_err(|_| ApplicationError::Adapter("virtual camera state lock poisoned".into()))
    }

    fn open(&self, device: &LoopbackDevice) -> Result<O::Device, ApplicationError> {
        let node = device.node.display();
        let fail = |what: String| ApplicationError::Adapter(format!("virtual camera: {what}"));
        let mut handle = self
            .opener
            .open(&device.node)
            .map_err(|error| match error.kind() {
                io::ErrorKind::PermissionDenied => fail(format!(
                    "this account may not write to {node}: the administrator of this \
                     computer can allow it"
                )),
                _ => fail(format!("cannot open {node}: {error}")),
            })?;
        let capability = handle
            .query_capability()
            .map_err(|error| fail(format!("VIDIOC_QUERYCAP on {node} failed: {error}")))?;
        if capability.driver_name() != LOOPBACK_DRIVER {
            return Err(fail(format!("{node} is not a v4l2loopback device")));
        }
        let caps = capability.node_caps();
        if caps & CAP_VIDEO_OUTPUT == 0 {
            return Err(fail(format!(
                "{node} does not accept output now; another program may be writing to it"
            )));
        }
        if caps & CAP_READWRITE == 0 {
            return Err(fail(format!("{node} does not support write()")));
        }
        Ok(handle)
    }
}

impl<O: DeviceOpener> VirtualCameraPort for LoopbackCamera<O> {
    fn status(&self) -> VirtualCameraStatus {
        if self.lock().is_ok_and(|worker| worker.is_some()) {
            return VirtualCameraStatus::Running;
        }
        match detect(&self.sys_root) {
            Ok(_) => VirtualCameraStatus::Ready,
            Err(reason) => VirtualCameraStatus::NotInstalled { reason },
        }
    }

    /// The device's name is the card label v4l2loopback was loaded with,
    /// so `_name` is not used.
    fn start(&self, _name: &CameraName) -> Result<(), ApplicationError> {
        let mut worker = self.lock()?;
        if worker.is_some() {
            return Ok(());
        }
        let device = detect(&self.sys_root)
            .map_err(|reason| ApplicationError::Adapter(format!("virtual camera: {reason}")))?;
        let handle = self.open(&device)?;
        let mut sink = LoopbackSink {
            device: handle,
            node: device.node.clone(),
            converter: Converter::default(),
            buffer: Vec::new(),
            size: MAX_SIZE,
            fitted: false,
            write_errors: 0,
        };
        // Setting a format is what takes the device: one that another
        // program feeds says so here, not at the first frame.
        sink.fix_format(MAX_SIZE.0, MAX_SIZE.1).map_err(|error| {
            ApplicationError::Adapter(format!(
                "virtual camera: {} does not accept output now; another program may be writing \
                 to it ({error})",
                device.node.display()
            ))
        })?;
        sink.stand_by();
        *worker = Some(FrameWorker::spawn("virtual camera writer", sink)?);
        info!(node = %device.node.display(), name = %device.name, "virtual camera started");
        Ok(())
    }

    fn stop(&self) -> Result<(), ApplicationError> {
        let worker = self.lock()?.take();
        if let Some(mut worker) = worker {
            worker.stop();
            info!(dropped = worker.dropped(), "virtual camera stopped");
        }
        Ok(())
    }

    fn push_frame(&self, frame: &VideoFrame) -> Result<(), ApplicationError> {
        let worker = self.lock()?;
        let Some(worker) = worker.as_ref() else {
            return Ok(());
        };
        check_frame(frame, &self.gpu_warned)?;
        worker.offer(frame);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use openrecord_media_core::{ColorSpace, GpuTextureHandle, PixelFormat, Timestamp};

    use super::*;
    use crate::shared::placeholder::BACKGROUND_LUMA;

    /// A temporary sysfs tree, removed on drop.
    struct FakeSys(PathBuf);

    impl FakeSys {
        fn new(tag: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "openrecord-vcam-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(root.join("class").join("video4linux")).unwrap();
            Self(root)
        }

        fn load_module(&self) -> &Self {
            fs::create_dir_all(self.0.join("module").join("v4l2loopback")).unwrap();
            self
        }

        fn device(&self, number: u32, name: &str, loopback: bool) -> &Self {
            let dir = self
                .0
                .join("class")
                .join("video4linux")
                .join(format!("video{number}"));
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("name"), format!("{name}\n")).unwrap();
            if loopback {
                fs::write(dir.join("max_openers"), "10\n").unwrap();
            }
            self
        }
    }

    impl Drop for FakeSys {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn detection_needs_the_module_and_a_loopback_device() {
        let sys = FakeSys::new("detect");
        assert!(detect(&sys.0)
            .unwrap_err()
            .contains("modprobe v4l2loopback"));
        sys.load_module();
        assert!(detect(&sys.0).unwrap_err().contains("no device"));
        sys.device(0, "Integrated Camera", false);
        assert!(detect(&sys.0).is_err());
        sys.device(4, "Dummy video device (0x0000)", true);
        assert_eq!(detect(&sys.0).unwrap().node, PathBuf::from("/dev/video4"));
        sys.device(7, LINUX_CARD_LABEL, true);
        let device = detect(&sys.0).unwrap();
        assert_eq!(device.number, 7);
        assert_eq!(device.name, "Open Record");
        assert_eq!(find_devices(&sys.0).len(), 2);
    }

    #[test]
    fn output_sizes_are_even_and_bounded() {
        assert_eq!(output_size(1280, 720), (1280, 720));
        assert_eq!(output_size(3840, 2160), (1920, 1080));
        assert_eq!(output_size(3440, 1440), (1920, 802));
        assert_eq!(output_size(1080, 1920), (606, 1080));
        assert_eq!(output_size(641, 361), (640, 360));
        assert_eq!(output_size(0, 0), (2, 2));
    }

    #[derive(Debug, Default)]
    struct DeviceLog {
        formats: Vec<(u32, u32)>,
        writes: Vec<usize>,
        /// The last write.
        shown: Vec<u8>,
    }

    struct FakeDevice {
        capability: Capability,
        log: Arc<Mutex<DeviceLog>>,
    }

    impl OutputDevice for FakeDevice {
        fn query_capability(&mut self) -> io::Result<Capability> {
            Ok(self.capability)
        }

        fn set_format(&mut self, format: &mut Format) -> io::Result<()> {
            self.log
                .lock()
                .unwrap()
                .formats
                .push((format.pix.width, format.pix.height));
            Ok(())
        }

        fn write_frame(&mut self, frame: &[u8]) -> io::Result<()> {
            let mut log = self.log.lock().unwrap();
            log.writes.push(frame.len());
            log.shown = frame.to_vec();
            Ok(())
        }
    }

    struct FakeOpener {
        driver: &'static str,
        caps: u32,
        log: Arc<Mutex<DeviceLog>>,
    }

    impl DeviceOpener for FakeOpener {
        type Device = FakeDevice;

        fn open(&self, node: &Path) -> io::Result<FakeDevice> {
            if node != Path::new("/dev/video7") {
                return Err(io::Error::new(io::ErrorKind::NotFound, "no such node"));
            }
            let mut capability = Capability::default();
            capability.driver[..self.driver.len()].copy_from_slice(self.driver.as_bytes());
            capability.capabilities = self.caps;
            Ok(FakeDevice {
                capability,
                log: Arc::clone(&self.log),
            })
        }
    }

    fn fake_camera(
        tag: &str,
        driver: &'static str,
        caps: u32,
    ) -> (FakeSys, LoopbackCamera<FakeOpener>, Arc<Mutex<DeviceLog>>) {
        let sys = FakeSys::new(tag);
        sys.load_module().device(7, LINUX_CARD_LABEL, true);
        let log = Arc::new(Mutex::new(DeviceLog::default()));
        let opener = FakeOpener {
            driver,
            caps,
            log: Arc::clone(&log),
        };
        let camera = LoopbackCamera::new(sys.0.clone(), opener);
        (sys, camera, log)
    }

    fn bgra(width: u32, height: u32) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride: width * 4,
            data: Arc::from(vec![200u8; (width * height * 4) as usize].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 30),
        }
    }

    /// Wait for a write of `len` bytes that is not the Open Record picture.
    fn wait_for_program(log: &Mutex<DeviceLog>, len: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !{
            let log = log.lock().unwrap();
            log.shown.len() == len && log.shown[0] != BACKGROUND_LUMA
        } {
            assert!(Instant::now() < deadline, "timed out waiting for writes");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn frames_are_written_as_yuyv_at_the_size_fixed_by_the_first_frame() {
        let (_sys, camera, log) =
            fake_camera("write", LOOPBACK_DRIVER, CAP_VIDEO_OUTPUT | CAP_READWRITE);
        assert_eq!(camera.status(), VirtualCameraStatus::Ready);
        camera.push_frame(&bgra(64, 36)).unwrap(); // stopped: dropped
        camera.start(&CameraName::default()).unwrap();
        camera.start(&CameraName::default()).unwrap();
        assert_eq!(camera.status(), VirtualCameraStatus::Running);

        // Before the program has a picture, the camera shows Open Record's.
        let card = |width, height| {
            let format = MediaFormat::new(width, height, Fourcc::Yuy2, 30, 1);
            let mut card = vec![0; format.frame_len().unwrap()];
            assert!(placeholder::fill(&format, &mut card));
            card
        };
        assert!(log.lock().unwrap().shown == card(1920, 1080));

        camera.push_frame(&bgra(2400, 1200)).unwrap();
        wait_for_program(&log, 1920 * 960 * 2);
        camera.push_frame(&bgra(64, 36)).unwrap();
        camera.stop().unwrap();
        camera.stop().unwrap();
        assert_eq!(camera.status(), VirtualCameraStatus::Ready);

        let log = log.lock().unwrap();
        assert_eq!(log.formats, [(1920, 1080), (1920, 960)]);
        let of_the_first = log.writes.iter().skip_while(|len| **len == 1920 * 1080 * 2);
        assert!(of_the_first.clone().count() >= 2);
        assert!(of_the_first.clone().all(|len| *len == 1920 * 960 * 2));
        // And it is what a program that still watches keeps.
        assert!(log.shown == card(1920, 960));
    }

    #[test]
    fn devices_that_are_not_loopback_outputs_are_refused() {
        let (_sys, camera, _) = fake_camera("driver", "uvcvideo", CAP_VIDEO_OUTPUT | CAP_READWRITE);
        let error = camera
            .start(&CameraName::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains("not a v4l2loopback device"), "{error}");

        let (_sys, camera, _) = fake_camera("busy", LOOPBACK_DRIVER, CAP_READWRITE);
        let error = camera
            .start(&CameraName::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains("another program"), "{error}");
        assert_eq!(camera.status(), VirtualCameraStatus::Ready);
    }

    #[test]
    fn push_frame_refuses_gpu_and_invalid_frames() {
        let (_sys, camera, _) =
            fake_camera("push", LOOPBACK_DRIVER, CAP_VIDEO_OUTPUT | CAP_READWRITE);
        camera.start(&CameraName::default()).unwrap();
        let gpu = VideoFrame::Gpu {
            format: PixelFormat::Bgra8,
            width: 64,
            height: 36,
            handle: GpuTextureHandle {
                backend: "test",
                resource: Arc::new(()),
            },
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 30),
        };
        assert!(matches!(
            camera.push_frame(&gpu),
            Err(ApplicationError::NotImplemented(_))
        ));
        assert!(matches!(
            camera.push_frame(&gpu),
            Err(ApplicationError::NotImplemented(_))
        ));
        let short = VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 64,
            height: 36,
            stride: 64,
            data: Arc::from(vec![0u8; 10].into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 30),
        };
        assert!(matches!(
            camera.push_frame(&short),
            Err(ApplicationError::Adapter(_))
        ));
        camera.stop().unwrap();
    }

    #[test]
    fn a_missing_module_is_reported_as_not_installed() {
        let sys = FakeSys::new("missing");
        let camera = LoopbackCamera::new(
            sys.0.clone(),
            FakeOpener {
                driver: LOOPBACK_DRIVER,
                caps: 0,
                log: Arc::default(),
            },
        );
        match camera.status() {
            VirtualCameraStatus::NotInstalled { reason } => {
                assert!(reason.contains("card_label=\"Open Record\""), "{reason}");
            }
            other => panic!("{other:?}"),
        }
        assert!(camera.start(&CameraName::default()).is_err());
    }
}
