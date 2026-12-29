//! Blend modes and filter chains reach the preview renderer (ADR-0127).

use openrecord_domain::scene::{
    BlendMode as SceneBlend, ColorCorrection, ImageMask, MaskChannel, ScaleFilter, SourceFilter,
};

use super::*;
use crate::ports::compositor::{BlendMode, LayerFilter, SceneFilterer};

/// Records the chains it was given and points every filtered layer at a
/// copy appended to the sources; fails when told to.
#[derive(Default)]
struct Filterer {
    chains: Mutex<Vec<Vec<Vec<LayerFilter>>>>,
    fail: AtomicBool,
    rests: AtomicUsize,
}

impl SceneFilterer for Filterer {
    fn filter_scene(
        &self,
        scene: &Scene,
        filters: &[Vec<LayerFilter>],
        sources: &[VideoFrame],
    ) -> Result<(Scene, Vec<VideoFrame>), CompositorError> {
        self.chains.lock().unwrap().push(filters.to_vec());
        if self.fail.load(Ordering::SeqCst) {
            return Err(CompositorError::Unsupported("no filters here".into()));
        }
        let mut scene = scene.clone();
        let mut sources = sources.to_vec();
        for (layer, chain) in scene.layers.iter_mut().zip(filters) {
            if !chain.is_empty() {
                sources.push(sources[layer.source].clone());
                layer.source = sources.len() - 1;
            }
        }
        Ok((scene, sources))
    }

    fn rest(&self) {
        self.rests.fetch_add(1, Ordering::SeqCst);
    }
}

fn warm() -> ColorCorrection {
    ColorCorrection {
        brightness: 0.2,
        ..ColorCorrection::default()
    }
}

#[test]
fn each_layer_is_drawn_in_its_mode_with_its_filters() {
    let f = fixture();
    let filterer = Arc::new(Filterer::default());
    let preview = f
        .preview
        .with_filters(Arc::clone(&filterer) as Arc<dyn SceneFilterer>);
    let color = SourceKindTag::Color.default_kind();
    let (_, under) = f.scenes.add_source(f.scene, color.clone(), None).unwrap();
    let (_, over) = f.scenes.add_source(f.scene, color, None).unwrap();
    f.scenes
        .set_item_blend(f.scene, under, SceneBlend::Screen)
        .unwrap();
    f.scenes
        .add_item_filter(f.scene, over, SourceFilter::ColorCorrection(warm()))
        .unwrap();
    preview.start(192, 108);
    wait_for("two layers", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 2)
    });
    let (scene, sources, ..) = f.renderer.last().unwrap();
    // Two color frames, then the filtered copy of the top one.
    assert_eq!(sources, 3);
    let modes: Vec<BlendMode> = scene.layers.iter().map(|layer| layer.blend).collect();
    // The first item added is drawn first, in Screen.
    assert_eq!(modes, [BlendMode::Screen, BlendMode::Normal]);
    assert_eq!(scene.layers[1].source, 2);
    let chains = filterer.chains.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        chains,
        [Vec::new(), vec![LayerFilter::ColorCorrection(warm())]]
    );
    preview.stop();
}

#[test]
fn the_filterer_rests_once_no_layer_has_a_filter() {
    let f = fixture();
    let filterer = Arc::new(Filterer::default());
    let preview = f
        .preview
        .with_filters(Arc::clone(&filterer) as Arc<dyn SceneFilterer>);
    let color = SourceKindTag::Color.default_kind();
    let (_, item) = f.scenes.add_source(f.scene, color, None).unwrap();
    let filter = f
        .scenes
        .add_item_filter(f.scene, item, SourceFilter::ColorCorrection(warm()))
        .unwrap();
    preview.start(192, 108);
    wait_for("the filter", || !filterer.chains.lock().unwrap().is_empty());
    assert_eq!(filterer.rests.load(Ordering::SeqCst), 0);
    f.scenes.remove_item_filter(f.scene, item, filter).unwrap();
    wait_for("the rest", || filterer.rests.load(Ordering::SeqCst) == 1);
    preview.stop();
}

