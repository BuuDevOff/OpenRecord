//! The stinger transition (TASK.md 5.7b, ADR-0141): a sequence of frames
//! with alpha played over a scene switch, which cuts from the outgoing
//! scene to the incoming one at its cut point.
//!
//! Each frame of the canvas during a stinger is one scene, the outgoing
//! one before the cut point and the incoming one from it on, with the
//! stinger frame of that moment drawn over it as one more layer covering
//! the whole canvas. That layer goes through the same layer pipeline as
//! any source (straight alpha premultiplied, blended before the
//! quantization to 8 bits), so the Direct3D 11 compositor draws it with
//! the passes already tested against this CPU reference, and no new
//! shader is needed. A stinger frame of another size than the canvas is
//! stretched to it; each canvas has its own stinger, so a 16:9 stinger
//! is not meant for the 9:16 canvas.
//!
//! Which frame shows and which scene is under it come from media time
//! with exact integer arithmetic, as [`Transition::progress`] does: the
//! frame stamped `now` of a stinger that started on the frame stamped
//! `start` shows stinger frame `⌊(now − start) · rate⌋`, and the incoming
//! scene once `now − start` reaches the cut point. Past the last stinger
//! frame the incoming scene is drawn alone. The stinger's own frame rate
//! need not be the canvas's.
//!
//! [`Transition::progress`]: crate::Transition::progress

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::compositor::{CompositorError, Layer, Rect, Scene};
use openrecord_media_core::{FrameRate, Timestamp, VideoFrame};

use crate::cpu_scene::{CpuSceneCompositor, RgbaImage};

/// The frames of a stinger, the rate they play at and the cut point.
/// Cloning shares the frames.
#[derive(Debug, Clone)]
pub struct Stinger {
    frames: Arc<[VideoFrame]>,
    size: (u32, u32),
    frame_rate: FrameRate,
    cut_point: Duration,
}

/// What one canvas frame of a stinger shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StingerStep {
    /// The stinger frame drawn over the scene; `None` once the last one
    /// has played.
    pub frame: Option<usize>,
    /// Whether the scene under it is the incoming one: the cut point is
    /// reached (always so once the stinger has played).
    pub incoming: bool,
}

impl Stinger {
    /// A stinger of `frames` played at `frame_rate`, cutting to the
    /// incoming scene `cut_point` after its start.
    ///
    /// # Errors
    ///
    /// No frame; a frame that is not a CPU frame in BGRA8 or RGBA8 (as
    /// image files decode), or whose size differs from the first one's; a
    /// frame rate with a zero term; a cut point after the last frame
    /// ends.
    pub fn new(
        frames: Vec<VideoFrame>,
        frame_rate: FrameRate,
        cut_point: Duration,
    ) -> Result<Self, CompositorError> {
        let Some(first) = frames.first() else {
            return Err(CompositorError::Unsupported(
                "a stinger needs at least one frame".into(),
            ));
        };
        let size = first.size();
        for (index, frame) in frames.iter().enumerate() {
            RgbaImage::of(frame).map_err(|error| {
                CompositorError::Unsupported(format!("stinger frame {index}: {error}"))
            })?;
            if frame.size() != size {
                return Err(CompositorError::Unsupported(format!(
                    "stinger frame {index} is {}x{}, the first one {}x{}: \
                     every frame must have the same size",
                    frame.size().0,
                    frame.size().1,
                    size.0,
                    size.1
                )));
            }
        }
        if !frame_rate.is_valid() {
            return Err(CompositorError::Unsupported(format!(
                "a stinger's frame rate must be above zero, not {}/{}",
                frame_rate.num, frame_rate.den
            )));
        }
        // cut_point <= len · den / num seconds, in integers.
        let length = to_i128(frames.len())
            .saturating_mul(i128::from(frame_rate.den))
            .saturating_mul(NANOS_PER_SECOND);
        if nanos(cut_point).saturating_mul(i128::from(frame_rate.num)) > length {
            return Err(CompositorError::Unsupported(format!(
                "the stinger's cut point, {} ms, is after its last frame ends",
                cut_point.as_millis()
            )));
        }
        Ok(Self {
            frames: Arc::from(frames),
            size,
            frame_rate,
            cut_point,
        })
    }

