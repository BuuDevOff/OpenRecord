//! Tests of the emergency slate (`TASK.md` 17.6c) with scripted encoders:
//! the picture, the clip and the silent audio, how they fit a connection,
//! and the slate looped through a cursor's output timeline. The real
//! encoders are tested where they live: rav1e in `openrecord-encoding`,
//! the Media Foundation AAC encoder in `openrecord-audio-codecs`.

use bytes::Bytes;
use openrecord_media_core::{
    AudioFrame, ColorSpace, FrameRate, FrameStorage, PixelFormat, SampleFormat, Timestamp,
    VideoFrame,
};

use super::fallback::SlateState;
use super::guard::{ActiveProtection, LeakGuard, Origin};
use super::slate::{
    on_sign, prepare_silent_audio, prepare_slate_video, prepare_slate_video_through,
    silent_frames_for, slate_frames, slate_picture, ConnectionCodecs, EmergencySlate, SlateError,
    BACKGROUND_LUMA, MAX_SLATE_FRAMES, SIGN_LUMA,
};
use crate::ports::compositor::{CanvasFormat, CompositorError, FrameConverter};
use crate::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, EncodedPacket, EncoderError, GopConfig,
    LatencyMode, PacketFraming, QualityPreset, RateControlMode, VideoCodec, VideoEncoder,
    VideoEncoderConfig,
};
use crate::services::delay_timeline::{
    Mapped, OutputTimeline, Skipped, TimelineLayout, TimelinePacket, Track, TrackTiming,
};
use openrecord_domain::stream::delay::StreamDelay;

fn video_config(format: PixelFormat, width: u32, height: u32, gop: u32) -> VideoEncoderConfig {
    VideoEncoderConfig {
        codec: VideoCodec::H264,
        input_pixel_format: format,
        width,
        height,
        frame_rate: FrameRate::FPS_30,
        color_space: ColorSpace::BT709_SDR,
        rate_control: RateControlMode::ConstantBitrate {
            bitrate_kbps: 6_000,
            buffer_ms: 2_000,
        },
        gop: GopConfig {
            keyframe_interval_frames: gop,
            max_b_frames: 0,
            scene_cut_detection: false,
        },
        preset: QualityPreset::Fast,
        latency: LatencyMode::ZeroLatency,
    }
}

fn audio_config() -> AudioEncoderConfig {
    AudioEncoderConfig {
        codec: AudioCodec::Aac,
        sample_rate: 48_000,
        channels: 2,
        bitrate_kbps: 160,
    }
}

// --------------------------------------------------------------- picture

fn luma_at(frame: &VideoFrame, x: u32, y: u32) -> u8 {
    let VideoFrame::Cpu {
        format,
        stride,
        data,
        ..
    } = frame
    else {
        panic!("the slate is drawn in CPU memory");
    };
    match format {
        PixelFormat::Bgra8 | PixelFormat::Rgba8 => data[(y * stride + x * 4) as usize],
        _ => data[(y * stride + x) as usize],
    }
}

#[test]
fn the_picture_is_a_dark_frame_with_a_light_pause_sign() {
    for format in [
        PixelFormat::Nv12,
        PixelFormat::I420,
        PixelFormat::Bgra8,
        PixelFormat::Rgba8,
    ] {
        let config = video_config(format, 320, 180, 30);
        let frame = slate_picture(&config, Timestamp::new(4, 30)).unwrap();
        assert_eq!(frame.size(), (320, 180));
        assert_eq!(frame.format(), format);
        assert_eq!(frame.pts(), Timestamp::new(4, 30));
        let mut sign = 0;
        for y in 0..180 {
            for x in 0..320 {
                let expected = if on_sign(320, 180, x, y) {
                    sign += 1;
                    SIGN_LUMA
                } else {
                    BACKGROUND_LUMA
                };
                assert_eq!(luma_at(&frame, x, y), expected, "{format:?} at {x},{y}");
            }
        }
        // Two bars of 11 by 44 pixels (a sixteenth and a quarter of 180).
        assert_eq!(sign, 2 * 11 * 44);
        assert!(on_sign(320, 180, 160 - 16, 90));
        assert!(!on_sign(320, 180, 160, 90));
    }
}

