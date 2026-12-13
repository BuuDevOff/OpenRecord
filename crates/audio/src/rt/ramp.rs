//! Linear gain ramps over one block (ADR-0021).
//!
//! A gain moving from `g0` to `g1` during a block is applied as
//! `g(n) = g0 + (g1 - g0) · (n + 1) / N` for sample `n` of `N`, so the
//! last sample of the block is at `g1` and the first sample of the next
//! block continues from there: the same rule the source trim uses
//! (ADR-0019). A constant gain multiplies every sample by the same value,
//! and unity copies, so an unchanged graph is bit-exact.

/// Add `source · g(n)` to `out`, with `g` ramping from `g0` to `g1`.
#[inline]
pub fn mix_ramp(out: &mut [f32], source: &[f32], g0: f32, g1: f32) {
    #[allow(clippy::float_cmp)]
    if g0 == g1 {
        #[allow(clippy::float_cmp)]
        if g0 == 1.0 {
            for (o, s) in out.iter_mut().zip(source) {
                *o += *s;
            }
        } else {
            for (o, s) in out.iter_mut().zip(source) {
                *o += *s * g0;
            }
        }
    } else {
        #[allow(clippy::cast_precision_loss)]
        let step = (g1 - g0) / out.len() as f32;
        for (n, (o, s)) in out.iter_mut().zip(source).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let gain = g0 + step * (n + 1) as f32;
            *o += *s * gain;
        }
    }
}

/// Write `source · g(n)` to `out`, with `g` ramping from `g0` to `g1`.
#[inline]
pub fn scale_ramp(out: &mut [f32], source: &[f32], g0: f32, g1: f32) {
    #[allow(clippy::float_cmp)]
    if g0 == g1 {
        #[allow(clippy::float_cmp)]
        if g0 == 1.0 {
            out.copy_from_slice(source);
        } else if g0 == 0.0 {
            out.fill(0.0);
        } else {
            for (o, s) in out.iter_mut().zip(source) {
                *o = *s * g0;
            }
        }
    } else {
        #[allow(clippy::cast_precision_loss)]
        let step = (g1 - g0) / out.len() as f32;
        for (n, (o, s)) in out.iter_mut().zip(source).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let gain = g0 + step * (n + 1) as f32;
            *o = *s * gain;
        }
    }
}

/// The value of a ramp from `g0` to `g1` over `len` samples at sample
/// `n`.
#[inline]
#[must_use]
pub fn ramp_at(g0: f32, g1: f32, n: usize, len: usize) -> f32 {
    #[allow(clippy::float_cmp)]
    if g0 == g1 {
        g0
    } else {
        #[allow(clippy::cast_precision_loss)]
        let step = (g1 - g0) / len as f32;
        #[allow(clippy::cast_precision_loss)]
        let gain = g0 + step * (n + 1) as f32;
        gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ramp_ends_on_its_target_and_constants_are_exact() {
        let source = [1.0_f32; 4];
        let mut out = [0.0_f32; 4];
        scale_ramp(&mut out, &source, 0.0, 1.0);
        assert_eq!(out, [0.25, 0.5, 0.75, 1.0]);
        mix_ramp(&mut out, &source, 1.0, 1.0);
        assert_eq!(out, [1.25, 1.5, 1.75, 2.0]);
        scale_ramp(&mut out, &source, 0.0, 0.0);
        assert_eq!(out, [0.0; 4]);
        assert!((ramp_at(1.0, 0.0, 3, 4)).abs() < f32::EPSILON);
        assert!((ramp_at(0.5, 0.5, 0, 4) - 0.5).abs() < f32::EPSILON);
    }
}
