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
    kept: Arc<Mutex<Vec<String>>>,
}

impl FakeEnvironment {
    fn ready() -> Self {
        Self {
            build: Some(26_300),
            server: Some(PathBuf::from(DLL)),
            file_exists: true,
            allowed: Some(vec!["S-1-5-21-1-2-3-500".into(), USER.into()]),
            user: Some(USER.into()),
            kept: Arc::default(),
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

    fn kept_cameras(&self) -> Vec<String> {
        self.kept.lock().unwrap().clone()
    }

    fn set_kept_cameras(&self, names: &[String]) -> Result<(), String> {
        *self.kept.lock().unwrap() = names.to_vec();
        Ok(())
    }
}

#[derive(Debug, Default)]
struct Calls {
    started: AtomicU32,
    shut_down: AtomicU32,
    /// The name of every camera created.
    names: Mutex<Vec<String>>,
    /// The name of every camera put in the list without being started.
    listed: Mutex<Vec<String>>,
    /// The name of every camera removed from the list.
    removed: Mutex<Vec<String>>,
    /// Whether the system refuses to keep a camera, or to remove one.
    keeps_none: AtomicBool,
    removes_none: AtomicBool,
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
        if request.lifetime == Lifetime::Kept && self.calls.keeps_none.load(Ordering::SeqCst) {
            return Err(ApplicationError::Adapter("not kept".into()));
        }
        if let Some(error) = &self.fail_start {
            return Err(ApplicationError::Adapter(error.clone()));
        }
        self.calls.started.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(FakeSession(Arc::clone(&self.calls))))
    }

    fn list_camera(&self, request: &CameraRequest) -> Result<(), ApplicationError> {
        assert_eq!(request.lifetime, Lifetime::Kept);
        assert_eq!(request.source_clsid, ids::SOURCE_CLSID);
        if self.calls.keeps_none.load(Ordering::SeqCst) {
            return Err(ApplicationError::Adapter("not kept".into()));
        }
        let name = request.friendly_name.clone();
        self.calls.listed.lock().unwrap().push(name);
        Ok(())
    }

