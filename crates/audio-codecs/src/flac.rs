//! A FLAC encoder in Rust (RFC 9639), behind the audio encoder port.
//!
//! [`FlacEncoder`] writes a fixed-blocksize stream of 16-bit or 24-bit
//! samples ([`FlacDepth`]; the port's config carries no bit depth, so the
//! registry offers one backend per depth). Each channel of a frame is a
//! constant, verbatim, fixed-predictor (orders 0 to 4) or linear
//! predictor (LPC) subframe, the cheapest by an estimate of its size;
//! residuals are Rice coded with partitions; common low zero bits are
//! stripped ("wasted bits"); a stereo frame picks the cheapest of
//! left/right, left/side, right/side and mid/side.
//!
//! LPC subframes follow the reference encoder's method: the block under
//! a Tukey (0.5) window, its autocorrelation, the Levinson-Durbin
//! recursion up to order [`MAX_LPC_ORDER`], the order whose prediction
//! error promises the fewest bits (and the highest order) tried for real,
//! coefficients quantized to a precision that grows with the block size
//! with the rounding error carried from one coefficient to the next. The
//! stream stays within the format's streamable subset at 48 kHz: order
//! 12 at most, precision 15 bits at most, a non-negative shift, Rice
//! partition order 8 at most, residuals within 32 bits.
//!
//! [`decode`] reads the frames back: the unit tests decode everything
//! the encoder writes with it, and FFmpeg checks both (`tests/`).
//!
//! One packet is one frame: header with CRC-8, subframes, CRC-16. The
//! codec configuration record ([`AudioEncoder::codec_config`]) is the
//! `fLaC` marker followed by the STREAMINFO block (the only, and so the
//! last, metadata block), so `codec_config` followed by every packet is a
//! `.flac` file. Before [`AudioEncoder::flush`] the frame sizes and the
//! sample count in it are 0 ("unknown"); after it they are filled in. The
//! MD5 signature of the audio is not computed: all zeros, which RFC 9639
//! defines as "not computed".
//!
//! FLAC has no delay: each packet is stamped with the time of its first
//! sample, counted from the first input sample through a [`PcmTimeline`]
//! (gaps become silence, overlaps are dropped).

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket, EncoderError, PacketFraming,
};
use openrecord_media_core::{AudioFrame, Timestamp};

use crate::pcm::{PcmError, PcmTimeline, I24};

pub mod decode;

/// Samples per channel in each frame but the last.
pub const FLAC_BLOCK_SAMPLES: u32 = 4096;

/// Highest sample rate the encoder takes, in hertz (the highest a frame
/// header can carry on its own, in tens of hertz).
pub const FLAC_MAX_SAMPLE_RATE: u32 = 655_350;

/// Backend identifier of 16-bit FLAC.
pub const FLAC_S16_BACKEND: &str = "software.flac.s16";
/// Backend identifier of 24-bit FLAC.
pub const FLAC_S24_BACKEND: &str = "software.flac.s24";

/// Highest fixed-predictor order.
const MAX_FIXED_ORDER: usize = 4;
/// Highest LPC order: the streamable subset's limit up to 48 kHz.
pub const MAX_LPC_ORDER: usize = 12;
/// Highest LPC coefficient precision, in bits (a 4-bit field stores the
/// precision minus one; 16 is reserved).
const MAX_LPC_PRECISION: u32 = 15;
/// Highest LPC shift: the 5-bit field is signed and a negative shift is
/// not allowed.
const MAX_LPC_SHIFT: i32 = 15;
/// Highest Rice partition order tried.
const MAX_PARTITION_ORDER: u32 = 8;
/// Highest Rice parameter with 4-bit parameters (15 is the escape code).
const MAX_RICE_4: u32 = 14;
/// Highest Rice parameter with 5-bit parameters (31 is the escape code).
const MAX_RICE_5: u32 = 30;

/// Bits per sample of a FLAC stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlacDepth {
    /// 16 bits a sample.
    S16,
    /// 24 bits a sample.
    S24,
}

impl FlacDepth {
    /// Every depth, in the order the registry lists them.
    pub const ALL: [Self; 2] = [Self::S16, Self::S24];

    /// Bits per sample.
    #[must_use]
    pub const fn bits(self) -> u32 {
        match self {
            Self::S16 => 16,
            Self::S24 => 24,
        }
    }

    /// Identifier of the registry backend that writes this depth.
    #[must_use]
    pub const fn backend_id(self) -> &'static str {
        match self {
            Self::S16 => FLAC_S16_BACKEND,
            Self::S24 => FLAC_S24_BACKEND,
        }
    }

    /// The depth of a registry backend identifier.
    #[must_use]
    pub fn from_backend_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|depth| depth.backend_id() == id)
    }
}