    /// The number of frames.
    #[must_use]
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Always `false`: a stinger has at least one frame.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }

    /// The frames, in play order.
    #[must_use]
    pub fn frames(&self) -> &[VideoFrame] {
        &self.frames
    }

    /// The width and height of every frame.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The rate the frames play at.
    #[must_use]
    pub const fn frame_rate(&self) -> FrameRate {
        self.frame_rate
    }

    /// The cut point, from the stinger's start.
    #[must_use]
    pub const fn cut_point(&self) -> Duration {
        self.cut_point
    }

    /// How long the frames play, rounded up to the nanosecond.
    #[must_use]
    pub fn duration(&self) -> Duration {
        let numerator = to_i128(self.frames.len())
            .saturating_mul(i128::from(self.frame_rate.den))
            .saturating_mul(NANOS_PER_SECOND);
        let denominator = i128::from(self.frame_rate.num.max(1));
        let nanos = (numerator + denominator - 1) / denominator;
        Duration::from_nanos(u64::try_from(nanos).unwrap_or(u64::MAX))
    }

    /// What the canvas frame stamped `now` shows, for a stinger that
    /// started on the frame stamped `start`. A frame before the start
    /// shows the first stinger frame over the outgoing scene.
    ///
    /// # Errors
    ///
    /// A time base of zero.
    pub fn step(&self, start: Timestamp, now: Timestamp) -> Result<StingerStep, CompositorError> {
        if start.time_base_hz == 0 || now.time_base_hz == 0 {
            return Err(CompositorError::InvalidFrame(format!(
                "a stinger needs time bases above zero, not {start} and {now}"
            )));
        }
        // elapsed = now.ticks / now.hz − start.ticks / start.hz seconds,
        // as `elapsed / hz` with both in integers.
        let now_hz = i128::from(now.time_base_hz);
        let start_hz = i128::from(start.time_base_hz);
        let elapsed = (i128::from(now.ticks) * start_hz - i128::from(start.ticks) * now_hz).max(0);
        let hz = now_hz * start_hz;
        // The cut point is reached when elapsed / hz >= cut / 1e9.
        let incoming = match elapsed.checked_mul(NANOS_PER_SECOND) {
            Some(scaled) => scaled >= nanos(self.cut_point).saturating_mul(hz),
            None => true,
        };
        // Frame ⌊elapsed / hz · num / den⌋; an overflow is long past the end.
        let frame = elapsed
            .checked_mul(i128::from(self.frame_rate.num))
            .and_then(|scaled| {
                hz.checked_mul(i128::from(self.frame_rate.den))
                    .map(|per_frame| scaled / per_frame)
            })
            .and_then(|index| usize::try_from(index).ok())
            .filter(|index| *index < self.frames.len());
        Ok(StingerStep {
            frame,
            incoming: incoming || frame.is_none(),
        })
    }

    /// `scene` with stinger frame `frame` drawn over it on a canvas of
    /// `canvas` pixels, and the sources it names: `sources` and the
    /// stinger frame after them. A scene whose layers went through
    /// [`filter_scene`](crate::filters::filter_scene) takes the overlay
    /// after it, so the indices stay right.
    ///
    /// # Errors
    ///
    /// A frame index past the last frame.
    pub fn overlay(
        &self,
        frame: usize,
        scene: &Scene,
        sources: &[VideoFrame],
        canvas: (u32, u32),
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        let image = self.frames.get(frame).ok_or_else(|| {
            CompositorError::Unsupported(format!("stinger frame {frame} of {}", self.frames.len()))
        })?;
        let mut all = Vec::with_capacity(sources.len() + 1);
        all.extend_from_slice(sources);
        all.push(image.clone());
        let mut scene = scene.clone();
        scene.layers.push(Layer::new(
            sources.len(),
            Rect::new(0.0, 0.0, as_f32(canvas.0), as_f32(canvas.1)),
        ));
        Ok((scene, all))
    }

    /// The scene and sources of the canvas frame stamped `now`, as
    /// [`step`](Self::step) and [`overlay`](Self::overlay) give them.
    pub(crate) fn frame_scene(
        &self,
        start: Timestamp,
        now: Timestamp,
        (from, to): (&Scene, &Scene),
        sources: &[VideoFrame],
        canvas: (u32, u32),
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        let step = self.step(start, now)?;
        let base = if step.incoming { to } else { from };
        match step.frame {
            Some(frame) => self.overlay(frame, base, sources, canvas),
            None => Ok((base.clone(), sources.to_vec())),
        }
    }
}

