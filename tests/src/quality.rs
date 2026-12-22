//! Objective video quality over decoded frames: PSNR and SSIM of 8-bit
//! planes, I420 frames and sequences, and a reader and writer of the
//! uncompressed YUV4MPEG2 (`.y4m`) files decoders write (ADR-0221).
//!
//! - **PSNR** follows the usual definition, `10 log10(255² / MSE)`. Over
//!   a sequence, as FFmpeg's `psnr` filter does, each plane's PSNR comes
//!   from its MSE averaged over the frames, and the "all" figure from the
//!   MSE of the three planes weighted by their sample counts (4:1:1 for
//!   I420). Identical planes give infinity.
//! - **SSIM** is the index of Wang, Bovik, Sheikh and Simoncelli (2004):
//!   an 11×11 Gaussian window with σ = 1.5, `K1 = 0.01`, `K2 = 0.03`,
//!   `L = 255`, averaged over every window that fits inside the plane
//!   (no padding). FFmpeg's `ssim` filter uses 8×8 windows on a 4-pixel
//!   grid instead, so its figures differ slightly from these. The "all"
//!   figure weights the planes by sample count; a sequence's figure is
//!   the mean of its frames.
//!
//! VMAF is not computed here: it needs its trained models and library,
//! a dependency this workspace does not take.

use std::fmt;
use std::io::{self, BufRead, Write};

/// Side of the SSIM window.
const WINDOW: usize = 11;
/// Standard deviation of the SSIM window's Gaussian, in pixels.
const SIGMA: f64 = 1.5;
/// Largest 8-bit sample value.
const PEAK: f64 = 255.0;
/// SSIM stabilizer of the means, `(K1 L)²`.
const C1: f64 = (0.01 * PEAK) * (0.01 * PEAK);
/// SSIM stabilizer of the variances, `(K2 L)²`.
const C2: f64 = (0.03 * PEAK) * (0.03 * PEAK);

/// Why two frames cannot be compared or a file cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QualityError {
    /// A plane's buffer is shorter than its size and stride need.
    ShortPlane,
    /// The two planes or frames are not the same size.
    SizeMismatch,
    /// The plane is smaller than the 11×11 SSIM window.
    TooSmallForSsim,
    /// The file is not YUV4MPEG2 8-bit 4:2:0, or is cut short.
    Y4m(String),
}

impl fmt::Display for QualityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ShortPlane => f.write_str("the plane buffer is shorter than its size"),
            Self::SizeMismatch => f.write_str("the frames are not the same size"),
            Self::TooSmallForSsim => f.write_str("the plane is smaller than the 11x11 window"),
            Self::Y4m(reason) => write!(f, "not a readable Y4M file: {reason}"),
        }
    }
}

impl std::error::Error for QualityError {}

/// One 8-bit plane: `height` rows of `width` samples, `stride` bytes
/// apart.
#[derive(Debug, Clone, Copy)]
pub struct Plane<'a> {
    data: &'a [u8],
    width: usize,
    height: usize,
    stride: usize,
}

impl<'a> Plane<'a> {
    /// A plane over `data`.
    ///
    /// # Errors
    ///
    /// [`QualityError::ShortPlane`] when `stride < width` or `data` is
    /// shorter than the rows need.
    pub fn new(
        data: &'a [u8],
        width: usize,
        height: usize,
        stride: usize,
    ) -> Result<Self, QualityError> {
        let needed = match height {
            0 => 0,
            rows => (rows - 1)
                .checked_mul(stride)
                .and_then(|bytes| bytes.checked_add(width))
                .ok_or(QualityError::ShortPlane)?,
        };
        if stride < width || data.len() < needed {
            return Err(QualityError::ShortPlane);
        }
        Ok(Self {
            data,
            width,
            height,
            stride,
        })
    }

    /// Samples per row.
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Rows.
    #[must_use]
    pub fn height(&self) -> usize {
        self.height
    }

