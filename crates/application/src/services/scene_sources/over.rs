//! The layers over all scenes in a view of the scenes (ADR-0464): which are
//! shown at a moment, how far each has come, and what is drawn of them. The
//! program canvas and the previews share this, so they show the same.
//!
//! [`OverTrack`] follows the switch of each layer. A layer switched on or
//! off comes or goes over its own time, and turns back from where it is
//! when it is switched again meanwhile. What a view finds when it starts,
//! or when another collection is opened, is at rest: a recording never
//! opens on a logo sliding in. A layer that comes waits, at most
//! [`SOURCES_WAIT`], for its sources to have a picture, so that a webcam
//! does not slide in empty.
//!
//! Both scenes of a fade or a wipe take the layers that go over them. Every
//! blend mode is an affine function of the picture under the layer, so the
//! mix of both pictures is the layer over their mix: a layer over both
//! scenes stands still while they change under it, and one that is over a
//! single one comes or goes with it. A motion (ADR-0463) draws one scene: a
//! layer over both stands still there too, and one over a single one fades as
//! the motion goes.

use std::time::Duration;

use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::{
    LayerEffects, LayerOutput, LayerTransitionKind, RenderList, SceneCollection, SceneError,
    SceneLayer,
};
use openrecord_domain::studio::{StudioCanvas, TransitionKind};
use tracing::warn;

use crate::ports::compositor::{ClipEdge, Layer, LayerClip, LayerFilter, Scene};
use crate::services::card_effects::hides;
use crate::services::studio::motion::{LaidOut, Playing};

/// How long a layer that comes waits for the pictures of its sources.
pub(crate) const SOURCES_WAIT: Duration = Duration::from_millis(500);

/// The scenes a frame shows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Under {
    /// The scene drawn; the incoming one of a fade or a wipe.
    pub scene: SceneId,
    /// The other scene of a transition that plays.
    pub other: Option<SceneId>,
    /// How far a motion from the other scene has come, 0 to 1 (ADR-0463).
    pub motion: Option<f64>,
}

impl Under {
    /// What is under the layers while `scene` is drawn, one of those of the
    /// transition `playing` when there is one.
    pub(crate) fn of(scene: Option<SceneId>, playing: Option<&Playing>) -> Option<Self> {
        let scene = scene?;
        let moves = playing.filter(|one| one.transition.kind() == TransitionKind::Motion);
        Some(Self {
            scene,
            other: playing.map(|playing| {
                if scene == playing.to {
                    playing.from
                } else {
                    playing.to
                }
            }),
            motion: moves.map(Playing::progress),
        })
    }
}

/// A layer shown at a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shown {
    /// The scene it shows.
    pub scene: SceneId,
    kind: LayerTransitionKind,
    /// How far it has come: 0 gone, 1 there.
    level: f64,
    /// How much of it a motion shows: one that is over a single scene comes
    /// or goes with that scene.
    share: f64,
    /// Whether it is over the scene drawn.
    on_scene: bool,
    /// Whether it is over the other scene.
    on_other: bool,
}

/// Which layers of a frame to take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Take {
    /// Those over the scene drawn.
    Scene,
    /// Those over the other scene.
    Other,
    /// Those over the scene drawn alone.
    SceneAlone,
    /// Those over both.
    Both,
}

impl Take {
    const fn takes(self, on_scene: bool, on_other: bool) -> bool {
        match self {
            Self::Scene => on_scene,
            Self::Other => on_other,
            Self::SceneAlone => on_scene && !on_other,
            Self::Both => on_scene && on_other,
        }
    }
}

/// Where the switch of a layer is.
#[derive(Debug, Clone, Copy)]
struct Switch {
    scene: SceneId,
    on: bool,
    /// How far it had come at `since`.
    from: f64,
    since: Duration,
    /// Coming, and its sources have no picture yet.
    waits: bool,
}

