//! The pointer sheen: light on a glass panel from where the pointer is.
//! Off by default (Settings > Appearance); the fixed sheen of every panel
//! stays either way.
//!
//! A panel's pointer sheen is a linear gradient over its rounded
//! rectangle, brightest on the side that faces the pointer and gone by
//! the middle of the panel. It is strongest with the pointer on the
//! panel's edge, fades out as the pointer moves away, up to [`REACH`],
//! and towards the panel's centre, so the side it comes from never jumps
//! as the pointer crosses the middle. GPUI has no radial gradient, and a
//! spot drawn as a blurred shadow is clipped to a rectangle, which would
//! light the window outside the panel's rounded corners; a gradient on
//! the rounded rectangle itself stays inside them.
//!
//! The light is painted under the panel's content, like the fixed sheen,
//! so text keeps its contrast; at its strongest it matches the fixed
//! sheen, in the same colour, so the setting for the lights behind the
//! glass sets both.

use gpui::{fill, linear_color_stop, linear_gradient, Bounds, Hsla, Pixels, Point, Window};

use crate::tokens::px;

/// How far from a panel the pointer still lights it, in logical pixels.
pub const REACH: f32 = 160.0;
/// Where the light has faded out, as a fraction of the gradient line.
const FADE: f32 = 0.5;
/// The pointer sheen's strongest opacity, as a fraction of the fixed
/// sheen's.
const STRENGTH: f32 = 1.0;

/// How strongly a panel at `bounds` catches the light of a pointer at
/// `pointer`: 1 with the pointer on its edge, falling to 0 at its centre
/// and at [`REACH`] outside it.
fn strength(bounds: Bounds<Pixels>, pointer: Point<Pixels>) -> f32 {
    let half_w = f32::from(bounds.size.width) / 2.0;
    let half_h = f32::from(bounds.size.height) / 2.0;
    if half_w <= 0.0 || half_h <= 0.0 {
        return 0.0;
    }
    let centre = bounds.center();
    let dx = f32::from(pointer.x - centre.x);
    let dy = f32::from(pointer.y - centre.y);
    // Outside: the distance to the rectangle.
    let out_x = (dx.abs() - half_w).max(0.0);
    let out_y = (dy.abs() - half_h).max(0.0);
    if out_x > 0.0 || out_y > 0.0 {
        let distance = out_x.hypot(out_y);
        return (1.0 - distance / REACH).clamp(0.0, 1.0);
    }
    // Inside: how far towards the nearest edge, 0 at the centre.
    (dx.abs() / half_w).max(dy.abs() / half_h).clamp(0.0, 1.0)
}

/// The angle of the gradient line, in GPUI's (CSS) degrees: from the
/// pointer's side of a panel centred at `centre` towards the far side.
fn angle(centre: Point<Pixels>, pointer: Point<Pixels>) -> f32 {
    let dx = f32::from(centre.x - pointer.x);
    let dy = f32::from(centre.y - pointer.y);
    // 0 points up and the angle grows clockwise; y grows downwards.
    dx.atan2(-dy).to_degrees().rem_euclid(360.0)
}

/// Paint the light of a pointer at `pointer`, in window coordinates, on
/// a surface at `bounds` with corners of `corner` px, in `color` (the
/// fixed sheen's colour). Call it from the paint of a canvas laid
/// absolutely over the whole surface, under its content.
pub fn paint_pointer_sheen(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    pointer: Point<Pixels>,
    corner: f32,
    color: Hsla,
) {
    let strength = strength(bounds, pointer);
    if strength <= 0.0 || color.a <= 0.0 {
        return;
    }
    let lit = Hsla {
        a: color.a * STRENGTH * strength,
        ..color
    };
    let faded = Hsla { a: 0.0, ..color };
    window.paint_quad(
        fill(
            bounds,
            linear_gradient(
                angle(bounds.center(), pointer),
                linear_color_stop(lit, 0.0),
                linear_color_stop(faded, FADE),
            ),
        )
        .corner_radii(px(corner)),
    );
}

#[cfg(test)]
mod tests {
    use gpui::{point, size};

    use super::*;

    fn panel() -> Bounds<Pixels> {
        Bounds::new(point(px(100.0), px(100.0)), size(px(200.0), px(400.0)))
    }

    #[test]
    fn the_light_is_strongest_on_the_edge_and_gone_far_away_or_at_the_centre() {
        let panel = panel();
        assert!((strength(panel, point(px(300.0), px(300.0))) - 1.0).abs() < 1e-6);
        assert!(strength(panel, panel.center()).abs() < 1e-6);
        let halfway = strength(panel, point(px(300.0 + REACH / 2.0), px(300.0)));
        assert!((halfway - 0.5).abs() < 1e-3, "{halfway}");
        assert!(strength(panel, point(px(300.0 + REACH), px(300.0))).abs() < 1e-6);
        assert!(strength(panel, point(px(2_000.0), px(-900.0))).abs() < 1e-6);
        let empty = Bounds::new(point(px(0.0), px(0.0)), size(px(0.0), px(10.0)));
        assert!(strength(empty, point(px(0.0), px(0.0))).abs() < 1e-6);
    }

    #[test]
    fn the_gradient_runs_from_the_pointer_side_to_the_far_side() {
        let centre = point(px(100.0), px(100.0));
        // The pointer to the right: the line runs leftwards, 270 degrees.
        let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(close(angle(centre, point(px(300.0), px(100.0))), 270.0));
        // Below: upwards, 0 degrees.
        assert!(close(angle(centre, point(px(100.0), px(300.0))), 0.0));
        // Left: rightwards, 90; above: downwards, 180.
        assert!(close(angle(centre, point(px(-50.0), px(100.0))), 90.0));
        assert!(close(angle(centre, point(px(100.0), px(-50.0))), 180.0));
    }
}