    fn row(&self, y: usize) -> &'a [u8] {
        &self.data[y * self.stride..y * self.stride + self.width]
    }

    fn same_size(&self, other: &Self) -> Result<(), QualityError> {
        if (self.width, self.height) == (other.width, other.height) {
            Ok(())
        } else {
            Err(QualityError::SizeMismatch)
        }
    }

    #[allow(clippy::cast_precision_loss)] // planes are far below 2^52 samples
    fn samples(&self) -> f64 {
        (self.width * self.height) as f64
    }
}

/// Mean squared error between two planes of the same size; 0 for empty
/// planes.
///
/// # Errors
///
/// [`QualityError::SizeMismatch`] when the sizes differ.
pub fn mse(reference: Plane<'_>, distorted: Plane<'_>) -> Result<f64, QualityError> {
    reference.same_size(&distorted)?;
    if reference.width == 0 || reference.height == 0 {
        return Ok(0.0);
    }
    let mut sum = 0_u64;
    for y in 0..reference.height {
        for (&a, &b) in reference.row(y).iter().zip(distorted.row(y)) {
            let difference = u64::from(a.abs_diff(b));
            sum += difference * difference;
        }
    }
    #[allow(clippy::cast_precision_loss)] // exact below 2^53, far above any plane
    let sum = sum as f64;
    Ok(sum / reference.samples())
}

/// PSNR in dB of an 8-bit mean squared error: `10 log10(255² / mse)`,
/// infinity when `mse` is 0.
#[must_use]
pub fn psnr_from_mse(mse: f64) -> f64 {
    if mse <= 0.0 {
        f64::INFINITY
    } else {
        10.0 * (PEAK * PEAK / mse).log10()
    }
}

/// The normalized 11-tap Gaussian of the SSIM window.
fn gaussian() -> [f64; WINDOW] {
    let mut taps = [0.0; WINDOW];
    for (index, tap) in (-5_i32..=5).zip(taps.iter_mut()) {
        let offset = f64::from(index);
        *tap = (-(offset * offset) / (2.0 * SIGMA * SIGMA)).exp();
    }
    let total: f64 = taps.iter().sum();
    for tap in &mut taps {
        *tap /= total;
    }
    taps
}

/// Window sums of one row, filtered horizontally: means of x, y, x², y²
/// and xy for every window position along the row.
#[derive(Clone)]
struct FilteredRow {
    x: Vec<f64>,
    y: Vec<f64>,
    xx: Vec<f64>,
    yy: Vec<f64>,
    xy: Vec<f64>,
}

impl FilteredRow {
    fn new(columns: usize) -> Self {
        Self {
            x: vec![0.0; columns],
            y: vec![0.0; columns],
            xx: vec![0.0; columns],
            yy: vec![0.0; columns],
            xy: vec![0.0; columns],
        }
    }

