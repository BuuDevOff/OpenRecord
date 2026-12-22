//! Opus from the real encoder (ADR-0310) in every container that takes
//! it, next to rav1e AV1, read back two ways:
//!
//! - **the file's own words** judge it, whatever plays it: the record,
//!   the pre-skip, the channel mapping, the pre-roll and where the sound
//!   ends, to the sample, read from the boxes of an MP4 as "Encapsulation
//!   of Opus in ISO Base Media File Format" 4.3.2, 4.3.4 and 4.4 give them
//!   ([`check_mp4`]), and from Matroska's `CodecDelay` and
//!   `DiscardPadding`;
//! - **FFmpeg decodes** each file to the samples given to the encoder, in
//!   their places: the pre-skip is left out and each channel is where it
//!   was. A Matroska file plays no sample more. An MP4 may also play the
//!   padding of its last packet, less than 20 ms: FFmpeg cuts an MP4's
//!   sound at the end of its edit from version 9 only (`mov.c`,
//!   `first_discard_sample`; 8.0 and 8.1 have nothing of the kind), and
//!   9.1 does not at the last sample's length, which is where a fragmented
//!   MP4 says it.
//!
//! The same after a fragmented MP4 is remuxed or finished in place, and
//! after a Matroska file is remuxed to MP4. Without ffmpeg on `PATH` the
//! decoder checks print `SKIPPED` unless `OPENRECORD_REQUIRE_FFMPEG=1`.

#[path = "support/mp4.rs"]
mod mp4;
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

