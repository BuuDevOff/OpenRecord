//! A FLAC decoder (RFC 9639), for the files of the scenes and to read back
//! what the encoder of `openrecord-audio-codecs` wrote.
//!
//! It decodes every subframe type of the format: constant, verbatim,
//! fixed predictors of orders 0 to 4 and linear predictors (LPC) of
//! orders 1 to 32, with Rice-coded residuals in either parameter width,
//! escaped partitions and wasted bits, and the four channel assignments
//! of a stereo frame. Both CRCs are checked: the frame header's CRC-8 and
//! the frame's CRC-16. Frames with a variable block size and sample rates
//! or depths taken from STREAMINFO are read too.
//!
//! The decoder checks what it reads and returns a [`FlacDecodeError`] on
//! anything it cannot decode: it never panics on bad input, so it can
//! read files it did not write. Samples come out interleaved, in the
//! stream's bit depth. The MD5 signature in STREAMINFO is not checked.

use std::fmt;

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

/// CRC-8 of a frame header: polynomial x^8 + x^2 + x + 1, initial 0.
#[must_use]
pub fn crc8(bytes: &[u8]) -> u8 {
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
#[must_use]
pub fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0_u16, |crc, &byte| {
        (crc << 8) ^ CRC16_TABLE[usize::from((crc >> 8) as u8 ^ byte)]
    })
}

/// Why a FLAC stream or frame could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlacDecodeError(pub String);

impl fmt::Display for FlacDecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for FlacDecodeError {}

fn fail<T>(reason: impl Into<String>) -> Result<T, FlacDecodeError> {
    Err(FlacDecodeError(reason.into()))
}

/// Largest residual magnitude taken: far beyond what a 32-bit stream
/// needs, small enough that predictions never overflow.
const MAX_RESIDUAL: i64 = 1 << 40;

/// One decoded frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedFrame {
    /// Frame number (fixed block size) or number of the first sample
    /// (variable block size), from the header.
    pub number: u64,
    /// Whether the header marks a variable block size.
    pub variable_block_size: bool,
    /// Samples per channel.
    pub block_samples: usize,
    /// Channel assignment code: 0 to 7 for 1 to 8 independent channels,
    /// 8 left/side, 9 side/right, 10 mid/side.
    pub channel_assignment: u8,
    /// Sample rate code of the header (0 when STREAMINFO gives it).
    pub sample_rate_code: u8,
    /// Subframe type code of each subframe, in stream order: 0 constant,
    /// 1 verbatim, 8 to 12 fixed of order 0 to 4, 32 to 63 LPC of order
    /// 1 to 32.
    pub subframe_types: Vec<u8>,
    /// Samples, interleaved.
    pub samples: Vec<i32>,
    /// Bytes the frame takes, CRC-16 included.
    pub len: usize,
}

