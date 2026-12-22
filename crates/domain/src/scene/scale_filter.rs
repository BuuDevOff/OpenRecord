//! How an item samples its source when it is drawn at another size
//! (ADR-0293).
//!
//! Only an item showing a source carries a choice: a group and a nested
//! scene are drawn layer by layer, with no picture of their own to
//! sample, so they keep [`ScaleFilter::Automatic`].

/// The filter an item's source is scaled with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ScaleFilter {
    /// The compositor chooses: the area average for an unturned item drawn
    /// at its source's size or smaller, bilinear otherwise.
    #[default]
    Automatic,
    /// The source pixel under the centre of each canvas pixel: hard-edged
    /// enlargements, for pixel art.
    Nearest,
    /// A blend of the four nearest source pixels.
    Bilinear,
    /// A Catmull-Rom curve through the sixteen nearest source pixels:
    /// sharper enlargements than bilinear.
    Bicubic,
    /// The average of what each canvas pixel covers in the source: the
    /// fewest artifacts in a strong reduction.
    Area,
}

impl ScaleFilter {
    /// Every filter, in the order they are offered.
    pub const ALL: [Self; 5] = [
        Self::Automatic,
        Self::Nearest,
        Self::Bilinear,
        Self::Bicubic,
        Self::Area,
    ];
}

#[cfg(test)]
mod tests {
    use super::super::check::SceneError;
    use super::super::effects::EffectProblem;
    use super::super::item::{ItemContent, Scene, SceneItem};
    use super::super::render::render_list;
    use super::super::SceneCollection;
    use super::*;
    use crate::canvas::Size;
    use crate::ids::{SceneId, SceneItemId, SourceId};
    use crate::source::{Source, SourceKind};

    const MAIN: SceneId = SceneId::from_raw(10);
    const OTHER: SceneId = SceneId::from_raw(20);

    fn color(id: u64) -> Source {
        Source::new(
            SourceId::from_raw(id),
            "Color",
            SourceKind::Color {
                rgba: 0xFFFF_FFFF,
                size: Size::new(8, 8),
            },
        )
    }

    fn placed(id: u64, scale_filter: ScaleFilter) -> SceneItem {
        SceneItem {
            scale_filter,
            ..SceneItem::new(
                SceneItemId::from_raw(id),
                ItemContent::Source(SourceId::from_raw(1)),
            )
        }
    }

    /// Item 11 shows the source, 12 is a group holding 13, 14 nests the
    /// other scene, which holds 21.
    fn show() -> SceneCollection {
        let group = SceneItem::new(
            SceneItemId::from_raw(12),
            ItemContent::Group(vec![placed(13, ScaleFilter::Nearest)]),
        );
        let nested = SceneItem::new(SceneItemId::from_raw(14), ItemContent::Scene(OTHER));
        let main = Scene {
            items: vec![placed(11, ScaleFilter::Automatic), group, nested],
            ..Scene::new(MAIN, "Main")
        };
        let other = Scene {
            items: vec![placed(21, ScaleFilter::Area)],
            ..Scene::new(OTHER, "Other")
        };
        SceneCollection::from_parts("Show".into(), vec![color(1)], vec![main, other]).unwrap()
    }

    #[test]
    fn each_layer_is_sampled_as_its_own_item_asks() {
        let mut collection = show();
        let filters = |collection: &SceneCollection| -> Vec<ScaleFilter> {
            render_list(collection, MAIN, Size::new(1920, 1080), &|_| None)
                .unwrap()
                .layers
                .iter()
                .map(|layer| layer.scale_filter)
                .collect()
        };
        assert_eq!(
            filters(&collection),
            [
                ScaleFilter::Automatic,
                ScaleFilter::Nearest,
                ScaleFilter::Area
            ]
        );
        for filter in ScaleFilter::ALL {
            collection
                .set_item_scale_filter(MAIN, SceneItemId::from_raw(11), filter)
                .unwrap();
            assert_eq!(filters(&collection)[0], filter);
        }
    }

    #[test]
    fn a_change_gives_back_the_filter_it_replaced() {
        let mut collection = show();
        let member = SceneItemId::from_raw(13);
        assert_eq!(
            collection.set_item_scale_filter(MAIN, member, ScaleFilter::Bicubic),
            Ok(ScaleFilter::Nearest)
        );
        assert_eq!(
            collection.item(MAIN, member).unwrap().scale_filter,
            ScaleFilter::Bicubic
        );
    }

    #[test]
    fn a_group_and_a_nested_scene_keep_automatic() {
        let mut collection = show();
        let before = collection.clone();
        let refused = Err(SceneError::InvalidEffect(EffectProblem::NotASource));
        for item in [12, 14].map(SceneItemId::from_raw) {
            assert_eq!(
                collection.set_item_scale_filter(MAIN, item, ScaleFilter::Bilinear),
                refused
            );
            assert_eq!(
                collection.set_item_scale_filter(MAIN, item, ScaleFilter::Automatic),
                Ok(ScaleFilter::Automatic)
            );
        }
        assert_eq!(collection, before);
        // Nor does a collection holding one load.
        let group = SceneItem {
            scale_filter: ScaleFilter::Area,
            ..SceneItem::new(SceneItemId::from_raw(12), ItemContent::Group(Vec::new()))
        };
        let scene = Scene {
            items: vec![group],
            ..Scene::new(MAIN, "Main")
        };
        assert_eq!(
            SceneCollection::from_parts("Show".into(), Vec::new(), vec![scene]).unwrap_err(),
            SceneError::InvalidEffect(EffectProblem::NotASource)
        );
    }
}