    fn fill(&mut self, taps: &[f64; WINDOW], reference: &[u8], distorted: &[u8]) {
        for column in 0..self.x.len() {
            let (mut x, mut y, mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for (offset, &tap) in taps.iter().enumerate() {
                let p = f64::from(reference[column + offset]);
                let q = f64::from(distorted[column + offset]);
                x += tap * p;
                y += tap * q;
                xx += tap * p * p;
                yy += tap * q * q;
                xy += tap * p * q;
            }
            self.x[column] = x;
            self.y[column] = y;
            self.xx[column] = xx;
            self.yy[column] = yy;
            self.xy[column] = xy;
        }
    }
}

/// SSIM of one window from its Gaussian-weighted moments.
fn ssim_of_moments(x: f64, y: f64, xx: f64, yy: f64, xy: f64) -> f64 {
    let variance_x = xx - x * x;
    let variance_y = yy - y * y;
    let covariance = xy - x * y;
    ((2.0 * x * y + C1) * (2.0 * covariance + C2))
        / ((x * x + y * y + C1) * (variance_x + variance_y + C2))
}

/// Mean SSIM of two planes of the same size over every 11×11 window
/// inside them (see the module documentation).
///
/// # Errors
///
/// [`QualityError::SizeMismatch`] when the sizes differ,
/// [`QualityError::TooSmallForSsim`] when a side is under 11 samples.
pub fn ssim(reference: Plane<'_>, distorted: Plane<'_>) -> Result<f64, QualityError> {
    reference.same_size(&distorted)?;
    if reference.width < WINDOW || reference.height < WINDOW {
        return Err(QualityError::TooSmallForSsim);
    }
    let taps = gaussian();
    let columns = reference.width - WINDOW + 1;
    // The last 11 rows filtered horizontally, in a ring.
    let mut ring = vec![FilteredRow::new(columns); WINDOW];
    let mut total = 0.0;
    for row in 0..reference.height {
        ring[row % WINDOW].fill(&taps, reference.row(row), distorted.row(row));
        if row + 1 < WINDOW {
            continue;
        }
        let top = row + 1 - WINDOW;
        for column in 0..columns {
            let (mut x, mut y, mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for (offset, &tap) in taps.iter().enumerate() {
                let filtered = &ring[(top + offset) % WINDOW];
                x += tap * filtered.x[column];
                y += tap * filtered.y[column];
                xx += tap * filtered.xx[column];
                yy += tap * filtered.yy[column];
                xy += tap * filtered.xy[column];
            }
            total += ssim_of_moments(x, y, xx, yy, xy);
        }
    }
    #[allow(clippy::cast_precision_loss)] // window counts are far below 2^52
    let windows = (columns * (reference.height - WINDOW + 1)) as f64;
    Ok(total / windows)
}

/// An 8-bit 4:2:0 frame: full-size luma, half-size chroma rounded up.
#[derive(Debug, Clone, Copy)]
pub struct I420Frame<'a> {
    /// Luma.
    pub y: Plane<'a>,
    /// Blue-difference chroma.
    pub u: Plane<'a>,
    /// Red-difference chroma.
    pub v: Plane<'a>,
}

impl<'a> I420Frame<'a> {
    /// A frame over tightly packed planes, Y then U then V, as a Y4M frame
    /// stores them.
    ///
    /// # Errors
    ///
    /// [`QualityError::ShortPlane`] when `data` is shorter than the frame.
    pub fn packed(data: &'a [u8], width: usize, height: usize) -> Result<Self, QualityError> {
        let (chroma_width, chroma_height) = (width.div_ceil(2), height.div_ceil(2));
        let luma = width * height;
        let chroma = chroma_width * chroma_height;
        if data.len() < luma + 2 * chroma {
            return Err(QualityError::ShortPlane);
        }
        Ok(Self {
            y: Plane::new(&data[..luma], width, height, width)?,
            u: Plane::new(
                &data[luma..luma + chroma],
                chroma_width,
                chroma_height,
                chroma_width,
            )?,
            v: Plane::new(
                &data[luma + chroma..luma + 2 * chroma],
                chroma_width,
                chroma_height,
                chroma_width,
            )?,
        })
    }

    fn planes(&self) -> [Plane<'a>; 3] {
        [self.y, self.u, self.v]
    }
}

/// PSNR and SSIM of one frame, per plane (Y, U, V) and over all three.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameScores {
    /// Mean squared error of Y, U and V.
    pub mse: [f64; 3],
    /// SSIM of Y, U and V.
    pub ssim: [f64; 3],
}

impl FrameScores {
    /// PSNR of Y, U and V, in dB.
    #[must_use]
    pub fn psnr(&self) -> [f64; 3] {
        self.mse.map(psnr_from_mse)
    }
}

/// Compare a decoded frame with its reference.
///
/// # Errors
///
/// [`QualityError::SizeMismatch`] or [`QualityError::TooSmallForSsim`].
pub fn compare_i420(
    reference: &I420Frame<'_>,
    distorted: &I420Frame<'_>,
) -> Result<FrameScores, QualityError> {
    let mut scores = FrameScores {
        mse: [0.0; 3],
        ssim: [0.0; 3],
    };
    for (index, (a, b)) in reference
        .planes()
        .into_iter()
        .zip(distorted.planes())
        .enumerate()
    {
        scores.mse[index] = mse(a, b)?;
        scores.ssim[index] = ssim(a, b)?;
    }
    Ok(scores)
}

