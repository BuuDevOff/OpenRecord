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

/// The QuickTime `mp4a` sound description (ADR-0070), as FFmpeg's MOV
/// muxer writes AAC (compared with the files of FFmpeg 9.1):
///
/// - **mono and stereo**: version 1, whose extra fields give the samples
///   per packet, compression ID -2 (variable bitrate), a `wave` box
///   holding `frma` (`mp4a`), an empty `mp4a` box, the `esds` and a
///   terminator, then a `chan` box naming the layout;
/// - **more channels**: version 2, whose fixed fields carry the channel
///   count and the rate as a 64-bit float (a version 0 or 1 description
///   counts one or two channels), the same `wave` box, and no `chan` box:
///   the `AudioSpecificConfig` in the `esds` names the AAC layout, as in
///   FFmpeg's files.
///
/// The layout follows Apple's QuickTime File Format description as far as
/// we know it; it was not checked against that document here, and
/// ffprobe's and ffmpeg's reading of the files is the test
/// (`tests/multitrack_layouts.rs`).
pub(crate) fn write_quicktime_mp4a_entry(out: &mut Vec<u8>, track: &AudioTrackConfig, asc: &[u8]) {
    write_quicktime_sound(
        out,
        (track.channels, track.sample_rate, track.frame_samples),
        |out| write_esds(out, track, asc),
    );
}

/// The QuickTime `mp4a` sound description of
/// [`write_quicktime_mp4a_entry`] for a stream of `(channels, sample
/// rate, samples per packet)`, with the `esds` box `esds` writes: the
/// finish of a fragmented recording into MOV (ADR-0264) copies the `esds`
/// its fragmented writer made.
pub(crate) fn write_quicktime_sound(
    out: &mut Vec<u8>,
    (channels, sample_rate, frame_samples): (u8, u32, u32),
    esds: impl FnOnce(&mut Vec<u8>),
) {
    write_box(out, *b"mp4a", |out| {
        out.extend_from_slice(&[0; 6]);
        out.put_u16(1); // data_reference_index
        if channels > 2 {
            out.put_u16(2); // version
            out.put_u16(0); // revision level
            out.put_u32(0); // vendor
            out.put_u16(3); // always 3
            out.put_u16(16); // always 16
            out.put_u16(0xFFFE); // always -2
            out.put_u16(0); // always 0
            out.put_u32(0x0001_0000); // always 65536
            out.put_u32(72); // size of the version 2 structure
            out.extend_from_slice(&f64::from(sample_rate).to_be_bytes());
            out.put_u32(u32::from(channels));
            out.put_u32(0x7F00_0000); // always 0x7F000000
            out.put_u32(0); // bits per channel: compressed
            out.put_u32(0); // format-specific flags
            out.put_u32(0); // bytes per packet: variable
            out.put_u32(frame_samples); // frames per packet
        } else {
            out.put_u16(1); // version
            out.put_u16(0); // revision level
            out.put_u32(0); // vendor
            out.put_u16(u16::from(channels));
            out.put_u16(16); // sample size
            out.put_u16(0xFFFE); // compression ID -2: variable bitrate
            out.put_u16(0); // packet size
            out.put_u32(sample_rate.min(0xFFFF) << 16);
            out.put_u32(frame_samples); // samples per packet
            out.put_u32(0); // bytes per packet: variable
            out.put_u32(0); // bytes per frame: variable
            out.put_u32(2); // bytes per sample
        }
        write_box(out, *b"wave", |out| {
            write_box(out, *b"frma", |out| out.extend_from_slice(b"mp4a"));
            write_box(out, *b"mp4a", |out| out.put_u32(0));
            esds(out);
            out.put_u32(8); // terminator: an empty box of type 0
            out.put_u32(0);
        });
        if let Some(tag) = quicktime_layout_tag(channels) {
            write_full_box(out, *b"chan", 0, 0, |out| {
                out.put_u32(tag);
                out.put_u32(0); // channel bitmap: unused with a tag
                out.put_u32(0); // no channel descriptions
            });
        }
    });
}

/// Core Audio's layout tag for a QuickTime `chan` box: mono
/// (`kAudioChannelLayoutTag_Mono`, 100 << 16 | 1) and stereo
/// (`kAudioChannelLayoutTag_Stereo`, 101 << 16 | 2), the tags FFmpeg
/// writes for AAC. `None` for other counts, whose layout the
/// `AudioSpecificConfig` gives.
pub(crate) fn quicktime_layout_tag(channels: u8) -> Option<u32> {
    match channels {
        1 => Some((100 << 16) | 1),
        2 => Some((101 << 16) | 2),
        _ => None,
    }
}

