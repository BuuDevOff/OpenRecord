//! The canvases beside the program: made on the program's device with its
//! capture port, at their own canvas, composing the Program of the
//! studio canvas of their mode, and refused without a scene on air. Planning only, on the
//! WARP software rasterizer: no capture is opened, no encoder, no GPU of
//! the machine, and nothing is probed while the app is assembled.

use std::sync::Arc;

use crate::recording::graphics::{AdapterPreference, Device};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::muxing::MuxingPort;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::multi_canvas::{
    CanvasOutputs, CanvasPipelines, CanvasRefusal,
};
use openrecord_application::services::program_canvas::FollowedProgram;
use openrecord_application::services::program_output::{ProgramLauncher, ProgramOutputs};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::canvas::{CanvasMode, CanvasSet, CanvasSettings, ConfiguredCanvas, Size};
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_muxing::Muxer;

use super::super::super::plan::VideoPath;
use super::super::prepared::KeptDevice;
use super::super::{DisplayBackend, EncoderChoice, Prepared, SceneSource, SystemProgram};
use super::{launchers_beside, NO_SCENE_BESIDE};

/// A scene of one colour, on air on both studio canvases.
struct OnAir {
    scenes: Arc<SceneService>,
    studio: Arc<StudioService>,
    /// The PC canvas's Program, which the program follows.
    followed: FollowedProgram,
}

fn on_air() -> OnAir {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("On air")).unwrap();
    scenes.set_active(scene).unwrap();
    scenes
        .add_source(scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    let studio = Arc::new(StudioService::new(Arc::clone(&scenes)));
    studio.pick_scene(CanvasTarget::Both, scene).unwrap();
    let followed = FollowedProgram::new(Arc::clone(&studio), StudioCanvas::Pc);
    OnAir {
        scenes,
        studio,
        followed,
    }
}

/// The app's program, built as the composition root builds it: nothing
/// probed.
fn program(s: &OnAir, preferences: &Arc<InMemoryPreferencesStore>) -> SystemProgram {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    SystemProgram::new(EncoderChoice::Auto, None, clock)
        .with_program(s.followed.clone())
        .with_scene(SceneSource {
            scenes: Arc::clone(&s.scenes),
            images: Arc::new(ImageFileLoader::new()),
            reconnects: None,
            widgets: None,
        })
        .with_canvases(Arc::clone(preferences) as Arc<dyn PreferencesStore>)
        .sharing_captures(Arc::clone(preferences) as Arc<dyn PreferencesStore>)
}

/// `program` as probed on a machine with NVENC, on the WARP device.
fn probed_with_nvenc(program: &SystemProgram) -> Arc<Device> {
    let device = Device::create(AdapterPreference::Warp).expect("WARP ships with Windows");
    let prepared = Prepared {
        path: VideoPath::NvencH264,
        device: Some(Arc::clone(&device).into()),
        display: DisplayBackend::IN_TESTS,
        encoder: None,
        scene_device: KeptDevice::on(AdapterPreference::Warp),
        passed: Vec::new(),
    };
    program.prepared.keep(prepared);
    device
}

fn mobile(set: &CanvasSet) -> &ConfiguredCanvas {
    &set.canvases()[1]
}

#[test]
fn a_mobile_canvas_beside_the_program_follows_the_mobile_program() {
    let s = on_air();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let program = program(&s, &preferences);
    let set = CanvasSet::standard();
    let canvas = |id| program.followed_beside(id).map(|program| program.canvas());
    assert_eq!(canvas(set.canvases()[0].id()), Some(StudioCanvas::Pc));
    assert_eq!(canvas(mobile(&set).id()), Some(StudioCanvas::Mobile));
    // A square canvas composes the PC Program, as the program does.
    let mut square = CanvasSet::standard();
    let id = mobile(&square).id();
    square
        .set_settings(
            id,
            CanvasSettings {
                mode: CanvasMode::Square,
                size: Size::new(1080, 1080),
                ..mobile(&set).settings()
            },
        )
        .unwrap();
    preferences.save_canvas_set(Some(&square)).unwrap();
    assert_eq!(canvas(id), Some(StudioCanvas::Pc));
    // Without a studio there is nothing to follow.
    let alone = SystemProgram::new(EncoderChoice::Auto, None, Arc::new(SystemMediaClock::new()));
    assert!(alone.followed_beside(id).is_none());
}