/// The figures of a sequence of frames, accumulated one frame at a time.
#[derive(Debug, Clone, Default)]
pub struct SequenceScores {
    frames: u32,
    /// Sample counts of Y, U and V, the weights of the "all" figures.
    weights: [f64; 3],
    mse_sum: [f64; 3],
    ssim_sum: [f64; 3],
    psnr_y_min: Option<f64>,
    ssim_y_min: Option<f64>,
}

/// What [`SequenceScores::summary`] reports.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SequenceSummary {
    /// Frames compared.
    pub frames: u32,
    /// PSNR of Y, U and V from their MSE averaged over the frames, in dB.
    pub psnr: [f64; 3],
    /// PSNR of the plane-weighted mean MSE, in dB.
    pub psnr_all: f64,
    /// The lowest per-frame luma PSNR, in dB.
    pub psnr_y_min: f64,
    /// Mean SSIM of Y, U and V over the frames.
    pub ssim: [f64; 3],
    /// Plane-weighted mean SSIM.
    pub ssim_all: f64,
    /// The lowest per-frame luma SSIM.
    pub ssim_y_min: f64,
}

impl SequenceScores {
    /// No frames yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add one frame's figures; `frame` gives the plane sizes.
    pub fn add(&mut self, frame: &I420Frame<'_>, scores: &FrameScores) {
        self.frames += 1;
        for (index, plane) in frame.planes().iter().enumerate() {
            self.weights[index] = plane.samples();
            self.mse_sum[index] += scores.mse[index];
            self.ssim_sum[index] += scores.ssim[index];
        }
        let psnr_y = psnr_from_mse(scores.mse[0]);
        self.psnr_y_min = Some(self.psnr_y_min.map_or(psnr_y, |low| low.min(psnr_y)));
        let ssim_y = scores.ssim[0];
        self.ssim_y_min = Some(self.ssim_y_min.map_or(ssim_y, |low| low.min(ssim_y)));
    }

    /// The sequence's figures; `None` before the first frame.
    #[must_use]
    pub fn summary(&self) -> Option<SequenceSummary> {
        if self.frames == 0 {
            return None;
        }
        let frames = f64::from(self.frames);
        let mse = self.mse_sum.map(|sum| sum / frames);
        let ssim = self.ssim_sum.map(|sum| sum / frames);
        let weight: f64 = self.weights.iter().sum();
        let weighted = |values: [f64; 3]| {
            values
                .iter()
                .zip(self.weights)
                .map(|(value, plane)| value * plane)
                .sum::<f64>()
                / weight
        };
        Some(SequenceSummary {
            frames: self.frames,
            psnr: mse.map(psnr_from_mse),
            psnr_all: psnr_from_mse(weighted(mse)),
            psnr_y_min: self.psnr_y_min?,
            ssim,
            ssim_all: weighted(ssim),
            ssim_y_min: self.ssim_y_min?,
        })
    }
}

/// The stream header of a Y4M file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Y4mHeader {
    /// Luma width.
    pub width: usize,
    /// Luma height.
    pub height: usize,
    /// Frame rate numerator and denominator, `(0, 0)` when unstated.
    pub frame_rate: (u32, u32),
}

impl Y4mHeader {
    /// Bytes of one frame's planes.
    #[must_use]
    pub fn frame_bytes(&self) -> usize {
        self.width * self.height + 2 * self.width.div_ceil(2) * self.height.div_ceil(2)
    }
}

fn y4m_error(reason: impl Into<String>) -> QualityError {
    QualityError::Y4m(reason.into())
}

/// Reads the frames of an 8-bit 4:2:0 Y4M stream.
#[derive(Debug)]
pub struct Y4mReader<R> {
    input: R,
    header: Y4mHeader,
}

