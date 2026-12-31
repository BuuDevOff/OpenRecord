//! Layers over all scenes (ADR-0464): scenes that stay in front of whatever
//! scene is on air.
//!
//! A [`SceneLayer`] shows one scene of the collection over the others, so a
//! layer holds whatever a scene can: a logo, a webcam, a chat, alerts,
//! groups, filters, and a layout of its own on the Mobile canvas. It opens
//! no source of its own and needs no identifier: a scene is a layer once at
//! most, and the layer is known by its scene.
//!
//! The collection lists its layers back to front.

use std::fmt;
use std::time::Duration;

use crate::ids::SceneId;
use crate::studio::{StudioCanvas, Transition};

use super::check::SceneError;
use super::collection::SceneCollection;

/// Most layers over the scenes of one collection.
pub const MAX_LAYERS: usize = 16;

/// How a layer comes and goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LayerTransitionKind {
    /// At once.
    Cut,
    /// From transparent to what it is, and back.
    #[default]
    Fade,
    /// In from the left edge of the canvas, and out through it.
    SlideLeft,
    /// In from the right edge, and out through it.
    SlideRight,
    /// In from the top edge, and out through it.
    SlideTop,
    /// In from the bottom edge, and out through it.
    SlideBottom,
}

impl LayerTransitionKind {
    /// Every kind, in the order they are offered.
    pub const ALL: [Self; 6] = [
        Self::Cut,
        Self::Fade,
        Self::SlideLeft,
        Self::SlideRight,
        Self::SlideTop,
        Self::SlideBottom,
    ];
}

/// An output a layer can be left out of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayerOutput {
    /// The recording.
    Recording,
    /// The stream, and all that shows what the stream does: the previews,
    /// the virtual camera and the clips.
    Stream,
}

/// A scene shown over the others.
// Four places it shows in, each on or off alone.
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneLayer {
    /// The scene it shows.
    pub scene: SceneId,
    /// Whether it is on.
    pub visible: bool,
    /// How it comes and goes.
    pub transition: LayerTransitionKind,
    /// How long that takes, in milliseconds; kept, and not used, by a cut.
    pub duration_ms: u32,
    /// The scenes it is not drawn over, each once.
    pub excluded: Vec<SceneId>,
    /// Whether the PC canvas shows it.
    pub on_pc: bool,
    /// Whether the Mobile canvas shows it.
    pub on_mobile: bool,
    /// Whether the recording has it.
    pub in_recording: bool,
    /// Whether the stream has it.
    pub in_stream: bool,
}

impl SceneLayer {
    /// How long a new layer takes to come and go, in milliseconds.
    pub const DEFAULT_MS: u32 = 300;

    /// `scene` over every other one, on both canvases and in every output.
    #[must_use]
    pub const fn new(scene: SceneId) -> Self {
        Self {
            scene,
            visible: true,
            transition: LayerTransitionKind::Fade,
            duration_ms: Self::DEFAULT_MS,
            excluded: Vec::new(),
            on_pc: true,
            on_mobile: true,
            in_recording: true,
            in_stream: true,
        }
    }

    /// How long it takes to come and go; nothing for a cut.
    #[must_use]
    pub fn duration(&self) -> Duration {
        match self.transition {
            LayerTransitionKind::Cut => Duration::ZERO,
            _ => Duration::from_millis(u64::from(self.duration_ms)),
        }
    }

    /// Whether `canvas` shows it.
    #[must_use]
    pub const fn is_on(&self, canvas: StudioCanvas) -> bool {
        match canvas {
            StudioCanvas::Pc => self.on_pc,
            StudioCanvas::Mobile => self.on_mobile,
        }
    }

    /// Whether `output` has it.
    #[must_use]
    pub const fn is_in(&self, output: LayerOutput) -> bool {
        match output {
            LayerOutput::Recording => self.in_recording,
            LayerOutput::Stream => self.in_stream,
        }
    }

    /// Whether it is drawn over `scene`, once on: neither over a scene it
    /// leaves out, nor over its own, which shows the same already.
    #[must_use]
    pub fn goes_over(&self, scene: SceneId) -> bool {
        self.scene != scene && !self.excluded.contains(&scene)
    }

    /// Whether it names `scene`, as what it shows or as one it leaves out.
    #[must_use]
    pub fn names(&self, scene: SceneId) -> bool {
        self.scene == scene || self.excluded.contains(&scene)
    }
}

