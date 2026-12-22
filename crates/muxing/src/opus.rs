//! Opus in the containers this crate writes (ADR-0310).
//!
//! The encoder hands out one record, the `OpusHead` identification header
//! of RFC 7845, section 5.1. Matroska and WebM keep it as it is, but for
//! the pre-skip; MP4 stores the same fields in a `dOps` box, big-endian,
//! inside an `Opus` sample entry, as "Encapsulation of Opus in ISO Base
//! Media File Format" describes it. That document was not read while
//! writing this module: the layout follows its widely published structure,
//! and FFmpeg reads and decodes the files in the tests.
//!
//! - **Pre-skip**: always the track's priming, so that the record, the
//!   MP4 edit list and Matroska's `CodecDelay` say the same. A recording
//!   split in files starts the later ones in mid-stream, without priming.
//! - **Pre-roll**: a decoder needs 80 ms of packets before the one it is
//!   asked for. Matroska says it in `SeekPreRoll`, MP4 in a `roll` sample
//!   group.
//! - **Padding**: how much of the last packet is not sound, from the end
//!   mark the encoder sends
//!   ([`EncodedPacket::audio_end`](openrecord_application::ports::encoding::EncodedPacket::audio_end)):
//!   a `DiscardPadding` in Matroska; in a classic MP4, an edit that stops
//!   where the sound does, in a movie timescale of 48 kHz so that it can say
//!   it to the sample, over a last sample that keeps its whole length, as
//!   FFmpeg writes and reads it; in a fragmented MP4, whose edit list is
//!   written before the sound is known, a shorter last sample.

use openrecord_application::ports::muxing::AudioTrackConfig;

use crate::boxes::{write_box, write_full_box, Put};

/// Opus runs on a 48 kHz clock in every container.
pub(crate) const CLOCK_HZ: u32 = 48_000;
/// How long an Opus decoder needs to converge after a seek (RFC 7845,
/// section 4.6), in samples of the 48 kHz clock: 80 ms.
const PRE_ROLL_SAMPLES: u32 = 3_840;
/// Bytes of an `OpusHead` up to its channel mapping family.
const HEAD_LEN: usize = 19;

/// Check that `record` is an `OpusHead` for a track of `channels`
/// channels.
pub(crate) fn check_record(record: &[u8], channels: u8) -> Result<(), &'static str> {
    if !record.starts_with(b"OpusHead") {
        return Err("Opus track needs the OpusHead identification header from the encoder");
    }
    // The major version is the high half of the byte: 0 today.
    if record.len() < HEAD_LEN || record[8] >> 4 != 0 {
        return Err("Opus track needs a whole OpusHead of version 1");
    }
    if record[9] != channels {
        return Err("the OpusHead and the track name different channel counts");
    }
    let mapped = record[18] == 0 && channels <= 2
        || record[18] != 0 && record.len() == HEAD_LEN + 2 + usize::from(channels);
    if mapped {
        Ok(())
    } else {
        Err("the OpusHead does not map the track's channels")
    }
}

/// `track`'s record with its priming as the pre-skip.
pub(crate) fn record(track: &AudioTrackConfig) -> Vec<u8> {
    let mut record = track.codec_config.as_deref().unwrap_or_default().to_vec();
    if let Some(pre_skip) = record.get_mut(10..12) {
        let priming = u16::try_from(track.priming_samples).unwrap_or(u16::MAX);
        pre_skip.copy_from_slice(&priming.to_le_bytes());
    }
    record
}

/// The `Opus` audio sample entry of `track`, whose record
/// [`check_record`] took, with its `dOps` box.
pub(crate) fn write_entry(out: &mut Vec<u8>, track: &AudioTrackConfig) {
    let record = record(track);
    write_box(out, *b"Opus", |out| {
        out.extend_from_slice(&[0; 6]);
        out.put_u16(1); // data_reference_index
        out.extend_from_slice(&[0; 8]); // reserved
        out.put_u16(u16::from(track.channels));
        out.put_u16(16); // samplesize
        out.put_u16(0); // pre_defined
        out.put_u16(0); // reserved
        out.put_u32(CLOCK_HZ << 16);
        write_box(out, *b"dOps", |out| {
            let Some(head) = record.get(..HEAD_LEN) else {
                return;
            };
            out.push(0); // version
            out.push(head[9]); // OutputChannelCount
            out.extend([head[11], head[10]]); // PreSkip
            out.extend([head[15], head[14], head[13], head[12]]); // InputSampleRate
            out.extend([head[17], head[16]]); // OutputGain
            out.extend_from_slice(&record[18..]); // the channel mapping: bytes
        });
    });
}

