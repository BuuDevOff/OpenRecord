//! Video file sources read through Media Foundation (ADR-0193), from
//! files the workspace writes itself: rav1e encodes a moving square as
//! AV1, Media Foundation's AAC encoder a tone, and the muxers write them
//! as classic MP4, fragmented MP4 and Matroska into a temporary folder.
//!
//! The reader gives every picture at its time with the square where it
//! was drawn, says whether the file has sound, seeks to the picture
//! showing at a time, and refuses what it cannot play in a sentence. On
//! the program canvas, the clock chooses the picture.
//!
//! A media playlist of such files plays them one after the other on the
//! program canvas, and says which plays (ADR-0274).
//!
//! The AV1 decoder is a Windows extension: where it is missing, the tests
//! check the refusal names AV1 and say they skipped the rest.

#![cfg(windows)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures::executor::block_on;
use openrecord_application::ports::capture::{VideoCaptureConfig, VideoCapturePort};
use openrecord_application::ports::clip_player::{ClipPhase, ClipPlayer, ClipState};
use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, Scene, SceneComposer,
};
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendId, EncodedPacket, EncoderError,
    EncodingPort, GopConfig, LatencyMode, QualityPreset, RateControlMode, VideoCodec,
    VideoEncoderConfig,
};
use openrecord_application::ports::muxing::{
    AudioTrackConfig, Container, MuxingPort, TrackConfig, VideoTrackConfig,
};
use openrecord_application::ports::program::{VideoFileReader, VideoFileStream};
use openrecord_application::services::clip_player::ClipPlayerService;
use openrecord_application::services::library_pictures::LibraryPictures;
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_application::services::scene::SceneService;
use openrecord_audio_codecs::MfAacEncoder;
use openrecord_capture::video_file::MediaFoundationVideoFiles;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{MediaPlaylist, SourceKind, VideoFile};
use openrecord_encoding::{Rav1eBackend, RAV1E_BACKEND_ID};
use openrecord_media_core::{
    AudioFrame, ChannelLayout, ColorSpace, FrameRate, ManualMediaClock, MediaClock, PixelFormat,
    SampleFormat, Timestamp, VideoFrame,
};
use openrecord_muxing::Muxer;

const WIDTH: u32 = 160;
const HEIGHT: u32 = 90;
const FRAMES: i64 = 60;
const AUDIO_RATE: u32 = 48_000;
/// The row the square crosses.
const ROW: u32 = 45;
const FRAME_NS: u64 = 1_000_000_000 / 30;