/// Reads bits most significant first, refusing to read past the end.
struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }

    fn short() -> FlacDecodeError {
        FlacDecodeError("frame cut short".into())
    }

    /// Read `bits` bits (at most 64) as an unsigned number.
    fn read(&mut self, bits: u32) -> Result<u64, FlacDecodeError> {
        let mut value = 0_u64;
        let mut left = bits;
        while left > 0 {
            let byte = *self.data.get(self.bit / 8).ok_or_else(Self::short)?;
            // Below 8: the bit offset within a byte.
            #[allow(clippy::cast_possible_truncation)]
            let offset = (self.bit % 8) as u32;
            let take = left.min(8 - offset);
            let chunk = (u64::from(byte) >> (8 - offset - take)) & ((1 << take) - 1);
            value = (value << take) | chunk;
            left -= take;
            self.bit += take as usize;
        }
        Ok(value)
    }

    /// Read `bits` bits (1 to 64) as a two's complement number.
    fn read_signed(&mut self, bits: u32) -> Result<i64, FlacDecodeError> {
        if bits == 0 {
            return Ok(0);
        }
        let raw = self.read(bits)?;
        let shift = 64 - bits;
        // Sign extension of the `bits`-bit value.
        #[allow(clippy::cast_possible_wrap)]
        let value = ((raw << shift) as i64) >> shift;
        Ok(value)
    }

    /// Count zero bits up to the next one, and skip the one.
    fn unary(&mut self) -> Result<u64, FlacDecodeError> {
        let mut zeros = 0_u64;
        loop {
            let byte = *self.data.get(self.bit / 8).ok_or_else(Self::short)?;
            // Below 8.
            #[allow(clippy::cast_possible_truncation)]
            let offset = (self.bit % 8) as u32;
            let rest = (byte << offset) >> offset;
            if rest == 0 {
                zeros += u64::from(8 - offset);
                self.bit += (8 - offset) as usize;
                continue;
            }
            let found = rest.leading_zeros() - offset;
            zeros += u64::from(found);
            self.bit += found as usize + 1;
            return Ok(zeros);
        }
    }

    fn align(&mut self) {
        self.bit = self.bit.div_ceil(8) * 8;
    }

    fn byte(&self) -> usize {
        self.bit / 8
    }
}

/// Read the STREAMINFO of a codec configuration record or of the start
/// of a `.flac` file: the `fLaC` marker and a first metadata block that
/// is STREAMINFO. Returns it and the bytes after the last metadata block.
pub fn read_stream_info(bytes: &[u8]) -> Result<(StreamInfo, usize), FlacDecodeError> {
    if !bytes.starts_with(b"fLaC") {
        return fail("no fLaC marker");
    }
    let mut at = 4;
    let mut info = None;
    loop {
        let Some(header) = bytes.get(at..at + 4) else {
            return fail("metadata cut short");
        };
        let last = header[0] & 0x80 != 0;
        let kind = header[0] & 0x7F;
        let len = u32::from_be_bytes([0, header[1], header[2], header[3]]) as usize;
        let Some(body) = bytes.get(at + 4..at + 4 + len) else {
            return fail("metadata block cut short");
        };
        if info.is_none() {
            if kind != 0 || len != 34 {
                return fail("the first metadata block is not STREAMINFO");
            }
            info = Some(parse_stream_info(body));
        }
        at += 4 + len;
        if last {
            break;
        }
    }
    let info = info.ok_or_else(|| FlacDecodeError("no STREAMINFO".into()))?;
    if info.sample_rate == 0 {
        return fail("STREAMINFO gives no sample rate");
    }
    if info.bits_per_sample < 4 || info.bits_per_sample > 32 {
        return fail(format!(
            "STREAMINFO gives {} bits per sample",
            info.bits_per_sample
        ));
    }
    Ok((info, at))
}

fn parse_stream_info(body: &[u8]) -> StreamInfo {
    let be24 = |at: usize| u32::from_be_bytes([0, body[at], body[at + 1], body[at + 2]]);
    let mut packed = [0_u8; 8];
    packed.copy_from_slice(&body[10..18]);
    let packed = u64::from_be_bytes(packed);
    let mut md5 = [0_u8; 16];
    md5.copy_from_slice(&body[18..34]);
    // The masks keep 20, 3 and 5 bits.
    #[allow(clippy::cast_possible_truncation)]
    let (sample_rate, channels, bits_per_sample) = (
        (packed >> 44) as u32 & 0xF_FFFF,
        ((packed >> 41) & 0x7) as u8 + 1,
        ((packed >> 36) & 0x1F) as u8 + 1,
    );
    StreamInfo {
        min_block_size: u16::from_be_bytes([body[0], body[1]]),
        max_block_size: u16::from_be_bytes([body[2], body[3]]),
        min_frame_size: be24(4),
        max_frame_size: be24(7),
        sample_rate,
        channels,
        bits_per_sample,
        total_samples: packed & 0xF_FFFF_FFFF,
        md5,
    }
}

