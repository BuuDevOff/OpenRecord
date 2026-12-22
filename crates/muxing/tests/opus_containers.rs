//! Opus from the real encoder (ADR-0310) in every container that takes
//! it, next to rav1e AV1, read back two ways:
//!
//! - **the crate's own readers** find the record, the pre-skip, the
//!   pre-roll and how much of the last packet is left out;
//! - **FFmpeg decodes** each file to exactly the samples given to the
//!   encoder, no more and no fewer, in their places: the pre-skip and the
//!   padding are written right, and each channel is where it was. Of a
//!   fragmented MP4 it also plays the padding, less than one packet of
//!   silence: the file says how long its last sample lasts, which FFmpeg
//!   9.1 does not cut the sound at. The remux and the finish of that file
//!   read it, and their files are exact.
//!
//! The same after a fragmented MP4 is remuxed or finished in place, and
//! after a Matroska file is remuxed to MP4. Without ffmpeg on `PATH` the
//! decoder checks print `SKIPPED` unless `OPENRECORD_REQUIRE_FFMPEG=1`.

mod support;

use std::f64::consts::TAU;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxError, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_audio_codecs::opus::{OpusEncoder, OPUS_FRAME_SAMPLES};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};
use openrecord_muxing::{
    finish_file, plan_defragment, plan_matroska_remux, scan_matroska, write_defragmented,
    ClassicFlavor, DefragmentError, Defragmented, FinishFile, Muxer,
};

const RATE: u32 = 48_000;
const SIZE: (u32, u32) = (64, 48);
/// One second of video and a little less audio: 47 123 samples end inside
/// an Opus packet.
const FRAMES: i64 = 30;
const SAMPLES: usize = 47_123;
/// Where the first picture sits on the capture clock, in seconds.
const START: i64 = 7;
/// A tone per channel; the LFE's (channel 3) is low.
const TONES: [f64; 6] = [440.0, 620.0, 880.0, 70.0, 1_180.0, 1_660.0];

fn ffmpeg_available(test: &str) -> bool {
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
        println!("SKIPPED {test}: ffmpeg is not on PATH; the reader checks ran");
    }
    found
}

/// A temporary directory removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    /// A new one each time: the tests run beside each other.
    fn new(name: &str) -> Self {
        static MADE: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "openrecord-opus-{name}-{}-{}",
            std::process::id(),
            MADE.fetch_add(1, Ordering::Relaxed)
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

/// A second of AV1 from rav1e and its `av1C` record, encoded once.
fn av1() -> &'static (Vec<EncodedPacket>, Bytes) {
    static AV1: OnceLock<(Vec<EncodedPacket>, Bytes)> = OnceLock::new();
    AV1.get_or_init(|| {
        let config = VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: SIZE.0,
            height: SIZE.1,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 40 },
            gop: GopConfig {
                keyframe_interval_frames: 15,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        };
        let backend = BackendId::new(RAV1E_BACKEND_ID);
        let mut encoder = block_on(Rav1eBackend.open_video_encoder(&backend, config)).unwrap();
        let mut packets = Vec::new();
        for index in 0..FRAMES {
            let luma = u8::try_from(40 + index).unwrap();
            let pixels = (SIZE.0 * SIZE.1) as usize;
            let mut data = vec![luma; pixels];
            data.resize(pixels * 3 / 2, 128);
            let frame = VideoFrame::Cpu {
                format: PixelFormat::I420,
                width: SIZE.0,
                height: SIZE.1,
                stride: SIZE.0,
                data: Arc::from(data.into_boxed_slice()),
                color_space: ColorSpace::BT709_SDR,
                pts: Timestamp::new(START * 30 + index, 30),
            };
            while let Err(error) = encoder.feed(&frame) {
                assert!(matches!(error, EncoderError::EncoderBusy), "{error}");
                encoder.drain(&mut packets).unwrap();
            }
            encoder.drain(&mut packets).unwrap();
        }
        encoder.flush(&mut packets).unwrap();
        (packets, encoder.codec_config().expect("an av1C record"))
    })
}

