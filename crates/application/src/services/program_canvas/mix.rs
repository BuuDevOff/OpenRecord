//! Fades and wipes in the program canvas (TASK.md 5.7b, ADR-0260).
//!
//! A canvas given a [`TransitionComposerFactory`]
//! ([`ProgramCanvas::with_transitions`]) composes with a
//! [`TransitionComposer`], so while a studio fade or wipe plays it draws
//! both scenes mixed, as the program preview shows them (ADR-0195): Record
//! and Go Live get the transition the user sees. Both scenes are laid out
//! in one step against one list of sources: the outgoing scene is
//! filtered first, then the incoming one against the sources that
//! filtering returned, whose originals keep their indices. When the mix
//! fails the incoming scene is drawn alone, a cut, and the failure logged
//! once until a mix succeeds again. A stinger keeps its own path
//! ([`super::program`]); a canvas without a transition composer draws a
//! fade or a wipe as a cut, as before.

use std::borrow::Cow;
use std::sync::Arc;

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_domain::scene::LayerEffects;
use openrecord_media_core::{Timestamp, VideoFrame};
use tracing::warn;

use super::effects;
use super::program::Shot;
use super::still::Made;
use super::{Laid, ProgramCanvas, Runner};
use crate::ports::compositor::{
    CanvasFormat, CompositorError, LayerFilter, ProgramTransition, Scene, SceneComposer,
    TransitionComposer,
};
use crate::services::card_effects::EffectsNow;
use crate::services::scene_sources::layers::FrameInfo;
use crate::services::scene_sources::over::{Over, Take};
use crate::services::studio::motion::{LaidOut, Layout};
use crate::services::studio::CollectionOnAir;

/// Makes the transition composer of a canvas, or says why it cannot.
pub type TransitionComposerFactory =
    Arc<dyn Fn(CanvasFormat) -> Result<Box<dyn TransitionComposer>, String> + Send + Sync>;

/// What a canvas composes with: a scene composer, or one that also mixes
/// two scenes.
pub(super) enum Composer {
    /// Draws one scene: fades and wipes are cuts.
    Scene(Box<dyn SceneComposer>),
    /// Also mixes two scenes.
    Mixing(Box<dyn TransitionComposer>),
}

impl Composer {
    /// Whether fades and wipes are mixed.
    pub(super) const fn mixes(&self) -> bool {
        matches!(self, Self::Mixing(_))
    }

    /// Compose `scene` alone.
    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        match self {
            Self::Scene(composer) => composer.compose(scene, sources, pts),
            Self::Mixing(composer) => composer.compose(scene, sources, pts),
        }
    }

    /// Compose `frame` of a fade or a wipe; a scene composer cannot.
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        match self {
            Self::Scene(_) => Err(CompositorError::Unsupported(
                "this composer draws one scene".into(),
            )),
            Self::Mixing(composer) => composer.compose_transition(frame, sources, pts),
        }
    }
}

/// The outgoing scene of a fade or a wipe as laid out for one frame,
/// naming the sources of the incoming one's [`Laid`].
pub(super) struct Outgoing {
    /// Its layers.
    pub scene: Scene,
    /// One filter chain per layer of `scene`, or none at all.
    pub chains: Vec<Vec<LayerFilter>>,
}

/// The other scene of a frame laid out: that of a stinger playing, whose
/// sources stay open, or the outgoing scene of a fade or a wipe, which is
/// drawn too, or of a motion, whose sources move.
pub(super) struct Other {
    laid: LaidOut,
    /// Whether it is the outgoing scene of a fade or a wipe.
    mixed: bool,
}

impl Other {
    /// The other scene of `shot` laid out on `canvas`, if it has one that
    /// can be laid out.
    pub(super) fn of(
        on_air: &CollectionOnAir,
        shot: &Shot,
        canvas: Size,
        size_of: &dyn Fn(SourceId) -> Option<Size>,
    ) -> Option<Self> {
        let other = shot.other?;
        let laid = on_air.lay_out(other, canvas, size_of).ok()?;
        Some(Self {
            laid,
            mixed: shot.mix.is_some(),
        })
    }

    /// The sources it shows, sized or not.
    pub(super) fn sources(&self) -> impl Iterator<Item = SourceId> + '_ {
        self.laid.0.sources()
    }

    /// Its layers and their effects.
    pub(super) fn laid(&mut self) -> &mut LaidOut {
        &mut self.laid
    }

    /// The layers of a frame that shows `shown`, with those of an outgoing
    /// scene drawn with it, each a source and its effects.
    pub(super) fn drawn<'a>(
        other: Option<&'a Self>,
        shown: &'a Layout,
    ) -> impl Iterator<Item = (SourceId, &'a LayerEffects)> {
        let mixed = other.filter(|other| other.mixed);
        let outgoing = mixed.map(|other| (&other.laid.0, other.laid.1.as_slice()));
        let scenes = [Some((shown.list(), shown.effects())), outgoing]
            .into_iter()
            .flatten();
        scenes.flat_map(|(list, effects)| {
            let sources = list.layers.iter().map(|layer| layer.source);
            sources.zip(effects)
        })
    }

    /// The layer effects whose masks a frame needs: `effects`, those of
    /// the scene drawn, and those of an outgoing scene drawn with it, at
    /// once, so neither forgets the other's masks.
    pub(super) fn masked<'a>(
        other: Option<&Self>,
        effects: &'a [LayerEffects],
    ) -> Cow<'a, [LayerEffects]> {
        match other {
            Some(other) if other.mixed => Cow::Owned([effects, &other.laid.1].concat()),
            _ => Cow::Borrowed(effects),
        }
    }

    /// The outgoing scene of a fade or a wipe on a canvas `scale` times
    /// the size it was laid out on, over `background`, its sources found by `frame_of` and its masks by `mask_of`; `None` for
    /// a stinger's other scene, which is not drawn.
    pub(super) fn outgoing(
        self,
        scale: f64,
        background: [u8; 3],
        frame_of: &dyn Fn(SourceId, &LayerEffects) -> Option<FrameInfo>,
        mask_of: &dyn Fn(&str) -> Option<usize>,
        card: &EffectsNow,
    ) -> Option<Outgoing> {
        if !self.mixed {
            return None;
        }
        let laid = effects::effect_scene_with(
            &self.laid.0,
            &self.laid.1,
            scale,
            background,
            frame_of,
            mask_of,
            card,
        );
        Some(Outgoing {
            scene: laid.scene,
            chains: laid.chains,
        })
    }
}

