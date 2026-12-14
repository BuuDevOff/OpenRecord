//! Matroska and WebM (ADR-0070) from a real encoder: rav1e encodes AV1,
//! the muxer writes it next to an audio track, and the in-repo EBML
//! reader (`openrecord_tests::mkv`) reads back the element tree, the
//! track entries, every block with its time and the cue points. The
//! blocks hold the same frames as the samples of the fragmented MP4 of
//! the same packets.
//!
//! A file cut at any checkpoint keeps exactly the clusters the checkpoint
//! counts; a file cut anywhere else keeps its complete clusters and a
//! prefix of the next one. A sink that cannot rewrite gets the live
//! layout (unknown sizes, no `Cues`, no `Duration`) with the same blocks.
//!
//! On Windows, Media Foundation decodes the AV1 clip next to an AAC track
//! from its own encoder from MKV, and alone from WebM; the fragmented MP4
//! of the same packets is the control.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::ports::encoding::{
    AudioCodec, BackendId, EncodedPacket, EncoderError, EncodingPort, GopConfig, LatencyMode,
    PacketFraming, QualityPreset, RateControlMode, VideoCodec, VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxError, MuxSummary, MuxingPort, SyncWrite, TrackConfig,
    VideoTrackConfig,
};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{ColorSpace, FrameRate, PixelFormat, Timestamp, VideoFrame};
use openrecord_muxing::Muxer;
use openrecord_tests::{fmp4, mkv};

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
const FRAMES: i64 = 60;
const AUDIO_RATE: u32 = 48_000;

/// A moving gradient with a moving bright square, in I420.
fn frame(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let shift = usize::try_from(index).unwrap() * 2;
    let mut data = vec![0_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            let in_square = (x + w - shift % w) % w < 24 && (33..57).contains(&y);
            data[y * w + x] = if in_square {
                235
            } else {
                u8::try_from((x / 2 + y) % 100 + 16).unwrap()
            };
        }
    }
    data[w * h..].fill(128);
    VideoFrame::Cpu {
        format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        stride: WIDTH,
        data: Arc::from(data.into_boxed_slice()),
        color_space: ColorSpace::BT709_SDR,
        pts: FrameRate::FPS_30.pts(index),
    }
}

/// 60 frames through rav1e, a keyframe every 30: the packets and the
/// `av1C` record.
fn encode_av1() -> (Vec<EncodedPacket>, Bytes) {
    let config = VideoEncoderConfig {
        codec: VideoCodec::Av1,
        input_pixel_format: PixelFormat::I420,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantQuality { quality: 32 },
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
        let input = frame(index);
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
    assert_eq!(packets.len(), usize::try_from(FRAMES).unwrap());
    (packets, encoder.codec_config().expect("av1C record"))
}

fn video_track(av1c: Bytes) -> TrackConfig {
    TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Av1,
        width: WIDTH,
        height: HEIGHT,
        frame_rate: FrameRate::FPS_30,
        timescale: FrameRate::FPS_30.num,
        codec_config: Some(av1c),
        color_space: ColorSpace::BT709_SDR,
    })
}

fn output(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("matroska");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// Video and audio packets interleaved by decoding time, as a mux thread
/// receives them.
fn interleave(
    video: &[EncodedPacket],
    audio: impl IntoIterator<Item = EncodedPacket>,
) -> Vec<(usize, EncodedPacket)> {
    let mut packets: Vec<(usize, EncodedPacket)> = video
        .iter()
        .cloned()
        .map(|packet| (0, packet))
        .chain(audio.into_iter().map(|packet| (1, packet)))
        .collect();
    packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    packets
}

/// Write `packets` as `container` into a new file at `path`.
fn mux_file(
    container: Container,
    tracks: Vec<TrackConfig>,
    packets: &[(usize, EncodedPacket)],
    max_cluster: Duration,
    path: &Path,
) -> MuxSummary {
    let _ = std::fs::remove_file(path);
    let file = std::fs::File::create(path).unwrap();
    let mut writer = Muxer::new(max_cluster)
        .open(container, tracks, Box::new(file))
        .unwrap_or_else(|error| panic!("{container:?}: {error}"));
    for (track, packet) in packets {
        writer.write_packet(*track, packet).expect("write packet");
    }
    let summary = writer.finish().expect("finish");
    assert_eq!(writer.checkpoint().committed, summary);
    summary
}

/// Packets shaped like AAC (1024 samples each, 1024 samples of priming)
/// from the first picture for two seconds; their payload is not AAC.
fn fake_aac(start: Timestamp) -> (TrackConfig, Vec<EncodedPacket>) {
    let first = start.rescale(AUDIO_RATE).unwrap().ticks - 1024;
    let packets = (0..95)
        .map(|k| {
            let at = Timestamp::new(first + 1024 * k, AUDIO_RATE);
            EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from(vec![0x21, u8::try_from(k % 256).unwrap(), 0x5A]),
                pts: at,
                dts: at,
                is_keyframe: true,
            }
        })
        .collect();
    let track = TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        timescale: AUDIO_RATE,
        codec_config: Some(Bytes::from_static(&[0x11, 0x88])),
        priming_samples: 1024,
        frame_samples: 1024,
        name: "Tone".into(),
        language: *b"eng",
        default: true,
        avg_bitrate: 96_000,
        max_bitrate: 96_000,
    });
    (track, packets)
}

