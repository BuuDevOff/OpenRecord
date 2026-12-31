//! What the effects of plugins (ADR-0455) have in common on Direct3D 11 and
//! on Vulkan and Metal: which passes run, at what size, with what constants,
//! and the room an effect adds around a source without moving it.

use std::borrow::Cow;

use openrecord_application::ports::compositor::{Crop, EffectRun, Layer, LayerFilter};
#[cfg(windows)]
use openrecord_gpu::d3d11::EffectParams;
#[cfg(not(windows))]
use openrecord_gpu::portable::EffectParams;

use openrecord_domain::plugin::effect::{EffectPass, MAX_GROW};

/// The largest side of a texture.
const MAX_SIDE: u32 = 16_384;

/// The passes of `run` that are drawn, with their places. The last always is.
pub(crate) fn steps(run: &EffectRun) -> impl Iterator<Item = (usize, &EffectPass)> {
    let last = run.program.passes.len().saturating_sub(1);
    let out = move |place: usize| place != last && place < 16 && run.left_out & (1 << place) != 0;
    run.program
        .passes
        .iter()
        .enumerate()
        .filter(move |(place, _)| !out(*place))
}

/// The margin added to a source of `size` for an effect that asks for `grow`:
/// what a texture still holds.
pub(crate) fn margin_of(grow: u32, (width, height): (u32, u32)) -> u32 {
    let room = MAX_SIDE.saturating_sub(width.max(height)) / 2;
    grow.min(MAX_GROW).min(room)
}

/// The size of the picture of a pass `shrink` times smaller than a source of
/// `size` with its `margin`.
pub(crate) fn pass_size((width, height): (u32, u32), margin: u32, shrink: u32) -> (u32, u32) {
    let side = |side: u32| (side + 2 * margin).div_ceil(shrink.max(1));
    (side(width), side(height))
}

/// The constants of pass `index` of `run` into a picture of `size`; the
/// `first` pass drawn reads the source itself.
#[allow(clippy::cast_precision_loss)] // A texture has 16384 pixels a side at most.
pub(crate) fn effect_constants(
    run: &EffectRun,
    index: usize,
    (source, margin): ((u32, u32), u32),
    size: (u32, u32),
    first: bool,
    image: Option<(u32, u32)>,
) -> EffectParams {
    let pair = |(width, height): (u32, u32)| [width as f32, height as f32];
    let whole = pair(pass_size(source, margin, 1));
    let around = i32::try_from(margin).unwrap_or(0);
    EffectParams {
        size: pair(size),
        time: run.time,
        pass_index: u32::try_from(index).unwrap_or(0),
        edge: whole.map(|side| margin as f32 / side),
        image_size: image.map_or([0.0; 2], pair),
        margins: [if first { around } else { 0 }, around],
        unused: [0; 2],
        params: run.params,
        actions: run.actions,
    }
}

/// Pixels a chain added on each side of a source of `source` pixels, across
/// and down, when it gave a picture of `given`.
fn added(source: (u32, u32), given: (u32, u32)) -> (u32, u32) {
    (
        given.0.saturating_sub(source.0) / 2,
        given.1.saturating_sub(source.1) / 2,
    )
}

/// `filter` for a picture of `given` pixels made of a source of `source`: the
/// background of a layer is that of its source, not of the room around it.
pub(crate) fn within(
    filter: &LayerFilter,
    source: (u32, u32),
    given: (u32, u32),
) -> Cow<'_, LayerFilter> {
    match (filter, added(source, given)) {
        (LayerFilter::Backdrop { crop }, (x, y)) if (x, y) != (0, 0) => {
            let crop = crop.unwrap_or(Crop {
                x: 0,
                y: 0,
                width: source.0,
                height: source.1,
            });
            Cow::Owned(LayerFilter::Backdrop {
                crop: Some(Crop {
                    x: crop.x + x,
                    y: crop.y + y,
                    ..crop
                }),
            })
        }
        _ => Cow::Borrowed(filter),
    }
}

