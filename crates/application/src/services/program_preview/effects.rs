//! The blend modes and filter chains of the program preview's layers
//! (ADR-0127).
//!
//! The preview skips render layers it cannot draw (no frame yet, skewed,
//! clipped), so a port layer's effects are those of the render layer it
//! was made from, given to it in the same step as the layer is pushed,
//! never the effects at the same index of the port scene.

use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::{LayerEffects, RenderList};

use super::masks::Masks;
use crate::ports::compositor::{LayerFilter, Scene};
use crate::services::card_effects::{EffectsNow, EffectsView};
use crate::services::scene_sources::layers::{preview_scene, FrameInfo, Skipped};

/// A preview scene with its layers' effects.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct EffectScene {
    /// The layers to draw, each in its own blend mode.
    pub scene: Scene,
    /// One filter chain per layer of `scene`, in order; empty when no
    /// layer has a filter, so a plain scene costs no filtering.
    pub chains: Vec<Vec<LayerFilter>>,
    /// The render layers not drawn, and why.
    pub skipped: Vec<(SourceId, Skipped)>,
}

/// What the filters of a view need besides the frames of its sources.
pub(super) struct FilterParts {
    /// The images of masks, and the pictures effects read.
    pub masks: Masks,
    /// The effects of plugins (ADR-0467).
    pub effects: EffectsView,
}

impl FilterParts {
    /// The effects for one picture made of layers with `effects`, those of
    /// both scenes of a transition, whose images are loaded from now on.
    pub(super) fn begin(&mut self, effects: &[LayerEffects]) -> EffectsNow {
        let card = self.effects.begin(effects.iter());
        self.masks.want(effects, &card);
        card
    }
}

/// The layers of `list` drawn on a preview `scale` times the size of the
/// canvas, over `background`, each with the blend mode and filter chain of
/// `effects`, one per render layer of `list` in order. `frame_of` finds a
/// source's frame for a layer with those effects, and `mask_of` the index among the sources of a mask
/// image by its path; a mask without one is left out and the layer drawn
/// unmasked, as when its file is missing. `card` holds the effects of plugins:
/// one that is not ready is left out too.
pub(super) fn effect_scene_with(
    list: &RenderList,
    effects: &[LayerEffects],
    scale: f64,
    background: [u8; 3],
    frame_of: &dyn Fn(SourceId, &LayerEffects) -> Option<FrameInfo>,
    mask_of: &dyn Fn(&str) -> Option<usize>,
    card: &EffectsNow,
) -> EffectScene {
    let mut scene = Scene {
        background,
        layers: Vec::with_capacity(list.layers.len()),
    };
    let mut chains = Vec::with_capacity(list.layers.len());
    let mut skipped = Vec::new();
    let plain = LayerEffects::default();
    for (index, layer) in list.layers.iter().enumerate() {
        // One render layer at a time, so what it gives is known to be
        // its own.
        let single = RenderList {
            canvas: list.canvas,
            layers: vec![layer.clone()],
            unsized_sources: Vec::new(),
            undrawn_sources: Vec::new(),
            truncated: false,
        };
        let effects = effects.get(index).unwrap_or(&plain);
        let Some(chain) = card.chain(&layer.path, effects, mask_of) else {
            // Its effect hides it and cannot run (ADR-0467).
            if !layer.background {
                skipped.push((layer.source, Skipped::Hidden));
            }
            continue;
        };
        let frame_of = |source| frame_of(source, effects);
        let (drawn, mut why) = preview_scene(&single, scale, background, &frame_of);
        // The item's own layer, which comes next, says why it is not drawn.
        if !layer.background {
            skipped.append(&mut why);
        }
        for mut port_layer in drawn.layers {
            port_layer.blend = effects.blend.into();
            port_layer.opacity = effects.opacity();
            let mut chain = chain.clone();
            if layer.background {
                chain.push(LayerFilter::Backdrop {
                    crop: port_layer.crop.take(),
                });
            }
            scene.layers.push(port_layer);
            chains.push(chain);
        }
    }
    if chains.iter().all(Vec::is_empty) {
        chains.clear();
    }
    EffectScene {
        scene,
        chains,
        skipped,
    }
}

