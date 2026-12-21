//! FLAC and PCM in Matroska (ADR-0098), from the real encoders
//! (ADR-0080) through `Muxer::open`, read back three ways:
//!
//! - **the crate's own reader**: `scan_matroska` finds the codec ID, the
//!   `CodecPrivate`, the bit depth, the rate and channels, and block
//!   payloads equal to the encoder's packets, byte for byte;
//! - **ffprobe**: codec, sample format, rate and channels;
//! - **ffmpeg**: decodes the file with CRC and bitstream checks on. PCM
//!   comes back equal to the packets written; FLAC comes back equal to the
//!   PCM encoder's output for the same input at the same depth, so the
//!   round trip is lossless.
//!
//! Without ffmpeg and ffprobe on `PATH` the reader checks still run, the
//! decoder checks print `SKIPPED`, and the tests pass, unless
//! `OPENRECORD_REQUIRE_FFMPEG=1`.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket,
};
use openrecord_application::ports::muxing::{AudioTrackConfig, Container, MuxingPort, TrackConfig};
use openrecord_audio_codecs::flac::{FlacDepth, FlacEncoder, FLAC_BLOCK_SAMPLES};
use openrecord_audio_codecs::lpcm::{PcmEncoder, PcmFormat, PCM_PACKET_SAMPLES};
use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat, Timestamp};
use openrecord_muxing::{scan_matroska, Muxer};

/// Distinct tones per channel.
const TONES: [f32; 8] = [300.0, 500.0, 700.0, 90.0, 1100.0, 1300.0, 1700.0, 1900.0];

fn tools_present() -> bool {
    let runs = |tool: &str| {
        Command::new(tool)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    };
    let found = runs("ffmpeg") && runs("ffprobe");
    if !found {
        assert!(
            std::env::var("OPENRECORD_REQUIRE_FFMPEG").as_deref() != Ok("1"),
            "OPENRECORD_REQUIRE_FFMPEG=1 but ffmpeg or ffprobe is not on PATH"
        );
        println!("SKIPPED: ffmpeg or ffprobe is not on PATH; the reader checks ran");
    }
    found
}

/// A temporary directory removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "openrecord-muxing-lossless-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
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

/// Feed `samples` in 10 ms frames from time 0, then flush.
fn encode(encoder: &mut dyn AudioEncoder, samples: &[f32]) -> Vec<EncodedPacket> {
    let config = *encoder.config();
    let channels = usize::from(config.channels);
    let layout = ChannelLayout::from_channel_count(config.channels).unwrap();
    let per_frame = config.sample_rate as usize / 100;
    let mut packets = Vec::new();
    let mut at = 0;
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

fn config(codec: AudioCodec, rate: u32, channels: u8) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec,
        sample_rate: rate,
        channels,
        bitrate_kbps: 0,
    }
}

/// One encoded track: its container settings, taken when the encoder
/// opens as a recording takes them, and its packets.
struct Encoded {
    track: AudioTrackConfig,
    packets: Vec<EncodedPacket>,
}

impl Encoded {
    fn new(mut encoder: Box<dyn AudioEncoder>, frame_samples: u32, input: &[f32]) -> Self {
        let config = *encoder.config();
        let track = AudioTrackConfig {
            codec: config.codec,
            sample_rate: config.sample_rate,
            channels: config.channels,
            timescale: config.sample_rate,
            codec_config: encoder.codec_config(),
            priming_samples: encoder.delay_samples(),
            frame_samples,
            name: format!("{:?}", config.codec),
            language: *b"und",
            default: false,
            avg_bitrate: 0,
            max_bitrate: 0,
        };
        let packets = encode(encoder.as_mut(), input);
        Self { track, packets }
    }

    fn data(&self) -> Vec<u8> {
        self.packets.iter().flat_map(|p| p.data.to_vec()).collect()
    }
}

fn flac(depth: FlacDepth, rate: u32, channels: u8, input: &[f32]) -> Encoded {
    let encoder = FlacEncoder::open(config(AudioCodec::Flac, rate, channels), depth).unwrap();
    Encoded::new(Box::new(encoder), FLAC_BLOCK_SAMPLES, input)
}

