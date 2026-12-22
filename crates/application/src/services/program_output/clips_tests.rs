//! Clips encoded beside the running pipeline (`TASK.md` 17.6c, 17.7b;
//! ADR-0301): the encoders open only when a clip is asked for, with the
//! stream's settings and at its rate, and the clip carries the codec
//! configuration the stream announced.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use openrecord_media_core::{ColorSpace, PixelFormat, Timestamp, VideoFrame};

use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::fakes::{
    fake_rate, streaming, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing, LaneTransport,
};
use super::*;
use crate::ports::destinations::Secret;
use crate::services::delay_protection::clip::{encode_clip, ClipEncoders, ClipMedia};
use crate::services::delay_protection::slate::SlateError;
use crate::services::destinations::ResolvedTarget;

fn outputs(launcher: FakeLauncher) -> (Arc<FakeLauncher>, ProgramOutputs) {
    let launcher = Arc::new(launcher);
    let outputs = ProgramOutputs::new(
        Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
        Arc::new(KeepingMuxing::default()) as Arc<dyn MuxingPort>,
    );
    (launcher, outputs)
}

fn target() -> ResolvedTarget {
    let id = DestinationId::from_raw(1);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/live".into(),
            stream_key: Some(Secret::new("key")),
            srt_passphrase: None,
        }),
    )
}

fn stream(outputs: &ProgramOutputs) -> StreamLayout {
    let service = streaming(Arc::new(LaneTransport::default()));
    let mut announced = None;
    outputs
        .start_stream(Some(3_000), |layout| {
            announced = Some(layout.clone());
            service.start(vec![target()], layout)
        })
        .unwrap();
    announced.unwrap()
}

fn picture() -> VideoFrame {
    VideoFrame::Cpu {
        format: PixelFormat::Bgra8,
        width: 1,
        height: 1,
        stride: 4,
        data: Arc::from(vec![0_u8; 4]),
        color_space: ColorSpace::SRGB,
        pts: Timestamp::new(0, 30),
    }
}

fn with_clips(audio: bool) -> FakeLauncher {
    let mut launcher = if audio {
        FakeLauncher::with_audio(FakeAudio {
            engine: Arc::new(FakeEngine::default()),
            tracks: 1,
            recorded: 0,
            streamed: Some(0),
            routed: None,
            plan: None,
        })
    } else {
        FakeLauncher::new(VideoCodec::H264)
    };
    launcher.clips = true;
    launcher
}

/// The clip encoders of a stream with sound or without.
fn live(audio: bool) -> (Arc<FakeLauncher>, ProgramOutputs, ClipEncoders) {
    let (launcher, outputs) = outputs(with_clips(audio));
    stream(&outputs);
    let encoders = outputs.clip_encoders().expect("a stream encodes clips");
    (launcher, outputs, encoders)
}

#[test]
fn only_a_stream_whose_launcher_knows_how_encodes_clips_and_nothing_opens_before_one() {
    let (_, without) = outputs(FakeLauncher::new(VideoCodec::H264));
    stream(&without);
    assert!(without.clip_encoders().is_none());
    without.stop_stream().unwrap();

    let (launcher, outputs) = outputs(with_clips(true));
    assert!(outputs.clip_encoders().is_none(), "nothing streams yet");
    let layout = stream(&outputs);
    let (video, audio) = (
        launcher.encoding.opens.load(Ordering::SeqCst),
        launcher.encoding.audio_opens.load(Ordering::SeqCst),
    );
    let encoders = outputs.clip_encoders().unwrap();
    assert_eq!(launcher.encoding.opens.load(Ordering::SeqCst), video);

    let mut media = Counted {
        frames: 30,
        asked: Vec::new(),
    };
    let clip = encode_clip(encoders.open().unwrap(), &mut media, 60).unwrap();
    assert_eq!(launcher.encoding.opens.load(Ordering::SeqCst), video + 1);
    assert_eq!(
        launcher.encoding.audio_opens.load(Ordering::SeqCst),
        audio + 1
    );
    assert_eq!(
        clip.video().codec_config(),
        Some(&layout.video.decoder_config),
        "the record the stream announced"
    );
    assert_eq!(clip.video().packets().len(), 30);
    assert_eq!(
        clip.video().config().rate_control,
        fake_rate(ProgramRate::Stream {
            max_kbps: Some(3_000)
        }),
        "the rate the stream runs at"
    );
    assert!(!clip.audio().packets().is_empty());
    outputs.stop_stream().unwrap();
    assert!(outputs.clip_encoders().is_none(), "the stream ended");
}

