//! Colour primaries: RGB to CIE XYZ and conversions between primaries, in
//! linear light (ADR-0105).

use openrecord_media_core::ColorPrimaries;

/// A 3×3 matrix applied to column vectors, rows first.
pub type Matrix3 = [[f64; 3]; 3];

/// The identity matrix.
pub const IDENTITY: Matrix3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// CIE 1931 chromaticities `(x, y)` of red, green, blue and the white
/// point. Every primaries set Open Record knows uses D65 white.
#[must_use]
pub fn chromaticities(primaries: ColorPrimaries) -> [[f64; 2]; 4] {
    const D65: [f64; 2] = [0.3127, 0.3290];
    match primaries {
        // ITU-R BT.709.
        ColorPrimaries::Bt709 => [[0.64, 0.33], [0.30, 0.60], [0.15, 0.06], D65],
        // SMPTE 170M (BT.601 525 lines).
        ColorPrimaries::Bt601Ntsc => [[0.630, 0.340], [0.310, 0.595], [0.155, 0.070], D65],
        // EBU Tech 3213 (BT.601 625 lines).
        ColorPrimaries::Bt601Pal => [[0.64, 0.33], [0.29, 0.60], [0.15, 0.06], D65],
        // ITU-R BT.2020.
        ColorPrimaries::Bt2020 => [[0.708, 0.292], [0.170, 0.797], [0.131, 0.046], D65],
        // SMPTE EG 432-1 (P3 primaries, D65 white).
        ColorPrimaries::DisplayP3 => [[0.680, 0.320], [0.265, 0.690], [0.150, 0.060], D65],
    }
}

/// Linear RGB of `primaries` to CIE XYZ, white normalized to `Y = 1`
/// (SMPTE RP 177).
#[must_use]
pub fn rgb_to_xyz(primaries: ColorPrimaries) -> Matrix3 {
    let [red, green, blue, white] = chromaticities(primaries);
    let column = |[x, y]: [f64; 2]| [x / y, 1.0, (1.0 - x - y) / y];
    let (r, g, b, w) = (column(red), column(green), column(blue), column(white));
    let unscaled = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
    // Scale each primary so that R = G = B = 1 is the white point.
    let scale = multiply_vector(&invert(&unscaled), w);
    unscaled.map(|row| [row[0] * scale[0], row[1] * scale[1], row[2] * scale[2]])
}

/// Luminance weights of linear RGB in `primaries`: the `Y` row of
/// [`rgb_to_xyz`].
#[must_use]
pub fn luminance_weights(primaries: ColorPrimaries) -> [f64; 3] {
    rgb_to_xyz(primaries)[1]
}

/// Linear RGB of `from` to linear RGB of `to`. Colours outside the target
/// gamut get components below 0 or above 1; callers clip.
#[must_use]
pub fn conversion(from: ColorPrimaries, to: ColorPrimaries) -> Matrix3 {
    if from == to {
        return IDENTITY;
    }
    multiply(&invert(&rgb_to_xyz(to)), &rgb_to_xyz(from))
}

/// `m · v`.
#[must_use]
pub fn multiply_vector(m: &Matrix3, v: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

fn multiply(a: &Matrix3, b: &Matrix3) -> Matrix3 {
    let mut out = [[0.0; 3]; 3];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// Inverse by cofactors. The matrices here come from distinct primaries,
/// so they are never singular.
fn invert(m: &Matrix3) -> Matrix3 {
    let cofactor =
        |r0: usize, r1: usize, c0: usize, c1: usize| m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0];
    let c = [
        [
            cofactor(1, 2, 1, 2),
            -cofactor(1, 2, 0, 2),
            cofactor(1, 2, 0, 1),
        ],
        [
            -cofactor(0, 2, 1, 2),
            cofactor(0, 2, 0, 2),
            -cofactor(0, 2, 0, 1),
        ],
        [
            cofactor(0, 1, 1, 2),
            -cofactor(0, 1, 0, 2),
            cofactor(0, 1, 0, 1),
        ],
    ];
    let determinant = m[0][0] * c[0][0] + m[0][1] * c[0][1] + m[0][2] * c[0][2];
    // Adjugate (transposed cofactors) over the determinant.
    [
        [c[0][0], c[1][0], c[2][0]],
        [c[0][1], c[1][1], c[2][1]],
        [c[0][2], c[1][2], c[2][2]],
    ]
    .map(|row| row.map(|cell| cell / determinant))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_matrix(actual: &Matrix3, expected: &Matrix3, tolerance: f64) {
        for (a, e) in actual.iter().flatten().zip(expected.iter().flatten()) {
            assert!(
                (a - e).abs() <= tolerance,
                "{actual:?} differs from {expected:?}"
            );
        }
    }

    #[test]
    fn conversions_match_the_matrices_of_bt2087() {
        // The matrices of ITU-R BT.2087 (BT.709 to BT.2020) and of the
        // inverse conversion, as published to 4 decimals.
        let bt709_to_bt2020 = [
            [0.6274, 0.3293, 0.0433],
            [0.0691, 0.9195, 0.0114],
            [0.0164, 0.0880, 0.8956],
        ];
        assert_matrix(
            &conversion(ColorPrimaries::Bt709, ColorPrimaries::Bt2020),
            &bt709_to_bt2020,
            0.000_05,
        );
        let bt2020_to_bt709 = [
            [1.6605, -0.5876, -0.0728],
            [-0.1246, 1.1329, -0.0083],
            [-0.0182, -0.1006, 1.1187],
        ];
        assert_matrix(
            &conversion(ColorPrimaries::Bt2020, ColorPrimaries::Bt709),
            &bt2020_to_bt709,
            0.000_05,
        );
    }

    #[test]
    fn luminance_weights_match_the_matrix_coefficients() {
        // BT.2020 Kr = 0.2627, Kb = 0.0593; BT.709 Kr = 0.2126, Kb = 0.0722.
        let bt2020 = luminance_weights(ColorPrimaries::Bt2020);
        assert!((bt2020[0] - 0.2627).abs() < 0.000_05, "{bt2020:?}");
        assert!((bt2020[2] - 0.0593).abs() < 0.000_05, "{bt2020:?}");
        let bt709 = luminance_weights(ColorPrimaries::Bt709);
        assert!((bt709[0] - 0.2126).abs() < 0.000_05, "{bt709:?}");
        assert!((bt709[2] - 0.0722).abs() < 0.000_05, "{bt709:?}");
    }

    #[test]
    fn white_stays_white_and_conversions_invert() {
        let all = [
            ColorPrimaries::Bt709,
            ColorPrimaries::Bt601Ntsc,
            ColorPrimaries::Bt601Pal,
            ColorPrimaries::Bt2020,
            ColorPrimaries::DisplayP3,
        ];
        for from in all {
            for to in all {
                let m = conversion(from, to);
                for row in m {
                    assert!((row.iter().sum::<f64>() - 1.0).abs() < 1e-12, "{m:?}");
                }
                let back = multiply(&conversion(to, from), &m);
                assert_matrix(&back, &IDENTITY, 1e-12);
            }
        }
    }
}
