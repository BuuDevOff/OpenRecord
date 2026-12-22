//! Studio mode drawn on both canvases (TASK.md 5.7a to 5.7c): a program
//! track per canvas says what each frame shows, and the CPU reference
//! compositor draws it with the transition engine of ADR-0079. While the
//! Previews wait, each canvas's output is its Program alone, byte for
//! byte; a Transition fades from the old Program to the new one over the
//! frames its duration covers in media time, and ends on the new Program
//! alone. The outputs never compose a waiting Preview.

use std::collections::HashMap;
use std::sync::Arc;

use openrecord_application::ports::compositor::CanvasFormat;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::{ProgramFrame, ProgramTrack, StudioService};
use openrecord_compositor::{CpuSceneCompositor, Layer, Rect, Scene, Transition};
use openrecord_domain::ids::SceneId;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};

const FPS: FrameRate = FrameRate::FPS_60;
/// Frames of the default 300 ms fade at 60 fps.
const FADE_FRAMES: usize = 18;

/// Source colors: one per scene.
const COLORS: [[u8; 3]; 3] = [[200, 40, 0], [0, 240, 100], [30, 60, 220]];

/// An opaque 2 x 2 BGRA frame of `color`.
fn solid([r, g, b]: [u8; 3]) -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 2,
        height: 2,
        stride: 8,
        data: Arc::from([b, g, r, 255].repeat(4).into_boxed_slice()),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 60),
    }
}

/// A canvas `width` x `height`, its compositor and the compositor scene of
/// each studio scene: source `index` over the whole canvas.
struct Canvas {
    compositor: CpuSceneCompositor,
    scenes: HashMap<SceneId, Scene>,
}

impl Canvas {
    fn new(width: u32, height: u32, ids: &[SceneId]) -> Self {
        let compositor = CpuSceneCompositor::new(CanvasFormat {
            width,
            height,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        })
        .expect("a canvas");
        #[allow(clippy::cast_precision_loss)] // small sizes
        let full = Rect::new(0.0, 0.0, width as f32, height as f32);
        let scenes = ids
            .iter()
            .enumerate()
            .map(|(source, id)| {
                (
                    *id,
                    Scene {
                        background: [0, 0, 0],
                        layers: vec![Layer::new(source, full)],
                    },
                )
            })
            .collect();
        Self { compositor, scenes }
    }

    /// The canvas of `scene` alone, as quantized R'G'B'.
    fn alone(&self, scene: SceneId, sources: &[VideoFrame]) -> Vec<[u8; 3]> {
        self.compositor
            .compose_rgb(&self.scenes[&scene], sources)
            .expect("a composed scene")
    }

    /// Draw `frame`, stamped `now`. Returns the canvas and, during a
    /// transition, its progress.
    fn draw(
        &self,
        frame: ProgramFrame,
        now: Timestamp,
        sources: &[VideoFrame],
    ) -> (Vec<[u8; 3]>, Option<f32>) {
        match frame {
            ProgramFrame::Empty => panic!("every canvas has a Program"),
            ProgramFrame::Scene(scene) => (self.alone(scene, sources), None),
            ProgramFrame::Transition {
                from,
                to,
                transition,
                start,
            } => {
                let engine = Transition::from(transition);
                let progress = engine.progress(start, now).expect("valid time bases");
                let canvas = self
                    .compositor
                    .compose_transition_rgb(
                        engine.kind,
                        progress,
                        &self.scenes[&from],
                        &self.scenes[&to],
                        sources,
                    )
                    .expect("a composed transition");
                (canvas, Some(progress))
            }
        }
    }
}

#[test]
fn studio_mode_on_both_canvases_draws_the_programs_and_their_transitions() {
    let scenes = Arc::new(SceneService::in_memory());
    let live = scenes.add_scene(Some("Live")).unwrap();
    let next = scenes.add_scene(Some("Next")).unwrap();
    let other = scenes.add_scene(Some("Other")).unwrap();
    let ids = [live, next, other];
    let sources: Vec<VideoFrame> = COLORS.iter().copied().map(solid).collect();
    // A PC 16:9 and a Mobile 9:16 canvas.
    let canvases = [Canvas::new(32, 18, &ids), Canvas::new(18, 32, &ids)];
    let studio = StudioService::new(Arc::clone(&scenes));
    let mut tracks = [
        ProgramTrack::new(StudioCanvas::Pc, &studio),
        ProgramTrack::new(StudioCanvas::Mobile, &studio),
    ];
    let mut index = 0_i64;
    let mut step = |tracks: &mut [ProgramTrack; 2]| {
        let now = FPS.pts(index);
        index += 1;
        let frames = [tracks[0].frame(&studio, now), tracks[1].frame(&studio, now)];
        (frames, now)
    };

    studio.enter();
    studio.set_preview(CanvasTarget::Both, next).unwrap();
    studio
        .set_preview(CanvasTarget::One(StudioCanvas::Mobile), other)
        .unwrap();
    // The Previews wait: each output is Live alone, byte for byte.
    for _ in 0..30 {
        let (frames, now) = step(&mut tracks);
        for (canvas, frame) in canvases.iter().zip(frames) {
            assert_eq!(frame, ProgramFrame::Scene(live));
            let (drawn, progress) = canvas.draw(frame, now, &sources);
            assert_eq!(progress, None);
            assert_eq!(drawn, canvas.alone(live, &sources));
        }
    }

    // Transition on both canvases: PC fades to Next, Mobile to Other.
    studio.transition(CanvasTarget::Both).unwrap();
    let targets = [next, other];
    let mut progresses: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    for frame_index in 0..FADE_FRAMES + 3 {
        let (frames, now) = step(&mut tracks);
        for (canvas_index, (canvas, frame)) in canvases.iter().zip(frames).enumerate() {
            let (drawn, progress) = canvas.draw(frame, now, &sources);
            let target = targets[canvas_index];
            if let Some(progress) = progress {
                assert!(frame_index < FADE_FRAMES, "frame {frame_index}");
                assert!(progress < 1.0, "frame {frame_index}: {progress}");
                progresses[canvas_index].push(progress);
                if frame_index == 0 {
                    // The first frame is the old Program alone.
                    assert_eq!(drawn, canvas.alone(live, &sources));
                } else {
                    assert_ne!(drawn, canvas.alone(live, &sources));
                    assert_ne!(drawn, canvas.alone(target, &sources));
                }
            } else {
                assert!(frame_index >= FADE_FRAMES, "frame {frame_index}");
                assert_eq!(drawn, canvas.alone(target, &sources));
            }
        }
    }
    for progress in &progresses {
        assert_eq!(progress.len(), FADE_FRAMES);
        assert!(progress.windows(2).all(|pair| pair[0] < pair[1]));
    }

    // A new Preview waits again: the outputs keep the new Programs.
    studio.set_preview(CanvasTarget::Both, live).unwrap();
    for _ in 0..10 {
        let (frames, now) = step(&mut tracks);
        for ((canvas, frame), target) in canvases.iter().zip(frames).zip(targets) {
            assert_eq!(frame, ProgramFrame::Scene(target));
            assert_eq!(
                canvas.draw(frame, now, &sources).0,
                canvas.alone(target, &sources)
            );
        }
    }
}