impl CpuSceneCompositor {
    /// Render the frame stamped `now` of `stinger`, started on the frame
    /// stamped `start`, from the scene `from` to the scene `to`, whose
    /// layers both name `sources` by index: the scene of that moment
    /// (`from` before the cut point, `to` from it on) with the stinger
    /// frame of that moment over it. Past the last stinger frame, `to`
    /// alone, exactly as [`compose`](Self::compose) draws it.
    pub fn compose_stinger(
        &self,
        stinger: &Stinger,
        start: Timestamp,
        now: Timestamp,
        from: &Scene,
        to: &Scene,
        sources: &[VideoFrame],
    ) -> Result<VideoFrame, CompositorError> {
        let canvas = self.canvas();
        let (scene, all) = stinger.frame_scene(
            start,
            now,
            (from, to),
            sources,
            (canvas.width, canvas.height),
        )?;
        self.compose(&scene, &all, now)
    }

    /// The canvas of [`compose_stinger`](Self::compose_stinger) before
    /// the conversion to Y'CbCr: quantized R'G'B', row by row.
    pub fn compose_stinger_rgb(
        &self,
        stinger: &Stinger,
        start: Timestamp,
        now: Timestamp,
        from: &Scene,
        to: &Scene,
        sources: &[VideoFrame],
    ) -> Result<Vec<[u8; 3]>, CompositorError> {
        let canvas = self.canvas();
        let (scene, all) = stinger.frame_scene(
            start,
            now,
            (from, to),
            sources,
            (canvas.width, canvas.height),
        )?;
        self.compose_rgb(&scene, &all)
    }
}

#[cfg(not(windows))]
impl crate::WgpuCompositor {
    /// [`compose`](Self::compose) of the frame stamped `now` of a stinger,
    /// as [`CpuSceneCompositor::compose_stinger`] draws it: one more layer,
    /// uploaded for each canvas frame.
    pub fn compose_stinger(
        &mut self,
        stinger: &Stinger,
        start: Timestamp,
        now: Timestamp,
        from: &Scene,
        to: &Scene,
        sources: &[VideoFrame],
    ) -> Result<VideoFrame, CompositorError> {
        use openrecord_application::ports::compositor::SceneComposer;
        let canvas = self.canvas();
        let size = (canvas.width, canvas.height);
        let (scene, all) = stinger.frame_scene(start, now, (from, to), sources, size)?;
        self.compose(&scene, &all, now)
    }
}

#[cfg(windows)]
impl crate::D3d11Compositor {
    /// [`compose`](Self::compose) of the frame stamped `now` of a
    /// stinger, as
    /// [`CpuSceneCompositor::compose_stinger`] draws it: the stinger
    /// frame is one more layer, so it matches the reference within the
    /// scene tolerance of ADR-0017. The stinger frame, a CPU frame, is
    /// uploaded for each canvas frame.
    pub fn compose_stinger(
        &mut self,
        stinger: &Stinger,
        start: Timestamp,
        now: Timestamp,
        from: &Scene,
        to: &Scene,
        sources: &[VideoFrame],
    ) -> Result<VideoFrame, CompositorError> {
        use openrecord_application::ports::compositor::FrameConverter;
        let canvas = self.canvas();
        let (scene, all) = stinger.frame_scene(
            start,
            now,
            (from, to),
            sources,
            (canvas.width, canvas.height),
        )?;
        self.compose(&scene, &all, now)
    }
}