/// Check `config` against what [`FlacEncoder`] takes: FLAC, 1 to 8
/// channels, 1 Hz to [`FLAC_MAX_SAMPLE_RATE`]. The bitrate is ignored.
pub fn validate_flac(config: &AudioEncoderConfig) -> Result<(), EncoderError> {
    let refuse = |reason: String| Err(EncoderError::UnsupportedConfig(reason));
    if config.codec != AudioCodec::Flac {
        return refuse(format!(
            "the FLAC encoder writes FLAC only, not {:?}",
            config.codec
        ));
    }
    if !(1..=8).contains(&config.channels) {
        return refuse(format!(
            "FLAC takes 1 to 8 channels, not {}",
            config.channels
        ));
    }
    if !(1..=FLAC_MAX_SAMPLE_RATE).contains(&config.sample_rate) {
        return refuse(format!(
            "FLAC takes 1 to {FLAC_MAX_SAMPLE_RATE} Hz, not {}",
            config.sample_rate
        ));
    }
    Ok(())
}

/// The STREAMINFO metadata block of a FLAC stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamInfo {
    /// Smallest block size, in samples per channel, the last block aside.
    pub min_block_size: u16,
    /// Largest block size, in samples per channel.
    pub max_block_size: u16,
    /// Smallest frame, in bytes; 0 when unknown.
    pub min_frame_size: u32,
    /// Largest frame, in bytes; 0 when unknown.
    pub max_frame_size: u32,
    /// Sample rate in hertz.
    pub sample_rate: u32,
    /// Channel count, 1 to 8.
    pub channels: u8,
    /// Bits per sample.
    pub bits_per_sample: u8,
    /// Samples per channel in the stream; 0 when unknown.
    pub total_samples: u64,
    /// MD5 signature of the unencoded audio; all zeros when not computed.
    pub md5: [u8; 16],
}

impl StreamInfo {
    /// The 34-byte body of the block.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; 34] {
        let mut out = [0_u8; 34];
        out[0..2].copy_from_slice(&self.min_block_size.to_be_bytes());
        out[2..4].copy_from_slice(&self.max_block_size.to_be_bytes());
        out[4..7].copy_from_slice(&self.min_frame_size.to_be_bytes()[1..]);
        out[7..10].copy_from_slice(&self.max_frame_size.to_be_bytes()[1..]);
        let packed = (u64::from(self.sample_rate & 0xF_FFFF) << 44)
            | (u64::from(self.channels.saturating_sub(1) & 0x7) << 41)
            | (u64::from(self.bits_per_sample.saturating_sub(1) & 0x1F) << 36)
            | (self.total_samples & 0xF_FFFF_FFFF);
        out[10..18].copy_from_slice(&packed.to_be_bytes());
        out[18..34].copy_from_slice(&self.md5);
        out
    }

    /// The start of a `.flac` file: the `fLaC` marker and this block as
    /// the last metadata block.
    #[must_use]
    pub fn to_flac_header(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(42);
        out.extend_from_slice(b"fLaC");
        // Last-metadata-block flag, block type 0 (STREAMINFO), length 34.
        out.extend_from_slice(&[0x80, 0, 0, 34]);
        out.extend_from_slice(&self.to_bytes());
        out
    }
}

/// A FLAC encoder session.
#[derive(Debug)]
pub struct FlacEncoder {
    config: AudioEncoderConfig,
    depth: FlacDepth,
    block: usize,
    timeline: PcmTimeline,
    s16: Vec<i16>,
    s24: Vec<I24>,
    /// Interleaved samples not yet encoded.
    samples: Vec<i32>,
    work: Work,
    frames: u64,
    total_samples: u64,
    min_frame: u32,
    max_frame: u32,
    pending: Vec<EncodedPacket>,
    flushed: bool,
}

impl FlacEncoder {
    /// Open an encoder writing `depth`-bit samples in blocks of
    /// [`FLAC_BLOCK_SAMPLES`].
    pub fn open(config: AudioEncoderConfig, depth: FlacDepth) -> Result<Self, EncoderError> {
        Self::open_with_block_size(config, depth, FLAC_BLOCK_SAMPLES)
    }

    /// Open an encoder with blocks of `block_samples` samples per channel
    /// (16 to 65535).
    pub fn open_with_block_size(
        config: AudioEncoderConfig,
        depth: FlacDepth,
        block_samples: u32,
    ) -> Result<Self, EncoderError> {
        validate_flac(&config)?;
        if !(16..=65_535).contains(&block_samples) {
            return Err(EncoderError::UnsupportedConfig(format!(
                "FLAC blocks hold 16 to 65535 samples, not {block_samples}"
            )));
        }
        Ok(Self {
            config,
            depth,
            block: block_samples as usize,
            timeline: PcmTimeline::new(config.sample_rate, config.channels),
            s16: Vec::new(),
            s24: Vec::new(),
            samples: Vec::new(),
            work: Work::default(),
            frames: 0,
            total_samples: 0,
            min_frame: 0,
            max_frame: 0,
            pending: Vec::new(),
            flushed: false,
        })
    }

