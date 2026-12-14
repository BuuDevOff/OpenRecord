//! Boxes of an audio track (ADR-0022): the `mp4a` sample entry with its
//! `esds` descriptor, the `mdhd` language, and the edit list that hides
//! the encoder priming.
//!
//! References: ISO/IEC 14496-12 (ISO base media file format:
//! `AudioSampleEntry`, `mdhd`, `elst`), ISO/IEC 14496-14 (MP4 file
//! format: `MP4AudioSampleEntry`, `esds`), ISO/IEC 14496-1 §7.2.6
//! (`ES_Descriptor`, `DecoderConfigDescriptor`, `SLConfigDescriptor`) and
//! ISO/IEC 14496-3 (`AudioSpecificConfig`). These specifications were not
//! read while writing this module; the layouts follow their widely
//! published structure, and the CI decodes a committed fixture with
//! ffprobe and ffmpeg as the independent check.

use openrecord_application::ports::muxing::AudioTrackConfig;

use crate::boxes::{write_box, write_full_box, Put};

/// `ES_Descriptor` tag (ISO/IEC 14496-1).
const ES_DESCRIPTOR: u8 = 0x03;
/// `DecoderConfigDescriptor` tag.
const DECODER_CONFIG_DESCRIPTOR: u8 = 0x04;
/// `DecoderSpecificInfo` tag.
const DECODER_SPECIFIC_INFO: u8 = 0x05;
/// `SLConfigDescriptor` tag.
const SL_CONFIG_DESCRIPTOR: u8 = 0x06;
/// `objectTypeIndication` of ISO/IEC 14496-3 audio (AAC).
const OBJECT_TYPE_AUDIO_14496_3: u8 = 0x40;
/// `streamType` 5 (audio) << 2, `upStream` 0, reserved bit 1.
const STREAM_TYPE_AUDIO: u8 = (0x05 << 2) | 0x01;
/// Largest AAC frame per channel: 6144 bits (ISO/IEC 14496-3).
const MAX_FRAME_BYTES_PER_CHANNEL: u32 = 6144 / 8;

/// An ISO 639-2/T code packed as `mdhd` stores it: a pad bit, then each
/// letter minus 0x60 in five bits. Anything but three lower-case ASCII
/// letters becomes `und`.
pub(crate) fn pack_language(code: [u8; 3]) -> u16 {
    let code = if code.iter().all(u8::is_ascii_lowercase) {
        code
    } else {
        *b"und"
    };
    code.iter().fold(0_u16, |packed, letter| {
        (packed << 5) | u16::from(letter - 0x60)
    })
}

/// Append an expandable-size descriptor (ISO/IEC 14496-1 §8.3.3):
/// its tag, its size in 7-bit groups with a continuation bit, its body.
fn descriptor(out: &mut Vec<u8>, tag: u8, body: &[u8]) {
    out.push(tag);
    let size = body.len();
    let mut groups = Vec::with_capacity(4);
    let mut rest = size;
    loop {
        groups.push(u8::try_from(rest & 0x7F).unwrap_or(0));
        rest >>= 7;
        if rest == 0 {
            break;
        }
    }
    for (index, group) in groups.iter().rev().enumerate() {
        let more = index + 1 < groups.len();
        out.push(if more { group | 0x80 } else { *group });
    }
    out.extend_from_slice(body);
}

/// The `esds` box: an `ES_Descriptor` holding the decoder configuration
/// (AAC, audio stream, buffer size and bitrates), the
/// `AudioSpecificConfig` as decoder-specific information, and the
/// predefined MP4 `SLConfigDescriptor`.
pub(crate) fn write_esds(out: &mut Vec<u8>, track: &AudioTrackConfig, asc: &[u8]) {
    let mut decoder_config = Vec::with_capacity(13 + 2 + asc.len());
    decoder_config.push(OBJECT_TYPE_AUDIO_14496_3);
    decoder_config.push(STREAM_TYPE_AUDIO);
    let buffer_size = MAX_FRAME_BYTES_PER_CHANNEL * u32::from(track.channels.max(1));
    decoder_config.extend_from_slice(&buffer_size.to_be_bytes()[1..]);
    decoder_config.put_u32(track.max_bitrate.max(track.avg_bitrate));
    decoder_config.put_u32(track.avg_bitrate);
    descriptor(&mut decoder_config, DECODER_SPECIFIC_INFO, asc);

    let mut es = Vec::with_capacity(decoder_config.len() + 16);
    es.put_u16(0); // ES_ID: 0 in MP4 files
    es.push(0); // no dependence, no URL, no OCR stream, priority 0
    descriptor(&mut es, DECODER_CONFIG_DESCRIPTOR, &decoder_config);
    descriptor(&mut es, SL_CONFIG_DESCRIPTOR, &[0x02]); // predefined: MP4

    write_full_box(out, *b"esds", 0, 0, |out| {
        descriptor(out, ES_DESCRIPTOR, &es);
    });
}