/// The canvases beside the program draw the chat and the alerts the
/// program draws (ADR-0331).
#[test]
fn a_canvas_beside_the_program_draws_the_widgets_of_the_program() {
    use openrecord_ui::UiServices;

    let s = on_air();
    let services = UiServices::in_memory();
    let mut program = program(&s, &Arc::new(InMemoryPreferencesStore::default()));
    program.scene.as_mut().expect("a scene").widgets = Some(crate::widgets::Widgets::of(&services));
    probed_with_nvenc(&program);
    let held = (
        Arc::strong_count(&services.chat),
        Arc::strong_count(&services.alerts),
    );
    let beside = program
        .beside(mobile(&CanvasSet::standard()))
        .expect("composed beside the program with NVENC");
    assert!(beside.scene.as_ref().expect("a scene").widgets.is_some());
    assert_eq!(Arc::strong_count(&services.chat), held.0 + 1);
    assert_eq!(Arc::strong_count(&services.alerts), held.1 + 1);
}

#[test]
fn a_canvas_beside_the_program_shares_its_device_and_capture_at_its_own_shape() {
    let s = on_air();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let program = program(&s, &preferences);
    let device = probed_with_nvenc(&program);
    let set = CanvasSet::standard();
    let beside = program
        .beside(mobile(&set))
        .expect("composed beside the program with NVENC");

    let prepared = beside.prepared.get().expect("prepared from the program's");
    assert_eq!(prepared.path, VideoPath::NvencH264);
    assert!(Arc::ptr_eq(&prepared.device().unwrap(), &device));
    assert!(Arc::ptr_eq(
        beside.shared_capture.as_ref().unwrap(),
        program.shared_capture.as_ref().unwrap()
    ));
    // One port for both, made once.
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let shared = program.shared_capture.as_ref().unwrap();
    let first = shared.ports(DisplayBackend::IN_TESTS, &clock, &device);
    let again =
        beside
            .shared_capture
            .as_ref()
            .unwrap()
            .ports(DisplayBackend::IN_TESTS, &clock, &device);
    assert!(Arc::ptr_eq(&first.video, &again.video));
    assert!(Arc::ptr_eq(&first.regions, &again.regions));
    // Made again for the device that replaces a lost one.
    let replacement = Device::create(AdapterPreference::Warp).unwrap();
    let ports = |device| shared.ports(DisplayBackend::IN_TESTS, &clock, device);
    let remade = ports(&replacement);
    assert!(!Arc::ptr_eq(&first.video, &remade.video));
    assert!(Arc::ptr_eq(&remade.video, &ports(&replacement).video));

    // The device that replaces a lost one is the canvas's too.
    program.prepared.keep(Prepared {
        path: VideoPath::NvencH264,
        device: Some(Arc::clone(&replacement).into()),
        display: DisplayBackend::IN_TESTS,
        encoder: None,
        scene_device: KeptDevice::on(AdapterPreference::Warp),
        passed: Vec::new(),
    });
    let prepared = beside.prepared.get().expect("shared with the program");
    assert!(Arc::ptr_eq(&prepared.device().unwrap(), &replacement));

    // The Mobile canvas's own size and rate; the program keeps the PC's.
    let shape = beside.scene_shape(VideoPath::NvencH264);
    assert_eq!((shape.canvas.width, shape.canvas.height), (1080, 1920));
    let pc = program.scene_shape(VideoPath::NvencH264);
    assert_eq!((pc.canvas.width, pc.canvas.height), (1920, 1080));
    assert_eq!(
        ProgramLauncher::setup(&beside).unwrap(),
        "The active scene, 1080×1920 at 60 fps, H.264 (NVENC)."
    );
}