fn is_matroska(container: Container) -> bool {
    matches!(container, Container::Mkv | Container::WebM)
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

/// Samples per channel of `sound`.
fn given(sound: &Sound) -> usize {
    sound.input.len() / usize::from(sound.track.channels)
}

/// The Opus packets of `sound`, without the end mark.
fn packets(sound: &Sound) -> usize {
    sound
        .packets
        .iter()
        .filter(|packet| packet.audio_end_at().is_none())
        .count()
}

/// FFmpeg played `decoded` samples per channel of `sound` from an MP4 or a
/// Matroska file: those given, or with the whole last packet of an MP4,
/// as the module documentation says.
fn check_played(name: &str, matroska: bool, decoded: usize, sound: &Sound) {
    let given = given(sound);
    let whole = packets(sound) * OPUS_FRAME_SAMPLES as usize - sound.track.priming_samples as usize;
    assert!(
        decoded == given || (!matroska && decoded == whole),
        "{name}: {decoded} samples played, {given} given, {whole} with the padding"
    );
}

/// The 32-bit number at `at`.
fn word(data: &[u8], at: usize) -> usize {
    u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize
}

/// The only box of type `kind` in `data`, from `skip` bytes on.
fn only(data: &[u8], skip: usize, kind: [u8; 4]) -> &[u8] {
    let found = mp4::boxes(&data[skip..], kind);
    assert_eq!(found.len(), 1, "{}", String::from_utf8_lossy(&kind));
    found[0]
}

/// The MP4 file `bytes` says of its last track, `sound`: the record of its
/// `OpusHead` in a `dOps` box, whole packets, and where the sound starts
/// and ends, to the sample. A classic file says the end in its edit, a
/// fragmented one in its last sample's length.
fn check_mp4(name: &str, bytes: &[u8], sound: &Sound) {
    let skip = sound.track.priming_samples as usize;
    let frame = OPUS_FRAME_SAMPLES as usize;
    let moov = only(bytes, 0, *b"moov");
    let sound_track = *mp4::boxes(moov, *b"trak").last().unwrap();
    let body = only(sound_track, 0, *b"mdia");
    // Version 0 of `mvhd` and `mdhd`: two 32-bit times, then the scale.
    let times = only(body, 0, *b"mdhd");
    let rate_at = if times[0] == 0 { 12 } else { 20 };
    assert_eq!(word(times, rate_at), RATE as usize, "{name}: media scale");
    let stbl = only(only(body, 0, *b"minf"), 0, *b"stbl");

    // 4.3.2: the fields of `OpusHead`, big-endian; the mapping as it is.
    let stsd = only(stbl, 0, *b"stsd");
    let entry = only(stsd, 8, *b"Opus");
    let dops = only(entry, 28, *b"dOps");
    let head = sound.track.codec_config.as_deref().unwrap();
    let channels = sound.track.channels;
    assert_eq!(&entry[16..18], [0, channels], "{name}: channelcount");
    assert_eq!(&dops[..2], [0, channels], "{name}: version, channels");
    let pre_skip = u16::from_be_bytes([dops[2], dops[3]]);
    assert_eq!(usize::from(pre_skip), skip, "{name}: pre-skip");
    assert_eq!(pre_skip.to_le_bytes(), head[10..12], "{name}: pre-skip");
    assert_eq!(word(dops, 4), RATE as usize, "{name}: input rate");
    assert_eq!(dops[8..10], [0, 0], "{name}: gain");
    assert_eq!(dops[10..], head[18..], "{name}: channel mapping");
    assert_eq!(dops[10], u8::from(channels > 2), "{name}: mapping family");

    // 4.4: the edit starts after the pre-skip.
    let elst = only(only(sound_track, 0, *b"edts"), 0, *b"elst");
    assert_eq!((elst[0], word(elst, 4)), (0, 1), "{name}: one edit");
    let (duration, media_time) = (word(elst, 8), word(elst, 12));
    assert_eq!(media_time, skip, "{name}: where the sound starts");
    assert_eq!(&elst[16..20], [0, 1, 0, 0], "{name}: at its own speed");

    let fragments = mp4::boxes(bytes, *b"moof");
    let mut lengths = Vec::new();
    if fragments.is_empty() {
        let movie = only(moov, 0, *b"mvhd");
        let scale_at = if movie[0] == 0 { 12 } else { 20 };
        assert_eq!(word(movie, scale_at), RATE as usize, "{name}: movie scale");
        assert_eq!(duration, given(sound), "{name}: how long the sound is");
        let runs = only(stbl, 0, *b"stts");
        for run in 0..word(runs, 4) {
            let (count, length) = (word(runs, 8 + run * 8), word(runs, 12 + run * 8));
            lengths.extend(std::iter::repeat_n(length, count));
        }
        assert!(
            lengths.iter().all(|&length| length == frame),
            "{name}: whole packets"
        );
    } else {
        assert_eq!(duration, 0, "{name}: to the end of the fragments");
        let header = only(sound_track, 0, *b"tkhd");
        let track = word(header, if header[0] == 0 { 12 } else { 20 });
        for moof in fragments {
            for traf in mp4::boxes(moof, *b"traf") {
                if word(only(traf, 0, *b"tfhd"), 4) != track {
                    continue;
                }
                // The writer gives each sample a duration, a size and flags
                // after the data offset.
                let trun = only(traf, 0, *b"trun");
                assert_eq!(trun[1..4], [0, 7, 1], "{name}: the run's fields");
                lengths.extend((0..word(trun, 4)).map(|sample| word(trun, 12 + sample * 12)));
            }
        }
        // 4.3.4: the last sample lasts as long as its sound.
        let total: usize = lengths.iter().sum();
        assert_eq!(total, skip + given(sound), "{name}: where the sound ends");
        assert!(
            lengths[..lengths.len() - 1]
                .iter()
                .all(|&length| length == frame),
            "{name}: whole packets but the last"
        );
    }
    assert_eq!(lengths.len(), packets(sound), "{name}: packets");
}

/// The Matroska file `bytes` says of its last track, `sound`, its record
/// (the channel mapping included), the pre-skip and the padding.
fn check_matroska(name: &str, bytes: &[u8], sound: &Sound) {
    let nanos = |samples: usize| samples as u64 * 1_000_000_000 / u64::from(RATE);
    let skip = sound.track.priming_samples as usize;
    let scan = scan_matroska(bytes).unwrap();
    let track = scan.tracks.last().unwrap();
    assert_eq!(track.codec_id, "A_OPUS", "{name}");
    assert_eq!(
        track.codec_private.as_deref(),
        sound.track.codec_config.as_deref(),
        "{name}"
    );
    assert_eq!(track.codec_delay_ns, nanos(skip), "{name}: pre-skip");
    assert_eq!(track.seek_pre_roll_ns, 80_000_000, "{name}: pre-roll");
    let blocks: Vec<_> = scan
        .blocks
        .iter()
        .filter(|block| block.track == track.number)
        .collect();
    assert_eq!(blocks.len(), packets(sound), "{name}: packets");
    let (last, others) = blocks.split_last().unwrap();
    assert!(others.iter().all(|block| block.discard_padding_ns == 0));
    // What the packets hold past the pre-skip and the input.
    let padding = blocks.len() * OPUS_FRAME_SAMPLES as usize - skip - given(sound);
    assert!(
        last.discard_padding_ns
            .unsigned_abs()
            .abs_diff(nanos(padding))
            <= 1,
        "{name}: {} ns of padding, not {}",
        last.discard_padding_ns,
        nanos(padding)
    );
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
fn check_decoded(label: &str, matroska: bool, scratch: &Scratch, bytes: &[u8], sound: &Sound) {
    let decoded = decode(&scratch.file(label, bytes));
    let channels = usize::from(sound.track.channels);
    let ratio = snr(&sound.input, &decoded);
    println!(
        "{label}: {} of {} samples, {ratio:.1} dB",
        decoded.len() / channels,
        sound.input.len() / channels
    );
    check_played(label, matroska, decoded.len() / channels, sound);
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
    let is_mp4 = |name: &str| {
        Path::new(name)
            .extension()
            .is_some_and(|kind| kind == "mp4")
    };
    for (name, bytes) in &files {
        // MP4 says the record, the pre-roll and which samples need it.
        if is_mp4(name) {
            check_mp4(name, bytes, &sound);
            // A file finished in place keeps the movie it was recorded
            // with, as bytes nobody reads.
            let movies = if *name == "finished.mp4" { 2 } else { 1 };
            assert_eq!(count(bytes, b"dOps"), movies, "{name}");
            assert_eq!(count(bytes, b"sgpd\x01\0\0\0roll"), movies, "{name}");
            assert!(count(bytes, b"sbgp\0\0\0\0roll") >= 1, "{name}");
        } else {
            check_matroska(name, bytes, &sound);
        }
    }
    if !ffmpeg_available("every_container_plays_back_exactly_the_samples_given") {
        return;
    }
    let scratch = Scratch::new("exact");
    for (name, bytes) in &files {
        check_decoded(name, !is_mp4(name), &scratch, bytes, &sound);
    }
}

#[test]
fn matroska_says_the_pre_skip_the_pre_roll_and_the_padding() {
    let sound = opus(2, 128, SAMPLES);
    // The end is inside a packet: there is padding to leave out.
    let coded = packets(&sound) * OPUS_FRAME_SAMPLES as usize;
    let padding = coded - sound.track.priming_samples as usize - SAMPLES;
    assert!((1..OPUS_FRAME_SAMPLES as usize).contains(&padding));
    for container in [Container::Mkv, Container::WebM] {
        check_matroska(&format!("{container:?}"), &write(container, &sound), &sound);
    }
}

#[test]
fn mono_and_surround_keep_every_channel_in_its_place() {
    for (channels, kbps) in [(1, 96), (6, 512)] {
        let sound = opus(channels, kbps, SAMPLES);
        if channels == 6 {
            // RFC 7845, 5.1.1.2: family 1, four streams of which two hold
            // a pair, and where each channel, in Vorbis order, is.
            let head = sound.track.codec_config.as_deref().unwrap();
            assert_eq!(head[18..], [1, 4, 2, 0, 4, 1, 2, 3, 5]);
        }
        let files: Vec<(Container, Vec<u8>)> = [
            Container::FMp4,
            Container::Mp4,
            Container::Mkv,
            Container::WebM,
        ]
        .into_iter()
        .map(|container| (container, write(container, &sound)))
        .collect();
        for (container, bytes) in &files {
            let name = format!("{container:?}, {channels} channels");
            if is_matroska(*container) {
                check_matroska(&name, bytes, &sound);
            } else {
                check_mp4(&name, bytes, &sound);
            }
        }
        if !ffmpeg_available("mono_and_surround_keep_every_channel_in_its_place") {
            continue;
        }
        let scratch = Scratch::new(&format!("channels-{channels}"));
        for (container, bytes) in &files {
            let name = format!("{container:?}-{channels}.{}", container.extension());
            let decoded = decode(&scratch.file(&name, bytes));
            let played = decoded.len() / usize::from(channels);
            check_played(&name, is_matroska(*container), played, &sound);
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
                check_played(&name, is_matroska(container), decoded.len() / 2, &sound);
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
