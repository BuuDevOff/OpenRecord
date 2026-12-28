//! Stem export (ADR-0204, `TASK.md` section 6 "multitrack export"):
//! recordings written by the workspace's muxers in a temporary folder,
//! each audio track exported to a WAV file by [`FileStemExporter`] with
//! the workspace's decoders ([`StemCodecs`]), and the WAV files read back
//! with a reader written here.
//!
//! - **PCM in Matroska** (every platform): every sample comes back bit
//!   for bit, a track that starts later begins with exactly that much
//!   silence, and a FLAC track is skipped by name.
//! - **AAC** in fragmented MP4, classic MP4, QuickTime and Matroska
//!   (Windows, through Media Foundation, the encoder and decoder a
//!   recording uses): each file holds its own tone at its level and not
//!   the other track's, the priming is gone, and a track that starts half
//!   a second late is silent for that half second. Elsewhere an AAC track
//!   is refused by name before anything is written.
//! - Cancelling, a recording that changed after the plan and a cut
//!   recording leave nothing behind.

use std::f64::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::cancellation::cancellation_pair;
use openrecord_application::ports::encoding::PacketFraming;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_application::ports::remux::stems::{
    StemCodec, StemDecoder, StemDecoders, StemError, StemExporter, StemProgress, StemRefusal,
    StemSample,
};
use openrecord_audio_codecs::flac::{FlacDepth, FlacEncoder, FLAC_BLOCK_SAMPLES};
use openrecord_audio_codecs::lpcm::{PcmEncoder, PcmFormat, PCM_PACKET_SAMPLES};
use openrecord_audio_codecs::stems::StemCodecs;
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};
use openrecord_muxing::{FileStemExporter, Muxer};

const RATE: u32 = 48_000;
/// Two seconds of audio.
const SECONDS: usize = 2;
const LEVEL: f64 = 0.25;
/// Where the first picture and the first sound sit on the capture clock,
/// in seconds: not zero, as in a recording.
const ORIGIN: i64 = 7;

/// A folder under the system's temporary directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("openrecord-stems-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// The names in `folder`, sorted.
    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn exporter() -> FileStemExporter {
    FileStemExporter::new(Arc::new(StemCodecs::new()))
}

// ---------------------------------------------------------------- video

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
/// Two seconds at 30 frames per second.
const FRAMES: i64 = 60;

/// A moving gradient, in I420, from time zero.
fn picture(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let step = usize::try_from(index).unwrap();
    let mut data = vec![128_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            data[y * w + x] = u8::try_from((x / 2 + y + 3 * step) % 200 + 16).unwrap();
        }
    }
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: Timestamp::new(ORIGIN * 30 + index, 30),
    }
}

/// The rav1e packets and `av1C` record of two seconds, encoded once: a
/// recording's video track, which classic MP4 and QuickTime need first
/// and the export leaves out.
fn av1() -> &'static (Vec<EncodedPacket>, Bytes) {
    static AV1: OnceLock<(Vec<EncodedPacket>, Bytes)> = OnceLock::new();
    AV1.get_or_init(|| {
        let config = VideoEncoderConfig {
            codec: VideoCodec::Av1,
            input_pixel_format: PixelFormat::I420,
            width: WIDTH,
            height: HEIGHT,
            frame_rate: FrameRate::FPS_30,
            color_space: ColorSpace::BT709_SDR,
            rate_control: RateControlMode::ConstantQuality { quality: 40 },
            gop: GopConfig {
                keyframe_interval_frames: 30,
                max_b_frames: 0,
                scene_cut_detection: false,
            },
            preset: QualityPreset::UltraFast,
            latency: LatencyMode::LowLatency,
        };
        let mut encoder =
            block_on(Rav1eBackend.open_video_encoder(&BackendId::new(RAV1E_BACKEND_ID), config))
                .expect("rav1e opens");
        let mut packets = Vec::new();
        for index in 0..FRAMES {
            let input = picture(index);
            loop {
                match encoder.feed(&input) {
                    Ok(()) => break,
                    Err(EncoderError::EncoderBusy) => encoder.drain(&mut packets).unwrap(),
                    Err(error) => panic!("encode failed: {error}"),
                }
            }
            encoder.drain(&mut packets).unwrap();
        }
        encoder.flush(&mut packets).unwrap();
        (packets, encoder.codec_config().expect("av1C record"))
    })
}