impl Switch {
    const fn at_rest(scene: SceneId, on: bool) -> Self {
        Self {
            scene,
            on,
            from: if on { 1.0 } else { 0.0 },
            since: Duration::ZERO,
            waits: false,
        }
    }

    /// How far it has come at `now`, taking `lasts` from end to end.
    fn level(&self, now: Duration, lasts: Duration) -> f64 {
        if self.waits {
            return self.from;
        }
        let target = if self.on { 1.0 } else { 0.0 };
        if lasts.is_zero() {
            return target;
        }
        let gone = now.saturating_sub(self.since).as_secs_f64() / lasts.as_secs_f64();
        if self.on {
            (self.from + gone).min(1.0)
        } else {
            (self.from - gone).max(0.0)
        }
    }
}

/// The layers over all scenes, as one view shows them.
#[derive(Debug)]
pub(crate) struct OverTrack {
    output: LayerOutput,
    /// The collection followed, by the scene service's `opened`.
    opened: Option<u64>,
    switches: Vec<Switch>,
    moving: bool,
}

impl OverTrack {
    /// The layers of a view that shows what `output` does.
    pub(crate) const fn new(output: LayerOutput) -> Self {
        Self {
            output,
            opened: None,
            switches: Vec::new(),
            moving: false,
        }
    }

    /// The layers shown at `now` over `under` on `canvas`, back to front,
    /// those that come and wait for their sources included. `opened` tells
    /// the collections apart.
    pub(crate) fn follow(
        &mut self,
        (collection, opened): (&SceneCollection, u64),
        canvas: StudioCanvas,
        under: Option<Under>,
        now: Duration,
    ) -> Vec<Shown> {
        let layers = collection.layers();
        self.moving = false;
        if self.opened != Some(opened) {
            self.opened = Some(opened);
            self.switches = layers
                .iter()
                .map(|layer| Switch::at_rest(layer.scene, layer.visible))
                .collect();
        }
        self.switches
            .retain(|switch| layers.iter().any(|layer| layer.scene == switch.scene));
        let mut shown = Vec::new();
        for layer in layers {
            let level = self.level_of(layer, now);
            let coming = layer.visible && level < 1.0;
            let Some(under) = under.filter(|_| level > 0.0 || coming) else {
                continue;
            };
            let on_scene = layer.goes_over(under.scene);
            let on_other = under.other.is_some_and(|other| layer.goes_over(other));
            if !(on_scene || on_other) || !layer.is_on(canvas) || !layer.is_in(self.output) {
                continue;
            }
            // A motion is one scene, which has the layers of both.
            let (share, on_scene, on_other) = match under.motion {
                None => (1.0, on_scene, on_other),
                Some(_) if on_scene && on_other => (1.0, true, false),
                Some(gone) if on_scene => (gone, true, false),
                Some(gone) => (1.0 - gone, true, false),
            };
            self.moving |= level < 1.0;
            shown.push(Shown {
                scene: layer.scene,
                kind: layer.transition,
                level,
                share,
                on_scene,
                on_other,
            });
        }
        shown
    }

    /// How far `layer` has come at `now`, its switch followed.
    fn level_of(&mut self, layer: &SceneLayer, now: Duration) -> f64 {
        let lasts = layer.duration();
        let known = self
            .switches
            .iter()
            .position(|switch| switch.scene == layer.scene);
        let at = known.unwrap_or_else(|| {
            // New since the last frame: it comes as one switched on.
            self.switches.push(Switch::at_rest(layer.scene, false));
            self.switches.len() - 1
        });
        let switch = &mut self.switches[at];
        if switch.on != layer.visible {
            *switch = Switch {
                on: layer.visible,
                from: switch.level(now, lasts),
                since: now,
                waits: layer.visible && !lasts.is_zero(),
                ..*switch
            };
        } else if switch.waits && now.saturating_sub(switch.since) >= SOURCES_WAIT {
            switch.since = now;
            switch.waits = false;
        }
        switch.level(now, lasts)
    }