/// A memory sink the test reads while the writer still holds it; it can
/// rewrite, or not (a pipe).
#[derive(Debug, Clone)]
struct Shared {
    bytes: Arc<Mutex<Vec<u8>>>,
    rewrite: bool,
}

impl Shared {
    fn new(rewrite: bool) -> Self {
        Self {
            bytes: Arc::default(),
            rewrite,
        }
    }

    fn snapshot(&self) -> Vec<u8> {
        self.bytes.lock().unwrap().clone()
    }
}

impl std::io::Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.bytes.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl SyncWrite for Shared {
    fn sync_data(&mut self) -> std::io::Result<()> {
        Ok(())
    }

    fn can_rewrite(&self) -> bool {
        self.rewrite
    }

    fn rewrite_behind(&mut self, distance: u64, bytes: &[u8]) -> std::io::Result<()> {
        assert!(self.rewrite, "the writer rewrote a sink that cannot");
        self.bytes.lock().unwrap().rewrite_behind(distance, bytes)
    }
}

/// Every block of track `number` as (time, keyframe, payload).
fn blocks(file: &mkv::File, number: u64) -> Vec<(i64, bool, Vec<u8>)> {
    file.blocks(number)
        .into_iter()
        .map(|block| (block.time, block.keyframe, block.data.clone()))
        .collect()
}

/// `ns` nanoseconds in milliseconds, to the nearest.
fn ms(ns: i128) -> i64 {
    i64::try_from((ns + 500_000).div_euclid(1_000_000)).unwrap()
}

