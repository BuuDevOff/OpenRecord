//! Opus encoder (ADR-0310): libopus through the `opus2` crate, built from
//! its vendored C sources on Windows, Linux and macOS.
//!
//! [`OpusEncoder`] takes 48 kHz audio in mono, stereo, 5.1 or 7.1 and
//! makes one packet of [`OPUS_FRAME_SAMPLES`] samples (20 ms) at a time,
//! at the average bitrate of its configuration (constrained variable
//! bitrate).
//!
//! What a container needs to play back exactly what was given:
//!
//! - **Pre-skip**: the samples a decoder outputs before the first input
//!   sample ([`AudioEncoder::delay_samples`]), also in the record.
//! - **Record**: the `OpusHead` identification header of RFC 7845,
//!   section 5.1 ([`AudioEncoder::codec_config`]).
//! - **Padding**: the last packet is filled up with silence. An end mark
//!   ([`EncodedPacket::audio_end`]) goes before it and says where the
//!   input ended, so a muxer writes how much of the packet to leave out.
//!
//! Surround channels come in the engine's order (FL FR FC LFE BL BR, then
//! SL SR) and are coded in the Vorbis order `OpusHead` channel mapping
//! family 1 names (RFC 7845, section 5.1.1.2).

use bytes::Bytes;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    PacketFraming,
};
use openrecord_media_core::{AudioFrame, Timestamp};
use opus2::{Application, Bitrate, Channels, Encoder, MSEncoder};

use crate::pcm::PcmTimeline;

/// Backend identifier of the libopus encoder.
pub const OPUS_BACKEND: &str = "software.libopus";

/// Samples per channel in one Opus packet: 20 ms, libopus's usual packet
/// length.
pub const OPUS_FRAME_SAMPLES: u32 = 960;

/// The one sample rate the encoder takes: the engine's, and the highest
/// rate Opus codes.
pub const OPUS_SAMPLE_RATE: u32 = 48_000;

/// Lowest and highest bitrate per channel, in kbit/s: libopus's own lowest
/// (6 kbit/s) and its highest for one stereo stream (510) halved.
const KBPS_PER_CHANNEL: std::ops::RangeInclusive<u32> = 6..=255;

/// Room for one stream's packet: more than the 1275 bytes a 20 ms frame
/// takes at most, and its header (RFC 6716, section 3).
const MAX_STREAM_BYTES: usize = 4_000;

/// Which engine channel each coded channel is, for one to two channels.
const ORDER_AS_IS: [usize; 2] = [0, 1];
/// 5.1 in Vorbis order (FL FC FR RL RR LFE) from FL FR FC LFE BL BR.
const ORDER_5_1: [usize; 6] = [0, 2, 1, 4, 5, 3];
/// 7.1 in Vorbis order (FL FC FR SL SR RL RR LFE) from FL FR FC LFE BL BR
/// SL SR.
const ORDER_7_1: [usize; 8] = [0, 2, 1, 6, 7, 4, 5, 3];

/// The libopus session: one stream, or several for surround.
#[derive(Debug)]
enum Session {
    Single(Encoder),
    Surround(MSEncoder),
}

impl Session {
    fn encode(&mut self, input: &[f32], output: &mut [u8]) -> Result<usize, opus2::Error> {
        match self {
            Self::Single(encoder) => encoder.encode_float(input, output),
            Self::Surround(encoder) => encoder.encode_float(input, output),
        }
    }
}

/// An Opus encoder session; see the module documentation.
pub struct OpusEncoder {
    config: AudioEncoderConfig,
    session: Session,
    order: &'static [usize],
    record: Bytes,
    pre_skip: u32,
    timeline: PcmTimeline,
    /// Input not coded yet, interleaved in the engine's order.
    input: Vec<f32>,
    /// One packet's input in the coded order; reused.
    block: Vec<f32>,
    /// One packet's bytes; reused.
    coded: Vec<u8>,
    packets: i64,
    pending: Vec<EncodedPacket>,
    flushed: bool,
}

impl std::fmt::Debug for OpusEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpusEncoder")
            .field("config", &self.config)
            .field("pre_skip", &self.pre_skip)
            .field("packets", &self.packets)
            .finish_non_exhaustive()
    }
}

