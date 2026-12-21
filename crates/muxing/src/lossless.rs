//! FLAC and PCM tracks (ADR-0098): what their codec configuration records
//! say, checked against the track before a container is written.
//!
//! - FLAC: the record is `fLaC` followed by the metadata blocks, the
//!   first one STREAMINFO (RFC 9639 §8.2), as the FLAC encoder gives it
//!   (ADR-0080). Matroska's `A_FLAC` takes it as its `CodecPrivate`.
//! - PCM: the record is a `WAVEFORMATEX` (18 bytes, little-endian:
//!   format tag, channels, sample rate, average bytes per second, block
//!   alignment, bits per sample, extra size), the form WAV files and
//!   Windows use, or a `WAVEFORMATEXTENSIBLE` whose sub-format is PCM or
//!   IEEE float. It gives what the track settings lack: integer or float
//!   samples and their bit depth. Samples are little-endian and
//!   interleaved, as `A_PCM/INT/LIT` and `A_PCM/FLOAT/IEEE` store them.

use openrecord_application::ports::muxing::AudioTrackConfig;

/// `WAVE_FORMAT_PCM`.
const WAVE_FORMAT_PCM: u16 = 1;
/// `WAVE_FORMAT_IEEE_FLOAT`.
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
/// `WAVE_FORMAT_EXTENSIBLE`.
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;
/// The last 12 bytes of the `KSDATAFORMAT_SUBTYPE_*` GUIDs of PCM and
/// IEEE float as stored (the first 4 bytes are the format tag).
const SUBFORMAT_TAIL: [u8; 12] = [
    0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];
/// Bytes of the STREAMINFO block.
const STREAMINFO_LEN: usize = 34;

/// What a FLAC STREAMINFO block says about the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FlacStream {
    pub(crate) sample_rate: u32,
    pub(crate) channels: u8,
    pub(crate) bits: u8,
}

/// Read the STREAMINFO block of a FLAC codec configuration record.
pub(crate) fn flac_stream(record: &[u8]) -> Result<FlacStream, String> {
    let Some(rest) = record.strip_prefix(b"fLaC") else {
        return Err("FLAC track needs the fLaC header and STREAMINFO from the encoder".into());
    };
    let (Some(&block_type), Some(length)) = (rest.first(), rest.get(1..4)) else {
        return Err("FLAC record cut short before STREAMINFO".into());
    };
    let length = u32::from_be_bytes([0, length[0], length[1], length[2]]);
    if block_type & 0x7F != 0 || length as usize != STREAMINFO_LEN {
        return Err("FLAC record does not start with a STREAMINFO block".into());
    }
    let Some(info) = rest.get(4..4 + STREAMINFO_LEN) else {
        return Err("FLAC record cut short inside STREAMINFO".into());
    };
    // Bytes 10 to 13: sample rate (20 bits), channels - 1 (3 bits),
    // bits per sample - 1 (5 bits), then the sample count.
    let packed = u32::from_be_bytes([info[10], info[11], info[12], info[13]]);
    let sample_rate = packed >> 12;
    let channels = u8::try_from(((packed >> 9) & 0x7) + 1).unwrap_or(0);
    let bits = u8::try_from(((packed >> 4) & 0x1F) + 1).unwrap_or(0);
    if sample_rate == 0 {
        return Err("FLAC STREAMINFO gives no sample rate".into());
    }
    Ok(FlacStream {
        sample_rate,
        channels,
        bits,
    })
}

/// Integer or float samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PcmKind {
    /// Signed integers (two's complement), little-endian.
    Int,
    /// IEEE 754 floats, little-endian.
    Float,
}

/// The sample layout of a PCM track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PcmLayout {
    pub(crate) kind: PcmKind,
    pub(crate) bits: u16,
    pub(crate) channels: u16,
    pub(crate) sample_rate: u32,
    /// Bytes of one sample frame: every channel's sample.
    pub(crate) block_align: u16,
}