/// The `sgpd` box of an Opus track of `frame_samples` samples per packet:
/// one `roll` description, going back the packets of the pre-roll.
pub(crate) fn write_roll_description(out: &mut Vec<u8>, frame_samples: u32) {
    let packets = PRE_ROLL_SAMPLES.div_ceil(frame_samples.max(1));
    let distance = -i16::try_from(packets).unwrap_or(i16::MAX);
    write_full_box(out, *b"sgpd", 1, 0, |out| {
        out.extend_from_slice(b"roll");
        out.put_u32(2); // default_length
        out.put_u32(1); // entry_count
        out.extend_from_slice(&distance.to_be_bytes());
    });
}

/// The `sbgp` box that puts the next `samples` samples in the `roll`
/// group [`write_roll_description`] describes.
pub(crate) fn write_roll_group(out: &mut Vec<u8>, samples: u32) {
    write_full_box(out, *b"sbgp", 0, 0, |out| {
        out.extend_from_slice(b"roll");
        out.put_u32(1); // entry_count
        out.put_u32(samples);
        out.put_u32(1); // group_description_index
    });
}

/// Samples at 48 kHz an Opus packet starting with `head` decodes to (RFC
/// 6716, section 3.1); `None` when it is cut short.
pub(crate) fn packet_samples(head: &[u8]) -> Option<u32> {
    let toc = *head.first()?;
    let frame = match toc >> 3 {
        config @ 0..=11 => [480, 960, 1_920, 2_880][usize::from(config & 3)],
        config @ 12..=15 => [480, 960][usize::from(config & 1)],
        config => [120, 240, 480, 960][usize::from(config & 3)],
    };
    let frames = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(head.get(1)? & 0x3F),
    };
    Some(frame * frames)
}

