//! A WHIP channel turned on while the app records (ADR-0312): Go Live on
//! the app's own pipelines, with the app's own sound, to a transport that
//! takes Opus only, as WHIP does. The recording opened no Opus track, so
//! the channel streams from a pipeline of its own, and the recording goes
//! on.
//!
//! The scene is composed by WARP, the picture encoded by rav1e and the
//! sound by the app's encoders, over simulated audio devices. Nothing is
//! sent: the transport keeps what it is given.

use std::sync::Mutex;

use openrecord_application::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::AudioCodec;
use openrecord_application::ports::live::GoLive;
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamLayout, StreamPacket,
    Track, TransportCaps,
};
use openrecord_application::services::destinations::{
    DestinationDraft, DestinationService, PublishTarget,
};
use openrecord_application::services::live::LiveService;
use openrecord_application::services::multi_canvas::{CanvasPipelines, CanvasStreams};
use openrecord_application::services::program_output::{ProgramOutputs, RecordingTarget};
use openrecord_application::services::recording::RecordingOutput;
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;
use openrecord_muxing::Muxer;

use super::super::windows::canvases::launchers_beside;
use super::super::windows::software_scene_tests::{
    program_with_sound, small_canvases, white_corner,
};
use super::super::windows::stream_launchers;
use super::*;
use crate::opus_outputs::OpusOutputs;

/// What a channel was given: the codec of its sound, and how many packets
/// of picture and sound.
#[derive(Debug, Default)]
struct Given {
    sound: Option<AudioCodec>,
    pictures: usize,
    sounds: usize,
}

/// Takes what WHIP takes, but AV1 pictures, the only ones rav1e makes.
#[derive(Debug, Default)]
struct OpusOnly(Arc<Mutex<Given>>);

impl PublishTransport for OpusOnly {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        (protocol == Protocol::Whip).then_some(TransportCaps {
            video: &[VideoCodec::Av1],
            audio: &[AudioCodec::Opus],
            max_audio_tracks: 1,
        })
    }

    fn connect(
        &self,
        _target: &PublishTarget,
        layout: &StreamLayout,
        _abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        self.0.lock().unwrap().sound = layout.audio.first().map(|track| track.codec);
        Ok(Box::new(Keeps(Arc::clone(&self.0))))
    }
}

#[derive(Debug)]
struct Keeps(Arc<Mutex<Given>>);

impl PublishConnection for Keeps {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        let mut given = self.0.lock().unwrap();
        match packet.track {
            Track::Video => given.pictures += 1,
            Track::Audio(_) => given.sounds += 1,
        }
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        0
    }
}

#[test]
fn a_whip_channel_turned_on_during_a_recording_goes_live_with_its_sound() {
    if !mf_available() {
        println!("SKIPPED: the AAC encoder is missing");
        return;
    }
    let scratch = Scratch::new("late-whip");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let _feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::new(InMemoryCredentialStore::default()),
    ));
    let audio = AppAudio::start(
        engine_parts(&backend, &clock),
        Some(saved_routing(&scratch.0)),
        AudioEncoders::platform(),
    )
    .with_hold_blocks(30_000)
    .with_opus(OpusOutputs::new(Arc::clone(&destinations)));
    wait_for_streams(&backend, 2);
    let audio = Arc::new(audio);
    let set = small_canvases();
    let program = program_with_sound(white_corner(), &clock, &set, Some(Arc::clone(&audio)));
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as _,
        Arc::new(Muxer::default()),
    ));
    let pipelines = CanvasPipelines::new(
        program.preferences().unwrap(),
        Arc::clone(&program),
        Arc::clone(&outputs),
        Arc::new(Muxer::default()),
        launchers_beside(Arc::clone(&program)),
    )
    .with_stream_launchers(stream_launchers(Arc::clone(&program)));
    let given = Arc::new(Mutex::new(Given::default()));
    let service = || {
        StreamingService::new(
            Arc::new(OpusOnly(Arc::clone(&given))),
            StreamingConfig::default(),
        )
    };
    let streaming = Arc::new(service());
    let streams = Arc::new(CanvasStreams::new(Arc::new(pipelines), service));
    let live = LiveService::new(Arc::clone(&outputs), streaming, Arc::clone(&destinations))
        .with_canvases(streams);

    outputs
        .start_recording(RecordingTarget {
            container: Container::Mkv,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the program records");
    let draft = DestinationDraft {
        platform: PlatformId::custom(),
        channel: "test_channel".into(),
        protocol: Protocol::Whip,
        ingest_url: Some("https://127.0.0.1/whip".into()),
        enabled: true,
    };
    destinations
        .add(&draft, Some(Secret::new("test-token".to_owned())))
        .unwrap();

    assert_eq!(live.start(), Ok(1));
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let given = given.lock().unwrap();
        if given.pictures >= 2 && given.sounds >= 10 {
            assert_eq!(given.sound, Some(AudioCodec::Opus));
            break;
        }
        assert!(Instant::now() < deadline, "no sound: {given:?}");
        drop(given);
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(outputs.is_recording(), "the recording goes on");
    live.stop().expect("it stops");
    assert!(outputs.is_recording(), "the recording still goes on");
    outputs.stop_recording().expect("it stops");
    assert!(audio.stop());
}