#[test]
#[allow(clippy::too_many_lines)]
fn rav1e_av1_and_audio_in_mkv_read_back_with_their_times_and_cues() {
    let (video, av1c) = encode_av1();
    let (audio_track, audio) = fake_aac(video[0].pts);
    let packets = interleave(&video, audio.clone());
    let tracks = vec![video_track(av1c), audio_track];
    let path = output("av1-fake-aac.mkv");
    let summary = mux_file(
        Container::Mkv,
        tracks.clone(),
        &packets,
        Duration::from_millis(500),
        &path,
    );
    let bytes = std::fs::read(&path).unwrap();
    assert_eq!(summary.bytes_written, bytes.len() as u64);
    let file = mkv::read(&bytes).unwrap();
    print!("{}", mkv::describe(&file));
    assert!(!file.truncated);
    assert_eq!(file.doc_type, "matroska");
    assert_eq!(file.doc_type_versions, (4, 2));
    assert_eq!(
        file.segment_size,
        Some(bytes.len() as u64 - file.segment_start)
    );
    assert_eq!(file.timestamp_scale, 1_000_000);
    assert_eq!(file.muxing_app, "Open Record");

    // The element tree: SeekHead, Info, Tracks, the clusters, Cues.
    let layout: Vec<&str> = file.layout.iter().map(|&id| mkv::name(id)).collect();
    assert_eq!(
        layout,
        ["SeekHead", "Info", "Tracks", "Cluster", "Cluster", "Cluster", "Cluster", "Cues"]
    );
    let position = |id| {
        let index = file.layout.iter().position(|&e| e == id).unwrap();
        file.positions[index]
    };
    assert_eq!(
        file.seeks,
        [
            (mkv::ids::INFO, position(mkv::ids::INFO)),
            (mkv::ids::TRACKS, position(mkv::ids::TRACKS)),
            (mkv::ids::CUES, position(mkv::ids::CUES)),
        ]
    );

    // The tracks.
    let control = {
        let sink = Shared::new(true);
        let mut writer = Muxer::default()
            .open(Container::FMp4, tracks, Box::new(sink.clone()))
            .unwrap();
        for (track, packet) in &packets {
            writer.write_packet(*track, packet).unwrap();
        }
        writer.finish().unwrap();
        fmp4::read(&sink.snapshot()).unwrap()
    };
    assert_eq!(file.tracks.len(), 2);
    let (picture, sound) = (&file.tracks[0], &file.tracks[1]);
    assert_eq!((picture.number, picture.uid, picture.kind), (1, 1, 1));
    assert_eq!(picture.codec_id, "V_AV1");
    assert_eq!(
        picture.codec_private, control.tracks[0].codec_config,
        "av1C"
    );
    assert_eq!(picture.pixels, Some((u64::from(WIDTH), u64::from(HEIGHT))));
    assert_eq!(picture.colour, Some((1, 1, 1, 1)), "BT.709 limited range");
    assert_eq!(picture.default_duration, Some(33_333_333));
    assert!(!picture.lacing);
    assert_eq!((sound.number, sound.kind), (2, 2));
    assert_eq!(sound.codec_id, "A_AAC");
    assert_eq!(sound.codec_private, [0x11, 0x88]);
    assert_eq!(sound.codec_delay, 21_333_333, "1024 samples of priming");
    assert_eq!(sound.sampling_frequency, Some(48_000.0));
    assert_eq!(sound.channels, Some(1));
    assert_eq!(
        (sound.language.as_str(), sound.name.as_str()),
        ("eng", "Tone")
    );
    assert!(sound.default);

    // Every block, at its time, with the fragments' bytes.
    let video_blocks = blocks(&file, 1);
    assert_eq!(video_blocks.len(), usize::try_from(FRAMES).unwrap());
    for (index, (time, keyframe, data)) in video_blocks.iter().enumerate() {
        let i = i64::try_from(index).unwrap();
        assert_eq!(
            *time,
            ms(i128::from(i) * 1_000_000_000 / 30),
            "frame {index}"
        );
        assert_eq!(*keyframe, i % 30 == 0, "frame {index}");
        assert_eq!(
            data, &control.tracks[0].samples[index].data,
            "frame {index}"
        );
    }
    let audio_blocks = blocks(&file, 2);
    assert_eq!(audio_blocks.len(), audio.len(), "no audio dropped");
    for (k, (time, keyframe, data)) in audio_blocks.iter().enumerate() {
        // The priming is in CodecDelay: block k holds what starts at
        // 1024 k samples once it is discarded.
        let k = i128::try_from(k).unwrap();
        assert_eq!(*time, ms(k * 1024 * 1_000_000_000 / 48_000), "packet {k}");
        assert!(*keyframe);
        assert_eq!(data, &audio[usize::try_from(k).unwrap()].data[..]);
    }

    // Clusters at 0 and 1000 ms (keyframes) and 500 and 1500 ms (the
    // 500 ms limit, mid-GOP, without a cue point). Each starts with its
    // video frame.
    let times: Vec<u64> = file.clusters.iter().map(|cluster| cluster.time).collect();
    assert_eq!(times, [0, 500, 1_000, 1_500]);
    for cluster in &file.clusters {
        assert_eq!(cluster.blocks[0].track, 1);
        assert_eq!(cluster.blocks[0].offset, 0);
        assert!(cluster.size.is_some(), "sizes are filled in");
    }
    let cues: Vec<(u64, u64, u64)> = file
        .cues
        .iter()
        .map(|cue| (cue.time, cue.track, cue.cluster_position))
        .collect();
    assert_eq!(
        cues,
        [
            (0, 1, file.clusters[0].position),
            (1_000, 1, file.clusters[2].position)
        ]
    );
    // The audio ends last: 94 x 1024 + 1024 samples after the priming.
    let duration = file.duration.unwrap();
    assert!((duration - 2_005.333).abs() < 0.001, "duration {duration}");
    assert_eq!(summary.duration, Duration::from_nanos(2_005_333_333));
    assert_eq!(summary.fragments, 4);
    assert_eq!(summary.samples, 60 + 95);
    println!(
        "av1-fake-aac.mkv: {} bytes, clusters at {times:?} ms, cues {cues:?}, duration \
         {duration} ms",
        bytes.len()
    );
}

