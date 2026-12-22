//! The transition settings of studio mode through the app's own wiring
//! (TASK.md 5.7b, ADR-0291): what the settings give the shared studio, a
//! wipe on the PC canvas and a stinger read from a folder on the Mobile
//! one, is what both Program views draw and what the canvas Record and Go
//! Live encode composes, following the Program `followed_program` hands
//! them; and it all comes back from `studio.json` after a restart. On the
//! CPU: no GPU, no capture, no window and no device.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::compositor::{CanvasFormat, SceneComposer, TransitionComposer};
use openrecord_application::ports::program::{PreviewFrame, ProgramPreview};
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_application::services::studio::StudioService;
use openrecord_capture::ImageFileLoader;
use openrecord_compositor::CpuSceneCompositor;
use openrecord_domain::canvas::Size;
use openrecord_domain::source::SourceKind;
use openrecord_domain::studio::{
    CanvasTarget, StudioCanvas, Transition, TransitionKind, WipeDirection,
};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, VideoFrame,
};
use openrecord_ui::{SceneServices, UiServices};

use super::tests::{studied, wait_for, CountedCapture, Scratch};
use super::{keep_studio_in, KeptStudio};
use crate::{followed_program, with_scene_library};

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;
const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];
/// How long the transitions last: every look at one fits in it, even on a
/// loaded machine.
const LONG_MS: u32 = 20_000;

/// A 2 x 2 opaque green picture, as a BMP file: a stinger image that
/// hides whatever it plays over.
fn green_bmp() -> Vec<u8> {
    let mut file = Vec::from(*b"BM");
    file.extend(70_u32.to_le_bytes());
    file.extend([0; 4]);
    file.extend(54_u32.to_le_bytes());
    file.extend(40_u32.to_le_bytes());
    file.extend(2_i32.to_le_bytes());
    file.extend(2_i32.to_le_bytes());
    file.extend(1_u16.to_le_bytes());
    file.extend(24_u16.to_le_bytes());
    file.extend([0; 4]);
    file.extend(16_u32.to_le_bytes());
    file.extend([0; 16]);
    for _ in 0..2 {
        file.extend([0, 255, 0, 0, 255, 0, 0, 0]);
    }
    file
}

/// A folder in `scratch` holding `count` images of a stinger.
fn stinger_folder(scratch: &Path, count: usize) -> PathBuf {
    let folder = scratch.join("swoosh");
    std::fs::create_dir_all(&folder).unwrap();
    for index in 0..count {
        std::fs::write(folder.join(format!("{index:03}.bmp")), green_bmp()).unwrap();
    }
    folder
}

/// The app's services over `scenes`, their studio kept in `dir`.
fn launched(scenes: SceneServices, dir: &Path) -> (UiServices, Option<KeptStudio>) {
    let mut services = UiServices::in_memory();
    services.scenes = scenes;
    let services = studied(services, &Arc::new(CountedCapture::default()));
    let kept = keep_studio_in(&services, dir);
    (services, kept)
}

/// A scene library kept in `dir`, open from one run of a test to the next.
fn library(dir: &Path) -> SceneServices {
    with_scene_library(UiServices::in_memory(), dir).scenes
}

fn studio_of(services: &UiServices) -> Arc<StudioService> {
    Arc::clone(services.studio.service.as_ref().unwrap())
}

/// The R'G'B' of `frame` in the middle of the row `down` of 10 tenths
/// from its top.
fn preview_pixel(frame: &PreviewFrame, down: u32) -> [u8; 3] {
    let row = (frame.height * down / 10).min(frame.height - 1);
    let at = ((row * frame.width + frame.width / 2) * 4) as usize;
    [frame.bgra[at + 2], frame.bgra[at + 1], frame.bgra[at]]
}

fn near(got: [u8; 3], wanted: [u8; 3]) -> bool {
    got.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 2)
}

/// Wait until `preview` draws `top` near its top and `bottom` near its
/// bottom.
fn wait_drawn(preview: &dyn ProgramPreview, what: &str, top: [u8; 3], bottom: [u8; 3]) {
    wait_for(what, || {
        preview.latest().is_some_and(|frame| {
            near(preview_pixel(&frame, 0), top) && near(preview_pixel(&frame, 10), bottom)
        })
    });
}