/// [`effect_scene_with`] without an effect of a plugin.
#[cfg(test)]
pub(super) fn effect_scene(
    list: &RenderList,
    effects: &[LayerEffects],
    scale: f64,
    background: [u8; 3],
    frame_of: &dyn Fn(SourceId, &LayerEffects) -> Option<FrameInfo>,
    mask_of: &dyn Fn(&str) -> Option<usize>,
) -> EffectScene {
    let card = EffectsNow::none();
    effect_scene_with(list, effects, scale, background, frame_of, mask_of, &card)
}

#[cfg(test)]
mod tests {
    use openrecord_domain::canvas::Size;
    use openrecord_domain::ids::SceneItemId;
    use openrecord_domain::scene::{
        Affine2, BlendMode as SceneBlend, ColorCorrection, Crop, ImageMask, MaskChannel,
        RenderLayer, ScaleFilter, SourceFilter,
    };

    use super::*;
    use crate::ports::compositor::BlendMode;

    fn layer(source: u64) -> RenderLayer {
        RenderLayer {
            path: vec![SceneItemId::from_raw(source + 100)],
            source: SourceId::from_raw(source),
            source_size: Size::new(10, 10),
            crop: Crop::NONE,
            content_size: Size::new(10, 10),
            transform: Affine2::translation(f64::from(u32::try_from(source).unwrap()), 0.0),
            clips: Vec::new(),
            scale_filter: ScaleFilter::Automatic,
            background: false,
        }
    }

    fn list(layers: Vec<RenderLayer>) -> RenderList {
        RenderList {
            canvas: Size::new(1920, 1080),
            layers,
            unsized_sources: Vec::new(),
            undrawn_sources: Vec::new(),
            truncated: false,
        }
    }

    fn frame(source: SourceId, _: &LayerEffects) -> Option<FrameInfo> {
        // Source 2 has no frame yet.
        (source.get() != 2).then(|| FrameInfo {
            index: usize::try_from(source.get()).unwrap(),
            size: Size::new(10, 10),
            uniform: false,
        })
    }

    fn no_mask(_: &str) -> Option<usize> {
        None
    }

    fn warm() -> ColorCorrection {
        ColorCorrection {
            brightness: 0.1,
            ..ColorCorrection::default()
        }
    }

    #[test]
    fn a_colour_correction_draws_its_layer_at_its_opacity() {
        let effects = [LayerEffects {
            blend: SceneBlend::Normal,
            filters: vec![SourceFilter::ColorCorrection(ColorCorrection {
                opacity: 0.25,
                ..ColorCorrection::default()
            })],
            ..LayerEffects::default()
        }];
        let built = effect_scene(
            &list(vec![layer(1), layer(3)]),
            &effects,
            0.5,
            [0, 0, 0],
            &frame,
            &no_mask,
        );
        let drawn: Vec<f32> = built.scene.layers.iter().map(|l| l.opacity).collect();
        assert_eq!(drawn, [0.25, 1.0]);
    }

    #[test]
    fn a_layer_keeps_its_own_effects_when_one_before_it_is_skipped() {
        let effects = [
            LayerEffects {
                blend: SceneBlend::Screen,
                filters: Vec::new(),
                ..LayerEffects::default()
            },
            LayerEffects {
                blend: SceneBlend::Additive,
                filters: vec![SourceFilter::ColorCorrection(ColorCorrection::default())],
                ..LayerEffects::default()
            },
            LayerEffects {
                blend: SceneBlend::Multiply,
                filters: vec![SourceFilter::ColorCorrection(warm())],
                ..LayerEffects::default()
            },
        ];
        let built = effect_scene(
            &list(vec![layer(1), layer(2), layer(3)]),
            &effects,
            1.0,
            [0, 0, 0],
            &frame,
            &no_mask,
        );
        assert_eq!(built.skipped, [(SourceId::from_raw(2), Skipped::NoFrame)]);
        let sources: Vec<usize> = built.scene.layers.iter().map(|l| l.source).collect();
        assert_eq!(sources, [1, 3]);
        assert_eq!(built.scene.layers[0].blend, BlendMode::Screen);
        assert_eq!(built.scene.layers[1].blend, BlendMode::Multiply);
        assert_eq!(built.chains.len(), built.scene.layers.len());
        assert_eq!(built.chains[0], Vec::new());
        assert_eq!(built.chains[1], [LayerFilter::ColorCorrection(warm())]);
    }

