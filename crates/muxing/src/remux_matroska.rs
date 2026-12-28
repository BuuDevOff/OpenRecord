//! Remux a finished Matroska or WebM recording into a classic MP4
//! (`TASK.md` 8.7), the way [`plan_defragment`](super::plan_defragment)
//! does a fragmented MP4: the same [`Defragmented`] plan, written by
//! [`write_defragmented`](super::write_defragmented) with the `moov`
//! first and every block's payload copied as it is.
//!
//! The file is read through [`scan_matroska_reader`]: its tracks and the
//! place of every block, never the payloads. Each track becomes the
//! track config the MP4 writers take (the `CodecPrivate` is the `avcC`,
//! `hvcC` or `av1C` record, or the AAC `AudioSpecificConfig`), and the
//! sample descriptions come from the fragmented MP4 writer's init
//! segment, so the classic file describes its tracks as a recording in
//! MP4 would. Classic MP4 holds what the codec matrix lets it hold
//! (AV1, H.264, HEVC, AAC and Opus): a track of another codec is refused.
//!
//! Timing: Matroska keeps presentation times only, in ticks of its
//! `TimestampScale` (milliseconds in Open Record's files). Video times
//! are snapped to whole frames of the track's `DefaultDuration` when
//! every block lies within half a tick of one, and kept to the tick
//! otherwise; decoding times are the presentation times in order, moved
//! earlier by as much as B-frames need, and an edit starts the
//! presentation at the first picture. The last picture lasts the
//! `DefaultDuration` (or the picture before it). Audio samples last one
//! AAC frame or Opus packet each from the first block's time, but for
//! what a `DiscardPadding` leaves out of the last, and the `CodecDelay` is
//! the priming the edit skips; a block more than a tick away from its
//! place leaves time out, which a classic MP4 cannot say, and is refused
//! as a gap. Time 0 of the segment is time 0 of the movie.

use std::io::{Read, Seek, SeekFrom};

use bytes::Bytes;
use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
use openrecord_application::ports::muxing::{
    check_tracks, AudioTrackConfig, Container, TrackConfig, VideoTrackConfig,
};
use openrecord_media_core::{
    ColorPrimaries, ColorRange, ColorSpace, FrameRate, MatrixCoefficients, TransferFunction,
};

use super::{
    children, find, read_movie, DefragmentError, Defragmented, Parts, Result, Run, Sample,
};
use crate::fmp4_multitrack::init_segment;
use crate::matroska_scan::{
    scan_matroska_reader, MatroskaBlock, MatroskaReadError, MatroskaScan, MatroskaTrack,
};
use crate::opus;

/// The first bytes of an EBML file: the ID of its header.
pub(crate) const EBML_MAGIC: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];
/// Timescale of the video track in the new file.
const VIDEO_TIMESCALE: u32 = 90_000;
/// Largest element read: a cluster, the `Tracks`.
const MAX_ELEMENT: u64 = 256 << 20;
/// Nanoseconds per second.
const NANOS: i128 = 1_000_000_000;
/// A picture's length when the track says nothing of it: 1/30 s.
const FALLBACK_FRAME_NS: u64 = 33_333_333;

/// `value` ns in ticks of `timescale`, to the nearest.
fn to_ticks(value: i128, timescale: u32) -> i128 {
    (value * i128::from(timescale) + NANOS / 2).div_euclid(NANOS)
}

fn narrow<T: TryFrom<i128>>(value: i128) -> Result<T> {
    T::try_from(value).map_err(|_| DefragmentError::Unsupported("a time out of range"))
}

fn read_error(error: MatroskaReadError) -> DefragmentError {
    match error {
        MatroskaReadError::Io(error) => DefragmentError::from(error),
        MatroskaReadError::Scan(_) => DefragmentError::Malformed("a Matroska element"),
        MatroskaReadError::TooLarge => {
            DefragmentError::Unsupported("a Matroska element too large to read")
        }
    }
}

/// Read `input`, a finished Matroska or WebM file, and plan its classic
/// MP4. Reads only.
///
/// # Errors
///
/// Why it cannot be remuxed; see the module documentation.
pub fn plan_matroska_remux<R: Read + Seek>(input: &mut R) -> Result<Defragmented> {
    matroska_parts(input)?.plan()
}

