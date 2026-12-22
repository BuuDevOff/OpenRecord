use std::io::{Cursor, Read};

use super::*;
use crate::testing::wav_file::WavSpec;

/// A ramp through full scale that every format holds exactly: steps of
/// 1/64 from -1 up to 1 - 1/64.
fn ramp(frames: usize, channels: u16) -> Vec<f64> {
    (0..frames * usize::from(channels))
        .map(|i| {
            #[allow(clippy::cast_precision_loss)]
            let step = (i % 128) as f64;
            step / 64.0 - 1.0
        })
        .collect()
}

fn read(bytes: &[u8]) -> Result<WavFormat, WavError> {
    read_format(&mut Cursor::new(bytes))
}

/// Decode every frame of `bytes` as `read_format` locates them.
fn decode_all(bytes: &[u8]) -> (WavFormat, Vec<f32>) {
    let mut cursor = Cursor::new(bytes);
    let format = read_format(&mut cursor).unwrap();
    let length = usize::try_from(format.frames).unwrap() * format.block_align;
    let mut stored = vec![0_u8; length];
    cursor.read_exact(&mut stored).unwrap();
    let mut out = vec![0.0; length / format.sample.bytes()];
    assert_eq!(decode(format.sample, &stored, &mut out), out.len());
    (format, out)
}

#[test]
fn every_sample_format_decodes_to_the_values_written() {
    let samples = ramp(300, 2);
    for sample in [
        WavSample::U8,
        WavSample::I16,
        WavSample::I24,
        WavSample::I32,
        WavSample::F32,
        WavSample::F64,
    ] {
        for extensible in [None, Some(0x3)] {
            let spec = WavSpec {
                extensible,
                ..WavSpec::new(44_100, 2, sample)
            };
            let (format, decoded) = decode_all(&spec.bytes(&samples));
            assert_eq!(format.sample, sample);
            assert_eq!(format.sample_rate, 44_100);
            assert_eq!(format.channels, 2);
            assert_eq!(format.channel_mask, extensible.unwrap_or(0));
            assert_eq!(format.frames, 300);
            #[allow(clippy::cast_possible_truncation)]
            let expected: Vec<f32> = samples.iter().map(|&v| v as f32).collect();
            assert_eq!(decoded, expected, "{sample:?}, extensible {extensible:?}");
        }
    }
}

#[test]
fn integer_extremes_reach_full_scale() {
    let samples = [-1.0, 1.0];
    let full = |sample| decode_all(&WavSpec::new(48_000, 1, sample).bytes(&samples)).1;
    assert_eq!(full(WavSample::I16), [-1.0, 32_767.0 / 32_768.0]);
    assert_eq!(full(WavSample::I24), [-1.0, 8_388_607.0 / 8_388_608.0]);
    assert_eq!(full(WavSample::U8), [-1.0, 127.0 / 128.0]);
    // 2^31 - 1 rounds to 2^31 in an f32.
    assert_eq!(full(WavSample::I32), [-1.0, 1.0]);
}

#[test]
fn non_finite_floats_decode_to_silence() {
    let samples = [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.25];
    for sample in [WavSample::F32, WavSample::F64] {
        let (_, decoded) = decode_all(&WavSpec::new(48_000, 1, sample).bytes(&samples));
        assert_eq!(decoded, [0.0, 0.0, 0.0, 0.25]);
    }
}

#[test]
fn unknown_and_odd_chunks_before_the_audio_are_skipped() {
    let samples = ramp(10, 1);
    let spec = WavSpec {
        list_chunk: true,
        ..WavSpec::new(22_050, 1, WavSample::I16)
    };
    let bytes = spec.bytes(&samples);
    let (format, decoded) = decode_all(&bytes);
    // RIFF header, fmt (8 + 16), LIST (8 + 15 + pad), data header.
    assert_eq!(format.data_offset, 12 + 24 + 24 + 8);
    assert_eq!(decoded.len(), 10);
}

#[test]
fn a_data_size_that_is_unknown_or_past_the_end_reads_the_frames_present() {
    let samples = ramp(100, 2);
    for declared in [0, u32::MAX, 1_000_000] {
        let spec = WavSpec {
            declared_data: Some(declared),
            ..WavSpec::new(48_000, 2, WavSample::I24)
        };
        let mut bytes = spec.bytes(&samples);
        assert_eq!(read(&bytes).unwrap().frames, 100, "declared {declared}");
        // Cut inside the last frame: only whole frames count.
        bytes.truncate(bytes.len() - 4);
        assert_eq!(read(&bytes).unwrap().frames, 99, "declared {declared}");
    }
    // A shorter declared size wins over the bytes present.
    let spec = WavSpec {
        declared_data: Some(6 * 10),
        ..WavSpec::new(48_000, 2, WavSample::I24)
    };
    assert_eq!(read(&spec.bytes(&samples)).unwrap().frames, 10);
}

