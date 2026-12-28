//! Any number of channels to stereo.
//!
//! Channels come in the order of a WAV file: front left and right, centre,
//! bass, back left and right, side left and right. The centre and those
//! behind are added at 3 dB less, as ITU-R BS.775 does; the bass is left
//! out, as it does too.

use super::Stereo;

const LESS: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// What each channel adds to the left and to the right, of `channels`.
fn weights(channels: usize) -> &'static [Stereo] {
    const L: Stereo = [1.0, 0.0];
    const R: Stereo = [0.0, 1.0];
    const C: Stereo = [LESS, LESS];
    const BASS: Stereo = [0.0, 0.0];
    const LEFT: Stereo = [LESS, 0.0];
    const RIGHT: Stereo = [0.0, LESS];
    match channels {
        1 => &[[1.0, 1.0]],
        2 => &[L, R],
        3 => &[L, R, C],
        // Four are a square, not a cross.
        4 => &[L, R, LEFT, RIGHT],
        5 => &[L, R, C, LEFT, RIGHT],
        6 => &[L, R, C, BASS, LEFT, RIGHT],
        // One behind, then the two at the sides.
        7 => &[L, R, C, BASS, [0.5, 0.5], LEFT, RIGHT],
        _ => &[L, R, C, BASS, LEFT, RIGHT, LEFT, RIGHT],
    }
}

/// Add `samples`, frames of `channels` samples, to `out` in stereo.
pub(super) fn to_stereo(samples: &[f32], channels: usize, out: &mut Vec<Stereo>) {
    let weights = weights(channels);
    out.extend(samples.chunks_exact(channels.max(1)).map(|frame| {
        let mut mixed = [0.0; 2];
        for (sample, [left, right]) in frame.iter().zip(weights) {
            mixed[0] += sample * left;
            mixed[1] += sample * right;
        }
        mixed
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_go_to_their_side() {
        let mixed = |samples: &[f32]| {
            let mut out = Vec::new();
            to_stereo(samples, samples.len(), &mut out);
            out[0]
        };
        assert_eq!(mixed(&[0.5]), [0.5, 0.5]);
        assert_eq!(mixed(&[0.25, -0.5]), [0.25, -0.5]);
        assert_eq!(mixed(&[0.0, 0.0, 1.0, 0.0, 0.0, 0.0]), [LESS, LESS]);
        assert_eq!(mixed(&[0.0, 0.0, 0.0, 1.0, 0.0, 0.0]), [0.0, 0.0]);
        assert_eq!(
            mixed(&[0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]),
            [LESS, 0.0]
        );
    }
}