fn video_track() -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        timescale: FrameRate::FPS_30.num,
        codec_config: Some(av1().1.clone()),
        color_space: ColorSpace::BT709_SDR,
    })
}

// ---------------------------------------------------------------- audio

/// An encoded track: its container entry and its packets.
#[derive(Debug, Clone)]
struct Audio {
    track: AudioTrackConfig,
    packets: Vec<EncodedPacket>,
}

/// Interleaved tones, one per channel, at [`LEVEL`].
fn tones(tones: &[f64]) -> Vec<f32> {
    let frames = SECONDS * RATE as usize;
    let mut out = Vec::with_capacity(frames * tones.len());
    for index in 0..frames {
        #[allow(clippy::cast_precision_loss)]
        let t = index as f64 / f64::from(RATE);
        for tone in tones {
            #[allow(clippy::cast_possible_truncation)]
            out.push((LEVEL * (TAU * tone * t).sin()) as f32);
        }
    }
    out
}

/// Feed `samples` (interleaved, `channels` channels) to `encoder` in
/// 10 ms frames starting `first` samples after [`ORIGIN`], then
/// flush; the track as a recording declares it, named `name`.
fn encode(
    mut encoder: Box<dyn AudioEncoder>,
    frame_samples: u32,
    samples: &[f32],
    first: i64,
    name: &str,
) -> Audio {
    let config = *encoder.config();
    let channels = usize::from(config.channels);
    let layout = ChannelLayout::from_channel_count(config.channels).unwrap();
    let first = first + ORIGIN * i64::from(RATE);
    let mut packets = Vec::new();
    for (block, chunk) in samples.chunks(480 * channels).enumerate() {
        let frame = AudioFrame {
            format: SampleFormat::F32Interleaved,
            layout,
            sample_rate: RATE,
            samples_per_channel: u32::try_from(chunk.len() / channels).unwrap(),
            data: Arc::from(
                chunk
                    .iter()
                    .flat_map(|s| s.to_le_bytes())
                    .collect::<Vec<u8>>(),
            ),
            pts: Timestamp::new(first + 480 * i64::try_from(block).unwrap(), RATE),
        };
        encoder.feed(&frame).expect("feed audio");
        encoder.drain(&mut packets).expect("drain audio");
    }
    encoder.flush(&mut packets).expect("flush audio");
    let bitrate = config.bitrate_kbps * 1000;
    Audio {
        track: AudioTrackConfig {
            codec: config.codec,
            sample_rate: RATE,
            channels: config.channels,
            timescale: RATE,
            codec_config: encoder.codec_config(),
            priming_samples: encoder.delay_samples(),
            frame_samples,
            name: name.into(),
            language: *b"und",
            default: false,
            avg_bitrate: bitrate,
            max_bitrate: bitrate,
        },
        packets,
    }
}

fn lossless(codec: AudioCodec, channels: u8) -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec,
        sample_rate: RATE,
        channels,
        bitrate_kbps: 0,
    }
}

fn pcm(format: PcmFormat, samples: &[f32], channels: u8, first: i64, name: &str) -> Audio {
    let encoder = PcmEncoder::open(lossless(AudioCodec::Pcm, channels), format).unwrap();
    encode(Box::new(encoder), PCM_PACKET_SAMPLES, samples, first, name)
}

fn flac(samples: &[f32], channels: u8, name: &str) -> Audio {
    let encoder = FlacEncoder::open(lossless(AudioCodec::Flac, channels), FlacDepth::S16).unwrap();
    encode(Box::new(encoder), FLAC_BLOCK_SAMPLES, samples, 0, name)
}

/// Write `audio` as `container` into `dir`, after the video track when
/// `video`, every packet in decoding order as a mux thread receives
/// them; the file's path.
fn write(container: Container, dir: &Path, name: &str, video: bool, audio: &[Audio]) -> PathBuf {
    let path = dir.join(format!("{name}.{}", container.extension()));
    let first = usize::from(video);
    let mut tracks: Vec<TrackConfig> = video.then(video_track).into_iter().collect();
    tracks.extend(
        audio
            .iter()
            .map(|stream| TrackConfig::Audio(stream.track.clone())),
    );
    let mut packets: Vec<(usize, &EncodedPacket)> = if video {
        av1().0.iter().map(|packet| (0, packet)).collect()
    } else {
        Vec::new()
    };
    packets.extend(audio.iter().enumerate().flat_map(|(index, stream)| {
        stream
            .packets
            .iter()
            .map(move |packet| (index + first, packet))
    }));
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    let file = std::fs::File::create(&path).unwrap();
    let mut writer = Muxer::default()
        .open(container, tracks, Box::new(file))
        .unwrap_or_else(|error| panic!("{container:?}: {error}"));
    for (track, packet) in packets {
        writer.write_packet(track, packet).expect("write packet");
    }
    writer.finish().expect("finish");
    path
}

