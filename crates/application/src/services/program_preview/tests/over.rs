//! The layers over all scenes in the previews (ADR-0464): drawn as they
//! come, then still, and left out of the preview of one scene.

use openrecord_domain::ids::SceneId;
use openrecord_domain::scene::SceneLayer;

use super::*;

/// The fixture's scene with one colour, and a layer of one colour that is
/// off and fades in 100 ms.
fn layered() -> (Fixture, SceneId) {
    let f = fixture();
    let color = SourceKindTag::Color.default_kind();
    f.scenes.add_source(f.scene, color.clone(), None).unwrap();
    let logo = f.scenes.add_layer_scene("Logo").unwrap();
    f.scenes.add_source(logo, color, None).unwrap();
    let layer = SceneLayer {
        duration_ms: 100,
        ..SceneLayer::new(logo)
    };
    f.scenes.edit_layer(layer, None).unwrap();
    f.scenes.set_layer_visible(logo, false).unwrap();
    (f, logo)
}

fn preview(f: &Fixture) -> ProgramPreviewService {
    ProgramPreviewService::new(
        Arc::clone(&f.scenes),
        PreviewPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::clone(&f.images) as Arc<dyn StillImageLoader>,
            renderer: Arc::clone(&f.renderer) as Arc<dyn PreviewRenderer>,
        },
        PreviewConfig {
            frame_rate: FrameRate { num: 200, den: 1 },
            ..PreviewConfig::DEFAULT
        },
    )
}

/// The opacities of the layers drawn last.
fn opacities(f: &Fixture) -> Vec<f32> {
    let drawn = f.renderer.last();
    drawn.map_or_else(Vec::new, |(scene, ..)| {
        scene.layers.iter().map(|layer| layer.opacity).collect()
    })
}

#[test]
fn a_layer_fades_in_on_every_tick_then_costs_nothing() {
    let (f, logo) = layered();
    let preview = preview(&f);
    preview.start(192, 108);
    wait_for("the scene alone", || opacities(&f) == [1.0]);
    f.scenes.set_layer_visible(logo, true).unwrap();
    wait_for("the layer", || opacities(&f) == [1.0, 1.0]);
    let on_the_way = {
        let drawn = f.renderer.scenes.lock().unwrap();
        let levels = drawn.iter().filter_map(|(scene, ..)| scene.layers.get(1));
        levels.filter(|layer| layer.opacity < 1.0).count()
    };
    assert!(on_the_way > 0, "it came at once");
    // The frame that ends the move may still be on its way.
    std::thread::sleep(Duration::from_millis(50));
    let count = f.renderer.count();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(f.renderer.count(), count, "a still layer is drawn again");
    preview.stop();
}

#[test]
fn the_preview_of_one_scene_shows_it_alone() {
    let (f, logo) = layered();
    f.scenes.set_layer_visible(logo, true).unwrap();
    let preview = preview(&f).with_scene(f.scene);
    preview.start(192, 108);
    wait_for("the scene", || !opacities(&f).is_empty());
    assert_eq!(opacities(&f), [1.0]);
    preview.stop();
}