/// Decode a whole `.flac` file: its STREAMINFO and every sample,
/// interleaved. Fails on the first frame that does not decode, or when
/// STREAMINFO gives a sample count other than the frames'.
pub fn decode_file(bytes: &[u8]) -> Result<(StreamInfo, Vec<i32>), FlacDecodeError> {
    let (info, mut at) = read_stream_info(bytes)?;
    let mut samples = Vec::new();
    while at < bytes.len() {
        let frame = decode_frame(&bytes[at..], &info)?;
        samples.extend_from_slice(&frame.samples);
        at += frame.len;
    }
    let decoded = (samples.len() / usize::from(info.channels)) as u64;
    if info.total_samples != 0 && info.total_samples != decoded {
        return fail(format!(
            "STREAMINFO counts {} samples, the frames hold {decoded}",
            info.total_samples
        ));
    }
    Ok((info, samples))
}

/// Read the UTF-8-like coded number of a frame header.
fn coded_number(r: &mut BitReader<'_>) -> Result<u64, FlacDecodeError> {
    let first = r.read(8)?;
    if first < 0x80 {
        return Ok(first);
    }
    // Below 256.
    #[allow(clippy::cast_possible_truncation)]
    let ones = (first as u8).leading_ones();
    if !(2..=7).contains(&ones) {
        return fail("bad coded number in a frame header");
    }
    let extra = ones - 1;
    let mut value = first & (0x7F >> ones);
    for _ in 0..extra {
        let next = r.read(8)?;
        if next & 0xC0 != 0x80 {
            return fail("bad continuation byte in a frame header");
        }
        value = (value << 6) | (next & 0x3F);
    }
    Ok(value)
}

/// Decode the frame at the start of `data` of a stream described by
/// `info` (whose sample rate and depth fill in what the header leaves
/// to it). Bytes after the frame are left alone.
pub fn decode_frame(data: &[u8], info: &StreamInfo) -> Result<DecodedFrame, FlacDecodeError> {
    let mut r = BitReader::new(data);
    let sync = r.read(15)?;
    if sync != 0x7FFC {
        return fail("no frame sync code");
    }
    let variable_block_size = r.read(1)? == 1;
    let block_code = r.read(4)?;
    let sample_rate_code = r.read(4)?;
    let assignment = r.read(4)?;
    let size_code = r.read(3)?;
    if r.read(1)? != 0 {
        return fail("reserved bit set in a frame header");
    }
    let number = coded_number(&mut r)?;
    let block_samples = match block_code {
        1 => 192,
        2..=5 => 576 << (block_code - 2),
        6 => r.read(8)? + 1,
        7 => r.read(16)? + 1,
        8..=15 => 256 << (block_code - 8),
        _ => return fail("reserved block size code"),
    };
    let block_samples = usize::try_from(block_samples).unwrap_or(usize::MAX);
    match sample_rate_code {
        12 => {
            r.read(8)?;
        }
        13 | 14 => {
            r.read(16)?;
        }
        15 => return fail("forbidden sample rate code"),
        _ => {}
    }
    let header_crc = crc8(&data[..r.byte()]);
    if r.read(8)? != u64::from(header_crc) {
        return fail("frame header CRC-8 mismatch");
    }
    let bits = match size_code {
        0 => u32::from(info.bits_per_sample),
        1 => 8,
        2 => 12,
        4 => 16,
        5 => 20,
        6 => 24,
        7 => 32,
        _ => return fail("reserved sample size code"),
    };
    let channels = usize::from(info.channels);
    let widths: Vec<u32> = match assignment {
        // Left/side and mid/side: the side channel second.
        8 | 10 => vec![bits, bits + 1],
        9 => vec![bits + 1, bits],
        0..=7 => vec![bits; usize::try_from(assignment).unwrap_or(0) + 1],
        _ => return fail("reserved channel assignment"),
    };
    if widths.len() != channels {
        return fail(format!(
            "frame of {} channels in a stream of {channels}",
            widths.len()
        ));
    }
    let mut decoded = Vec::with_capacity(channels);
    let mut subframe_types = Vec::with_capacity(channels);
    for width in widths {
        let (samples, kind) = decode_subframe(&mut r, block_samples, width)?;
        decoded.push(samples);
        subframe_types.push(kind);
    }
    undo_decorrelation(assignment, &mut decoded);
    r.align();
    let frame_crc = crc16(&data[..r.byte()]);
    if r.read(16)? != u64::from(frame_crc) {
        return fail("frame CRC-16 mismatch");
    }
    let mut samples = Vec::with_capacity(block_samples * channels);
    for index in 0..block_samples {
        for channel in &decoded {
            let sample = i32::try_from(channel[index])
                .map_err(|_| FlacDecodeError("sample beyond 32 bits".into()))?;
            samples.push(sample);
        }
    }
    // Both codes are 4 bits.
    #[allow(clippy::cast_possible_truncation)]
    let (channel_assignment, sample_rate_code) = (assignment as u8, sample_rate_code as u8);
    Ok(DecodedFrame {
        number,
        variable_block_size,
        block_samples,
        channel_assignment,
        sample_rate_code,
        subframe_types,
        samples,
        len: r.byte(),
    })
}