/// Check `config` against what [`OpusEncoder`] accepts: Opus at 48 kHz,
/// mono, stereo, 5.1 or 7.1, from 6 to 255 kbit/s per channel.
///
/// # Errors
///
/// [`EncoderError::UnsupportedConfig`], saying what is accepted.
pub fn validate_opus(config: &AudioEncoderConfig) -> Result<(), EncoderError> {
    let refuse = |reason: String| Err(EncoderError::UnsupportedConfig(reason));
    if config.codec != AudioCodec::Opus {
        return refuse(format!(
            "{OPUS_BACKEND} encodes Opus only, not {:?}",
            config.codec
        ));
    }
    if config.sample_rate != OPUS_SAMPLE_RATE {
        return refuse(format!(
            "Opus is encoded at {OPUS_SAMPLE_RATE} Hz, not {}",
            config.sample_rate
        ));
    }
    if !matches!(config.channels, 1 | 2 | 6 | 8) {
        return refuse(format!(
            "Opus takes 1, 2, 6 or 8 channels here, not {}",
            config.channels
        ));
    }
    let channels = u32::from(config.channels);
    let (low, high) = (
        KBPS_PER_CHANNEL.start() * channels,
        KBPS_PER_CHANNEL.end() * channels,
    );
    if !(low..=high).contains(&config.bitrate_kbps) {
        return refuse(format!(
            "Opus with {channels} channels takes {low} to {high} kbps, not {}",
            config.bitrate_kbps
        ));
    }
    Ok(())
}

/// The streams of a surround stream, how many of them are stereo pairs,
/// and the coded channel each output channel comes from.
type Surround = (u8, u8, Vec<u8>);

/// The `OpusHead` record (RFC 7845, section 5.1) of a stream of
/// `channels` channels with `pre_skip`, from 48 kHz input, without gain:
/// channel mapping family 0 for mono and stereo, 1 for `surround`.
fn opus_head(channels: u8, pre_skip: u16, surround: Option<&Surround>) -> Bytes {
    let mut head = Vec::with_capacity(21 + usize::from(channels));
    head.extend_from_slice(b"OpusHead");
    head.push(1); // version
    head.push(channels);
    head.extend_from_slice(&pre_skip.to_le_bytes());
    head.extend_from_slice(&OPUS_SAMPLE_RATE.to_le_bytes());
    head.extend_from_slice(&0_i16.to_le_bytes()); // output gain
    match surround {
        None => head.push(0),
        Some((streams, pairs, mapping)) => {
            head.extend_from_slice(&[1, *streams, *pairs]);
            head.extend_from_slice(mapping);
        }
    }
    Bytes::from(head)
}

fn init_error(what: &str, error: &opus2::Error) -> EncoderError {
    EncoderError::InitializationFailed(format!("{what}: {}", error.description()))
}

/// Set the average bitrate and read the encoder delay, with the same
/// calls on either kind of session.
macro_rules! configure {
    ($encoder:expr, $bits:expr) => {{
        $encoder
            .set_bitrate(Bitrate::Bits($bits))
            .and_then(|()| $encoder.set_vbr(true))
            .and_then(|()| $encoder.set_vbr_constraint(true))
            .map_err(|error| init_error("set the Opus bitrate", &error))?;
        $encoder
            .get_lookahead()
            .map_err(|error| init_error("read the Opus encoder delay", &error))?
    }};
}

impl OpusEncoder {
    /// Open an encoder for `config`.
    ///
    /// # Errors
    ///
    /// What [`validate_opus`] refuses, or libopus's own refusal.
    pub fn open(config: AudioEncoderConfig) -> Result<Self, EncoderError> {
        validate_opus(&config)?;
        // At most 8 x 255 kbit/s: checked above.
        let bits = i32::try_from(config.bitrate_kbps.saturating_mul(1000)).unwrap_or(i32::MAX);
        let open_error = |error: opus2::Error| init_error("create the Opus encoder", &error);
        let (session, lookahead, surround) = match config.channels {
            1 | 2 => {
                let channels = if config.channels == 1 {
                    Channels::Mono
                } else {
                    Channels::Stereo
                };
                let mut encoder = Encoder::new(config.sample_rate, channels, Application::Audio)
                    .map_err(open_error)?;
                let lookahead = configure!(encoder, bits);
                (Session::Single(encoder), lookahead, None)
            }
            channels => {
                let surround =
                    MSEncoder::new_surround(config.sample_rate, channels, 1, Application::Audio)
                        .map_err(open_error)?;
                let mut encoder = surround.encoder;
                let lookahead = configure!(encoder, bits);
                let described = (surround.streams, surround.coupled_streams, surround.mapping);
                (Session::Surround(encoder), lookahead, Some(described))
            }
        };
        let pre_skip = u16::try_from(lookahead).map_err(|_| {
            EncoderError::InitializationFailed(format!("Opus encoder delay of {lookahead} samples"))
        })?;
        let streams = surround.as_ref().map_or(1, |(streams, _, _)| *streams);
        Ok(Self {
            order: match config.channels {
                1 => &ORDER_AS_IS[..1],
                2 => &ORDER_AS_IS,
                6 => &ORDER_5_1,
                _ => &ORDER_7_1,
            },
            timeline: PcmTimeline::new(config.sample_rate, config.channels),
            session,
            record: opus_head(config.channels, pre_skip, surround.as_ref()),
            config,
            pre_skip: u32::from(pre_skip),
            input: Vec::new(),
            block: Vec::new(),
            coded: vec![0; MAX_STREAM_BYTES * usize::from(streams.max(1))],
            packets: 0,
            pending: Vec::new(),
            flushed: false,
        })
    }

