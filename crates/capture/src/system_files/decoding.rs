//! The decoders of a stream's own packets, for Instant Delay (ADR-0301):
//! those of the files, behind the ports of the application.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use bytes::Bytes;
use openrecord_application::ports::decoding::{
    AudioDecoding, DecodeError, DecodedVideo, VideoDecoder, VideoDecoding,
};
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoderConfig, EncodedPacket, PacketFraming, VideoCodec,
};
use openrecord_application::ports::live_audio::{AudioDecoder, LiveAudioError};
use openrecord_media_core::bitstream::split_length_prefixed;
use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

use super::media::{Codec, Layout, Packet, Track};
use super::sound::decoders::{self, PacketDecoder};
use super::video::{self, Picture, PictureDecoder};

/// Opens the decoders of a stream's pictures.
#[derive(Debug, Clone, Copy)]
pub(super) struct StreamVideoDecoding;

impl VideoDecoding for StreamVideoDecoding {
    fn open(&self, video: &DecodedVideo) -> Result<Box<dyn VideoDecoder>, DecodeError> {
        let codec = match video.codec {
            VideoCodec::H264 => Codec::H264,
            VideoCodec::Hevc => Codec::Hevc,
            VideoCodec::Av1 => Codec::Av1,
            VideoCodec::Vp8 => Codec::OtherVideo(Some("VP8")),
            VideoCodec::Vp9 => Codec::OtherVideo(Some("VP9")),
        };
        let mut track = Track::new(codec);
        track.size = (video.width, video.height);
        track.setup = video.codec_config.as_deref().unwrap_or(&[]).to_vec();
        if matches!(codec, Codec::H264 | Codec::Hevc) {
            track.layout = Layout::StartCodes;
        }
        let decoder = video::open(&track).map_err(DecodeError::Unsupported)?;
        Ok(Box::new(StreamVideo {
            decoder,
            color_space: video.color_space,
            times: BTreeMap::new(),
        }))
    }
}

/// An open decoder of a stream's pictures.
struct StreamVideo {
    decoder: Box<dyn PictureDecoder>,
    color_space: ColorSpace,
    /// The time of each packet as it was given, by its nanoseconds.
    times: BTreeMap<i64, Timestamp>,
}

impl fmt::Debug for StreamVideo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StreamVideo").finish_non_exhaustive()
    }
}

fn failed(what: &'static str) -> DecodeError {
    DecodeError::Failed(what.to_owned())
}

/// `data` with start codes in the place of lengths of four bytes.
fn with_start_codes(data: &[u8]) -> Result<Vec<u8>, DecodeError> {
    let units = split_length_prefixed(data).map_err(|_| failed("a packet cut short"))?;
    let mut out = Vec::with_capacity(data.len());
    for unit in units {
        out.extend_from_slice(&[0, 0, 0, 1]);
        out.extend_from_slice(unit);
    }
    Ok(out)
}

impl StreamVideo {
    fn frame(&mut self, picture: &Picture) -> Result<VideoFrame, DecodeError> {
        let planes = picture.surface.planes();
        let planes = planes.ok_or_else(|| failed("a picture that cannot be read"))?;
        let (width, height) = picture.size;
        let bytes = if planes.ten { 2 } else { 1 };
        // Rows without a gap, as the frames of the CPU have them.
        let row = width as usize * bytes;
        let chroma_row = (width as usize).div_ceil(2) * 2 * bytes;
        let mut data = Vec::with_capacity(row * height as usize * 3 / 2);
        let luma = planes.luma.chunks(planes.luma_pitch);
        let chroma = planes.chroma.chunks(planes.chroma_pitch);
        for line in luma.take(height as usize) {
            data.extend_from_slice(line.get(..row).ok_or_else(|| failed("a short row"))?);
        }
        for line in chroma.take((height as usize).div_ceil(2)) {
            data.extend_from_slice(
                line.get(..chroma_row)
                    .ok_or_else(|| failed("a short row"))?,
            );
        }
        let pts = self.times.get(&picture.at).copied();
        // Those before are of pictures given, or never to be.
        self.times = self.times.split_off(&picture.at);
        self.times.remove(&picture.at);
        Ok(VideoFrame::Cpu {
            format: if planes.ten {
                PixelFormat::P010
            } else {
                PixelFormat::Nv12
            },
            width,
            height,
            stride: u32::try_from(row).unwrap_or(0),
            data: Arc::from(data),
            color_space: self.color_space,
            pts: pts.unwrap_or(Timestamp::from_nanos(picture.at)),
        })
    }
}

impl VideoDecoder for StreamVideo {
    fn feed(&mut self, packet: &EncodedPacket) -> Result<(), DecodeError> {
        let ns = |time: Timestamp| time.as_nanos().map_err(|_| failed("a time past 64 bits"));
        let at = ns(packet.pts)?;
        self.times.insert(at, packet.pts);
        let data = match packet.framing {
            PacketFraming::LengthPrefixed4 => with_start_codes(&packet.data)?,
            _ => packet.data.to_vec(),
        };
        self.decoder
            .send(&Packet {
                at,
                from: Some(ns(packet.dts)?),
                lasts: None,
                key: packet.is_keyframe,
                padding: 0,
                data,
            })
            .map_err(failed)
    }

    fn drain(&mut self, out: &mut Vec<VideoFrame>) -> Result<(), DecodeError> {
        while let Some(picture) = self.decoder.receive().map_err(failed)? {
            out.push(self.frame(&picture)?);
        }
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<VideoFrame>) -> Result<(), DecodeError> {
        self.decoder.finish().map_err(failed)?;
        self.drain(out)
    }
}

/// Opens the decoders of a stream's sound.
#[derive(Debug, Clone, Copy)]
pub(super) struct StreamAudioDecoding;

impl AudioDecoding for StreamAudioDecoding {
    fn open(
        &self,
        config: &AudioEncoderConfig,
        record: Option<&Bytes>,
    ) -> Result<Box<dyn AudioDecoder>, LiveAudioError> {
        let refused = |why: &str| LiveAudioError::Open(why.to_owned());
        let codec = match config.codec {
            AudioCodec::Aac => Codec::Aac,
            AudioCodec::Opus => Codec::Opus,
            AudioCodec::Flac => Codec::Flac,
            AudioCodec::Pcm => return Err(refused("uncompressed sound needs no decoder")),
        };
        let mut track = Track::new(codec);
        track.rate = config.sample_rate;
        track.channels = u16::from(config.channels);
        track.setup = record.map_or_default(|record| record.to_vec());
        if track.setup.is_empty() && codec != Codec::Opus {
            return Err(refused("the track has no configuration"));
        }
        let decoder = decoders::open(&track);
        Ok(Box::new(StreamSound {
            decoder: decoder.ok_or_else(|| refused("nothing here decodes this sound"))?,
            rate: config.sample_rate,
            channels: usize::from(config.channels),
        }))
    }
}

/// An open decoder of a stream's sound.
#[derive(Debug)]
struct StreamSound {
    decoder: Box<dyn PacketDecoder>,
    rate: u32,
    channels: usize,
}

impl AudioDecoder for StreamSound {
    fn decode(&mut self, frame: &[u8], out: &mut Vec<f32>) -> Result<(), LiveAudioError> {
        let failed = |why: &str| LiveAudioError::Decode(why.to_owned());
        let first = out.len();
        let format = self.decoder.decode(frame, out).map_err(failed)?;
        if format.is_some_and(|format| format.rate != self.rate || format.channels != self.channels)
        {
            out.truncate(first);
            return Err(failed("sound of another rate or count of channels"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