const NANOS_PER_SECOND: i128 = 1_000_000_000;

fn nanos(duration: Duration) -> i128 {
    i128::try_from(duration.as_nanos()).unwrap_or(i128::MAX)
}

fn to_i128(value: usize) -> i128 {
    i128::try_from(value).unwrap_or(i128::MAX)
}

/// `value` as `f32`, exact below 2^24 (canvases are far smaller).
#[allow(clippy::cast_precision_loss)]
fn as_f32(value: u32) -> f32 {
    value as f32
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::{ColorSpace, PixelFormat};

    use super::*;

    fn frame(width: u32, height: u32) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Rgba8,
            width,
            height,
            stride: width * 4,
            data: Arc::from(vec![0_u8; (width * height * 4) as usize].into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 60),
        }
    }

    fn stinger(count: usize, rate: FrameRate, cut: Duration) -> Stinger {
        Stinger::new(vec![frame(2, 2); count], rate, cut).unwrap()
    }

    fn at(stinger: &Stinger, start: Timestamp, now: Timestamp) -> (Option<usize>, bool) {
        let step = stinger.step(start, now).unwrap();
        (step.frame, step.incoming)
    }

    #[test]
    fn a_30_fps_stinger_on_a_60_fps_canvas_shows_each_frame_twice() {
        let stinger = stinger(6, FrameRate::FPS_30, Duration::from_millis(100));
        let start = FrameRate::FPS_60.pts(600);
        let steps: Vec<_> = (0..14)
            .map(|index| at(&stinger, start, FrameRate::FPS_60.pts(600 + index)))
            .collect();
        // The cut point, 100 ms, is canvas frame 6 exactly.
        assert_eq!(
            steps,
            [
                (Some(0), false),
                (Some(0), false),
                (Some(1), false),
                (Some(1), false),
                (Some(2), false),
                (Some(2), false),
                (Some(3), true),
                (Some(3), true),
                (Some(4), true),
                (Some(4), true),
                (Some(5), true),
                (Some(5), true),
                (None, true),
                (None, true),
            ]
        );
    }

    #[test]
    fn a_60_fps_stinger_on_a_30_fps_canvas_shows_every_other_frame() {
        let stinger = stinger(8, FrameRate::FPS_60, Duration::from_millis(50));
        let start = FrameRate::FPS_30.pts(7);
        let steps: Vec<_> = (0..6)
            .map(|index| at(&stinger, start, FrameRate::FPS_30.pts(7 + index)))
            .collect();
        // 50 ms lies between canvas frames 1 (33.3 ms) and 2 (66.7 ms).
        assert_eq!(
            steps,
            [
                (Some(0), false),
                (Some(2), false),
                (Some(4), true),
                (Some(6), true),
                (None, true),
                (None, true),
            ]
        );
    }

    #[test]
    fn the_cut_point_is_exact_across_time_bases() {
        // 250 ms in 90 kHz ticks is 22 500.
        let stinger = stinger(30, FrameRate::FPS_60, Duration::from_millis(250));
        let start = Timestamp::new(1_000, 90_000);
        assert!(!at(&stinger, start, Timestamp::new(23_499, 90_000)).1);
        assert!(at(&stinger, start, Timestamp::new(23_500, 90_000)).1);
        // From a 60 Hz start: 15 frames after it is 250 ms.
        let start = FrameRate::FPS_60.pts(3);
        assert!(!at(&stinger, start, FrameRate::FPS_60.pts(17)).1);
        assert!(at(&stinger, start, FrameRate::FPS_60.pts(18)).1);
        // In nanoseconds, one before and on the cut point.
        let start = Timestamp::from_nanos(0);
        assert!(!at(&stinger, start, Timestamp::from_nanos(249_999_999)).1);
        assert!(at(&stinger, start, Timestamp::from_nanos(250_000_000)).1);
        // Before the start: the first frame over the outgoing scene.
        assert_eq!(
            at(&stinger, FrameRate::FPS_60.pts(9), FrameRate::FPS_60.pts(2)),
            (Some(0), false)
        );
        // A cut point of zero is the incoming scene from the first frame.
        let at_once =
            Stinger::new(vec![frame(2, 2); 4], FrameRate::FPS_60, Duration::ZERO).unwrap();
        assert_eq!(at(&at_once, start, start), (Some(0), true));
    }

    #[test]
    fn the_film_rate_is_followed_exactly() {
        // 24000/1001: frame 1 starts at 41.708 ms.
        let stinger = stinger(3, FrameRate::FILM, Duration::ZERO);
        let start = Timestamp::from_nanos(0);
        assert_eq!(
            at(&stinger, start, Timestamp::from_nanos(41_708_332)).0,
            Some(0)
        );
        assert_eq!(
            at(&stinger, start, Timestamp::from_nanos(41_708_334)).0,
            Some(1)
        );
        assert_eq!(stinger.duration(), Duration::from_micros(125_125));
    }

    #[test]
    fn bad_stingers_are_refused_with_the_reason() {
        let message = |result: Result<Stinger, CompositorError>| result.unwrap_err().to_string();
        assert!(
            message(Stinger::new(Vec::new(), FrameRate::FPS_30, Duration::ZERO))
                .contains("at least one frame")
        );
        let mixed = vec![frame(2, 2), frame(4, 2)];
        assert!(
            message(Stinger::new(mixed, FrameRate::FPS_30, Duration::ZERO))
                .contains("stinger frame 1 is 4x2, the first one 2x2")
        );
        let nv12 = VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: 2,
            height: 2,
            stride: 2,
            data: Arc::from(vec![0_u8; 6].into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::new(0, 60),
        };
        assert!(
            message(Stinger::new(vec![nv12], FrameRate::FPS_30, Duration::ZERO))
                .contains("stinger frame 0")
        );
        let zero = FrameRate { num: 0, den: 1 };
        assert!(
            message(Stinger::new(vec![frame(2, 2)], zero, Duration::ZERO)).contains("frame rate")
        );
        // Ten frames at 60 fps end at 166.67 ms.
        assert!(message(Stinger::new(
            vec![frame(2, 2); 10],
            FrameRate::FPS_60,
            Duration::from_millis(167)
        ))
        .contains("cut point, 167 ms, is after its last frame ends"));
        assert!(Stinger::new(
            vec![frame(2, 2); 10],
            FrameRate::FPS_60,
            Duration::from_millis(166)
        )
        .is_ok());
        let stinger = stinger(2, FrameRate::FPS_30, Duration::ZERO);
        assert!(stinger
            .step(Timestamp::new(0, 0), Timestamp::new(1, 60))
            .is_err());
        assert!(stinger.overlay(2, &Scene::default(), &[], (2, 2)).is_err());
    }

    #[test]
    fn the_overlay_is_one_more_layer_over_the_whole_canvas() {
        let stinger = stinger(3, FrameRate::FPS_30, Duration::ZERO);
        let base = Scene {
            background: [1, 2, 3],
            layers: vec![Layer::new(0, Rect::new(1.0, 1.0, 4.0, 4.0))],
        };
        let sources = vec![frame(4, 4)];
        let (scene, all) = stinger.overlay(1, &base, &sources, (16, 9)).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(scene.background, base.background);
        assert_eq!(scene.layers[0], base.layers[0]);
        assert_eq!(
            scene.layers[1],
            Layer::new(1, Rect::new(0.0, 0.0, 16.0, 9.0))
        );
        assert_eq!(stinger.len(), 3);
        assert!(!stinger.is_empty());
        assert_eq!(stinger.size(), (2, 2));
        assert_eq!(stinger.duration(), Duration::from_millis(100));
    }
}