#[test]
fn the_picture_has_neutral_chroma_and_an_opaque_alpha() {
    let nv12 = slate_picture(
        &video_config(PixelFormat::Nv12, 64, 32, 30),
        Timestamp::new(0, 30),
    )
    .unwrap();
    let VideoFrame::Cpu { data, .. } = &nv12 else {
        unreachable!()
    };
    assert_eq!(data.len(), 64 * 32 * 3 / 2);
    assert!(data[64 * 32..].iter().all(|&chroma| chroma == 128));
    let bgra = slate_picture(
        &video_config(PixelFormat::Bgra8, 5, 3, 30),
        Timestamp::new(0, 30),
    )
    .unwrap();
    let VideoFrame::Cpu { data, stride, .. } = &bgra else {
        unreachable!()
    };
    assert_eq!(*stride, 20);
    assert!(data
        .as_chunks::<4>()
        .0
        .iter()
        .all(|pixel| pixel[3] == u8::MAX));
}

#[test]
fn the_picture_refuses_what_it_cannot_draw_by_name() {
    let at = |format, width, height| {
        slate_picture(
            &video_config(format, width, height, 30),
            Timestamp::new(0, 30),
        )
        .unwrap_err()
    };
    assert!(matches!(
        at(PixelFormat::P010, 64, 64),
        SlateError::PixelFormat(PixelFormat::P010)
    ));
    assert!(matches!(
        at(PixelFormat::I444, 64, 64),
        SlateError::PixelFormat(PixelFormat::I444)
    ));
    assert!(matches!(
        at(PixelFormat::Nv12, 63, 64),
        SlateError::Size { width: 63, .. }
    ));
    assert!(matches!(
        at(PixelFormat::I420, 64, 1),
        SlateError::Size { height: 1, .. }
    ));
    assert!(matches!(
        at(PixelFormat::Bgra8, 0, 64),
        SlateError::Size { width: 0, .. }
    ));
    assert!(at(PixelFormat::P010, 64, 64).to_string().contains("P010"));
}

// ------------------------------------------------------- scripted encoders

/// What the scripted video encoder does wrong, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VideoScript {
    Good,
    /// Busy on every other feed until drained.
    Busy,
    /// Busy with nothing to give the first times it is fed.
    SlowStart,
    DropsAFrame,
    NoKeyframe,
    GpuInput,
    OtherCodec,
}

#[derive(Debug)]
struct ScriptedVideo {
    config: VideoEncoderConfig,
    script: VideoScript,
    pending: Vec<EncodedPacket>,
    fed: Vec<VideoFrame>,
    busy: bool,
    refused: u32,
}

impl ScriptedVideo {
    fn new(config: VideoEncoderConfig, script: VideoScript) -> Self {
        Self {
            config,
            script,
            pending: Vec::new(),
            fed: Vec::new(),
            busy: false,
            refused: 0,
        }
    }
}

impl VideoEncoder for ScriptedVideo {
    fn feed(&mut self, frame: &VideoFrame) -> Result<(), EncoderError> {
        if self.script == VideoScript::Busy && !self.pending.is_empty() {
            self.busy = !self.busy;
            if self.busy {
                return Err(EncoderError::EncoderBusy);
            }
        }
        if self.script == VideoScript::SlowStart && self.refused < 5 {
            self.refused += 1;
            return Err(EncoderError::EncoderBusy);
        }
        let index = self.fed.len();
        self.fed.push(frame.clone());
        if self.script == VideoScript::DropsAFrame && index == 3 {
            return Ok(());
        }
        let interval = self.config.gop.keyframe_interval_frames as usize;
        let keyframe = index.is_multiple_of(interval) && self.script != VideoScript::NoKeyframe;
        let codec = if self.script == VideoScript::OtherCodec {
            VideoCodec::Hevc
        } else {
            self.config.codec
        };
        self.pending.push(EncodedPacket {
            video_codec: Some(codec),
            framing: PacketFraming::AnnexB,
            data: Bytes::from(vec![u8::from(keyframe); 8]),
            pts: frame.pts(),
            dts: frame.pts(),
            is_keyframe: keyframe,
        });
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.drain(out)
    }

