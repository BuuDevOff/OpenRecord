//! Status, start gating and the frame path, with a fake environment and a
//! fake Media Foundation: nothing here creates a camera or writes to the
//! registry. The data path uses a real `Local\` test ring.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use openrecord_media_core::{ColorSpace, GpuTextureHandle, PixelFormat, Timestamp};

use super::*;
use crate::shared::formats::{Fourcc, MediaFormat};
use crate::shared::ids::TEST_RING_PREFIX;
use crate::shared::ring::{ReadOutcome, RingReader};

const USER: &str = "S-1-5-21-1004336348-1177238915-682003330-1001";
const DLL: &str =
    "C:\\Program Files\\OpenRecord\\VirtualCamera\\openrecord_virtual_camera_source.dll";

#[derive(Debug, Clone)]
struct FakeEnvironment {
    build: Option<u32>,
    server: Option<PathBuf>,
    file_exists: bool,
    allowed: Option<Vec<String>>,
    user: Option<String>,
}

impl FakeEnvironment {
    fn ready() -> Self {
        Self {
            build: Some(26_300),
            server: Some(PathBuf::from(DLL)),
            file_exists: true,
            allowed: Some(vec!["S-1-5-21-1-2-3-500".into(), USER.into()]),
            user: Some(USER.into()),
        }
    }
}

impl Environment for FakeEnvironment {
    fn os_build(&self) -> Option<u32> {
        self.build
    }

    fn registered_server(&self) -> Option<PathBuf> {
        self.server.clone()
    }

    fn file_exists(&self, path: &Path) -> bool {
        self.file_exists && path == Path::new(DLL)
    }

    fn allowed_users(&self) -> Option<Vec<String>> {
        self.allowed.clone()
    }

    fn current_user(&self) -> Option<String> {
        self.user.clone()
    }
}

#[derive(Debug, Default)]
struct Calls {
    started: AtomicU32,
    shut_down: AtomicU32,
    /// The name of every camera created.
    names: Mutex<Vec<String>>,
}

#[derive(Debug)]
struct FakeMf {
    available: Result<(), String>,
    fail_start: Option<String>,
    calls: Arc<Calls>,
    /// When set, `start_camera` reports that it was entered on the first
    /// channel and waits on the second, like a slow Media Foundation.
    gate: Option<(
        crossbeam_channel::Sender<()>,
        crossbeam_channel::Receiver<()>,
    )>,
}

impl FakeMf {
    fn working() -> Self {
        Self {
            available: Ok(()),
            fail_start: None,
            calls: Arc::default(),
            gate: None,
        }
    }
}

#[derive(Debug)]
struct FakeSession(Arc<Calls>);

impl CameraSession for FakeSession {
    fn shutdown(self: Box<Self>) -> Result<(), String> {
        self.0.shut_down.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

impl MfApi for FakeMf {
    fn check(&self) -> Result<(), String> {
        self.available.clone()
    }

    fn start_camera(
        &self,
        request: &CameraRequest,
    ) -> Result<Box<dyn CameraSession>, ApplicationError> {
        self.calls
            .names
            .lock()
            .unwrap()
            .push(request.friendly_name.clone());
        assert_eq!(request.source_clsid, ids::SOURCE_CLSID);
        if let Some((entered, release)) = &self.gate {
            entered.send(()).unwrap();
            release.recv().unwrap();
        }
        if let Some(error) = &self.fail_start {
            return Err(ApplicationError::Adapter(error.clone()));
        }
        self.calls.started.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeSession(Arc::clone(&self.calls))))
    }
}

fn test_names(tag: &str) -> Names {
    let id = format!("{tag}.{}", std::process::id());
    Names {
        ring: format!("{TEST_RING_PREFIX}{id}"),
        writer_mutex: format!("{TEST_RING_PREFIX}{id}.writer"),
    }
}

/// A layout sized for the 640x360 types, so test rings stay small.
fn small_layout() -> Layout {
    Layout::for_max_frame(640 * 360 * 2).unwrap()
}

fn camera(env: FakeEnvironment, mf: FakeMf) -> WindowsVirtualCamera<FakeEnvironment, FakeMf> {
    WindowsVirtualCamera::new(env, mf, test_names("status"), small_layout())
}