/// Read `input`, a finished Matroska or WebM file, as the tracks and the
/// runs of an MP4.
pub(super) fn matroska_parts<R: Read + Seek>(input: &mut R) -> Result<Parts> {
    let scan = scan_matroska_reader(input, MAX_ELEMENT).map_err(read_error)?;
    let file_len = input.seek(SeekFrom::End(0))?;
    if (scan.readable_len as u64) < file_len {
        return Err(DefragmentError::Truncated);
    }
    // The video track first, as the MP4 writers want it.
    let mut order: Vec<&MatroskaTrack> = scan.tracks.iter().collect();
    order.sort_by_key(|track| track.track_type != 1);
    if order.is_empty() {
        return Err(DefragmentError::Malformed("no track"));
    }
    let mut default_taken = false;
    let mut configs = order
        .iter()
        .map(|track| track_config(track, &mut default_taken))
        .collect::<Result<Vec<_>>>()?;
    for (track, config) in order.iter().zip(&mut configs) {
        if let TrackConfig::Audio(audio) = config {
            if audio.codec == AudioCodec::Opus {
                audio.frame_samples = opus_frame_samples(input, &scan, track.number)?;
            }
        }
    }
    if check_tracks(Container::Mp4, &configs).is_err() {
        return Err(DefragmentError::Unsupported(
            "a codec classic MP4 does not hold",
        ));
    }
    let init = init_segment(configs.clone(), scan.created)
        .map_err(|_| DefragmentError::Unsupported("tracks the MP4 writers refuse"))?;
    let boxes = children(&init)?;
    let ftyp = find(&boxes, *b"ftyp")
        .ok_or(DefragmentError::Malformed("no ftyp"))?
        .payload
        .to_vec();
    let moov = find(&boxes, *b"moov")
        .ok_or(DefragmentError::Malformed("no moov"))?
        .payload
        .to_vec();
    let mut movie = read_movie(moov)?;

    let mut runs = Vec::with_capacity(scan.blocks.len());
    let mut blocks: Vec<Vec<&MatroskaBlock>> = vec![Vec::new(); order.len()];
    for block in &scan.blocks {
        let index = order
            .iter()
            .position(|track| track.number == block.track)
            .ok_or(DefragmentError::Malformed("a block of an unknown track"))?;
        blocks[index].push(block);
        runs.push(Run {
            track: index,
            source: block.payload.start as u64,
            len: block.payload.len() as u64,
            count: 1,
        });
    }
    for (index, config) in configs.iter().enumerate() {
        let track = &mut movie.tracks[index];
        match config {
            TrackConfig::Video(_) => video_samples(&scan, order[index], &blocks[index], track)?,
            TrackConfig::Audio(audio) => {
                audio_samples(&scan, audio, &blocks[index], track)?;
            }
        }
    }
    Ok(Parts {
        ftyp,
        movie,
        runs,
        source_len: file_len,
    })
}

/// The codec record of `track`: its `CodecPrivate`.
fn record(track: &MatroskaTrack) -> Result<Bytes> {
    track
        .codec_private
        .as_ref()
        .filter(|record| !record.is_empty())
        .map(|record| Bytes::copy_from_slice(record))
        .ok_or(DefragmentError::Unsupported(
            "a track without its codec record",
        ))
}

/// The track config the MP4 writers take for `track`.
fn track_config(track: &MatroskaTrack, default_taken: &mut bool) -> Result<TrackConfig> {
    match track.track_type {
        1 => video_config(track).map(TrackConfig::Video),
        2 => audio_config(track, default_taken).map(TrackConfig::Audio),
        _ => Err(DefragmentError::Unsupported(
            "a track neither video nor audio",
        )),
    }
}