/// Why the layers were refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerProblem {
    /// More than [`MAX_LAYERS`].
    TooMany,
    /// One scene is a layer twice, or left out twice by one layer.
    Twice,
    /// It takes less than 50 ms or more than 20 s to come and go.
    Duration,
}

impl fmt::Display for LayerProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooMany => "more than 16 layers over all scenes",
            Self::Twice => "a scene is named twice",
            Self::Duration => "the transition is not between 50 milliseconds and 20 seconds",
        })
    }
}

/// Check `layers` against the scenes `exists` knows.
pub(super) fn check(
    layers: &[SceneLayer],
    exists: impl Fn(SceneId) -> bool,
) -> Result<(), SceneError> {
    if layers.len() > MAX_LAYERS {
        return Err(SceneError::InvalidLayer(LayerProblem::TooMany));
    }
    for (at, layer) in layers.iter().enumerate() {
        let excluded = &layer.excluded;
        if let Some(gone) = std::iter::once(&layer.scene)
            .chain(excluded)
            .find(|scene| !exists(**scene))
        {
            return Err(SceneError::UnknownScene(*gone));
        }
        let twice = layers[..at].iter().any(|other| other.scene == layer.scene)
            || (1..excluded.len()).any(|at| excluded[..at].contains(&excluded[at]));
        if twice {
            return Err(SceneError::InvalidLayer(LayerProblem::Twice));
        }
        if !(Transition::MIN_MS..=Transition::MAX_MS).contains(&layer.duration_ms) {
            return Err(SceneError::InvalidLayer(LayerProblem::Duration));
        }
    }
    Ok(())
}

impl SceneCollection {
    /// The layer that shows `scene` over the others.
    #[must_use]
    pub fn layer(&self, scene: SceneId) -> Option<&SceneLayer> {
        self.layers().iter().find(|layer| layer.scene == scene)
    }

    /// The layers switched on that `canvas` shows over `scene`, back to
    /// front, whichever outputs have them.
    pub fn layers_over(
        &self,
        scene: SceneId,
        canvas: StudioCanvas,
    ) -> impl Iterator<Item = &SceneLayer> {
        self.layers()
            .iter()
            .filter(move |layer| layer.visible && layer.is_on(canvas) && layer.goes_over(scene))
    }

    /// This collection with its layers on or off as those of `live` are;
    /// `None` when they are already. A copy the Program is composed from
    /// keeps its layers as it has them, but a layer switched on or off goes
    /// on or off the air at once.
    #[must_use]
    pub fn switched_as(&self, live: &Self) -> Option<Self> {
        let now = |layer: &SceneLayer| {
            let live = live.layer(layer.scene);
            live.map_or(layer.visible, |live| live.visible)
        };
        if self
            .layers()
            .iter()
            .all(|layer| layer.visible == now(layer))
        {
            return None;
        }
        let layers = self.layers().iter().map(|layer| SceneLayer {
            visible: now(layer),
            ..layer.clone()
        });
        let mut switched = self.clone();
        switched.set_layers(layers.collect()).ok()?;
        Some(switched)
    }

    /// Whether the recording and the stream of `canvas` have different
    /// layers. One that is off counts: it may be shown at any time.
    #[must_use]
    pub fn outputs_differ(&self, canvas: StudioCanvas) -> bool {
        self.layers()
            .iter()
            .any(|layer| layer.is_on(canvas) && layer.in_recording != layer.in_stream)
    }
}

#[cfg(test)]
mod tests {
    use super::super::item::Scene;
    use super::*;

    fn id(raw: u64) -> SceneId {
        SceneId::from_raw(raw)
    }

    /// Three empty scenes, 1 to 3.
    fn collection() -> SceneCollection {
        let scenes = (1..=3).map(|raw| Scene::new(id(raw), format!("Scene {raw}")));
        SceneCollection::from_parts("Show".into(), Vec::new(), scenes.collect()).unwrap()
    }

