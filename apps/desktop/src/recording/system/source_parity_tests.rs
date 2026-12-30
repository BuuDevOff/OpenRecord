//! Every kind of source on every canvas the app builds (ADR-0332): the
//! Production preview, the studio's Program view (the projectors are the
//! same function), the program of Record and Go Live with and without
//! NVENC (the canvases beside it are the same functions) and the virtual
//! camera's canvas, over the active scene and over the studio's Program.
//! Each is made by the app's own function and must draw what the others
//! draw; [`shows`] names what each kind gives here and, for one that has
//! no picture, why.
//!
//! The program and the camera compose on WARP, the previews and the camera
//! of a computer without a graphics device on the CPU. The one address read
//! is a port of this computer that nothing serves. No device is listed or
//! opened (the cameras are a stand-in's), no
//! plugin runs, no display or window is captured (those named are not
//! there), and nothing is encoded.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures::executor::block_on;
use openrecord_application::ports::capture::{
    VideoCaptureConfig, VideoCapturePort, VideoCaptureSourceDescriptor,
};
use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::ports::plugin_pictures::PluginSourceProblem;
use openrecord_application::ports::program::{NotDrawn, PreviewStatus, ProgramPreview};
use openrecord_application::ports::video_devices::capture::NoVideoDeviceCapture;
use openrecord_application::ports::video_devices::{
    VideoDeviceCatalog, VideoDeviceError, VideoDeviceId, VideoDeviceInfo, VideoDeviceMode,
};
use openrecord_application::ports::virtual_camera::CameraFeedFormat;
use openrecord_application::services::program_canvas::{FollowedProgram, ProgramCanvas};
use openrecord_application::services::program_preview::{PreviewPorts, ProgramPreviewService};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::source_status::SourceReconnects;
use openrecord_application::services::studio::StudioService;
use openrecord_application::services::video_devices::{DeviceProblem, VideoDeviceFeeds};
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuPreviewRenderer;
use openrecord_domain::canvas::Size;
use openrecord_domain::chat::{ChatAuthor, ChatMessage, Segment, UnixMillis};
use openrecord_domain::ids::SourceId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::source::{
    CaptureTarget, MediaPlaylist, NetworkSource, Slides, Slideshow, SourceKind, SourceKindTag,
    SourceRegion, VideoFile,
};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
use openrecord_media_core::{ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock};
use openrecord_ui::UiServices;

use super::super::plan::VideoPath;
use super::camera::canvas_on;
use super::canvases::Captures;
use super::{assemble_scene, software_scene, DisplayBackend, SceneShape, SceneSource};
use crate::preview_media::PreviewMedia;
use crate::recording::graphics::{AdapterPreference, Device};
use crate::scene_inputs::stand_ins;
use crate::widgets::Widgets;

/// Generous: WARP is slow on a loaded machine.
const LONGEST: Duration = Duration::from_secs(90);

/// What a kind of source gives on a canvas in this test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shows {
    /// Its picture.
    Drawn,
    /// Its picture, with nothing on it until something arrives.
    Blank,
    /// Nothing, and nothing to say: it is heard.
    Heard,
    /// No picture, and why. What draws the kind was asked and answered.
    Absent(&'static str),
}

/// What every canvas must show of a source of `tag` made by [`sources`].
/// A new kind of source does not compile until it is said here.
fn shows(tag: SourceKindTag) -> Shows {
    match tag {
        SourceKindTag::Display => Shows::Absent(super::scene_inputs_tests::absent().0),
        SourceKindTag::Window => Shows::Absent(super::scene_inputs_tests::absent().1),
        SourceKindTag::VideoDevice => Shows::Absent(DeviceProblem::NotConnected.reason()),
        SourceKindTag::Image
        | SourceKindTag::Color
        | SourceKindTag::Text
        | SourceKindTag::Slideshow
        | SourceKindTag::VideoFile
        | SourceKindTag::MediaPlaylist
        // Its page's process is a thread of the tests.
        | SourceKindTag::Browser
        // The chat of the views holds a message.
        | SourceKindTag::ChatWidget => Shows::Drawn,
        // No alert is waiting.
        SourceKindTag::AlertWidget => Shows::Blank,
        SourceKindTag::AudioFile => Shows::Heard,
        // Nothing listens at the address: it was asked.
        SourceKindTag::Network => Shows::Absent("The address could not be opened."),
        // No plugin host is open: the plugins of the app were asked.
        SourceKindTag::Plugin => Shows::Absent(PluginSourceProblem::NotRunning.reason()),
    }
}

/// A device list without any device.
#[derive(Debug)]
struct NoDevicesListed;