fn video_config(track: &MatroskaTrack) -> Result<VideoTrackConfig> {
    let codec = match track.codec_id.as_str() {
        "V_MPEG4/ISO/AVC" => VideoCodec::H264,
        "V_MPEGH/ISO/HEVC" => VideoCodec::Hevc,
        "V_AV1" => VideoCodec::Av1,
        "V_VP8" => VideoCodec::Vp8,
        "V_VP9" => VideoCodec::Vp9,
        _ => {
            return Err(DefragmentError::Unsupported(
                "a video codec of another kind",
            ))
        }
    };
    let size = |value: Option<u64>| {
        value
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
            .ok_or(DefragmentError::Malformed("a video track without its size"))
    };
    let frame_rate = track
        .default_duration_ns
        .and_then(|ns| u32::try_from(ns).ok())
        .filter(|ns| *ns > 0)
        .map_or(FrameRate::FPS_30, |ns| FrameRate {
            num: 1_000_000_000,
            den: ns,
        });
    Ok(VideoTrackConfig {
        codec,
        width: size(track.pixel_width)?,
        height: size(track.pixel_height)?,
        frame_rate,
        timescale: VIDEO_TIMESCALE,
        codec_config: match codec {
            VideoCodec::Vp8 | VideoCodec::Vp9 => None,
            _ => Some(record(track)?),
        },
        color_space: color_space(track),
    })
}

/// An audio track's config; the first track Matroska calls default is the
/// only default one.
fn audio_config(track: &MatroskaTrack, default_taken: &mut bool) -> Result<AudioTrackConfig> {
    let codec = match track.codec_id.as_str() {
        "A_AAC" => AudioCodec::Aac,
        "A_OPUS" => AudioCodec::Opus,
        "A_FLAC" => AudioCodec::Flac,
        id if id.starts_with("A_PCM/") => AudioCodec::Pcm,
        _ => {
            return Err(DefragmentError::Unsupported(
                "an audio codec of another kind",
            ))
        }
    };
    let sample_rate = track
        .sampling_frequency
        .filter(|rate| rate.fract() == 0.0 && *rate >= 1.0 && *rate <= 65_535.0)
        .ok_or(DefragmentError::Unsupported(
            "an audio sample rate MP4 cannot hold",
        ))?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // checked above
    let sample_rate = sample_rate as u32;
    let channels = track
        .channels
        .and_then(|channels| u8::try_from(channels).ok())
        .filter(|channels| *channels > 0)
        .ok_or(DefragmentError::Malformed(
            "an audio track without channels",
        ))?;
    let (codec_config, frame_samples) = match codec {
        AudioCodec::Aac => {
            let config = record(track)?;
            let frame = aac_frame_samples(&config)?;
            (Some(config), frame)
        }
        // Its packets say how long they last: read after this.
        AudioCodec::Opus => (Some(record(track)?), 960),
        // Refused by the codec matrix before it matters.
        AudioCodec::Flac | AudioCodec::Pcm => (None, 1_024),
    };
    let priming = to_ticks(i128::from(track.codec_delay_ns), sample_rate);
    let language = track
        .language
        .as_deref()
        .and_then(|language| <[u8; 3]>::try_from(language.as_bytes()).ok())
        .filter(|code| code.iter().all(u8::is_ascii_lowercase))
        .unwrap_or(*b"und");
    let default = track.default && !*default_taken;
    *default_taken |= default;
    Ok(AudioTrackConfig {
        codec,
        sample_rate,
        channels,
        timescale: sample_rate,
        codec_config,
        priming_samples: narrow(priming)?,
        frame_samples,
        name: track.name.clone().unwrap_or_default(),
        language,
        default,
        avg_bitrate: 0,
        max_bitrate: 0,
    })
}

/// Samples per packet of the Opus track `number`, from its first packet:
/// the only bytes of a payload the plan reads. 960 without a packet.
fn opus_frame_samples<R: Read + Seek>(
    input: &mut R,
    scan: &MatroskaScan,
    number: u64,
) -> Result<u32> {
    let Some(first) = scan.blocks.iter().find(|block| block.track == number) else {
        return Ok(960);
    };
    let mut head = [0; 2];
    let len = first.payload.len().min(head.len());
    input.seek(SeekFrom::Start(first.payload.start as u64))?;
    input.read_exact(&mut head[..len])?;
    opus::packet_samples(&head[..len])
        .filter(|samples| *samples > 0)
        .ok_or(DefragmentError::Malformed("an Opus packet"))
}

