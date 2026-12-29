//! A video device source's menu: the lines it shows for given lists, and
//! the rail listing devices and reading the chosen one's modes through a
//! fake catalog in GPUI's test window (nothing on screen, no camera).

use std::sync::{Arc, Mutex};

use gpui::{px, size, Entity, TestAppContext, VisualTestContext};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::ports::video_devices::{
    DevicePixelFormat, VideoDeviceCatalog, VideoDeviceError, VideoDeviceId, VideoDeviceInfo,
    VideoDeviceMode,
};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::FrameRate;
use openrecord_domain::ids::{SceneItemId, SourceId};
use openrecord_domain::source::{CaptureTarget, SourceKind, VideoModeChoice};

use super::*;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::scenes::menus::{MenuAnchor, MenuKind, MenuLine};
use crate::views::production::scenes::{demo, ScenesRail};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

const SOURCE: SourceId = SourceId::from_raw(2);
/// The Camera item of the sample's active scene, showing [`SOURCE`].
const CAMERA: SceneItemId = SceneItemId::from_raw(21);

fn mode(width: u32, height: u32, fps: u32, format: DevicePixelFormat) -> VideoDeviceMode {
    VideoDeviceMode {
        width,
        height,
        frame_rate: FrameRate { num: fps, den: 1 },
        format,
    }
}

fn webcam() -> Vec<VideoDeviceMode> {
    vec![
        mode(1920, 1080, 5, DevicePixelFormat::Yuy2),
        mode(1920, 1080, 30, DevicePixelFormat::Mjpeg),
        mode(1280, 720, 30, DevicePixelFormat::Mjpeg),
        mode(1280, 720, 10, DevicePixelFormat::Yuy2),
        mode(3840, 2160, 30, DevicePixelFormat::H264),
    ]
}

fn choice(width: u32, height: u32, fps: u32) -> VideoModeChoice {
    VideoModeChoice {
        width,
        height,
        frame_rate: FrameRate { num: fps, den: 1 },
    }
}

fn target(key: &str, label: &str) -> CaptureTarget {
    CaptureTarget {
        key: key.to_owned(),
        label: label.to_owned(),
    }
}

/// The lines as text: entries with their hint, captions in brackets.
fn labels(lines: &[MenuLine]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match line {
            MenuLine::Entry(entry) => match entry.hint {
                Some(hint) => format!("{} [{hint}]", entry.label),
                None => entry.label.clone(),
            },
            MenuLine::Section(title) => format!("# {title}"),
            MenuLine::Caption(text) => format!("({text})"),
            MenuLine::Separator => "---".to_owned(),
        })
        .collect()
}

fn listed() -> Targets {
    Targets::Listed(vec![target("usb-a", "Webcam"), target("usb-b", "Webcam")])
}

fn read(key: &str) -> DeviceModes {
    DeviceModes::Listed {
        key: key.to_owned(),
        modes: webcam(),
    }
}

#[test]
fn without_a_device_only_the_devices_are_listed() {
    let lines = device_lines(SOURCE, None, None, &listed(), &DeviceModes::NotRead);
    assert_eq!(labels(&lines), ["Webcam", "Webcam"]);
    let lines = device_lines(SOURCE, None, None, &Targets::Loading, &DeviceModes::NotRead);
    assert_eq!(labels(&lines), ["(Looking for cameras and capture cards…)"]);
    let none = Targets::Listed(Vec::new());
    let lines = device_lines(SOURCE, None, None, &none, &DeviceModes::NotRead);
    assert_eq!(labels(&lines), ["(No camera or capture card found.)"]);
    let failed = Targets::Failed(error_text(&VideoDeviceError::Unsupported));
    let lines = device_lines(SOURCE, None, None, &failed, &DeviceModes::NotRead);
    assert_eq!(
        labels(&lines),
        ["(Cameras and capture cards are not supported on this system yet.)"]
    );
}

