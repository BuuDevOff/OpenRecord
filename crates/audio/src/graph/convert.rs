//! Default channel conversions between node layouts (ADR-0021).
//!
//! Channel order follows the Windows speaker masks the capture side uses
//! (ADR-0019): 5.1 is FL FR FC LFE BL BR, 7.1 adds SL SR.
//!
//! | From → to | Rule |
//! |---|---|
//! | same layout | identity |
//! | mono → stereo | the channel on both sides, at unity |
//! | stereo → mono | 0.5 of each side |
//! | mono → 5.1, 7.1 | the channel on the centre |
//! | stereo → 5.1, 7.1 | left and right on front left and right |
//! | 5.1, 7.1 → stereo | fronts at unity; centre, backs and sides at −3 dB on their side (centre on both); LFE dropped |
//! | 5.1, 7.1 → mono | through stereo |
//! | 5.1 → 7.1 | the six channels as they are; sides silent |
//! | 7.1 → 5.1 | fronts, centre and LFE as they are; each back is back and side at −3 dB |
//!
//! The engine never clips: a fold-down can exceed full scale, and the
//! meters report it.

/// −3 dB.
const MINUS_3DB: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// A non-zero coefficient: `(output channel, input channel, gain)`.
pub type Route = (u8, u8, f32);

fn to_stereo(from: usize) -> Vec<Route> {
    match from {
        1 => vec![(0, 0, 1.0), (1, 0, 1.0)],
        6 | 8 => {
            let mut routes = vec![
                (0, 0, 1.0),
                (1, 1, 1.0),
                (0, 2, MINUS_3DB),
                (1, 2, MINUS_3DB),
                (0, 4, MINUS_3DB),
                (1, 5, MINUS_3DB),
            ];
            if from == 8 {
                routes.extend([(0, 6, MINUS_3DB), (1, 7, MINUS_3DB)]);
            }
            routes
        }
        _ => identity(2),
    }
}

fn identity(channels: usize) -> Vec<Route> {
    (0..channels)
        .map(|c| {
            let c = u8::try_from(c).unwrap_or(u8::MAX);
            (c, c, 1.0)
        })
        .collect()
}

/// Compose `second · first`: route through an intermediate layout.
fn compose(first: &[Route], second: &[Route]) -> Vec<Route> {
    let mut out: Vec<Route> = Vec::new();
    for &(mid, input, a) in first {
        for &(output, mid2, b) in second {
            if mid == mid2 {
                match out.iter_mut().find(|r| r.0 == output && r.1 == input) {
                    Some(route) => route.2 += a * b,
                    None => out.push((output, input, a * b)),
                }
            }
        }
    }
    out
}

/// The default conversion from `from` to `to` channels (1, 2, 6 or 8).
#[must_use]
pub fn default_routes(from: usize, to: usize) -> Vec<Route> {
    if from == to {
        return identity(from);
    }
    match (from, to) {
        (_, 2) => to_stereo(from),
        (2, 1) => vec![(0, 0, 0.5), (0, 1, 0.5)],
        (1, 6 | 8) => vec![(2, 0, 1.0)],
        (2, 6 | 8) => vec![(0, 0, 1.0), (1, 1, 1.0)],
        (6, 8) => identity(6),
        (8, 6) => vec![
            (0, 0, 1.0),
            (1, 1, 1.0),
            (2, 2, 1.0),
            (3, 3, 1.0),
            (4, 4, MINUS_3DB),
            (5, 5, MINUS_3DB),
            (4, 6, MINUS_3DB),
            (5, 7, MINUS_3DB),
        ],
        (6 | 8, 1) => compose(&to_stereo(from), &default_routes(2, 1)),
        // Layouts outside 1, 2, 6, 8 do not occur; keep what fits.
        _ => identity(from.min(to)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(routes: &[Route], input: &[f32], outputs: usize) -> Vec<f32> {
        let mut out = vec![0.0; outputs];
        for &(o, i, g) in routes {
            out[usize::from(o)] += input[usize::from(i)] * g;
        }
        out
    }

    #[test]
    fn conversions_follow_the_documented_rules() {
        assert_eq!(apply(&default_routes(1, 2), &[0.5], 2), [0.5, 0.5]);
        assert_eq!(apply(&default_routes(2, 1), &[1.0, 0.0], 1), [0.5]);
        assert_eq!(
            apply(&default_routes(1, 6), &[1.0], 6),
            [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]
        );
        let surround = [1.0, 0.0, 1.0, 1.0, 1.0, 0.0];
        let stereo = apply(&default_routes(6, 2), &surround, 2);
        assert!((stereo[0] - (1.0 + 2.0 * MINUS_3DB)).abs() < 1e-6);
        assert!((stereo[1] - MINUS_3DB).abs() < 1e-6, "LFE is dropped");
        let mono = apply(&default_routes(6, 1), &surround, 1);
        assert!((mono[0] - f32::midpoint(stereo[0], stereo[1])).abs() < 1e-6);
        let seven = apply(
            &default_routes(8, 6),
            &[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0],
            6,
        );
        assert!((seven[4] - 2.0 * MINUS_3DB).abs() < 1e-6);
        assert_eq!(default_routes(6, 8), identity(6));
        assert_eq!(default_routes(2, 2), identity(2));
    }
}
