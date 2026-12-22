//! FLAC and PCM from the registry, decoded by FFmpeg and compared with
//! the input sample for sample.
//!
//! Each test encodes tones, writes the stream to a temporary file (the
//! FLAC codec configuration record followed by every packet is a
//! `.flac` file; PCM packets laid end to end are a raw PCM file), decodes
//! it with `ffmpeg` with CRC checks on and compares the samples bit
//! exactly. The FLAC streams hold linear-predictor (LPC) subframes as
//! well as fixed ones, counted by the crate's own decoder, which must
//! read the same samples. Skipped (with a printed note) when `ffmpeg` is
//! not on PATH, unless `OPENRECORD_REQUIRE_FFMPEG=1`.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncodingPort,
};
use openrecord_audio_codecs::flac::decode::{decode_file, decode_frame, read_stream_info};
use openrecord_audio_codecs::flac::{FlacDepth, FLAC_BLOCK_SAMPLES};
use openrecord_audio_codecs::lpcm::{PcmFormat, PCM_PACKET_SAMPLES};
use openrecord_audio_codecs::pcm::{PcmSample, I24};
use openrecord_audio_codecs::AudioCodecRegistry;
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};

/// Distinct tones per channel.
const TONES: [f32; 8] = [300.0, 500.0, 700.0, 90.0, 1100.0, 1300.0, 1700.0, 1900.0];

fn ffmpeg_available() -> bool {
    let found = Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !found {
        assert!(
            std::env::var("OPENRECORD_REQUIRE_FFMPEG").as_deref() != Ok("1"),
            "OPENRECORD_REQUIRE_FFMPEG=1 but ffmpeg is not on PATH"
        );
        println!("SKIPPED: ffmpeg is not on PATH");
    }
    found
}

/// A temporary directory removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "openrecord-audio-codecs-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Interleaved tones at amplitude 0.6, plus one full-scale peak and one
/// clipped value so the extremes are covered.
fn tones(rate: u32, channels: u8, count: usize) -> Vec<f32> {
    let channels = usize::from(channels);
    let mut out = Vec::with_capacity(count * channels);
    for index in 0..count {
        #[allow(clippy::cast_precision_loss)]
        let t = index as f32 / rate as f32;
        for tone in &TONES[..channels] {
            out.push(0.6 * (TAU * tone * t).sin());
        }
    }
    out[channels * 10] = 1.0;
    out[channels * 20] = -1.5;
    out
}

/// Feed `samples` in 10 ms frames starting at `start`, then flush.
fn encode(encoder: &mut dyn AudioEncoder, samples: &[f32], start: i64) -> Vec<EncodedPacket> {
    let config = *encoder.config();
    let channels = usize::from(config.channels);
    let layout = ChannelLayout::from_channel_count(config.channels).unwrap();
    let per_frame = config.sample_rate as usize / 100;
    let mut packets = Vec::new();
    let mut at = start;
    for chunk in samples.chunks(per_frame * channels) {
        let count = chunk.len() / channels;
        let frame = AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout,
            sample_rate: config.sample_rate,
            samples_per_channel: u32::try_from(count).unwrap(),
            data: Arc::from(
                chunk
                    .iter()
                    .flat_map(|s| s.to_le_bytes())
                    .collect::<Vec<u8>>(),
            ),
            pts: Timestamp::new(at, config.sample_rate),
        };
        encoder.feed(&frame).unwrap();
        encoder.drain(&mut packets).unwrap();
        at += i64::try_from(count).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    packets
}

fn open(backend: &str, codec: AudioCodec, rate: u32, channels: u8) -> Box<dyn AudioEncoder> {
    let registry = AudioCodecRegistry::new();
    let config = AudioEncoderConfig {
        codec,
        sample_rate: rate,
        channels,
        bitrate_kbps: 0,
    };
    let backend = BackendId::new(backend);
    block_on(registry.open_audio_encoder(&backend, config)).unwrap()
}