    fn remove_camera(&self, request: &CameraRequest) -> Result<(), ApplicationError> {
        assert_eq!(request.lifetime, Lifetime::Kept);
        if self.calls.removes_none.load(Ordering::SeqCst) {
            return Err(ApplicationError::Adapter("not removed".into()));
        }
        let name = request.friendly_name.clone();
        self.calls.removed.lock().unwrap().push(name);
        Ok(())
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

type FakeCamera = WindowsVirtualCamera<FakeEnvironment, FakeMf>;
type KeptNames = Arc<Mutex<Vec<String>>>;

/// A camera, what it asked of Media Foundation and the names it keeps.
fn kept_camera() -> (FakeCamera, Arc<Calls>, KeptNames) {
    let mf = FakeMf::working();
    let calls = Arc::clone(&mf.calls);
    let env = FakeEnvironment::ready();
    let kept = Arc::clone(&env.kept);
    (camera(env, mf), calls, kept)
}

#[test]
fn a_started_camera_stays_listed_until_it_is_forgotten() {
    let (camera, calls, kept) = kept_camera();
    assert!(!camera.forget().unwrap(), "no camera yet");
    camera.start(&CameraName::default()).unwrap();
    camera.stop().unwrap();
    assert_eq!(*kept.lock().unwrap(), ["Open Record"]);
    assert!(calls.removed.lock().unwrap().is_empty());

    camera.start(&CameraName::default()).unwrap();
    assert!(camera.forget().unwrap());
    assert_eq!(camera.status(), VirtualCameraStatus::Ready, "stopped too");
    assert_eq!(calls.shut_down.load(Ordering::SeqCst), 2);
    assert_eq!(*calls.removed.lock().unwrap(), ["Open Record"]);
    assert!(kept.lock().unwrap().is_empty());
}

#[test]
fn a_name_that_could_not_be_removed_goes_at_the_next_start() {
    let (camera, calls, kept) = kept_camera();
    camera.start(&CameraName::default()).unwrap();
    calls.removes_none.store(true, Ordering::SeqCst);
    assert!(camera.forget().is_err());
    assert_eq!(*kept.lock().unwrap(), ["Open Record"], "still known");

    calls.removes_none.store(false, Ordering::SeqCst);
    camera.start(&CameraName::parse("Desk").unwrap()).unwrap();
    assert_eq!(*calls.removed.lock().unwrap(), ["Open Record"]);
    assert_eq!(*kept.lock().unwrap(), ["Desk"]);
}

#[test]
fn a_system_that_keeps_no_camera_still_runs_one() {
    let (camera, calls, kept) = kept_camera();
    calls.keeps_none.store(true, Ordering::SeqCst);
    camera.start(&CameraName::default()).unwrap();
    assert_eq!(camera.status(), VirtualCameraStatus::Running);
    assert_eq!(calls.started.load(Ordering::SeqCst), 1);
    assert!(kept.lock().unwrap().is_empty(), "nothing to remove later");
}

#[test]
fn a_camera_is_listed_before_it_is_ever_started() {
    let (camera, calls, kept) = kept_camera();
    let name = CameraName::default();
    assert!(camera.list(&name).unwrap());
    assert_eq!(*calls.listed.lock().unwrap(), ["Open Record"]);
    assert_eq!(*kept.lock().unwrap(), ["Open Record"], "for the removal");
    assert_eq!(camera.status(), VirtualCameraStatus::Ready, "and off");
    assert_eq!(calls.started.load(Ordering::SeqCst), 0);

    // Starting it takes the same camera; listing a running one is nothing.
    camera.start(&name).unwrap();
    assert!(camera.list(&name).unwrap());
    assert_eq!(calls.listed.lock().unwrap().len(), 1);
    assert_eq!(*kept.lock().unwrap(), ["Open Record"]);
    assert!(calls.removed.lock().unwrap().is_empty());

    assert!(camera.forget().unwrap());
    assert_eq!(*calls.removed.lock().unwrap(), ["Open Record"]);
}

#[test]
fn listing_another_name_replaces_the_former_one() {
    let (camera, calls, kept) = kept_camera();
    camera.list(&CameraName::default()).unwrap();
    camera.list(&CameraName::parse("Desk").unwrap()).unwrap();
    assert_eq!(*calls.removed.lock().unwrap(), ["Open Record"]);
    assert_eq!(*kept.lock().unwrap(), ["Desk"]);
}

#[test]
fn a_camera_the_system_does_not_keep_is_not_remembered() {
    let (camera, calls, kept) = kept_camera();
    calls.keeps_none.store(true, Ordering::SeqCst);
    assert!(camera.list(&CameraName::default()).is_err());
    assert!(kept.lock().unwrap().is_empty());
    assert_eq!(calls.started.load(Ordering::SeqCst), 0, "no session camera");
}

#[test]
fn nothing_is_listed_without_the_component_or_for_another_account() {
    for env in [
        FakeEnvironment {
            server: None,
            ..FakeEnvironment::ready()
        },
        FakeEnvironment {
            file_exists: false,
            ..FakeEnvironment::ready()
        },
        FakeEnvironment {
            allowed: Some(vec!["S-1-5-21-1-2-3-500".into()]),
            ..FakeEnvironment::ready()
        },
        FakeEnvironment {
            build: Some(19_045),
            ..FakeEnvironment::ready()
        },
    ] {
        let mf = FakeMf::working();
        let calls = Arc::clone(&mf.calls);
        let kept = Arc::clone(&env.kept);
        assert!(!camera(env, mf).list(&CameraName::default()).unwrap());
        assert!(calls.listed.lock().unwrap().is_empty());
        assert!(kept.lock().unwrap().is_empty());
    }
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

    fn kept_cameras(&self) -> Vec<String> {
        self.0.lock().unwrap().kept_cameras()
    }

    fn set_kept_cameras(&self, names: &[String]) -> Result<(), String> {
        self.0.lock().unwrap().set_kept_cameras(names)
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
    let status = status_rx.recv_timeout(Duration::from_secs(30));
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

/// The Open Record picture in `format`.
fn placeholder_of(format: &MediaFormat) -> Vec<u8> {
    let mut picture = vec![0u8; format.frame_len().unwrap()];
    assert!(crate::shared::placeholder::fill(format, &mut picture));
    picture
}

/// The ring outlives Open Record while an application keeps the camera
/// open: what the next Open Record finds in it is replaced before it says
/// that it runs, so that no camera source shows it.
#[test]
fn the_last_picture_of_an_earlier_open_record_is_replaced_before_it_runs() {
    let names = test_names("earlier");
    let layout = small_layout();
    let created = RingMapping::create_for_test(&names.ring, &layout).unwrap();
    let mut reader = RingReader::create(&created, layout).unwrap();
    let format = MediaFormat::new(640, 360, Fourcc::Nv12, 30, 1);
    reader.request(&format, 1);
    reader.set_streaming(true, system::now_100ns());
    let earlier = RingWriter::attach(&created, layout).unwrap();
    let old = vec![200; format.frame_len().unwrap()];
    earlier.publish(&format, &old, system::now_100ns()).unwrap();

    let camera =
        WindowsVirtualCamera::new(FakeEnvironment::ready(), FakeMf::working(), names, layout);
    camera.start(&CameraName::default()).unwrap();
    wait_until("the writer", || reader.writer_alive(system::now_100ns()));
    let mut out = vec![0u8; format.frame_len().unwrap()];
    let read = reader.read_latest(&format, &mut out);
    assert!(matches!(read, ReadOutcome::Frame { .. }), "{read:?}");
    assert!(out == placeholder_of(&format));
    camera.stop().unwrap();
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

    // No streaming reader: no program picture is published, and the ring
    // holds the Open Record one for the next reader.
    camera.push_frame(&bgra(64, 36, [255, 255, 255])).unwrap();
    let mut out = vec![0u8; format.frame_len().unwrap()];
    let stands_by = |reader: &RingReader<_>, out: &mut [u8]| {
        let read = reader.read_latest(&format, out);
        matches!(read, ReadOutcome::Frame { .. }) && out == placeholder_of(&format)
    };
    wait_until("the Open Record picture", || stands_by(&reader, &mut out));

    reader.set_streaming(true, system::now_100ns());
    wait_until("a published frame", || {
        reader.heartbeat(system::now_100ns());
        camera.push_frame(&bgra(64, 36, [255, 255, 255])).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        matches!(
            reader.read_latest(&format, &mut out),
            ReadOutcome::Frame { .. }
        ) && out[0] == 235
    });
    // A white 16:9 frame fills the 16:9 target: luma 235, neutral chroma.
    assert_eq!(out[640 * 360 - 1], 235);
    assert!(out[640 * 360..].iter().all(|&c| c == 128));

    // The application closes the camera: the next one does not find the
    // last picture of this one (ADR-0412).
    reader.set_streaming(false, system::now_100ns());
    wait_until("the Open Record picture again", || {
        stands_by(&reader, &mut out)
    });
    reader.set_streaming(true, system::now_100ns());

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

/// The program canvas's composer for the feed test: a flat NV12 picture
/// whose rows are padded, as a texture read back from the GPU is. The
/// padding is 0, which no row of the picture holds.
#[derive(Debug)]
struct PaddedNv12 {
    canvas: openrecord_application::ports::compositor::CanvasFormat,
    luma: u8,
}

const PADDING: u32 = 64;

impl openrecord_application::ports::compositor::SceneComposer for PaddedNv12 {
    fn canvas(&self) -> openrecord_application::ports::compositor::CanvasFormat {
        self.canvas
    }

    fn compose(
        &mut self,
        _scene: &openrecord_application::ports::compositor::Scene,
        _sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, openrecord_application::ports::compositor::CompositorError> {
        let (width, height) = (self.canvas.width, self.canvas.height);
        let stride = width + PADDING;
        let mut data = vec![0_u8; (stride * (height + height / 2)) as usize];
        for (row, bytes) in data.chunks_mut(stride as usize).enumerate() {
            let value = if row < height as usize {
                self.luma
            } else {
                128
            };
            bytes[..width as usize].fill(value);
        }
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width,
            height,
            stride,
            data: Arc::from(data.into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts,
        })
    }
}

struct NoImages;

impl openrecord_application::ports::program::StillImageLoader for NoImages {
    fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
        Err("No images here.".into())
    }
}

/// A program canvas over an empty active scene, composed by
/// [`PaddedNv12`] at the format asked for, and the formats asked for.
fn padded_canvas() -> (
    openrecord_application::services::virtual_camera::feed::CameraCanvas,
    Arc<Mutex<Vec<openrecord_application::ports::virtual_camera::CameraFeedFormat>>>,
) {
    use openrecord_application::ports::capture::VideoCapturePort;
    use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer};
    use openrecord_application::ports::virtual_camera::CameraFeedFormat;
    use openrecord_application::services::program_canvas::{
        CanvasConfig, CanvasPorts, ProgramCanvas,
    };
    use openrecord_application::services::scene::SceneService;
    use openrecord_media_core::SystemMediaClock;

    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let asked = Arc::new(Mutex::new(Vec::<CameraFeedFormat>::new()));
    let recorded = Arc::clone(&asked);
    let canvas = Arc::new(move |wanted: CameraFeedFormat| {
        recorded.lock().unwrap().push(wanted);
        let canvas = CanvasFormat {
            width: wanted.width,
            height: wanted.height,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        };
        let port = ProgramCanvas::new(
            Arc::clone(&scenes),
            CanvasPorts {
                capture: None,
                capture_unavailable: "No capture here.".into(),
                images: Arc::new(NoImages),
                composer: Arc::new(|canvas| {
                    Ok(Box::new(PaddedNv12 { canvas, luma: 200 }) as Box<dyn SceneComposer>)
                }),
            },
            CanvasConfig {
                canvas,
                background: [0, 0, 0],
            },
            Arc::new(SystemMediaClock::new()),
        );
        Ok(Arc::new(port) as Arc<dyn VideoCapturePort>)
    });
    (canvas, asked)
}

#[test]
fn the_program_feed_reaches_the_ring_at_the_format_the_reader_asked_for() {
    use openrecord_application::ports::virtual_camera::CameraFeedFormat;
    use openrecord_application::services::virtual_camera::feed::{
        CameraFeed, FedVirtualCamera, FeedStatus, FeedTiming,
    };
    use openrecord_media_core::FrameRate;

    let names = test_names("feed");
    let layout = small_layout();
    // Play the media source: create the ring and ask for 640x360 NV12 at
    // 30 frames per second, as the camera DLL does, with no DLL loaded.
    let created = RingMapping::create_for_test(&names.ring, &layout).unwrap();
    let mut reader = RingReader::create(&created, layout).unwrap();
    let format = MediaFormat::new(640, 360, Fourcc::Nv12, 30, 1);
    reader.request(&format, 1);

    let (canvas, asked) = padded_canvas();
    let camera = Arc::new(WindowsVirtualCamera::new(
        FakeEnvironment::ready(),
        FakeMf::working(),
        names,
        layout,
    ));
    let feed = CameraFeed::new(Arc::clone(&camera) as _, canvas).with_timing(FeedTiming {
        poll: Duration::from_millis(10),
        retry: Duration::from_millis(100),
    });
    let camera_with_feed = FedVirtualCamera::with_feed(Arc::clone(&camera) as _, feed);
    assert_eq!(camera_with_feed.feed_format(), None, "stopped");
    camera_with_feed.start(&CameraName::default()).unwrap();

    // Running, but nobody streams yet: nothing is composed.
    wait_until("the writer heartbeat", || {
        reader.writer_alive(system::now_100ns())
    });
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(camera_with_feed.feed_format(), None);
    assert_eq!(camera_with_feed.feed().status(), FeedStatus::Idle);
    assert!(asked.lock().unwrap().is_empty());

    reader.set_streaming(true, system::now_100ns());
    let mut out = vec![0u8; format.frame_len().unwrap()];
    wait_until("a program frame in the ring", || {
        reader.heartbeat(system::now_100ns());
        std::thread::sleep(Duration::from_millis(20));
        matches!(
            reader.read_latest(&format, &mut out),
            ReadOutcome::Frame { .. }
        ) && out[0] == 200
    });
    let wanted = CameraFeedFormat {
        width: 640,
        height: 360,
        frame_rate: FrameRate::FPS_30,
    };
    assert_eq!(asked.lock().unwrap().first(), Some(&wanted));
    assert_eq!(
        camera_with_feed.feed().status(),
        FeedStatus::Feeding { format: wanted }
    );
    // The program's picture, row padding left out.
    let (luma, chroma) = out.split_at(640 * 360);
    assert!(luma.iter().all(|&y| y == 200));
    assert!(chroma.iter().all(|&c| c == 128));
    assert!(camera_with_feed.feed().frames_sent() >= 1);

    // The reader stops streaming: the canvas closes.
    reader.set_streaming(false, system::now_100ns());
    wait_until("the feed idle", || {
        camera_with_feed.feed().status() == FeedStatus::Idle
    });

    camera_with_feed.stop().unwrap();
    assert_eq!(camera_with_feed.feed().status(), FeedStatus::Stopped);
    assert!(!reader.writer_alive(system::now_100ns()));
    assert_eq!(asked.lock().unwrap().len(), 1);
}