/// The `mp4a` audio sample entry: 16-bit samples at the track's rate and
/// channel count, then its `esds`.
pub(crate) fn write_mp4a_entry(out: &mut Vec<u8>, track: &AudioTrackConfig, asc: &[u8]) {
    write_box(out, *b"mp4a", |out| {
        out.extend_from_slice(&[0; 6]);
        out.put_u16(1); // data_reference_index
        out.extend_from_slice(&[0; 8]); // reserved
        out.put_u16(u16::from(track.channels));
        out.put_u16(16); // samplesize
        out.put_u16(0); // pre_defined
        out.put_u16(0); // reserved
        out.put_u32(track.sample_rate.min(0xFFFF) << 16);
        write_esds(out, track, asc);
    });
}

/// The QuickTime `mp4a` sound description (ADR-0070): version 1, whose
/// extra fields give the samples per packet, compression ID -2 (variable
/// bitrate), and a `wave` box holding `frma` (`mp4a`), an empty `mp4a`
/// box, the `esds` and a terminator, as FFmpeg's MOV muxer writes AAC.
/// The layout follows Apple's QuickTime File Format description as far as
/// we know it; it was not checked against that document here, and Media
/// Foundation's decode is the test.
pub(crate) fn write_quicktime_mp4a_entry(out: &mut Vec<u8>, track: &AudioTrackConfig, asc: &[u8]) {
    write_box(out, *b"mp4a", |out| {
        out.extend_from_slice(&[0; 6]);
        out.put_u16(1); // data_reference_index
        out.put_u16(1); // version
        out.put_u16(0); // revision level
        out.put_u32(0); // vendor
        out.put_u16(u16::from(track.channels));
        out.put_u16(16); // sample size
        out.put_u16(0xFFFE); // compression ID -2: variable bitrate
        out.put_u16(0); // packet size
        out.put_u32(track.sample_rate.min(0xFFFF) << 16);
        out.put_u32(track.frame_samples); // samples per packet
        out.put_u32(0); // bytes per packet: variable
        out.put_u32(0); // bytes per frame: variable
        out.put_u32(2); // bytes per sample
        write_box(out, *b"wave", |out| {
            write_box(out, *b"frma", |out| out.extend_from_slice(b"mp4a"));
            write_box(out, *b"mp4a", |out| out.put_u32(0));
            write_esds(out, track, asc);
            out.put_u32(8); // terminator: an empty box of type 0
            out.put_u32(0);
        });
    });
}