/// Turn the left/side, side/right or mid/side subframes of a stereo
/// frame (assignment 8, 9 or 10) back into left and right.
fn undo_decorrelation(assignment: u64, decoded: &mut [Vec<i64>]) {
    match assignment {
        8 => {
            let right: Vec<i64> = decoded[0]
                .iter()
                .zip(&decoded[1])
                .map(|(l, s)| l - s)
                .collect();
            decoded[1] = right;
        }
        9 => {
            let left: Vec<i64> = decoded[0]
                .iter()
                .zip(&decoded[1])
                .map(|(s, r)| s + r)
                .collect();
            decoded[0] = left;
        }
        10 => {
            let (left, right): (Vec<i64>, Vec<i64>) = decoded[0]
                .iter()
                .zip(&decoded[1])
                .map(|(&m, &s)| {
                    let mid = (m << 1) | (s & 1);
                    ((mid + s) >> 1, (mid - s) >> 1)
                })
                .unzip();
            decoded[0] = left;
            decoded[1] = right;
        }
        _ => {}
    }
}

/// Decode one subframe of `n` samples of `bits` bits: its samples and
/// its type code.
fn decode_subframe(
    r: &mut BitReader<'_>,
    n: usize,
    bits: u32,
) -> Result<(Vec<i64>, u8), FlacDecodeError> {
    if r.read(1)? != 0 {
        return fail("subframe padding bit set");
    }
    // Six bits.
    #[allow(clippy::cast_possible_truncation)]
    let kind = r.read(6)? as u8;
    let shift = if r.read(1)? == 1 { r.unary()? + 1 } else { 0 };
    if shift >= u64::from(bits) {
        return fail("wasted bits take the whole sample");
    }
    // Below `bits`, at most 33.
    #[allow(clippy::cast_possible_truncation)]
    let shift = shift as u32;
    let bits = bits - shift;
    let mut out: Vec<i64> = Vec::with_capacity(n);
    match kind {
        0 => out.resize(n, r.read_signed(bits)?),
        1 => {
            for _ in 0..n {
                out.push(r.read_signed(bits)?);
            }
        }
        8..=12 => {
            let order = usize::from(kind - 8);
            warm_up(r, &mut out, order, n, bits)?;
            let residual = read_residual(r, n, order)?;
            for value in residual {
                let i = out.len();
                let x = |back: usize| out[i - back];
                let predicted = match order {
                    0 => 0,
                    1 => x(1),
                    2 => 2 * x(1) - x(2),
                    3 => 3 * x(1) - 3 * x(2) + x(3),
                    _ => 4 * x(1) - 6 * x(2) + 4 * x(3) - x(4),
                };
                out.push(check_sample(predicted + value, bits)?);
            }
        }
        32..=63 => {
            let order = usize::from(kind - 31);
            warm_up(r, &mut out, order, n, bits)?;
            // Four bits.
            #[allow(clippy::cast_possible_truncation)]
            let precision = r.read(4)? as u32 + 1;
            if precision == 16 {
                return fail("invalid LPC coefficient precision");
            }
            let coefficient_shift = r.read_signed(5)?;
            if coefficient_shift < 0 {
                return fail("negative LPC shift");
            }
            let mut coefficients = Vec::with_capacity(order);
            for _ in 0..order {
                coefficients.push(r.read_signed(precision)?);
            }
            let residual = read_residual(r, n, order)?;
            for value in residual {
                let i = out.len();
                let sum: i64 = coefficients
                    .iter()
                    .enumerate()
                    .map(|(j, &c)| c * out[i - 1 - j])
                    .sum();
                out.push(check_sample((sum >> coefficient_shift) + value, bits)?);
            }
        }
        _ => return fail(format!("reserved subframe type {kind}")),
    }
    for value in &mut out {
        *value <<= shift;
    }
    Ok((out, kind))
}

