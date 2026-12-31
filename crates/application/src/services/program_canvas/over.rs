//! The layers over all scenes in the program canvas (ADR-0464).
//!
//! They are laid out with the scene on air, against the same list of
//! sources ([`crate::services::scene_sources::over`]). Out of a transition
//! they are simply the last layers of the scene, so a scene that stands
//! still under layers that do is sent again rather than composed again
//! (ADR-0429). While a fade or a wipe plays, they are kept apart, filtered
//! once and drawn over both scenes, which gives the picture of the layers
//! over the mix. A stinger passes under those that go over both scenes.
//!
//! The full-screen game of a clip (ADR-0364) takes the place of the whole
//! picture, these layers included, as it does of the scene.

use std::borrow::Cow;
use std::time::Duration;

use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::{LayerEffects, LayerOutput};
use openrecord_domain::studio::StudioCanvas;

use super::program::Shot;
use super::{effects, Laid, OnAir, ProgramCanvas, Runner};
use crate::services::card_effects::EffectsNow;
use crate::services::scene_sources::inputs::Inputs;
use crate::services::scene_sources::layers::{FrameInfo, Skipped};
use crate::services::scene_sources::over::{LaidOver, Over, Take, Under};

impl ProgramCanvas {
    /// The same canvas, showing the layers over all scenes that `output`
    /// has; those of the stream unless said otherwise (ADR-0464).
    #[must_use]
    pub fn with_layers_of(mut self, output: LayerOutput) -> Self {
        self.layers_of = output;
        self
    }
}

impl Runner {
    /// The layers over the scenes of `on_air` at its time, laid out.
    pub(super) fn over_now(&mut self, inputs: &Inputs, on_air: OnAir<'_>) -> Vec<LaidOver> {
        let OnAir {
            shot,
            collection,
            now,
        } = on_air;
        let now = now.as_nanos().ok().and_then(|now| u64::try_from(now).ok());
        let now = Duration::from_nanos(now.unwrap_or_default());
        let canvas = self.layout.size;
        let under = shot.scene.map(|scene| Under {
            scene,
            other: shot.other,
        });
        let collection = (&*collection.scenes, collection.opened);
        let shown = self
            .over
            .follow(collection, StudioCanvas::of_shape(canvas), under, now);
        self.over
            .lay_out(shown, collection.0, canvas, now, &|source| {
                inputs.size_of(source)
            })
    }

    /// What is drawn of `over`, the frames and masks of its sources found
    /// by `frame_of` and `mask_of`, the effects of plugins held by `card`; what is not is added to `skipped`.
    pub(super) fn drawn_over(
        &self,
        over: &[LaidOver],
        frame_of: &dyn Fn(SourceId, &LayerEffects) -> Option<FrameInfo>,
        mask_of: &dyn Fn(&str) -> Option<usize>,
        card: &EffectsNow,
        skipped: &mut Vec<(SourceId, Skipped)>,
    ) -> Over {
        let canvas = self.config.canvas;
        #[allow(clippy::cast_precision_loss)]
        let size = (canvas.width as f32, canvas.height as f32);
        let mut drawn = Over::default();
        for layer in over {
            let mut built = effects::effect_scene_with(
                &layer.list,
                &layer.effects,
                self.layout.scale,
                self.config.background,
                frame_of,
                mask_of,
                card,
            );
            skipped.append(&mut built.skipped);
            drawn.push(layer, built.scene, built.chains, size);
        }
        drawn
    }
}

/// The effects whose masks a frame needs: `effects` and those of `over`.
pub(super) fn masked<'a>(
    effects: Cow<'a, [LayerEffects]>,
    over: &[LaidOver],
) -> Cow<'a, [LayerEffects]> {
    if over.is_empty() {
        return effects;
    }
    let mut all = effects.into_owned();
    all.extend(over.iter().flat_map(|layer| layer.effects.iter().cloned()));
    Cow::Owned(all)
}

/// `laid` with `over`: kept apart while `shot` mixes two scenes or plays a
/// stinger, the last layers of its scene otherwise.
pub(super) fn with(mut laid: Laid, over: Over, shot: &Shot) -> Laid {
    if shot.mix.is_some() || shot.overlay.is_some() {
        laid.over = over;
    } else {
        over.draw_over(Take::OverScene, &mut laid.scene, &mut laid.chains);
    }
    laid
}