    fn request_keyframe(&mut self) {}

    fn config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(b"avcC of the live profile"))
    }

    fn input_storage(&self) -> FrameStorage {
        if self.script == VideoScript::GpuInput {
            FrameStorage::Gpu { backend: "d3d11" }
        } else {
            FrameStorage::Cpu
        }
    }
}

/// An AAC encoder that gives one frame per 1024 samples and checks the
/// samples are silent.
#[derive(Debug)]
struct ScriptedAudio {
    config: AudioEncoderConfig,
    samples: u64,
    pending: Vec<EncodedPacket>,
    loud: bool,
}

impl ScriptedAudio {
    fn new(config: AudioEncoderConfig) -> Self {
        Self {
            config,
            samples: 0,
            pending: Vec::new(),
            loud: false,
        }
    }
}

impl AudioEncoder for ScriptedAudio {
    fn feed(&mut self, frame: &AudioFrame) -> Result<(), EncoderError> {
        assert_eq!(frame.format, SampleFormat::I16Interleaved);
        assert_eq!(frame.layout.channel_count(), self.config.channels);
        assert_eq!(frame.sample_rate, self.config.sample_rate);
        self.loud |= frame.data.iter().any(|&byte| byte != 0);
        let before = self.samples / 1_024;
        self.samples += u64::from(frame.samples_per_channel);
        for index in before..self.samples / 1_024 {
            let at = Timestamp::new(
                i64::try_from(index * 1_024).unwrap(),
                self.config.sample_rate,
            );
            self.pending.push(EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::from_static(&[0x21, 0x10, 0x04, 0x60, 0x8c, 0x1c]),
                pts: at,
                dts: at,
                is_keyframe: true,
            });
        }
        Ok(())
    }

    fn drain(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        out.append(&mut self.pending);
        Ok(())
    }

    fn flush(&mut self, out: &mut Vec<EncodedPacket>) -> Result<(), EncoderError> {
        self.drain(out)
    }

    fn config(&self) -> &AudioEncoderConfig {
        &self.config
    }

    fn codec_config(&self) -> Option<Bytes> {
        Some(Bytes::from_static(&[0x11, 0x90]))
    }
}

// ----------------------------------------------------------------- video

/// A graphics card's encoder may ask for its first frame a moment after it
/// opened.
#[test]
fn an_encoder_slow_to_take_its_first_frame_is_waited_for() {
    let config = video_config(PixelFormat::Nv12, 64, 36, 10);
    let mut encoder = ScriptedVideo::new(config, VideoScript::SlowStart);
    let clip = prepare_slate_video(&mut encoder).expect("the clip");
    assert_eq!((clip.packets().len(), encoder.refused), (10, 5));
}

#[test]
fn the_clip_is_one_gop_of_the_slate_picture_starting_with_a_keyframe() {
    let config = video_config(PixelFormat::Nv12, 64, 36, 60);
    let mut encoder = ScriptedVideo::new(config.clone(), VideoScript::Busy);
    let clip = prepare_slate_video(&mut encoder).unwrap();
    assert_eq!(clip.packets().len(), 60);
    assert!(clip.packets()[0].is_keyframe);
    assert!(clip.packets()[1..].iter().all(|packet| !packet.is_keyframe));
    for (index, packet) in (0_i64..).zip(clip.packets()) {
        assert_eq!(packet.pts, FrameRate::FPS_30.pts(index));
    }
    assert_eq!(
        clip.codec_config().unwrap().as_ref(),
        b"avcC of the live profile"
    );
    assert_eq!(clip.config().width, 64);
    let picture = slate_picture(&config, Timestamp::new(0, 30)).unwrap();
    let (VideoFrame::Cpu { data: fed, .. }, VideoFrame::Cpu { data: drawn, .. }) =
        (&encoder.fed[59], &picture)
    else {
        unreachable!()
    };
    assert_eq!(fed, drawn);
}

