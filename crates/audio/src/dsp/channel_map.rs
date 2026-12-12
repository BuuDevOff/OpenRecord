//! Channel mapping from a device layout to the mix layout (ADR-0019).
//!
//! Documented matrices only:
//!
//! - mono to stereo duplicates the channel at unity;
//! - stereo to mono takes 0.5 of each channel;
//! - multichannel to stereo keeps front left and right at unity, puts the
//!   centre, back and side channels at −3 dB (×0.7071) on their side (the
//!   centre on both) and drops the LFE channel;
//! - a channel count with no standard layout and no usable speaker mask
//!   maps its first two channels and is flagged as non-standard, so the
//!   caller can count a warning.
//!
//! The engine never clips: a downmix can exceed full scale, and the
//! meters report it.

/// `WAVEFORMATEXTENSIBLE` speaker position bits.
pub mod speaker {
    /// Front left.
    pub const FRONT_LEFT: u32 = 0x1;
    /// Front right.
    pub const FRONT_RIGHT: u32 = 0x2;
    /// Front centre.
    pub const FRONT_CENTER: u32 = 0x4;
    /// Low-frequency effects.
    pub const LOW_FREQUENCY: u32 = 0x8;
    /// Back left.
    pub const BACK_LEFT: u32 = 0x10;
    /// Back right.
    pub const BACK_RIGHT: u32 = 0x20;
    /// Front left of centre.
    pub const FRONT_LEFT_OF_CENTER: u32 = 0x40;
    /// Front right of centre.
    pub const FRONT_RIGHT_OF_CENTER: u32 = 0x80;
    /// Back centre.
    pub const BACK_CENTER: u32 = 0x100;
    /// Side left.
    pub const SIDE_LEFT: u32 = 0x200;
    /// Side right.
    pub const SIDE_RIGHT: u32 = 0x400;

    /// Mono (`KSAUDIO_SPEAKER_MONO`).
    pub const MONO: u32 = FRONT_CENTER;
    /// Stereo (`KSAUDIO_SPEAKER_STEREO`).
    pub const STEREO: u32 = FRONT_LEFT | FRONT_RIGHT;
    /// Quadraphonic (`KSAUDIO_SPEAKER_QUAD`).
    pub const QUAD: u32 = STEREO | BACK_LEFT | BACK_RIGHT;
    /// 5.1 with back speakers (`KSAUDIO_SPEAKER_5POINT1`).
    pub const FIVE_POINT_ONE: u32 = STEREO | FRONT_CENTER | LOW_FREQUENCY | BACK_LEFT | BACK_RIGHT;
    /// 7.1 surround (`KSAUDIO_SPEAKER_7POINT1_SURROUND`).
    pub const SEVEN_POINT_ONE: u32 = FIVE_POINT_ONE | SIDE_LEFT | SIDE_RIGHT;
}

/// −3 dB.
const MINUS_3DB: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// A preallocated mixing matrix.
#[derive(Debug, Clone, PartialEq)]
pub struct ChannelMap {
    in_channels: usize,
    out_channels: usize,
    /// `out_channels` rows of `in_channels` gains.
    matrix: Vec<f32>,
    identity: bool,
    nonstandard: bool,
}

impl ChannelMap {
    /// Build the map from `in_channels` (with speaker `mask`, 0 if
    /// unknown) to `out_channels`, which must be 1 or 2.
    ///
    /// # Panics
    ///
    /// If `in_channels` is 0 or `out_channels` is not 1 or 2.
    #[must_use]
    pub fn new(in_channels: usize, mask: u32, out_channels: usize) -> Self {
        assert!(in_channels > 0, "a stream has at least one channel");
        assert!((1..=2).contains(&out_channels), "the mix is mono or stereo");
        let (stereo, nonstandard) = stereo_rows(in_channels, mask);
        let matrix = if out_channels == 2 {
            stereo
        } else if in_channels == 1 {
            vec![1.0]
        } else {
            (0..in_channels)
                .map(|i| f32::midpoint(stereo[i], stereo[in_channels + i]))
                .collect()
        };
        let identity = in_channels == out_channels
            && (0..out_channels).all(|o| {
                (0..in_channels).all(|i| {
                    let expected = if o == i { 1.0 } else { 0.0 };
                    (matrix[o * in_channels + i] - expected).abs() < f32::EPSILON
                })
            });
        Self {
            in_channels,
            out_channels,
            matrix,
            identity,
            nonstandard,
        }
    }

