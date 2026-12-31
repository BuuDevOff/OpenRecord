//! Filters attached to scene layers (ADR-0127).
//!
//! A scene is given with one chain of [`LayerFilter`]s per layer (or none
//! at all). Before the scene is drawn, every layer with a chain gets a
//! filtered copy of its source, appended to the sources, and is pointed
//! at it; the original sources keep their indices, so an image mask names
//! one of them, and two layers that share a source can carry different
//! chains. Two layers with the same source and the same chain share one
//! filtered copy. The compositors then draw the rewritten scene as usual,
//! so blend modes, transforms and transitions apply to filtered sources
//! unchanged.

use std::sync::Arc;

use openrecord_application::ports::compositor::{CompositorError, LayerFilter, Scene};
use openrecord_media_core::VideoFrame;

use super::backdrop::backdrop;
use super::cache::has_effect;
use super::chroma_key::key_pass;
use super::color::color_pass;
use super::mask::mask_pass;
use super::{ChromaKey, ColorCorrection, ImageMask, MaskChannel, Work};
use crate::effect_room::make_room;

impl From<openrecord_domain::scene::ColorCorrection> for ColorCorrection {
    fn from(value: openrecord_domain::scene::ColorCorrection) -> Self {
        Self {
            brightness: value.brightness,
            contrast: value.contrast,
            saturation: value.saturation,
            gamma: value.gamma,
            hue_shift_degrees: value.hue_shift_degrees,
        }
    }
}

impl From<openrecord_domain::scene::ChromaKey> for ChromaKey {
    fn from(value: openrecord_domain::scene::ChromaKey) -> Self {
        Self {
            key: value.key,
            similarity: value.similarity,
            smoothness: value.smoothness,
            spill: value.spill,
        }
    }
}

impl From<openrecord_domain::scene::MaskChannel> for MaskChannel {
    fn from(value: openrecord_domain::scene::MaskChannel) -> Self {
        match value {
            openrecord_domain::scene::MaskChannel::Alpha => Self::Alpha,
            openrecord_domain::scene::MaskChannel::Luma => Self::Luma,
        }
    }
}

/// The parameters of an image mask filter.
pub(crate) fn image_mask_params(
    channel: openrecord_domain::scene::MaskChannel,
    invert: bool,
) -> ImageMask {
    ImageMask {
        channel: channel.into(),
        invert,
    }
}

/// `source` through `filter` on the CPU, as [`super::color_correct`],
/// [`super::chroma_key`] and [`super::image_mask`] compute it; an image
/// mask reads its image from `sources`. Every frame is a CPU BGRA8 or
/// RGBA8 frame of straight alpha.
pub fn apply_layer_filter(
    filter: &LayerFilter,
    source: &VideoFrame,
    sources: &[VideoFrame],
) -> Result<VideoFrame, CompositorError> {
    apply_work(filter, Work::Source(source), sources, None)
}

/// `work` through `filter`, written as [`Work::map`] writes.
fn apply_work(
    filter: &LayerFilter,
    work: Work<'_>,
    sources: &[VideoFrame],
    spare: Option<Arc<[u8]>>,
) -> Result<VideoFrame, CompositorError> {
    match *filter {
        LayerFilter::ColorCorrection(ref correction) => {
            color_pass(&(*correction).into(), work, spare)
        }
        LayerFilter::ChromaKey(ref key) => key_pass(&(*key).into(), work, spare),
        LayerFilter::ImageMask {
            mask,
            channel,
            invert,
        } => mask_pass(
            image_mask_params(channel, invert),
            work,
            mask_image(sources, mask)?,
            spare,
        ),
        LayerFilter::Backdrop { crop } => backdrop(crop, work.frame()),
        // The processor runs no shader (ADR-0455). A source that must not be
        // seen without its effect is not (ADR-0467).
        LayerFilter::Effect(ref run) if run.hides => Err(CompositorError::Unsupported(
            "the processor runs no effect of a plugin".into(),
        )),
        LayerFilter::Effect(_) => Ok(work.frame().clone()),
    }
}

