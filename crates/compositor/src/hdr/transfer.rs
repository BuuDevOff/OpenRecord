//! Transfer functions of SDR and HDR video (ADR-0105).
//!
//! Signals are normalized to `0..=1`. Display light is in candelas per
//! square metre (nits); scene light of HLG is relative, `0..=1`.
//!
//! - PQ, SMPTE ST 2084 (ITU-R BT.2100 Table 4): display-referred, its
//!   signal is an absolute luminance up to 10 000 nits.
//! - HLG, ITU-R BT.2100 Table 5: scene-referred; the OOTF turns scene light
//!   into display light for a display of a given peak.
//! - BT.709 OETF (ITU-R BT.709) and the BT.1886 EOTF (gamma 2.4, black at
//!   zero) for SDR video; the IEC 61966-2-1 sRGB curve for desktop content.

/// Peak luminance a PQ signal of 1 stands for, in nits.
pub const PQ_PEAK_NITS: f64 = 10_000.0;

/// HDR reference white (ITU-R BT.2408): the display light of diffuse
/// white in HDR, where SDR white is placed when SDR content is shown in an
/// HDR signal.
pub const HDR_REFERENCE_WHITE_NITS: f64 = 203.0;

/// Nominal peak of an HLG display when nothing else is known (ITU-R
/// BT.2100 Note 5e: the system gamma is 1.2 at 1000 nits).
pub const HLG_NOMINAL_PEAK_NITS: f64 = 1000.0;

// SMPTE ST 2084 constants, exact rationals as the standard writes them.
const PQ_M1: f64 = 2610.0 / 16384.0;
const PQ_M2: f64 = 2523.0 / 4096.0 * 128.0;
const PQ_C1: f64 = 3424.0 / 4096.0;
const PQ_C2: f64 = 2413.0 / 4096.0 * 32.0;
const PQ_C3: f64 = 2392.0 / 4096.0 * 32.0;

/// HLG constant `a` (ITU-R BT.2100 Table 5).
pub const HLG_A: f64 = 0.178_832_77;
/// HLG constant `b = 1 - 4a`.
pub const HLG_B: f64 = 1.0 - 4.0 * HLG_A;
/// HLG constant `c = 0.5 - a ln(4a)`, computed once by [`hlg_c`].
#[must_use]
pub fn hlg_c() -> f64 {
    0.5 - HLG_A * (4.0 * HLG_A).ln()
}

/// PQ EOTF: the display light, in nits, of a PQ signal (clamped to
/// `0..=1`).
#[must_use]
pub fn pq_eotf(signal: f64) -> f64 {
    let e = signal.clamp(0.0, 1.0).powf(1.0 / PQ_M2);
    let y = ((e - PQ_C1).max(0.0) / (PQ_C2 - PQ_C3 * e)).powf(1.0 / PQ_M1);
    y * PQ_PEAK_NITS
}

/// Inverse PQ EOTF: the PQ signal of display light `nits` (clamped to
/// `0..=10000`).
#[must_use]
pub fn pq_inverse_eotf(nits: f64) -> f64 {
    let y = (nits / PQ_PEAK_NITS).clamp(0.0, 1.0).powf(PQ_M1);
    ((PQ_C1 + PQ_C2 * y) / (1.0 + PQ_C3 * y)).powf(PQ_M2)
}

/// HLG OETF: the signal of normalized scene light `scene` (clamped to
/// `0..=1`).
#[must_use]
pub fn hlg_oetf(scene: f64) -> f64 {
    let e = scene.clamp(0.0, 1.0);
    if e <= 1.0 / 12.0 {
        (3.0 * e).sqrt()
    } else {
        HLG_A * (12.0 * e - HLG_B).ln() + hlg_c()
    }
}

/// Inverse HLG OETF: the normalized scene light of an HLG signal (clamped
/// to `0..=1`).
#[must_use]
pub fn hlg_inverse_oetf(signal: f64) -> f64 {
    let e = signal.clamp(0.0, 1.0);
    if e <= 0.5 {
        e * e / 3.0
    } else {
        (((e - hlg_c()) / HLG_A).exp() + HLG_B) / 12.0
    }
}

/// HLG system gamma for a display of `peak_nits` (ITU-R BT.2100 Note 5e,
/// valid from 400 to 2000 nits; the extended formula of BT.2390 beyond).
#[must_use]
pub fn hlg_system_gamma(peak_nits: f64) -> f64 {
    1.2 + 0.42 * (peak_nits / 1000.0).log10()
}