    /// Input channels.
    #[must_use]
    pub fn in_channels(&self) -> usize {
        self.in_channels
    }

    /// Output channels.
    #[must_use]
    pub fn out_channels(&self) -> usize {
        self.out_channels
    }

    /// Whether the input layout had to fall back to its first two
    /// channels.
    #[must_use]
    pub fn is_nonstandard(&self) -> bool {
        self.nonstandard
    }

    /// Gain from input channel `input` to output channel `output`.
    #[must_use]
    pub fn gain(&self, output: usize, input: usize) -> f32 {
        self.matrix[output * self.in_channels + input]
    }

    /// Map `frames` interleaved input frames into the planar `out`
    /// buffers, starting at frame `offset`. Does not allocate.
    ///
    /// # Panics
    ///
    /// If a buffer is too short.
    pub fn apply(&self, input: &[f32], frames: usize, out: &mut [Vec<f32>], offset: usize) {
        let input = &input[..frames * self.in_channels];
        if self.identity {
            for (o, channel) in out.iter_mut().take(self.out_channels).enumerate() {
                let dest = &mut channel[offset..offset + frames];
                for (d, frame) in dest.iter_mut().zip(input.chunks_exact(self.in_channels)) {
                    *d = frame[o];
                }
            }
            return;
        }
        for (o, channel) in out.iter_mut().take(self.out_channels).enumerate() {
            let row = &self.matrix[o * self.in_channels..(o + 1) * self.in_channels];
            let dest = &mut channel[offset..offset + frames];
            for (d, frame) in dest.iter_mut().zip(input.chunks_exact(self.in_channels)) {
                *d = frame.iter().zip(row).map(|(x, g)| x * g).sum();
            }
        }
    }
}

/// Stereo rows (left row then right row) for `channels` with `mask`.
fn stereo_rows(channels: usize, mask: u32) -> (Vec<f32>, bool) {
    let mut rows = vec![0.0; 2 * channels];
    if channels == 1 {
        rows[0] = 1.0;
        rows[1] = 1.0;
        return (rows, false);
    }
    let positions = positions(channels, mask);
    let Some(positions) = positions else {
        // No standard layout: first two channels, flagged.
        rows[0] = 1.0;
        rows[channels + 1] = 1.0;
        return (rows, true);
    };
    let mut nonstandard = false;
    for (i, position) in positions.iter().enumerate() {
        let (left, right) = match *position {
            speaker::FRONT_LEFT | speaker::FRONT_LEFT_OF_CENTER => (1.0, 0.0),
            speaker::FRONT_RIGHT | speaker::FRONT_RIGHT_OF_CENTER => (0.0, 1.0),
            speaker::FRONT_CENTER | speaker::BACK_CENTER => (MINUS_3DB, MINUS_3DB),
            speaker::LOW_FREQUENCY => (0.0, 0.0),
            speaker::BACK_LEFT | speaker::SIDE_LEFT => (MINUS_3DB, 0.0),
            speaker::BACK_RIGHT | speaker::SIDE_RIGHT => (0.0, MINUS_3DB),
            _ => {
                // Height or other positions: dropped, flagged.
                nonstandard = true;
                (0.0, 0.0)
            }
        };
        rows[i] = left;
        rows[channels + i] = right;
    }
    (rows, nonstandard)
}