/// The user data of an audio `trak`: a `name` box holding the track's
/// name as UTF-8 without a terminator, which FFmpeg writes from a
/// stream's title in MP4 and QuickTime files and reads back as the
/// stream's `name` tag; editors that do not read the handler name may
/// read this one (docs/architecture/multitrack-compatibility.md). Nothing
/// is written for an empty name. A NUL in the name becomes a space, as in
/// the handler name.
pub(crate) fn write_track_user_data(out: &mut Vec<u8>, name: &str) {
    let name = name.replace('\0', " ");
    if name.is_empty() {
        return;
    }
    write_box(out, *b"udta", |out| {
        write_box(out, *b"name", |out| out.extend_from_slice(name.as_bytes()));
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
    fn a_stereo_quicktime_entry_is_version_1_with_a_wave_and_a_layout() {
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
        let rest = check_wave(&body[44..], &track(2), &[0x11, 0x90]);
        // The layout: stereo, as FFmpeg writes it.
        #[rustfmt::skip]
        let chan: [u8; 24] = [
            0, 0, 0, 24, b'c', b'h', b'a', b'n',
            0, 0, 0, 0, // version 0, flags 0
            0, 0x65, 0, 2, // kAudioChannelLayoutTag_Stereo
            0, 0, 0, 0, // bitmap
            0, 0, 0, 0, // no descriptions
        ];
        assert_eq!(rest, chan);
    }

    /// The `wave` box at the start of `bytes`: `frma`, an empty `mp4a`,
    /// the `esds` of `track` and a terminator. The bytes after it.
    fn check_wave<'a>(bytes: &'a [u8], track: &AudioTrackConfig, asc: &[u8]) -> &'a [u8] {
        let size = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
        let wave = &bytes[..size];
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
        write_esds(&mut esds, track, asc);
        assert_eq!(&wave[32..32 + esds.len()], &esds[..]);
        assert_eq!(&wave[32 + esds.len()..], &[0, 0, 0, 8, 0, 0, 0, 0]);
        &bytes[size..]
    }

    #[test]
    fn a_mono_quicktime_entry_names_the_mono_layout() {
        let mut out = Vec::new();
        write_quicktime_mp4a_entry(&mut out, &track(1), &[0x11, 0x88]);
        let body = &out[8..];
        assert_eq!(&body[8..10], &[0, 1]); // version 1
        assert_eq!(&body[16..18], &[0, 1]); // one channel
        let rest = check_wave(&body[44..], &track(1), &[0x11, 0x88]);
        assert_eq!(&rest[4..8], b"chan");
        assert_eq!(&rest[12..16], &[0, 0x64, 0, 1]); // kAudioChannelLayoutTag_Mono
        assert_eq!(rest.len(), 24);
    }

    #[test]
    fn a_surround_quicktime_entry_is_version_2_as_ffmpeg_writes_it() {
        let mut out = Vec::new();
        write_quicktime_mp4a_entry(&mut out, &track(6), &[0x11, 0xB0]);
        let size = u32::from_be_bytes(out[..4].try_into().unwrap()) as usize;
        assert_eq!(size, out.len());
        let body = &out[8..];
        // The fixed fields of FFmpeg 9.1's 6-channel AAC description at
        // 48 kHz, byte for byte.
        #[rustfmt::skip]
        let expected: [u8; 64] = [
            0, 0, 0, 0, 0, 0, 0, 1, // reserved, data_reference_index
            0, 2, 0, 0, 0, 0, 0, 0, // version 2, revision, vendor
            0, 3, 0, 0x10, 0xFF, 0xFE, 0, 0, // 3, 16, -2, 0
            0, 1, 0, 0, 0, 0, 0, 0x48, // 65536, structure size 72
            0x40, 0xE7, 0x70, 0, 0, 0, 0, 0, // 48000.0
            0, 0, 0, 6, 0x7F, 0, 0, 0, // six channels, 0x7F000000
            0, 0, 0, 0, 0, 0, 0, 0, // bits per channel, flags
            0, 0, 0, 0, 0, 0, 0x04, 0, // bytes per packet, 1024 frames
        ];
        assert_eq!(&body[..64], &expected);
        let rest = check_wave(&body[64..], &track(6), &[0x11, 0xB0]);
        assert!(rest.is_empty(), "no chan box: the ASC names the layout");
    }

    #[test]
    fn only_mono_and_stereo_have_a_quicktime_layout_tag() {
        assert_eq!(quicktime_layout_tag(1), Some(0x0064_0001));
        assert_eq!(quicktime_layout_tag(2), Some(0x0065_0002));
        for channels in [0, 3, 4, 6, 8] {
            assert_eq!(quicktime_layout_tag(channels), None);
        }
    }

    #[test]
    fn the_track_user_data_holds_its_name_without_a_terminator() {
        let mut out = Vec::new();
        write_track_user_data(&mut out, "Mic");
        #[rustfmt::skip]
        let expected: Vec<u8> = vec![
            0, 0, 0, 19, b'u', b'd', b't', b'a',
            0, 0, 0, 11, b'n', b'a', b'm', b'e',
            b'M', b'i', b'c',
        ];
        assert_eq!(out, expected);
        let mut nul = Vec::new();
        write_track_user_data(&mut nul, "A\0B");
        assert_eq!(&nul[16..], b"A B");
        let mut none = Vec::new();
        write_track_user_data(&mut none, "");
        assert_eq!(none, Vec::<u8>::new());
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