/// Samples per AAC frame from the `AudioSpecificConfig`: 1024, or 960
/// when its `frameLengthFlag` says so. HE-AAC is refused: its frames
/// last twice as long at the output rate Matroska gives.
fn aac_frame_samples(config: &[u8]) -> Result<u32> {
    let mut bits = config
        .iter()
        .flat_map(|byte| (0..8).rev().map(move |bit| (byte >> bit) & 1));
    let mut read = |count: u32| -> Result<u32> {
        (0..count).try_fold(0_u32, |value, _| {
            bits.next()
                .map(|bit| (value << 1) | u32::from(bit))
                .ok_or(DefragmentError::Malformed("AudioSpecificConfig"))
        })
    };
    let mut object = read(5)?;
    if object == 31 {
        object = 32 + read(6)?;
    }
    if matches!(object, 5 | 29) {
        return Err(DefragmentError::Unsupported("HE-AAC audio"));
    }
    if read(4)? == 0xF {
        read(24)?;
    }
    read(4)?; // channelConfiguration
    Ok(if read(1)? == 1 { 960 } else { 1_024 })
}

/// The track's colour, BT.709 SDR where it says nothing.
fn color_space(track: &MatroskaTrack) -> ColorSpace {
    let Some(colour) = track.colour else {
        return ColorSpace::BT709_SDR;
    };
    color_of(
        [colour.primaries, colour.transfer, colour.matrix],
        match colour.range {
            Some(2) => Some(ColorRange::Full),
            Some(1) => Some(ColorRange::Limited),
            _ => None,
        },
    )
}

/// The colours of the H.273 codes of the primaries, the transfer and the
/// matrix; BT.709 for a code that is missing or not known.
pub(super) fn color_of(codes: [Option<u64>; 3], range: Option<ColorRange>) -> ColorSpace {
    let mut space = ColorSpace::BT709_SDR;
    let [primaries, transfer, matrix] = codes;
    if let Some(primaries) = primaries.and_then(|code| {
        [
            ColorPrimaries::Bt709,
            ColorPrimaries::Bt601Pal,
            ColorPrimaries::Bt601Ntsc,
            ColorPrimaries::Bt2020,
            ColorPrimaries::DisplayP3,
        ]
        .into_iter()
        .find(|known| u64::from(known.h273_code()) == code)
    }) {
        space.primaries = primaries;
    }
    if let Some(transfer) = transfer.and_then(|code| {
        [
            TransferFunction::Bt709,
            TransferFunction::Linear,
            TransferFunction::Srgb,
            TransferFunction::SmpteSt2084,
            TransferFunction::HlgBt2100,
        ]
        .into_iter()
        .find(|known| u64::from(known.h273_code()) == code)
    }) {
        space.transfer = transfer;
    }
    if let Some(matrix) = matrix.and_then(|code| {
        [
            MatrixCoefficients::Identity,
            MatrixCoefficients::Bt709,
            MatrixCoefficients::Bt601,
            MatrixCoefficients::Bt2020Ncl,
        ]
        .into_iter()
        .find(|known| u64::from(known.h273_code()) == code)
    }) {
        space.matrix = matrix;
    }
    space.range = range.unwrap_or(space.range);
    space
}

