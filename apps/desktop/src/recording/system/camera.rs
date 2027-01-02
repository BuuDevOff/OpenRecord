//! The program composed for the virtual camera (ADR-0180, TASK.md 7.9g).
//!
//! [`fed_camera`] gives the camera a feed whose canvases compose the
//! active scene, as the program pipeline does (ADR-0061 section 14), at
//! the size and rate the application watching the camera asked for. Each
//! canvas runs on a Direct3D 11 device of the default adapter, with its
//! display and window captures on the same device (displays through DXGI
//! Desktop Duplication, uploaded to it, where this Windows build lacks
//! Windows.Graphics.Capture, ADR-0140); every composed NV12
//! frame is read back once (the camera's writer converts and copies on
//! the CPU), so the camera gets CPU NV12 frames with the GPU's row pitch.
//! Without a device, the CPU compositor composes instead, slowly. Either
//! way each layer passes through its item's filters first, on the same
//! device or CPU (ADR-0127).
//!
//! The camera's canvas is its own: it opens its own captures and is not
//! the program pipeline that Record and Go Live run, so the camera shows
//! the program whether or not they run (ADR-0180 says why). Given the
//! studio's Program, it composes that Program, as Record and Go Live do:
//! the Mobile canvas's when the watching application asks for a
//! portrait picture, the PC canvas's otherwise (ADR-0273), its studio
//! fades and wipes mixed on the canvas's device, or on the CPU without
//! one (ADR-0260).

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    CanvasFormat, SceneComposer, SceneFilterer, TransitionComposer,
};
use openrecord_application::ports::virtual_camera::{CameraFeedFormat, VirtualCameraPort};
use openrecord_application::services::program_canvas::{
    CanvasConfig, CanvasPorts, FollowedProgram, ProgramCanvas, TransitionComposerFactory,
};
use openrecord_application::services::scene::sounds::SoundRank;
use openrecord_application::services::virtual_camera::feed::{CameraCanvas, FedVirtualCamera};
use openrecord_compositor::{CpuSceneCompositor, CpuSceneFilterer};
use openrecord_domain::canvas::Size;
use openrecord_domain::studio::StudioCanvas;
use openrecord_media_core::{ColorSpace, MediaClock, PixelFormat};
use tracing::{error, info};

use super::readback::ReadBack;
use super::{with_scene_inputs, DisplayBackend, SceneSource};
use crate::recording::graphics::{self, AdapterPreference, Device};
use crate::recording::plan::{CAPTURE_UNSUPPORTED, NO_CANVAS};

/// `camera` fed with the active scene of `scene`, or the Program of
/// `program` when given, composed for it on the default adapter and
/// stamped on `clock`. It is the camera port the UI drives;
/// [`FedVirtualCamera::feed`] tells what its feed does.
#[must_use]
pub fn fed_camera(
    camera: Arc<dyn VirtualCameraPort>,
    scene: SceneSource,
    clock: Arc<dyn MediaClock>,
    program: Option<FollowedProgram>,
) -> Arc<FedVirtualCamera> {
    Arc::new(FedVirtualCamera::new(
        camera,
        camera_canvas(AdapterPreference::Default, scene, clock, program),
    ))
}

/// The studio canvas whose Program a camera picture of `format` shows:
/// the Mobile canvas's for a portrait picture, the PC canvas's otherwise.
fn studio_canvas_of(format: CameraFeedFormat) -> StudioCanvas {
    StudioCanvas::of_shape(Size::new(format.width, format.height))
}

/// Makes the camera's canvases on the adapter `preference` picks.
pub(super) fn camera_canvas(
    preference: AdapterPreference,
    scene: SceneSource,
    clock: Arc<dyn MediaClock>,
    program: Option<FollowedProgram>,
) -> CameraCanvas {
    Arc::new(move |format: CameraFeedFormat| {
        let canvas = format_canvas(preference, &scene, &clock, program.as_ref(), format);
        Ok(Arc::new(canvas) as _)
    })
}

/// The camera's canvas for a picture of `format`, on the adapter
/// `preference` picks. Its sources are drawn with the inputs every canvas
/// of the app has ([`with_scene_inputs`], ADR-0332).
pub(super) fn format_canvas(
    preference: AdapterPreference,
    scene: &SceneSource,
    clock: &Arc<dyn MediaClock>,
    program: Option<&FollowedProgram>,
    format: CameraFeedFormat,
) -> ProgramCanvas {
    let device = graphics::card_device(preference)
        .inspect_err(|error| {
            info!(%error, "no Direct3D 11 device: the camera's canvas composes on the CPU");
        })
        .ok();
    canvas_on(device.as_ref(), scene, clock, program, format)
}

