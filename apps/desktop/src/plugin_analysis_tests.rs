use std::sync::Mutex;
use std::time::{Duration, Instant};

use openrecord_application::ports::audio::NoRealtimeThreads;
use openrecord_application::ports::audio_engine::AudioEnginePort;
use openrecord_application::ports::sound_analysis::{AnalysisWanted, SoundHeard, SoundListener};
use openrecord_application::ports::sound_choices::SoundChoice;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::AudioEngineConfig;
use openrecord_audio_codecs::AudioCodecRegistry;
use openrecord_media_core::{MediaClock, SystemMediaClock};

use super::*;
use crate::sound::{AppAudio, AudioEncoders, EngineParts};

const PATIENCE: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
struct Kept(Mutex<Vec<SoundHeard>>);

impl SoundListener for Kept {
    fn heard(&self, heard: SoundHeard) -> bool {
        self.0.lock().unwrap().push(heard);
        true
    }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "{what} never came");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_plugin_that_listens_before_the_engine_runs_hears_it_and_keeps_nothing_alive() {
    // As a plugin started at launch does.
    let kept = Arc::new(Kept::default());
    let wanted = AnalysisWanted {
        sound: SoundChoice::Mix,
        bands: 4,
        wave: 0,
        per_second: 60,
    };
    let listener = Arc::clone(&kept) as Arc<dyn SoundListener>;
    let listening = shared().listen(wanted, listener).unwrap();

    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let audio = AppAudio::start(
        EngineParts {
            config: AudioEngineConfig::default(),
            devices: Arc::new(FakeDeviceBackend::new()),
            realtime: Arc::new(NoRealtimeThreads),
            clock: Arc::clone(&clock),
        },
        None,
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: None,
        },
    );
    let find = audio.analysed(clock);
    follow(audio.analysed(Arc::new(SystemMediaClock::new())));
    let engine = audio.engine(PATIENCE).unwrap();
    until("the tap", || engine.metrics().taps.len() == 1);
    // The devices are silent, which is told once.
    until("the silence", || kept.0.lock().unwrap().len() == 1);
    assert_eq!(kept.0.lock().unwrap()[0].bands, [0; 8]);
    drop(listening);
    until("the end", || engine.metrics().taps.is_empty());

    drop(engine);
    drop(audio);
    assert!(find().is_none(), "the engine is not kept");
}
