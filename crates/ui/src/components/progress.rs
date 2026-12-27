//! How far something is: a bar that fills up, or a light that goes back and
//! forth where how much is left is not known.

use std::time::Duration;

use gpui::{
    div, linear_color_stop, linear_gradient, prelude::*, relative, Animation, AnimationExt,
    Background, Div, Role, Stateful,
};

use crate::theme::Palette;
use crate::tokens::px;

/// Height of the bar.
const BAR: f32 = 6.0;
/// The share of the bar that is lit while how much is left is not known.
const LIT: f32 = 0.3;
/// How long the light takes to go across the bar and back.
const SWEEP: Duration = Duration::from_millis(2_400);

/// Where the light of the bar starts, `at` of the way through its sweep.
/// It is back at the left at the end, where reduced motion leaves it.
fn sweep(at: f32) -> f32 {
    (1.0 - LIT) * (1.0 - (at * std::f32::consts::TAU).cos()) / 2.0
}

fn lit(palette: &Palette) -> Background {
    linear_gradient(
        90.0,
        linear_color_stop(palette.shared.accent_bottom, 0.0),
        linear_color_stop(palette.shared.accent_top, 1.0),
    )
}

fn well(name: &'static str, palette: &Palette) -> Stateful<Div> {
    div()
        .id(name)
        .debug_selector(move || name.to_owned())
        .role(Role::ProgressIndicator)
        .relative()
        .w_full()
        .h(px(BAR))
        .rounded_full()
        .overflow_hidden()
        .bg(palette.well)
}

/// The bar called `name`, filled up to `share` of it, or swept by a light
/// when that is not known.
pub fn progress(name: &'static str, share: Option<f32>, palette: &Palette) -> Stateful<Div> {
    let light = div().absolute().top_0().h_full().rounded_full();
    let light = light.bg(lit(palette));
    let bar = well(name, palette);
    match share {
        Some(share) => bar.child(light.left_0().w(relative(share.clamp(0.0, 1.0)))),
        None => bar.child(light.w(relative(LIT)).with_animation(
            "sweep",
            Animation::new(SWEEP).repeat(),
            |lit, at| lit.left(relative(sweep(at))),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_stays_on_the_bar_and_comes_back() {
        for step in 0_u8..=20 {
            let at = sweep(f32::from(step) / 20.0);
            assert!((0.0..=1.0 - LIT + 1e-6).contains(&at));
        }
        // What reduced motion shows is not an empty bar.
        assert!(sweep(1.0).abs() < 1e-6);
    }
}