/// How long the last packet of an audio track lasts, in track ticks: a
/// whole one of `frame` ticks, or up to `end`, where the encoder said the
/// sound ends, when that is inside the packet starting at `start`.
pub(crate) fn last_packet_ticks(start: i64, frame: i64, end: Option<i64>) -> i64 {
    match end {
        Some(end) if (start + 1..start + frame).contains(&end) => end - start,
        _ => frame,
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use openrecord_application::ports::encoding::AudioCodec;

    use super::*;

    fn track(channels: u8, record: &[u8], priming: u32) -> AudioTrackConfig {
        AudioTrackConfig {
            codec: AudioCodec::Opus,
            sample_rate: CLOCK_HZ,
            channels,
            timescale: CLOCK_HZ,
            codec_config: Some(Bytes::copy_from_slice(record)),
            priming_samples: priming,
            frame_samples: 960,
            name: "Voice".into(),
            language: *b"und",
            default: true,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        }
    }

    /// Stereo, 312 samples of pre-skip, 48 kHz, gain -256.
    const STEREO: [u8; 19] = *b"OpusHead\x01\x02\x38\x01\x80\xBB\x00\x00\x00\xFF\x00";

    #[test]
    fn the_entry_matches_a_hand_built_vector() {
        let mut out = Vec::new();
        write_entry(&mut out, &track(2, &STEREO, 312));
        #[rustfmt::skip]
        let expected: Vec<u8> = vec![
            0, 0, 0, 55, b'O', b'p', b'u', b's',
            0, 0, 0, 0, 0, 0, // reserved
            0, 1, // data_reference_index
            0, 0, 0, 0, 0, 0, 0, 0, // reserved
            0, 2, // channelcount
            0, 16, // samplesize
            0, 0, 0, 0, // pre_defined, reserved
            0xBB, 0x80, 0, 0, // samplerate 48000.0
            0, 0, 0, 19, b'd', b'O', b'p', b's',
            0, // version
            2, // OutputChannelCount
            0x01, 0x38, // PreSkip 312
            0, 0, 0xBB, 0x80, // InputSampleRate
            0xFF, 0x00, // OutputGain
            0, // ChannelMappingFamily
        ];
        assert_eq!(out, expected);
    }

    #[test]
    fn a_surround_record_keeps_its_mapping_and_the_pre_skip_follows_the_priming() {
        let mut head = b"OpusHead\x01\x06\x38\x01\x80\xBB\x00\x00\x00\x00".to_vec();
        head.extend_from_slice(&[1, 4, 2, 0, 4, 1, 2, 3, 5]);
        assert_eq!(check_record(&head, 6), Ok(()));
        let mut out = Vec::new();
        write_entry(&mut out, &track(6, &head, 0));
        assert_eq!(&out[25..26], &[6], "channelcount");
        assert!(out.ends_with(&[1, 4, 2, 0, 4, 1, 2, 3, 5]));
        let dops = out.len() - 9 - 10;
        assert_eq!(
            out[dops..dops + 4],
            [0, 6, 0, 0],
            "no pre-skip in mid-stream"
        );
        assert_eq!(record(&track(6, &head, 0))[10..12], [0, 0]);
        assert_eq!(record(&track(6, &head, 312)), head);
    }

    #[test]
    fn a_record_that_does_not_describe_the_track_is_refused() {
        assert_eq!(check_record(&STEREO, 2), Ok(()));
        assert!(check_record(b"", 2).unwrap_err().contains("OpusHead"));
        assert!(check_record(&STEREO[..18], 2).is_err(), "cut short");
        assert!(check_record(&STEREO, 1).is_err(), "another channel count");
        let mut newer = STEREO;
        newer[8] = 0x10;
        assert!(check_record(&newer, 2).is_err(), "another major version");
        let mut surround = STEREO;
        surround[9] = 6;
        assert!(check_record(&surround, 6).is_err(), "no mapping for 5.1");
    }

    #[test]
    fn the_roll_group_goes_back_eighty_milliseconds() {
        for (frame, distance) in [(960, -4_i16), (480, -8), (2_880, -2)] {
            let mut out = Vec::new();
            write_roll_description(&mut out, frame);
            assert_eq!(&out[4..8], b"sgpd");
            assert_eq!(out[out.len() - 2..], distance.to_be_bytes(), "{frame}");
        }
        let mut out = Vec::new();
        write_roll_group(&mut out, 50);
        assert_eq!(out[out.len() - 8..], [0, 0, 0, 50, 0, 0, 0, 1]);
    }

    #[test]
    fn packets_say_how_long_they_last() {
        // CELT full band, 20 ms: one frame, two, then a counted three.
        assert_eq!(packet_samples(&[0xFC]), Some(960));
        assert_eq!(packet_samples(&[0xFD]), Some(1_920));
        assert_eq!(packet_samples(&[0xFF, 0x03]), Some(2_880));
        assert_eq!(packet_samples(&[0xFF]), None);
        assert_eq!(packet_samples(&[]), None);
        // SILK 60 ms, hybrid 10 ms, CELT 2.5 ms.
        assert_eq!(packet_samples(&[3 << 3]), Some(2_880));
        assert_eq!(packet_samples(&[12 << 3]), Some(480));
        assert_eq!(packet_samples(&[16 << 3]), Some(120));
    }

    #[test]
    fn the_last_packet_is_cut_only_by_an_end_inside_it() {
        assert_eq!(last_packet_ticks(960, 960, None), 960);
        assert_eq!(last_packet_ticks(960, 960, Some(1_000)), 40);
        assert_eq!(last_packet_ticks(960, 960, Some(1_920)), 960);
        assert_eq!(last_packet_ticks(960, 960, Some(960)), 960);
        assert_eq!(last_packet_ticks(960, 960, Some(10)), 960);
    }
}