/// Every payload of `audio`, joined: what a PCM track stores.
fn payloads(audio: &Audio) -> Vec<u8> {
    audio
        .packets
        .iter()
        .flat_map(|packet| packet.data.iter().copied())
        .collect()
}

// ---------------------------------------------------------------- WAV

/// What a WAV file holds, read with no help from the code under test.
#[derive(Debug)]
struct Wav {
    /// 1 integer PCM, 3 float (the sub-format of an extensible one).
    format: u16,
    channels: u16,
    rate: u32,
    bits: u16,
    data: Vec<u8>,
}

impl Wav {
    fn read(path: &Path) -> Self {
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        let riff = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        assert_eq!(riff + 8, bytes.len(), "the RIFF size covers the file");
        let u16_at = |at: usize| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
        let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let mut at = 12;
        let mut wav = Self {
            format: 0,
            channels: 0,
            rate: 0,
            bits: 0,
            data: Vec::new(),
        };
        while at + 8 <= bytes.len() {
            let id = &bytes[at..at + 4];
            let size = u32_at(at + 4) as usize;
            let body = at + 8;
            match id {
                b"fmt " => {
                    wav.format = u16_at(body);
                    wav.channels = u16_at(body + 2);
                    wav.rate = u32_at(body + 4);
                    wav.bits = u16_at(body + 14);
                    assert_eq!(
                        u16_at(body + 12),
                        wav.channels * wav.bits / 8,
                        "block align"
                    );
                    if wav.format == 0xFFFE {
                        assert_eq!(size, 40);
                        wav.format = u16_at(body + 24);
                    }
                }
                b"data" => wav.data = bytes[body..body + size].to_vec(),
                _ => {}
            }
            at = body + size + size % 2;
        }
        assert_eq!(at, bytes.len(), "whole chunks to the end");
        wav
    }

    fn frames(&self) -> usize {
        self.data.len() / usize::from(self.channels * self.bits / 8)
    }

    /// Channel `channel` of 32-bit float data.
    fn floats(&self, channel: usize) -> Vec<f32> {
        assert_eq!((self.format, self.bits), (3, 32));
        self.data
            .as_chunks::<4>()
            .0
            .iter()
            .skip(channel)
            .step_by(usize::from(self.channels))
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    }
}