/// Decode `input` with FFmpeg into raw samples of `codec` (`pcm_s16le`,
/// `pcm_s32le` or `pcm_f32le`), with CRC and bitstream checks on.
fn ffmpeg_decode(input_args: &[&str], input: &Path, format: &str, codec: &str) -> Vec<u8> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-xerror"])
        .args(["-err_detect", "crccheck+bitstream+buffer+explode"])
        .args(input_args)
        .arg("-i")
        .arg(input)
        .args(["-f", format, "-c:a", codec, "-"])
        .output()
        .unwrap();
    // The temporary path stays out of test output.
    let stderr =
        String::from_utf8_lossy(&output.stderr).replace(&*input.to_string_lossy(), "<input>");
    assert!(output.status.success(), "ffmpeg failed: {stderr}");
    assert!(stderr.trim().is_empty(), "ffmpeg reported: {stderr}");
    output.stdout
}

/// `key=value` lines of what ffprobe reads of the first audio stream.
fn ffprobe(input: &Path) -> Option<Vec<String>> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "a:0", "-show_entries"])
        .arg("stream=codec_name,sample_rate,channels,bits_per_raw_sample")
        .args(["-of", "default=noprint_wrappers=1"])
        .arg(input)
        .output()
        .ok()?;
    assert!(output.status.success());
    Some(
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_owned)
            .collect(),
    )
}

fn le_i16(bytes: &[u8]) -> Vec<i32> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| i32::from(i16::from_le_bytes(*b)))
        .collect()
}

fn le_i32(bytes: &[u8]) -> Vec<i32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| i32::from_le_bytes(*b))
        .collect()
}

fn expected_ints(samples: &[f32], bits: u32) -> Vec<i32> {
    samples
        .iter()
        .map(|&s| match bits {
            16 => i32::from(i16::from_f32(s).0),
            _ => I24::from_f32(s).0 .0,
        })
        .collect()
}

/// Encode tones, have FFmpeg and the crate's decoder decode them and
/// compare both with the input; the number of LPC subframes written.
fn check_flac(depth: FlacDepth, rate: u32, channels: u8, header_before: bool) -> usize {
    let scratch = Scratch::new(&format!("flac-{}-{rate}-{channels}", depth.bits()));
    let mut encoder = open(depth.backend_id(), AudioCodec::Flac, rate, channels);
    let early = encoder.codec_config().unwrap();
    // Not a multiple of the block size: the last frame is short.
    let count = usize::try_from(rate).unwrap() + 777;
    let input = tones(rate, channels, count);
    let packets = encode(encoder.as_mut(), &input, 12_345);
    let block = i64::from(FLAC_BLOCK_SAMPLES);
    for (index, packet) in packets.iter().enumerate() {
        assert_eq!(
            packet.pts.ticks,
            12_345 + i64::try_from(index).unwrap() * block
        );
    }
    let mut file = if header_before {
        early.to_vec()
    } else {
        encoder.codec_config().unwrap().to_vec()
    };
    for packet in &packets {
        file.extend_from_slice(&packet.data);
    }
    let path = scratch.file("tone.flac", &file);

    let decoded = match depth {
        FlacDepth::S16 => le_i16(&ffmpeg_decode(&[], &path, "s16le", "pcm_s16le")),
        FlacDepth::S24 => le_i32(&ffmpeg_decode(&[], &path, "s32le", "pcm_s32le"))
            .into_iter()
            .map(|s| {
                assert_eq!(s & 0xFF, 0, "24-bit samples come back shifted by 8");
                s >> 8
            })
            .collect(),
    };
    let expected = expected_ints(&input, depth.bits());
    assert_eq!(decoded.len(), expected.len(), "sample count");
    assert!(decoded == expected, "FFmpeg decodes other samples");

    let (info, ours) = decode_file(&file).unwrap();
    assert_eq!(info.bits_per_sample, u8::try_from(depth.bits()).unwrap());
    assert!(ours == expected, "the crate's decoder reads other samples");
    let (info, _) = read_stream_info(&early).unwrap();
    let lpc = packets
        .iter()
        .map(|packet| {
            let frame = decode_frame(&packet.data, &info).unwrap();
            frame
                .subframe_types
                .iter()
                .filter(|kind| **kind >= 32)
                .count()
        })
        .sum();

    if let Some(lines) = ffprobe(&path) {
        for line in [
            "codec_name=flac".to_owned(),
            format!("sample_rate={rate}"),
            format!("channels={channels}"),
            format!("bits_per_raw_sample={}", depth.bits()),
        ] {
            assert!(lines.contains(&line), "ffprobe: {lines:?}, wanted {line}");
        }
    }
    lpc
}

