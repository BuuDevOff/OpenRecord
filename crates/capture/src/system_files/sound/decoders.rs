//! The decoders of sound: AAC, Opus, FLAC, MP3 and uncompressed samples.
//!
//! Each gives a packet's samples as they stand for its time: what an
//! encoder added at the start is left to who reads them. Channels come out
//! in the order of a WAV file.

use std::fmt;

use openrecord_media_core::flac::{self, StreamInfo};
use oxideav_aac::asc::AudioSpecificConfig;
use oxideav_aac::decode::StreamDecoder;
use oxideav_aac::latm::{asc_frame_family, decode_access_unit};

use super::super::containers::{opus_samples, AdtsHeader};
use super::super::media::{Codec, Pcm, Track};
use super::asc;

/// What a decoded packet is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Format {
    pub(crate) rate: u32,
    pub(crate) channels: usize,
}

/// A decoder of one track.
pub(crate) trait PacketDecoder: Send + fmt::Debug {
    /// Add the samples of `packet` to `out`; `None` when it held none.
    ///
    /// # Errors
    ///
    /// What is wrong with it. The next packet can be given all the same.
    fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>)
        -> Result<Option<Format>, &'static str>;

    /// Forget what was decoded: the next packet comes from elsewhere.
    fn reset(&mut self);
}

/// The decoder of `track`; `None` when nothing here decodes it.
pub(crate) fn open(track: &Track) -> Option<Box<dyn PacketDecoder>> {
    Some(match track.codec {
        Codec::Aac => Box::new(Aac::new(&track.setup)?),
        Codec::Opus => Box::new(Opus::new(&track.setup, track.channels)?),
        Codec::Flac => Box::new(Flac {
            info: flac::read_stream_info(&track.setup).ok()?.0,
        }),
        Codec::Mp3 => Box::new(Mpeg::new()),
        Codec::Pcm(kind) if track.rate > 0 && (1..=64).contains(&track.channels) => {
            Box::new(Plain {
                kind,
                format: Format {
                    rate: track.rate,
                    channels: usize::from(track.channels),
                },
            })
        }
        _ => return None,
    })
}

/// AAC, low complexity and high efficiency.
pub(crate) struct Aac {
    decoder: StreamDecoder,
    /// `None` until the first ADTS header.
    config: Option<AudioSpecificConfig>,
    adts: bool,
}

impl fmt::Debug for Aac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Aac").finish_non_exhaustive()
    }
}

impl Aac {
    /// A decoder for the configuration `setup`; for ADTS frames when it is
    /// empty. `None` for a configuration it does not decode.
    pub(crate) fn new(setup: &[u8]) -> Option<Self> {
        let mut aac = Self {
            decoder: StreamDecoder::new(),
            config: None,
            adts: setup.is_empty(),
        };
        if !aac.adts {
            let (config, _) = AudioSpecificConfig::parse(setup).ok()?;
            if config.sample_rate == 0 {
                return None;
            }
            aac.config = Some(config);
        }
        aac.reset();
        Some(aac)
    }

    /// The raw frame in the ADTS frame `packet`.
    fn unwrapped<'a>(&mut self, packet: &'a [u8]) -> Result<&'a [u8], &'static str> {
        let header = AdtsHeader::read(packet).ok_or("no ADTS header")?;
        if header.blocks != 1 {
            return Err("several blocks in an ADTS frame");
        }
        let of = asc::of_header(&header);
        let (config, _) = AudioSpecificConfig::parse(&of).map_err(|_| "an unknown header")?;
        let same = self.config.as_ref().is_some_and(|known| {
            known.sample_rate == config.sample_rate
                && known.channel_configuration == config.channel_configuration
        });
        if !same {
            self.config = Some(config);
            self.reset();
        }
        packet.get(header.header..header.frame).ok_or("cut short")
    }
}