/// Read the `order` unencoded warm-up samples of a predicted subframe.
fn warm_up(
    r: &mut BitReader<'_>,
    out: &mut Vec<i64>,
    order: usize,
    n: usize,
    bits: u32,
) -> Result<(), FlacDecodeError> {
    if order > n {
        return fail("predictor order above the block size");
    }
    for _ in 0..order {
        out.push(r.read_signed(bits)?);
    }
    Ok(())
}

/// A predicted sample, refused when it does not fit in `bits` bits.
fn check_sample(value: i64, bits: u32) -> Result<i64, FlacDecodeError> {
    let limit = 1_i64 << (bits - 1);
    if (-limit..limit).contains(&value) {
        Ok(value)
    } else {
        fail(format!("predicted sample beyond {bits} bits"))
    }
}

/// Read the Rice-coded residual of a block of `n` samples after `order`
/// warm-up samples.
fn read_residual(
    r: &mut BitReader<'_>,
    n: usize,
    order: usize,
) -> Result<Vec<i64>, FlacDecodeError> {
    let method = r.read(2)?;
    let width = match method {
        0 => 4,
        1 => 5,
        _ => return fail("reserved residual coding method"),
    };
    let escape = (1_u64 << width) - 1;
    let partition_order = r.read(4)?;
    let partitions = 1_usize << partition_order;
    let size = n >> partition_order;
    if size << partition_order != n || size < order {
        return fail("residual partitions do not split the block");
    }
    let mut residual = Vec::with_capacity(n - order);
    for index in 0..partitions {
        let count = size - if index == 0 { order } else { 0 };
        let k = r.read(width)?;
        if k == escape {
            // Five bits.
            #[allow(clippy::cast_possible_truncation)]
            let raw = r.read(5)? as u32;
            for _ in 0..count {
                residual.push(r.read_signed(raw)?);
            }
            continue;
        }
        // At most 30.
        #[allow(clippy::cast_possible_truncation)]
        let k = k as u32;
        for _ in 0..count {
            let high = r.unary()?;
            if high >= 1 << 34 {
                return fail("residual too large");
            }
            let folded = (high << k) | r.read(k)?;
            // Below 2^64 / 2: the sign fold of a 63-bit value.
            #[allow(clippy::cast_possible_wrap)]
            let value = (folded >> 1) as i64 ^ -((folded & 1) as i64);
            if value.abs() > MAX_RESIDUAL {
                return fail("residual too large");
            }
            residual.push(value);
        }
    }
    Ok(residual)
}