/// HLG OOTF: display light in nits of normalized scene light `rgb` on a
/// display of `peak_nits` with black at zero. `luma` holds the luminance
/// weights of the signal's primaries (BT.2020: 0.2627, 0.6780, 0.0593).
#[must_use]
pub fn hlg_ootf(rgb: [f64; 3], luma: [f64; 3], peak_nits: f64) -> [f64; 3] {
    let gamma = hlg_system_gamma(peak_nits);
    let scene_luminance = dot(luma, rgb).max(0.0);
    if scene_luminance <= 0.0 {
        return [0.0; 3];
    }
    let gain = peak_nits * scene_luminance.powf(gamma - 1.0);
    rgb.map(|channel| gain * channel)
}

/// Inverse of [`hlg_ootf`]: normalized scene light of display light
/// `nits`.
#[must_use]
pub fn hlg_inverse_ootf(nits: [f64; 3], luma: [f64; 3], peak_nits: f64) -> [f64; 3] {
    let gamma = hlg_system_gamma(peak_nits);
    let display_luminance = dot(luma, nits).max(0.0) / peak_nits;
    if display_luminance <= 0.0 {
        return [0.0; 3];
    }
    let gain = display_luminance.powf((1.0 - gamma) / gamma) / peak_nits;
    nits.map(|channel| gain * channel)
}

/// BT.709 OETF: the signal of relative scene light `light` (clamped to
/// `0..=1`).
#[must_use]
pub fn bt709_oetf(light: f64) -> f64 {
    let l = light.clamp(0.0, 1.0);
    if l < 0.018 {
        4.5 * l
    } else {
        1.099 * l.powf(0.45) - 0.099
    }
}

/// Inverse BT.709 OETF.
#[must_use]
pub fn bt709_inverse_oetf(signal: f64) -> f64 {
    let v = signal.clamp(0.0, 1.0);
    if v < 0.081 {
        v / 4.5
    } else {
        ((v + 0.099) / 1.099).powf(1.0 / 0.45)
    }
}

/// BT.1886 EOTF with black at zero: relative display light of an SDR video
/// signal, `signal^2.4`.
#[must_use]
pub fn bt1886_eotf(signal: f64) -> f64 {
    signal.clamp(0.0, 1.0).powf(2.4)
}

/// Inverse BT.1886 EOTF with black at zero: the SDR video signal of
/// relative display light, `light^(1/2.4)`.
#[must_use]
pub fn bt1886_inverse_eotf(light: f64) -> f64 {
    light.clamp(0.0, 1.0).powf(1.0 / 2.4)
}