    /// Whether a layer shown by the last frame comes or goes: the next one
    /// is another picture.
    pub(crate) const fn moving(&self) -> bool {
        self.moving
    }

    /// The sources of the layer that shows `scene` have their pictures at
    /// `now`: it waits no more.
    fn has_pictures(&mut self, scene: SceneId, now: Duration) {
        let waiting = self
            .switches
            .iter_mut()
            .find(|switch| switch.scene == scene && switch.waits);
        if let Some(switch) = waiting {
            switch.waits = false;
            switch.since = now;
        }
    }

    /// `shown`, the scene of each laid out by `lay`. A layer that cannot be
    /// laid out is left out.
    pub(crate) fn lay_out(
        &mut self,
        shown: Vec<Shown>,
        now: Duration,
        lay: &dyn Fn(SceneId) -> Result<LaidOut, SceneError>,
    ) -> Vec<LaidOver> {
        let mut laid = Vec::with_capacity(shown.len());
        for shown in shown {
            match lay(shown.scene) {
                Ok((list, effects)) => {
                    if list.unsized_sources.is_empty() {
                        self.has_pictures(shown.scene, now);
                    }
                    laid.push(LaidOver {
                        shown,
                        list,
                        effects,
                    });
                }
                Err(error) => warn!(%error, "a layer over the scenes could not be laid out"),
            }
        }
        laid
    }
}

/// A layer laid out, its sources to be found.
#[derive(Debug)]
pub(crate) struct LaidOver {
    shown: Shown,
    /// What its scene draws.
    pub list: RenderList,
    /// The effects of what it draws, in the same order.
    pub effects: Vec<LayerEffects>,
}

impl LaidOver {
    /// What `layers` draw, each a source and its effects.
    pub(crate) fn drawn(layers: &[Self]) -> impl Iterator<Item = (SourceId, &LayerEffects)> {
        layers.iter().flat_map(|layer| {
            let sources = layer.list.layers.iter().map(|drawn| drawn.source);
            sources.zip(&layer.effects)
        })
    }
}

/// What is drawn of the layers over the scenes: the sources they name are
/// those of the frame's scenes.
#[derive(Debug, Clone, Default)]
pub(crate) struct Over {
    /// What is drawn, back to front.
    pub scene: Scene,
    /// One filter chain for each, or none at all.
    pub chains: Vec<Vec<LayerFilter>>,
    /// Whether each is over the scene drawn and over the other one.
    on: Vec<(bool, bool)>,
    /// Whether an effect hides each, once they are taken to be filtered.
    hidden: Vec<bool>,
}

impl Over {
    /// Add `layer`, which draws `scene` with `chains`, on a canvas of
    /// `width` × `height` pixels.
    pub(crate) fn push(
        &mut self,
        layer: &LaidOver,
        mut scene: Scene,
        chains: Vec<Vec<LayerFilter>>,
        (width, height): (f32, f32),
    ) {
        let shown = &layer.shown;
        if shown.level <= 0.0 || shown.share <= 0.0 {
            return;
        }
        placed(&mut scene.layers, shown.kind, shown.level, (width, height));
        #[allow(clippy::cast_possible_truncation)]
        let share = shown.share as f32;
        for drawn in &mut scene.layers {
            drawn.opacity *= share;
        }
        self.on.extend(
            scene
                .layers
                .iter()
                .map(|_| (shown.on_scene, shown.on_other)),
        );
        append((&mut self.scene, &mut self.chains), (scene.layers, chains));
    }

    /// Whether nothing is drawn.
    pub(crate) fn is_empty(&self) -> bool {
        self.scene.layers.is_empty()
    }