/// The camera's canvas for a picture of `format`, composed on `device`,
/// or on the CPU without one.
pub(super) fn canvas_on(
    device: Option<&Arc<Device>>,
    scene: &SceneSource,
    clock: &Arc<dyn MediaClock>,
    program: Option<&FollowedProgram>,
    format: CameraFeedFormat,
) -> ProgramCanvas {
    let canvas = CanvasFormat {
        width: format.width,
        height: format.height,
        pixel_format: PixelFormat::Nv12,
        color_space: ColorSpace::BT709_SDR,
    };
    // Each layer passes through its item's filters on the composer's own
    // device or CPU before it is composed (ADR-0127), as on Record and Go
    // Live.
    let (ports, transitions, filterer): (_, _, Arc<dyn SceneFilterer>) = match device {
        Some(device) => (
            gpu_ports(device, scene, clock),
            gpu_transitions(device),
            Arc::new(super::filterer::DeviceFilterer::new(
                Arc::clone(device),
                canvas,
            )),
        ),
        None => (
            cpu_ports(scene, clock),
            cpu_transitions(),
            Arc::new(CpuSceneFilterer::new()),
        ),
    };
    // Texts, slideshows and video files are drawn as on Record and Go
    // Live.
    let canvas = super::scene_canvas(
        Arc::clone(&scene.scenes),
        program
            .map(|program| program.on(studio_canvas_of(format)))
            .as_ref(),
        ports,
        CanvasConfig {
            canvas,
            background: [0, 0, 0],
        },
        Arc::clone(clock),
    )
    .with_transitions(transitions)
    .with_filterer(filterer)
    // A recording or a stream of the same video is heard first (ADR-0333).
    .with_sound_rank(SoundRank::Camera);
    with_scene_inputs(
        canvas,
        scene,
        DisplayBackend::of_system().region_port(clock, device),
    )
}

/// Captures and a compositor on `device`, read back after each frame.
fn gpu_ports(
    device: &Arc<Device>,
    scene: &SceneSource,
    clock: &Arc<dyn MediaClock>,
) -> CanvasPorts {
    let composer_device = Arc::clone(device);
    CanvasPorts {
        capture: Some(Arc::from(
            DisplayBackend::of_system().port(clock, Some(device)),
        )),
        capture_unavailable: CAPTURE_UNSUPPORTED.to_owned(),
        images: Arc::clone(&scene.images),
        composer: Arc::new(move |format| {
            ReadBack::new(&composer_device, format)
                .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                .map_err(|error| {
                    error!(%error, "the camera's canvas could not be prepared");
                    NO_CANVAS.to_owned()
                })
        }),
    }
}

/// The compositor on `device`, mixing fades and wipes too, its frames
/// read back after each one.
fn gpu_transitions(device: &Arc<Device>) -> TransitionComposerFactory {
    let device = Arc::clone(device);
    Arc::new(move |format| {
        ReadBack::new(&device, format)
            .map(|composer| Box::new(composer) as Box<dyn TransitionComposer>)
            .map_err(|error| {
                error!(%error, "the camera's canvas could not be prepared");
                NO_CANVAS.to_owned()
            })
    })
}

/// The CPU compositor, mixing fades and wipes too.
fn cpu_transitions() -> TransitionComposerFactory {
    Arc::new(|format| {
        CpuSceneCompositor::new(format)
            .map(|composer| Box::new(composer) as Box<dyn TransitionComposer>)
            .map_err(|error| {
                error!(%error, "the camera's canvas could not be prepared");
                NO_CANVAS.to_owned()
            })
    })
}

/// CPU captures and the CPU compositor.
fn cpu_ports(scene: &SceneSource, clock: &Arc<dyn MediaClock>) -> CanvasPorts {
    CanvasPorts {
        capture: Some(Arc::from(DisplayBackend::of_system().port(clock, None))),
        capture_unavailable: CAPTURE_UNSUPPORTED.to_owned(),
        images: Arc::clone(&scene.images),
        composer: Arc::new(|format| {
            CpuSceneCompositor::new(format)
                .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                .map_err(|error| {
                    error!(%error, "the camera's canvas could not be prepared");
                    NO_CANVAS.to_owned()
                })
        }),
    }
}

#[cfg(test)]
#[path = "camera_transition_tests.rs"]
mod transition_tests;

#[cfg(test)]
#[path = "camera_filter_tests.rs"]
mod filter_tests;

#[cfg(test)]
mod tests {
    //! On WARP, never on a hardware adapter; with a fake camera, so no
    //! camera is created and no ring is opened.

    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use openrecord_application::ports::program::StillImageLoader;
    use openrecord_application::ports::virtual_camera::{CameraName, VirtualCameraStatus};
    use openrecord_application::services::scene::SceneService;
    use openrecord_application::services::virtual_camera::feed::{
        CameraFeed, FeedStatus, FeedTiming,
    };
    use openrecord_application::ApplicationError;
    use openrecord_media_core::{FrameRate, SystemMediaClock, VideoFrame};

