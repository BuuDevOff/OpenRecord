//! A container is refused by the codecs the routing's recorded tracks
//! have, not by a guess (TASK.md 7.4b, ADR-0226): the app's program reads
//! them from the routing the mixer edits, before a file, a pipeline or an
//! encoder opens. The audio devices are fake.

use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio::NoRealtimeThreads;
use openrecord_application::ports::encoding::BackendId;
use openrecord_application::ports::recorder::RecordingChoice;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::AudioEngineConfig;
use openrecord_audio_codecs::AudioCodecRegistry;
use openrecord_domain::audio_routing::{
    default_document, AudioCodecChoice, AudioRoutingState, RoutingDocument, TrackEncoding,
};
use openrecord_storage::JsonAudioPresetCodec;

use super::super::system::{EncoderChoice, SystemProgram};
use super::*;
use crate::sound::{AppAudio, AudioEncoders, EngineParts};

/// The default routing recording Track 1 in AAC, Track 2 in 24-bit FLAC
/// and Track 3 in 32-bit float PCM.
fn three_codecs() -> RoutingDocument {
    let mut document = default_document();
    document.routes.recording.truncate(3);
    for (index, codec) in [(1, AudioCodecChoice::Flac24), (2, AudioCodecChoice::PcmF32)] {
        let layout = document.tracks[index].layout;
        document.routes.recording[index].encoding = TrackEncoding {
            codec,
            bitrate_kbps: codec.default_bitrate_kbps(layout).unwrap(),
        };
    }
    document
}

/// The app's audio over `document`, on a backend without any device.
fn audio(document: RoutingDocument, clock: &Arc<dyn MediaClock>) -> Arc<AppAudio> {
    let routing = AudioRoutingService::open(
        Arc::new(InMemoryAudioRoutingRepository::with(AudioRoutingState {
            document,
            presets: Vec::new(),
            effect_presets: Vec::new(),
        })),
        Arc::new(JsonAudioPresetCodec),
    )
    .unwrap();
    Arc::new(AppAudio::start(
        EngineParts {
            config: AudioEngineConfig::default(),
            devices: Arc::new(FakeDeviceBackend::new()),
            realtime: Arc::new(NoRealtimeThreads),
            clock: Arc::clone(clock),
        },
        Some(Arc::new(routing)),
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: Some(BackendId::new("test.aac")),
        },
    ))
}

#[test]
fn a_container_is_refused_by_the_codec_of_the_routings_tracks() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let document = three_codecs();
    let ids: Vec<_> = document
        .routes
        .recording
        .iter()
        .map(|route| route.track)
        .collect();
    let sound = audio(document, &clock);
    let app = SystemProgram::new(
        EncoderChoice::Auto,
        Some(Arc::clone(&sound)),
        Arc::clone(&clock),
    );
    assert_eq!(
        ProgramSide::audio_codecs(&app, &RecordedTracks::All),
        [AudioCodec::Aac, AudioCodec::Flac, AudioCodec::Pcm]
    );
    let rig = rig(TestProgram {
        app: Some(app),
        ..TestProgram::new(&clock)
    });
    let scratch = Scratch::new("track-codecs");
    let refused = |tracks: RecordedTracks, container: RecordingContainer| {
        let path = scratch.0.join(format!("clip.{}", container.extension()));
        let choice = RecordingChoice {
            canvas: None,
            tracks,
        };
        rig.recorder
            .launch_selected(&path, container, None, &choice)
            .map(|_| ())
            .unwrap_err()
    };
    let mp4 = RecordingContainer::FragmentedMp4;
    // Each track kept alone is named by its own codec.
    for (track, container, sentence) in [
        (1, mp4, "MP4 cannot hold FLAC sound."),
        (2, mp4, "MP4 cannot hold PCM sound."),
        (1, RecordingContainer::WebM, "WebM cannot hold FLAC sound."),
        (0, RecordingContainer::WebM, "WebM cannot hold AAC sound."),
    ] {
        assert_eq!(
            refused(RecordedTracks::only([ids[track]]), container),
            LaunchError::Failed(sentence.into())
        );
    }
    assert_eq!(
        refused(RecordedTracks::All, mp4),
        LaunchError::Failed("MP4 cannot hold FLAC sound.".into())
    );
    assert_eq!(scratch.files(), Vec::<String>::new());
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 0);

    // The AAC track alone goes in MP4: the FLAC and PCM ones, left out,
    // do not stand in the way.
    let path = scratch.0.join("clip.mp4");
    let choice = RecordingChoice {
        canvas: None,
        tracks: RecordedTracks::only([ids[0]]),
    };
    let run = rig
        .recorder
        .launch_selected(&path, mp4, None, &choice)
        .expect("the kept track goes in MP4");
    let _ = run.stop();
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 1);
    sound.stop();
}