impl VideoDeviceCatalog for NoDevicesListed {
    fn backend_id(&self) -> &'static str {
        "empty"
    }

    fn devices(&self) -> Result<Vec<VideoDeviceInfo>, VideoDeviceError> {
        Ok(Vec::new())
    }

    fn modes(&self, _id: &VideoDeviceId) -> Result<Vec<VideoDeviceMode>, VideoDeviceError> {
        Err(VideoDeviceError::NotFound)
    }
}

/// A folder of the system's temporary directory holding one image,
/// removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("openrecord-parity-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("slide.bmp"), white_bmp()).unwrap();
        Self(folder)
    }

    fn image(&self) -> String {
        text_of(&self.0.join("slide.bmp"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn text_of(path: &Path) -> String {
    path.to_str().expect("a UTF-8 path").to_owned()
}

/// A white 320 × 180 24-bit BMP: large enough to be seen in a preview.
fn white_bmp() -> Vec<u8> {
    let (width, height) = (320_u32, 180_u32);
    let pixels = width * height * 3;
    let mut data = b"BM".to_vec();
    data.extend_from_slice(&(54 + pixels).to_le_bytes());
    data.extend_from_slice(&[0; 4]);
    data.extend_from_slice(&54_u32.to_le_bytes());
    data.extend_from_slice(&40_u32.to_le_bytes());
    data.extend_from_slice(&width.to_le_bytes());
    data.extend_from_slice(&height.to_le_bytes());
    data.extend_from_slice(&1_u16.to_le_bytes());
    data.extend_from_slice(&24_u16.to_le_bytes());
    data.extend_from_slice(&[0; 24]);
    data.resize(data.len() + pixels as usize, 255);
    data
}

/// A short video this system decodes: H.264 on Linux needs a graphics card
/// for it, AV1 does not; Windows may be without its AV1 extension.
fn clip() -> String {
    let file = if cfg!(target_os = "linux") {
        "audio/six_track_av1_aac.mp4"
    } else {
        "nvenc/h264_256x144_10f.mp4"
    };
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    text_of(&fixtures.join(file))
}

/// The sources of `tag` to show, each named: one per way the kind is
/// drawn.
fn sources(
    tag: SourceKindTag,
    scratch: &Scratch,
) -> Vec<(&'static str, SourceKind, Option<SourceRegion>)> {
    let target = |key: &str| {
        Some(CaptureTarget {
            key: key.into(),
            label: "Not there".into(),
        })
    };
    let clip = clip();
    let slideshow = |slides| {
        SourceKind::Slideshow(Slideshow {
            slides,
            ..Slideshow::default()
        })
    };
    match tag {
        SourceKindTag::Display => {
            let display = SourceKind::Display {
                target: target("display:not-connected"),
                cursor: true,
            };
            let region = SourceRegion::new(0, 0, 640, 360);
            vec![
                ("display", display.clone(), None),
                ("display region", display, Some(region)),
            ]
        }
        SourceKindTag::Window => {
            let window = SourceKind::Window {
                target: target("window:not-open"),
                cursor: true,
            };
            vec![("window", window, None)]
        }
        SourceKindTag::VideoDevice => {
            let camera = SourceKind::VideoDevice {
                device: target("camera:not-connected"),
                mode: None,
            };
            vec![("video device", camera, None)]
        }
        SourceKindTag::Browser => {
            let page = crate::browser_pages::tests::page(Size::new(640, 360));
            vec![("browser", page, None)]
        }
        SourceKindTag::Plugin => {
            let plugin = SourceKind::Plugin {
                plugin: target("org.example.not-there"),
                settings: std::collections::BTreeMap::new(),
            };
            vec![("plugin", plugin, None)]
        }
        SourceKindTag::Image => {
            let image = SourceKind::Image {
                file: Some(scratch.image()),
            };
            vec![("image", image, None)]
        }
        SourceKindTag::Slideshow => vec![
            (
                "slideshow of images",
                slideshow(Slides::Files(vec![scratch.image()])),
                None,
            ),
            (
                "slideshow of a folder",
                slideshow(Slides::Folder(text_of(&scratch.0))),
                None,
            ),
        ],
        SourceKindTag::VideoFile => {
            let video = SourceKind::VideoFile(VideoFile {
                file: Some(clip),
                ..VideoFile::default()
            });
            vec![("video file", video, None)]
        }
        SourceKindTag::MediaPlaylist => {
            let playlist = SourceKind::MediaPlaylist(MediaPlaylist {
                files: vec![clip],
                ..MediaPlaylist::default()
            });
            vec![("media playlist", playlist, None)]
        }
        SourceKindTag::Network => {
            // The discard port of this computer, which nothing serves.
            let network = SourceKind::Network(NetworkSource {
                address: Some("http://127.0.0.1:9/live".to_owned()),
            });
            vec![("network stream", network, None)]
        }
        SourceKindTag::AudioFile
        | SourceKindTag::Color
        | SourceKindTag::Text
        | SourceKindTag::ChatWidget
        | SourceKindTag::AlertWidget => vec![(tag.label(), tag.default_kind(), None)],
    }
}

/// One source of [`sources`] in the scene.
struct Placed {
    name: &'static str,
    source: SourceId,
    shows: Shows,
}

/// An active scene of the sources of `tags`.
fn scene_of(
    tags: &[SourceKindTag],
    scratch: &Scratch,
) -> (Arc<SceneService>, Arc<StudioService>, Vec<Placed>) {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Parity")).unwrap();
    scenes.set_active(scene).unwrap();
    let mut placed = Vec::new();
    for &tag in tags {
        for (name, kind, region) in sources(tag, scratch) {
            let (source, _) = scenes.add_source(scene, kind, None).unwrap();
            if region.is_some() {
                scenes.set_source_region(source, region, None).unwrap();
            }
            placed.push(Placed {
                name,
                source,
                shows: shows(tag),
            });
        }
    }
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.set_program(CanvasTarget::Both, scene).unwrap();
    (scenes, studio, placed)
}

/// The reason said for each of `placed` that is not drawn.
fn said(placed: &[Placed], not_drawn: &[NotDrawn]) -> BTreeMap<&'static str, String> {
    placed
        .iter()
        .filter_map(|placed| {
            let entry = not_drawn
                .iter()
                .find(|entry| entry.source == placed.source)?;
            Some((placed.name, entry.reason.clone()))
        })
        .collect()
}

/// The reasons that must be said for `placed`, and how many are drawn.
fn wanted(placed: &[Placed]) -> (BTreeMap<&'static str, String>, usize) {
    let reasons = placed
        .iter()
        .filter_map(|placed| match placed.shows {
            Shows::Absent(reason) => Some((placed.name, reason.to_owned())),
            Shows::Drawn | Shows::Blank | Shows::Heard => None,
        })
        .collect();
    let drawn = placed
        .iter()
        .filter(|placed| matches!(placed.shows, Shows::Drawn | Shows::Blank))
        .count();
    (reasons, drawn)
}

/// Run `port`, whose pictures `canvas` lays out, until it shows what is
/// wanted of `placed`, then say what it shows.
fn check_canvas(
    name: &str,
    port: &dyn VideoCapturePort,
    source: &VideoCaptureSourceDescriptor,
    canvas: &ProgramCanvas,
    placed: &[Placed],
) {
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        ..VideoCaptureConfig::default()
    };
    let queued = config.frame_queue_capacity;
    let mut opened = block_on(port.open(source, config)).expect("it opens");
    opened.session.start().unwrap();
    let wanted = wanted(placed);
    let deadline = Instant::now() + LONGEST;
    let shown = loop {
        let _ = opened.frames.recv_timeout(Duration::from_millis(100));
        let shown = canvas.shown();
        let now = (said(placed, &shown.not_drawn), shown.layers);
        if now == wanted || Instant::now() > deadline {
            break now;
        }
    };
    assert_eq!(shown, wanted, "{name}: reasons and layers drawn");
    // Laid out is not composed: pictures of these layers come too, past
    // those that were waiting to be read.
    for _ in 0..=queued {
        let frame = opened.frames.recv_timeout(LONGEST);
        assert!(frame.is_ok(), "{name}: no picture of what was laid out");
    }
    opened.session.stop().unwrap();
}

/// Run `preview` until it says what is wanted of `placed`, and draws a
/// picture other than its black background when `placed` has one.
fn check_preview(name: &str, preview: &ProgramPreviewService, placed: &[Placed]) {
    let (reasons, _) = wanted(placed);
    let lights = placed.iter().any(|placed| placed.shows == Shows::Drawn);
    preview.start(192, 108);
    let deadline = Instant::now() + LONGEST;
    let (said, lit) = loop {
        std::thread::sleep(Duration::from_millis(5));
        let said = match preview.status() {
            PreviewStatus::Running { not_drawn, .. } => said(placed, &not_drawn),
            _ => BTreeMap::new(),
        };
        let lit = preview.latest().is_some_and(|frame| {
            frame
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[..3].iter().any(|&value| value > 40))
        });
        if (said == reasons && (lit || !lights)) || Instant::now() > deadline {
            break (said, lit);
        }
    };
    preview.stop();
    let names: Vec<_> = placed.iter().map(|placed| placed.name).collect();
    assert_eq!(said, reasons, "{name}: {names:?}");
    assert_eq!(lit, lights, "{name}: {names:?}");
}