fn pcm(format: PcmFormat, rate: u32, channels: u8, input: &[f32]) -> Encoded {
    let encoder = PcmEncoder::open(config(AudioCodec::Pcm, rate, channels), format).unwrap();
    Encoded::new(Box::new(encoder), PCM_PACKET_SAMPLES, input)
}

/// Write `tracks` into a Matroska file at `path` through `Muxer::open`,
/// packets in time order; the file's bytes.
fn write_mkv(path: &Path, tracks: &[&Encoded]) -> Vec<u8> {
    let configs = tracks
        .iter()
        .enumerate()
        .map(|(index, encoded)| {
            TrackConfig::Audio(AudioTrackConfig {
                default: index == 0,
                ..encoded.track.clone()
            })
        })
        .collect();
    let file = std::fs::File::create(path).unwrap();
    let mut writer = Muxer::default()
        .open(Container::Mkv, configs, Box::new(file))
        .unwrap();
    let mut order: Vec<(i64, usize, &EncodedPacket)> = tracks
        .iter()
        .enumerate()
        .flat_map(|(index, encoded)| {
            encoded
                .packets
                .iter()
                .map(move |packet| (packet.pts.as_nanos().unwrap(), index, packet))
        })
        .collect();
    order.sort_by_key(|&(at, index, _)| (at, index));
    for (_, index, packet) in order {
        writer.write_packet(index, packet).unwrap();
    }
    let summary = writer.finish().unwrap();
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(summary.bytes_written, bytes.len() as u64);
    bytes
}

/// Decode audio stream `stream` of `input` with ffmpeg into raw samples
/// of `codec` in the raw format `format`, with CRC and bitstream checks.
fn ffmpeg_decode(input: &Path, stream: usize, format: &str, codec: &str) -> Vec<u8> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-xerror"])
        .args(["-err_detect", "crccheck+bitstream+buffer+explode"])
        .arg("-i")
        .arg(input)
        .args(["-map", &format!("0:a:{stream}")])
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

/// `key=value` lines of what ffprobe reads of audio stream `stream`.
fn ffprobe(input: &Path, stream: usize) -> Vec<String> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", &format!("a:{stream}")])
        .args(["-show_entries", "stream=codec_name,sample_rate,channels"])
        .args(["-of", "default=noprint_wrappers=1"])
        .arg(input)
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

fn assert_probe(input: &Path, stream: usize, codec_name: &str, rate: u32, channels: u8) {
    let lines = ffprobe(input, stream);
    for line in [
        format!("codec_name={codec_name}"),
        format!("sample_rate={rate}"),
        format!("channels={channels}"),
    ] {
        assert!(lines.contains(&line), "ffprobe: {lines:?}, wanted {line}");
    }
}

/// The raw format and ffmpeg codec of PCM samples of `format`.
fn raw(format: PcmFormat) -> (&'static str, &'static str) {
    match format {
        PcmFormat::S16Le => ("s16le", "pcm_s16le"),
        PcmFormat::S24Le => ("s24le", "pcm_s24le"),
        PcmFormat::F32Le => ("f32le", "pcm_f32le"),
    }
}

#[test]
fn pcm_in_matroska_reads_back_and_decodes_bit_exactly() {
    let tools = tools_present();
    for (format, rate, channels) in [
        (PcmFormat::S16Le, 48_000, 2),
        (PcmFormat::S24Le, 48_000, 2),
        (PcmFormat::F32Le, 48_000, 2),
        (PcmFormat::S24Le, 44_100, 6),
        (PcmFormat::S16Le, 96_000, 1),
    ] {
        let scratch = Scratch::new(&format!("pcm-{}-{rate}-{channels}", format.bits()));
        let count = usize::try_from(rate).unwrap() / 2 + 333;
        let encoded = pcm(format, rate, channels, &tones(rate, channels, count));
        let path = scratch.path("pcm.mkv");
        let file = write_mkv(&path, &[&encoded]);

        let scan = scan_matroska(&file).unwrap();
        let track = scan.track(1).unwrap();
        let codec_id = if format.is_float() {
            "A_PCM/FLOAT/IEEE"
        } else {
            "A_PCM/INT/LIT"
        };
        assert_eq!(track.codec_id, codec_id);
        assert_eq!(track.codec_private, None);
        assert_eq!(track.bit_depth, Some(u64::from(format.bits())));
        assert_eq!(track.channels, Some(u64::from(channels)));
        assert_eq!(track.sampling_frequency, Some(f64::from(rate)));
        assert_eq!(scan.track_data(&file, 1), encoded.data());
        let samples = encoded.data().len() / (usize::from(channels) * format.bytes_per_sample());
        assert_eq!(samples, count);

        if tools {
            let (raw_format, codec) = raw(format);
            assert_probe(&path, 0, codec, rate, channels);
            let decoded = ffmpeg_decode(&path, 0, raw_format, codec);
            assert!(
                decoded == encoded.data(),
                "{codec} {rate} Hz {channels} ch: decoded {} bytes, wrote {}",
                decoded.len(),
                encoded.data().len()
            );
        }
    }
}