/// Amplitude of `frequency` in `samples` (Goertzel over whole cycles).
fn amplitude(samples: &[f32], frequency: f64) -> f64 {
    let rate = f64::from(RATE);
    #[allow(clippy::cast_precision_loss)]
    let cycles = (samples.len() as f64 * frequency / rate).floor();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let len = (cycles * rate / frequency).round() as usize;
    let samples = &samples[..len.min(samples.len())];
    let coefficient = 2.0 * (TAU * frequency / rate).cos();
    let (mut s1, mut s2) = (0.0_f64, 0.0_f64);
    for &sample in samples {
        let s0 = f64::from(sample) + coefficient * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    let power = s1 * s1 + s2 * s2 - coefficient * s1 * s2;
    #[allow(clippy::cast_precision_loss)]
    let n = samples.len() as f64;
    2.0 * power.max(0.0).sqrt() / n
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

// ---------------------------------------------------------------- PCM

#[test]
#[allow(clippy::too_many_lines)]
fn pcm_tracks_in_matroska_come_back_bit_for_bit_in_order_and_in_time() {
    let dir = Scratch::new("pcm");
    // 100 ms late: a whole number of Matroska milliseconds.
    let late: usize = 4_800;
    let mic = pcm(PcmFormat::S16Le, &tones(&[440.0, 550.0]), 2, 0, "Mic");
    let desktop = pcm(
        PcmFormat::S24Le,
        &tones(&[660.0]),
        1,
        i64::try_from(late).unwrap(),
        "Desktop: game",
    );
    let old = flac(&tones(&[770.0]), 1, "Old");
    let bed = pcm(
        PcmFormat::F32Le,
        &tones(&[300.0, 350.0, 400.0, 60.0, 450.0, 500.0]),
        6,
        0,
        "",
    );
    let source = write(
        Container::Mkv,
        &dir.0,
        "Show",
        false,
        &[mic.clone(), desktop.clone(), old, bed.clone()],
    );
    let before = std::fs::read(&source).unwrap();

    let plan = exporter().plan(&source).expect("plan");
    let names: Vec<&str> = plan.tracks.iter().map(|t| t.file_name.as_str()).collect();
    assert_eq!(
        names,
        ["Mic.wav", "Desktop_ game.wav", "Old.wav", "Track 4.wav"]
    );
    assert_eq!(
        plan.tracks
            .iter()
            .map(|t| t.codec.as_str())
            .collect::<Vec<_>>(),
        ["PCM", "PCM", "FLAC", "PCM"]
    );
    assert_eq!(
        plan.tracks[2].refused,
        Some(StemRefusal::NoDecoder {
            codec: "FLAC".into()
        })
    );
    let frames = (SECONDS * RATE as usize) as u64;
    assert_eq!(plan.tracks[0].frames, frames);
    assert_eq!(plan.tracks[1].frames, frames + late as u64);

    let (_keep, cancel) = cancellation_pair();
    let mut steps: Vec<StemProgress> = Vec::new();
    let done = exporter()
        .export(&plan, &mut |step| steps.push(step), &cancel)
        .expect("export");
    assert_eq!(
        done.folder.file_name().unwrap().to_string_lossy(),
        "Show stems"
    );
    assert_eq!(
        Scratch::names(&done.folder),
        ["Desktop_ game.wav", "Mic.wav", "Track 4.wav"]
    );
    assert_eq!(
        done.skipped,
        [(
            "Old".to_owned(),
            StemRefusal::NoDecoder {
                codec: "FLAC".into()
            }
        )]
    );
    assert_eq!(done.bytes, plan.output_len());
    let sizes: u64 = done
        .files
        .iter()
        .map(|file| std::fs::metadata(file).unwrap().len())
        .sum();
    assert_eq!(sizes, plan.output_len(), "every file as long as planned");
    assert_eq!(
        std::fs::read(&source).unwrap(),
        before,
        "the recording is unchanged"
    );

    // Progress only grows, names every file and ends at 100 %.
    assert!(steps
        .windows(2)
        .all(|pair| pair[0].written <= pair[1].written));
    assert_eq!(
        steps.iter().map(|step| step.file).max(),
        Some(3),
        "{steps:?}"
    );
    assert!(steps.iter().all(|step| step.files == 3));
    assert_eq!(steps.last().map(StemProgress::percent), Some(100));

    let mic_wav = Wav::read(&done.folder.join("Mic.wav"));
    assert_eq!(
        (mic_wav.format, mic_wav.channels, mic_wav.rate, mic_wav.bits),
        (1, 2, RATE, 16)
    );
    assert_eq!(mic_wav.data, payloads(&mic), "16-bit stereo bit for bit");

    let desktop_wav = Wav::read(&done.folder.join("Desktop_ game.wav"));
    assert_eq!(
        (desktop_wav.format, desktop_wav.channels, desktop_wav.bits),
        (1, 1, 24)
    );
    let lead = late * 3;
    assert!(
        desktop_wav.data[..lead].iter().all(|&byte| byte == 0),
        "silence until the track starts"
    );
    assert_eq!(
        &desktop_wav.data[lead..],
        &payloads(&desktop)[..],
        "24-bit mono bit for bit, 100 ms late"
    );
    assert_eq!(desktop_wav.frames(), SECONDS * RATE as usize + late);

    let bed_wav = Wav::read(&done.folder.join("Track 4.wav"));
    assert_eq!((bed_wav.format, bed_wav.channels, bed_wav.bits), (3, 6, 32));
    assert_eq!(bed_wav.data, payloads(&bed), "float 5.1 bit for bit");
    // The LFE, fourth, carries its own tone.
    let lfe = bed_wav.floats(3);
    assert!((db(amplitude(&lfe, 60.0) / LEVEL)).abs() < 0.1);
    assert!(db(amplitude(&lfe, 300.0) / LEVEL) < -60.0);
}

#[test]
fn cancelling_removes_what_was_written() {
    let dir = Scratch::new("cancel");
    let source = write(
        Container::Mkv,
        &dir.0,
        "Clip",
        false,
        &[
            pcm(PcmFormat::S16Le, &tones(&[440.0]), 1, 0, "A"),
            pcm(PcmFormat::S16Le, &tones(&[550.0]), 1, 0, "B"),
        ],
    );
    let plan = exporter().plan(&source).unwrap();
    let (canceller, cancel) = cancellation_pair();
    let mut canceller = Some(canceller);
    let refused = exporter().export(
        &plan,
        &mut |step| {
            // Once the second file has begun.
            if step.file == 2 {
                if let Some(canceller) = canceller.take() {
                    canceller.cancel();
                }
            }
        },
        &cancel,
    );
    assert_eq!(refused, Err(StemError::Cancelled));
    assert_eq!(
        Scratch::names(&dir.0),
        ["Clip.mkv"],
        "no folder and no file left"
    );
}

#[test]
fn a_recording_changed_after_the_plan_is_refused() {
    let dir = Scratch::new("changed");
    let samples = tones(&[440.0]);
    let a = |samples: &[f32]| pcm(PcmFormat::S16Le, samples, 1, 0, "A");
    let source = write(Container::Mkv, &dir.0, "Clip", false, &[a(&samples)]);
    let plan = exporter().plan(&source).unwrap();
    // The same name, written again a second shorter.
    write(
        Container::Mkv,
        &dir.0,
        "Clip",
        false,
        &[a(&samples[..RATE as usize])],
    );
    let (_keep, cancel) = cancellation_pair();
    assert_eq!(
        exporter().export(&plan, &mut |_| {}, &cancel),
        Err(StemError::Changed)
    );
    assert_eq!(Scratch::names(&dir.0), ["Clip.mkv"]);
}

#[test]
fn a_cut_or_foreign_file_is_refused_before_anything_is_written() {
    let dir = Scratch::new("cut");
    let audio = pcm(PcmFormat::S16Le, &tones(&[440.0]), 1, 0, "A");
    let mkv = write(
        Container::Mkv,
        &dir.0,
        "Clip",
        false,
        std::slice::from_ref(&audio),
    );
    let bytes = std::fs::read(&mkv).unwrap();
    std::fs::write(&mkv, &bytes[..bytes.len() - 1_000]).unwrap();
    assert_eq!(exporter().plan(&mkv), Err(StemError::NotFinished));

    let text = dir.0.join("notes.mp4");
    std::fs::write(&text, b"not a recording at all").unwrap();
    assert_eq!(exporter().plan(&text), Err(StemError::SourceUnsupported));
    assert_eq!(
        exporter().plan(&dir.0.join("gone.mkv")),
        Err(StemError::Unreadable)
    );

    let only_flac = write(
        Container::Mkv,
        &dir.0,
        "Lossless",
        false,
        &[flac(&tones(&[440.0]), 1, "F")],
    );
    assert_eq!(
        exporter().plan(&only_flac),
        Err(StemError::NothingDecodable(StemRefusal::NoDecoder {
            codec: "FLAC".into()
        }))
    );
}

// ---------------------------------------------------------------- AAC

/// AAC packets with the right configuration and nothing a decoder could
/// read: enough to see a refusal by name, which comes before decoding.
fn fake_aac(channels: u8, name: &str) -> Audio {
    let config = openrecord_audio_codecs::asc::aac_lc(RATE, channels).unwrap();
    let packets = (0..100_i64)
        .map(|k| {
            let at = Timestamp::new(ORIGIN * i64::from(RATE) + 1024 * k, RATE);
            EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from_static(&[0x21, 0x10, 0x04, 0x60, 0x8C, 0x1C]),
                pts: at,
                dts: at,
                is_keyframe: true,
            }
        })
        .collect();
    Audio {
        track: AudioTrackConfig {
            codec: AudioCodec::Aac,
            sample_rate: RATE,
            channels,
            timescale: RATE,
            codec_config: Some(Bytes::copy_from_slice(&config)),
            priming_samples: 0,
            frame_samples: 1024,
            name: name.into(),
            language: *b"und",
            default: true,
            avg_bitrate: 128_000,
            max_bitrate: 128_000,
        },
        packets,
    }
}

/// The workspace's decoders as a host without an AAC decoder has them:
/// what the exporter does there, run on every platform.
struct NoAac;

impl StemDecoders for NoAac {
    fn output(&self, codec: &StemCodec, channels: u16) -> Result<StemSample, StemRefusal> {
        match codec {
            StemCodec::Aac { .. } => Err(StemRefusal::NeedsWindows {
                codec: "AAC".into(),
            }),
            other => StemCodecs::new().output(other, channels),
        }
    }

    fn open(
        &self,
        codec: &StemCodec,
        sample_rate: u32,
        channels: u16,
    ) -> Result<Box<dyn StemDecoder>, StemRefusal> {
        self.output(codec, channels)?;
        StemCodecs::new().open(codec, sample_rate, channels)
    }
}

#[test]
fn a_track_the_decoders_refuse_is_named_and_the_others_are_exported() {
    let dir = Scratch::new("refused");
    let exporter = FileStemExporter::new(Arc::new(NoAac));
    for container in [Container::FMp4, Container::Mkv] {
        let only_aac = write(container, &dir.0, "Aac", false, &[fake_aac(2, "Game")]);
        assert_eq!(
            exporter.plan(&only_aac),
            Err(StemError::NothingDecodable(StemRefusal::NeedsWindows {
                codec: "AAC".into()
            })),
            "{container:?}"
        );
    }
    let mixed = write(
        Container::Mkv,
        &dir.0,
        "Mixed",
        false,
        &[
            fake_aac(2, "Game"),
            pcm(PcmFormat::S16Le, &tones(&[440.0]), 1, 0, "Mic"),
        ],
    );
    let plan = exporter.plan(&mixed).expect("plan");
    let (_keep, cancel) = cancellation_pair();
    let done = exporter
        .export(&plan, &mut |_| {}, &cancel)
        .expect("export");
    assert_eq!(Scratch::names(&done.folder), ["Mic.wav"]);
    assert_eq!(
        done.skipped,
        [(
            "Game".to_owned(),
            StemRefusal::NeedsWindows {
                codec: "AAC".into()
            }
        )]
    );
}

/// A stand-in AAC decoder for every platform: each packet of
/// [`fake_aac`] becomes its samples, all of the value of the packet's
/// first byte, one packet late as a real decoder may give them.
struct Tagged;

struct TaggedDecoder(Option<u8>);

impl TaggedDecoder {
    fn give(tag: Option<u8>, out: &mut Vec<u8>) {
        if let Some(tag) = tag {
            for _ in 0..1024 {
                out.extend(i16::from(tag).to_le_bytes());
            }
        }
    }
}

impl StemDecoders for Tagged {
    fn output(&self, _: &StemCodec, _: u16) -> Result<StemSample, StemRefusal> {
        Ok(StemSample::I16)
    }

    fn open(&self, _: &StemCodec, _: u32, _: u16) -> Result<Box<dyn StemDecoder>, StemRefusal> {
        Ok(Box::new(TaggedDecoder(None)))
    }
}

impl StemDecoder for TaggedDecoder {
    fn decode(&mut self, packet: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
        Self::give(self.0.replace(packet[0]), out);
        Ok(())
    }

    fn finish(&mut self, out: &mut Vec<u8>) -> Result<(), String> {
        Self::give(self.0.take(), out);
        Ok(())
    }
}

/// The top-level boxes of `data`: each type and range.
fn top_level(data: &[u8]) -> Vec<([u8; 4], std::ops::Range<usize>)> {
    let mut boxes = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        let size = if size == 1 {
            usize::try_from(u64::from_be_bytes(
                data[at + 8..at + 16].try_into().unwrap(),
            ))
            .unwrap()
        } else {
            size
        };
        boxes.push((data[at + 4..at + 8].try_into().unwrap(), at..at + size));
        at += size;
    }
    boxes
}