#[test]
fn a_cut_file_keeps_its_complete_clusters() {
    let (video, av1c) = encode_av1();
    let (audio_track, audio) = fake_aac(video[0].pts);
    let packets = interleave(&video, audio);
    let tracks = vec![video_track(av1c), audio_track];
    let sink = Shared::new(true);
    let mut writer = Muxer::new(Duration::from_millis(500))
        .open(Container::Mkv, tracks.clone(), Box::new(sink.clone()))
        .unwrap();
    // What was on the sink at every checkpoint, and after every packet.
    let mut at_checkpoints = Vec::new();
    let mut states = Vec::new();
    for (track, packet) in &packets {
        writer.write_packet(*track, packet).unwrap();
        let checkpoint = writer.checkpoint();
        if checkpoint.committed.fragments > at_checkpoints.len() as u64 {
            let bytes = sink.snapshot();
            let cut = usize::try_from(checkpoint.committed.bytes_written).unwrap();
            at_checkpoints.push((checkpoint, bytes[..cut].to_vec()));
        }
        states.push(sink.snapshot());
    }
    writer.finish().unwrap();
    let full = mkv::read(&sink.snapshot()).unwrap();
    assert_eq!(
        at_checkpoints.len(),
        3,
        "three clusters closed before finish"
    );

    for (checkpoint, bytes) in &at_checkpoints {
        let file = mkv::read(bytes).unwrap();
        let committed = checkpoint.committed;
        assert!(!file.truncated, "a checkpoint ends on a cluster");
        assert_eq!(file.segment_size, None, "the segment size is not known yet");
        assert_eq!(file.clusters.len() as u64, committed.fragments);
        let blocks: usize = file.clusters.iter().map(|c| c.blocks.len()).sum();
        assert_eq!(blocks as u64, committed.samples);
        assert_eq!(file.clusters[..], full.clusters[..file.clusters.len()]);
        assert_eq!(file.tracks, full.tracks);
        assert!(file.cues.is_empty() && file.duration.is_none());
        println!(
            "cut at checkpoint {} bytes: {} complete clusters, {} blocks, {:?}, next \
             cluster on a keyframe: {}",
            committed.bytes_written,
            file.clusters.len(),
            blocks,
            committed.duration,
            checkpoint.keyframe_aligned
        );
    }
    let aligned: Vec<bool> = at_checkpoints
        .iter()
        .map(|(checkpoint, _)| checkpoint.keyframe_aligned)
        .collect();
    assert_eq!(
        aligned,
        [false, true, false],
        "clusters at 500, 1000, 1500 ms"
    );

    // Cut anywhere: complete clusters as in the full file, then a prefix
    // of the cluster being written.
    let last = states.last().unwrap();
    let mut cuts = 0;
    for cut in (60..last.len()).step_by(97) {
        let file = mkv::read(&last[..cut]).unwrap_or_else(|error| panic!("cut {cut}: {error}"));
        let Some((partial, complete)) = file.clusters.split_last() else {
            continue;
        };
        assert_eq!(complete, &full.clusters[..complete.len()], "cut {cut}");
        let reference = &full.clusters[complete.len()];
        assert_eq!(partial.time, reference.time, "cut {cut}");
        assert_eq!(
            partial.blocks[..],
            reference.blocks[..partial.blocks.len()],
            "cut {cut}"
        );
        cuts += 1;
    }
    assert!(cuts > 20, "{cuts} cuts inside clusters");
    println!(
        "{cuts} cuts every 97 bytes of the unfinished file ({} bytes) keep their complete \
         clusters",
        last.len()
    );
}

#[test]
fn a_sink_that_cannot_rewrite_gets_the_live_layout_with_the_same_blocks() {
    let (video, av1c) = encode_av1();
    let (audio_track, audio) = fake_aac(video[0].pts);
    let packets = interleave(&video, audio);
    let tracks = vec![video_track(av1c), audio_track];
    let mut files = Vec::new();
    for rewrite in [true, false] {
        let sink = Shared::new(rewrite);
        let mut writer = Muxer::new(Duration::from_millis(500))
            .open(Container::Mkv, tracks.clone(), Box::new(sink.clone()))
            .unwrap();
        for (track, packet) in &packets {
            writer.write_packet(*track, packet).unwrap();
        }
        let summary = writer.finish().unwrap();
        let bytes = sink.snapshot();
        assert_eq!(summary.bytes_written, bytes.len() as u64);
        files.push(mkv::read(&bytes).unwrap());
    }
    let (finished, live) = (&files[0], &files[1]);
    assert_eq!(live.segment_size, None);
    assert!(live.clusters.iter().all(|cluster| cluster.size.is_none()));
    assert!(live.cues.is_empty() && live.duration.is_none());
    assert_eq!(live.seeks.len(), 2, "Info and Tracks only");
    assert!(!live.truncated);
    assert_eq!(live.tracks, finished.tracks);
    for number in [1, 2] {
        assert_eq!(blocks(live, number), blocks(finished, number));
    }
    println!(
        "live layout: {} clusters of unknown size, {} + {} blocks as in the finished file",
        live.clusters.len(),
        live.blocks(1).len(),
        live.blocks(2).len()
    );
}

/// An Opus track whose packets are 20 ms (960 samples) with 312 samples of
/// pre-skip; the payload is not Opus.
fn fake_opus(start: Timestamp, count: i64) -> (TrackConfig, Vec<EncodedPacket>) {
    let mut head = b"OpusHead".to_vec();
    head.extend_from_slice(&[1, 2, 0x38, 0x01, 0x80, 0xBB, 0, 0, 0, 0, 0]);
    let first = start.rescale(AUDIO_RATE).unwrap().ticks - 312;
    let packets = (0..count)
        .map(|k| {
            let at = Timestamp::new(first + 960 * k, AUDIO_RATE);
            EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from(vec![0xFC, u8::try_from(k % 256).unwrap()]),
                pts: at,
                dts: at,
                is_keyframe: true,
            }
        })
        .collect();
    let track = TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Opus,
        sample_rate: AUDIO_RATE,
        channels: 2,
        timescale: AUDIO_RATE,
        codec_config: Some(Bytes::from(head)),
        priming_samples: 312,
        frame_samples: 960,
        name: String::new(),
        language: *b"und",
        default: true,
        avg_bitrate: 128_000,
        max_bitrate: 128_000,
    });
    (track, packets)
}