/// Give `layer` the picture of `given` pixels a chain made of its source of
/// `source` pixels, so that the source itself stays where it was on the
/// canvas. The room shows on the sides the layer does not crop.
#[allow(clippy::cast_precision_loss)] // A texture has 16384 pixels a side at most.
pub(crate) fn make_room(layer: &mut Layer, source: (u32, u32), given: (u32, u32)) {
    let (across, down) = added(source, given);
    if (across, down) == (0, 0) {
        return;
    }
    let crop = layer.crop.unwrap_or(Crop {
        x: 0,
        y: 0,
        width: source.0,
        height: source.1,
    });
    if crop.width == 0 || crop.height == 0 {
        return;
    }
    let shown = |whole: bool, room: u32| if whole { room } else { 0 };
    let left = shown(crop.x == 0, across);
    let top = shown(crop.y == 0, down);
    let right = shown(crop.x.saturating_add(crop.width) >= source.0, across);
    let bottom = shown(crop.y.saturating_add(crop.height) >= source.1, down);
    if layer.crop.is_some() {
        layer.crop = Some(Crop {
            x: crop.x + across - left,
            y: crop.y + down - top,
            width: crop.width + left + right,
            height: crop.height + top + bottom,
        });
    }
    let rect = &mut layer.rect;
    let scale = [
        rect.width / crop.width as f32,
        rect.height / crop.height as f32,
    ];
    // How far the center moves, before the layer leans and turns.
    let mut x = (right as f32 - left as f32) * scale[0] / 2.0;
    let y = (bottom as f32 - top as f32) * scale[1] / 2.0;
    if layer.mirrored {
        x = -x;
    }
    x += layer.skew * y;
    let (sin, cos) = layer.rotation_degrees.to_radians().sin_cos();
    let center = [
        rect.x + rect.width / 2.0 + x * cos - y * sin,
        rect.y + rect.height / 2.0 + x * sin + y * cos,
    ];
    rect.width += (left + right) as f32 * scale[0];
    rect.height += (top + bottom) as f32 * scale[1];
    rect.x = center[0] - rect.width / 2.0;
    rect.y = center[1] - rect.height / 2.0;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Rect;

    /// Where the source pixel `at` is drawn: what the compositors compute.
    #[allow(clippy::cast_precision_loss)]
    fn on_canvas(layer: &Layer, size: (u32, u32), at: [f32; 2]) -> [f32; 2] {
        let crop = layer.crop.unwrap_or(Crop {
            x: 0,
            y: 0,
            width: size.0,
            height: size.1,
        });
        let rect = layer.rect;
        let mut x = ((at[0] - crop.x as f32) / crop.width as f32 - 0.5) * rect.width;
        let y = ((at[1] - crop.y as f32) / crop.height as f32 - 0.5) * rect.height;
        if layer.mirrored {
            x = -x;
        }
        x += layer.skew * y;
        let (sin, cos) = layer.rotation_degrees.to_radians().sin_cos();
        [
            rect.x + rect.width / 2.0 + x * cos - y * sin,
            rect.y + rect.height / 2.0 + x * sin + y * cos,
        ]
    }

    #[test]
    fn a_source_stays_where_it_is_when_it_is_given_room() {
        let size = (100, 60);
        let crops = [
            None,
            Some((0, 0, 100, 60)),
            Some((10, 0, 90, 60)),
            Some((0, 5, 70, 55)),
            Some((10, 5, 60, 40)),
        ];
        for crop in crops {
            for (turn, mirrored, skew) in [(0.0, false, 0.0), (33.0, true, 0.0), (250.0, true, 0.4)]
            {
                let mut layer = Layer::new(0, Rect::new(20.0, 30.0, 300.0, 90.0));
                layer.crop = crop.map(|(x, y, width, height)| Crop {
                    x,
                    y,
                    width,
                    height,
                });
                layer.rotation_degrees = turn;
                layer.mirrored = mirrored;
                layer.skew = skew;
                let mut grown = layer;
                make_room(&mut grown, size, (100 + 32, 60 + 32));
                for at in [[12.0, 6.0], [40.0, 30.0], [69.0, 44.0]] {
                    let was = on_canvas(&layer, size, at);
                    let is = on_canvas(&grown, (132, 92), [at[0] + 16.0, at[1] + 16.0]);
                    for (was, is) in was.iter().zip(&is) {
                        assert!((was - is).abs() < 0.01, "{was} {is} {crop:?} {turn}");
                    }
                }
                if let (Some(crop), Some(shown)) = (layer.crop, grown.crop) {
                    assert_eq!(shown.x == 0, crop.x == 0, "room on a side not cropped");
                    assert!(shown.x + shown.width <= 132 && shown.y + shown.height <= 92);
                }
            }
        }
        let mut same = Layer::new(0, Rect::new(1.0, 2.0, 3.0, 4.0));
        make_room(&mut same, size, size);
        assert_eq!(same, Layer::new(0, Rect::new(1.0, 2.0, 3.0, 4.0)));
    }

    #[test]
    fn a_background_is_that_of_the_source_alone() {
        let whole = LayerFilter::Backdrop { crop: None };
        let LayerFilter::Backdrop { crop: Some(crop) } = *within(&whole, (100, 60), (120, 80))
        else {
            panic!("a part of the picture");
        };
        assert_eq!((crop.x, crop.y, crop.width, crop.height), (10, 10, 100, 60));
        assert_eq!(*within(&whole, (100, 60), (100, 60)), whole);
    }

    #[test]
    fn a_texture_has_an_end() {
        assert_eq!(margin_of(64, (1920, 1080)), 64);
        assert_eq!(margin_of(9000, (1920, 1080)), MAX_GROW);
        assert_eq!(margin_of(64, (16_384, 9)), 0);
        assert_eq!(pass_size((100, 60), 10, 32), (4, 3));
    }
}