/// The program's converter: it keeps what it was given, and gives frames
/// of the encoder's format in `storage`.
#[derive(Debug)]
struct Converter {
    to: VideoEncoderConfig,
    storage: FrameStorage,
    given: Vec<VideoFrame>,
}

impl FrameConverter for Converter {
    fn canvas(&self) -> CanvasFormat {
        CanvasFormat {
            width: self.to.width,
            height: self.to.height,
            pixel_format: self.to.input_pixel_format,
            color_space: self.to.color_space,
        }
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        self.given.push(frame.clone());
        slate_picture(&self.to, frame.pts())
            .map_err(|error| CompositorError::Unsupported(error.to_string()))
    }

    fn output_storage(&self) -> FrameStorage {
        self.storage
    }
}

#[test]
fn the_program_s_converter_brings_the_picture_to_the_encoder_once() {
    let config = video_config(PixelFormat::Nv12, 64, 36, 30);
    let mut encoder = ScriptedVideo::new(config.clone(), VideoScript::Busy);
    let mut converter = Converter {
        to: config.clone(),
        storage: encoder.input_storage(),
        given: Vec::new(),
    };
    let clip = prepare_slate_video_through(&mut encoder, &mut converter).unwrap();
    assert_eq!(clip.packets().len(), 30);
    assert_eq!(converter.given.len(), 1, "one picture for the whole clip");
    assert_eq!(converter.given[0].format(), PixelFormat::Bgra8);
    assert_eq!(converter.given[0].size(), (64, 36));
    assert_eq!(encoder.fed.len(), 30);
    assert!(encoder
        .fed
        .iter()
        .all(|frame| frame.format() == PixelFormat::Nv12));

    // Frames the encoder cannot take are refused before anything is drawn.
    let mut elsewhere = Converter {
        to: config,
        storage: FrameStorage::Gpu { backend: "d3d11" },
        given: Vec::new(),
    };
    assert!(matches!(
        prepare_slate_video_through(&mut encoder, &mut elsewhere),
        Err(SlateError::GpuInput(FrameStorage::Cpu))
    ));
    assert!(elsewhere.given.is_empty());
}

#[test]
fn the_clip_lasts_one_gop_within_its_bounds() {
    assert_eq!(slate_frames(&video_config(PixelFormat::Nv12, 2, 2, 0)), 1);
    assert_eq!(
        slate_frames(&video_config(PixelFormat::Nv12, 2, 2, 120)),
        120
    );
    assert_eq!(
        slate_frames(&video_config(PixelFormat::Nv12, 2, 2, u32::MAX)),
        MAX_SLATE_FRAMES
    );
}

#[test]
fn a_clip_the_encoder_got_wrong_is_refused_by_name() {
    let prepare = |script| {
        let mut encoder = ScriptedVideo::new(video_config(PixelFormat::I420, 32, 18, 10), script);
        prepare_slate_video(&mut encoder).unwrap_err()
    };
    assert!(matches!(
        prepare(VideoScript::DropsAFrame),
        SlateError::PacketCount {
            expected: 10,
            got: 9
        }
    ));
    assert!(matches!(
        prepare(VideoScript::NoKeyframe),
        SlateError::NoKeyframe
    ));
    assert!(matches!(
        prepare(VideoScript::OtherCodec),
        SlateError::WrongCodec(VideoCodec::H264)
    ));
    let gpu = prepare(VideoScript::GpuInput);
    assert!(matches!(
        gpu,
        SlateError::GpuInput(FrameStorage::Gpu { backend: "d3d11" })
    ));
    assert!(gpu.to_string().contains("d3d11"));
}

// ----------------------------------------------------------------- audio