#[test]
#[allow(clippy::too_many_lines)]
fn webm_takes_av1_vp9_and_opus_and_refuses_the_rest() {
    let (video, av1c) = encode_av1();
    let (opus_track, opus) = fake_opus(video[0].pts, 100);
    let packets = interleave(&video, opus);
    let path = output("av1-fake-opus.webm");
    mux_file(
        Container::WebM,
        vec![video_track(av1c.clone()), opus_track.clone()],
        &packets,
        Duration::from_secs(2),
        &path,
    );
    let file = mkv::read(&std::fs::read(&path).unwrap()).unwrap();
    print!("{}", mkv::describe(&file));
    assert_eq!(file.doc_type, "webm");
    assert_eq!(file.tracks[0].codec_id, "V_AV1");
    let sound = &file.tracks[1];
    assert_eq!(sound.codec_id, "A_OPUS");
    assert_eq!(&sound.codec_private[..8], b"OpusHead");
    assert_eq!(sound.codec_delay, 6_500_000, "312 samples at 48 kHz");
    assert_eq!(sound.seek_pre_roll, 80_000_000);
    assert_eq!(sound.channels, Some(2));
    assert_eq!(file.blocks(2).len(), 100);
    // Clusters at the two keyframes, a cue point each.
    let times: Vec<u64> = file.clusters.iter().map(|cluster| cluster.time).collect();
    assert_eq!(times, [0, 1_000]);
    assert_eq!(file.cues.len(), 2);

    // VP9 frames as they come, without codec private data.
    let vp9 = TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Vp9,
        width: 64,
        height: 64,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    });
    let sink = Shared::new(true);
    let mut writer = Muxer::default()
        .open(Container::WebM, vec![vp9], Box::new(sink.clone()))
        .unwrap();
    for index in 0..3 {
        let at = Timestamp::new(index, 30);
        writer
            .write_packet(
                0,
                &EncodedPacket {
                    video_codec: Some(VideoCodec::Vp9),
                    framing: PacketFraming::Raw,
                    data: Bytes::from(vec![0x82, 0x49, u8::try_from(index).unwrap()]),
                    pts: at,
                    dts: at,
                    is_keyframe: index == 0,
                },
            )
            .unwrap();
    }
    writer.finish().unwrap();
    let file = mkv::read(&sink.snapshot()).unwrap();
    assert_eq!(file.tracks[0].codec_id, "V_VP9");
    assert_eq!(file.tracks[0].codec_private, Vec::<u8>::new());
    let vp9_blocks: Vec<(i64, bool)> = file
        .blocks(1)
        .iter()
        .map(|block| (block.time, block.keyframe))
        .collect();
    assert_eq!(vp9_blocks, [(0, true), (33, false), (67, false)]);

    // H.264, HEVC and AAC belong in Matroska, not WebM.
    let (aac_track, _) = fake_aac(video[0].pts);
    let mut h264 = VideoTrackConfig {
        codec: VideoCodec::H264,
        width: 64,
        height: 64,
        frame_rate: FrameRate::FPS_30,
        timescale: 30,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    };
    let refusals = [
        vec![TrackConfig::Video(h264.clone())],
        {
            h264.codec = VideoCodec::Hevc;
            vec![TrackConfig::Video(h264)]
        },
        vec![video_track(av1c), aac_track],
    ];
    for tracks in refusals {
        let error = Muxer::default()
            .open(Container::WebM, tracks, Box::new(Shared::new(true)))
            .unwrap_err();
        assert!(matches!(error, MuxError::Unsupported(_)));
        let message = error.to_string();
        assert!(
            message.contains("WebM holds") && message.contains("Matroska (.mkv)"),
            "{message}"
        );
        println!("refused: {message}");
    }
    let mut opus_without_head = opus_track;
    if let TrackConfig::Audio(audio) = &mut opus_without_head {
        audio.codec_config = Some(Bytes::from_static(b"not a head"));
    }
    assert!(Muxer::default()
        .open(
            Container::WebM,
            vec![opus_without_head],
            Box::new(Shared::new(true))
        )
        .is_err());
}

#[cfg(windows)]
#[path = "common/media_foundation.rs"]
mod media_foundation;

#[cfg(windows)]
#[path = "common/media_foundation_audio.rs"]
mod media_foundation_audio;