fn reason(status: VirtualCameraStatus) -> String {
    match status {
        VirtualCameraStatus::Unsupported { reason } => format!("unsupported: {reason}"),
        VirtualCameraStatus::NotInstalled { reason } => format!("not installed: {reason}"),
        other => format!("{other:?}"),
    }
}

#[test]
fn windows_10_and_missing_media_foundation_are_unsupported() {
    for build in [None, Some(19_045), Some(21_999)] {
        let env = FakeEnvironment {
            build,
            ..FakeEnvironment::ready()
        };
        let status = reason(camera(env, FakeMf::working()).status());
        assert!(
            status.starts_with("unsupported: The virtual camera needs Windows 11"),
            "{status}"
        );
    }
    let mf = FakeMf {
        available: Err("mfsensorgroup.dll has no MFCreateVirtualCamera".into()),
        ..FakeMf::working()
    };
    let status = reason(camera(FakeEnvironment::ready(), mf).status());
    assert!(status.contains("Media Feature Pack"), "{status}");
}

#[test]
fn a_missing_or_incomplete_installation_is_reported_plainly() {
    let cases = [
        (
            FakeEnvironment {
                server: None,
                ..FakeEnvironment::ready()
            },
            "is not installed yet",
        ),
        (
            FakeEnvironment {
                file_exists: false,
                ..FakeEnvironment::ready()
            },
            "is missing",
        ),
        (
            FakeEnvironment {
                allowed: None,
                ..FakeEnvironment::ready()
            },
            "is not set up",
        ),
        (
            FakeEnvironment {
                allowed: Some(vec!["S-1-5-21-1-2-3-500".into(), "not a sid".into()]),
                ..FakeEnvironment::ready()
            },
            "is not set up",
        ),
        (
            FakeEnvironment {
                user: None,
                ..FakeEnvironment::ready()
            },
            "cannot be identified",
        ),
    ];
    for (env, expected) in cases {
        let calls = Arc::new(Calls::default());
        let mf = FakeMf {
            calls: Arc::clone(&calls),
            ..FakeMf::working()
        };
        let camera = camera(env, mf);
        let status = reason(camera.status());
        assert!(status.starts_with("not installed: "), "{status}");
        assert!(status.contains(expected), "{status}");
        // No script to run, no path and no account in the reason.
        for word in ["ps1", "script", "administrator", "\\", USER, "S-1-"] {
            assert!(!status.contains(word), "{status}");
        }
        // start() never reaches Media Foundation unless the status is Ready.
        let error = camera
            .start(&CameraName::default())
            .unwrap_err()
            .to_string();
        assert!(error.contains("virtual camera unavailable"), "{error}");
        assert_eq!(calls.started.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn unsupported_systems_never_reach_media_foundation() {
    let calls = Arc::new(Calls::default());
    let mf = FakeMf {
        calls: Arc::clone(&calls),
        ..FakeMf::working()
    };
    let env = FakeEnvironment {
        build: Some(19_045),
        ..FakeEnvironment::ready()
    };
    let camera = camera(env, mf);
    assert!(camera.start(&CameraName::default()).is_err());
    assert_eq!(calls.started.load(Ordering::SeqCst), 0);
}

#[test]
fn start_and_stop_drive_the_session() {
    let calls = Arc::new(Calls::default());
    let mf = FakeMf {
        calls: Arc::clone(&calls),
        ..FakeMf::working()
    };
    let camera = camera(FakeEnvironment::ready(), mf);
    assert_eq!(camera.status(), VirtualCameraStatus::Ready);
    camera.start(&CameraName::default()).unwrap();
    // A second start, under another name, leaves the running camera.
    camera.start(&CameraName::parse("Studio").unwrap()).unwrap();
    assert_eq!(camera.status(), VirtualCameraStatus::Running);
    assert_eq!(calls.started.load(Ordering::SeqCst), 1);
    assert_eq!(*calls.names.lock().unwrap(), ["Open Record"]);
    camera.stop().unwrap();
    camera.stop().unwrap();
    assert_eq!(camera.status(), VirtualCameraStatus::Ready);
    assert_eq!(calls.shut_down.load(Ordering::SeqCst), 1);

    camera
        .start(&CameraName::parse("Studio cam").unwrap())
        .unwrap();
    assert_eq!(
        *calls.names.lock().unwrap(),
        ["Open Record", "Studio cam"],
        "the camera is created under the name given"
    );
    drop(camera);
    assert_eq!(calls.shut_down.load(Ordering::SeqCst), 2, "Drop shuts down");
}

/// A fake environment the test changes while the camera holds it, as
/// the install step (ADR-0033) changes the machine.
#[derive(Debug, Clone)]
struct Changing(Arc<Mutex<FakeEnvironment>>);

impl Changing {
    fn set(&self, env: FakeEnvironment) {
        *self.0.lock().unwrap() = env;
    }
}

impl Environment for Changing {
    fn os_build(&self) -> Option<u32> {
        self.0.lock().unwrap().os_build()
    }

    fn registered_server(&self) -> Option<PathBuf> {
        self.0.lock().unwrap().registered_server()
    }

    fn file_exists(&self, path: &Path) -> bool {
        self.0.lock().unwrap().file_exists(path)
    }

    fn allowed_users(&self) -> Option<Vec<String>> {
        self.0.lock().unwrap().allowed_users()
    }

    fn current_user(&self) -> Option<String> {
        self.0.lock().unwrap().current_user()
    }
}

#[test]
fn a_start_right_after_an_install_reads_the_installation_again() {
    let nothing = FakeEnvironment {
        server: None,
        allowed: None,
        ..FakeEnvironment::ready()
    };
    let env = Changing(Arc::new(Mutex::new(nothing.clone())));
    let calls = Arc::new(Calls::default());
    let mf = FakeMf {
        calls: Arc::clone(&calls),
        ..FakeMf::working()
    };
    let camera = WindowsVirtualCamera::new(env.clone(), mf, test_names("install"), small_layout());
    let before = reason(camera.status());
    assert!(before.contains("is not installed yet"), "{before}");

    // The install step registers the component and allows this account;
    // the status read just before is still cached, but a start reads the
    // installation again.
    env.set(FakeEnvironment::ready());
    camera.start(&CameraName::default()).unwrap();
    assert_eq!(camera.status(), VirtualCameraStatus::Running);
    camera.stop().unwrap();

    // After a removal, the status follows once the cached facts lapse.
    env.set(nothing);
    std::thread::sleep(INSTALL_CACHE + Duration::from_millis(50));
    let after = reason(camera.status());
    assert!(after.contains("is not installed yet"), "{after}");
    assert_eq!(calls.started.load(Ordering::SeqCst), 1);
}

#[test]
fn status_does_not_wait_for_a_start_inside_media_foundation() {
    let (entered_tx, entered_rx) = crossbeam_channel::bounded(1);
    let (release_tx, release_rx) = crossbeam_channel::bounded(1);
    let mf = FakeMf {
        gate: Some((entered_tx, release_rx)),
        ..FakeMf::working()
    };
    let camera = Arc::new(camera(FakeEnvironment::ready(), mf));
    let starter = {
        let camera = Arc::clone(&camera);
        std::thread::spawn(move || camera.start(&CameraName::default()))
    };
    entered_rx.recv().unwrap();
    // start() holds the state lock and is "inside Media Foundation": the
    // status is answered from another thread without waiting for it.
    let (status_tx, status_rx) = crossbeam_channel::bounded(1);
    let asker = {
        let camera = Arc::clone(&camera);
        std::thread::spawn(move || status_tx.send(camera.status()).unwrap())
    };
    let status = status_rx.recv_timeout(Duration::from_secs(5));
    release_tx.send(()).unwrap();
    assert_eq!(status, Ok(VirtualCameraStatus::Ready));
    starter.join().unwrap().unwrap();
    asker.join().unwrap();
    assert_eq!(camera.status(), VirtualCameraStatus::Running);
    camera.stop().unwrap();
    assert_eq!(camera.status(), VirtualCameraStatus::Ready);
}

#[test]
fn a_failed_start_leaves_the_camera_ready() {
    let mf = FakeMf {
        fail_start: Some(describe_denied()),
        ..FakeMf::working()
    };
    let camera = camera(FakeEnvironment::ready(), mf);
    let error = camera
        .start(&CameraName::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("Privacy & security"), "{error}");
    assert_eq!(camera.status(), VirtualCameraStatus::Ready);
}

fn describe_denied() -> String {
    session::describe(
        "MFCreateVirtualCamera",
        windows::Win32::Foundation::E_ACCESSDENIED,
    )
}

fn bgra(width: u32, height: u32, [b, g, r]: [u8; 3]) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width,
        height,
        stride: width * 4,
        data: Arc::from(
            [b, g, r, 255]
                .repeat((width * height) as usize)
                .into_boxed_slice(),
        ),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 30),
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn frames_reach_a_streaming_reader_in_the_format_it_requested() {
    let names = test_names("data");
    let layout = small_layout();
    // Play the media source: create the ring and stream 640x360 NV12.
    let created = RingMapping::create_for_test(&names.ring, &layout).unwrap();
    let mut reader = RingReader::create(&created, layout).unwrap();
    let format = MediaFormat::new(640, 360, Fourcc::Nv12, 30, 1);
    reader.request(&format, 1);

    let camera =
        WindowsVirtualCamera::new(FakeEnvironment::ready(), FakeMf::working(), names, layout);
    // Stopped: frames are dropped without error.
    camera.push_frame(&bgra(64, 36, [255, 255, 255])).unwrap();
    camera.start(&CameraName::default()).unwrap();

    // The writer connects and reports itself alive even without frames.
    wait_until("the writer heartbeat", || {
        reader.writer_alive(system::now_100ns())
    });

    // No streaming reader: nothing is published.
    camera.push_frame(&bgra(64, 36, [255, 255, 255])).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(reader.latest(), 0);

    reader.set_streaming(true, system::now_100ns());
    let mut out = vec![0u8; format.frame_len().unwrap()];
    wait_until("a published frame", || {
        reader.heartbeat(system::now_100ns());
        camera.push_frame(&bgra(64, 36, [255, 255, 255])).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        matches!(
            reader.read_latest(&format, &mut out),
            ReadOutcome::Frame { .. }
        )
    });
    // A white 16:9 frame fills the 16:9 target: luma 235, neutral chroma.
    assert_eq!(out[0], 235);
    assert_eq!(out[640 * 360 - 1], 235);
    assert!(out[640 * 360..].iter().all(|&c| c == 128));

    // The reader switches to YUY2: the writer follows.
    let yuy2 = MediaFormat::new(640, 360, Fourcc::Yuy2, 30, 1);
    reader.request(&yuy2, 1);
    let mut out = vec![0u8; yuy2.frame_len().unwrap()];
    wait_until("a YUY2 frame", || {
        reader.heartbeat(system::now_100ns());
        camera.push_frame(&bgra(64, 36, [0, 0, 0])).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        // A white frame still queued may arrive first, converted to YUY2.
        matches!(
            reader.read_latest(&yuy2, &mut out),
            ReadOutcome::Frame { .. }
        ) && out[0] == 16
    });
    assert_eq!(&out[..4], &[16, 128, 16, 128]);

    camera.stop().unwrap();
    assert!(!reader.writer_alive(system::now_100ns()));
}

#[test]
fn push_frame_refuses_gpu_and_malformed_frames_while_running() {
    let camera = WindowsVirtualCamera::new(
        FakeEnvironment::ready(),
        FakeMf::working(),
        test_names("push"),
        small_layout(),
    );
    camera.start(&CameraName::default()).unwrap();
    let gpu = VideoFrame::Gpu {
        format: PixelFormat::Bgra8,
        width: 64,
        height: 36,
        handle: GpuTextureHandle {
            backend: "d3d11",
            resource: Arc::new(()),
        },
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 30),
    };
    assert!(matches!(
        camera.push_frame(&gpu),
        Err(ApplicationError::NotImplemented(
            "virtual camera: GPU frames"
        ))
    ));
    let p010 = VideoFrame::Cpu {
        format: PixelFormat::P010,
        width: 64,
        height: 36,
        stride: 128,
        data: Arc::from(vec![0u8; 128 * 54].into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(0, 30),
    };
    assert!(matches!(
        camera.push_frame(&p010),
        Err(ApplicationError::Adapter(_))
    ));
    // No ring exists for these names: a valid frame is accepted and dropped.
    camera.push_frame(&bgra(64, 36, [1, 2, 3])).unwrap();
    camera.stop().unwrap();
}