fn video_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: SIZE.0,
        height: SIZE.1,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: Some(av1().1.clone()),
        color_space: ColorSpace::BT709_SDR,
    })
}

/// An encoded Opus track, and the samples it was made from, interleaved.
struct Sound {
    track: AudioTrackConfig,
    packets: Vec<EncodedPacket>,
    input: Vec<f32>,
}

/// `samples` samples of each channel's tone, from the first picture on,
/// encoded at `kbps`.
fn opus(channels: u8, kbps: u32, samples: usize) -> Sound {
    let config = AudioEncoderConfig {
        codec: AudioCodec::Opus,
        sample_rate: RATE,
        channels,
        bitrate_kbps: kbps,
    };
    let mut encoder = OpusEncoder::open(config).unwrap();
    let mut input = Vec::with_capacity(samples * usize::from(channels));
    for index in 0..samples {
        #[allow(clippy::cast_precision_loss)]
        let t = index as f64 / f64::from(RATE);
        for tone in &TONES[..usize::from(channels)] {
            #[allow(clippy::cast_possible_truncation)]
            input.push((0.3 * (TAU * tone * t).sin()) as f32);
        }
    }
    let mut packets = Vec::new();
    let mut at = START * i64::from(RATE);
    for block in input.chunks(480 * usize::from(channels)) {
        let count = block.len() / usize::from(channels);
        let bytes: Vec<u8> = block.iter().flat_map(|s| s.to_le_bytes()).collect();
        let frame = AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout: ChannelLayout::from_channel_count(channels).unwrap(),
            sample_rate: RATE,
            samples_per_channel: u32::try_from(count).unwrap(),
            data: Arc::from(bytes),
            pts: Timestamp::new(at, RATE),
        };
        encoder.feed(&frame).unwrap();
        encoder.drain(&mut packets).unwrap();
        at += i64::try_from(count).unwrap();
    }
    encoder.flush(&mut packets).unwrap();
    let track = AudioTrackConfig {
        codec: AudioCodec::Opus,
        sample_rate: RATE,
        channels,
        timescale: RATE,
        codec_config: encoder.codec_config(),
        priming_samples: encoder.delay_samples(),
        frame_samples: OPUS_FRAME_SAMPLES,
        name: "Voice".into(),
        language: *b"eng",
        default: true,
        avg_bitrate: kbps * 1_000,
        max_bitrate: kbps * 1_000,
    };
    Sound {
        track,
        packets,
        input,
    }
}

/// The video and `sound` in `container`.
fn write(container: Container, sound: &Sound) -> Vec<u8> {
    let scratch = Scratch::new(&format!("write-{container:?}-{}", sound.track.channels));
    let path = scratch.0.join("file");
    let mut packets: Vec<(usize, &EncodedPacket)> = av1().0.iter().map(|p| (0, p)).collect();
    packets.extend(sound.packets.iter().map(|packet| (1, packet)));
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    let mut writer = Muxer::default()
        .open(
            container,
            vec![video_track(), TrackConfig::Audio(sound.track.clone())],
            Box::new(std::fs::File::create(&path).unwrap()),
        )
        .unwrap_or_else(|error| panic!("{container:?}: {error}"));
    for (track, packet) in packets {
        writer.write_packet(track, packet).unwrap();
    }
    let summary = writer.finish().unwrap();
    // The video's second; the end mark is no sample.
    assert_eq!(summary.duration.as_millis(), 1_000, "{container:?}");
    let sounds = sound.packets.len() - 1;
    assert_eq!(summary.samples, FRAMES.unsigned_abs() + sounds as u64);
    drop(writer);
    std::fs::read(&path).unwrap()
}