    #[test]
    fn layers_are_replaced_whole_and_refused_whole() {
        let mut collection = collection();
        let over = SceneLayer {
            excluded: vec![id(2)],
            ..SceneLayer::new(id(3))
        };
        assert_eq!(collection.set_layers(vec![over.clone()]), Ok(Vec::new()));
        assert_eq!(collection.layer(id(3)), Some(&over));
        let before = collection.clone();
        let refused = |layers: Vec<SceneLayer>, error: SceneError| {
            let mut collection = before.clone();
            assert_eq!(collection.set_layers(layers), Err(error));
            assert_eq!(collection, before);
        };
        refused(
            vec![SceneLayer::new(id(9))],
            SceneError::UnknownScene(id(9)),
        );
        refused(
            vec![SceneLayer {
                excluded: vec![id(8)],
                ..SceneLayer::new(id(1))
            }],
            SceneError::UnknownScene(id(8)),
        );
        let twice = SceneError::InvalidLayer(LayerProblem::Twice);
        refused(
            vec![SceneLayer::new(id(1)), SceneLayer::new(id(1))],
            twice.clone(),
        );
        refused(
            vec![SceneLayer {
                excluded: vec![id(1), id(1)],
                ..over.clone()
            }],
            twice,
        );
        for duration_ms in [0, 49, 20_001] {
            refused(
                vec![SceneLayer {
                    duration_ms,
                    ..over.clone()
                }],
                SceneError::InvalidLayer(LayerProblem::Duration),
            );
        }
        refused(
            (0..17).map(|_| SceneLayer::new(id(1))).collect(),
            SceneError::InvalidLayer(LayerProblem::TooMany),
        );
    }

    #[test]
    fn a_scene_a_layer_names_is_in_use() {
        let mut collection = collection();
        let over = SceneLayer {
            excluded: vec![id(2)],
            ..SceneLayer::new(id(3))
        };
        collection.set_layers(vec![over]).unwrap();
        assert_eq!(collection.remove_scene(id(3)), Err(SceneError::SceneInUse));
        assert_eq!(collection.remove_scene(id(2)), Err(SceneError::SceneInUse));
        assert!(collection.remove_scene(id(1)).is_ok());
        collection.set_layers(Vec::new()).unwrap();
        assert!(collection.remove_scene(id(3)).is_ok());
    }

    #[test]
    fn a_layer_goes_over_every_scene_but_its_own_and_those_it_leaves_out() {
        let over = SceneLayer {
            excluded: vec![id(2)],
            ..SceneLayer::new(id(3))
        };
        assert!(over.goes_over(id(1)));
        assert!(!over.goes_over(id(2)));
        assert!(!over.goes_over(id(3)));
    }

    #[test]
    fn a_copy_follows_the_switches_of_its_layers_alone() {
        let mut copy = collection();
        copy.set_layers(vec![SceneLayer::new(id(3)), SceneLayer::new(id(2))])
            .unwrap();
        let mut live = copy.clone();
        assert_eq!(copy.switched_as(&live), None);
        // Another order, another transition and one layer less wait; the
        // switch does not.
        let off = SceneLayer {
            visible: false,
            transition: LayerTransitionKind::Cut,
            ..SceneLayer::new(id(3))
        };
        live.set_layers(vec![off]).unwrap();
        let followed = copy.switched_as(&live).unwrap();
        let mut expected = copy.layers().to_vec();
        expected[0].visible = false;
        assert_eq!(followed.layers(), expected);
    }

    #[test]
    fn a_layer_the_mobile_canvas_alone_shows_is_an_arrangement_of_its_own() {
        let mut collection = collection();
        assert!(!collection.shows_own_mobile_items(id(1)));
        collection.set_layers(vec![SceneLayer::new(id(3))]).unwrap();
        assert!(!collection.shows_own_mobile_items(id(1)));
        let mobile = SceneLayer {
            on_pc: false,
            ..SceneLayer::new(id(3))
        };
        collection.set_layers(vec![mobile]).unwrap();
        assert!(collection.shows_own_mobile_items(id(1)));
        assert!(!collection.shows_own_mobile_items(id(3)));
    }

    #[test]
    fn outputs_differ_on_the_canvases_that_show_such_a_layer() {
        let mut collection = collection();
        let clean = SceneLayer {
            visible: false,
            on_mobile: false,
            in_recording: false,
            ..SceneLayer::new(id(3))
        };
        collection
            .set_layers(vec![SceneLayer::new(id(1)), clean])
            .unwrap();
        assert!(collection.outputs_differ(StudioCanvas::Pc));
        assert!(!collection.outputs_differ(StudioCanvas::Mobile));
    }
}
