//! How much noise each band may take: a small model of masking.

// Lines, bands and hertz: small numbers, far from the limits of a float.
#![allow(clippy::cast_precision_loss)]

/// Noise per line nobody hears, about that of rounding to 16 bits.
const QUIET: f32 = 100.0;
/// Decibels a noise lies under a noisy masker, and how many more under a tone.
const UNDER_NOISE: f32 = 7.0;
const UNDER_TONE: f32 = 14.0;
/// How fast masking falls towards higher and lower bands, in decibels per Bark.
const FALL_UP: f32 = 15.0;
const FALL_DOWN: f32 = 27.0;
/// How closely the noise follows what is masked when bits are short, from 0
/// for the same noise in all bands to 1. Measured on `aac::tests::music`: at
/// 1 loud low tones get 5 dB more noise, under 0.6 little is gained.
const FOLLOWS: f32 = 0.7;

/// What the coder knows of one band.
#[derive(Debug, Clone, Copy, Default)]
pub struct Band {
    /// Sum of the squares of its lines.
    pub energy: f32,
    /// Sum of the square roots of their sizes, which gives a step its noise.
    pub roots: f32,
    /// Noise that is masked.
    pub masked: f32,
    /// Noise that is never heard.
    pub quiet: f32,
}

impl Band {
    /// The energy and the sizes of `lines`; nothing is masked yet.
    pub fn of(lines: &[f32]) -> Self {
        Self {
            energy: lines.iter().map(|x| x * x).sum(),
            roots: lines.iter().map(|x| x.abs().sqrt()).sum(),
            masked: 0.0,
            quiet: QUIET * lines.len() as f32,
        }
    }

    /// The noise it takes when the frame is `loud` times as noisy as one where
    /// none is heard.
    pub fn allowed(&self, loud: f32) -> f32 {
        (self.quiet * (self.masked / self.quiet).powf(FOLLOWS) * loud).max(self.quiet)
    }

    /// The bits this band asks for per line, about.
    pub fn demand(&self, masked: f32) -> f32 {
        (self.energy / masked.max(self.quiet)).max(1.0).log2()
    }
}

/// How much masking is left from each band to the next, up and down.
#[derive(Debug)]
pub struct Falls(Vec<(f32, f32)>);

fn ratio(decibels: f32) -> f32 {
    10.0_f32.powf(decibels / 10.0)
}

fn bark(hertz: f32) -> f32 {
    let khz = hertz / 1000.0;
    13.0 * (0.76 * khz).atan() + 3.5 * (khz / 7.5).powi(2).atan()
}

impl Falls {
    /// Those of the bands between `edges` of `size` lines at `sample_rate`.
    pub fn new(edges: &[usize], size: usize, sample_rate: u32) -> Self {
        let line = sample_rate as f32 / (2 * size) as f32;
        let middles: Vec<f32> = edges
            .windows(2)
            .map(|edge| bark((edge[0] + edge[1]) as f32 / 2.0 * line))
            .collect();
        Self(
            middles
                .windows(2)
                .map(|pair| {
                    let distance = pair[1] - pair[0];
                    (ratio(-FALL_UP * distance), ratio(-FALL_DOWN * distance))
                })
                .collect(),
        )
    }

    /// The bands of one group, whose lines are given, with what masks them.
    pub fn bands<'a>(&self, lines: impl Iterator<Item = &'a [f32]>) -> Vec<Band> {
        let (mut bands, logs): (Vec<Band>, Vec<(f32, f32)>) = lines
            .map(|lines| {
                let logs = lines.iter().map(|x| (x * x + 1.0).log10()).sum();
                (Band::of(lines), (logs, lines.len() as f32))
            })
            .unzip();
        // A band of four lines is too narrow to tell a tone: with those
        // beside it.
        let tones: Vec<f32> = (0..bands.len())
            .map(|n| {
                let near = n.saturating_sub(1)..(n + 2).min(bands.len());
                let energy = bands[near.clone()].iter().map(|band| band.energy).sum();
                let sums = logs[near].iter();
                let (logs, count) = sums.fold((0.0, 0.0), |sum, x| (sum.0 + x.0, sum.1 + x.1));
                tone(energy, logs, count)
            })
            .collect();
        for (band, tone) in bands.iter_mut().zip(tones) {
            band.masked = band.energy * ratio(-UNDER_NOISE - UNDER_TONE * tone);
        }
        for (n, (up, _)) in self.0.iter().enumerate().take(bands.len().max(1) - 1) {
            bands[n + 1].masked = bands[n + 1].masked.max(bands[n].masked * up);
        }
        for (n, (_, down)) in self.0.iter().enumerate().take(bands.len().max(1) - 1).rev() {
            bands[n].masked = bands[n].masked.max(bands[n + 1].masked * down);
        }
        bands
    }
}

/// From 0 for a noise to 1 for a tone: how far `count` lines are from flat,
/// given their energy and the sum of the logarithms of theirs.
fn tone(energy: f32, logs: f32, count: f32) -> f32 {
    if energy <= QUIET * count {
        return 0.0;
    }
    let flatness = 10.0 * (logs / count - (energy / count + 1.0).log10());
    // The lines of white noise are 5.5 dB from flat themselves.
    ((-flatness - 6.0) / 20.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_masks_less_than_a_noise_and_more_above_than_below() {
        let edges = [0, 32, 64, 96, 128];
        let falls = Falls::new(&edges, 1024, 48_000);
        let mut tone = [0.0; 128];
        tone[40] = 100_000.0;
        let noise: Vec<f32> = (0..128_u32)
            .map(|n| if n % 3 == 0 { 20_000.0 } else { -17_000.0 })
            .collect();
        let masked = |lines: &[f32]| -> Vec<f32> {
            let bands = edges.windows(2).map(|edge| &lines[edge[0]..edge[1]]);
            let bands = falls.bands(bands);
            bands
                .iter()
                .map(|band| band.masked / bands[1].energy)
                .collect()
        };
        let (tone, noise) = (masked(&tone), masked(&noise));
        assert!(noise[1] > 10.0 * tone[1], "{tone:?} {noise:?}");
        assert!(tone[2] > tone[0] && tone[1] > tone[2] && tone[2] > tone[3]);
    }
}