#[test]
fn silent_audio_covers_the_clip() {
    let video = video_config(PixelFormat::Nv12, 2, 2, 60);
    // 2 s at 48 kHz: 93.75 frames, so 94.
    assert_eq!(silent_frames_for(&video, 60, &audio_config()), 94);
    let mut ntsc = video_config(PixelFormat::Nv12, 2, 2, 60);
    ntsc.frame_rate = FrameRate {
        num: 30_000,
        den: 1_001,
    };
    // 60 × 1001 / 30000 s × 44100 / 1024 = 86.2…, so 87.
    let cd = AudioEncoderConfig {
        sample_rate: 44_100,
        ..audio_config()
    };
    assert_eq!(silent_frames_for(&ntsc, 60, &cd), 87);
}

#[test]
fn silent_frames_are_encoded_from_zero_samples_and_stamped_from_zero() {
    let mut encoder = ScriptedAudio::new(audio_config());
    let silence = prepare_silent_audio(&mut encoder, 47).unwrap();
    assert!(!encoder.loud);
    assert_eq!(silence.packets().len(), 47);
    for (index, packet) in (0_i64..).zip(silence.packets()) {
        assert_eq!(packet.pts, Timestamp::new(index * 1_024, 48_000));
        assert_eq!(packet.dts, packet.pts);
        assert!(packet.is_keyframe);
        assert_eq!(packet.video_codec, None);
    }
    assert_eq!(silence.codec_config().unwrap().as_ref(), &[0x11, 0x90]);
    assert_eq!(silence.config().channels, 2);
}

#[test]
fn silent_frames_are_refused_for_other_codecs_and_layouts_by_name() {
    let opus = AudioEncoderConfig {
        codec: AudioCodec::Opus,
        ..audio_config()
    };
    let error = prepare_silent_audio(&mut ScriptedAudio::new(opus), 4).unwrap_err();
    assert!(matches!(error, SlateError::NotAac(AudioCodec::Opus)));
    assert!(error.to_string().contains("Opus"));
    let three = AudioEncoderConfig {
        channels: 3,
        ..audio_config()
    };
    assert!(matches!(
        prepare_silent_audio(&mut ScriptedAudio::new(three), 4).unwrap_err(),
        SlateError::AudioFormat { channels: 3, .. }
    ));
}

// ------------------------------------------------------------ the slate

fn slate() -> EmergencySlate {
    EmergencySlate::prepare(
        &mut ScriptedVideo::new(
            video_config(PixelFormat::Nv12, 64, 36, 30),
            VideoScript::Good,
        ),
        &mut ScriptedAudio::new(audio_config()),
    )
    .unwrap()
}

fn connection() -> ConnectionCodecs {
    ConnectionCodecs {
        video: video_config(PixelFormat::Nv12, 64, 36, 30),
        video_config: Some(Bytes::from_static(b"avcC of the live profile")),
        audio: audio_config(),
        audio_config: Some(Bytes::from_static(&[0x11, 0x90])),
    }
}

#[test]
fn the_slate_matches_a_connection_of_its_profile() {
    let slate = slate();
    assert_eq!(slate.video().packets().len(), 30);
    assert_eq!(slate.audio().packets().len(), 47);
    assert_eq!(slate.state_for(&connection()), SlateState::Matching);
    // The input pixel format, the rate control and the GOP do not reach
    // the bitstream's configuration.
    let mut live = connection();
    live.video.input_pixel_format = PixelFormat::Bgra8;
    live.video.rate_control = RateControlMode::ConstantBitrate {
        bitrate_kbps: 3_000,
        buffer_ms: 1_000,
    };
    live.video.gop.keyframe_interval_frames = 120;
    live.audio.bitrate_kbps = 128;
    assert_eq!(slate.state_for(&live), SlateState::Matching);
}

#[test]
fn a_different_codec_record_needs_the_slates_own_sequence_header() {
    let slate = slate();
    let mut live = connection();
    live.video_config = Some(Bytes::from_static(b"another avcC"));
    assert_eq!(slate.state_for(&live), SlateState::OwnSequenceHeader);
    let mut live = connection();
    live.audio_config = None;
    assert_eq!(slate.state_for(&live), SlateState::OwnSequenceHeader);
}