/// The sound of `path` as FFmpeg decodes it, interleaved floats.
fn decode(path: &Path) -> Vec<f32> {
    let output = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-v", "error", "-xerror"])
        .args(support::read_options(true))
        .arg("-i")
        .arg(path)
        .args(["-map", "0:a:0", "-f", "f32le", "-c:a", "pcm_f32le", "-"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stderr.trim().is_empty(),
        "ffmpeg: {stderr}"
    );
    output
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect()
}

/// Samples per channel FFmpeg plays of `sound` in `container`: those given,
/// and the padding of the last packet in a fragmented MP4.
fn played(container: Container, sound: &Sound) -> usize {
    if container == Container::FMp4 {
        let packets = sound
            .packets
            .iter()
            .filter(|packet| packet.audio_end_at().is_none())
            .count();
        packets * OPUS_FRAME_SAMPLES as usize - sound.track.priming_samples as usize
    } else {
        sound.input.len() / usize::from(sound.track.channels)
    }
}

/// Signal to noise of `decoded` against `wanted`, in dB.
fn snr(wanted: &[f32], decoded: &[f32]) -> f64 {
    let energy = |values: &mut dyn Iterator<Item = f64>| values.map(|v| v * v).sum::<f64>();
    let signal = energy(&mut wanted.iter().map(|s| f64::from(*s)));
    let noise = energy(
        &mut wanted
            .iter()
            .zip(decoded)
            .map(|(a, b)| f64::from(*a) - f64::from(*b)),
    );
    10.0 * (signal / noise.max(f64::MIN_POSITIVE)).log10()
}

/// The file `bytes` decodes to `sound`'s input: as many samples, each in
/// its place.
fn check_decoded(
    (label, container): (&str, Container),
    scratch: &Scratch,
    bytes: &[u8],
    sound: &Sound,
) {
    let decoded = decode(&scratch.file(label, bytes));
    let channels = usize::from(sound.track.channels);
    let ratio = snr(&sound.input, &decoded);
    println!(
        "{label}: {} of {} samples, {ratio:.1} dB",
        decoded.len() / channels,
        sound.input.len() / channels
    );
    assert_eq!(
        decoded.len() / channels,
        played(container, sound),
        "{label}: samples"
    );
    assert!(ratio > 20.0, "{label}: {ratio:.1} dB");
}

/// The classic file `plan` makes of `source`.
fn classic(source: &[u8], plan: Result<Defragmented, DefragmentError>) -> Vec<u8> {
    let mut out = Vec::new();
    write_defragmented(&plan.unwrap(), &mut Cursor::new(source), &mut out, &|| {
        false
    })
    .unwrap();
    out
}

/// A recording finished in memory.
struct InMemory(Cursor<Vec<u8>>);

impl std::io::Read for InMemory {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl std::io::Write for InMemory {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl std::io::Seek for InMemory {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(to)
    }
}

impl FinishFile for InMemory {
    fn sync(&mut self) -> std::io::Result<()> {
        Ok(())
    }

    fn truncate(&mut self, len: u64) -> std::io::Result<()> {
        self.0
            .get_mut()
            .truncate(usize::try_from(len).unwrap_or(usize::MAX));
        Ok(())
    }
}

/// How many times the bytes `needle` are in `data`.
fn count(data: &[u8], needle: &[u8]) -> usize {
    data.windows(needle.len())
        .filter(|window| *window == needle)
        .count()
}

#[test]
fn every_container_plays_back_exactly_the_samples_given() {
    let sound = opus(2, 160, SAMPLES);
    let fragmented = write(Container::FMp4, &sound);
    let matroska = write(Container::Mkv, &sound);
    let files = [
        ("matroska.mkv", matroska.clone()),
        ("webm.webm", write(Container::WebM, &sound)),
        ("classic.mp4", write(Container::Mp4, &sound)),
        (
            "remuxed.mp4",
            classic(&fragmented, plan_defragment(&mut Cursor::new(&fragmented))),
        ),
        ("finished.mp4", {
            let mut file = InMemory(Cursor::new(fragmented.clone()));
            finish_file(&mut file, ClassicFlavor::Mp4).unwrap();
            file.0.into_inner()
        }),
        (
            "from-matroska.mp4",
            classic(&matroska, plan_matroska_remux(&mut Cursor::new(&matroska))),
        ),
        ("fragmented.mp4", fragmented),
    ];
    for (name, bytes) in &files {
        // MP4 says the record, the pre-roll and which samples need it.
        if Path::new(name)
            .extension()
            .is_some_and(|kind| kind == "mp4")
        {
            // A file finished in place keeps the movie it was recorded
            // with, as bytes nobody reads.
            let movies = if *name == "finished.mp4" { 2 } else { 1 };
            assert_eq!(count(bytes, b"dOps"), movies, "{name}");
            assert_eq!(count(bytes, b"sgpd\x01\0\0\0roll"), movies, "{name}");
            assert!(count(bytes, b"sbgp\0\0\0\0roll") >= 1, "{name}");
        }
    }
    if !ffmpeg_available("every_container_plays_back_exactly_the_samples_given") {
        return;
    }
    let scratch = Scratch::new("exact");
    for (name, bytes) in &files {
        let container = if *name == "fragmented.mp4" {
            Container::FMp4
        } else {
            Container::Mp4
        };
        check_decoded((name, container), &scratch, bytes, &sound);
    }
}

#[test]
fn matroska_says_the_pre_skip_the_pre_roll_and_the_padding() {
    let sound = opus(2, 128, SAMPLES);
    for container in [Container::Mkv, Container::WebM] {
        let scan = scan_matroska(&write(container, &sound)).unwrap();
        let track = &scan.tracks[1];
        assert_eq!(track.codec_id, "A_OPUS");
        assert_eq!(
            track.codec_private,
            sound.track.codec_config.as_deref().map(<[u8]>::to_vec)
        );
        let skip = u64::from(sound.track.priming_samples);
        assert_eq!(track.codec_delay_ns, skip * 1_000_000_000 / u64::from(RATE));
        assert_eq!(track.seek_pre_roll_ns, 80_000_000);

        let blocks: Vec<_> = scan.blocks.iter().filter(|b| b.track == 2).collect();
        assert_eq!(blocks.len(), sound.packets.len() - 1);
        let (last, others) = blocks.split_last().unwrap();
        assert!(others.iter().all(|block| block.discard_padding_ns == 0));
        // What the packets hold past the pre-skip and the input.
        let frame = i64::from(OPUS_FRAME_SAMPLES);
        let coded = i64::try_from(blocks.len()).unwrap() * frame;
        let padding = coded - i64::try_from(skip).unwrap() - i64::try_from(SAMPLES).unwrap();
        assert!((1..frame).contains(&padding));
        let expected = padding * 1_000_000_000 / i64::from(RATE);
        assert!(
            (last.discard_padding_ns - expected).abs() <= 1,
            "{container:?}: {} ns, not {expected}",
            last.discard_padding_ns
        );
    }
}

#[test]
fn mono_and_surround_keep_every_channel_in_its_place() {
    for (channels, kbps) in [(1, 96), (6, 512)] {
        let sound = opus(channels, kbps, SAMPLES);
        let files: Vec<(Container, Vec<u8>)> = [
            Container::FMp4,
            Container::Mp4,
            Container::Mkv,
            Container::WebM,
        ]
        .into_iter()
        .map(|container| (container, write(container, &sound)))
        .collect();
        if !ffmpeg_available("mono_and_surround_keep_every_channel_in_its_place") {
            continue;
        }
        let scratch = Scratch::new(&format!("channels-{channels}"));
        for (container, bytes) in &files {
            let name = format!("{container:?}-{channels}.{}", container.extension());
            let decoded = decode(&scratch.file(&name, bytes));
            assert_eq!(
                decoded.len() / usize::from(channels),
                played(*container, &sound),
                "{name}: samples"
            );
            // Channel by channel: a swapped pair would be all noise.
            let count = usize::from(channels);
            for channel in 0..count {
                let of = |samples: &[f32]| -> Vec<f32> {
                    samples
                        .iter()
                        .skip(channel)
                        .step_by(count)
                        .copied()
                        .collect()
                };
                let ratio = snr(&of(&sound.input), &of(&decoded));
                assert!(ratio > 15.0, "{name}, channel {channel}: {ratio:.1} dB");
            }
        }
    }
}

#[test]
fn a_stream_without_padding_and_one_of_a_single_packet_are_whole() {
    let skip = usize::try_from(opus(2, 128, 1).track.priming_samples).unwrap();
    let whole = 20 * OPUS_FRAME_SAMPLES as usize - skip;
    let available = ffmpeg_available("a_stream_without_padding_and_one_of_a_single_packet");
    let scratch = Scratch::new("edges");
    for samples in [whole, 1_500, 200] {
        let sound = opus(2, 128, samples);
        let marks = sound
            .packets
            .iter()
            .filter(|packet| packet.audio_end_at().is_some())
            .count();
        assert_eq!(marks, usize::from(samples != whole));
        // The sound alone, so that its end mark can come first.
        for container in [Container::FMp4, Container::Mkv] {
            let path = scratch.0.join("alone");
            let mut writer = Muxer::default()
                .open(
                    container,
                    vec![TrackConfig::Audio(sound.track.clone())],
                    Box::new(std::fs::File::create(&path).unwrap()),
                )
                .unwrap();
            for packet in &sound.packets {
                writer.write_packet(0, packet).unwrap();
            }
            let summary = writer.finish().unwrap();
            drop(writer);
            let nanos = samples as u128 * 1_000_000_000 / u128::from(RATE);
            assert!(
                summary.duration.as_nanos().abs_diff(nanos) <= 1,
                "{container:?}: {:?} for {samples} samples",
                summary.duration
            );
            // FFmpeg 9.1 leaves out one end of a packet that is both the
            // first and the last of a Matroska file, not the two.
            if available && samples > OPUS_FRAME_SAMPLES as usize {
                let name = format!("{samples}.{}", container.extension());
                let bytes = std::fs::read(&path).unwrap();
                let decoded = decode(&scratch.file(&name, &bytes));
                assert_eq!(decoded.len() / 2, played(container, &sound), "{name}");
            }
        }
    }
}

#[test]
fn a_track_without_a_right_record_is_refused_before_a_byte() {
    let sound = opus(2, 128, 1_000);
    let scratch = Scratch::new("refused");
    let path = scratch.0.join("file");
    for container in [
        Container::FMp4,
        Container::Mp4,
        Container::Mkv,
        Container::WebM,
    ] {
        for record in [None, Some(Bytes::from_static(b"OpusHead\x01\x01"))] {
            let track = AudioTrackConfig {
                codec_config: record,
                ..sound.track.clone()
            };
            let refused = Muxer::default().open(
                container,
                vec![video_track(), TrackConfig::Audio(track)],
                Box::new(std::fs::File::create(&path).unwrap()),
            );
            assert!(
                matches!(&refused, Err(MuxError::Unsupported(reason)) if reason.contains("OpusHead")),
                "{container:?}: {refused:?}"
            );
            drop(refused);
            assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        }
    }
    let quicktime = Muxer::default().open(
        Container::Mov,
        vec![video_track(), TrackConfig::Audio(sound.track.clone())],
        Box::new(Vec::<u8>::new()),
    );
    let Err(MuxError::Unsupported(reason)) = quicktime else {
        panic!("Opus in QuickTime opened");
    };
    assert!(reason.starts_with("Opus in QuickTime"), "{reason}");
}