    /// Draw those `take` takes over `scene`, whose filter chains are
    /// `chains`.
    pub(crate) fn draw_over(
        &self,
        take: Take,
        scene: &mut Scene,
        chains: &mut Vec<Vec<LayerFilter>>,
    ) {
        let mut taken = (Vec::new(), Vec::new());
        for (at, (layer, on)) in self.scene.layers.iter().zip(&self.on).enumerate() {
            if take.takes(on.0, on.1) {
                taken.0.push(*layer);
                taken
                    .1
                    .push(self.chains.get(at).cloned().unwrap_or_default());
            }
        }
        if taken.1.iter().all(Vec::is_empty) {
            taken.1.clear();
        }
        append((scene, chains), taken);
    }

    /// Draw those `take` takes over `scene`, once their filters have run.
    pub(crate) fn draw_filtered_over(&self, take: Take, scene: &mut Scene) {
        let taken = self.scene.layers.iter().zip(&self.on);
        scene.layers.extend(
            taken
                .filter(|(_, on)| take.takes(on.0, on.1))
                .map(|(layer, _)| *layer),
        );
    }

    /// What is drawn and its chains, taken to be filtered.
    pub(crate) fn take_drawn(&mut self) -> (Scene, Vec<Vec<LayerFilter>>) {
        self.hidden = self.chains.iter().map(|chain| hides(chain)).collect();
        (
            std::mem::take(&mut self.scene),
            std::mem::take(&mut self.chains),
        )
    }

    /// The same layers drawn as `scene`, what filtering them gave. When the
    /// filters failed, those an effect hides are not in it.
    pub(crate) fn filtered(mut self, scene: Scene) -> Self {
        if scene.layers.len() != self.on.len() {
            let mut hidden = self.hidden.iter();
            self.on
                .retain(|_| !hidden.next().copied().unwrap_or_default());
        }
        debug_assert_eq!(scene.layers.len(), self.on.len());
        Self {
            scene,
            chains: Vec::new(),
            on: self.on,
            hidden: Vec::new(),
        }
    }
}

/// Add layers and their chains to a scene and its own, either of which may
/// have no chain at all.
fn append(
    (scene, chains): (&mut Scene, &mut Vec<Vec<LayerFilter>>),
    (layers, mut added): (Vec<Layer>, Vec<Vec<LayerFilter>>),
) {
    if !(chains.is_empty() && added.is_empty()) {
        chains.resize(scene.layers.len(), Vec::new());
        added.resize(layers.len(), Vec::new());
        chains.append(&mut added);
    }
    scene.layers.extend(layers);
}

/// `layers` as they are once `level` of the way in by `kind`.
fn placed(
    layers: &mut [Layer],
    kind: LayerTransitionKind,
    level: f64,
    (width, height): (f32, f32),
) {
    if level >= 1.0 {
        return;
    }
    // Slow at both ends, and the same curve both ways.
    let eased = level * level * 2.0f64.mul_add(-level, 3.0);
    #[allow(clippy::cast_possible_truncation)]
    let (level, out) = (level as f32, (1.0 - eased) as f32);
    let (x, y) = match kind {
        LayerTransitionKind::Cut => return,
        LayerTransitionKind::Fade => {
            for layer in layers {
                layer.opacity *= level;
            }
            return;
        }
        LayerTransitionKind::SlideLeft => (-width * out, 0.0),
        LayerTransitionKind::SlideRight => (width * out, 0.0),
        LayerTransitionKind::SlideTop => (0.0, -height * out),
        LayerTransitionKind::SlideBottom => (0.0, height * out),
    };
    for layer in layers {
        layer.rect.x += x;
        layer.rect.y += y;
        let mut clip = LayerClip::default();
        for edge in layer.clip.edges() {
            let moved = ClipEdge {
                offset: edge.normal[1].mul_add(y, edge.normal[0].mul_add(x, edge.offset)),
                ..*edge
            };
            // As many as there were.
            let _ = clip.push(moved);
        }
        layer.clip = clip;
    }
}

#[cfg(test)]
#[path = "over_tests.rs"]
mod tests;