#[test]
fn the_chosen_device_offers_automatic_and_its_sizes_and_rates() {
    let device = target("usb-b", "Webcam");
    let lines = device_lines(SOURCE, Some(&device), None, &listed(), &read("usb-b"));
    assert_eq!(
        labels(&lines),
        [
            "Webcam",
            "Webcam [In use]",
            "# Format",
            "Automatic [In use]",
            "1920×1080, 30 fps",
            "1920×1080, 5 fps",
            "1280×720, 30 fps",
            "1280×720, 10 fps",
            "(Runs in 1920×1080, 30 fps, MJPEG.)",
            "Read the formats again",
        ]
    );
    let lines = device_lines(
        SOURCE,
        Some(&device),
        Some(choice(1280, 720, 30)),
        &listed(),
        &read("usb-b"),
    );
    let lines = labels(&lines);
    assert!(lines.contains(&"Automatic".to_owned()));
    assert!(lines.contains(&"1280×720, 30 fps [In use]".to_owned()));
    assert!(lines.contains(&"(Runs in 1280×720, 30 fps, MJPEG.)".to_owned()));
}

#[test]
fn entries_choose_the_mode_and_automatic() {
    let device = target("usb-b", "Webcam");
    let lines = device_lines(SOURCE, Some(&device), None, &listed(), &read("usb-b"));
    let commands: Vec<Command> = lines
        .iter()
        .filter_map(|line| match line {
            MenuLine::Entry(entry) => Some(entry.command),
            _ => None,
        })
        .collect();
    assert_eq!(commands[0], Command::ChooseTarget(SOURCE, 0));
    assert_eq!(commands[2], Command::VideoMode(SOURCE, None));
    assert_eq!(
        commands[3],
        Command::VideoMode(SOURCE, Some(choice(1920, 1080, 30)))
    );
}

#[test]
fn a_choice_the_device_lost_says_the_closest_is_used() {
    let device = target("usb-a", "Webcam");
    let lines = device_lines(
        SOURCE,
        Some(&device),
        Some(choice(3840, 2160, 60)),
        &listed(),
        &read("usb-a"),
    );
    let lines = labels(&lines);
    assert!(
        lines.contains(&"(The chosen format is not offered: the closest one is used.)".to_owned())
    );
    assert!(lines.contains(&"(Runs in 1920×1080, 30 fps, MJPEG.)".to_owned()));
}

#[test]
fn a_device_that_is_gone_says_so_and_offers_no_format() {
    let device = target("usb-c", "Old webcam");
    let lines = device_lines(SOURCE, Some(&device), None, &listed(), &read("usb-c"));
    assert_eq!(
        labels(&lines),
        ["Webcam", "Webcam", "(The chosen device is not connected.)"]
    );
}

#[test]
fn formats_wait_for_the_read_and_show_its_failure() {
    let device = target("usb-a", "Webcam");
    let reading = DeviceModes::Reading("usb-a".to_owned());
    let lines = labels(&device_lines(
        SOURCE,
        Some(&device),
        None,
        &listed(),
        &reading,
    ));
    assert_eq!(lines.last().unwrap(), "(Reading the device's formats…)");
    // Modes of another device are not this one's.
    let lines = labels(&device_lines(
        SOURCE,
        Some(&device),
        None,
        &listed(),
        &read("usb-b"),
    ));
    assert_eq!(lines.last().unwrap(), "(Reading the device's formats…)");
    let failed = DeviceModes::Failed {
        key: "usb-a".to_owned(),
        reason: error_text(&VideoDeviceError::AccessDenied),
    };
    let lines = labels(&device_lines(
        SOURCE,
        Some(&device),
        None,
        &listed(),
        &failed,
    ));
    assert_eq!(
        lines.last().unwrap(),
        "(Camera access is turned off in the system's privacy settings.)"
    );
    let unreadable = DeviceModes::Listed {
        key: "usb-a".to_owned(),
        modes: vec![mode(1920, 1080, 30, DevicePixelFormat::H264)],
    };
    let lines = labels(&device_lines(
        SOURCE,
        Some(&device),
        None,
        &listed(),
        &unreadable,
    ));
    assert_eq!(
        lines.last().unwrap(),
        "(The device only offers formats Open Record cannot read.)"
    );
}