#[test]
fn a_scene_without_filters_is_never_filtered() {
    let f = fixture();
    let filterer = Arc::new(Filterer::default());
    let preview = f
        .preview
        .with_filters(Arc::clone(&filterer) as Arc<dyn SceneFilterer>);
    let (_, item) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    f.scenes
        .set_item_blend(f.scene, item, SceneBlend::Multiply)
        .unwrap();
    preview.start(192, 108);
    wait_for("the layer", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    let (scene, sources, ..) = f.renderer.last().unwrap();
    assert_eq!(scene.layers[0].blend, BlendMode::Multiply);
    assert_eq!(sources, 1);
    assert_eq!(
        *filterer.chains.lock().unwrap(),
        Vec::<Vec<Vec<LayerFilter>>>::new()
    );
    preview.stop();
}

#[test]
fn filters_that_fail_draw_the_scene_unfiltered_and_say_so() {
    let f = fixture();
    let filterer = Arc::new(Filterer::default());
    filterer.fail.store(true, Ordering::SeqCst);
    let preview = f
        .preview
        .with_filters(Arc::clone(&filterer) as Arc<dyn SceneFilterer>);
    let (_, item) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    f.scenes
        .add_item_filter(f.scene, item, SourceFilter::ColorCorrection(warm()))
        .unwrap();
    preview.start(192, 108);
    wait_for("the problem", || {
        matches!(
            preview.status(),
            PreviewStatus::Running {
                problem: Some(_),
                ..
            }
        )
    });
    let PreviewStatus::Running { problem, .. } = preview.status() else {
        unreachable!()
    };
    assert_eq!(problem.as_deref(), Some("The filters could not be drawn."));
    let (scene, sources, ..) = f.renderer.last().unwrap();
    assert_eq!((scene.layers.len(), sources), (1, 1));
    assert!(preview.latest().is_some());
    preview.stop();
}

#[test]
fn without_a_filterer_the_filters_are_left_out() {
    let f = fixture();
    let (_, item) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    f.scenes
        .add_item_filter(f.scene, item, SourceFilter::ColorCorrection(warm()))
        .unwrap();
    f.scenes
        .add_item_filter(f.scene, item, mask("ok.png"))
        .unwrap();
    f.preview.start(192, 108);
    wait_for("the layer", || {
        f.renderer
            .last()
            .is_some_and(|(scene, ..)| scene.layers.len() == 1)
    });
    let (_, sources, ..) = f.renderer.last().unwrap();
    assert_eq!(sources, 1);
    // Nor is a mask image loaded for nothing.
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(f.images.loads.load(Ordering::SeqCst), 0);
    f.preview.stop();
}

fn mask(file: &str) -> SourceFilter {
    SourceFilter::ImageMask(ImageMask {
        file: Some(file.to_owned()),
        channel: MaskChannel::Alpha,
        invert: false,
    })
}

#[test]
fn a_mask_image_is_loaded_once_and_given_to_the_filters() {
    let f = fixture();
    let filterer = Arc::new(Filterer::default());
    let preview = f
        .preview
        .with_filters(Arc::clone(&filterer) as Arc<dyn SceneFilterer>);
    let (_, item) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    f.scenes
        .add_item_filter(f.scene, item, mask("ok.png"))
        .unwrap();
    preview.start(192, 108);
    // The layer is drawn unmasked until the image is decoded, then with
    // it: the colour frame, the mask image, the filtered copy.
    wait_for("the masked layer", || {
        f.renderer
            .last()
            .is_some_and(|(scene, sources, ..)| scene.layers.len() == 1 && sources == 3)
    });
    let chains = filterer.chains.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        chains,
        [vec![LayerFilter::ImageMask {
            mask: 1,
            channel: MaskChannel::Alpha,
            invert: false,
        }]]
    );
    // A still scene does not load it again.
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(f.images.loads.load(Ordering::SeqCst), 1);
    preview.stop();
}

#[test]
fn a_mask_image_that_cannot_be_read_leaves_the_layer_unmasked() {
    let f = fixture();
    let filterer = Arc::new(Filterer::default());
    let preview = f
        .preview
        .with_filters(Arc::clone(&filterer) as Arc<dyn SceneFilterer>);
    let (_, item) = f
        .scenes
        .add_source(f.scene, SourceKindTag::Color.default_kind(), None)
        .unwrap();
    f.scenes
        .add_item_filter(f.scene, item, mask("broken.png"))
        .unwrap();
    preview.start(192, 108);
    wait_for("the refusal", || f.images.loads.load(Ordering::SeqCst) == 1);
    std::thread::sleep(Duration::from_millis(30));
    let (scene, sources, ..) = f.renderer.last().unwrap();
    assert_eq!((scene.layers.len(), sources), (1, 1));
    assert_eq!(
        *filterer.chains.lock().unwrap(),
        Vec::<Vec<Vec<LayerFilter>>>::new()
    );
    assert_eq!(f.images.loads.load(Ordering::SeqCst), 1);
    preview.stop();
}

/// A choice made while the preview runs is drawn, each layer by its own
/// filter (ADR-0293).
#[test]
fn each_layer_is_sampled_by_the_filter_of_its_item() {
    let f = fixture();
    let color = SourceKindTag::Color.default_kind();
    let (_, under) = f.scenes.add_source(f.scene, color.clone(), None).unwrap();
    f.scenes.add_source(f.scene, color, None).unwrap();
    f.preview.start(192, 108);
    let filters = || {
        f.renderer.last().map(|(scene, ..)| {
            let filters = scene.layers.iter().map(|layer| layer.scale_filter);
            filters.collect::<Vec<_>>()
        })
    };
    wait_for("two automatic layers", || {
        filters() == Some(vec![ScaleFilter::Automatic; 2])
    });
    f.scenes
        .set_item_scale_filter(f.scene, &[under], ScaleFilter::Nearest)
        .unwrap();
    wait_for("the choice", || {
        filters() == Some(vec![ScaleFilter::Nearest, ScaleFilter::Automatic])
    });
    f.preview.stop();
}
