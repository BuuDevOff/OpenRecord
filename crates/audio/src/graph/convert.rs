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

    /// Every standard channel count.
    const COUNTS: [usize; 4] = [1, 2, 6, 8];

    /// The routes as a dense `to × from` matrix.
    fn matrix(from: usize, to: usize) -> Vec<Vec<f32>> {
        let mut m = vec![vec![0.0; from]; to];
        for (o, i, g) in default_routes(from, to) {
            m[usize::from(o)][usize::from(i)] += g;
        }
        m
    }

    fn assert_matrix(from: usize, to: usize, expected: &[&[f32]]) {
        let m = matrix(from, to);
        assert_eq!(m.len(), expected.len(), "{from} → {to}");
        for (o, (row, want)) in m.iter().zip(expected).enumerate() {
            for (i, (a, b)) in row.iter().zip(*want).enumerate() {
                assert!((a - b).abs() < 1e-6, "{from} → {to}: [{o}][{i}] {a} ≠ {b}");
            }
        }
    }

    #[test]
    fn every_conversion_stays_inside_both_layouts() {
        for from in COUNTS {
            for to in COUNTS {
                let routes = default_routes(from, to);
                assert!(!routes.is_empty(), "{from} → {to}");
                let mut pairs = Vec::new();
                for &(o, i, g) in &routes {
                    assert!(
                        usize::from(o) < to && usize::from(i) < from,
                        "{from} → {to}"
                    );
                    assert!(g.is_finite() && g > 0.0 && g <= 1.0, "{from} → {to}: {g}");
                    assert!(!pairs.contains(&(o, i)), "{from} → {to}: ({o}, {i}) twice");
                    pairs.push((o, i));
                }
            }
        }
    }

    #[test]
    fn surround_folds_down_with_the_itu_coefficients() {
        // ITU-R BS.775: Lo = L + 0.707 C + 0.707 Ls, Ro = R + 0.707 C +
        // 0.707 Rs, LFE omitted. Order FL FR FC LFE BL BR (SL SR).
        let k = MINUS_3DB;
        assert_matrix(
            6,
            2,
            &[&[1.0, 0.0, k, 0.0, k, 0.0], &[0.0, 1.0, k, 0.0, 0.0, k]],
        );
        assert_matrix(
            8,
            2,
            &[
                &[1.0, 0.0, k, 0.0, k, 0.0, k, 0.0],
                &[0.0, 1.0, k, 0.0, 0.0, k, 0.0, k],
            ],
        );
        // Mono is the mean of that stereo pair.
        let h = 0.5;
        assert_matrix(6, 1, &[&[h, h, k, 0.0, h * k, h * k]]);
        assert_matrix(8, 1, &[&[h, h, k, 0.0, h * k, h * k, h * k, h * k]]);
        assert_matrix(2, 1, &[&[h, h]]);
        // 7.1 to 5.1: each back takes its back and side at −3 dB.
        assert_matrix(
            8,
            6,
            &[
                &[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                &[0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                &[0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
                &[0.0, 0.0, 0.0, 0.0, k, 0.0, k, 0.0],
                &[0.0, 0.0, 0.0, 0.0, 0.0, k, 0.0, k],
            ],
        );
    }

    #[test]
    fn up_mixes_place_without_synthesising() {
        // Mono goes to the centre, stereo to the fronts; nothing reaches
        // the LFE, the backs or the sides.
        assert_matrix(1, 2, &[&[1.0], &[1.0]]);
        for to in [6, 8] {
            let m = matrix(1, to);
            for (o, row) in m.iter().enumerate() {
                assert_eq!(row[0], if o == 2 { 1.0 } else { 0.0 }, "1 → {to}");
            }
            let m = matrix(2, to);
            for (o, row) in m.iter().enumerate() {
                let want: [f32; 2] = match o {
                    0 => [1.0, 0.0],
                    1 => [0.0, 1.0],
                    _ => [0.0, 0.0],
                };
                assert_eq!(row[..], want, "2 → {to}");
            }
        }
        let m = matrix(6, 8);
        for (o, row) in m.iter().enumerate() {
            for (i, g) in row.iter().enumerate() {
                assert_eq!(*g, if o == i { 1.0 } else { 0.0 }, "6 → 8");
            }
        }
    }

    #[test]
    fn up_then_down_gives_the_signal_back() {
        // Composing an up-mix with the matching down-mix is the identity
        // wherever the up-mix only places channels.
        for (narrow, wide) in [(1, 2), (2, 6), (2, 8)] {
            let round = compose(&default_routes(narrow, wide), &default_routes(wide, narrow));
            let mut m = vec![vec![0.0_f32; narrow]; narrow];
            for (o, i, g) in round {
                m[usize::from(o)][usize::from(i)] += g;
            }
            for (o, row) in m.iter().enumerate() {
                for (i, g) in row.iter().enumerate() {
                    let want = if o == i { 1.0 } else { 0.0 };
                    assert!((g - want).abs() < 1e-6, "{narrow} → {wide} → {narrow}");
                }
            }
        }
        // Mono through 5.1 comes back on the centre, at −3 dB: the ITU
        // centre coefficient, not a loss of the conversion.
        let through = compose(&default_routes(1, 6), &default_routes(6, 1));
        assert_eq!(through.len(), 1);
        assert!((through[0].2 - MINUS_3DB).abs() < 1e-6);
        // 5.1 through 7.1: fronts, centre and LFE come back as they are,
        // the backs at −3 dB, since 7.1 to 5.1 folds back and side at
        // −3 dB each (ADR-0021).
        let mut through = compose(&default_routes(6, 8), &default_routes(8, 6));
        through.sort_by_key(|r| (r.0, r.1));
        let expected = [1.0, 1.0, 1.0, 1.0, MINUS_3DB, MINUS_3DB];
        assert_eq!(through.len(), 6);
        for (c, (o, i, g)) in through.into_iter().enumerate() {
            assert_eq!((usize::from(o), usize::from(i)), (c, c));
            assert!((g - expected[c]).abs() < 1e-6, "channel {c}: {g}");
        }
    }
}