#[test]
fn errors_never_carry_backend_details() {
    let backend = VideoDeviceError::Backend {
        backend: "fake",
        message: "listing failed with HRESULT 0x80004005".to_owned(),
    };
    assert_eq!(error_text(&backend), "The device could not be read.");
    assert_eq!(
        error_text(&VideoDeviceError::Busy),
        "Another application is using the device."
    );
    assert_eq!(
        error_text(&VideoDeviceError::NotFound),
        "The device is not connected."
    );
}

/// A catalog the test plugs devices into, recording which modes are read.
#[derive(Debug)]
struct FakeCatalog {
    devices: Mutex<Vec<VideoDeviceInfo>>,
    reads: Mutex<Vec<VideoDeviceId>>,
    /// The modes every device has.
    modes: Mutex<Vec<VideoDeviceMode>>,
    /// Whether a view has the devices open, and so knows their modes.
    held: Mutex<bool>,
}

impl FakeCatalog {
    fn new(ids: &[&str]) -> Arc<Self> {
        let catalog = Self {
            devices: Mutex::default(),
            reads: Mutex::default(),
            modes: Mutex::new(webcam()),
            held: Mutex::new(false),
        };
        catalog.plug(ids);
        Arc::new(catalog)
    }

    fn plug(&self, ids: &[&str]) {
        *self.devices.lock().unwrap() = ids
            .iter()
            .map(|id| VideoDeviceInfo {
                id: VideoDeviceId::new(*id),
                name: format!("Camera {id}"),
            })
            .collect();
    }

    fn reads(&self) -> Vec<VideoDeviceId> {
        self.reads.lock().unwrap().clone()
    }
}

impl VideoDeviceCatalog for FakeCatalog {
    fn backend_id(&self) -> &'static str {
        "fake"
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        Ok(self.devices.lock().unwrap().clone())
    }

    fn modes(&self, id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        self.reads.lock().unwrap().push(id.clone());
        Ok(self.modes.lock().unwrap().clone())
    }

    fn known_modes(&self, _id: &VideoDeviceId) -> Option<Vec<VideoDeviceMode>> {
        let held = *self.held.lock().unwrap();
        held.then(|| self.modes.lock().unwrap().clone())
    }
}

struct Opened {
    cx: VisualTestContext,
    rail: Entity<ScenesRail>,
    service: Arc<SceneService>,
}

fn open(catalog: &Arc<FakeCatalog>) -> Opened {
    let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
    let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    services.video_devices = Arc::clone(catalog) as Arc<dyn VideoDeviceCatalog>;
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    Opened { cx, rail, service }
}

impl Opened {
    /// Open the Camera item's menu as the rail does: list, then read.
    fn refresh(&mut self) {
        self.rail.update(&mut self.cx, |rail, cx| {
            rail.refresh_targets_for(MenuKind::Item(ItemOn::pc(CAMERA)), cx);
        });
        self.cx.run_until_parked();
    }

    fn lines(&mut self) -> Vec<String> {
        self.rail.read_with(&self.cx, |rail, _| {
            labels(&rail.menu_lines(MenuKind::Item(ItemOn::pc(CAMERA))))
        })
    }

    fn kind(&self) -> SourceKind {
        self.service.snapshot().source(SOURCE).unwrap().kind.clone()
    }
}