fn le16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn le32(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Read the `WAVEFORMATEX` (or `WAVEFORMATEXTENSIBLE`) of a PCM track.
/// Integer samples of 16, 24 or 32 bits and float samples of 32 or 64
/// bits are taken; 8-bit samples (unsigned in WAV) and padded samples
/// are not.
pub(crate) fn pcm_layout(record: &[u8]) -> Result<PcmLayout, String> {
    if record.len() < 16 {
        return Err(
            "PCM track needs the WAVEFORMATEX record of its sample format from the encoder".into(),
        );
    }
    let mut tag = le16(record, 0);
    let channels = le16(record, 2);
    let sample_rate = le32(record, 4);
    let bytes_per_second = le32(record, 8);
    let block_align = le16(record, 12);
    let bits = le16(record, 14);
    if tag == WAVE_FORMAT_EXTENSIBLE {
        if record.len() < 40 || le16(record, 16) < 22 {
            return Err("PCM WAVEFORMATEXTENSIBLE record cut short".into());
        }
        if le16(record, 18) != bits {
            return Err(format!(
                "PCM with {} valid bits in {bits}-bit samples is not written",
                le16(record, 18)
            ));
        }
        // The sub-format GUID: its first field is the format tag, as a
        // 32-bit number, then the fixed tail of the KSDATAFORMAT GUIDs.
        if record[26..28] != [0, 0] || record[28..40] != SUBFORMAT_TAIL {
            return Err("PCM WAVEFORMATEXTENSIBLE sub-format is not PCM or IEEE float".into());
        }
        tag = le16(record, 24);
    }
    let kind = match (tag, bits) {
        (WAVE_FORMAT_PCM, 16 | 24 | 32) => PcmKind::Int,
        (WAVE_FORMAT_IEEE_FLOAT, 32 | 64) => PcmKind::Float,
        (WAVE_FORMAT_PCM | WAVE_FORMAT_IEEE_FLOAT, bits) => {
            return Err(format!("PCM of {bits}-bit samples is not written"))
        }
        (tag, _) => {
            return Err(format!(
                "PCM format tag {tag:#06X} is not PCM or IEEE float"
            ))
        }
    };
    if channels == 0 || sample_rate == 0 {
        return Err("PCM WAVEFORMATEX gives no channels or no sample rate".into());
    }
    if u32::from(block_align) != u32::from(channels) * u32::from(bits / 8)
        || u64::from(bytes_per_second) != u64::from(sample_rate) * u64::from(block_align)
    {
        return Err("PCM WAVEFORMATEX sizes do not agree with its channels and bits".into());
    }
    Ok(PcmLayout {
        kind,
        bits,
        channels,
        sample_rate,
        block_align,
    })
}

/// How an audio track is stored in Matroska, from its codec and record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MatroskaAudio {
    /// `CodecID`.
    pub(crate) codec_id: &'static str,
    /// Whether the record is written as the `CodecPrivate`.
    pub(crate) private: bool,
    /// `BitDepth`, when the codec has one.
    pub(crate) bit_depth: Option<u16>,
    /// Bytes of a PCM sample frame: every block holds whole frames.
    pub(crate) pcm_frame_bytes: Option<usize>,
    /// Whether packets are FLAC frames, whose headers give their length.
    pub(crate) flac_frames: bool,
}

impl MatroskaAudio {
    /// Samples in `packet` when the codec says it exactly: PCM bytes over
    /// the frame size, or the block size of a FLAC frame header. `None`
    /// for codecs whose packets last a fixed frame size.
    pub(crate) fn packet_samples(&self, packet: &[u8]) -> Option<i64> {
        if let Some(frame) = self.pcm_frame_bytes {
            return i64::try_from(packet.len() / frame).ok();
        }
        if self.flac_frames {
            return flac_frame_samples(packet).map(i64::from);
        }
        None
    }
}

/// Samples in a FLAC frame, from the block size code of its header
/// (RFC 9639 §9.1.1), or `None` when `frame` does not start with a frame
/// header. Codes 6 and 7 put the size minus one after the coded frame
/// number, in 8 or 16 bits.
pub(crate) fn flac_frame_samples(frame: &[u8]) -> Option<u32> {
    if frame.len() < 5 || frame[0] != 0xFF || frame[1] & 0xFE != 0xF8 {
        return None;
    }
    let code = frame[2] >> 4;
    match code {
        1 => Some(192),
        2..=5 => Some(576 << (code - 2)),
        8..=15 => Some(256 << (code - 8)),
        6 | 7 => {
            // The frame number: one byte below 0x80, or a lead byte with
            // as many leading ones as bytes, as in UTF-8.
            let len = match frame[4].leading_ones() {
                0 => 1,
                ones @ 2..=7 => ones as usize,
                _ => return None,
            };
            let at = 4 + len;
            if code == 6 {
                frame.get(at).map(|&size| u32::from(size) + 1)
            } else {
                frame
                    .get(at..at + 2)
                    .map(|size| u32::from(u16::from_be_bytes([size[0], size[1]])) + 1)
            }
        }
        _ => None,
    }
}

