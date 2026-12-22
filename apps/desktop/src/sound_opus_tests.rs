//! The Opus sound of WHIP destinations in the app's audio (ADR-0312): the
//! real engine on fake devices, the app's own destination service, and an
//! encoding port that only says it has an Opus encoder.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::audio::{AudioFlow, NoRealtimeThreads};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{
    AudioCodec, AudioEncoder, AudioEncoderConfig, BackendDescriptor, BackendId, BackendKind,
    EncoderError, EncodingPort, VideoEncoder, VideoEncoderConfig,
};
use openrecord_application::services::destinations::{DestinationDraft, DestinationService};
use openrecord_audio::testing::fake_backend::{default_format, FakeDeviceBackend};
use openrecord_audio::AudioEngineConfig;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::SystemMediaClock;
use openrecord_ui::UiServices;

use super::{AppAudio, AudioEncoders, EngineParts};
use crate::opus_outputs::OpusOutputs;

const WAIT: Duration = Duration::from_secs(10);

/// Backends in name only: nothing here opens an encoder.
struct Named(Vec<(&'static str, AudioCodec)>);

#[async_trait]
impl EncodingPort for Named {
    async fn describe_backends(&self) -> Result<Vec<BackendDescriptor>, ApplicationError> {
        let describe = |(id, codec): &(&'static str, AudioCodec)| BackendDescriptor {
            id: BackendId::new(*id),
            display_name: (*id).to_owned(),
            kind: BackendKind::Software,
            supported_video_codecs: Vec::new(),
            supported_audio_codecs: vec![*codec],
            supported_pixel_formats: Vec::new(),
            rate_control_modes: Vec::new(),
            max_width: 0,
            max_height: 0,
            max_fps_num: 0,
            max_fps_den: 1,
            supports_b_frames: false,
            supports_hdr: false,
        };
        Ok(self.0.iter().map(describe).collect())
    }

    async fn open_video_encoder(
        &self,
        _backend: &BackendId,
        _config: VideoEncoderConfig,
    ) -> Result<Box<dyn VideoEncoder + Send>, EncoderError> {
        Err(EncoderError::DeviceLost)
    }

    async fn open_audio_encoder(
        &self,
        _backend: &BackendId,
        _config: AudioEncoderConfig,
    ) -> Result<Box<dyn AudioEncoder + Send>, EncoderError> {
        Err(EncoderError::DeviceLost)
    }
}

/// The app's audio over `backends`, streaming to `destinations`.
fn audio(
    backends: Vec<(&'static str, AudioCodec)>,
    destinations: &Arc<DestinationService>,
) -> AppAudio {
    let devices = FakeDeviceBackend::new();
    devices.add_endpoint(
        "speakers",
        "speakers",
        AudioFlow::Render,
        default_format(48_000, 2),
    );
    AppAudio::start(
        EngineParts {
            config: AudioEngineConfig::default(),
            devices: Arc::new(devices),
            realtime: Arc::new(NoRealtimeThreads),
            clock: Arc::new(SystemMediaClock::new()),
        },
        None,
        AudioEncoders {
            port: Arc::new(Named(backends)),
            aac: Some(BackendId::new("test.aac")),
        },
    )
    .with_opus(OpusOutputs::new(Arc::clone(destinations)))
}

fn destinations() -> Arc<DestinationService> {
    UiServices::in_memory()
        .with_destination_service()
        .destination_service
}

fn add(
    destinations: &DestinationService,
    protocol: Protocol,
    url: &str,
) -> openrecord_domain::ids::DestinationId {
    destinations
        .add(
            &DestinationDraft {
                platform: PlatformId::custom(),
                channel: format!("{protocol:?}"),
                protocol,
                ingest_url: Some(url.to_owned()),
                enabled: true,
            },
            Some(Secret::new("test-key")),
        )
        .unwrap()
}

const BOTH: [(&str, AudioCodec); 2] = [
    ("test.aac", AudioCodec::Aac),
    ("test.opus", AudioCodec::Opus),
];

#[test]
fn a_whip_destination_streams_opus_beside_the_others_aac() {
    let destinations = destinations();
    let rtmp = add(&destinations, Protocol::Rtmp, "rtmp://127.0.0.1/live");
    let whip = add(&destinations, Protocol::Whip, "https://127.0.0.1/whip");
    let audio = audio(BOTH.to_vec(), &destinations);
    let program = audio.program_audio(WAIT).expect("the program's sound");
    let plan = &program.audio.plan;
    let routed = program.routed.as_ref().expect("a routed stream");
    let track = |destination| {
        let [index] = *routed.selection(destination) else {
            panic!("one track: {routed:?}");
        };
        &plan.tracks[routed.plan_track(index).unwrap()]
    };
    let (aac, opus) = (track(rtmp), track(whip));
    assert_eq!(aac.encoder.codec, AudioCodec::Aac);
    assert_eq!(opus.encoder.codec, AudioCodec::Opus);
    assert_eq!(aac.tap, opus.tap, "the same mix");
    assert_eq!(plan.backend_of(aac).as_str(), "test.aac");
    assert_eq!(plan.backend_of(opus).as_str(), "test.opus");
    drop(program);
    assert!(audio.stop());
}

#[test]
fn nothing_is_encoded_in_opus_without_need_or_without_an_encoder() {
    let codecs = |backends: &[(&'static str, AudioCodec)], destinations: &Arc<_>| {
        let audio = audio(backends.to_vec(), destinations);
        let program = audio.program_audio(WAIT).expect("the program's sound");
        let codecs: Vec<AudioCodec> = program
            .audio
            .plan
            .tracks
            .iter()
            .map(|track| track.encoder.codec)
            .collect();
        drop(program);
        assert!(audio.stop());
        codecs
    };
    let destinations = destinations();
    add(&destinations, Protocol::Rtmp, "rtmp://127.0.0.1/live");
    let whip = add(&destinations, Protocol::Whip, "https://127.0.0.1/whip");
    // No Opus encoder in this build.
    assert_eq!(codecs(&BOTH[..1], &destinations), [AudioCodec::Aac]);
    // Not streamed to.
    destinations.set_enabled(whip, false).unwrap();
    assert_eq!(codecs(&BOTH, &destinations), [AudioCodec::Aac]);
}

/// The encoders the app ships with make Opus on every system.
#[test]
fn the_apps_own_encoders_have_one_for_opus() {
    let backend = crate::opus_outputs::opus_backend(AudioEncoders::platform().port.as_ref());
    let expected = openrecord_audio_codecs::opus::OPUS_BACKEND;
    assert_eq!(backend.as_ref().map(BackendId::as_str), Some(expected));
}