/// IEC 61966-2-1 sRGB EOTF: relative display light of an sRGB signal.
#[must_use]
pub fn srgb_eotf(signal: f64) -> f64 {
    let v = signal.clamp(0.0, 1.0);
    if v <= 0.040_45 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// Inverse sRGB EOTF.
#[must_use]
pub fn srgb_inverse_eotf(light: f64) -> f64 {
    let l = light.clamp(0.0, 1.0);
    if l <= 0.003_130_8 {
        12.92 * l
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    }
}

pub(crate) fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    const BT2020_LUMA: [f64; 3] = [0.2627, 0.6780, 0.0593];

    fn close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "{actual} is not within {tolerance} of {expected}"
        );
    }

    #[test]
    fn pq_end_points_are_exact() {
        // c1 = c3 - c2 + 1, so a signal of 1 is exactly 10 000 nits.
        close(PQ_C3 - PQ_C2 + 1.0, PQ_C1, 1e-15);
        close(pq_eotf(1.0), PQ_PEAK_NITS, 1e-9);
        close(pq_inverse_eotf(PQ_PEAK_NITS), 1.0, 1e-15);
        assert_eq!(pq_eotf(0.0), 0.0);
        // Zero light is c1^m2, about 7.3e-7: below a tenth of a 10-bit
        // code.
        assert!(pq_inverse_eotf(0.0) < 1e-6);
    }

    #[test]
    fn pq_matches_the_reference_points_of_bt2408() {
        // ITU-R BT.2408: HDR reference white, 203 nits, is 58 % of the PQ
        // signal. 100 nits is about 50.8 % and 1000 nits about 75.2 %.
        close(pq_inverse_eotf(HDR_REFERENCE_WHITE_NITS), 0.58, 0.001);
        close(pq_inverse_eotf(100.0), 0.508_078, 1e-6);
        close(pq_inverse_eotf(1000.0), 0.751_827, 1e-6);
    }

    #[test]
    fn pq_round_trips() {
        for nits in [0.005, 0.1, 1.0, 48.0, 100.0, 203.0, 1000.0, 4000.0, 9999.0] {
            close(pq_eotf(pq_inverse_eotf(nits)), nits, nits * 1e-9);
        }
        // Zero light comes back as c1^m2, so signals round trip to 1e-6,
        // a thousandth of a 10-bit code.
        for step in 0..=1023 {
            let signal = f64::from(step) / 1023.0;
            close(pq_inverse_eotf(pq_eotf(signal)), signal, 1e-6);
        }
    }

    #[test]
    fn hlg_constants_and_end_points_follow_bt2100() {
        close(HLG_B, 0.284_668_92, 1e-12);
        close(hlg_c(), 0.559_910_73, 1e-8);
        close(hlg_oetf(1.0 / 12.0), 0.5, 1e-15);
        close(hlg_oetf(1.0), 1.0, 1e-8);
        assert_eq!(hlg_oetf(0.0), 0.0);
        close(hlg_inverse_oetf(0.5), 1.0 / 12.0, 1e-15);
    }

    #[test]
    fn hlg_round_trips_and_is_continuous_at_the_breakpoint() {
        // The constants have 8 significant digits, so the curve reaches 1
        // only to 1e-8.
        for step in 0..=1023 {
            let signal = f64::from(step) / 1023.0;
            close(hlg_oetf(hlg_inverse_oetf(signal)), signal, 1e-8);
        }
        let below = hlg_oetf(1.0 / 12.0 - 1e-12);
        let above = hlg_oetf(1.0 / 12.0 + 1e-12);
        close(below, above, 1e-9);
    }

    #[test]
    fn hlg_reference_white_is_203_nits_on_a_1000_nit_display() {
        // ITU-R BT.2408: HDR reference white is 75 % of the HLG signal,
        // 203 nits on a 1000 nit display (system gamma 1.2).
        close(hlg_system_gamma(1000.0), 1.2, 1e-15);
        let scene = hlg_inverse_oetf(0.75);
        let display = hlg_ootf([scene; 3], BT2020_LUMA, 1000.0);
        for channel in display {
            close(channel, 203.0, 0.5);
        }
        // Peak signal is peak light.
        let peak = hlg_ootf([1.0; 3], BT2020_LUMA, 1000.0);
        close(peak[1], 1000.0, 1e-9);
    }

    #[test]
    fn hlg_ootf_inverts() {
        for rgb in [[0.2, 0.5, 0.9], [1.0, 0.0, 0.0], [0.01, 0.02, 0.03]] {
            let display = hlg_ootf(rgb, BT2020_LUMA, 1000.0);
            let scene = hlg_inverse_ootf(display, BT2020_LUMA, 1000.0);
            for (a, b) in scene.iter().zip(rgb) {
                close(*a, b, 1e-12);
            }
        }
        assert_eq!(hlg_ootf([0.0; 3], BT2020_LUMA, 1000.0), [0.0; 3]);
        assert_eq!(hlg_inverse_ootf([0.0; 3], BT2020_LUMA, 1000.0), [0.0; 3]);
    }

    #[test]
    fn sdr_curves_follow_their_standards() {
        // BT.709: 4.5 · L below 0.018, where the power segment takes over
        // (the two meet to within 3e-4, as the rounded constants allow).
        close(bt709_oetf(0.01), 0.045, 1e-15);
        close(bt709_oetf(0.018), 0.081, 3e-4);
        close(bt709_oetf(0.018 - 1e-12), 0.081, 1e-9);
        close(bt709_oetf(1.0), 1.0, 1e-12);
        close(bt1886_eotf(0.5), 0.5_f64.powf(2.4), 1e-15);
        // sRGB: 0.5 signal is about 21.4 % light.
        close(srgb_eotf(0.5), 0.214_041, 1e-6);
        for step in 0..=255 {
            let signal = f64::from(step) / 255.0;
            close(bt709_oetf(bt709_inverse_oetf(signal)), signal, 1e-12);
            close(bt1886_inverse_eotf(bt1886_eotf(signal)), signal, 1e-12);
            close(srgb_inverse_eotf(srgb_eotf(signal)), signal, 1e-12);
        }
    }
}