/// `source` through every filter of `chain` in turn, the bytes
/// [`apply_layer_filter`] gives filter after filter; image masks read
/// `sources`. The first filter writes into `spare` when it fits and
/// nothing else holds it, else into a new buffer; the others overwrite
/// that buffer, which nothing else holds yet. An empty chain returns
/// `source`.
pub(crate) fn apply_chain(
    chain: &[LayerFilter],
    source: &VideoFrame,
    sources: &[VideoFrame],
    mut spare: Option<Arc<[u8]>>,
) -> Result<VideoFrame, CompositorError> {
    let mut work = Work::Source(source);
    for filter in chain {
        work = Work::Owned(apply_work(filter, work, sources, spare.take())?);
    }
    Ok(match work {
        Work::Source(frame) => frame.clone(),
        Work::Owned(frame) => frame,
    })
}

/// Source `index` of `sources`, as the image of a mask.
pub(crate) fn mask_image(
    sources: &[VideoFrame],
    index: usize,
) -> Result<&VideoFrame, CompositorError> {
    sources.get(index).ok_or_else(|| {
        CompositorError::Unsupported(format!(
            "the mask image is source {index} of {}",
            sources.len()
        ))
    })
}

/// `scene` with every layer that has a filter chain in `filters` pointed at
/// a filtered copy of its source, and the sources with those copies
/// appended, filtered on the CPU by [`apply_layer_filter`]. `filters` is
/// empty or holds one chain per layer, in order.
///
/// Call it again on its output for another scene (a transition's other
/// side): the original sources keep their indices.
pub fn filter_scene(
    scene: &Scene,
    filters: &[Vec<LayerFilter>],
    sources: &[VideoFrame],
) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
    let mut sources = sources.to_vec();
    let scene = filter_scene_chains(scene, filters, &mut sources, |chain, frame, originals| {
        apply_chain(chain, frame, originals, None)
    })?;
    Ok((scene, sources))
}

/// [`filter_scene`] with `apply` running each non-empty chain on a
/// layer's source, given the sources the call started with; filtered
/// copies are pushed onto `sources`. Errors are given their layer.
pub(crate) fn filter_scene_chains(
    scene: &Scene,
    filters: &[Vec<LayerFilter>],
    sources: &mut Vec<VideoFrame>,
    mut apply: impl FnMut(
        &[LayerFilter],
        &VideoFrame,
        &[VideoFrame],
    ) -> Result<VideoFrame, CompositorError>,
) -> Result<Scene, CompositorError> {
    if !filters.is_empty() && filters.len() != scene.layers.len() {
        return Err(CompositorError::Unsupported(format!(
            "{} filter chains for {} layers; give none or one per layer",
            filters.len(),
            scene.layers.len()
        )));
    }
    let originals = sources.len();
    let mut scene = scene.clone();
    // (source, chain index, filtered copy), to share a copy.
    let mut done: Vec<(usize, usize, usize)> = Vec::new();
    // A background is drawn over the layer as it was, whatever its size.
    let has_room = |chain: &[LayerFilter]| {
        has_effect(chain) && !matches!(chain.last(), Some(LayerFilter::Backdrop { .. }))
    };
    for (index, chain) in filters.iter().enumerate() {
        if chain.is_empty() {
            continue;
        }
        let layer = &mut scene.layers[index];
        let shared = done
            .iter()
            .find(|(source, other, _)| *source == layer.source && filters[*other] == *chain)
            .map(|(_, _, copy)| *copy);
        if let Some(copy) = shared {
            if has_room(chain) {
                make_room(layer, sources[layer.source].size(), sources[copy].size());
            }
            layer.source = copy;
            continue;
        }
        let invalid =
            |reason: String| CompositorError::Unsupported(format!("layer {index}: {reason}"));
        let source = sources
            .get(layer.source)
            .filter(|_| layer.source < originals)
            .ok_or_else(|| invalid(format!("source {} of {originals}", layer.source)))?;
        let frame =
            apply(chain, source, &sources[..originals]).map_err(|error| prefixed(index, error))?;
        if has_room(chain) {
            make_room(layer, source.size(), frame.size());
        }
        done.push((layer.source, index, sources.len()));
        layer.source = sources.len();
        sources.push(frame);
    }
    Ok(scene)
}