/// The edit list of an audio track: one edit that starts presentation
/// `priming` samples into the media, so the encoder delay is not played.
/// Its duration is 0, "to the end of the media", because a fragmented
/// file does not know its duration when the init segment is written.
/// Nothing is written without priming.
pub(crate) fn write_priming_edit(out: &mut Vec<u8>, priming: u32) {
    if priming == 0 {
        return;
    }
    write_box(out, *b"edts", |out| {
        write_full_box(out, *b"elst", 0, 0, |out| {
            out.put_u32(1); // entry_count
            out.put_u32(0); // segment_duration: the whole media
            out.put_i32(i32::try_from(priming).unwrap_or(i32::MAX)); // media_time
            out.put_u16(1); // media_rate_integer
            out.put_u16(0); // media_rate_fraction
        });
    });
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use openrecord_application::ports::encoding::AudioCodec;

    use super::*;

    fn track(channels: u8) -> AudioTrackConfig {
        AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: 48_000,
            channels,
            timescale: 48_000,
            codec_config: Some(Bytes::from_static(&[0x11, 0x90])),
            priming_samples: 1024,
            frame_samples: 1024,
            name: "Track 1".into(),
            language: *b"eng",
            default: true,
            avg_bitrate: 160_000,
            max_bitrate: 160_000,
        }
    }

    #[test]
    fn languages_pack_into_five_bit_letters() {
        assert_eq!(pack_language(*b"und"), 0x55C4);
        // e = 5, n = 14, g = 7.
        assert_eq!(pack_language(*b"eng"), (5 << 10) | (14 << 5) | 7);
        assert_eq!(pack_language(*b"fra"), (6 << 10) | (18 << 5) | 1);
        assert_eq!(pack_language(*b"EN1"), 0x55C4);
    }

    #[test]
    fn descriptor_sizes_use_seven_bit_groups() {
        let mut out = Vec::new();
        descriptor(&mut out, 0x05, &[0xAA; 3]);
        assert_eq!(out, [0x05, 0x03, 0xAA, 0xAA, 0xAA]);
        let mut out = Vec::new();
        descriptor(&mut out, 0x04, &[0; 200]);
        // 200 = 1 * 128 + 72.
        assert_eq!(&out[..3], &[0x04, 0x81, 0x48]);
        assert_eq!(out.len(), 3 + 200);
    }

    #[test]
    fn the_esds_box_matches_a_hand_built_vector() {
        let mut out = Vec::new();
        write_esds(&mut out, &track(2), &[0x11, 0x90]);
        #[rustfmt::skip]
        let expected: Vec<u8> = vec![
            0, 0, 0, 0x27, b'e', b's', b'd', b's', // size 39, type
            0, 0, 0, 0, // version 0, flags 0
            0x03, 0x19, // ES_Descriptor, 25 bytes
            0x00, 0x00, // ES_ID 0
            0x00, // flags
            0x04, 0x11, // DecoderConfigDescriptor, 17 bytes
            0x40, // AAC (ISO/IEC 14496-3)
            0x15, // audio stream
            0x00, 0x06, 0x00, // bufferSizeDB: 2 x 768 bytes
            0x00, 0x02, 0x71, 0x00, // maxBitrate 160000
            0x00, 0x02, 0x71, 0x00, // avgBitrate 160000
            0x05, 0x02, 0x11, 0x90, // DecoderSpecificInfo: the ASC
            0x06, 0x01, 0x02, // SLConfigDescriptor: predefined MP4
        ];
        assert_eq!(out, expected);
    }

    #[test]
    fn the_mp4a_entry_carries_channels_rate_and_esds() {
        let mut out = Vec::new();
        write_mp4a_entry(&mut out, &track(6), &[0x11, 0xB0]);
        assert_eq!(&out[4..8], b"mp4a");
        let body = &out[8..];
        assert_eq!(&body[..6], &[0; 6]);
        assert_eq!(&body[6..8], &[0, 1]); // data_reference_index
        assert_eq!(&body[8..16], &[0; 8]);
        assert_eq!(&body[16..18], &[0, 6]); // channelcount
        assert_eq!(&body[18..20], &[0, 16]); // samplesize
        assert_eq!(&body[20..24], &[0; 4]);
        assert_eq!(&body[24..28], &(48_000_u32 << 16).to_be_bytes());
        assert_eq!(&body[32..36], b"esds");
        let size = u32::from_be_bytes(out[..4].try_into().unwrap()) as usize;
        assert_eq!(size, out.len());
    }

    #[test]
    fn the_quicktime_entry_is_version_1_with_a_wave_box() {
        let mut out = Vec::new();
        write_quicktime_mp4a_entry(&mut out, &track(2), &[0x11, 0x90]);
        let size = u32::from_be_bytes(out[..4].try_into().unwrap()) as usize;
        assert_eq!(size, out.len());
        assert_eq!(&out[4..8], b"mp4a");
        let body = &out[8..];
        assert_eq!(&body[6..8], &[0, 1]); // data_reference_index
        assert_eq!(&body[8..10], &[0, 1]); // version 1
        assert_eq!(&body[16..18], &[0, 2]); // channels
        assert_eq!(&body[18..20], &[0, 16]); // sample size
        assert_eq!(&body[20..22], &[0xFF, 0xFE]); // compression ID -2
        assert_eq!(&body[24..28], &(48_000_u32 << 16).to_be_bytes());
        assert_eq!(&body[28..32], &1024_u32.to_be_bytes()); // samples per packet
        assert_eq!(&body[40..44], &2_u32.to_be_bytes()); // bytes per sample
        let wave = &body[44..];
        assert_eq!(&wave[4..8], b"wave");
        assert_eq!(
            &wave[8..20],
            &[0, 0, 0, 12, b'f', b'r', b'm', b'a', b'm', b'p', b'4', b'a']
        );
        assert_eq!(
            &wave[20..32],
            &[0, 0, 0, 12, b'm', b'p', b'4', b'a', 0, 0, 0, 0]
        );
        let mut esds = Vec::new();
        write_esds(&mut esds, &track(2), &[0x11, 0x90]);
        assert_eq!(&wave[32..32 + esds.len()], &esds[..]);
        assert_eq!(&wave[32 + esds.len()..], &[0, 0, 0, 8, 0, 0, 0, 0]);
    }

    #[test]
    fn the_priming_edit_skips_the_encoder_delay() {
        let mut out = Vec::new();
        write_priming_edit(&mut out, 1024);
        #[rustfmt::skip]
        let expected: Vec<u8> = vec![
            0, 0, 0, 0x24, b'e', b'd', b't', b's',
            0, 0, 0, 0x1C, b'e', b'l', b's', b't',
            0, 0, 0, 0, // version 0, flags 0
            0, 0, 0, 1, // one entry
            0, 0, 0, 0, // segment_duration 0: to the end
            0, 0, 0x04, 0x00, // media_time 1024
            0, 1, 0, 0, // rate 1.0
        ];
        assert_eq!(out, expected);
        let mut none = Vec::new();
        write_priming_edit(&mut none, 0);
        assert_eq!(none, Vec::<u8>::new());
    }
}
