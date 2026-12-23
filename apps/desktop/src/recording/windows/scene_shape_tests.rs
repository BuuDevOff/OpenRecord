//! The program composes the active scene at the first enabled canvas of
//! the canvas set of Settings > Video (ADR-0130): its size, frame rate and
//! colour reach the canvas, the capture pacing and the encoder, with a
//! keyframe every two seconds. Pure planning: no GPU, encoder or capture.

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::capture::{
    CaptureSourceId, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::program_output::ProgramRate;
use openrecord_domain::canvas::{CanvasColor, CanvasSet, CanvasSetup};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat};

use super::super::plan::{program_plan, VideoPath, FRAME_RATE, KEYFRAME_INTERVAL};
use super::{fps_text, SceneShape};

fn source() -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: CaptureSourceId::new("program-canvas"),
        kind: VideoSourceKind::Canvas,
        display_name: "Program".into(),
        native_resolution: None,
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    }
}

const NVENC: VideoPath = VideoPath::NvencH264;

#[test]
fn without_a_store_the_path_keeps_its_own_canvas_and_plan() {
    let shape = SceneShape::read(NVENC, None);
    assert_eq!(shape, SceneShape::of_path(NVENC));
    assert_eq!(shape.canvas, NVENC.canvas());
    assert_eq!(shape.frame_rate, FRAME_RATE);
    // Its sentence and its plan are the ones the program always had.
    assert_eq!(
        shape.setup(NVENC),
        "The active scene, 1920×1080 at 30 fps, H.264 (NVENC)."
    );
    for rate in [
        ProgramRate::Recording,
        ProgramRate::Stream {
            max_kbps: Some(2_500),
        },
    ] {
        let plain = program_plan(NVENC, rate, source());
        let shaped = shape.apply(program_plan(NVENC, rate, source()));
        assert_eq!(
            format!("{:?}", shaped.encoder),
            format!("{:?}", plain.encoder)
        );
        assert_eq!(shaped.capture.frame_rate, plain.capture.frame_rate);
        assert_eq!(
            shaped.encoder.gop.keyframe_interval_frames,
            KEYFRAME_INTERVAL
        );
    }
}

#[test]
fn with_no_saved_set_the_standard_pc_canvas_is_composed() {
    // What Settings > Video shows when nothing is saved: PC 1920×1080 at
    // 60 fps.
    let store = InMemoryPreferencesStore::default();
    let shape = SceneShape::read(NVENC, Some(&store));
    assert_eq!((shape.canvas.width, shape.canvas.height), (1920, 1080));
    assert_eq!(shape.frame_rate, FrameRate::FPS_60);
    assert_eq!(shape.canvas.pixel_format, PixelFormat::Nv12);
    assert_eq!(shape.canvas.color_space, ColorSpace::BT709_SDR);
    assert_eq!(
        shape.setup(NVENC),
        "The active scene, 1920×1080 at 60 fps, H.264 (NVENC)."
    );
    let plan = shape.apply(program_plan(NVENC, ProgramRate::Recording, source()));
    assert_eq!(plan.capture.frame_rate, FrameRate::FPS_60);
    assert_eq!(plan.encoder.frame_rate, FrameRate::FPS_60);
    assert_eq!((plan.encoder.width, plan.encoder.height), (1920, 1080));
    assert_eq!(plan.encoder.input_pixel_format, PixelFormat::Nv12);
    // Still a keyframe every two seconds.
    assert_eq!(plan.encoder.gop.keyframe_interval_frames, 120);
}

#[test]
fn the_first_enabled_canvas_of_the_saved_set_is_composed() {
    let store = InMemoryPreferencesStore::default();
    let mut set = CanvasSet::standard();
    set.apply_setup(CanvasSetup::MobileOnly).unwrap();
    let mobile = set.enabled().next().unwrap().id();
    let ntsc = FrameRate {
        num: 30_000,
        den: 1_001,
    };
    set.set_frame_rate(mobile, ntsc).unwrap();
    store.save_canvas_set(Some(&set)).unwrap();

    let shape = SceneShape::read(NVENC, Some(&store));
    assert_eq!((shape.canvas.width, shape.canvas.height), (1080, 1920));
    assert_eq!(shape.frame_rate, ntsc);
    assert_eq!(
        shape.setup(NVENC),
        "The active scene, 1080×1920 at 29.97 fps, H.264 (NVENC)."
    );
    let plan = shape.apply(program_plan(
        NVENC,
        ProgramRate::Stream { max_kbps: None },
        source(),
    ));
    assert_eq!((plan.encoder.width, plan.encoder.height), (1080, 1920));
    assert_eq!(plan.encoder.frame_rate, ntsc);
    assert_eq!(plan.capture.frame_rate, ntsc);
    // 2 s at 29.97 fps, rounded up: 59.94 frames.
    assert_eq!(plan.encoder.gop.keyframe_interval_frames, 60);
}