impl PacketDecoder for Aac {
    fn decode(
        &mut self,
        packet: &[u8],
        out: &mut Vec<f32>,
    ) -> Result<Option<Format>, &'static str> {
        let packet = if self.adts {
            self.unwrapped(packet)?
        } else {
            packet
        };
        let config = self.config.as_ref().ok_or("no configuration")?;
        let frame = decode_access_unit(&mut self.decoder, config, packet)
            .map_err(|_| "a frame that cannot be decoded")?;
        let format = Format {
            rate: frame.sample_rate,
            channels: frame.channels,
        };
        if frame.channels == 0 {
            return Ok(None);
        }
        #[allow(clippy::cast_possible_truncation)] // to the engine's samples
        match self.decoder.last_pcm_f64() {
            Some(samples) => out.extend(samples.iter().map(|&sample| sample as f32)),
            None => out.extend(frame.pcm.iter().map(|&sample| f32::from(sample) / 32_768.0)),
        }
        if config.channel_configuration == 7 && frame.channels == 8 {
            // Centre, the pair beside it, the outer pair, the back one and
            // the bass.
            let first = out.len() - frame.pcm.len().min(out.len());
            reorder(&mut out[first..], [3, 4, 0, 7, 5, 6, 1, 2]);
        }
        Ok(Some(format))
    }

    fn reset(&mut self) {
        self.decoder = StreamDecoder::new();
        self.decoder.set_float_pcm_capture(true);
        if let Some(config) = &self.config {
            self.decoder.set_frame_family(asc_frame_family(config));
        }
    }
}

/// Put each frame of `samples` in another order: `order[n]` is where the
/// channel to come `n`th is now.
fn reorder<const N: usize>(samples: &mut [f32], order: [usize; N]) {
    for frame in samples.as_chunks_mut::<N>().0 {
        *frame = order.map(|from| frame[from]);
    }
}

/// Opus, one stream or several.
#[derive(Debug)]
pub(crate) struct Opus {
    session: Session,
    channels: usize,
    /// In the header: added to every sample, in 1/256 dB.
    gain: i32,
}

enum Session {
    One(opus2::Decoder),
    Several(opus2::MSDecoder),
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::One(_) => "One",
            Self::Several(_) => "Several",
        })
    }
}

/// The rate every Opus stream is decoded at.
const OPUS_RATE: u32 = 48_000;

/// Longest packet, in samples: 120 ms.
const OPUS_LONGEST: u16 = 5_760;

impl Opus {
    /// A decoder for the `OpusHead` in `setup`, or for a plain stream of
    /// `channels` channels when there is none.
    pub(crate) fn new(setup: &[u8], channels: u16) -> Option<Self> {
        let head = setup.strip_prefix(b"OpusHead");
        let channels = head.map_or(channels, |head| u16::from(*head.get(1).unwrap_or(&0)));
        let family = head.and_then(|head| head.get(10)).copied().unwrap_or(0);
        let gain = head
            .and_then(|head| head.get(8..10))
            .map_or(0, |gain| i32::from(i16::from_le_bytes([gain[0], gain[1]])));
        let session = match (family, channels) {
            (0, 1) => Session::One(opus2::Decoder::new(OPUS_RATE, opus2::Channels::Mono).ok()?),
            (0, 2) => Session::One(opus2::Decoder::new(OPUS_RATE, opus2::Channels::Stereo).ok()?),
            (1, 1..=8) => {
                let head = head?;
                let mapping = head.get(13..13 + usize::from(channels))?;
                Session::Several(
                    opus2::MSDecoder::new(OPUS_RATE, *head.get(11)?, *head.get(12)?, mapping)
                        .ok()?,
                )
            }
            _ => return None,
        };
        let mut opus = Self {
            session,
            channels: usize::from(channels),
            gain,
        };
        opus.reset();
        Some(opus)
    }
}