#[test]
fn the_rail_lists_devices_and_reads_only_the_chosen_ones_modes() {
    let catalog = FakeCatalog::new(&["usb-a", "usb-b"]);
    let mut opened = open(&catalog);

    // No device chosen: the devices are listed, no mode is read.
    opened.refresh();
    let lines = opened.lines();
    assert!(lines.contains(&"Camera usb-a".to_owned()));
    assert!(lines.contains(&"Camera usb-b".to_owned()));
    assert_eq!(catalog.reads(), Vec::new());

    // Choosing the second device keeps Automatic.
    opened.rail.update(&mut opened.cx, |rail, cx| {
        rail.choose_target(SOURCE, 1, cx);
    });
    assert_eq!(
        opened.kind(),
        SourceKind::VideoDevice {
            device: Some(target("usb-b", "Camera usb-b")),
            mode: None,
        }
    );

    // Opening the menu again reads that device's modes, and only those.
    opened.refresh();
    assert_eq!(catalog.reads(), vec![VideoDeviceId::new("usb-b")]);
    let lines = opened.lines();
    assert!(lines.contains(&"Camera usb-b [In use]".to_owned()));
    assert!(lines.contains(&"Automatic [In use]".to_owned()));
    assert!(lines.contains(&"(Runs in 1920×1080, 30 fps, MJPEG.)".to_owned()));

    // A size and rate is kept on the source; the modes are not read again.
    opened.rail.update(&mut opened.cx, |rail, cx| {
        rail.set_video_mode(SOURCE, Some(choice(1280, 720, 30)), cx);
    });
    assert_eq!(
        opened.kind(),
        SourceKind::VideoDevice {
            device: Some(target("usb-b", "Camera usb-b")),
            mode: Some(choice(1280, 720, 30)),
        }
    );
    opened.refresh();
    assert_eq!(catalog.reads().len(), 1);
    assert!(opened
        .lines()
        .contains(&"1280×720, 30 fps [In use]".to_owned()));

    // Unplugged: the menu says so and offers no format.
    catalog.plug(&["usb-a"]);
    opened.refresh();
    let lines = opened.lines();
    assert!(lines.contains(&"(The chosen device is not connected.)".to_owned()));
    assert!(!lines.contains(&"# Format".to_owned()));

    // Plugged back, on a slower port: its formats are read again.
    *catalog.modes.lock().unwrap() = slower();
    catalog.plug(&["usb-a", "usb-b"]);
    opened.refresh();
    assert!(opened
        .lines()
        .contains(&"(Runs in 640×480, 30 fps, YUY2.)".to_owned()));
    assert_eq!(catalog.reads().len(), 2);
}

/// The formats the camera has on a slower port.
fn slower() -> Vec<VideoDeviceMode> {
    vec![mode(640, 480, 30, DevicePixelFormat::Yuy2)]
}

/// The Camera item's source uses the device `usb-a`, whose formats were
/// read.
fn chosen(catalog: &Arc<FakeCatalog>) -> Opened {
    let mut opened = open(catalog);
    let kind = SourceKind::VideoDevice {
        device: Some(target("usb-a", "Camera usb-a")),
        mode: None,
    };
    opened.service.set_source_kind(SOURCE, kind, None).unwrap();
    opened.cx.run_until_parked();
    opened.refresh();
    assert!(opened
        .lines()
        .contains(&"(Runs in 1920×1080, 30 fps, MJPEG.)".to_owned()));
    opened
}

/// Replugged on another port between two openings of the menu, while a
/// scene shows it: whoever has it open read its new formats.
#[test]
fn the_formats_of_a_camera_on_screen_are_its_own_at_each_opening() {
    let catalog = FakeCatalog::new(&["usb-a"]);
    let mut opened = chosen(&catalog);
    *catalog.modes.lock().unwrap() = slower();
    *catalog.held.lock().unwrap() = true;
    opened.refresh();
    let lines = opened.lines();
    assert!(lines.contains(&"640×480, 30 fps".to_owned()), "{lines:?}");
    assert!(!lines.contains(&"1920×1080, 30 fps".to_owned()));
    assert_eq!(catalog.reads().len(), 1, "no device was opened for it");
}

#[test]
fn the_formats_are_read_again_when_the_user_asks_and_the_menu_stays() {
    let catalog = FakeCatalog::new(&["usb-a"]);
    let mut opened = chosen(&catalog);
    *catalog.modes.lock().unwrap() = slower();
    // Nothing tells that it moved: opening the menu opens no camera.
    opened.refresh();
    assert_eq!(catalog.reads().len(), 1);
    opened.rail.update_in(&mut opened.cx, |rail, window, cx| {
        let from = rail.focus.sources.clone();
        let menu = MenuKind::Item(ItemOn::pc(CAMERA));
        rail.open_menu(menu, MenuAnchor::Element, from, cx);
        rail.run_command(Command::ReadFormats(SOURCE), window, cx);
        assert!(rail.menu.is_some(), "it shows them");
    });
    opened.cx.run_until_parked();
    assert_eq!(catalog.reads().len(), 2);
    assert!(opened.lines().contains(&"640×480, 30 fps".to_owned()));
}