#[test]
fn a_canvas_beside_the_program_with_no_scene_on_air_does_not_fall_back_to_the_display() {
    let s = on_air();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let program = program(&s, &preferences);
    probed_with_nvenc(&program);
    // The Mobile canvas puts an empty scene on air: it is black.
    let empty = s.scenes.add_scene(Some("Empty")).unwrap();
    s.studio
        .pick_scene(CanvasTarget::One(StudioCanvas::Mobile), empty)
        .unwrap();
    let set = CanvasSet::standard();
    let beside = program.beside(mobile(&set)).unwrap();
    let said = ProgramLauncher::setup(&beside).unwrap();
    assert!(said.starts_with("The active scene"), "{said}");
    // No scene is left.
    s.studio.leave();
    for scene in s.scenes.snapshot().scenes().iter().map(|scene| scene.id) {
        s.scenes.remove_scene(scene).unwrap();
    }
    assert_eq!(
        ProgramLauncher::setup(&beside).unwrap_err(),
        NO_SCENE_BESIDE
    );
    let launched =
        beside.launch(openrecord_application::services::program_output::ProgramRate::Recording);
    assert_eq!(launched.unwrap_err(), NO_SCENE_BESIDE);
    // The program itself records the display then.
    let said = ProgramLauncher::setup(&program).unwrap();
    assert!(said.starts_with("Primary display"), "{said}");
}

#[test]
fn without_nvenc_a_canvas_beside_the_program_is_encoded_small() {
    let s = on_air();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let program = program(&s, &preferences);
    program.prepared.keep(Prepared {
        path: VideoPath::SoftwareAv1,
        device: None,
        display: DisplayBackend::IN_TESTS,
        encoder: None,
        scene_device: KeptDevice::on(AdapterPreference::Warp),
        passed: Vec::new(),
    });
    let set = CanvasSet::standard();
    let beside = program.beside(mobile(&set)).expect("composed by Direct3D");
    assert_eq!(
        ProgramLauncher::setup(&beside).unwrap(),
        "The active scene, 360×640 at 30 fps, AV1 (software)."
    );
    // One device composes both, made by the first start.
    let device = |program: &SystemProgram| {
        let prepared = program.prepared.get().unwrap();
        prepared.composer().expect("WARP ships with Windows")
    };
    assert!(Arc::ptr_eq(&device(&program), &device(&beside)));
}

#[test]
fn assembling_the_canvases_probes_nothing_and_opens_nothing() {
    let s = on_air();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let program = Arc::new(program(&s, &preferences));
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as Arc<dyn ProgramLauncher>,
        Arc::new(Muxer::default()) as Arc<dyn MuxingPort>,
    ));
    let pipelines = CanvasPipelines::new(
        Arc::clone(&preferences) as Arc<dyn PreferencesStore>,
        Arc::clone(&program),
        outputs,
        Arc::new(Muxer::default()) as Arc<dyn MuxingPort>,
        launchers_beside(Arc::clone(&program)),
    );
    assert!(program.prepared.get().is_none(), "nothing probed");
    assert!(
        program
            .shared_capture
            .as_ref()
            .is_some_and(|shared| !shared.is_made()),
        "no capture port made"
    );
    // The PC canvas is the program's own; nothing else is made yet.
    let pc = CanvasSet::standard().canvases()[0].id();
    assert!(pipelines.outputs(pc).is_ok());
    assert_eq!(
        pipelines.made(),
        Vec::<openrecord_domain::ids::CanvasId>::new()
    );
    assert!(program.prepared.get().is_none(), "still nothing probed");

    // Without NVENC the canvas is made the same way, no device with it.
    program.prepared.keep(Prepared {
        path: VideoPath::SoftwareAv1,
        device: None,
        display: DisplayBackend::IN_TESTS,
        encoder: None,
        scene_device: KeptDevice::on(AdapterPreference::Warp),
        passed: Vec::new(),
    });
    let mobile_id = CanvasSet::standard().canvases()[1].id();
    assert!(pipelines.outputs(mobile_id).is_ok());
    assert_eq!(pipelines.made(), vec![mobile_id]);
    assert_eq!(
        pipelines
            .outputs(openrecord_domain::ids::CanvasId::from_raw(9))
            .unwrap_err(),
        CanvasRefusal::Unknown
    );
}