    use super::*;

    struct NoImages;

    impl StillImageLoader for NoImages {
        fn load(&self, _path: &Path) -> Result<VideoFrame, String> {
            Err("No images here.".into())
        }
    }

    /// A camera watched at 640 × 360, 30 frames per second unless
    /// `unwatched`, that keeps the frames it is given.
    #[derive(Default)]
    struct Watched {
        running: AtomicBool,
        unwatched: bool,
        frames: Mutex<Vec<VideoFrame>>,
    }

    impl VirtualCameraPort for Watched {
        fn status(&self) -> VirtualCameraStatus {
            if self.running.load(Ordering::SeqCst) {
                VirtualCameraStatus::Running
            } else {
                VirtualCameraStatus::Ready
            }
        }

        fn start(&self, _name: &CameraName) -> Result<(), ApplicationError> {
            self.running.store(true, Ordering::SeqCst);
            Ok(())
        }

        fn stop(&self) -> Result<(), ApplicationError> {
            self.running.store(false, Ordering::SeqCst);
            Ok(())
        }

        fn push_frame(&self, frame: &VideoFrame) -> Result<(), ApplicationError> {
            self.frames.lock().unwrap().push(frame.clone());
            Ok(())
        }

        fn feed_format(&self) -> Option<CameraFeedFormat> {
            (self.running.load(Ordering::SeqCst) && !self.unwatched).then_some(CameraFeedFormat {
                width: 640,
                height: 360,
                frame_rate: FrameRate::FPS_30,
            })
        }
    }

    /// An empty active scene.
    fn empty_scene() -> SceneSource {
        let scenes = Arc::new(SceneService::in_memory());
        let scene = scenes.add_scene(Some("Main")).unwrap();
        scenes.set_active(scene).unwrap();
        SceneSource {
            scenes,
            images: Arc::new(NoImages),
            reconnects: None,
            widgets: None,
        }
    }

    #[test]
    fn the_fed_camera_starts_and_stops_with_its_camera_and_composes_nothing_unwatched() {
        // Nobody watches, so no device is made on the default adapter.
        let camera = Arc::new(Watched {
            unwatched: true,
            ..Watched::default()
        });
        let fed = fed_camera(
            Arc::clone(&camera) as _,
            empty_scene(),
            Arc::new(SystemMediaClock::new()),
            None,
        );
        assert_eq!(fed.status(), VirtualCameraStatus::Ready);
        fed.start(&CameraName::default()).unwrap();
        assert_eq!(fed.status(), VirtualCameraStatus::Running);
        assert_eq!(fed.feed_format(), None);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(fed.feed().status(), FeedStatus::Idle);
        fed.stop().unwrap();
        assert_eq!(fed.status(), VirtualCameraStatus::Ready);
        assert_eq!(fed.feed().status(), FeedStatus::Stopped);
        assert!(camera.frames.lock().unwrap().is_empty());
    }