/// Check that what the record of a FLAC (`flac`) or PCM track says
/// matches the track, and say how the track goes into Matroska.
pub(crate) fn matroska_lossless(
    track: &AudioTrackConfig,
    flac: bool,
) -> Result<MatroskaAudio, String> {
    let record = track.codec_config.as_deref().unwrap_or_default();
    if flac {
        let stream = flac_stream(record)?;
        check_agrees(
            "FLAC STREAMINFO",
            (stream.sample_rate, u16::from(stream.channels)),
            track,
        )?;
        return Ok(MatroskaAudio {
            codec_id: "A_FLAC",
            private: true,
            bit_depth: Some(u16::from(stream.bits)),
            pcm_frame_bytes: None,
            flac_frames: true,
        });
    }
    let layout = pcm_layout(record)?;
    check_agrees(
        "PCM WAVEFORMATEX",
        (layout.sample_rate, layout.channels),
        track,
    )?;
    Ok(MatroskaAudio {
        codec_id: match layout.kind {
            PcmKind::Int => "A_PCM/INT/LIT",
            PcmKind::Float => "A_PCM/FLOAT/IEEE",
        },
        private: false,
        bit_depth: Some(layout.bits),
        pcm_frame_bytes: Some(usize::from(layout.block_align)),
        flac_frames: false,
    })
}