#[test]
fn a_canvas_is_composed_and_encoded_in_the_colour_chosen_for_it() {
    let store = InMemoryPreferencesStore::default();
    let mut set = CanvasSet::standard();
    let pc = set.canvases()[0].id();
    for path in [NVENC, VideoPath::SoftwareAv1] {
        for (kept, drawn) in [
            (
                CanvasColor::Rec709Full.space(),
                CanvasColor::Rec709Full.space(),
            ),
            (CanvasColor::Rec601.space(), CanvasColor::Rec601.space()),
            // None of the choices: Rec. 709, as Settings shows it.
            (ColorSpace::BT2020_HDR10, ColorSpace::BT709_SDR),
        ] {
            set.set_color(pc, kept).unwrap();
            store.save_canvas_set(Some(&set)).unwrap();
            let shape = SceneShape::read(path, Some(&store));
            assert_eq!(shape.canvas.color_space, drawn);
            let plan = shape.apply(program_plan(path, ProgramRate::Recording, source()));
            assert_eq!(plan.encoder.color_space, drawn);
        }
    }
}

#[test]
fn the_software_path_composes_the_canvas_whole_and_encodes_it_small() {
    let software = VideoPath::SoftwareAv1;
    let store = InMemoryPreferencesStore::default();
    // The standard PC canvas, whether a set can be read or not.
    for shape in [
        SceneShape::read(software, Some(&store)),
        SceneShape::read(software, None),
    ] {
        assert_eq!((shape.canvas.width, shape.canvas.height), (1920, 1080));
        assert_eq!(
            shape.setup(software),
            "The active scene, 640×360 at 30 fps, AV1 (software)."
        );
        let plan = shape.apply(program_plan(software, ProgramRate::Recording, source()));
        assert_eq!(plan.capture.frame_rate, FrameRate::FPS_30);
        assert_eq!(plan.encoder.frame_rate, FrameRate::FPS_30);
        assert_eq!((plan.encoder.width, plan.encoder.height), (640, 360));
        // Composed by Direct3D 11, which draws NV12.
        assert_eq!(plan.encoder.input_pixel_format, PixelFormat::Nv12);
        assert_eq!(plan.encoder.gop.keyframe_interval_frames, KEYFRAME_INTERVAL);
    }
}

#[test]
fn frame_rates_read_as_the_user_types_them() {
    assert_eq!(fps_text(FrameRate::FPS_30), "30");
    assert_eq!(fps_text(FrameRate { num: 60, den: 2 }), "30");
    assert_eq!(
        fps_text(FrameRate {
            num: 24_000,
            den: 1_001
        }),
        "23.98"
    );
    assert_eq!(
        fps_text(FrameRate {
            num: 60_000,
            den: 1_001
        }),
        "59.94"
    );
}

#[test]
fn the_program_reads_the_set_again_at_each_start() {
    use std::sync::Arc;

    use openrecord_media_core::{MediaClock, SystemMediaClock};

    use super::{EncoderChoice, WindowsProgram};

    let store = Arc::new(InMemoryPreferencesStore::default());
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    // Nothing is probed: the program is only built.
    let program = WindowsProgram::new(EncoderChoice::Auto, None, Arc::clone(&clock))
        .with_canvases(Arc::clone(&store) as _);
    assert_eq!(program.scene_shape(NVENC).frame_rate, FrameRate::FPS_60);
    let mut set = CanvasSet::standard();
    let pc = set.enabled().next().unwrap().id();
    set.set_frame_rate(pc, FrameRate::FPS_30).unwrap();
    store.save_canvas_set(Some(&set)).unwrap();
    assert_eq!(program.scene_shape(NVENC).frame_rate, FrameRate::FPS_30);
    // A program without the store keeps the path's own canvas.
    let bare = WindowsProgram::new(EncoderChoice::Auto, None, clock);
    assert_eq!(bare.scene_shape(NVENC), SceneShape::of_path(NVENC));
}