#[test]
fn files_that_cannot_be_played_are_refused_by_name() {
    let good = WavSpec::new(48_000, 2, WavSample::I16).bytes(&ramp(4, 2));
    let patched = |at: usize, with: &[u8]| {
        let mut bytes = good.clone();
        bytes[at..at + with.len()].copy_from_slice(with);
        read(&bytes)
    };
    assert_eq!(read(b"RIFF"), Err(WavError::NotRiff));
    assert_eq!(read(&[]), Err(WavError::NotRiff));
    assert_eq!(patched(0, b"RF64"), Err(WavError::Rf64));
    assert_eq!(patched(0, b"RIFX"), Err(WavError::BigEndian));
    assert_eq!(patched(0, b"OggS"), Err(WavError::NotRiff));
    assert_eq!(patched(8, b"AVI "), Err(WavError::NotWave));
    // Format tag (offset 20): MP3.
    assert_eq!(patched(20, &[0x55, 0]), Err(WavError::Compressed(0x55)));
    // Channels (22), rate (24), block align (32), bits (34).
    assert_eq!(patched(22, &[0, 0]), Err(WavError::Channels(0)));
    assert_eq!(patched(22, &[33, 0]), Err(WavError::Channels(33)));
    assert_eq!(
        patched(24, &4_000_u32.to_le_bytes()),
        Err(WavError::Rate(4_000))
    );
    assert_eq!(
        patched(24, &768_000_u32.to_le_bytes()),
        Err(WavError::Rate(768_000))
    );
    assert_eq!(patched(32, &[3, 0]), Err(WavError::BlockAlign(3)));
    assert_eq!(
        patched(34, &[12, 0]),
        Err(WavError::Bits {
            bits: 12,
            float: false
        })
    );
    // The data chunk renamed: the walk runs off the end.
    assert_eq!(patched(36, b"junk"), Err(WavError::NoData));
    // The fmt chunk renamed: no format before the audio.
    assert_eq!(patched(12, b"junk"), Err(WavError::NoFormat));
    let empty = WavSpec::new(48_000, 2, WavSample::I16).bytes(&[]);
    assert_eq!(read(&empty), Err(WavError::Empty));
    let float16 = WavSpec::new(48_000, 1, WavSample::I16).bytes(&[0.0]);
    let mut float16 = float16;
    float16[20] = 3;
    assert_eq!(
        read(&float16),
        Err(WavError::Bits {
            bits: 16,
            float: true
        })
    );
}

#[test]
fn an_extensible_header_with_another_subformat_is_refused() {
    let spec = WavSpec {
        extensible: Some(0x3),
        ..WavSpec::new(48_000, 2, WavSample::I16)
    };
    let mut bytes = spec.bytes(&ramp(4, 2));
    // The sub-format GUID starts at 12 + 8 + 24; break its fixed tail.
    bytes[12 + 8 + 24 + 6] = 0x11;
    assert_eq!(read(&bytes), Err(WavError::Compressed(0xFFFE)));
}

#[test]
fn a_truncated_header_never_panics() {
    let bytes = WavSpec {
        extensible: Some(0x3F),
        list_chunk: true,
        ..WavSpec::new(48_000, 6, WavSample::F32)
    }
    .bytes(&ramp(2, 6));
    for cut in 0..bytes.len() {
        let _ = read(&bytes[..cut]);
    }
    // Garbage chunk sizes never make the reader allocate or loop.
    let mut huge = bytes.clone();
    huge[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(read(&huge).is_err());
}

#[test]
fn errors_name_the_problem_without_a_path() {
    let error = WavError::from(std::io::Error::new(
        std::io::ErrorKind::NotFound,
        "C:/Users/someone/music.wav",
    ));
    assert_eq!(error, WavError::Io(std::io::ErrorKind::NotFound));
    assert!(!error.to_string().contains("music"));
    assert_eq!(
        WavError::Compressed(0x55).to_string(),
        "compressed WAV audio (format 0x0055) is not read"
    );
    assert_eq!(WavSample::I24.encoding(), SampleEncoding::Int24);
    assert_eq!(WavSample::F64.encoding(), SampleEncoding::Float32);
}