    /// Bits per sample of the stream.
    #[must_use]
    pub fn depth(&self) -> FlacDepth {
        self.depth
    }

    /// Samples clipped to the integer range, or not numbers, so far.
    #[must_use]
    pub fn clipped_samples(&self) -> u64 {
        self.timeline.clipped_samples()
    }

    /// The STREAMINFO of the stream: frame sizes and sample count are 0
    /// (unknown) until the encoder is flushed.
    #[must_use]
    pub fn stream_info(&self) -> StreamInfo {
        let block = u16::try_from(self.block).unwrap_or(u16::MAX);
        let (min_frame_size, max_frame_size, total_samples) = if self.flushed {
            (self.min_frame, self.max_frame, self.total_samples)
        } else {
            (0, 0, 0)
        };
        StreamInfo {
            min_block_size: block,
            max_block_size: block,
            min_frame_size,
            max_frame_size,
            sample_rate: self.config.sample_rate,
            channels: self.config.channels,
            // 16 or 24.
            #[allow(clippy::cast_possible_truncation)]
            bits_per_sample: self.depth.bits() as u8,
            total_samples,
            md5: [0; 16],
        }
    }

    /// Encode the first `len` buffered samples (every channel counted) as
    /// one frame.
    fn encode(&mut self, len: usize) {
        let channels = usize::from(self.config.channels);
        let data = encode_frame(
            &self.samples[..len],
            channels,
            self.depth.bits(),
            self.config.sample_rate,
            self.frames,
            &mut self.work,
        );
        let start = self.timeline.start().unwrap_or(0);
        let block = i64::try_from(self.block).unwrap_or(i64::MAX);
        let index = i64::try_from(self.frames).unwrap_or(i64::MAX);
        let at = Timestamp::new(start + index * block, self.config.sample_rate);
        let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        self.min_frame = if self.frames == 0 {
            size
        } else {
            self.min_frame.min(size)
        };
        self.max_frame = self.max_frame.max(size);
        self.frames += 1;
        self.total_samples += (len / channels) as u64;
        self.samples.drain(..len);
        self.pending.push(EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::from(data),
            pts: at,
            dts: at,
            is_keyframe: true,
        });
    }
}

impl AudioEncoder for FlacEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InvalidFrame("encoder already flushed".into()));
        }
        let invalid = |e: PcmError| EncoderError::InvalidFrame(e.to_string());
        match self.depth {
            FlacDepth::S16 => {
                self.s16.clear();
                self.timeline
                    .push_samples(frame, &mut self.s16)
                    .map_err(invalid)?;
                self.samples.extend(self.s16.iter().map(|&s| i32::from(s)));
            }
            FlacDepth::S24 => {
                self.s24.clear();
                self.timeline
                    .push_samples(frame, &mut self.s24)
                    .map_err(invalid)?;
                self.samples.extend(self.s24.iter().map(|s| s.0));
            }
        }
        let frame_len = self.block * usize::from(self.config.channels);
        while self.samples.len() >= frame_len {
            self.encode(frame_len);
        }
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        if !self.flushed {
            if !self.samples.is_empty() {
                self.encode(self.samples.len());
            }
            self.flushed = true;
            let clipped = self.timeline.clipped_samples();
            let silence = self.timeline.silence_inserted();
            let dropped = self.timeline.overlap_dropped();
            if clipped + silence + dropped > 0 {
                tracing::info!(clipped, silence, dropped, "FLAC input adjustments");
            }
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from(self.stream_info().to_flac_header()))
    }
}

// ---------------------------------------------------------------------------
// Bitstream
// ---------------------------------------------------------------------------

/// Writes bits most significant first.
#[derive(Debug, Default)]
struct BitWriter {
    bytes: Vec<u8>,
    /// Pending bits, in the low `pending` bits.
    acc: u64,
    pending: u32,
}

impl BitWriter {
    /// Write the low `bits` bits of `value` (at most 32).
    fn put(&mut self, value: u64, bits: u32) {
        debug_assert!(bits <= 32);
        if bits == 0 {
            return;
        }
        self.acc = (self.acc << bits) | (value & ((1_u64 << bits) - 1));
        self.pending += bits;
        while self.pending >= 8 {
            self.pending -= 8;
            // The low 8 bits after the shift: truncation intended.
            #[allow(clippy::cast_possible_truncation)]
            self.bytes.push((self.acc >> self.pending) as u8);
        }
        self.acc &= (1_u64 << self.pending) - 1;
    }

    /// Write `value` as a `bits`-bit two's complement number.
    fn put_signed(&mut self, value: i64, bits: u32) {
        // Two's complement bits of the value; `put` keeps the low ones.
        #[allow(clippy::cast_sign_loss)]
        self.put(value as u64, bits);
    }