impl PacketDecoder for Opus {
    fn decode(
        &mut self,
        packet: &[u8],
        out: &mut Vec<f32>,
    ) -> Result<Option<Format>, &'static str> {
        let samples =
            usize::try_from(opus_samples(packet).clamp(0, OPUS_LONGEST.into())).unwrap_or(0);
        if samples == 0 {
            return Err("an empty packet");
        }
        let first = out.len();
        out.resize(first + usize::from(OPUS_LONGEST) * self.channels, 0.0);
        let given = match &mut self.session {
            Session::One(decoder) => decoder.decode_float(packet, &mut out[first..], false),
            Session::Several(decoder) => decoder.decode_float(packet, &mut out[first..], false),
        };
        out.truncate(first + given.as_ref().map_or(0, |given| given * self.channels));
        given.map_err(|_| "a packet that cannot be decoded")?;
        let samples = &mut out[first..];
        // From the order of Vorbis (RFC 7845 5.1.1.2).
        match self.channels {
            3 => reorder(samples, [0, 2, 1]),
            5 => reorder(samples, [0, 2, 1, 3, 4]),
            6 => reorder(samples, [0, 2, 1, 5, 3, 4]),
            7 => reorder(samples, [0, 2, 1, 6, 5, 3, 4]),
            8 => reorder(samples, [0, 2, 1, 7, 5, 6, 3, 4]),
            _ => {}
        }
        Ok(Some(Format {
            rate: OPUS_RATE,
            channels: self.channels,
        }))
    }

    fn reset(&mut self) {
        // Neither fails on a decoder that was made; a gain it refuses is
        // one no encoder writes.
        let _ = match &mut self.session {
            Session::One(decoder) => decoder
                .reset_state()
                .and_then(|()| decoder.set_gain(self.gain)),
            Session::Several(decoder) => decoder
                .reset_state()
                .and_then(|()| decoder.set_gain(self.gain)),
        };
    }
}

/// FLAC.
#[derive(Debug)]
pub(crate) struct Flac {
    info: StreamInfo,
}

impl PacketDecoder for Flac {
    fn decode(
        &mut self,
        packet: &[u8],
        out: &mut Vec<f32>,
    ) -> Result<Option<Format>, &'static str> {
        let frame =
            flac::decode_frame(packet, &self.info).map_err(|_| "a frame that cannot be decoded")?;
        #[allow(clippy::cast_precision_loss)] // what a float holds of it
        let scale = 1.0 / (1_u64 << (self.info.bits_per_sample - 1)) as f32;
        #[allow(clippy::cast_precision_loss)]
        out.extend(frame.samples.iter().map(|&sample| sample as f32 * scale));
        Ok(Some(Format {
            rate: self.info.sample_rate,
            channels: usize::from(self.info.channels),
        }))
    }

    fn reset(&mut self) {}
}

/// MP3 in another container.
struct Mpeg {
    decoder: nanomp3::Decoder,
    samples: Vec<f32>,
}

impl fmt::Debug for Mpeg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mpeg").finish_non_exhaustive()
    }
}

impl Mpeg {
    fn new() -> Self {
        Self {
            decoder: nanomp3::Decoder::new(),
            samples: vec![0.0; nanomp3::MAX_SAMPLES_PER_FRAME],
        }
    }
}

impl PacketDecoder for Mpeg {
    fn decode(
        &mut self,
        packet: &[u8],
        out: &mut Vec<f32>,
    ) -> Result<Option<Format>, &'static str> {
        let mut rest = packet;
        let mut format = None;
        while !rest.is_empty() {
            let (taken, decoded) = self.decoder.decode(rest, &mut self.samples);
            rest = rest.get(taken.max(1)..).unwrap_or(&[]);
            let info = match decoded {
                Ok(info) => info,
                Err(nanomp3::DecodeError::NoFrame) => continue,
                Err(error) => {
                    // Its time passes all the same.
                    let info = error.frame_info().copied().ok_or("no frame")?;
                    self.samples.fill(0.0);
                    let layer_3 = if info.sample_rate < 32_000 {
                        576
                    } else {
                        1_152
                    };
                    let channels = usize::from(info.channels.num());
                    out.extend_from_slice(&self.samples[..layer_3 * channels]);
                    format = Some(Format {
                        rate: info.sample_rate,
                        channels,
                    });
                    continue;
                }
            };
            let channels = usize::from(info.channels.num());
            out.extend_from_slice(&self.samples[..info.samples_produced * channels]);
            format = Some(Format {
                rate: info.sample_rate,
                channels,
            });
        }
        Ok(format)
    }

    fn reset(&mut self) {
        self.decoder = nanomp3::Decoder::new();
    }
}