/// A 440 Hz tone from `start` for two seconds through Media Foundation's
/// AAC encoder: its track and its packets.
#[cfg(windows)]
fn aac_tone(start: Timestamp) -> (TrackConfig, Vec<EncodedPacket>) {
    use openrecord_application::ports::encoding::{AudioEncoder, AudioEncoderConfig};
    use openrecord_audio_codecs::MfAacEncoder;
    use openrecord_media_core::{AudioFrame, ChannelLayout, SampleFormat};

    let mut encoder = MfAacEncoder::open(AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        bitrate_kbps: 96,
    })
    .expect("Media Foundation AAC encoder");
    let first = start.rescale(AUDIO_RATE).unwrap().ticks;
    let mut packets = Vec::new();
    for block in 0..AUDIO_RATE * 2 / 480 {
        let data: Vec<u8> = (0..480)
            .flat_map(|i| {
                let at = f64::from(block * 480 + i) / f64::from(AUDIO_RATE);
                #[allow(clippy::cast_possible_truncation)]
                let sample = (0.25 * (std::f64::consts::TAU * 440.0 * at).sin()) as f32;
                sample.to_le_bytes()
            })
            .collect();
        encoder
            .feed(&AudioFrame {
                format: SampleFormat::F32Interleaved,
                layout: ChannelLayout::Mono,
                sample_rate: AUDIO_RATE,
                samples_per_channel: 480,
                data: Arc::from(data),
                pts: Timestamp::new(first + i64::from(block * 480), AUDIO_RATE),
            })
            .expect("feed audio");
        encoder.drain(&mut packets).expect("drain audio");
    }
    encoder.flush(&mut packets).expect("flush audio");
    let track = TrackConfig::Audio(AudioTrackConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        timescale: AUDIO_RATE,
        codec_config: encoder.codec_config(),
        priming_samples: encoder.delay_samples(),
        frame_samples: 1024,
        name: "Tone".into(),
        language: *b"und",
        default: true,
        avg_bitrate: 96_000,
        max_bitrate: 96_000,
    });
    (track, packets)
}