/// A recording or a stream of the program and of the Mobile canvas beside
/// it draws each canvas's own items (ADR-0419). Composed on the CPU, at a
/// tenth of the canvases' sizes.
#[test]
fn the_program_and_the_canvas_beside_it_draw_their_own_items() {
    use futures::executor::block_on;
    use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
    use openrecord_application::ports::compositor::SceneComposer;
    use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts};
    use openrecord_compositor::CpuSceneCompositor;

    let s = on_air();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let program = program(&s, &preferences);
    probed_with_nvenc(&program);
    let set = CanvasSet::standard();
    let beside = program.beside(mobile(&set)).expect("composed beside it");
    // A scene of one colour, which both canvases show; two more on Mobile.
    let scene = s.scenes.active().unwrap();
    for _ in 0..2 {
        let colour = SourceKindTag::Color.default_kind();
        s.scenes
            .add_source_to(scene, StudioCanvas::Mobile.into(), colour, None)
            .unwrap();
    }
    let layers = |of: &SystemProgram| {
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let mut format = of.scene_shape(VideoPath::NvencH264).canvas;
        (format.width, format.height) = (format.width / 10, format.height / 10);
        let ports = CanvasPorts {
            capture: None,
            capture_unavailable: "No capture in this test.".into(),
            images: Arc::new(ImageFileLoader::new()),
            composer: Arc::new(|format| {
                CpuSceneCompositor::new(format)
                    .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                    .map_err(|error| error.to_string())
            }),
        };
        let config = CanvasConfig {
            canvas: format,
            background: [0, 0, 0],
        };
        let source = of.scene.as_ref().expect("a scene");
        let canvas = super::super::scene_canvas(
            Arc::clone(&source.scenes),
            of.program.as_ref(),
            ports,
            config,
            Arc::clone(&clock),
        );
        let regions = DisplayBackend::IN_TESTS.region_port(&clock, None);
        let canvas = super::super::with_scene_inputs(canvas, source, regions);
        let config = VideoCaptureConfig::default();
        let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).unwrap();
        opened.session.start().unwrap();
        let wait = std::time::Duration::from_secs(60);
        opened.frames.recv_timeout(wait).expect("a frame");
        opened.session.stop().unwrap();
        (format.width, format.height, canvas.shown().layers)
    };
    assert_eq!(layers(&program), (192, 108, 1));
    assert_eq!(layers(&beside), (108, 192, 3));
}

/// The recording of the program's canvas is composed apart only while its
/// layers over the scenes are not the stream's (ADR-0464), and then leaves
/// out what the stream alone has.
#[test]
fn a_recording_is_composed_apart_only_while_its_layers_are_not_the_stream_s() {
    use openrecord_domain::scene::{LayerOutput, SceneLayer};

    let s = on_air();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let program = Arc::new(program(&s, &preferences));
    probed_with_nvenc(&program);
    let recordings = super::recording_launchers(Arc::clone(&program));
    let set = CanvasSet::standard();
    let (pc, phone) = (&set.canvases()[0], mobile(&set));
    let logo = s.scenes.add_layer_scene("Logo").unwrap();
    s.scenes
        .add_source(logo, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    assert!(!(recordings.differ)(pc));

    let stream_only = SceneLayer {
        in_recording: false,
        on_mobile: false,
        ..SceneLayer::new(logo)
    };
    s.scenes.edit_layer(stream_only, None).unwrap();
    assert!((recordings.differ)(pc));
    assert!(!(recordings.differ)(phone));

    let recording = (recordings.make)(pc).expect("the scene is composed");
    assert_eq!(recording.layers_of, LayerOutput::Recording);
    assert_eq!(program.layers_of, LayerOutput::Stream);
    // Without a scene it shows what the program does, as a stream does.
    assert_eq!(recording.refuses_display(&recording.prepared()), Ok(()));
}
