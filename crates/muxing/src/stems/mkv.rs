//! The audio tracks of a Matroska file, for the stem export, from the
//! crate's reader ([`scan_matroska_reader`]): block payloads are given as
//! ranges of the file and never read here.
//!
//! A track starts on the segment's timeline at its first block's time
//! less its `CodecDelay` (the encoder priming the writer adds to every
//! block time, ADR-0070). Matroska stores times in milliseconds, so a
//! track's start is known to the millisecond only. A block over a second
//! later than the ones before it reach follows time the track leaves out.
//!
//! A WebM file holds Opus or Vorbis, which no decoder here reads: its
//! tracks are listed and refused by name.

use std::io::{Read, Seek};

use openrecord_application::ports::remux::stems::{StemCodec, StemError, StemSample};

use super::{rescale, AudioTrack, Gap, Packet, AAC_FRAME};
use crate::matroska_scan::{scan_matroska_reader, MatroskaReadError, MatroskaTrack};

/// Largest element read whole (the `Tracks`, a cluster's `Timestamp`).
const MAX_ELEMENT: u64 = 64 << 20;
/// `TrackType` of an audio track.
const AUDIO: u64 = 2;

/// The codec of `track`.
fn codec(track: &MatroskaTrack) -> StemCodec {
    let pcm = |big_endian, float| {
        let sample = match (float, track.bit_depth) {
            (false, Some(8)) => StemSample::U8,
            (false, Some(16)) => StemSample::I16,
            (false, Some(24)) => StemSample::I24,
            (false, Some(32)) => StemSample::I32,
            (true, Some(32)) => StemSample::F32,
            (true, Some(64)) => StemSample::F64,
            _ => return StemCodec::Other(track.codec_id.clone()),
        };
        StemCodec::Pcm { sample, big_endian }
    };
    match track.codec_id.as_str() {
        "A_AAC" => StemCodec::Aac {
            config: track.codec_private.clone().unwrap_or_default(),
        },
        "A_PCM/INT/LIT" => pcm(false, false),
        "A_PCM/INT/BIG" => pcm(true, false),
        "A_PCM/FLOAT/IEEE" => pcm(false, true),
        "A_FLAC" => StemCodec::Flac,
        "A_OPUS" => StemCodec::Opus,
        other => StemCodec::Other(other.to_owned()),
    }
}

/// The audio tracks of the Matroska or WebM file `input`, `file_len`
/// bytes long.
pub(super) fn audio_tracks<R: Read + Seek>(
    input: &mut R,
    file_len: u64,
) -> Result<Vec<AudioTrack>, StemError> {
    let scan = scan_matroska_reader(input, MAX_ELEMENT).map_err(|error| match error {
        MatroskaReadError::Io(_) => StemError::Unreadable,
        MatroskaReadError::Scan(_) | MatroskaReadError::TooLarge => StemError::SourceUnsupported,
    })?;
    if (scan.readable_len as u64) < file_len {
        return Err(StemError::NotFinished);
    }
    let scale = i128::from(scan.timestamp_scale_ns);
    scan.tracks
        .iter()
        .filter(|track| track.track_type == AUDIO)
        .map(|track| {
            let codec = codec(track);
            let channels = u16::try_from(track.channels.unwrap_or(1))
                .map_err(|_| StemError::SourceUnsupported)?;
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let sample_rate = track
                .sampling_frequency
                .filter(|rate| (1.0..=f64::from(u32::MAX)).contains(rate))
                .map_or(0, |rate| rate.round() as u32);
            if sample_rate == 0 {
                return Err(StemError::SourceUnsupported);
            }
            let blocks: Vec<_> = scan
                .blocks
                .iter()
                .filter(|block| block.track == track.number)
                .collect();
            let packets: Vec<Packet> = blocks
                .iter()
                .map(|block| {
                    Ok(Packet {
                        offset: block.payload.start as u64,
                        size: u32::try_from(block.payload.len())
                            .map_err(|_| StemError::SourceUnsupported)?,
                    })
                })
                .collect::<Result<_, StemError>>()?;
            let rate = i128::from(sample_rate);
            let length = |packet: &Packet| match &codec {
                StemCodec::Aac { .. } => AAC_FRAME,
                StemCodec::Pcm { sample, .. } => {
                    u64::from(packet.size)
                        / (u64::from(sample.bytes()) * u64::from(channels.max(1)))
                }
                _ => 0,
            };
            let mut gaps = Vec::new();
            let mut media_frames = 0_u64;
            let first = blocks.first().map_or(0, |block| block.time);
            for (index, (block, packet)) in blocks.iter().zip(&packets).enumerate() {
                let since = i128::from(block.time) - i128::from(first);
                let at = rescale(since.saturating_mul(scale), 1_000_000_000, rate);
                let at = u64::try_from(at).unwrap_or(0);
                // Not for a codec whose packets have no known length here:
                // it is not exported.
                if length(packet) > 0 && at.saturating_sub(media_frames) > u64::from(sample_rate) {
                    gaps.push(Gap {
                        packet: index,
                        from: media_frames,
                        to: at,
                    });
                    media_frames = at;
                }
                media_frames = media_frames.saturating_add(length(packet));
            }
            let start = blocks.first().map_or(0, |block| {
                let nanos = i128::from(block.time) * scale - i128::from(track.codec_delay_ns);
                rescale(nanos, 1_000_000_000, rate)
            });
            Ok(AudioTrack {
                label: track.name.clone().unwrap_or_default().trim().to_owned(),
                codec,
                sample_rate,
                channels,
                packets,
                gaps,
                media_frames,
                start: i64::try_from(start).map_err(|_| StemError::SourceUnsupported)?,
            })
        })
        .collect()
}