#[test]
fn flac_in_matroska_reads_back_and_decodes_losslessly() {
    let tools = tools_present();
    for (depth, rate, channels) in [
        (FlacDepth::S16, 48_000, 2),
        (FlacDepth::S24, 48_000, 2),
        (FlacDepth::S24, 48_000, 6),
        (FlacDepth::S16, 44_100, 1),
    ] {
        let bits = if depth == FlacDepth::S16 { 16 } else { 24 };
        let scratch = Scratch::new(&format!("flac-{bits}-{rate}-{channels}"));
        let count = usize::try_from(rate).unwrap() / 2 + 333;
        let input = tones(rate, channels, count);
        let encoded = flac(depth, rate, channels, &input);
        let record = encoded.track.codec_config.clone().unwrap();
        assert!(record.starts_with(b"fLaC"));
        let path = scratch.path("flac.mkv");
        let file = write_mkv(&path, &[&encoded]);

        let scan = scan_matroska(&file).unwrap();
        let track = scan.track(1).unwrap();
        assert_eq!(track.codec_id, "A_FLAC");
        assert_eq!(track.codec_private.as_deref(), Some(&record[..]));
        assert_eq!(track.bit_depth, Some(bits));
        assert_eq!(track.channels, Some(u64::from(channels)));
        assert_eq!(scan.track_data(&file, 1), encoded.data());

        if tools {
            // The PCM encoder quantises the same input the same way.
            let format = if bits == 16 {
                PcmFormat::S16Le
            } else {
                PcmFormat::S24Le
            };
            let expected = pcm(format, rate, channels, &input).data();
            assert_probe(&path, 0, "flac", rate, channels);
            let (raw_format, codec) = raw(format);
            let decoded = ffmpeg_decode(&path, 0, raw_format, codec);
            assert!(
                decoded == expected,
                "FLAC {bits}-bit {rate} Hz {channels} ch: decoded {} bytes, expected {}",
                decoded.len(),
                expected.len()
            );
        }
    }
}

#[test]
fn flac_and_pcm_tracks_share_one_matroska_file() {
    let tools = tools_present();
    let scratch = Scratch::new("both");
    let input = tones(48_000, 2, 48_000);
    let flac = flac(FlacDepth::S24, 48_000, 2, &input);
    let pcm = pcm(PcmFormat::S24Le, 48_000, 2, &input);
    let path = scratch.path("both.mkv");
    let file = write_mkv(&path, &[&flac, &pcm]);

    let scan = scan_matroska(&file).unwrap();
    let codecs: Vec<&str> = scan.tracks.iter().map(|t| t.codec_id.as_str()).collect();
    assert_eq!(codecs, ["A_FLAC", "A_PCM/INT/LIT"]);
    assert_eq!(scan.track_data(&file, 1), flac.data());
    assert_eq!(scan.track_data(&file, 2), pcm.data());
    // One second of audio: the last FLAC frame and the last PCM packet
    // are short, and the duration counts their samples.
    assert_eq!(scan.duration_ticks, Some(1000.0));

    if tools {
        let (raw_format, codec) = raw(PcmFormat::S24Le);
        assert_probe(&path, 0, "flac", 48_000, 2);
        assert_probe(&path, 1, codec, 48_000, 2);
        let from_flac = ffmpeg_decode(&path, 0, raw_format, codec);
        let from_pcm = ffmpeg_decode(&path, 1, raw_format, codec);
        assert!(from_pcm == pcm.data(), "PCM track not bit exact");
        assert!(from_flac == from_pcm, "FLAC track differs from PCM");
    }
}