impl ProgramCanvas {
    /// The same canvas, composing with the transition composers `make`
    /// makes instead of the composer of its ports, so a studio fade or
    /// wipe of the Program it follows mixes both scenes rather than
    /// cutting (ADR-0260). The composer is made when the canvas opens.
    #[must_use]
    pub fn with_transitions(mut self, make: TransitionComposerFactory) -> Self {
        self.transitions = Some(make);
        self
    }

    /// The composer of this canvas: a transition composer when one is
    /// set up, else that of the ports.
    pub(super) fn make_composer(&self) -> Result<Composer, String> {
        match &self.transitions {
            Some(make) => make(self.config.canvas).map(Composer::Mixing),
            None => (self.ports.composer)(self.config.canvas).map(Composer::Scene),
        }
    }
}

impl Runner {
    /// `over` once its filters have run, and `sources` with what they gave.
    fn filtered_over(
        &mut self,
        mut over: Over,
        sources: Vec<VideoFrame>,
        failed: &mut bool,
    ) -> (Over, Vec<VideoFrame>) {
        if over.chains.is_empty() {
            return (over, sources);
        }
        let drawn = (
            std::mem::take(&mut over.scene),
            std::mem::take(&mut over.chains),
        );
        let (scene, sources) = self.filtered(drawn, sources, failed);
        (over.filtered(scene), sources)
    }

    /// The frame of `laid` stamped `pts`, as `shot` asks: both scenes
    /// mixed while a fade or a wipe plays and the composer mixes, else the
    /// scene filtered with the stinger frame over it. `filter_failed` and
    /// `mix_failed` keep each failure logged once. A scene alone that is
    /// made of what the last one was is not composed again (ADR-0429).
    pub(super) fn compose_shot(
        &mut self,
        mut laid: Laid,
        shot: Shot,
        pts: Timestamp,
        filter_failed: &mut bool,
        mix_failed: &mut bool,
    ) -> Result<VideoFrame, CompositorError> {
        let made = if shot.mix.is_none() && shot.overlay.is_none() {
            Made::of(&laid)
        } else {
            None
        };
        if let Some(picture) = made.as_ref().and_then(|made| self.still.picture(made)) {
            return Ok(picture.with_pts(pts));
        }
        self.still.forget();
        let mixing = shot
            .mix
            .zip(laid.outgoing.take())
            .filter(|_| self.composer.mixes());
        if let Some((mix, outgoing)) = mixing {
            let over = std::mem::take(&mut laid.over);
            let Laid {
                scene,
                chains,
                sources,
                ..
            } = laid;
            let from = (outgoing.scene, outgoing.chains);
            let (mut from, sources) = self.filtered(from, sources, filter_failed);
            let (mut to, sources) = self.filtered((scene, chains), sources, filter_failed);
            let (over, sources) = self.filtered_over(over, sources, filter_failed);
            over.draw_filtered_over(Take::Other, &mut from);
            over.draw_filtered_over(Take::Scene, &mut to);
            let frame = ProgramTransition {
                from: &from,
                to: &to,
                transition: mix.transition,
                start: mix.start,
            };
            match self.composer.compose_transition(&frame, &sources, pts) {
                Ok(frame) => {
                    *mix_failed = false;
                    return Ok(frame);
                }
                Err(error) => {
                    if !*mix_failed {
                        warn!(%error, "the program canvas draws the transition as a cut");
                    }
                    *mix_failed = true;
                    return self.composer.compose(&to, &sources, pts);
                }
            }
        }
        let filters = !laid.chains.is_empty();
        let over = std::mem::take(&mut laid.over);
        let drawn = (laid.scene, laid.chains);
        let (mut scene, sources) = self.filtered(drawn, laid.sources, filter_failed);
        let (over, sources) = self.filtered_over(over, sources, filter_failed);
        // One over a single scene cuts with it, under the stinger; one over
        // both stays in front of the stinger too.
        over.draw_filtered_over(Take::SceneAlone, &mut scene);
        // A filter that failed is tried again on the next slot.
        let made = made.filter(|_| !(filters && *filter_failed));
        // The stinger frame goes over the filtered scene, so the filtered
        // layers keep their source indices.
        let (mut scene, sources) = self.overlaid(scene, sources, shot.overlay);
        over.draw_filtered_over(Take::Both, &mut scene);
        let picture = self.composer.compose(&scene, &sources, pts)?;
        if let Some(made) = made {
            self.still.keep(made, picture.clone());
        }
        Ok(picture)
    }
}