    /// Time of the first sample a decoder outputs for packet `index`.
    fn packet_time(&self, index: i64) -> i64 {
        self.timeline.start().unwrap_or(0) - i64::from(self.pre_skip)
            + index * i64::from(OPUS_FRAME_SAMPLES)
    }

    /// Input values of one packet, every channel counted.
    fn block_len(&self) -> usize {
        OPUS_FRAME_SAMPLES as usize * self.order.len()
    }

    /// Encode the packet whose input starts at `from` in the buffer.
    fn encode_block(&mut self, from: usize) -> Result<(), EncoderError> {
        let samples = &self.input[from..from + self.block_len()];
        self.block.clear();
        for frame in samples.chunks_exact(self.order.len()) {
            self.block
                .extend(self.order.iter().map(|channel| frame[*channel]));
        }
        let len = self
            .session
            .encode(&self.block, &mut self.coded)
            .map_err(|error| EncoderError::BackendError {
                backend: BackendId::new(OPUS_BACKEND),
                message: error.description().to_owned(),
            })?;
        let at = Timestamp::new(self.packet_time(self.packets), self.config.sample_rate);
        self.pending.push(EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::copy_from_slice(&self.coded[..len]),
            pts: at,
            dts: at,
            is_keyframe: true,
        });
        self.packets += 1;
        Ok(())
    }

    /// Encode every whole packet of the buffer.
    fn encode_whole(&mut self) -> Result<(), EncoderError> {
        let block = self.block_len();
        let mut from = 0;
        while self.input.len() - from >= block {
            self.encode_block(from)?;
            from += block;
        }
        self.input.drain(..from);
        Ok(())
    }

    /// Encode what is left and the encoder delay after it, filled up with
    /// silence to whole packets, the end mark before the last one.
    fn encode_rest(&mut self) -> Result<(), EncoderError> {
        let (Some(start), Some(end)) = (self.timeline.start(), self.timeline.next()) else {
            return Ok(());
        };
        let frame = i64::from(OPUS_FRAME_SAMPLES);
        let total = end - start + i64::from(self.pre_skip);
        let packets = (total + frame - 1) / frame;
        let block = self.block_len();
        let left = usize::try_from(packets - self.packets).unwrap_or(0) * block;
        if left == 0 {
            return Ok(());
        }
        self.input.resize(left, 0.0);
        let last = self.input.split_off(left - block);
        self.encode_whole()?;
        self.input = last;
        let last_at = self.packet_time(packets - 1);
        if last_at + frame > end {
            let rate = self.config.sample_rate;
            self.pending.push(EncodedPacket::audio_end(
                Timestamp::new(last_at, rate),
                Timestamp::new(end, rate),
            ));
        }
        self.encode_whole()
    }
}

impl AudioEncoder for OpusEncoder {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        if self.flushed {
            return Err(EncoderError::InvalidFrame("encoder already flushed".into()));
        }
        self.timeline
            .push_samples(frame, &mut self.input)
            .map_err(|error| EncoderError::InvalidFrame(error.to_string()))?;
        self.encode_whole()
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        if !self.flushed {
            self.flushed = true;
            self.encode_rest()?;
            let replaced = self.timeline.clipped_samples();
            let silence = self.timeline.silence_inserted();
            let dropped = self.timeline.overlap_dropped();
            if replaced + silence + dropped > 0 {
                tracing::info!(replaced, silence, dropped, "Opus input adjustments");
            }
        }
        out.append(&mut self.pending);
        Ok(())
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    /// The `OpusHead` record of RFC 7845.
    fn codec_config(&self) -> Option<Bytes> {
        Some(self.record.clone())
    }

    /// The pre-skip, as libopus gives it: 6.5 ms in its `audio` mode.
    fn delay_samples(&self) -> u32 {
        self.pre_skip
    }
}

#[cfg(test)]
mod tests;