impl<R: BufRead> Y4mReader<R> {
    /// Read the stream header.
    ///
    /// # Errors
    ///
    /// [`QualityError::Y4m`] for anything but 8-bit 4:2:0 YUV4MPEG2.
    pub fn new(mut input: R) -> Result<Self, QualityError> {
        let mut line = Vec::new();
        input
            .read_until(b'\n', &mut line)
            .map_err(|error| y4m_error(error.to_string()))?;
        let text = std::str::from_utf8(&line).map_err(|_| y4m_error("header is not text"))?;
        let mut tokens = text.trim_end_matches('\n').split(' ');
        if tokens.next() != Some("YUV4MPEG2") {
            return Err(y4m_error("no YUV4MPEG2 signature"));
        }
        let (mut width, mut height, mut frame_rate) = (None, None, (0, 0));
        for token in tokens {
            let (tag, value) = token.split_at(token.len().min(1));
            match tag {
                "W" => width = value.parse().ok(),
                "H" => height = value.parse().ok(),
                "F" => {
                    let (numerator, denominator) =
                        value.split_once(':').ok_or_else(|| y4m_error("bad F"))?;
                    frame_rate = (
                        numerator.parse().map_err(|_| y4m_error("bad F"))?,
                        denominator.parse().map_err(|_| y4m_error("bad F"))?,
                    );
                }
                "C" if !matches!(value, "420jpeg" | "420paldv" | "420mpeg2" | "420") => {
                    return Err(y4m_error(format!(
                        "colour space C{value} is not 8-bit 4:2:0"
                    )));
                }
                _ => {}
            }
        }
        let header = Y4mHeader {
            width: width.ok_or_else(|| y4m_error("no width"))?,
            height: height.ok_or_else(|| y4m_error("no height"))?,
            frame_rate,
        };
        Ok(Self { input, header })
    }

    /// The stream header.
    #[must_use]
    pub fn header(&self) -> Y4mHeader {
        self.header
    }

    /// Read the next frame's planes into `frame` (resized to
    /// [`Y4mHeader::frame_bytes`]); `false` at the end of the stream.
    ///
    /// # Errors
    ///
    /// [`QualityError::Y4m`] when a frame header is missing or the stream
    /// ends inside a frame.
    pub fn read_frame(&mut self, frame: &mut Vec<u8>) -> Result<bool, QualityError> {
        let mut line = Vec::new();
        let read = self
            .input
            .read_until(b'\n', &mut line)
            .map_err(|error| y4m_error(error.to_string()))?;
        if read == 0 {
            return Ok(false);
        }
        if !line.starts_with(b"FRAME") {
            return Err(y4m_error("no FRAME marker"));
        }
        frame.resize(self.header.frame_bytes(), 0);
        self.input
            .read_exact(frame)
            .map_err(|_| y4m_error("the stream ends inside a frame"))?;
        Ok(true)
    }
}

/// Write a Y4M stream header for 8-bit 4:2:0 frames.
///
/// # Errors
///
/// Any error of `output`.
pub fn write_y4m_header(output: &mut impl Write, header: &Y4mHeader) -> io::Result<()> {
    let (numerator, denominator) = header.frame_rate;
    writeln!(
        output,
        "YUV4MPEG2 W{} H{} F{numerator}:{denominator} Ip A1:1 C420jpeg",
        header.width, header.height
    )
}