/// The luma of `rgb` in BT.709 limited range.
fn luma([r, g, b]: [u8; 3]) -> u8 {
    let [r, g, b] = [r, g, b].map(f64::from);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let y = (16.0 + (0.2126 * r + 0.7152 * g + 0.0722 * b) * 219.0 / 255.0).round() as u8;
    y
}

/// The luma in the middle of the first and of the last row of `frame`.
fn ends(frame: &VideoFrame) -> [u8; 2] {
    let VideoFrame::Cpu {
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        panic!("a CPU frame");
    };
    let at = |row: u32| data[row as usize * *stride as usize + *width as usize / 2];
    [at(0), at(height - 1)]
}

/// The canvas an output of `canvas` encodes: a program canvas following
/// the Program the app hands Record and Go Live, composed on the CPU here
/// and on the GPU there.
fn output(services: &UiServices, canvas: StudioCanvas) -> ProgramCanvas {
    let format = match canvas {
        StudioCanvas::Pc => (64, 36),
        StudioCanvas::Mobile => (36, 64),
    };
    let format = CanvasFormat {
        width: format.0,
        height: format.1,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    };
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    ProgramCanvas::new(
        Arc::clone(&services.scenes.service),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture in this test.".to_owned(),
            images: Arc::new(ImageFileLoader::new()),
            composer: Arc::new(|format| {
                CpuSceneCompositor::new(format)
                    .map(|composer| Box::new(composer) as Box<dyn SceneComposer>)
                    .map_err(|error| error.to_string())
            }),
        },
        CanvasConfig {
            canvas: format,
            background: [0, 0, 0],
        },
        clock,
    )
    .with_transitions(Arc::new(|format| {
        CpuSceneCompositor::new(format)
            .map(|composer| Box::new(composer) as Box<dyn TransitionComposer>)
            .map_err(|error| error.to_string())
    }))
    .with_program(
        followed_program(services)
            .expect("the outputs follow the studio")
            .on(canvas),
    )
}

/// The settings chosen, put on air: the wipe goes up on the PC canvas and
/// the stinger covers the Mobile one, in both Program views and in what
/// Record and Go Live encode of both canvases.
fn assert_on_air_alike(services: &UiServices) {
    let studio = studio_of(services);
    let mobile_view = Arc::clone(services.studio.mobile_program.as_ref().unwrap());
    let pc_view = Arc::clone(&services.studio.program);
    pc_view.start(64, 36);
    mobile_view.start(36, 64);
    wait_drawn(&*pc_view, "the PC Program", RED, RED);
    wait_drawn(&*mobile_view, "the Mobile Program", RED, RED);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate::FPS_30,
        ..VideoCaptureConfig::default()
    };
    let mut outputs = [PC, MOBILE].map(|canvas| {
        let output = output(services, canvas);
        let mut opened = block_on(output.open(&output.descriptor(), config.clone())).unwrap();
        opened.session.start().unwrap();
        (output, opened)
    });
    // Each follows the Program from its first frame on.
    for (_, opened) in &outputs {
        let first = opened.frames.recv_timeout(Duration::from_secs(30)).unwrap();
        assert_eq!(ends(&first.frame), [luma(RED); 2]);
    }

    studio.transition(CanvasTarget::Both).unwrap();
    // Up: the new scene comes from the bottom.
    wait_drawn(&*pc_view, "the wipe in the PC view", RED, BLUE);
    wait_drawn(
        &*mobile_view,
        "the stinger in the Mobile view",
        GREEN,
        GREEN,
    );
    for ((_, opened), (what, wanted)) in outputs.iter_mut().zip([
        ("the wipe on the PC output", [luma(RED), luma(BLUE)]),
        ("the stinger on the Mobile output", [luma(GREEN); 2]),
    ]) {
        wait_for(what, || {
            opened
                .frames
                .try_iter()
                .any(|captured| ends(&captured.frame) == wanted)
        });
        opened.session.stop().unwrap();
    }
    pc_view.stop();
    mobile_view.stop();
}