#[test]
fn a_slate_of_another_profile_does_not_fit() {
    let slate = slate();
    let changes: [fn(&mut ConnectionCodecs); 7] = [
        |live| live.video.codec = VideoCodec::Av1,
        |live| live.video.width = 1_280,
        |live| live.video.height = 720,
        |live| live.video.frame_rate = FrameRate::FPS_60,
        |live| live.video.color_space = ColorSpace::SRGB,
        |live| live.audio.sample_rate = 44_100,
        |live| live.audio.channels = 1,
    ];
    for change in changes {
        let mut live = connection();
        change(&mut live);
        assert_eq!(slate.state_for(&live), SlateState::Mismatch, "{live:?}");
    }
}

#[test]
fn silent_audio_shorter_than_the_clip_is_refused() {
    let video = prepare_slate_video(&mut ScriptedVideo::new(
        video_config(PixelFormat::Nv12, 64, 36, 30),
        VideoScript::Good,
    ))
    .unwrap();
    let audio = prepare_silent_audio(&mut ScriptedAudio::new(audio_config()), 46).unwrap();
    assert!(matches!(
        EmergencySlate::new(video, audio),
        Err(SlateError::ShortAudio {
            audio: 46,
            needed: 47
        })
    ));
}

#[test]
fn the_slate_passes_the_guard_by_its_mark() {
    let slate = slate();
    let protection = ActiveProtection::new(0, StreamDelay::MAX).unwrap();
    let mut guard = LeakGuard::protected(protection);
    for packet in slate.video().packets() {
        assert!(guard
            .clear(packet.clone(), Origin::Synthetic(slate.mark()), 0)
            .is_ok());
    }
}

/// The slate looped through a cursor's output timeline, each loop spliced
/// at the clip's keyframe: one continuous video timeline, and audio that
/// never overlaps and never leaves a gap of a whole AAC frame.
#[test]
fn the_slate_loops_on_one_continuous_output_timeline() {
    const EPOCH: u32 = 3;
    const LOOPS: i64 = 50;
    let slate = slate();
    let layout = TimelineLayout {
        epoch: EPOCH,
        video: TrackTiming::video(30, FrameRate::FPS_30).unwrap(),
        audio: vec![TrackTiming::aac(48_000, 48_000).unwrap()],
    };
    let described = |packet: &EncodedPacket, track| TimelinePacket {
        epoch: EPOCH,
        track,
        keyframe: packet.is_keyframe,
        pts: packet.pts.ticks,
        dts: packet.dts.ticks,
        capture_ns: 0,
    };
    let video: Vec<_> = slate
        .video()
        .packets()
        .iter()
        .map(|packet| described(packet, Track::Video))
        .collect();
    let audio: Vec<_> = slate
        .audio()
        .packets()
        .iter()
        .map(|packet| described(packet, Track::Audio(0)))
        .collect();
    let mut timeline = OutputTimeline::new(layout).unwrap();
    let mut video_dts = Vec::new();
    let mut audio_starts = Vec::new();
    for _ in 0..LOOPS {
        timeline.splice(&video[0]).unwrap();
        for packet in &video {
            match timeline.map(packet).unwrap() {
                Mapped::Send(times) => video_dts.push(times.dts.ticks),
                Mapped::Skip(skipped) => panic!("video skipped: {skipped:?}"),
            }
        }
        for packet in &audio {
            match timeline.map(packet).unwrap() {
                Mapped::Send(times) => audio_starts.push(times.dts.ticks),
                Mapped::Skip(Skipped::Overlap | Skipped::BeforeSplice) => {}
            }
        }
    }
    let frames = i64::try_from(video.len()).unwrap();
    assert_eq!(video_dts, (0..LOOPS * frames).collect::<Vec<_>>());
    for pair in audio_starts.windows(2) {
        let step = pair[1] - pair[0];
        assert!(
            (1_024..2_048).contains(&step),
            "audio steps by {step} samples"
        );
    }
    // The audio ends within one frame of the video.
    let video_end = LOOPS * frames * 1_600;
    let audio_end = audio_starts.last().unwrap() + 1_024;
    assert!(
        (audio_end - video_end).abs() < 1_024,
        "{audio_end} vs {video_end}"
    );
}