    #[test]
    fn a_scene_without_filters_has_no_chain_and_a_mask_is_left_out() {
        let mask = SourceFilter::ImageMask(ImageMask {
            file: Some("mask.png".into()),
            channel: MaskChannel::Alpha,
            invert: false,
        });
        let effects = [
            LayerEffects {
                blend: SceneBlend::Additive,
                filters: vec![mask],
                ..LayerEffects::default()
            },
            LayerEffects::default(),
        ];
        let built = effect_scene(
            &list(vec![layer(1), layer(3)]),
            &effects,
            0.5,
            [1, 2, 3],
            &frame,
            &no_mask,
        );
        assert_eq!(built.scene.background, [1, 2, 3]);
        assert_eq!(built.scene.layers.len(), 2);
        assert_eq!(built.scene.layers[0].blend, BlendMode::Additive);
        assert_eq!(built.scene.layers[1].blend, BlendMode::Normal);
        // The mask's image is not loaded: no chain is left, so nothing is
        // filtered.
        assert_eq!(built.chains, Vec::<Vec<LayerFilter>>::new());
    }

    #[test]
    fn missing_effects_draw_the_layer_plain() {
        let built = effect_scene(&list(vec![layer(1)]), &[], 1.0, [0, 0, 0], &frame, &no_mask);
        assert_eq!(built.scene.layers.len(), 1);
        assert_eq!(built.scene.layers[0].blend, BlendMode::Normal);
        assert_eq!(built.chains, Vec::<Vec<LayerFilter>>::new());
    }

    #[test]
    fn a_mask_whose_image_is_among_the_sources_is_kept() {
        let mask = |file: Option<&str>| {
            SourceFilter::ImageMask(ImageMask {
                file: file.map(str::to_owned),
                channel: MaskChannel::Luma,
                invert: true,
            })
        };
        let effects = [LayerEffects {
            blend: SceneBlend::Normal,
            filters: vec![mask(Some("other.png")), mask(Some("mask.png")), mask(None)],
            ..LayerEffects::default()
        }];
        let built = effect_scene(
            &list(vec![layer(1)]),
            &effects,
            1.0,
            [0, 0, 0],
            &frame,
            &|path| (path == "mask.png").then_some(9),
        );
        assert_eq!(
            built.chains,
            [vec![LayerFilter::ImageMask {
                mask: 9,
                channel: MaskChannel::Luma,
                invert: true,
            }]]
        );
    }

    #[test]
    fn a_background_blurs_its_layer_after_the_filters_and_takes_the_crop() {
        let size = openrecord_domain::scene::Crop {
            left: 10,
            ..openrecord_domain::scene::Crop::NONE
        };
        let of = RenderLayer {
            crop: size,
            content_size: Size::new(90, 100),
            source_size: Size::new(100, 100),
            ..layer(1)
        };
        let list = RenderList {
            canvas: Size::new(1920, 1080),
            layers: vec![
                RenderLayer {
                    background: true,
                    ..of.clone()
                },
                of,
            ],
            unsized_sources: Vec::new(),
            undrawn_sources: Vec::new(),
            truncated: false,
        };
        let filters = vec![SourceFilter::ColorCorrection(ColorCorrection::default())];
        let effects = LayerEffects {
            filters,
            ..LayerEffects::default()
        };
        let built = |frame: Option<FrameInfo>| {
            effect_scene(
                &list,
                &[effects.clone(), effects.clone()],
                1.0,
                [0, 0, 0],
                &move |_, _| frame,
                &|_| None,
            )
        };
        let drawn = built(Some(FrameInfo {
            index: 0,
            size: Size::new(100, 100),
            uniform: false,
        }));
        let correction = LayerFilter::ColorCorrection(ColorCorrection::default());
        let crop = drawn.scene.layers[1].crop;
        assert_eq!(crop.map(|crop| (crop.x, crop.width)), Some((10, 90)));
        assert_eq!(drawn.scene.layers[0].crop, None);
        assert_eq!(
            drawn.chains,
            [
                vec![correction.clone(), LayerFilter::Backdrop { crop }],
                vec![correction]
            ]
        );
        // Without a picture, the item says so once.
        assert_eq!(built(None).skipped.len(), 1);
    }
}