    /// Write `zeros` zero bits and a one.
    fn put_unary(&mut self, mut zeros: u64) {
        while zeros >= 32 {
            self.put(0, 32);
            zeros -= 32;
        }
        // Below 32 here.
        #[allow(clippy::cast_possible_truncation)]
        self.put(1, zeros as u32 + 1);
    }

    /// Pad with zero bits to a byte boundary.
    fn align(&mut self) {
        if self.pending > 0 {
            self.put(0, 8 - self.pending);
        }
    }
}

/// CRC-8 of a frame header: polynomial x^8 + x^2 + x + 1, initial 0.
fn crc8(bytes: &[u8]) -> u8 {
    let mut crc = 0_u8;
    for &byte in bytes {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Table of the CRC-16 of a frame: polynomial x^16 + x^15 + x^2 + 1.
const CRC16_TABLE: [u16; 256] = {
    let mut table = [0_u16; 256];
    let mut index = 0;
    while index < 256 {
        // `index` is below 256.
        #[allow(clippy::cast_possible_truncation)]
        let mut crc = (index as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
            bit += 1;
        }
        table[index] = crc;
        index += 1;
    }
    table
};

/// CRC-16 of a frame, initial 0.
// `crc >> 8` fits in a byte.
#[allow(clippy::cast_possible_truncation)]
fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0_u16, |crc, &byte| {
        (crc << 8) ^ CRC16_TABLE[usize::from((crc >> 8) as u8 ^ byte)]
    })
}

// ---------------------------------------------------------------------------
// Frames
// ---------------------------------------------------------------------------

/// Buffers reused from frame to frame.
#[derive(Debug, Default)]
struct Work {
    channels: Vec<Vec<i32>>,
    shifted: Vec<i32>,
    residual: Vec<i64>,
    sums: Vec<u64>,
    lpc: LpcWork,
}

/// Buffers of the LPC analysis.
#[derive(Debug, Default)]
struct LpcWork {
    /// The Tukey window of the last block size, and that size.
    window: Vec<f64>,
    window_len: usize,
    windowed: Vec<f64>,
}

/// The 4-bit block size code of a frame header and the bits that follow
/// the coded number (value, width).
fn block_size_code(samples: usize) -> (u64, Option<(u64, u32)>) {
    let n = samples as u64;
    match samples {
        192 => (1, None),
        576 | 1152 | 2304 | 4608 => (2 + u64::from((samples / 576).trailing_zeros()), None),
        256 | 512 | 1024 | 2048 | 4096 | 8192 | 16_384 | 32_768 => {
            (8 + u64::from((samples / 256).trailing_zeros()), None)
        }
        1..=256 => (6, Some((n - 1, 8))),
        _ => (7, Some((n - 1, 16))),
    }
}

/// The 4-bit sample rate code of a frame header and the bits that follow
/// the block size (value, width).
fn sample_rate_code(rate: u32) -> (u64, Option<(u64, u32)>) {
    let code = match rate {
        88_200 => 1,
        176_400 => 2,
        192_000 => 3,
        8_000 => 4,
        16_000 => 5,
        22_050 => 6,
        24_000 => 7,
        32_000 => 8,
        44_100 => 9,
        48_000 => 10,
        96_000 => 11,
        _ if rate.is_multiple_of(1000) && rate / 1000 <= 255 => {
            return (12, Some((u64::from(rate / 1000), 8)))
        }
        _ if rate <= 65_535 => return (13, Some((u64::from(rate), 16))),
        _ if rate.is_multiple_of(10) && rate / 10 <= 65_535 => {
            return (14, Some((u64::from(rate / 10), 16)))
        }
        // Taken from STREAMINFO.
        _ => 0,
    };
    (code, None)
}

/// The 3-bit sample size code of a frame header.
fn sample_size_code(bits: u32) -> u64 {
    match bits {
        8 => 1,
        12 => 2,
        16 => 4,
        20 => 5,
        24 => 6,
        32 => 7,
        _ => 0,
    }
}

/// Write `value` (at most 36 bits) in the UTF-8-like coding of frame and
/// sample numbers.
fn put_coded_number(w: &mut BitWriter, value: u64) {
    if value < 0x80 {
        w.put(value, 8);
        return;
    }
    // Continuation bytes carry 6 bits each; the first byte carries
    // 6 - extra bits after its length prefix.
    let mut extra = 1_u32;
    while extra < 6 && value >= 1_u64 << (6 * extra + (6 - extra)) {
        extra += 1;
    }
    let prefix = (0xFF_u64 << (7 - extra)) & 0xFF;
    w.put(prefix | (value >> (6 * extra)), 8);
    for index in (0..extra).rev() {
        w.put(0x80 | ((value >> (6 * index)) & 0x3F), 8);
    }
}