    #[test]
    fn the_camera_gets_the_program_composed_on_the_gpu_and_read_back() {
        let source = empty_scene();
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let camera = Arc::new(Watched::default());
        let program_feed = CameraFeed::new(
            Arc::clone(&camera) as _,
            camera_canvas(AdapterPreference::Warp, source, clock, None),
        )
        .with_timing(FeedTiming {
            poll: Duration::from_millis(10),
            retry: Duration::from_secs(1),
        });
        let fed = FedVirtualCamera::with_feed(Arc::clone(&camera) as _, program_feed);
        fed.start(&CameraName::default()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while camera.frames.lock().unwrap().len() < 3 {
            assert!(
                Instant::now() < deadline,
                "no frames; the feed is {:?}",
                fed.feed().status()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        let status = fed.feed().status();
        fed.stop().unwrap();
        assert!(matches!(status, FeedStatus::Feeding { .. }), "{status:?}");

        let frames = camera.frames.lock().unwrap();
        for frame in frames.iter() {
            let VideoFrame::Cpu {
                format,
                width,
                height,
                stride,
                data,
                color_space,
                ..
            } = frame
            else {
                panic!("a GPU frame reached the camera");
            };
            assert_eq!((*format, *width, *height), (PixelFormat::Nv12, 640, 360));
            assert_eq!(*color_space, ColorSpace::BT709_SDR);
            let stride = *stride as usize;
            assert!(stride >= 640);
            assert!(data.len() >= stride * (360 + 180));
            // An empty scene on black: limited-range black, neutral chroma.
            for row in 0..360 {
                let start = row * stride;
                assert!(
                    data[start..start + 640].iter().all(|&y| y == 16),
                    "row {row}"
                );
            }
            for row in 360..540 {
                let start = row * stride;
                assert!(
                    data[start..start + 640].iter().all(|&c| c == 128),
                    "row {row}"
                );
            }
        }
        // Frames follow each other in time.
        for pair in frames.windows(2) {
            assert!(pair[0].pts().as_nanos().unwrap() <= pair[1].pts().as_nanos().unwrap());
        }
    }

    #[test]
    fn a_portrait_picture_shows_the_mobile_program() {
        let format = |width, height| CameraFeedFormat {
            width,
            height,
            frame_rate: FrameRate::FPS_30,
        };
        assert_eq!(studio_canvas_of(format(640, 360)), StudioCanvas::Pc);
        assert_eq!(studio_canvas_of(format(360, 640)), StudioCanvas::Mobile);
        assert_eq!(studio_canvas_of(format(480, 480)), StudioCanvas::Pc);
    }

    /// A portrait picture draws the Mobile canvas's own items (ADR-0419),
    /// whatever its size, and a landscape one the PC canvas's. Composed on
    /// the CPU.
    #[test]
    fn a_portrait_picture_draws_the_mobile_canvas_s_own_items() {
        use futures::executor::block_on;
        use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
        use openrecord_application::services::studio::StudioService;
        use openrecord_domain::source::SourceKind;

        let source = empty_scene();
        let scene = source.scenes.active().unwrap();
        // White over the whole Mobile canvas; the PC one is black.
        let white = SourceKind::Color {
            rgba: 0xFFFF_FFFF,
            size: StudioCanvas::Mobile.stage(),
        };
        let mobile = StudioCanvas::Mobile.into();
        source
            .scenes
            .add_source_to(scene, mobile, white, None)
            .unwrap();
        let studio = Arc::new(StudioService::new(Arc::clone(&source.scenes)));
        let program = FollowedProgram::new(studio, StudioCanvas::Pc);
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        // The luma of the bottom right corner of a first picture.
        let corner = |width: u32, height: u32| {
            let format = CameraFeedFormat {
                width,
                height,
                frame_rate: FrameRate::FPS_30,
            };
            let canvas = canvas_on(None, &source, &clock, Some(&program), format);
            let config = VideoCaptureConfig {
                frame_rate: format.frame_rate,
                ..VideoCaptureConfig::default()
            };
            let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).unwrap();
            opened.session.start().unwrap();
            let captured = opened.frames.recv_timeout(Duration::from_secs(60));
            let VideoFrame::Cpu { stride, data, .. } = captured.expect("a picture").frame else {
                panic!("the camera gets frames on the CPU");
            };
            opened.session.stop().unwrap();
            data[(height - 1) as usize * stride as usize + width as usize - 1]
        };
        assert!(corner(36, 64) > 200);
        assert!(corner(90, 160) > 200);
        assert!(corner(64, 36) < 30);
    }

    /// Given the studio's Program, the camera shows it rather than the
    /// active scene (ADR-0273): the active scene is empty, the Program a
    /// white colour over the whole picture. Composed on WARP.
    #[test]
    fn the_camera_shows_the_studio_program_rather_than_the_active_scene() {
        use openrecord_application::services::studio::StudioService;
        use openrecord_domain::canvas::Size;
        use openrecord_domain::source::SourceKind;
        use openrecord_domain::studio::CanvasTarget;

        let source = empty_scene();
        let lit = source.scenes.add_scene(Some("Lit")).unwrap();
        let white = SourceKind::Color {
            rgba: 0xFFFF_FFFF,
            size: Size::new(1920, 1080),
        };
        source.scenes.add_source(lit, white, None).unwrap();
        let studio = Arc::new(StudioService::new(Arc::clone(&source.scenes)));
        studio.set_program(CanvasTarget::Both, lit).unwrap();
        let program = FollowedProgram::new(studio, StudioCanvas::Pc);
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let camera = Arc::new(Watched::default());
        let program_feed = CameraFeed::new(
            Arc::clone(&camera) as _,
            camera_canvas(AdapterPreference::Warp, source, clock, Some(program)),
        )
        .with_timing(FeedTiming {
            poll: Duration::from_millis(10),
            retry: Duration::from_secs(1),
        });
        let fed = FedVirtualCamera::with_feed(Arc::clone(&camera) as _, program_feed);
        fed.start(&CameraName::default()).unwrap();
        // The luma in the middle of the last frame.
        let middle = || {
            let frames = camera.frames.lock().unwrap();
            match frames.last() {
                Some(VideoFrame::Cpu { stride, data, .. }) => {
                    Some(data[180 * (*stride as usize) + 320])
                }
                _ => None,
            }
        };
        // Generous: WARP is slow on a loaded machine.
        let deadline = Instant::now() + Duration::from_secs(60);
        while middle().is_none_or(|luma| luma < 200) {
            assert!(
                Instant::now() < deadline,
                "no white frame; last luma {:?}, the feed is {:?}",
                middle(),
                fed.feed().status()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        fed.stop().unwrap();
    }
}