/// Speaker position of each channel, in channel order, from the mask, or
/// from the standard layout of the channel count when the mask is
/// missing or inconsistent.
fn positions(channels: usize, mask: u32) -> Option<Vec<u32>> {
    let usable = mask != 0 && mask.count_ones() as usize == channels;
    let mask = if usable {
        mask
    } else {
        match channels {
            2 => speaker::STEREO,
            4 => speaker::QUAD,
            6 => speaker::FIVE_POINT_ONE,
            8 => speaker::SEVEN_POINT_ONE,
            _ => return None,
        }
    };
    Some(
        (0..32)
            .map(|bit| 1_u32 << bit)
            .filter(|bit| mask & bit != 0)
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_one(map: &ChannelMap, frame: &[f32]) -> Vec<f32> {
        let mut out = vec![vec![0.0; 1]; map.out_channels()];
        map.apply(frame, 1, &mut out, 0);
        out.into_iter().map(|c| c[0]).collect()
    }

    #[test]
    fn mono_to_stereo_duplicates_at_unity() {
        let map = ChannelMap::new(1, 0, 2);
        assert_eq!(map_one(&map, &[0.25]), vec![0.25, 0.25]);
        assert!(!map.is_nonstandard());
        assert_eq!(
            map_one(&ChannelMap::new(1, speaker::MONO, 1), &[0.5]),
            vec![0.5]
        );
    }

    #[test]
    fn stereo_is_identity_and_downmixes_to_mono_at_half() {
        let map = ChannelMap::new(2, speaker::STEREO, 2);
        assert_eq!(map_one(&map, &[0.1, -0.2]), vec![0.1, -0.2]);
        let mono = ChannelMap::new(2, 0, 1);
        assert_eq!(map_one(&mono, &[0.4, 0.2]), vec![0.3_f32]);
    }

    #[test]
    fn five_one_puts_centre_and_surrounds_at_minus_3_db_and_drops_lfe() {
        let map = ChannelMap::new(6, speaker::FIVE_POINT_ONE, 2);
        // FL FR FC LFE BL BR.
        let g = std::f32::consts::FRAC_1_SQRT_2;
        assert_eq!(map.gain(0, 0), 1.0);
        assert_eq!(map.gain(1, 1), 1.0);
        assert_eq!(map.gain(0, 2), g);
        assert_eq!(map.gain(1, 2), g);
        assert_eq!(map.gain(0, 3), 0.0);
        assert_eq!(map.gain(1, 3), 0.0);
        assert_eq!(map.gain(0, 4), g);
        assert_eq!(map.gain(1, 5), g);
        assert_eq!(map.gain(1, 4), 0.0);
        let out = map_one(&map, &[0.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
        assert!((out[0] - g).abs() < 1e-6 && (out[1] - g).abs() < 1e-6);
        assert!(!map.is_nonstandard());
    }

    #[test]
    fn seven_one_without_a_mask_uses_the_standard_layout() {
        let map = ChannelMap::new(8, 0, 2);
        let g = std::f32::consts::FRAC_1_SQRT_2;
        // FL FR FC LFE BL BR SL SR.
        assert_eq!(map.gain(0, 6), g);
        assert_eq!(map.gain(1, 7), g);
        assert_eq!(map.gain(0, 3), 0.0);
        let out = map_one(&map, &[0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(out, vec![0.0, 0.0]);
    }

    #[test]
    fn odd_channel_counts_keep_their_first_two_channels_and_are_flagged() {
        let map = ChannelMap::new(3, 0, 2);
        assert!(map.is_nonstandard());
        assert_eq!(map_one(&map, &[0.1, 0.2, 0.9]), vec![0.1, 0.2]);
        // A mask that matches the count is used even for odd counts.
        let lcr = ChannelMap::new(3, speaker::STEREO | speaker::FRONT_CENTER, 2);
        assert!(!lcr.is_nonstandard());
        assert_eq!(lcr.gain(0, 2), std::f32::consts::FRAC_1_SQRT_2);
    }

    #[test]
    fn apply_writes_at_an_offset_without_touching_the_rest() {
        let map = ChannelMap::new(2, 0, 2);
        let mut out = vec![vec![9.0; 4]; 2];
        map.apply(&[1.0, 2.0, 3.0, 4.0], 2, &mut out, 1);
        assert_eq!(out[0], vec![9.0, 1.0, 3.0, 9.0]);
        assert_eq!(out[1], vec![9.0, 2.0, 4.0, 9.0]);
    }
}