/// Encode one frame of `samples` (interleaved, each within `bits` bits)
/// as frame number `frame_number` of a fixed-blocksize stream.
fn encode_frame(
    samples: &[i32],
    channels: usize,
    bits: u32,
    sample_rate: u32,
    frame_number: u64,
    work: &mut Work,
) -> Vec<u8> {
    let n = samples.len() / channels;
    let mut data = std::mem::take(&mut work.channels);
    data.resize_with(channels, Vec::new);
    for (channel, out) in data.iter_mut().enumerate() {
        out.clear();
        out.extend(samples.iter().skip(channel).step_by(channels));
    }

    // Stereo decorrelation: the cheapest pair of left, right, side, mid.
    let mut assignment = (channels - 1) as u64;
    let mut side = Vec::new();
    let mut mid = Vec::new();
    let mut stereo_plans = None;
    if channels == 2 && n > 0 {
        side.extend(data[0].iter().zip(&data[1]).map(|(l, r)| l - r));
        mid.extend(data[0].iter().zip(&data[1]).map(|(l, r)| (l + r) >> 1));
        let left = plan_subframe(&data[0], bits, work);
        let right = plan_subframe(&data[1], bits, work);
        let side_plan = plan_subframe(&side, bits + 1, work);
        let mid_plan = plan_subframe(&mid, bits, work);
        assignment = [
            (left.cost + right.cost, 1),
            (left.cost + side_plan.cost, 8),
            (side_plan.cost + right.cost, 9),
            (mid_plan.cost + side_plan.cost, 10),
        ]
        .into_iter()
        .min_by_key(|&(cost, _)| cost)
        .map_or(1, |(_, code)| code);
        stereo_plans = Some(match assignment {
            8 => [left, side_plan],
            9 => [side_plan, right],
            10 => [mid_plan, side_plan],
            _ => [left, right],
        });
    }

    let mut w = BitWriter::default();
    w.bytes.reserve(samples.len() * 3 + 32);
    // Sync code, reserved bit, fixed-blocksize strategy.
    w.put(0xFFF8, 16);
    let (block_code, block_extra) = block_size_code(n);
    let (rate_code, rate_extra) = sample_rate_code(sample_rate);
    w.put(block_code, 4);
    w.put(rate_code, 4);
    w.put(assignment, 4);
    w.put(sample_size_code(bits), 3);
    w.put(0, 1);
    put_coded_number(&mut w, frame_number);
    for (value, width) in block_extra.into_iter().chain(rate_extra) {
        w.put(value, width);
    }
    let crc = crc8(&w.bytes);
    w.put(u64::from(crc), 8);

    let subframes: Vec<(&[i32], u32)> = match assignment {
        8 => vec![(&data[0], bits), (&side, bits + 1)],
        9 => vec![(&side, bits + 1), (&data[1], bits)],
        10 => vec![(&mid, bits), (&side, bits + 1)],
        _ => data.iter().map(|channel| (&channel[..], bits)).collect(),
    };
    match stereo_plans {
        Some(plans) => {
            for ((channel, channel_bits), plan) in subframes.into_iter().zip(plans) {
                write_subframe(&mut w, channel, channel_bits, plan, work);
            }
        }
        None => {
            for (channel, channel_bits) in subframes {
                let plan = plan_subframe(channel, channel_bits, work);
                write_subframe(&mut w, channel, channel_bits, plan, work);
            }
        }
    }
    work.channels = data;
    w.align();
    let crc = crc16(&w.bytes);
    w.put(u64::from(crc), 16);
    w.bytes
}