/// The video samples of `blocks`, in decoding order.
fn video_samples(
    scan: &MatroskaScan,
    track: &MatroskaTrack,
    blocks: &[&MatroskaBlock],
    out: &mut super::Track,
) -> Result<()> {
    if blocks.is_empty() {
        return Ok(());
    }
    let scale = i128::from(scan.timestamp_scale_ns);
    let mut times: Vec<i128> = blocks
        .iter()
        .map(|block| i128::from(block.time) * scale)
        .collect();
    let frame_ns = track
        .default_duration_ns
        .filter(|ns| *ns > 0)
        .map(i128::from);
    if let Some(frame) = frame_ns {
        // Snap to whole frames when every block lies within half a tick
        // of one: the times the encoder gave, before they were rounded.
        let snapped: Vec<i128> = times
            .iter()
            .map(|ns| (ns + frame / 2).div_euclid(frame) * frame)
            .collect();
        if times
            .iter()
            .zip(&snapped)
            .all(|(ns, snap)| (ns - snap).abs() * 2 <= scale)
        {
            times = snapped;
        }
    }
    let pts: Vec<i128> = times
        .iter()
        .map(|ns| to_ticks(*ns, VIDEO_TIMESCALE))
        .collect();
    let mut sorted = pts.clone();
    sorted.sort_unstable();
    if sorted.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(DefragmentError::Unsupported("two pictures at one time"));
    }
    if sorted[0] < 0 {
        return Err(DefragmentError::Unsupported("a picture before time 0"));
    }
    // How much earlier than its presentation each picture must be
    // decoded: B-frames make it positive.
    let delay = pts
        .iter()
        .zip(&sorted)
        .map(|(pts, dts)| dts - pts)
        .max()
        .unwrap_or(0)
        .max(0);
    let last = frame_ns
        .map(|ns| to_ticks(ns, VIDEO_TIMESCALE))
        .filter(|ticks| *ticks > 0)
        .or_else(|| sorted.windows(2).last().map(|pair| pair[1] - pair[0]))
        .unwrap_or_else(|| to_ticks(i128::from(FALLBACK_FRAME_NS), VIDEO_TIMESCALE));
    // The track's timeline is the segment's moved later by `delay`:
    // decoding starts at the first presentation time, and presentation
    // (time 0 of the segment) at `delay`.
    out.first_dts = Some(narrow(sorted[0])?);
    out.edit = narrow(delay)?;
    out.samples = Vec::with_capacity(blocks.len());
    let mut max_pts = 0;
    for (k, block) in blocks.iter().enumerate() {
        let dts = sorted[k];
        let duration = sorted.get(k + 1).map_or(last, |next| next - dts);
        let offset = pts[k] + delay - dts;
        max_pts = max_pts.max(pts[k] + delay);
        out.samples.push(Sample {
            size: narrow(block.payload.len() as i128)?,
            duration: narrow(duration)?,
            offset: narrow(offset)?,
            sync: block.keyframe,
        });
    }
    out.max_pts = narrow(max_pts)?;
    out.next_dts = narrow(
        sorted[0]
            + out
                .samples
                .iter()
                .map(|s| i128::from(s.duration))
                .sum::<i128>(),
    )?;
    Ok(())
}

/// The audio samples of `blocks`: one frame each from the first block's
/// time, the `CodecDelay` as the priming the edit skips.
fn audio_samples(
    scan: &MatroskaScan,
    config: &AudioTrackConfig,
    blocks: &[&MatroskaBlock],
    out: &mut super::Track,
) -> Result<()> {
    out.edit = i64::from(config.priming_samples);
    let Some(first) = blocks.first() else {
        return Ok(());
    };
    let scale = i128::from(scan.timestamp_scale_ns);
    let rate = i128::from(config.sample_rate);
    let frame = i128::from(config.frame_samples);
    let start_ns = i128::from(first.time) * scale;
    for (k, block) in blocks.iter().enumerate() {
        let expected = start_ns + (k as i128) * frame * NANOS / rate;
        if (i128::from(block.time) * scale - expected).abs() > scale {
            return Err(DefragmentError::Gap { track_id: out.id });
        }
    }
    // The block's time is its first sample's, priming included, plus the
    // delay: the track's timeline counts from the priming of time 0.
    let first_dts: u64 = narrow(to_ticks(start_ns, config.sample_rate))?;
    out.first_dts = Some(first_dts);
    out.samples = blocks
        .iter()
        .map(|block| {
            Ok(Sample {
                size: narrow(block.payload.len() as i128)?,
                duration: config.frame_samples,
                offset: 0,
                sync: true,
            })
        })
        .collect::<Result<_>>()?;
    // The last packet of an Opus track ends where its sound does.
    let padding = blocks.last().map_or(0, |block| {
        to_ticks(i128::from(block.discard_padding_ns), config.sample_rate)
    });
    if let Some(last) = out.samples.last_mut() {
        if (1..frame).contains(&padding) {
            last.duration = narrow(frame - padding)?;
        }
    }
    let count = blocks.len() as i128;
    out.max_pts = narrow(i128::from(first_dts) + (count - 1) * frame)?;
    out.next_dts = u64::try_from(out.stored()).unwrap_or(0) + first_dts;
    Ok(())
}

#[cfg(test)]
#[path = "remux_matroska_tests.rs"]
pub(crate) mod tests;
