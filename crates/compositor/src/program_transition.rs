//! The [`TransitionComposer`] port on the CPU reference, Direct3D 11,
//! Vulkan and Metal compositors (ADR-0260): a studio fade or wipe drawn into the program
//! canvas, so Record and Go Live show what the program preview shows.
//!
//! The adapters derive the kind from the studio transition as the
//! outputs do (`From<studio Transition>`), its progress from media time
//! ([`Transition::progress`], the frame's timestamp against the
//! transition's start), and hand them to the existing
//! `compose_transition` of their compositor (ADR-0079), so the mix is the
//! one the parity tests of ADR-0079 cover. A stinger is refused: the
//! program canvas plays it as one more layer (ADR-0141).

use openrecord_application::ports::compositor::{
    CompositorError, ProgramTransition, TransitionComposer,
};
use openrecord_media_core::{Timestamp, VideoFrame};

use crate::transition::{Transition, TransitionKind};
use crate::CpuSceneCompositor;

/// The kind and progress of the canvas frame stamped `pts` of `frame`'s
/// transition, or why it cannot be mixed.
fn kind_and_progress(
    frame: &ProgramTransition<'_>,
    pts: Timestamp,
) -> Result<(TransitionKind, f32), CompositorError> {
    let transition = Transition::from(frame.transition);
    if let TransitionKind::Stinger { .. } = transition.kind {
        return Err(CompositorError::Unsupported(
            "a stinger is played over one scene with its frames, not mixed".into(),
        ));
    }
    let progress = transition.progress(frame.start, pts)?;
    Ok((transition.kind, progress))
}

impl TransitionComposer for CpuSceneCompositor {
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let (kind, progress) = kind_and_progress(frame, pts)?;
        Self::compose_transition(self, kind, progress, frame.from, frame.to, sources, pts)
    }
}

#[cfg(not(windows))]
impl TransitionComposer for crate::WgpuCompositor {
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let (kind, progress) = kind_and_progress(frame, pts)?;
        Self::compose_transition(self, kind, progress, frame.from, frame.to, sources, pts)
    }
}

#[cfg(windows)]
impl TransitionComposer for crate::D3d11Compositor {
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let (kind, progress) = kind_and_progress(frame, pts)?;
        Self::compose_transition(self, kind, progress, frame.from, frame.to, sources, pts)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use openrecord_application::ports::compositor::{
        CanvasFormat, Layer, Rect, Scene, SceneComposer,
    };
    use openrecord_domain::studio::{Transition as Studio, WipeDirection as StudioDirection};
    use openrecord_media_core::{ColorSpace, PixelFormat};

    use super::*;
    use crate::{WipeDirection, STUDIO_WIPE_SOFTNESS};

    const CANVAS: CanvasFormat = CanvasFormat {
        width: 100,
        height: 4,
        pixel_format: PixelFormat::I420,
        color_space: ColorSpace::BT709_SDR,
    };