#[cfg(windows)]
#[test]
#[allow(clippy::too_many_lines)]
fn av1_and_aac_in_mkv_and_av1_in_webm_decode_in_media_foundation() {
    let (video, av1c) = encode_av1();
    let (audio_track, audio) = aac_tone(video[0].pts);
    let packets = interleave(&video, audio);
    let tracks = vec![video_track(av1c.clone()), audio_track];
    let control = output("av1-aac.fmp4.mp4");
    let mkv_path = output("av1-aac.mkv");
    let webm_path = output("av1.webm");
    mux_file(
        Container::FMp4,
        tracks.clone(),
        &packets,
        Duration::from_secs(2),
        &control,
    );
    mux_file(
        Container::Mkv,
        tracks,
        &packets,
        Duration::from_secs(2),
        &mkv_path,
    );
    let video_only: Vec<(usize, EncodedPacket)> =
        video.iter().cloned().map(|packet| (0, packet)).collect();
    mux_file(
        Container::WebM,
        vec![video_track(av1c.clone())],
        &video_only,
        Duration::from_secs(2),
        &webm_path,
    );

    let decoded = media_foundation_audio::decode_audio(&mkv_path)
        .unwrap_or_else(|error| panic!("{mkv_path:?}: Media Foundation audio: {error}"));
    let frames = decoded.frames();
    let level = decoded.tone_level(440.0, 24_000, 48_000);
    let off = decoded.tone_level(1_000.0, 24_000, 48_000);
    println!(
        "av1-aac.mkv: Media Foundation decoded {frames} audio frames from {} x 100 ns, \
         440 Hz at {level:.3} of full scale (1 kHz {off:.4})",
        decoded.first_time_100ns
    );
    assert_eq!(decoded.sample_rate, AUDIO_RATE);
    assert!(frames >= 90_000, "{frames} frames decoded");
    assert!(level > 0.2 && level < 0.3, "440 Hz level {level}");
    assert!(off < 0.01, "1 kHz level {off}");

    let reference = match media_foundation::decode(&control) {
        Ok(reference) => reference,
        Err(error) => {
            println!(
                "SKIPPED: Media Foundation cannot decode the AV1 control (fragmented MP4): \
                 {error}"
            );
            return;
        }
    };
    assert_eq!(reference.pictures.len(), usize::try_from(FRAMES).unwrap());
    // The control shows what went in: the square, 2 px further right in
    // every frame.
    for index in 0..reference.pictures.len() {
        let row = reference.luma_row(index, 45);
        let first = row.iter().position(|&luma| luma > 160).unwrap();
        let last = row.iter().rposition(|&luma| luma > 160).unwrap();
        assert!(
            first.abs_diff(index * 2) <= 3 && last.abs_diff(index * 2 + 23) <= 3,
            "control picture {index}: square at {first}..={last}"
        );
    }
    for path in [&mkv_path, &webm_path] {
        let decoded = media_foundation::decode(path)
            .unwrap_or_else(|error| panic!("{path:?}: Media Foundation: {error}"));
        assert_eq!((decoded.width, decoded.height), (WIDTH, HEIGHT));
        assert_eq!(decoded.pictures.len(), reference.pictures.len());
        let mut worst = 0;
        for (index, (picture, control)) in
            decoded.pictures.iter().zip(&reference.pictures).enumerate()
        {
            // Matroska keeps milliseconds: up to 0.5 ms from the control.
            let error = (picture.time_100ns - control.time_100ns).abs();
            worst = worst.max(error);
            assert!(
                error <= 5_000,
                "{path:?} picture {index}: {error} x 100 ns off"
            );
            assert!(
                picture.luma == control.luma,
                "{path:?} picture {index} differs from the control"
            );
        }
        println!(
            "{}: {} AV1 pictures decoded by Media Foundation, equal to the fragmented \
             control, first at {} x 100 ns, times within {worst} x 100 ns of it",
            path.file_name().unwrap().to_string_lossy(),
            decoded.pictures.len(),
            decoded.pictures[0].time_100ns
        );
    }

    // What was on disk when the second cluster closed (the writer stopped
    // there, as in a crash): its unknown segment size and two clusters of
    // 500 ms hold the first 30 pictures.
    let sink = Shared::new(true);
    let mut writer = Muxer::new(Duration::from_millis(500))
        .open(
            Container::Mkv,
            vec![video_track(av1c)],
            Box::new(sink.clone()),
        )
        .unwrap();
    let mut cut = None;
    let mut mid_block = Vec::new();
    for (index, packet) in video.iter().enumerate() {
        writer.write_packet(0, packet).unwrap();
        let checkpoint = writer.checkpoint().committed;
        if checkpoint.fragments == 2 && cut.is_none() {
            let bytes = sink.snapshot();
            cut = Some(bytes[..usize::try_from(checkpoint.bytes_written).unwrap()].to_vec());
        }
        if index == 40 {
            // Inside the block of picture 40, in the third cluster, whose
            // size is still unknown.
            mid_block = sink.snapshot();
            mid_block.truncate(mid_block.len() - 5);
        }
    }
    let cut = cut.expect("two clusters closed");
    let cut_path = output("av1-cut.mkv");
    std::fs::write(&cut_path, &cut).unwrap();
    assert_eq!(mkv::read(&cut).unwrap().segment_size, None);
    let decoded = media_foundation::decode(&cut_path)
        .unwrap_or_else(|error| panic!("{cut_path:?}: Media Foundation: {error}"));
    assert_eq!(decoded.pictures.len(), 30);
    for (index, (picture, control)) in decoded.pictures.iter().zip(&reference.pictures).enumerate()
    {
        assert!(
            picture.luma == control.luma,
            "cut file picture {index} differs from the control"
        );
    }
    println!(
        "av1-cut.mkv ({} bytes, cut where the second cluster closed): Media Foundation \
         decoded {} pictures, equal to the control's first ones",
        cut.len(),
        decoded.pictures.len()
    );

    // Cut inside a block of an open cluster: the reader keeps the 40
    // whole blocks; Media Foundation decodes what it can of them.
    let read = mkv::read(&mid_block).unwrap();
    assert!(read.truncated);
    assert_eq!(read.blocks(1).len(), 40);
    let mid_path = output("av1-cut-mid-block.mkv");
    std::fs::write(&mid_path, &mid_block).unwrap();
    let decoded = media_foundation::decode(&mid_path)
        .unwrap_or_else(|error| panic!("{mid_path:?}: Media Foundation: {error}"));
    assert!(
        decoded.pictures.len() >= 30,
        "{} pictures from a file cut inside its third cluster",
        decoded.pictures.len()
    );
    for (index, (picture, control)) in decoded.pictures.iter().zip(&reference.pictures).enumerate()
    {
        assert!(
            picture.luma == control.luma,
            "mid-block cut picture {index} differs from the control"
        );
    }
    println!(
        "av1-cut-mid-block.mkv ({} bytes, 5 bytes short of picture 40's block): the reader \
         keeps 40 blocks; Media Foundation decoded {} pictures, equal to the control's",
        mid_block.len(),
        decoded.pictures.len()
    );
}

#[test]
fn a_file_opened_for_appending_fails_when_the_first_cluster_closes() {
    let (video, av1c) = encode_av1();
    let path = output("append.mkv");
    let _ = std::fs::remove_file(&path);
    let file = std::fs::File::options()
        .create(true)
        .append(true)
        .open(&path)
        .unwrap();
    let mut writer = Muxer::new(Duration::from_millis(500))
        .open(Container::Mkv, vec![video_track(av1c)], Box::new(file))
        .unwrap();
    let mut failure = None;
    for (index, packet) in video.iter().enumerate() {
        if let Err(error) = writer.write_packet(0, packet) {
            failure = Some((index, error));
            break;
        }
    }
    drop(writer);
    let (index, error) = failure.expect("the cluster size cannot be rewritten");
    assert!(
        matches!(&error, MuxError::Io(io) if io.kind() == std::io::ErrorKind::Unsupported),
        "{error}"
    );
    // Picture 15 (500 ms) closes the first cluster; the failed rewrite
    // added its 8 bytes after the first 15 blocks, where a reader stops.
    assert_eq!(index, 15);
    let bytes = std::fs::read(&path).unwrap();
    let file = mkv::read(&bytes).unwrap();
    assert!(file.truncated);
    assert_eq!(file.blocks(1).len(), 15);
    assert_eq!(
        bytes[bytes.len() - 8],
        0x01,
        "an 8-byte size field at the end"
    );
    println!(
        "append mode: picture {index} failed ({error}); {} bytes on disk, the last 8 the \
         cluster size, read back as 15 blocks and a truncated end",
        bytes.len()
    );
}