/// Samples as they are.
#[derive(Debug)]
struct Plain {
    kind: Pcm,
    format: Format,
}

impl PacketDecoder for Plain {
    fn decode(
        &mut self,
        packet: &[u8],
        out: &mut Vec<f32>,
    ) -> Result<Option<Format>, &'static str> {
        plain(self.kind, packet, out);
        Ok(Some(self.format))
    }

    fn reset(&mut self) {}
}

/// Read whole and floating samples as floats.
fn plain(kind: Pcm, bytes: &[u8], out: &mut Vec<f32>) {
    fn each<const N: usize>(
        bytes: &[u8],
        little: bool,
        out: &mut Vec<f32>,
        read: impl Fn([u8; N]) -> f32,
    ) {
        out.extend(bytes.as_chunks::<N>().0.iter().map(|sample| {
            let mut sample = *sample;
            if !little {
                sample.reverse();
            }
            read(sample)
        }));
    }
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)] // what a float holds
    match kind {
        Pcm::Whole(1, _) => each(bytes, true, out, |[sample]| {
            (f32::from(sample) - 128.0) / 128.0
        }),
        Pcm::Whole(2, little) => each(bytes, little, out, |sample| {
            f32::from(i16::from_le_bytes(sample)) / 32_768.0
        }),
        Pcm::Whole(3, little) => each(bytes, little, out, |[a, b, c]| {
            i32::from_le_bytes([0, a, b, c]) as f32 / 2_147_483_648.0
        }),
        Pcm::Whole(_, little) => each(bytes, little, out, |sample| {
            i32::from_le_bytes(sample) as f32 / 2_147_483_648.0
        }),
        Pcm::Float(4, little) => each(bytes, little, out, f32::from_le_bytes),
        Pcm::Float(_, little) => each(bytes, little, out, |sample| {
            f64::from_le_bytes(sample) as f32
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_samples_are_read_in_every_width() {
        let read = |kind, bytes: &[u8]| {
            let mut out = Vec::new();
            plain(kind, bytes, &mut out);
            out
        };
        assert_eq!(read(Pcm::Whole(1, true), &[0, 128, 192]), [-1.0, 0.0, 0.5]);
        assert_eq!(read(Pcm::Whole(2, true), &[0, 0x40]), [0.5]);
        assert_eq!(read(Pcm::Whole(2, false), &[0x40, 0]), [0.5]);
        assert_eq!(read(Pcm::Whole(3, true), &[0, 0, 0xC0]), [-0.5]);
        assert_eq!(read(Pcm::Whole(4, false), &[0xC0, 0, 0, 0]), [-0.5]);
        assert_eq!(read(Pcm::Float(8, true), &0.25_f64.to_le_bytes()), [0.25]);
    }

    #[test]
    fn the_orders_put_every_channel_where_a_wav_file_has_it() {
        // Vorbis 5.1: FL FC FR BL BR LFE.
        let mut frame = [1.0, 3.0, 2.0, 5.0, 6.0, 4.0];
        reorder(&mut frame, [0, 2, 1, 5, 3, 4]);
        assert_eq!(frame, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        // 7.1: FL FC FR SL SR BL BR LFE.
        let mut frame = [1.0, 3.0, 2.0, 7.0, 8.0, 5.0, 6.0, 4.0];
        reorder(&mut frame, [0, 2, 1, 7, 5, 6, 3, 4]);
        assert_eq!(frame, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    }
}
