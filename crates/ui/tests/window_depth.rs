//! The window's depth buffer holds 16 bits while a frame has at most 16 383
//! quads (ADR-0475, `MOST_QUADS_IN_16_BITS` in
//! `vendor/gpui_renderer_d3d11/src/directx_renderer.rs`). GPUI gives each
//! opaque quad a depth of its own and draws them front to back; the picture
//! is the same in 16 bits as in 32 if every quad still has a value of its
//! own, in the same order.

use gpui::{quad_depth, quad_depth_scale};

/// The value Direct3D stores in a `D16_UNORM` buffer for `depth`.
fn in_16_bits(depth: f32) -> u32 {
    // 0..=1 times 65 535, rounded to the nearest: never negative, never
    // above 65 535.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let stored = (f64::from(depth) * 65_535.0).round() as u32;
    stored
}

#[test]
fn every_quad_of_a_frame_keeps_a_depth_of_its_own_in_16_bits() {
    for quads in [
        1_usize, 2, 3, 100, 1_000, 4_095, 4_096, 8_191, 16_382, 16_383,
    ] {
        let scale = quad_depth_scale(quads);
        let mut before = 0;
        for quad in 0..u32::try_from(quads).unwrap() {
            let stored = in_16_bits(quad_depth(quad, scale));
            assert!(
                stored >= before + 3,
                "quad {quad} of {quads}: {stored} after {before}"
            );
            assert!(stored <= 65_535);
            before = stored;
        }
    }
}

#[test]
fn one_quad_more_would_share_depths_were_the_step_halved_twice_more() {
    // The limit is not arbitrary: at 65 536 steps two quads share a value.
    let scale = quad_depth_scale(65_535);
    let shared = (0..65_535_u32)
        .map(|quad| in_16_bits(quad_depth(quad, scale)))
        .collect::<std::collections::BTreeSet<_>>();
    assert!(shared.len() < 65_535);
}