#[test]
fn audio_alone_cuts_clusters_by_duration_with_a_cue_each() {
    let (track, audio) = fake_aac(Timestamp::new(0, AUDIO_RATE));
    let sink = Shared::new(true);
    let mut writer = Muxer::new(Duration::from_secs(1))
        .open(Container::Mkv, vec![track], Box::new(sink.clone()))
        .unwrap();
    for packet in &audio {
        writer.write_packet(0, packet).unwrap();
    }
    writer.finish().unwrap();
    let file = mkv::read(&sink.snapshot()).unwrap();
    let times: Vec<u64> = file.clusters.iter().map(|cluster| cluster.time).collect();
    // Packet k at 1024 k samples: a cluster once one has lasted 1 s.
    assert_eq!(times, [0, 1_003, 2_005]);
    let cues: Vec<(u64, u64)> = file.cues.iter().map(|cue| (cue.time, cue.track)).collect();
    assert_eq!(cues, [(0, 1), (1_003, 1), (2_005, 1)]);
    assert_eq!(file.blocks(1).len(), audio.len());
    println!("audio alone: clusters at {times:?} ms, a cue each");
}

#[test]
fn a_block_too_far_from_its_cluster_starts_a_new_one() {
    let vp9 = TrackConfig::Video(VideoTrackConfig {
        codec: VideoCodec::Vp9,
        width: 64,
        height: 64,
        frame_rate: FrameRate { num: 1, den: 1 },
        timescale: 1,
        codec_config: None,
        color_space: ColorSpace::BT709_SDR,
    });
    let (sound_track, _) = fake_aac(Timestamp::new(0, 1));
    let frame = |second: i64| EncodedPacket {
        video_codec: Some(VideoCodec::Vp9),
        framing: PacketFraming::Raw,
        data: Bytes::from(vec![0x82, u8::try_from(second).unwrap()]),
        pts: Timestamp::new(second, 1),
        dts: Timestamp::new(second, 1),
        is_keyframe: second == 0,
    };
    let sound = |millis: i64| EncodedPacket {
        video_codec: None,
        framing: PacketFraming::Raw,
        data: Bytes::from_static(&[0x21]),
        pts: Timestamp::new(millis, 1_000),
        dts: Timestamp::new(millis, 1_000),
        is_keyframe: true,
    };
    let sink = Shared::new(true);
    // A cluster may last 30 s at most, whatever the muxer asks.
    let mut writer = Muxer::new(Duration::from_secs(60))
        .open(
            Container::Mkv,
            vec![vp9, sound_track],
            Box::new(sink.clone()),
        )
        .unwrap();
    writer.write_packet(0, &frame(0)).unwrap();
    writer.write_packet(1, &sound(-1_021)).unwrap(); // before the picture (and its priming)
    writer.write_packet(1, &sound(500)).unwrap();
    writer.write_packet(0, &frame(1)).unwrap();
    // Audio 33 s ahead: past the 16-bit offset of the cluster at 0.
    writer.write_packet(1, &sound(33_000)).unwrap();
    let after_jump = writer.checkpoint();
    for second in 2..=40 {
        writer.write_packet(0, &frame(second)).unwrap();
    }
    let summary = writer.finish().unwrap();
    let file = mkv::read(&sink.snapshot()).unwrap();
    let times: Vec<u64> = file.clusters.iter().map(|cluster| cluster.time).collect();
    // 33 s - 21 ms of priming: the block's time with the codec delay.
    assert_eq!(times, [0, 33_021]);
    assert_eq!(file.clusters[1].blocks[0].track, 2);
    assert_eq!(
        file.cues.len(),
        1,
        "no cue point at a cluster started by audio"
    );
    assert!(!after_jump.keyframe_aligned);
    assert_eq!(after_jump.committed.fragments, 1);
    // The video keeps its times through negative offsets in the second
    // cluster.
    let video: Vec<i64> = file.blocks(1).iter().map(|block| block.time).collect();
    assert_eq!(video, (0..=40).map(|s| s * 1_000).collect::<Vec<_>>());
    assert!(file.clusters[1]
        .blocks
        .iter()
        .any(|block| block.offset < -30_000));
    assert_eq!(file.blocks(2).len(), 2, "the early audio packet is dropped");
    assert_eq!(summary.samples, 41 + 2);
    println!("a 33 s jump: clusters at {times:?} ms; video times kept through negative offsets");
}