#[test]
fn ffmpeg_decodes_flac_bit_exactly() {
    if !ffmpeg_available() {
        return;
    }
    let lpc = [
        check_flac(FlacDepth::S16, 44_100, 2, true),
        check_flac(FlacDepth::S16, 48_000, 1, false),
        check_flac(FlacDepth::S24, 48_000, 2, false),
        check_flac(FlacDepth::S24, 48_000, 6, true),
        check_flac(FlacDepth::S24, 96_000, 8, false),
    ];
    println!("LPC subframes per stream: {lpc:?}");
    assert!(lpc.iter().all(|count| *count > 0), "{lpc:?}");
}

fn check_pcm(format: PcmFormat, rate: u32, channels: u8) {
    let scratch = Scratch::new(&format!("pcm-{}-{rate}-{channels}", format.bits()));
    let mut encoder = open(format.backend_id(), AudioCodec::Pcm, rate, channels);
    let record = encoder.codec_config().unwrap();
    assert_eq!(
        record.as_ref(),
        &openrecord_audio_codecs::lpcm::wave_format_ex(format, channels, rate)
    );
    let count = usize::try_from(rate).unwrap() / 2 + 333;
    let input = tones(rate, channels, count);
    let packets = encode(encoder.as_mut(), &input, 0);
    let block = i64::from(PCM_PACKET_SAMPLES);
    for (index, packet) in packets.iter().enumerate() {
        assert_eq!(packet.pts.ticks, i64::try_from(index).unwrap() * block);
    }
    let file: Vec<u8> = packets.iter().flat_map(|p| p.data.to_vec()).collect();
    let path = scratch.file("tone.raw", &file);
    let rate_arg = rate.to_string();
    let channels_arg = channels.to_string();
    let raw = match format {
        PcmFormat::S16Le => "s16le",
        PcmFormat::S24Le => "s24le",
        PcmFormat::F32Le => "f32le",
    };
    let input_args = ["-f", raw, "-ar", &rate_arg, "-ac", &channels_arg];
    match format {
        PcmFormat::S16Le | PcmFormat::S24Le => {
            // Read as integers and widened to 32 bits by FFmpeg.
            let shift = 32 - format.bits();
            let decoded: Vec<i32> =
                le_i32(&ffmpeg_decode(&input_args, &path, "s32le", "pcm_s32le"))
                    .into_iter()
                    .map(|s| s >> shift)
                    .collect();
            let expected = expected_ints(&input, format.bits());
            assert_eq!(decoded.len(), expected.len(), "sample count");
            assert!(decoded == expected, "FFmpeg reads other samples");
        }
        PcmFormat::F32Le => {
            let decoded = ffmpeg_decode(&input_args, &path, "f32le", "pcm_f32le");
            let decoded: Vec<u32> = decoded
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| u32::from_le_bytes(*b))
                .collect();
            let expected: Vec<u32> = input.iter().map(|s| s.to_bits()).collect();
            assert_eq!(decoded.len(), expected.len(), "sample count");
            assert!(decoded == expected, "FFmpeg reads other samples");
        }
    }
}

#[test]
fn ffmpeg_reads_pcm_bit_exactly() {
    if !ffmpeg_available() {
        return;
    }
    for format in PcmFormat::ALL {
        check_pcm(format, 48_000, 2);
        check_pcm(format, 44_100, 1);
        check_pcm(format, 48_000, 6);
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    let mut future = std::pin::pin!(future);
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
    }
}