fn check_agrees(
    what: &str,
    (sample_rate, channels): (u32, u16),
    track: &AudioTrackConfig,
) -> Result<(), String> {
    if sample_rate != track.sample_rate || channels != u16::from(track.channels) {
        return Err(format!(
            "{what} says {sample_rate} Hz and {channels} channels, the track {} Hz and {} channels",
            track.sample_rate, track.channels
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use bytes::Bytes;
    use openrecord_application::ports::encoding::AudioCodec;

    use super::*;

    /// A `WAVEFORMATEX` of `tag` with `bits`-bit samples.
    pub(crate) fn wave_format(tag: u16, channels: u16, sample_rate: u32, bits: u16) -> Vec<u8> {
        let align = channels * (bits / 8);
        let mut out = Vec::with_capacity(18);
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * u32::from(align)).to_le_bytes());
        out.extend_from_slice(&align.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }

    /// A `fLaC` record whose STREAMINFO says `sample_rate`, `channels`
    /// and `bits`, with 4096-sample blocks.
    pub(crate) fn flac_record(sample_rate: u32, channels: u8, bits: u8) -> Vec<u8> {
        let mut out = b"fLaC".to_vec();
        out.extend_from_slice(&[0x80, 0, 0, 34]); // last block, STREAMINFO
        out.extend_from_slice(&4096_u16.to_be_bytes());
        out.extend_from_slice(&4096_u16.to_be_bytes());
        out.extend_from_slice(&[0; 6]); // frame sizes unknown
        let packed =
            (sample_rate << 12) | (u32::from(channels - 1) << 9) | (u32::from(bits - 1) << 4);
        out.extend_from_slice(&packed.to_be_bytes());
        out.extend_from_slice(&[0; 4]); // sample count (low bits)
        out.extend_from_slice(&[0; 16]); // MD5
        out
    }

    pub(crate) fn track(codec: AudioCodec, record: Vec<u8>) -> AudioTrackConfig {
        AudioTrackConfig {
            codec,
            sample_rate: 48_000,
            channels: 2,
            timescale: 48_000,
            codec_config: Some(Bytes::from(record)),
            priming_samples: 0,
            frame_samples: if codec == AudioCodec::Flac {
                4096
            } else {
                1024
            },
            name: "Mic".into(),
            language: *b"und",
            default: true,
            avg_bitrate: 0,
            max_bitrate: 0,
        }
    }

    #[test]
    fn streaminfo_gives_rate_channels_and_depth() {
        assert_eq!(
            flac_stream(&flac_record(96_000, 6, 24)),
            Ok(FlacStream {
                sample_rate: 96_000,
                channels: 6,
                bits: 24
            })
        );
        assert!(flac_stream(b"OggS").unwrap_err().contains("fLaC"));
        assert!(flac_stream(b"fLaC\x80\x00\x00\x22")
            .unwrap_err()
            .contains("cut short"));
        let mut not_first = flac_record(48_000, 2, 16);
        not_first[4] = 0x84; // a VORBIS_COMMENT block first
        assert!(flac_stream(&not_first).is_err());
    }

    #[test]
    fn wave_formats_give_kind_depth_and_frame_size() {
        let layout = pcm_layout(&wave_format(1, 2, 48_000, 24)).unwrap();
        assert_eq!(
            (layout.kind, layout.bits, layout.block_align),
            (PcmKind::Int, 24, 6)
        );
        let layout = pcm_layout(&wave_format(3, 8, 96_000, 32)).unwrap();
        assert_eq!((layout.kind, layout.bits), (PcmKind::Float, 32));
        // 16 bytes, without the extra size, is a PCMWAVEFORMAT: taken.
        assert!(pcm_layout(&wave_format(1, 1, 44_100, 16)[..16]).is_ok());
        for (record, words) in [
            (Vec::new(), "WAVEFORMATEX record"),
            (wave_format(1, 2, 48_000, 8), "8-bit"),
            (wave_format(3, 2, 48_000, 16), "16-bit"),
            (wave_format(0x55, 2, 48_000, 16), "0x0055"),
            (wave_format(1, 0, 48_000, 16), "no channels"),
        ] {
            let error = pcm_layout(&record).unwrap_err();
            assert!(error.contains(words), "{error}");
        }
        let mut bad_align = wave_format(1, 2, 48_000, 16);
        bad_align[12] = 3;
        assert!(pcm_layout(&bad_align).unwrap_err().contains("do not agree"));
    }

    #[test]
    fn extensible_wave_formats_name_their_sub_format() {
        let extensible = |sub: u16, valid: u16| {
            let mut out = wave_format(WAVE_FORMAT_EXTENSIBLE, 6, 48_000, 24);
            out[16..18].copy_from_slice(&22_u16.to_le_bytes());
            out.extend_from_slice(&valid.to_le_bytes());
            out.extend_from_slice(&0x3F_u32.to_le_bytes()); // 5.1 mask
            out.extend_from_slice(&sub.to_le_bytes());
            out.extend_from_slice(&[0, 0]);
            out.extend_from_slice(&SUBFORMAT_TAIL);
            out
        };
        let layout = pcm_layout(&extensible(1, 24)).unwrap();
        assert_eq!(
            (layout.kind, layout.bits, layout.channels),
            (PcmKind::Int, 24, 6)
        );
        assert!(pcm_layout(&extensible(1, 20))
            .unwrap_err()
            .contains("20 valid bits"));
        assert!(pcm_layout(&extensible(3, 24))
            .unwrap_err()
            .contains("24-bit"));
        assert!(pcm_layout(&extensible(1, 24)[..30])
            .unwrap_err()
            .contains("cut short"));
    }

    #[test]
    fn flac_frame_headers_give_their_block_size() {
        // Sync code, then the block size code in the high nibble.
        let header = |code: u8, rest: &[u8]| {
            let mut out = vec![0xFF, 0xF8, code << 4 | 0x9, 0x18];
            out.extend_from_slice(rest);
            out
        };
        assert_eq!(flac_frame_samples(&header(12, &[0, 0])), Some(4096));
        assert_eq!(flac_frame_samples(&header(1, &[0])), Some(192));
        assert_eq!(flac_frame_samples(&header(5, &[0])), Some(4608));
        assert_eq!(flac_frame_samples(&header(8, &[0])), Some(256));
        // A last frame of 2944 samples: 16-bit size after frame number 11.
        assert_eq!(
            flac_frame_samples(&header(7, &[11, 0x0B, 0x7F])),
            Some(2944)
        );
        // Frame number 200 takes two bytes (0xC3 0x88); 8-bit size 99 + 1.
        assert_eq!(flac_frame_samples(&header(6, &[0xC3, 0x88, 99])), Some(100));
        assert_eq!(
            flac_frame_samples(&header(7, &[11, 0x0B])),
            None,
            "cut short"
        );
        assert_eq!(flac_frame_samples(&header(0, &[0])), None, "reserved");
        assert_eq!(flac_frame_samples(&[0xFF, 0xF1, 0xC9, 0x18, 0]), None);
        assert_eq!(
            flac_frame_samples(&header(6, &[0x80, 5])),
            None,
            "bad number"
        );
    }

    #[test]
    fn records_must_agree_with_the_track() {
        let flac =
            matroska_lossless(&track(AudioCodec::Flac, flac_record(48_000, 2, 16)), true).unwrap();
        assert_eq!(
            (flac.codec_id, flac.private, flac.bit_depth),
            ("A_FLAC", true, Some(16))
        );
        let pcm = matroska_lossless(
            &track(AudioCodec::Pcm, wave_format(3, 2, 48_000, 32)),
            false,
        )
        .unwrap();
        assert_eq!(
            (pcm.codec_id, pcm.private, pcm.pcm_frame_bytes),
            ("A_PCM/FLOAT/IEEE", false, Some(8))
        );
        let error = matroska_lossless(&track(AudioCodec::Flac, flac_record(44_100, 2, 16)), true)
            .unwrap_err();
        assert_eq!(
            error,
            "FLAC STREAMINFO says 44100 Hz and 2 channels, the track 48000 Hz and 2 channels"
        );
        let error = matroska_lossless(
            &track(AudioCodec::Pcm, wave_format(1, 6, 48_000, 16)),
            false,
        )
        .unwrap_err();
        assert!(
            error.contains("6 channels, the track 48000 Hz and 2"),
            "{error}"
        );
    }
}