#[test]
fn time_a_repaired_copy_left_out_is_silence_and_the_rest_stays_in_time() {
    let dir = Scratch::new("gap");
    // 12.8 s of sound, each packet of its own value.
    let mut sound = fake_aac(1, "Mic");
    let template = sound.packets[0].clone();
    sound.packets = (0..600_i64)
        .map(|k| {
            let mut packet = template.clone();
            packet.data = Bytes::from(vec![u8::try_from(1 + k % 120).unwrap(); 8]);
            packet.pts = Timestamp::new(ORIGIN * i64::from(RATE) + 1024 * k, RATE);
            packet.dts = packet.pts;
            packet
        })
        .collect();
    let whole = write(Container::FMp4, &dir.0, "Whole", false, &[sound]);
    // A copy without two fragments of its middle, as a repair past damage
    // leaves it: every later fragment keeps its decoding time.
    let data = std::fs::read(&whole).unwrap();
    let boxes = top_level(&data);
    let moofs: Vec<usize> = boxes
        .iter()
        .filter(|(kind, _)| kind == b"moof")
        .map(|(_, range)| range.start)
        .collect();
    assert!(moofs.len() >= 5, "{} fragments", moofs.len());
    let copy = dir.0.join("Copy.mp4");
    std::fs::write(&copy, [&data[..moofs[1]], &data[moofs[3]..]].concat()).unwrap();

    let export = |source: &Path| {
        let exporter = FileStemExporter::new(Arc::new(Tagged));
        let plan = exporter.plan(source).expect("plan");
        let (_keep, cancel) = cancellation_pair();
        let done = exporter
            .export(&plan, &mut |_| {}, &cancel)
            .expect("export");
        assert_eq!(done.bytes, plan.output_len());
        Wav::read(&done.files[0]).data
    };
    let (full, cut) = (export(&whole), export(&copy));
    assert_eq!(full.len(), 600 * 1024 * 2);
    assert_eq!(cut.len(), full.len(), "as long as the recording");
    let packet = 1024 * 2;
    let silent: Vec<usize> = (0..600)
        .filter(|k| {
            let range = k * packet..(k + 1) * packet;
            if cut[range.clone()].iter().all(|&byte| byte == 0) {
                return true;
            }
            assert_eq!(cut[range.clone()], full[range], "packet {k} is in time");
            false
        })
        .collect();
    assert!(!silent.is_empty(), "the fragments left out are silent");
    assert!(
        silent.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "one gap: {silent:?}"
    );
    assert!(silent[0] > 0 && *silent.last().unwrap() < 599, "{silent:?}");
}

