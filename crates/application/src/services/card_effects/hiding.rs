//! What a view draws when the filters of its layers fail (ADR-0467): the
//! layers whose effect hides their source are left out, never drawn as they
//! are.

use openrecord_media_core::VideoFrame;

use crate::ports::compositor::{CompositorError, LayerFilter, Scene, SceneFilterer};

/// Whether a layer with `chain` must not be drawn without it.
pub(crate) fn hides(chain: &[LayerFilter]) -> bool {
    let hides = |filter: &LayerFilter| matches!(filter, LayerFilter::Effect(run) if run.hides);
    chain.iter().any(hides)
}

/// `scene` and its `chains` without the layers that hide their source.
fn without_hidden(scene: Scene, chains: Vec<Vec<LayerFilter>>) -> (Scene, Vec<Vec<LayerFilter>>) {
    if !chains.iter().any(|chain| hides(chain)) {
        return (scene, chains);
    }
    let background = scene.background;
    let kept = scene.layers.into_iter().zip(chains);
    let (layers, chains) = kept.filter(|(_, chain)| !hides(chain)).unzip();
    (Scene { background, layers }, chains)
}

/// `scene` with its layers passed through their `chains`, one for each or
/// none at all, by `filterer`. When it fails, or without one, the layers
/// whose effect hides their source are left out, and the others are filtered
/// again, or drawn as they are when that fails too; with why it failed.
pub(crate) fn filtered(
    filterer: Option<&dyn SceneFilterer>,
    scene: Scene,
    chains: Vec<Vec<LayerFilter>>,
    sources: Vec<VideoFrame>,
) -> (Scene, Vec<VideoFrame>, Option<CompositorError>) {
    if chains.is_empty() {
        return (scene, sources, None);
    }
    let Some(filterer) = filterer else {
        return (without_hidden(scene, chains).0, sources, None);
    };
    let error = match filterer.filter_scene(&scene, &chains, &sources) {
        Ok((scene, sources)) => return (scene, sources, None),
        Err(error) => error,
    };
    let count = scene.layers.len();
    let (scene, chains) = without_hidden(scene, chains);
    if scene.layers.len() < count && chains.iter().any(|chain| !chain.is_empty()) {
        if let Ok((scene, sources)) = filterer.filter_scene(&scene, &chains, &sources) {
            return (scene, sources, Some(error));
        }
    }
    (scene, sources, Some(error))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ports::compositor::{EffectProgram, EffectRun, Layer, Rect};

    /// Fails as soon as a layer has an effect, or always.
    struct Failing {
        always: bool,
    }

    impl SceneFilterer for Failing {
        fn filter_scene(
            &self,
            scene: &Scene,
            filters: &[Vec<LayerFilter>],
            sources: &[VideoFrame],
        ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
            let effect = |filter: &LayerFilter| matches!(filter, LayerFilter::Effect(_));
            if self.always || filters.iter().flatten().any(effect) {
                return Err(CompositorError::Unsupported("no card".into()));
            }
            // Said by the background: the others were filtered.
            let background = [1; 3];
            Ok((
                Scene {
                    background,
                    ..scene.clone()
                },
                sources.to_vec(),
            ))
        }
    }

    fn effect(hides: bool) -> LayerFilter {
        let program = EffectProgram {
            passes: Vec::new(),
            remembers: None,
            code: Vec::new(),
        };
        let run = EffectRun::new(Arc::new(program), [[0.0; 4]; 16]);
        LayerFilter::Effect(Box::new(EffectRun { hides, ..run }))
    }

    /// The sources of the layers drawn, whether they were filtered, and
    /// whether it failed.
    fn drawn(filterer: Option<&Failing>, hides: bool) -> (Vec<usize>, bool, bool) {
        let layer = |source| Layer::new(source, Rect::new(0.0, 0.0, 1.0, 1.0));
        let scene = Scene {
            background: [0; 3],
            layers: vec![layer(0), layer(1)],
        };
        let own =
            LayerFilter::ColorCorrection(openrecord_domain::scene::ColorCorrection::default());
        let chains = vec![vec![effect(hides)], vec![own]];
        let filterer = filterer.map(|filterer| filterer as &dyn SceneFilterer);
        let (scene, _, error) = filtered(filterer, scene, chains, Vec::new());
        let sources = scene.layers.iter().map(|layer| layer.source).collect();
        (sources, scene.background == [1; 3], error.is_some())
    }

    #[test]
    fn a_layer_that_hides_is_left_out_when_its_filters_fail() {
        let once = Failing { always: false };
        assert_eq!(drawn(Some(&once), true), (vec![1], true, true));
        assert_eq!(drawn(Some(&once), false), (vec![0, 1], false, true));
        let always = Failing { always: true };
        assert_eq!(drawn(Some(&always), true), (vec![1], false, true));
        assert_eq!(drawn(None, true), (vec![1], false, false));
        assert_eq!(drawn(None, false), (vec![0, 1], false, false));
    }
}