    /// A 2 × 2 opaque BGRA frame of `[r, g, b]`.
    fn solid([r, g, b]: [u8; 3]) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width: 2,
            height: 2,
            stride: 8,
            data: Arc::from([b, g, r, 255].repeat(4).into_boxed_slice()),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::new(0, 1_000),
        }
    }

    /// Source 0 red, source 1 blue.
    fn sources() -> Vec<VideoFrame> {
        vec![solid([220, 20, 20]), solid([20, 20, 220])]
    }

    /// Source `source` over the whole canvas.
    fn scene(source: usize) -> Scene {
        Scene {
            background: [0, 0, 0],
            layers: vec![Layer::new(source, Rect::new(0.0, 0.0, 100.0, 4.0))],
        }
    }

    fn at_ms(ms: i64) -> Timestamp {
        Timestamp::new(ms, 1_000)
    }

    /// The bytes of a CPU frame.
    fn bytes(frame: &VideoFrame) -> Vec<u8> {
        match frame {
            VideoFrame::Cpu { data, .. } => data.to_vec(),
            VideoFrame::Gpu { .. } => panic!("a CPU frame"),
        }
    }

    #[test]
    fn a_studio_fade_is_the_reference_mix_at_the_progress_of_the_frame() {
        let mut composer = CpuSceneCompositor::new(CANVAS).unwrap();
        let (from, to) = (scene(0), scene(1));
        let frame = ProgramTransition {
            from: &from,
            to: &to,
            transition: Studio::fade(1_000).unwrap(),
            start: at_ms(100),
        };
        for (ms, progress) in [(100, 0.0), (350, 0.25), (600, 0.5), (1_100, 1.0)] {
            let drawn = TransitionComposer::compose_transition(
                &mut composer,
                &frame,
                &sources(),
                at_ms(ms),
            )
            .unwrap();
            let reference = CpuSceneCompositor::compose_transition(
                &composer,
                TransitionKind::Fade,
                progress,
                &from,
                &to,
                &sources(),
                at_ms(ms),
            )
            .unwrap();
            assert_eq!(bytes(&drawn), bytes(&reference), "{ms} ms");
            assert_eq!(drawn.pts(), at_ms(ms));
        }
        // The ends are one scene alone, byte for byte.
        let first =
            TransitionComposer::compose_transition(&mut composer, &frame, &sources(), at_ms(100))
                .unwrap();
        let last =
            TransitionComposer::compose_transition(&mut composer, &frame, &sources(), at_ms(2_000))
                .unwrap();
        let alone = SceneComposer::compose(&mut composer, &from, &sources(), at_ms(100));
        assert_eq!(bytes(&first), bytes(&alone.unwrap()));
        let alone = SceneComposer::compose(&mut composer, &to, &sources(), at_ms(2_000));
        assert_eq!(bytes(&last), bytes(&alone.unwrap()));
    }

    #[test]
    fn a_studio_wipe_crosses_the_canvas_as_the_outputs_draw_it() {
        let mut composer = CpuSceneCompositor::new(CANVAS).unwrap();
        let (from, to) = (scene(0), scene(1));
        let mut seen = Vec::new();
        for (studio, direction) in [
            (StudioDirection::Left, WipeDirection::Left),
            (StudioDirection::Right, WipeDirection::Right),
            (StudioDirection::Up, WipeDirection::Up),
            (StudioDirection::Down, WipeDirection::Down),
        ] {
            let frame = ProgramTransition {
                from: &from,
                to: &to,
                transition: Studio::wipe_toward(studio, 1_000).unwrap(),
                start: at_ms(0),
            };
            let drawn = TransitionComposer::compose_transition(
                &mut composer,
                &frame,
                &sources(),
                at_ms(500),
            )
            .unwrap();
            let reference = CpuSceneCompositor::compose_transition(
                &composer,
                TransitionKind::Wipe {
                    direction,
                    softness: STUDIO_WIPE_SOFTNESS,
                },
                0.5,
                &from,
                &to,
                &sources(),
                at_ms(500),
            )
            .unwrap();
            assert_eq!(bytes(&drawn), bytes(&reference), "{studio:?}");
            // Midway, neither scene alone, and no direction as another.
            for scene in [&from, &to] {
                let alone = SceneComposer::compose(&mut composer, scene, &sources(), at_ms(500));
                assert_ne!(bytes(&drawn), bytes(&alone.unwrap()), "{studio:?}");
            }
            assert!(!seen.contains(&bytes(&drawn)), "{studio:?}");
            seen.push(bytes(&drawn));
        }
    }

    #[test]
    fn a_stinger_and_a_zero_time_base_are_refused() {
        let mut composer = CpuSceneCompositor::new(CANVAS).unwrap();
        let (from, to) = (scene(0), scene(1));
        let stinger = ProgramTransition {
            from: &from,
            to: &to,
            transition: Studio::stinger(1_000, 500).unwrap(),
            start: at_ms(0),
        };
        assert!(matches!(
            TransitionComposer::compose_transition(&mut composer, &stinger, &sources(), at_ms(10)),
            Err(CompositorError::Unsupported(_))
        ));
        let fade = ProgramTransition {
            transition: Studio::fade(1_000).unwrap(),
            start: Timestamp::new(0, 0),
            ..stinger
        };
        assert!(TransitionComposer::compose_transition(
            &mut composer,
            &fade,
            &sources(),
            at_ms(10)
        )
        .is_err());
    }
}