/// The Production preview and the studio's Program view of the app, their
/// pictures drawn on the CPU.
fn previews(
    scenes: &Arc<SceneService>,
    studio: &Arc<StudioService>,
) -> [(&'static str, ProgramPreviewService); 2] {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let media =
        PreviewMedia::new(&clock, Arc::new(SourceReconnects::new())).with_widgets(widgets());
    let preview = || {
        let (capture, capture_unavailable) = crate::display_capture(&clock);
        let ports = PreviewPorts {
            capture,
            capture_unavailable,
            images: Arc::new(ImageFileLoader::new()),
            renderer: Arc::new(CpuPreviewRenderer::new()),
        };
        crate::program_preview(Arc::clone(scenes), ports, &media)
    };
    let program = preview()
        .with_program(Arc::clone(studio), StudioCanvas::Pc, Arc::clone(&clock))
        .with_transitions(Arc::new(CpuPreviewRenderer::new()));
    [
        ("the Production preview", preview()),
        ("the studio's Program view", program),
    ]
}

fn no_devices() -> Arc<VideoDeviceFeeds> {
    Arc::new(VideoDeviceFeeds::new(
        Arc::new(NoDevicesListed),
        Arc::new(NoVideoDeviceCapture),
    ))
}

fn scene_source(scenes: &Arc<SceneService>) -> SceneSource {
    SceneSource {
        scenes: Arc::clone(scenes),
        images: Arc::new(ImageFileLoader::new()),
        reconnects: Some(Arc::new(SourceReconnects::new())),
        widgets: Some(widgets()),
    }
}

/// The chat of the views with a message in it, and their alerts.
fn widgets() -> Widgets {
    let services = UiServices::in_memory();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    services.chat.receive(ChatMessage::new(
        PlatformId::new("twitch"),
        UnixMillis::from_millis(i64::try_from(now.as_millis()).unwrap()),
        ChatAuthor::new("nova"),
        [Segment::Text("Hello from the chat".to_owned())],
    ));
    Widgets::of(&services)
}

#[test]
fn record_go_live_and_the_canvases_beside_them_show_every_kind_of_source() {
    let scratch = Scratch::new("program");
    let (scenes, _, placed) = scene_of(&SourceKindTag::ALL, &scratch);
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let device = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let display = DisplayBackend::of_system();
    // The encoders' backends are made with the canvases and never opened.
    for (name, path) in [
        ("with NVENC", VideoPath::NvencH264),
        (
            "with a Media Foundation encoder",
            VideoPath::SystemH264 { hardware: false },
        ),
        ("with the software encoder", VideoPath::SoftwareAv1),
    ] {
        let assemble = match path {
            VideoPath::NvencH264 => assemble_scene,
            VideoPath::SystemH264 { .. } | VideoPath::SoftwareAv1 => software_scene::assemble,
        };
        let shape = SceneShape {
            canvas: CanvasFormat {
                width: 320,
                height: 180,
                pixel_format: PixelFormat::Nv12,
                color_space: ColorSpace::BT709_SDR,
            },
            ..SceneShape::of_path(path)
        };
        let captures = Captures {
            video: Arc::from(display.port(&clock, Some(&device))),
            regions: display.region_port(&clock, Some(&device)),
        };
        let (parts, canvas) = stand_ins::with_devices(no_devices(), || {
            let scene = scene_source(&scenes);
            assemble(&device, captures, &clock, &scene, None, shape)
        });
        check_canvas(
            &format!("Record and Go Live {name}"),
            parts.capture.as_ref(),
            &parts.source,
            &canvas,
            &placed,
        );
    }
}

#[test]
fn the_virtual_camera_shows_every_kind_of_source_the_program_shows() {
    let scratch = Scratch::new("camera");
    let (scenes, studio, placed) = scene_of(&SourceKindTag::ALL, &scratch);
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = FollowedProgram::new(studio, StudioCanvas::Pc);
    let warp = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    for (name, device, program, (width, height)) in [
        ("the camera, active scene", Some(&warp), None, (320, 180)),
        (
            "the camera, Mobile Program",
            Some(&warp),
            Some(&program),
            (180, 320),
        ),
        // A computer without a Direct3D 11 device.
        ("the camera, on the CPU", None, None, (320, 180)),
    ] {
        let format = CameraFeedFormat {
            width,
            height,
            frame_rate: FrameRate::FPS_30,
        };
        let canvas = stand_ins::with_devices(no_devices(), || {
            let scene = scene_source(&scenes);
            canvas_on(device, &scene, &clock, program, format)
        });
        check_canvas(name, &canvas, &canvas.descriptor(), &canvas, &placed);
    }
}

#[test]
fn both_previews_show_every_kind_of_source_the_program_shows() {
    let scratch = Scratch::new("previews");
    // One kind at a time: a preview counts no layers, so a kind is drawn
    // when its picture lights the black canvas.
    for tag in SourceKindTag::ALL {
        let (scenes, studio, placed) = scene_of(&[tag], &scratch);
        let previews = stand_ins::with_devices(no_devices(), || previews(&scenes, &studio));
        for (name, preview) in &previews {
            check_preview(name, preview, &placed);
        }
    }
}