/// Write one frame of tightly packed Y, U and V planes.
///
/// # Errors
///
/// Any error of `output`.
pub fn write_y4m_frame(output: &mut impl Write, planes: &[u8]) -> io::Result<()> {
    output.write_all(b"FRAME\n")?;
    output.write_all(planes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(actual: f64, expected: f64, tolerance: f64) -> bool {
        (actual - expected).abs() <= tolerance
    }

    /// A deterministic pseudo-random plane.
    fn noise(width: usize, height: usize, seed: u32) -> Vec<u8> {
        let mut state = seed;
        (0..width * height)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                state.to_be_bytes()[0]
            })
            .collect()
    }

    fn plane(data: &[u8], width: usize, height: usize) -> Plane<'_> {
        Plane::new(data, width, height, width).unwrap()
    }

    #[test]
    fn psnr_of_known_errors() {
        // Every sample off by 5: MSE 25, PSNR 20 log10(255 / 5).
        let a = vec![100_u8; 64 * 48];
        let b = vec![105_u8; 64 * 48];
        let error = mse(plane(&a, 64, 48), plane(&b, 64, 48)).unwrap();
        assert!(close(error, 25.0, 1e-12), "{error}");
        assert!(close(psnr_from_mse(error), 34.151_403_521_958_73, 1e-9));
        // MSE 1 is 20 log10(255).
        assert!(close(psnr_from_mse(1.0), 48.130_803_608_679_1, 1e-9));
        assert_eq!(psnr_from_mse(0.0), f64::INFINITY);
        // One sample in four off by 2: MSE 1.
        let c: Vec<u8> = (0..64 * 48)
            .map(|index| if index % 4 == 0 { 102 } else { 100 })
            .collect();
        assert!(close(
            mse(plane(&a, 64, 48), plane(&c, 64, 48)).unwrap(),
            1.0,
            1e-12
        ));
    }

    #[test]
    fn ssim_of_identical_planes_is_one() {
        let a = noise(40, 30, 7);
        let value = ssim(plane(&a, 40, 30), plane(&a, 40, 30)).unwrap();
        assert!(close(value, 1.0, 1e-12), "{value}");
    }

    #[test]
    fn ssim_of_flat_planes_has_its_closed_form() {
        // No variance: SSIM = (2 a b + C1) / (a² + b² + C1).
        let a = vec![100_u8; 32 * 24];
        let b = vec![110_u8; 32 * 24];
        let value = ssim(plane(&a, 32, 24), plane(&b, 32, 24)).unwrap();
        assert!(close(value, 0.995_476_444_091_506_6, 1e-12), "{value}");
    }

    /// SSIM computed the slow way: every window summed in two dimensions.
    fn ssim_by_brute_force(reference: &[u8], distorted: &[u8], width: usize, height: usize) -> f64 {
        let taps = gaussian();
        let mut total = 0.0;
        let mut windows = 0.0;
        for top in 0..=height - WINDOW {
            for left in 0..=width - WINDOW {
                let (mut x, mut y, mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0, 0.0, 0.0);
                for (row, &row_tap) in taps.iter().enumerate() {
                    for (column, &column_tap) in taps.iter().enumerate() {
                        let weight = row_tap * column_tap;
                        let index = (top + row) * width + left + column;
                        let (p, q) = (f64::from(reference[index]), f64::from(distorted[index]));
                        x += weight * p;
                        y += weight * q;
                        xx += weight * p * p;
                        yy += weight * q * q;
                        xy += weight * p * q;
                    }
                }
                total += ssim_of_moments(x, y, xx, yy, xy);
                windows += 1.0;
            }
        }
        total / windows
    }

    #[test]
    fn ssim_matches_the_two_dimensional_window_sum() {
        let (width, height) = (37, 23);
        let a = noise(width, height, 1);
        // A blurred, shifted and noisy copy.
        let jitter = noise(width, height, 2);
        let b: Vec<u8> = a
            .iter()
            .zip(&jitter)
            .map(|(&value, &noise)| value / 2 + 40 + noise / 8)
            .collect();
        let fast = ssim(plane(&a, width, height), plane(&b, width, height)).unwrap();
        let slow = ssim_by_brute_force(&a, &b, width, height);
        assert!(close(fast, slow, 1e-12), "{fast} against {slow}");
        assert!(fast < 0.9, "{fast}");
    }

    #[test]
    fn the_gaussian_is_normalized_and_symmetric() {
        let taps = gaussian();
        assert!(close(taps.iter().sum(), 1.0, 1e-15));
        for index in 0..WINDOW {
            assert!(close(taps[index], taps[WINDOW - 1 - index], 1e-18));
        }
        // exp(-25 / 4.5) relative to the centre.
        assert!(close(taps[0] / taps[5], (-25.0_f64 / 4.5).exp(), 1e-15));
    }

    #[test]
    fn strides_and_sizes_are_checked() {
        let data = noise(20, 20, 3);
        assert_eq!(
            Plane::new(&data, 20, 21, 20).unwrap_err(),
            QualityError::ShortPlane
        );
        assert_eq!(
            Plane::new(&data, 21, 2, 20).unwrap_err(),
            QualityError::ShortPlane
        );
        // A stride wider than the row: the padding is ignored.
        let padded: Vec<u8> = data
            .chunks(20)
            .flat_map(|row| row[..16].iter().copied().chain([255; 4]))
            .collect();
        let narrow: Vec<u8> = data.chunks(20).flat_map(|row| row[..16].to_vec()).collect();
        let wide = Plane::new(&padded, 16, 20, 20).unwrap();
        let tight = plane(&narrow, 16, 20);
        assert_eq!(mse(wide, tight).unwrap(), 0.0);
        assert!(close(ssim(wide, tight).unwrap(), 1.0, 1e-12));
        assert_eq!(
            mse(plane(&data, 20, 20), plane(&narrow, 16, 20)).unwrap_err(),
            QualityError::SizeMismatch
        );
        assert_eq!(
            ssim(plane(&data, 10, 10), plane(&data, 10, 10)).unwrap_err(),
            QualityError::TooSmallForSsim
        );
    }

    #[test]
    fn sequences_average_mse_before_the_logarithm() {
        // Frame 1 identical, frame 2 off by 2 in luma: the luma PSNR of the
        // sequence comes from the mean MSE (2), not the mean of the PSNRs.
        let (width, height) = (24, 22);
        let bytes = width * height * 3 / 2;
        let reference = vec![120_u8; bytes];
        let mut off = reference.clone();
        for sample in &mut off[..width * height] {
            *sample = 122;
        }
        let reference_frame = I420Frame::packed(&reference, width, height).unwrap();
        let mut sequence = SequenceScores::new();
        assert_eq!(sequence.summary(), None);
        for distorted in [&reference, &off] {
            let frame = I420Frame::packed(distorted, width, height).unwrap();
            let scores = compare_i420(&reference_frame, &frame).unwrap();
            sequence.add(&reference_frame, &scores);
        }
        let summary = sequence.summary().unwrap();
        assert_eq!(summary.frames, 2);
        assert!(close(summary.psnr[0], psnr_from_mse(2.0), 1e-12));
        assert_eq!(summary.psnr[1], f64::INFINITY);
        // Luma is 4 of the 6 sample groups: weighted MSE 2 × 4/6.
        assert!(close(summary.psnr_all, psnr_from_mse(4.0 / 3.0), 1e-12));
        assert!(close(summary.psnr_y_min, psnr_from_mse(4.0), 1e-12));
        assert!(close(summary.ssim[2], 1.0, 1e-12));
        assert!(summary.ssim_y_min < 1.0 && summary.ssim_y_min > 0.99);
    }

    #[test]
    fn y4m_round_trips_frames() {
        let header = Y4mHeader {
            width: 5,
            height: 3,
            frame_rate: (30, 1),
        };
        assert_eq!(header.frame_bytes(), 15 + 2 * 3 * 2);
        let frames = [noise(5, 3, 4), noise(5, 3, 5)].map(|mut luma| {
            luma.extend(noise(3, 4, 6));
            luma
        });
        let mut file = Vec::new();
        write_y4m_header(&mut file, &header).unwrap();
        for frame in &frames {
            write_y4m_frame(&mut file, frame).unwrap();
        }
        let mut reader = Y4mReader::new(file.as_slice()).unwrap();
        assert_eq!(reader.header(), header);
        let mut frame = Vec::new();
        for expected in &frames {
            assert!(reader.read_frame(&mut frame).unwrap());
            assert_eq!(&frame, expected);
        }
        assert!(!reader.read_frame(&mut frame).unwrap());
    }

    #[test]
    fn y4m_refuses_other_formats_and_short_frames() {
        assert!(Y4mReader::new(&b"RIFF"[..]).is_err());
        let high = b"YUV4MPEG2 W4 H4 F30:1 C420p10\n";
        assert!(matches!(
            Y4mReader::new(&high[..]),
            Err(QualityError::Y4m(reason)) if reason.contains("420p10")
        ));
        let short = b"YUV4MPEG2 W4 H4 F30:1\nFRAME\n0123";
        let mut reader = Y4mReader::new(&short[..]).unwrap();
        assert!(reader.read_frame(&mut Vec::new()).is_err());
    }
}