/// A gray picture with a white square 24 px wide, 2 px further right in
/// every frame, in I420.
fn frame(index: i64) -> VideoFrame {
    let (w, h) = (WIDTH as usize, HEIGHT as usize);
    let left = usize::try_from(index).unwrap() * 2;
    let mut data = vec![0_u8; w * h * 3 / 2];
    for y in 0..h {
        for x in 0..w {
            let in_square = (left..left + 24).contains(&x) && (33..57).contains(&y);
            data[y * w + x] = if in_square { 235 } else { 60 };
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

/// A 440 Hz tone for two seconds through Media Foundation's AAC encoder.
fn aac_tone() -> (TrackConfig, Vec<EncodedPacket>) {
    let mut encoder = MfAacEncoder::open(AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: AUDIO_RATE,
        channels: 1,
        bitrate_kbps: 96,
    })
    .expect("Media Foundation AAC encoder");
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
                pts: Timestamp::new(i64::from(block * 480), AUDIO_RATE),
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

/// A fresh folder in the system's temporary directory, removed with the
/// guard.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "openrecord-video-file-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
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

/// Write the clip as `container` at `path`, with the tone when `sound`.
fn write_clip(container: Container, sound: bool, path: &Path) {
    let (video, av1c) = encode_av1();
    let mut tracks = vec![video_track(av1c)];
    let mut packets: Vec<(usize, EncodedPacket)> =
        video.into_iter().map(|packet| (0, packet)).collect();
    if sound {
        let (track, audio) = aac_tone();
        tracks.push(track);
        packets.extend(audio.into_iter().map(|packet| (1, packet)));
        packets.sort_by_key(|(track, packet)| (packet.dts.as_nanos().unwrap(), *track));
    }
    let file = std::fs::File::create(path).unwrap();
    let mut writer = Muxer::new(Duration::from_secs(2))
        .open(container, tracks, Box::new(file))
        .unwrap_or_else(|error| panic!("{container:?}: {error}"));
    for (track, packet) in &packets {
        writer.write_packet(*track, packet).expect("write packet");
    }
    writer.finish().expect("finish");
}

/// Columns of the white square on [`ROW`] of a BGRA frame.
fn square(frame: &VideoFrame) -> Option<(usize, usize)> {
    let VideoFrame::Cpu {
        format,
        width,
        stride,
        data,
        ..
    } = frame
    else {
        panic!("a CPU frame");
    };
    assert_eq!(*format, PixelFormat::Bgra8);
    let start = (ROW * stride) as usize;
    let row = &data[start..start + *width as usize * 4];
    let bright: Vec<bool> = row
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| pixel[0] > 180 && pixel[1] > 180 && pixel[2] > 180)
        .collect();
    let first = bright.iter().position(|&b| b)?;
    let last = bright.iter().rposition(|&b| b)?;
    Some((first, last))
}

/// Whether the square of `frame` is where frame `index` drew it.
fn shows_frame(frame: &VideoFrame, index: u64) -> bool {
    let left = usize::try_from(index).unwrap() * 2;
    square(frame)
        .is_some_and(|(first, last)| first.abs_diff(left) <= 3 && last.abs_diff(left + 23) <= 3)
}

/// Open `path`, or `None` (with a note) when this system has no AV1
/// decoder, which must then be said in the refusal.
fn open_or_skip(path: &Path) -> Option<Box<dyn VideoFileStream>> {
    match MediaFoundationVideoFiles::new().open(path) {
        Ok(stream) => Some(stream),
        Err(refusal) => {
            assert_eq!(
                refusal, "This system has no decoder for this video's format (AV1).",
                "the only refusal accepted for a valid AV1 file"
            );
            println!("SKIPPED: this system has no AV1 decoder: {refusal}");
            None
        }
    }
}

#[test]
fn every_picture_comes_at_its_time_from_mp4_and_matroska() {
    let scratch = Scratch::new("read");
    let files = [
        (Container::Mp4, true, "clip.mp4"),
        (Container::FMp4, false, "clip-fragmented.mp4"),
        (Container::Mkv, true, "clip.mkv"),
    ];
    for (container, sound, name) in files {
        let path = scratch.path(name);
        write_clip(container, sound, &path);
        let Some(mut stream) = open_or_skip(&path) else {
            return;
        };
        let info = stream.info();
        assert_eq!((info.width, info.height), (WIDTH, HEIGHT), "{name}");
        assert_eq!(info.has_audio, sound, "{name}");
        // A fragmented MP4 gives no length up front.
        let length = info.duration_ns;
        assert_eq!(length.is_some(), container != Container::FMp4, "{name}");
        if let Some(length) = length {
            assert!(
                length.abs_diff(2_000_000_000) <= 50_000_000,
                "{name}: {length} ns long"
            );
        }
        let mut count = 0_u64;
        while let Some(picture) = stream.next_picture().unwrap() {
            // Matroska keeps milliseconds.
            let due = count * FRAME_NS;
            assert!(
                picture.at_ns.abs_diff(due) <= 1_000_000,
                "{name} picture {count} at {} ns",
                picture.at_ns
            );
            assert!(
                shows_frame(&picture.frame, count),
                "{name} picture {count}: square at {:?}",
                square(&picture.frame)
            );
            count += 1;
        }
        assert_eq!(count, u64::try_from(FRAMES).unwrap(), "{name}");
        println!("{name}: {count} pictures, {length:?} ns, sound {sound}");
    }
}

#[test]
fn a_seek_gives_the_picture_showing_at_that_time() {
    let scratch = Scratch::new("seek");
    for (container, name) in [(Container::Mp4, "clip.mp4"), (Container::Mkv, "clip.mkv")] {
        let path = scratch.path(name);
        write_clip(container, false, &path);
        let Some(mut stream) = open_or_skip(&path) else {
            return;
        };
        seek_through(stream.as_mut(), name);
    }
}

/// Seek `stream` to times inside and outside the clip.
fn seek_through(stream: &mut dyn VideoFileStream, name: &str) {
    // Into the second group of pictures, between two pictures; into the
    // first one, past its keyframe; back to the start; past the end.
    for (at_ns, index) in [
        (1_010_000_000, 30),
        (520_000_000, 15),
        (0, 0),
        (9_000_000_000, 59),
    ] {
        stream.seek(at_ns).unwrap();
        let picture = stream.next_picture().unwrap().expect("a picture");
        assert!(
            shows_frame(&picture.frame, index),
            "{name}: seek to {at_ns} ns: square at {:?}, want picture {index}",
            square(&picture.frame)
        );
        if index < 59 {
            let next = stream.next_picture().unwrap().expect("the next picture");
            assert!(
                shows_frame(&next.frame, index + 1),
                "{name}: after the seek to {at_ns} ns"
            );
        } else {
            assert!(stream.next_picture().unwrap().is_none(), "{name}: the end");
        }
    }
}

/// The Library's player asks for pictures of its own size, which the
/// graphics card decodes where it can. Whoever decodes, each picture is the
/// same one: its time, its square and its colours.
#[test]
fn a_picture_asked_smaller_shows_the_same_thing() {
    let scratch = Scratch::new("room");
    let path = scratch.path("clip.mp4");
    write_clip(Container::Mp4, false, &path);
    let Some(mut whole) = open_or_skip(&path) else {
        return;
    };
    let mut fitted = MediaFoundationVideoFiles::new()
        .open_for(&path, (80, 80))
        .expect("the file opened just before");
    let info = fitted.info();
    assert_eq!((info.width, info.height), (WIDTH, HEIGHT));
    let mut compare = |whole: &mut dyn VideoFileStream, name: &str, sizes: &[(u32, u32)]| {
        let (Some(a), Some(b)) = (
            whole.next_picture().unwrap(),
            fitted.next_picture().unwrap(),
        ) else {
            panic!("{name}: a picture is missing");
        };
        assert_eq!(a.at_ns, b.at_ns, "{name}");
        let (
            VideoFrame::Cpu { data: full, .. },
            VideoFrame::Cpu {
                width,
                height,
                stride,
                data,
                ..
            },
        ) = (&a.frame, &b.frame)
        else {
            panic!("CPU frames");
        };
        // A machine whose card decodes nothing gives the whole picture.
        assert!(
            sizes.contains(&(*width, *height)) || (*width, *height) == (WIDTH, HEIGHT),
            "{name}: {width}x{height}"
        );
        // Away from the square's edges, which a smaller picture blurs.
        let (left, _) = square(&a.frame).expect("a square");
        for (x, y) in [(left + 12, 45), (left + 60, 45), (left + 12, 10)] {
            let from = y * WIDTH as usize * 4 + x * 4;
            let at = y * *height as usize / HEIGHT as usize * *stride as usize
                + x * *width as usize / WIDTH as usize * 4;
            for channel in 0..3 {
                assert!(
                    full[from + channel].abs_diff(data[at + channel]) <= 4,
                    "{name} at {x},{y}: {:?} then {:?}",
                    &full[from..from + 4],
                    &data[at..at + 4]
                );
            }
        }
        println!("{name}: {width}x{height}");
    };
    for picture in 0..10 {
        compare(whole.as_mut(), &format!("picture {picture}"), &[(80, 45)]);
    }
    whole.seek(1_010_000_000).unwrap();
    fitted.seek(1_010_000_000).unwrap();
    fitted.set_room((120, 120));
    for picture in 30..34 {
        let (a, b) = (
            whole.next_picture().unwrap().expect("a picture"),
            fitted.next_picture().unwrap().expect("a picture"),
        );
        assert_eq!(a.at_ns, b.at_ns, "picture {picture} after a seek");
    }
}

#[test]
fn a_reader_behind_the_clock_skips_to_the_picture_due() {
    let scratch = Scratch::new("skip");
    for (container, name) in [
        (Container::Mp4, "clip.mp4"),
        // Media Foundation cannot seek in this one; skipping never does.
        (Container::Mkv, "clip.mkv"),
    ] {
        let path = scratch.path(name);
        write_clip(container, true, &path);
        let Some(mut stream) = open_or_skip(&path) else {
            return;
        };
        let mut next = || stream.next_picture().unwrap().expect("a picture");
        assert!(shows_frame(&next().frame, 0), "{name}");
        stream.skip_to(20 * FRAME_NS + FRAME_NS / 2);
        let mut next = || stream.next_picture().unwrap().expect("a picture");
        assert!(shows_frame(&next().frame, 20), "{name}: the one due");
        assert!(shows_frame(&next().frame, 21), "{name}: then in order");
        // Never back, and past the end the last picture is still shown.
        stream.skip_to(0);
        let mut next = || stream.next_picture().unwrap().expect("a picture");
        assert!(shows_frame(&next().frame, 22), "{name}");
        stream.skip_to(3_600_000_000_000);
        let last = stream.next_picture().unwrap().expect("a picture");
        assert!(shows_frame(&last.frame, 59), "{name}: the last one");
        assert!(stream.next_picture().unwrap().is_none(), "{name}");
    }
}

#[test]
fn what_cannot_be_played_is_refused_in_words() {
    let scratch = Scratch::new("refuse");
    let reader = MediaFoundationVideoFiles::new();
    let refusal = |path: &Path| match reader.open(path) {
        Ok(_) => panic!("{path:?} opened"),
        Err(refusal) => {
            assert!(!refusal.contains("openrecord-video-file"), "{refusal}");
            refusal
        }
    };
    let noise = scratch.path("noise.mp4");
    std::fs::write(&noise, [0x5A_u8; 4096]).unwrap();
    let said = refusal(&noise);
    assert!(
        [
            "This system cannot read this kind of file.",
            "The video file could not be opened.",
        ]
        .contains(&said.as_str()),
        "{said}"
    );
    assert_eq!(
        refusal(&scratch.path("missing.mkv")),
        "The video file is missing."
    );
    assert_eq!(refusal(&scratch.0), "This is a folder, not a video file.");
}

/// The square's columns in the first source of the last compose.
type Seen = Arc<Mutex<Option<(usize, usize)>>>;

#[derive(Debug)]
struct Watching {
    seen: Seen,
}

const CANVAS: CanvasFormat = CanvasFormat {
    width: 16,
    height: 16,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};

impl SceneComposer for Watching {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        _scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        if let Some(frame) = sources.first() {
            *self.seen.lock().unwrap_or_else(PoisonError::into_inner) = square(frame);
        }
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![16_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

fn wait_for_picture(seen: &Seen, index: u64) {
    let left = usize::try_from(index).unwrap() * 2;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let now = *seen.lock().unwrap_or_else(PoisonError::into_inner);
        if now
            .is_some_and(|(first, last)| first.abs_diff(left) <= 3 && last.abs_diff(left + 23) <= 3)
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "waited for picture {index}, saw the square at {now:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_program_clock_chooses_the_picture_on_the_canvas() {
    let scratch = Scratch::new("canvas");
    let path = scratch.path("clip.mp4");
    write_clip(Container::Mp4, true, &path);
    if open_or_skip(&path).is_none() {
        return;
    }
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let video = VideoFile {
        file: Some(path.to_str().unwrap().to_owned()),
        ..VideoFile::default()
    };
    scenes
        .add_source(scene, SourceKind::VideoFile(video), Some("Clip"))
        .unwrap();
    let seen = Seen::default();
    let clock = Arc::new(ManualMediaClock::new());
    let canvas = watched_canvas(&scenes, &clock, &seen);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 100, den: 1 },
        frame_queue_capacity: 256,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).unwrap();
    opened.session.start().unwrap();

    // The canvas's media time, not the wall clock, moves the video.
    wait_for_picture(&seen, 0);
    std::thread::sleep(Duration::from_millis(150));
    wait_for_picture(&seen, 0);
    clock.advance(Duration::from_millis(500));
    wait_for_picture(&seen, 15);
    clock.advance(Duration::from_millis(1_000));
    wait_for_picture(&seen, 45);
    // It loops: 2.1 s is 0.1 s into the second pass.
    clock.advance(Duration::from_millis(600));
    wait_for_picture(&seen, 3);
    assert_eq!(canvas.shown().not_drawn, []);
    opened.session.stop().unwrap();
}

/// The program canvas of `scenes` on `clock`, its composer saying in
/// `seen` where the square of the first source is.
fn watched_canvas(
    scenes: &Arc<SceneService>,
    clock: &Arc<ManualMediaClock>,
    seen: &Seen,
) -> ProgramCanvas {
    let made = Arc::clone(seen);
    ProgramCanvas::new(
        Arc::clone(scenes),
        CanvasPorts {
            capture: None,
            capture_unavailable: "No capture here.".into(),
            images: Arc::new(ImageFileLoader::new()),
            composer: Arc::new(move |_| {
                Ok(Box::new(Watching {
                    seen: Arc::clone(&made),
                }) as Box<dyn SceneComposer>)
            }),
        },
        CanvasConfig {
            canvas: CANVAS,
            background: [0, 0, 0],
        },
        Arc::clone(clock) as Arc<dyn MediaClock>,
    )
    .with_video_files(Arc::new(MediaFoundationVideoFiles::new()))
}

/// Wait until the playlist board says `source` plays file `item`.
fn wait_for_item(scenes: &SceneService, source: SourceId, item: usize) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let playing = scenes.playlists().now_playing(source);
        if playing.is_some_and(|playing| playing.item == item) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "waited for file {item}, the board says {playing:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_playlist_plays_its_files_one_after_the_other_on_the_canvas() {
    let scratch = Scratch::new("playlist");
    let (first, second) = (scratch.path("first.mp4"), scratch.path("second.mkv"));
    write_clip(Container::Mp4, false, &first);
    write_clip(Container::Mkv, false, &second);
    if open_or_skip(&first).is_none() {
        return;
    }
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let playlist = MediaPlaylist {
        files: [&first, &second]
            .map(|path| path.to_str().unwrap().to_owned())
            .to_vec(),
        ..MediaPlaylist::default()
    };
    let (source, _) = scenes
        .add_source(scene, SourceKind::MediaPlaylist(playlist), Some("Clips"))
        .unwrap();
    let seen = Seen::default();
    let clock = Arc::new(ManualMediaClock::new());
    let canvas = watched_canvas(&scenes, &clock, &seen);
    let config = VideoCaptureConfig {
        frame_rate: FrameRate { num: 100, den: 1 },
        frame_queue_capacity: 256,
        ..VideoCaptureConfig::default()
    };
    let mut opened = block_on(canvas.open(&canvas.descriptor(), config)).unwrap();
    opened.session.start().unwrap();

    // Each clip lasts 2 s; the canvas's media time moves the playlist.
    wait_for_picture(&seen, 0);
    wait_for_item(&scenes, source, 0);
    clock.advance(Duration::from_millis(500));
    wait_for_picture(&seen, 15);
    // 2.1 s: 0.1 s into the second file.
    clock.advance(Duration::from_millis(1_600));
    wait_for_item(&scenes, source, 1);
    wait_for_picture(&seen, 3);
    clock.advance(Duration::from_millis(1_000));
    wait_for_picture(&seen, 33);
    // 4.1 s: the playlist loops to the first file.
    clock.advance(Duration::from_millis(1_000));
    wait_for_item(&scenes, source, 0);
    wait_for_picture(&seen, 3);
    assert_eq!(canvas.shown().not_drawn, []);
    opened.session.stop().unwrap();
}

/// The Library tab's player and thumbnails over the real reader: a
/// recording Open Record wrote opens on its first picture, plays to its
/// end, goes where it is sent and lets its file go (ADR-0354). No
/// listening device is opened: the file has no sound.
#[test]
fn the_library_plays_a_recording_open_record_wrote() {
    let folder = Scratch::new("library-player");
    let path = folder.path("Recording.mp4");
    write_clip(Container::Mp4, false, &path);
    if open_or_skip(&path).is_none() {
        return;
    }
    let videos: Arc<dyn VideoFileReader> = Arc::new(MediaFoundationVideoFiles::new());
    let pictures =
        LibraryPictures::new(Arc::new(ImageFileLoader::new()), Some(Arc::clone(&videos)));
    let thumbnail = pictures.first_picture(&path, (80, 80)).unwrap();
    assert_eq!((thumbnail.width, thumbnail.height), (80, 45));

    let player = ClipPlayerService::new(videos, None);
    let wait = |what: &str, done: &dyn Fn(&ClipState) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done(&player.state()) {
            assert!(
                Instant::now() < deadline,
                "waited for {what}: {:?}",
                player.state()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let shows = |index: u64| {
        player.picture().is_some_and(|picture| {
            let row = (ROW * WIDTH * 4) as usize;
            let left = usize::try_from(index).unwrap() * 2;
            let bright = |x: usize| picture.bgra[row + x * 4] > 180;
            (picture.width, picture.height) == (WIDTH, HEIGHT)
                && bright(left + 8)
                && !bright(left + 32)
        })
    };
    player.open(&path, (WIDTH, HEIGHT));
    wait("the file", &|state| state.phase == ClipPhase::Ready);
    wait("the first picture", &|_| shows(0));
    let opened = player.state();
    assert_eq!((opened.playing, opened.pixels), (false, (WIDTH, HEIGHT)));
    assert_eq!(
        opened.duration.map(|duration| duration.as_millis()),
        Some(2_000)
    );

    player.seek(Duration::from_millis(1_010));
    wait("the picture sent to", &|_| shows(30));
    let started = Instant::now();
    player.play();
    wait("the end", &|state| state.ended);
    let took = started.elapsed();
    assert!(
        took > Duration::from_millis(700),
        "a second left, played in {took:?}"
    );
    assert!(shows(59), "it stays on its last picture");

    player.close();
    player.wait_closed();
    std::fs::remove_file(&path).expect("no thread holds the file");
}