/// Some frames, with a sound that says where each sample is.
struct Counted {
    frames: u32,
    asked: Vec<u64>,
}

impl ClipMedia for Counted {
    fn picture(&mut self, index: u32) -> Result<Option<VideoFrame>, String> {
        Ok((index < self.frames).then(picture))
    }

    fn sound(&mut self, from: u64, rate: u32, channels: u8, out: &mut [f32]) -> Result<(), String> {
        assert_eq!((rate, channels), (48_000, 2));
        assert!(out.iter().all(|sample| *sample == 0.0), "given silent");
        self.asked.push(from);
        out.fill(0.5);
        Ok(())
    }
}

#[test]
fn a_clip_ends_with_its_media_or_at_the_limit_and_its_sound_covers_it() {
    let (_launcher, outputs, encoders) = live(true);
    let mut media = Counted {
        frames: 45,
        asked: Vec::new(),
    };
    let clip = encode_clip(encoders.open().unwrap(), &mut media, 600).unwrap();
    assert_eq!(clip.video().packets().len(), 45);
    assert_eq!(clip.video().packets()[44].pts, Timestamp::new(44, 30));
    // 1.5 s at 48 kHz: 70.3 frames, so 71, each asked once in order.
    assert_eq!(clip.audio().packets().len(), 71);
    assert_eq!(
        media.asked,
        (0..71).map(|at| at * 1_024).collect::<Vec<_>>()
    );

    let mut media = Counted {
        frames: u32::MAX,
        asked: Vec::new(),
    };
    let clip = encode_clip(encoders.open().unwrap(), &mut media, 60).unwrap();
    assert_eq!(clip.video().packets().len(), 60, "cut at the limit");
    outputs.stop_stream().unwrap();
}

#[test]
fn a_stream_without_sound_gets_clips_without_sound() {
    let (_launcher, outputs, encoders) = live(false);
    assert!(encoders.audio_config().is_none());
    let mut media = Counted {
        frames: 3,
        asked: Vec::new(),
    };
    let clip = encode_clip(encoders.open().unwrap(), &mut media, 60).unwrap();
    assert_eq!(clip.video().packets().len(), 3);
    assert!(clip.audio().packets().is_empty());
    assert_eq!(media.asked, [0_u64; 0]);
    outputs.stop_stream().unwrap();
}

struct Broken;

impl ClipMedia for Broken {
    fn picture(&mut self, _index: u32) -> Result<Option<VideoFrame>, String> {
        Err("the file is damaged".to_owned())
    }
}

#[test]
fn media_that_cannot_be_read_or_shows_nothing_and_an_encoder_that_fails_give_no_clip() {
    let (launcher, outputs, encoders) = live(false);
    let error = encode_clip(encoders.open().unwrap(), &mut Broken, 60).unwrap_err();
    assert!(matches!(&error, SlateError::Media(why) if why == "the file is damaged"));
    let mut nothing = Counted {
        frames: 0,
        asked: Vec::new(),
    };
    assert!(matches!(
        encode_clip(encoders.open().unwrap(), &mut nothing, 60),
        Err(SlateError::Media(_))
    ));
    *launcher.encoding.fail_after.lock().unwrap() = Some(4);
    let mut media = Counted {
        frames: 30,
        asked: Vec::new(),
    };
    assert!(matches!(
        encode_clip(encoders.open().unwrap(), &mut media, 60),
        Err(SlateError::Encoder(EncoderError::DeviceLost))
    ));
    outputs.stop_stream().unwrap();
}