// ---------------------------------------------------------------------------
// Subframes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    Constant,
    Verbatim,
    Fixed {
        order: usize,
        partition_order: u32,
        params: Vec<u32>,
        wide: bool,
    },
    Lpc {
        precision: u32,
        shift: i32,
        coefficients: Vec<i32>,
        partition_order: u32,
        params: Vec<u32>,
        wide: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Subframe {
    /// Estimated size in bits (never below the real size).
    cost: u64,
    /// Wasted bits: low bits zero in every sample.
    shift: u32,
    kind: Kind,
}

fn zigzag(value: i64) -> u64 {
    // Non-negative by construction.
    #[allow(clippy::cast_sign_loss)]
    let folded = ((value << 1) ^ (value >> 63)) as u64;
    folded
}

/// Residual of the fixed predictor of `order` over `samples`.
fn fixed_residual(samples: &[i32], order: usize, out: &mut Vec<i64>) {
    out.clear();
    out.extend((order..samples.len()).map(|i| {
        let x = |back: usize| i64::from(samples[i - back]);
        match order {
            0 => x(0),
            1 => x(0) - x(1),
            2 => x(0) - 2 * x(1) + x(2),
            3 => x(0) - 3 * x(1) + 3 * x(2) - x(3),
            _ => x(0) - 4 * x(1) + 6 * x(2) - 4 * x(3) + x(4),
        }
    }));
}

/// Best Rice parameter (up to `max`) for `count` values summing to `sum`
/// and its estimated cost in bits, never below the real one.
fn rice_parameter(count: u64, sum: u64, max: u32) -> (u32, u64) {
    (0..=max)
        .map(|k| (k, count * u64::from(k + 1) + (sum >> k)))
        .min_by_key(|&(_, cost)| cost)
        .unwrap_or((0, u64::MAX))
}

/// Best partitioning of `residual` (of a block of `n` samples, after
/// `order` warm-up samples): (cost in bits, partition order, parameters,
/// 5-bit parameters).
fn plan_residual(
    residual: &[i64],
    n: usize,
    order: usize,
    sums: &mut Vec<u64>,
) -> (u64, u32, Vec<u32>, bool) {
    let mut max_order = 0;
    while max_order < MAX_PARTITION_ORDER
        && n.is_multiple_of(1 << (max_order + 1))
        && (n >> (max_order + 1)) > order
    {
        max_order += 1;
    }
    let size = n >> max_order;
    sums.clear();
    sums.resize(1 << max_order, 0);
    for (index, &value) in residual.iter().enumerate() {
        sums[(index + order) / size] += zigzag(value);
    }
    let mut best: Option<(u64, u32, Vec<u32>, bool)> = None;
    let mut partition_order = max_order;
    loop {
        let partitions = 1_usize << partition_order;
        let size = n >> partition_order;
        let mut params = Vec::with_capacity(partitions);
        let mut cost = 2 + 4;
        let mut wide = false;
        for (index, &sum) in sums.iter().take(partitions).enumerate() {
            let count = (size - if index == 0 { order } else { 0 }) as u64;
            let (k, bits) = rice_parameter(count, sum, MAX_RICE_5);
            wide |= k > MAX_RICE_4;
            params.push(k);
            cost += bits;
        }
        cost += partitions as u64 * if wide { 5 } else { 4 };
        if best.as_ref().is_none_or(|b| cost < b.0) {
            best = Some((cost, partition_order, params, wide));
        }
        if partition_order == 0 {
            break;
        }
        // Merge neighbours for the next coarser order.
        for index in 0..partitions / 2 {
            sums[index] = sums[2 * index] + sums[2 * index + 1];
        }
        partition_order -= 1;
    }
    best.unwrap_or((u64::MAX, 0, Vec::new(), false))
}

/// The cheapest subframe for `samples` at `bits` bits.
fn plan_subframe(samples: &[i32], bits: u32, work: &mut Work) -> Subframe {
    let n = samples.len();
    let header = 8;
    if samples.iter().all(|&s| s == samples[0]) {
        return Subframe {
            cost: header + u64::from(bits),
            shift: 0,
            kind: Kind::Constant,
        };
    }
    let shift = samples.iter().fold(0, |acc, &s| acc | s).trailing_zeros();
    let samples = if shift > 0 {
        work.shifted.clear();
        work.shifted.extend(samples.iter().map(|&s| s >> shift));
        &work.shifted[..]
    } else {
        samples
    };
    let bits = bits - shift;
    let header = header + u64::from(shift);
    let mut best = Subframe {
        cost: header + n as u64 * u64::from(bits),
        shift,
        kind: Kind::Verbatim,
    };
    for order in 0..=MAX_FIXED_ORDER.min(n - 1) {
        fixed_residual(samples, order, &mut work.residual);
        let (cost, partition_order, params, wide) =
            plan_residual(&work.residual, n, order, &mut work.sums);
        let cost = header + order as u64 * u64::from(bits) + cost;
        if cost < best.cost {
            best = Subframe {
                cost,
                shift,
                kind: Kind::Fixed {
                    order,
                    partition_order,
                    params,
                    wide,
                },
            };
        }
    }
    for (precision, shift, coefficients) in lpc_candidates(samples, bits, &mut work.lpc) {
        let order = coefficients.len();
        if !lpc_residual(samples, &coefficients, shift, &mut work.residual) {
            continue;
        }
        let (cost, partition_order, params, wide) =
            plan_residual(&work.residual, n, order, &mut work.sums);
        let cost = header + order as u64 * u64::from(bits + precision) + 4 + 5 + cost;
        if cost < best.cost {
            best = Subframe {
                cost,
                shift: best.shift,
                kind: Kind::Lpc {
                    precision,
                    shift,
                    coefficients,
                    partition_order,
                    params,
                    wide,
                },
            };
        }
    }
    best
}

/// Coefficient precision for a block of `n` samples, as the reference
/// encoder chooses it: more bits for longer blocks.
fn lpc_precision(n: usize) -> u32 {
    match n {
        0..=192 => 7,
        193..=384 => 8,
        385..=576 => 9,
        577..=1152 => 10,
        1153..=2304 => 11,
        2305..=4608 => 12,
        _ => 13,
    }
    .min(MAX_LPC_PRECISION)
}

/// The Tukey window with half of the block tapered (a cosine over a
/// quarter at each end), as the reference encoder's default.
fn tukey_window(n: usize, out: &mut Vec<f64>) {
    out.clear();
    out.resize(n, 1.0);
    let taper = n / 4;
    if taper < 2 {
        return;
    }
    #[allow(clippy::cast_precision_loss)]
    let span = (taper - 1) as f64;
    for i in 0..taper {
        #[allow(clippy::cast_precision_loss)]
        let w = 0.5 - 0.5 * (std::f64::consts::PI * i as f64 / span).cos();
        out[i] = w;
        out[n - 1 - i] = w;
    }
}

/// LPC coefficients worth trying on `samples` (`bits` bits each): for
/// the order whose Levinson-Durbin prediction error promises the fewest
/// bits, and for the highest order, each as (precision, shift, quantized
/// coefficients). Empty for blocks too short or signals that predict
/// nothing.
fn lpc_candidates(samples: &[i32], bits: u32, work: &mut LpcWork) -> Vec<(u32, i32, Vec<i32>)> {
    let n = samples.len();
    let max_order = MAX_LPC_ORDER.min(n / 2);
    if max_order == 0 {
        return Vec::new();
    }
    if work.window_len != n {
        tukey_window(n, &mut work.window);
        work.window_len = n;
    }
    work.windowed.clear();
    work.windowed.extend(
        samples
            .iter()
            .zip(&work.window)
            .map(|(&s, &w)| f64::from(s) * w),
    );
    let x = &work.windowed;
    let mut autoc = [0.0_f64; MAX_LPC_ORDER + 1];
    for (lag, value) in autoc.iter_mut().enumerate().take(max_order + 1) {
        *value = x[lag..].iter().zip(x).map(|(a, b)| a * b).sum();
    }
    if autoc[0] <= 0.0 {
        return Vec::new();
    }

    // Levinson-Durbin: predictor of each order, x[i] ~ sum a[j] x[i-1-j].
    let mut predictors: Vec<Vec<f64>> = Vec::with_capacity(max_order);
    let mut errors = Vec::with_capacity(max_order);
    let mut a: Vec<f64> = Vec::with_capacity(max_order);
    let mut error = autoc[0];
    for i in 0..max_order {
        let mut acc = autoc[i + 1];
        for (j, &coefficient) in a.iter().enumerate() {
            acc -= coefficient * autoc[i - j];
        }
        let k = acc / error;
        let previous = a.clone();
        for (j, coefficient) in a.iter_mut().enumerate() {
            *coefficient -= k * previous[i - 1 - j];
        }
        a.push(k);
        error *= 1.0 - k * k;
        if !error.is_finite() || error <= 0.0 {
            // The signal is predicted exactly from here on: keep the
            // orders found so far and this one.
            predictors.push(a.clone());
            errors.push(0.0);
            break;
        }
        predictors.push(a.clone());
        errors.push(error);
    }

    // Expected bits of each order: residual bits from its error, plus
    // the warm-up samples and coefficients.
    let precision = lpc_precision(n);
    #[allow(clippy::cast_precision_loss)]
    let scale = 0.5 / n as f64;
    let estimate = |order: usize, error: f64| -> f64 {
        let per_sample = if error > 0.0 {
            (0.5 * (error * scale).log2()).max(0.0)
        } else {
            0.0
        };
        #[allow(clippy::cast_precision_loss)]
        let total = per_sample * (n - order) as f64 + order as f64 * f64::from(bits + precision);
        total
    };
    let best = errors
        .iter()
        .enumerate()
        .map(|(index, &error)| (index, estimate(index + 1, error)))
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map_or(0, |(index, _)| index);
    let mut orders = vec![best];
    if predictors.len() - 1 != best {
        orders.push(predictors.len() - 1);
    }
    orders
        .into_iter()
        .filter_map(|index| {
            let (shift, coefficients) = quantize_lpc(&predictors[index], precision)?;
            Some((precision, shift, coefficients))
        })
        .collect()
}

/// Quantize `coefficients` to `precision`-bit integers and a shift, as
/// the reference encoder does: the largest coefficient sets the shift,
/// each rounding error is carried into the next coefficient. `None` when
/// the coefficients are too large for a non-negative shift, or all
/// round to zero.
fn quantize_lpc(coefficients: &[f64], precision: u32) -> Option<(i32, Vec<i32>)> {
    let cmax = coefficients.iter().fold(0.0_f64, |m, c| m.max(c.abs()));
    if !cmax.is_finite() || cmax <= 0.0 {
        return None;
    }
    // Exponent e with cmax = m * 2^e, m in [0.5, 1).
    // A finite f64's binary exponent fits in an i32.
    #[allow(clippy::cast_possible_truncation)]
    let exponent = cmax.log2().floor() as i32 + 1;
    // Precision is at most 15.
    #[allow(clippy::cast_possible_wrap)]
    let shift = (precision as i32 - 1 - exponent).min(MAX_LPC_SHIFT);
    if shift < 0 {
        return None;
    }
    let qmax = (1_i32 << (precision - 1)) - 1;
    let qmin = -(1_i32 << (precision - 1));
    let scale = f64::from(1_i32 << shift);
    let mut carried = 0.0;
    let mut out = Vec::with_capacity(coefficients.len());
    for &coefficient in coefficients {
        carried += coefficient * scale;
        // Within qmin..=qmax once clamped.
        #[allow(clippy::cast_possible_truncation)]
        let q = (carried.round() as i64).clamp(i64::from(qmin), i64::from(qmax)) as i32;
        carried -= f64::from(q);
        out.push(q);
    }
    if out.iter().all(|&q| q == 0) {
        return None;
    }
    Some((shift, out))
}

/// Residual of the quantized linear predictor `coefficients` with
/// `shift` over `samples`, into `out`. False when a residual does not
/// fit in 32 bits, which the format does not allow.
fn lpc_residual(samples: &[i32], coefficients: &[i32], shift: i32, out: &mut Vec<i64>) -> bool {
    let order = coefficients.len();
    out.clear();
    for i in order..samples.len() {
        let mut sum = 0_i64;
        for (j, &c) in coefficients.iter().enumerate() {
            sum += i64::from(c) * i64::from(samples[i - 1 - j]);
        }
        let residual = i64::from(samples[i]) - (sum >> shift);
        if residual.unsigned_abs() > i32::MAX as u64 {
            return false;
        }
        out.push(residual);
    }
    true
}

/// Write the subframe of `samples` at `bits` bits as `plan` says.
fn write_subframe(w: &mut BitWriter, samples: &[i32], bits: u32, plan: Subframe, work: &mut Work) {
    let shifted;
    let samples = if plan.shift > 0 {
        shifted = samples.iter().map(|&s| s >> plan.shift).collect::<Vec<_>>();
        &shifted[..]
    } else {
        samples
    };
    let bits = bits - plan.shift;
    let type_code = match &plan.kind {
        Kind::Constant => 0,
        Kind::Verbatim => 1,
        Kind::Fixed { order, .. } => 8 + *order as u64,
        Kind::Lpc { coefficients, .. } => 31 + coefficients.len() as u64,
    };
    w.put(0, 1);
    w.put(type_code, 6);
    if plan.shift > 0 {
        w.put(1, 1);
        w.put_unary(u64::from(plan.shift - 1));
    } else {
        w.put(0, 1);
    }
    match plan.kind {
        Kind::Constant => w.put_signed(i64::from(samples[0]), bits),
        Kind::Verbatim => {
            for &sample in samples {
                w.put_signed(i64::from(sample), bits);
            }
        }
        Kind::Fixed {
            order,
            partition_order,
            params,
            wide,
        } => {
            for &sample in &samples[..order] {
                w.put_signed(i64::from(sample), bits);
            }
            fixed_residual(samples, order, &mut work.residual);
            write_residual(
                w,
                &work.residual,
                samples.len(),
                order,
                partition_order,
                &params,
                wide,
            );
        }
        Kind::Lpc {
            precision,
            shift,
            coefficients,
            partition_order,
            params,
            wide,
        } => {
            let order = coefficients.len();
            for &sample in &samples[..order] {
                w.put_signed(i64::from(sample), bits);
            }
            w.put(u64::from(precision - 1), 4);
            w.put_signed(i64::from(shift), 5);
            for &c in &coefficients {
                w.put_signed(i64::from(c), precision);
            }
            let fits = lpc_residual(samples, &coefficients, shift, &mut work.residual);
            debug_assert!(fits, "the plan checked the residual");
            write_residual(
                w,
                &work.residual,
                samples.len(),
                order,
                partition_order,
                &params,
                wide,
            );
        }
    }
}

/// Write the Rice-coded residual of a block of `n` samples after
/// `order` warm-up samples.
fn write_residual(
    w: &mut BitWriter,
    residual: &[i64],
    n: usize,
    order: usize,
    partition_order: u32,
    params: &[u32],
    wide: bool,
) {
    w.put(u64::from(wide), 2);
    w.put(u64::from(partition_order), 4);
    let size = n >> partition_order;
    let mut residual = residual.iter();
    for (index, &k) in params.iter().enumerate() {
        w.put(u64::from(k), if wide { 5 } else { 4 });
        let count = size - if index == 0 { order } else { 0 };
        for &value in residual.by_ref().take(count) {
            let folded = zigzag(value);
            w.put_unary(folded >> k);
            w.put(folded, k);
        }
    }
}

#[cfg(test)]
mod tests;