#[test]
fn a_wipe_and_a_stinger_are_drawn_alike_everywhere_and_come_back_after_a_restart() {
    let scratch = Scratch::new("transitions");
    let library = library(&scratch.0);
    let (services, kept) = launched(library.clone(), &scratch.0);
    let scenes = Arc::clone(&library.service);
    let add = |name, [r, g, b]: [u8; 3]| {
        let scene = scenes.add_scene(Some(name)).unwrap();
        // Larger than both canvases.
        let color = SourceKind::Color {
            rgba: u32::from_be_bytes([r, g, b, 0xFF]),
            size: Size::new(1920, 1920),
        };
        scenes.add_source(scene, color, None).unwrap();
        scene
    };
    let red = add("Red", RED);
    let blue = add("Blue", BLUE);
    scenes.set_active(red).unwrap();
    let studio = studio_of(&services);
    studio.reconcile();
    studio.enter();
    studio.set_preview(CanvasTarget::Both, blue).unwrap();

    // What the settings panel does, for each canvas.
    let wipe = Transition::wipe_toward(WipeDirection::Up, LONG_MS).unwrap();
    studio.set_canvas_transition(CanvasTarget::One(PC), wipe);
    let folder = stinger_folder(&scratch.0, 20);
    let stingers = Arc::clone(services.studio.stingers.as_ref().unwrap());
    // One image a second: 20 seconds.
    stingers
        .choose(
            CanvasTarget::One(MOBILE),
            &folder,
            FrameRate { num: 1, den: 1 },
        )
        .unwrap();
    let stinger = Transition::stinger(LONG_MS, LONG_MS / 2).unwrap();
    assert_eq!(studio.transition_for(MOBILE), stinger);
    // The preview switch of ADR-0166, kept with them.
    studio.set_preview_on(MOBILE, false);
    // What the exit does.
    drop(kept);
    drop((stingers, studio, services));

    let (services, kept) = launched(library, &scratch.0);
    let studio = studio_of(&services);
    assert!(studio.is_enabled());
    assert_eq!(studio.program(PC), Some(red));
    assert_eq!(studio.preview(MOBILE), Some(blue));
    assert_eq!(studio.transition_for(PC), wipe);
    assert_eq!(
        studio.transition_for(MOBILE).kind(),
        TransitionKind::Stinger
    );
    assert!(!studio.is_preview_on(MOBILE));
    assert!(studio.is_preview_on(PC));
    let stingers = Arc::clone(services.studio.stingers.as_ref().unwrap());
    // Read on a thread of its own: the start does not wait for it.
    wait_for("the stinger is read again", || stingers.is_ready(MOBILE));
    assert_eq!(stingers.problem(MOBILE), None);
    assert_on_air_alike(&services);
    drop(kept);
}

/// A run in which nothing was chosen starts no thread and reads nothing,
/// and a folder gone since is said and does not stop the start.
#[test]
fn a_stinger_whose_folder_is_gone_is_said_and_drawn_as_a_cut() {
    let scratch = Scratch::new("stinger-gone");
    let library = library(&scratch.0);
    let (services, kept) = launched(library.clone(), &scratch.0);
    let scenes = Arc::clone(&library.service);
    scenes.add_scene(Some("Only")).unwrap();
    let folder = stinger_folder(&scratch.0, 3);
    let stingers = Arc::clone(services.studio.stingers.as_ref().unwrap());
    stingers
        .choose(CanvasTarget::Both, &folder, FrameRate::FPS_30)
        .unwrap();
    drop(kept);
    drop((stingers, services));
    std::fs::remove_dir_all(&folder).unwrap();

    let (services, _kept) = launched(library, &scratch.0);
    let stingers = Arc::clone(services.studio.stingers.as_ref().unwrap());
    wait_for("the missing folder is said", || {
        stingers.problem(PC).is_some() && stingers.problem(MOBILE).is_some()
    });
    let problem = stingers.problem(PC).unwrap();
    assert!(!problem.contains("swoosh"), "{problem}");
    assert!(!stingers.is_ready(PC));
    // Still chosen, for a drive plugged in again.
    assert!(stingers.settings(PC).is_some());
}