/// `error` with the layer it came from.
fn prefixed(index: usize, error: CompositorError) -> CompositorError {
    match error {
        CompositorError::Unsupported(reason) => {
            CompositorError::Unsupported(format!("layer {index}: {reason}"))
        }
        CompositorError::InvalidFrame(reason) => {
            CompositorError::InvalidFrame(format!("layer {index}: {reason}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::compositor::{
        BlendMode, CanvasFormat, Crop, Layer, LayerFilter, Rect, Scene,
    };
    use openrecord_domain::scene::{
        ChromaKey as SceneKey, ColorCorrection as SceneCorrection, MaskChannel as SceneChannel,
    };
    use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

    use super::super::test_support::{frame, hash};
    use super::super::{chroma_key, color_correct, image_mask};
    use super::*;
    use crate::{CpuSceneCompositor, LayerBlend, TransitionKind};

    const PTS: Timestamp = Timestamp::from_nanos(7);

    fn compositor() -> CpuSceneCompositor {
        CpuSceneCompositor::new(CanvasFormat {
            width: 64,
            height: 36,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        })
        .unwrap()
    }

    /// Noise over a green screen on the left third, half transparent at
    /// the bottom.
    fn camera() -> VideoFrame {
        frame(PixelFormat::Bgra8, 30, 20, |x, y| {
            let a = if y >= 16 { 128 } else { 255 };
            if x < 10 {
                [hash(x, y, 4) / 8, 230, hash(x, y, 5) / 8, a]
            } else {
                [hash(x, y, 1), hash(x, y, 2), hash(x, y, 3), a]
            }
        })
    }

    /// A luma ramp, smaller than the camera.
    fn ramp() -> VideoFrame {
        frame(PixelFormat::Rgba8, 7, 5, |x, y| {
            let v = u8::try_from((x * 36 + y * 9).min(255)).unwrap();
            [v, v, v, 255]
        })
    }

    fn warm() -> SceneCorrection {
        SceneCorrection {
            brightness: 0.05,
            contrast: 1.3,
            saturation: 1.4,
            gamma: 1.8,
            hue_shift_degrees: 25.0,
            opacity: 1.0,
        }
    }

    fn key() -> SceneKey {
        SceneKey {
            key: [0, 230, 0],
            similarity: 0.3,
            smoothness: 0.1,
            spill: 0.4,
        }
    }

    /// The camera twice and the ramp as a layer, over a blue background.
    fn scene() -> Scene {
        let mut rotated = Layer::new(0, Rect::new(30.0, 4.0, 28.0, 26.0));
        rotated.rotation_degrees = 20.0;
        rotated.opacity = 0.8;
        rotated.crop = Some(Crop {
            x: 2,
            y: 1,
            width: 26,
            height: 18,
        });
        Scene {
            background: [20, 40, 160],
            layers: vec![
                Layer::new(1, Rect::new(0.0, 0.0, 64.0, 36.0)),
                Layer::new(0, Rect::new(2.0, 3.0, 30.0, 20.0)),
                rotated,
            ],
        }
    }

    /// Format, size, stride, timestamp and bytes of a CPU frame.
    fn content(frame: &VideoFrame) -> (PixelFormat, u32, u32, u32, Timestamp, Vec<u8>) {
        let VideoFrame::Cpu {
            format,
            width,
            height,
            stride,
            data,
            pts,
            ..
        } = frame
        else {
            panic!("a CPU frame");
        };
        (*format, *width, *height, *stride, *pts, data.to_vec())
    }

    fn sources() -> Vec<VideoFrame> {
        vec![camera(), ramp()]
    }

    fn chains() -> Vec<Vec<LayerFilter>> {
        vec![
            Vec::new(),
            vec![
                LayerFilter::ChromaKey(key()),
                LayerFilter::ColorCorrection(warm()),
            ],
            vec![LayerFilter::ImageMask {
                mask: 1,
                channel: SceneChannel::Luma,
                invert: true,
            }],
        ]
    }

    #[test]
    fn a_filtered_scene_draws_the_sources_the_filters_return() {
        let compositor = compositor();
        let filtered = compositor
            .compose_filtered_rgb(&scene(), &chains(), &sources())
            .unwrap();
        // The same picture from sources filtered beforehand with the
        // filter functions themselves.
        let keyed = chroma_key(&key().into(), &camera()).unwrap();
        let keyed_warm = color_correct(&warm().into(), &keyed).unwrap();
        let masked = image_mask(
            &ImageMask {
                channel: MaskChannel::Luma,
                invert: true,
            },
            &camera(),
            &ramp(),
        )
        .unwrap();
        let mut by_hand = scene();
        by_hand.layers[1].source = 2;
        by_hand.layers[2].source = 3;
        let expected = compositor
            .compose_rgb(
                &by_hand,
                &[camera(), ramp(), keyed_warm.clone(), masked.clone()],
            )
            .unwrap();
        assert_eq!(filtered, expected);
        // And the filters change the picture.
        assert_ne!(
            filtered,
            compositor.compose_rgb(&scene(), &sources()).unwrap()
        );
        // The Y'CbCr frame is that canvas, stamped.
        let frame = compositor
            .compose_filtered(&scene(), &chains(), &sources(), PTS)
            .unwrap();
        assert_eq!(frame.pts(), PTS);
        let by_hand_frame = compositor
            .compose(&by_hand, &[camera(), ramp(), keyed_warm, masked], PTS)
            .unwrap();
        assert_eq!(content(&frame), content(&by_hand_frame));
    }

    #[test]
    fn no_chains_or_empty_chains_are_plain_compose() {
        let compositor = compositor();
        let plain = compositor.compose_rgb(&scene(), &sources()).unwrap();
        assert_eq!(
            compositor
                .compose_filtered_rgb(&scene(), &[], &sources())
                .unwrap(),
            plain
        );
        assert_eq!(
            compositor
                .compose_filtered_rgb(&scene(), &[Vec::new(), Vec::new(), Vec::new()], &sources())
                .unwrap(),
            plain
        );
        let (same, all) = filter_scene(&scene(), &[], &sources()).unwrap();
        assert_eq!(same, scene());
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn layers_sharing_a_source_get_their_own_chain_or_share_one_copy() {
        let mut two = scene();
        two.layers[0].source = 0;
        let warm_only = vec![LayerFilter::ColorCorrection(warm())];
        let keyed = vec![LayerFilter::ChromaKey(key())];
        // Three layers on the camera: two with the same chain, one other.
        let (rewritten, all) =
            filter_scene(&two, &[warm_only.clone(), keyed, warm_only], &sources()).unwrap();
        let used: Vec<usize> = rewritten.layers.iter().map(|layer| layer.source).collect();
        assert_eq!(used, [2, 3, 2]);
        assert_eq!(all.len(), 4);
        assert_eq!(
            content(&all[2]),
            content(&color_correct(&warm().into(), &camera()).unwrap())
        );
        assert_eq!(
            content(&all[3]),
            content(&chroma_key(&key().into(), &camera()).unwrap())
        );
    }

    #[test]
    fn blend_modes_come_from_the_layers_and_apply_to_filtered_sources() {
        let compositor = compositor();
        let modes = [BlendMode::Normal, BlendMode::Screen, BlendMode::Multiply];
        let mut blended = scene();
        for (layer, mode) in blended.layers.iter_mut().zip(modes) {
            layer.blend = mode;
        }
        let from_layers = compositor
            .compose_filtered_rgb(&blended, &chains(), &sources())
            .unwrap();
        let (filtered, all) = filter_scene(&scene(), &chains(), &sources()).unwrap();
        let overridden = compositor
            .compose_blended_rgb(&filtered, &modes.map(LayerBlend::from), &all)
            .unwrap();
        assert_eq!(from_layers, overridden);
        assert_ne!(
            from_layers,
            compositor
                .compose_filtered_rgb(&scene(), &chains(), &sources())
                .unwrap()
        );
    }

    #[test]
    fn both_sides_of_a_transition_can_be_filtered() {
        let compositor = compositor();
        let other = Scene {
            background: [0, 0, 0],
            layers: vec![Layer::new(0, Rect::new(10.0, 5.0, 40.0, 20.0))],
        };
        let other_chain = vec![vec![LayerFilter::ColorCorrection(SceneCorrection {
            saturation: 0.0,
            ..SceneCorrection::default()
        })]];
        let (from, after_from) = filter_scene(&scene(), &chains(), &sources()).unwrap();
        let (to, all) = filter_scene(&other, &other_chain, &after_from).unwrap();
        for (progress, expected) in [
            (
                0.0,
                compositor
                    .compose_filtered_rgb(&scene(), &chains(), &sources())
                    .unwrap(),
            ),
            (
                1.0,
                compositor
                    .compose_filtered_rgb(&other, &other_chain, &sources())
                    .unwrap(),
            ),
        ] {
            let mixed = compositor
                .compose_transition_rgb(TransitionKind::Fade, progress, &from, &to, &all)
                .unwrap();
            assert_eq!(mixed, expected, "progress {progress}");
        }
    }

    #[test]
    fn bad_chains_are_refused_with_their_layer() {
        let compositor = compositor();
        let error = compositor
            .compose_filtered_rgb(&scene(), &chains()[..2], &sources())
            .unwrap_err();
        assert!(
            error.to_string().contains("2 filter chains for 3 layers"),
            "{error}"
        );
        let mut far = chains();
        far[2] = vec![LayerFilter::ImageMask {
            mask: 9,
            channel: SceneChannel::Alpha,
            invert: false,
        }];
        let error = compositor
            .compose_filtered_rgb(&scene(), &far, &sources())
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("layer 2: the mask image is source 9 of 2"),
            "{error}"
        );
        let mut out_of_range = chains();
        out_of_range[1] = vec![LayerFilter::ChromaKey(SceneKey {
            similarity: 2.0,
            ..key()
        })];
        let error = compositor
            .compose_filtered_rgb(&scene(), &out_of_range, &sources())
            .unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("unsupported: layer 1: similarity"),
            "{error}"
        );
        let mut missing = scene();
        missing.layers[1].source = 5;
        let error = compositor
            .compose_filtered_rgb(&missing, &chains(), &sources())
            .unwrap_err();
        assert!(
            error.to_string().contains("layer 1: source 5 of 2"),
            "{error}"
        );
    }

    #[test]
    fn scene_parameters_map_to_the_filters_field_by_field() {
        let correction = ColorCorrection::from(warm());
        assert_eq!(
            (
                correction.brightness,
                correction.contrast,
                correction.saturation,
                correction.gamma,
                correction.hue_shift_degrees
            ),
            (0.05, 1.3, 1.4, 1.8, 25.0)
        );
        let keyed = ChromaKey::from(key());
        assert_eq!(
            (keyed.key, keyed.similarity, keyed.smoothness, keyed.spill),
            ([0, 230, 0], 0.3, 0.1, 0.4)
        );
        assert_eq!(MaskChannel::from(SceneChannel::Alpha), MaskChannel::Alpha);
        assert_eq!(MaskChannel::from(SceneChannel::Luma), MaskChannel::Luma);
        assert_eq!(
            ColorCorrection::from(SceneCorrection::default()),
            ColorCorrection::default()
        );
        assert_eq!(ChromaKey::from(SceneKey::default()), ChromaKey::default());
        // A scene item's image mask needs its image among the sources.
        let mask = openrecord_domain::scene::SourceFilter::ImageMask(
            openrecord_domain::scene::ImageMask::default(),
        );
        assert_eq!(LayerFilter::from_scene(&mask, None), None);
        assert_eq!(
            LayerFilter::from_scene(&mask, Some(4)),
            Some(LayerFilter::ImageMask {
                mask: 4,
                channel: SceneChannel::Alpha,
                invert: false
            })
        );
        assert_eq!(
            LayerFilter::from_scene(
                &openrecord_domain::scene::SourceFilter::ChromaKey(key()),
                None
            ),
            Some(LayerFilter::ChromaKey(key()))
        );
    }

    #[test]
    fn the_processor_refuses_an_effect_that_hides_its_source() {
        use openrecord_application::ports::compositor::{EffectProgram, EffectRun};
        let program = std::sync::Arc::new(EffectProgram {
            passes: Vec::new(),
            remembers: None,
            code: Vec::new(),
        });
        let chain = |hides| {
            let run = EffectRun::new(program.clone(), [[0.0; 4]; 16]);
            vec![LayerFilter::Effect(Box::new(EffectRun { hides, ..run }))]
        };
        let sources = [camera()];
        let shown = apply_chain(&chain(false), &camera(), &sources, None).unwrap();
        assert_eq!(content(&shown), content(&camera()));
        assert!(apply_chain(&chain(true), &camera(), &sources, None).is_err());
    }
}