/// The computer slept while it recorded: the packets jump forward, and a
/// container says so in the time of a block or in how long a packet lasts.
#[test]
fn time_left_out_while_the_computer_slept_is_silence() {
    let dir = Scratch::new("slept");
    let mut sound = fake_aac(1, "Mic");
    // 100 packets, twice 15 s apart in their middle. A whole number of
    // milliseconds, which Matroska keeps.
    let slept = 15 * i64::from(RATE);
    for (k, packet) in sound.packets.iter_mut().enumerate() {
        packet.data = Bytes::from(vec![u8::try_from(k + 1).unwrap(); 8]);
        let naps = i64::from(k >= 40) + i64::from(k >= 70);
        packet.pts = Timestamp::new(packet.pts.ticks + naps * slept, RATE);
        packet.dts = packet.pts;
    }
    for container in [
        Container::FMp4,
        Container::Mp4,
        Container::Mov,
        Container::Mkv,
    ] {
        let label = format!("{container:?}");
        let source = write(container, &dir.0, &label, true, &[sound.clone()]);
        let exporter = FileStemExporter::new(Arc::new(Tagged));
        let plan = exporter.plan(&source).expect("plan");
        let (_keep, cancel) = cancellation_pair();
        let done = exporter
            .export(&plan, &mut |_| {}, &cancel)
            .expect("export");
        let samples: Vec<i16> = Wav::read(&done.files[0])
            .data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|sample| i16::from_le_bytes(*sample))
            .collect();
        let whole = 100 * 1024 + 2 * usize::try_from(slept).unwrap();
        assert!(
            samples.len().abs_diff(whole) <= 48,
            "{label}: {} of {whole} samples",
            samples.len()
        );
        for k in 0..100_usize {
            let naps = usize::from(k >= 40) + usize::from(k >= 70);
            let middle = k * 1024 + 512 + naps * usize::try_from(slept).unwrap();
            assert_eq!(
                usize::try_from(samples[middle]).unwrap(),
                k + 1,
                "{label}: packet {k}"
            );
        }
        for nap in [40 * 1024 + 48, 70 * 1024 + 48 + 15 * RATE as usize] {
            let quiet = &samples[nap..nap + 15 * RATE as usize - 96];
            assert!(quiet.iter().all(|&sample| sample == 0), "{label}");
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
#[test]
fn aac_is_refused_by_name_without_a_decoder_of_the_system() {
    let dir = Scratch::new("aac-elsewhere");
    for container in [Container::FMp4, Container::Mkv] {
        let source = write(container, &dir.0, "Clip", false, &[fake_aac(2, "Game")]);
        assert_eq!(
            exporter().plan(&source),
            Err(StemError::NothingDecodable(StemRefusal::NeedsWindows {
                codec: "AAC".into()
            })),
            "{container:?}"
        );
    }
}

/// An AAC track encoded by the system.
#[cfg(any(windows, target_os = "macos"))]
fn aac(samples: &[f32], channels: u8, first: i64, name: &str) -> Audio {
    #[cfg(target_os = "macos")]
    use openrecord_audio_codecs::AtAacEncoder as SystemEncoder;
    #[cfg(windows)]
    use openrecord_audio_codecs::MfAacEncoder as SystemEncoder;

    let encoder = SystemEncoder::open(AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: RATE,
        channels,
        bitrate_kbps: if channels == 1 { 96 } else { 160 },
    })
    .expect("the AAC encoder of the system");
    encode(Box::new(encoder), 1024, samples, first, name)
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
#[allow(clippy::too_many_lines)]
fn aac_tracks_decode_to_their_own_tones_in_every_container_that_takes_aac() {
    let dir = Scratch::new("aac");
    let half = i64::from(RATE / 2);
    let voice = aac(&tones(&[440.0]), 1, 0, "Voice");
    let game = aac(&tones(&[520.0, 660.0]), 2, half, "Game");
    for container in [
        Container::FMp4,
        Container::Mp4,
        Container::Mov,
        Container::Mkv,
    ] {
        let label = format!("{container:?}");
        let source = write(
            container,
            &dir.0,
            &label,
            true,
            &[voice.clone(), game.clone()],
        );
        let plan = exporter().plan(&source).expect("plan");
        assert!(
            plan.tracks
                .iter()
                .all(openrecord_application::ports::remux::stems::StemTrack::is_exported),
            "{label}"
        );
        let (_keep, cancel) = cancellation_pair();
        let done = exporter()
            .export(&plan, &mut |_| {}, &cancel)
            .unwrap_or_else(|error| panic!("{label}: {error}"));
        assert_eq!(
            Scratch::names(&done.folder),
            ["Game.wav", "Voice.wav"],
            "{label}"
        );
        let sizes: u64 = done
            .files
            .iter()
            .map(|file| std::fs::metadata(file).unwrap().len())
            .sum();
        assert_eq!(sizes, plan.output_len(), "{label}");

        let rate = RATE as usize;
        let two = SECONDS * rate;
        let voice_wav = Wav::read(&done.folder.join("Voice.wav"));
        assert_eq!((voice_wav.channels, voice_wav.rate), (1, RATE), "{label}");
        // The priming is gone: the packets cover the two seconds and at
        // most one packet more.
        let frames = voice_wav.frames();
        assert!((two..two + 1024).contains(&frames), "{label}: {frames}");
        let mono = voice_wav.floats(0);
        let middle = &mono[rate / 2..rate * 3 / 2];
        let own = db(amplitude(middle, 440.0) / LEVEL);
        assert!(own.abs() < 1.0, "{label}: the voice at {own:.2} dB");
        for other in [520.0, 660.0] {
            let leak = db(amplitude(middle, other) / LEVEL);
            assert!(
                leak < -30.0,
                "{label}: {other} Hz in the voice at {leak:.1} dB"
            );
        }
        // In time: the tone is there from the first sample; Matroska
        // keeps times to the millisecond.
        let onset = db(amplitude(&mono[..2_400], 440.0) / LEVEL);
        assert!(onset > -3.0, "{label}: the first 50 ms at {onset:.1} dB");

        let game_wav = Wav::read(&done.folder.join("Game.wav"));
        assert_eq!(game_wav.channels, 2, "{label}");
        let frames = game_wav.frames();
        assert!(
            (two + rate / 2..two + rate / 2 + 1024).contains(&frames),
            "{label}: {frames}"
        );
        for (channel, tone) in [(0, 520.0), (1, 660.0)] {
            let samples = game_wav.floats(channel);
            // Silent for the first half second, less what Matroska's
            // millisecond times and the codec's ramp may move.
            let quiet = &samples[..rate / 2 - 960];
            let peak = quiet.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
            assert!(peak < 1e-3, "{label}: {peak} before the track starts");
            let playing = &samples[rate..rate * 2];
            let own = db(amplitude(playing, tone) / LEVEL);
            assert!(own.abs() < 1.0, "{label}: channel {channel} at {own:.2} dB");
            let leak = db(amplitude(playing, 440.0) / LEVEL);
            assert!(
                leak < -30.0,
                "{label}: the voice in the game at {leak:.1} dB"
            );
        }
    }
}
