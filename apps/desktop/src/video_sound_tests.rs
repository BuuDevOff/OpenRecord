//! The sound of a video through the app's own wiring (ADR-0333): the
//! previews of [`previews_on`](crate::previews_on), the
//! thread of [`scene_audio`] and the audio engine
//! of [`AppAudio`], over fake devices. The clip is written by ffmpeg into
//! a temporary folder; without ffmpeg on `PATH` the test says so and
//! skips.

use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio::NoRealtimeThreads;
use openrecord_application::ports::audio_engine::{MeterTarget, SoundProblem, SourceKey};
use openrecord_application::ports::program::PreviewStatus;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio_codecs::AudioCodecRegistry;
use openrecord_domain::audio_routing::InputKind;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{SourceKind, VideoFile};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_storage::JsonAudioPresetCodec;
use openrecord_ui::UiServices;

use crate::scene_audio;
use crate::sound::{AppAudio, AudioEncoders, EngineParts};

struct Folder(PathBuf);

impl Folder {
    /// One of its own for each `test`: they run at once.
    fn new(test: &str) -> Self {
        let name = format!("openrecord-app-video-sound-{test}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// Five seconds of black pictures, with a tone or without any sound.
    fn clip(&self, name: &str, tone: bool) -> Option<String> {
        let path = self.0.join(name);
        let mut command = Command::new("ffmpeg");
        command.args(["-hide_banner", "-nostdin", "-v", "error", "-y"]);
        command.args(["-f", "lavfi", "-i", "color=black:s=160x90:r=30:d=5"]);
        if tone {
            let sine = "aevalsrc=0.5*sin(2*PI*440*t):s=44100:d=5";
            command.args(["-f", "lavfi", "-i", sine, "-c:a", "aac"]);
        }
        command.args(["-c:v", "libx264", "-pix_fmt", "yuv420p"]);
        let written = command.arg(&path).status();
        if written.is_ok_and(|status| status.success()) {
            return Some(path.to_str().unwrap().to_owned());
        }
        eprintln!("SKIPPED: ffmpeg cannot write an H.264 and AAC MP4 here");
        None
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn video(file: &str, paused: bool) -> SourceKind {
    SourceKind::VideoFile(VideoFile {
        file: Some(file.to_owned()),
        paused,
        ..VideoFile::default()
    })
}

/// Wait until `done` holds: the machine may be slow, never wrong.
fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < deadline, "waited for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether the mixer's strip of `source` moved since the last look.
fn heard(audio: &AppAudio, routing: &AudioRoutingService, source: SourceId) -> bool {
    let document = routing.document();
    let input = document
        .inputs
        .iter()
        .find(|input| input.kind == InputKind::SceneSource(source));
    let Some(target) = input.map(|input| MeterTarget::Source(SourceKey(input.id.get()))) else {
        return false;
    };
    let mut readings = Vec::new();
    audio.meters().read(&mut readings);
    readings
        .iter()
        .filter(|reading| reading.target == target)
        .any(|reading| reading.peak_dbfs[0] > -30.0)
}

/// The services with the app's own previews, and the engine that plays the
/// scenes' sound over fake devices.
fn wired() -> (UiServices, Arc<AudioRoutingService>, AppAudio) {
    // As `main` wires them: one clock for the engine and the previews.
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let services = crate::previews_on(UiServices::in_memory(), &clock);
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(JsonAudioPresetCodec),
        )
        .unwrap(),
    );
    let audio = AppAudio::start(
        EngineParts {
            config: openrecord_audio::AudioEngineConfig::default(),
            devices: Arc::new(FakeDeviceBackend::new()),
            realtime: Arc::new(NoRealtimeThreads),
            clock,
        },
        Some(Arc::clone(&routing)),
        AudioEncoders {
            port: Arc::new(AudioCodecRegistry::new()),
            aac: None,
        },
    );
    let routing = scene_audio::follow_scenes(&services, routing);
    (services, routing, audio)
}

#[test]
fn a_video_shown_in_the_preview_is_heard_in_the_mixer() {
    let folder = Folder::new("preview");
    let (Some(tone), Some(silent)) = (
        folder.clip("tone.mp4", true),
        folder.clip("silent.mp4", false),
    ) else {
        return;
    };
    let (services, routing, audio) = wired();
    let scenes = &services.scenes.service;
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let (source, _) = scenes
        .add_source(scene, video(&tone, false), Some("Clip"))
        .unwrap();
    assert_eq!(services.preview.status(), PreviewStatus::Stopped);
    services.preview.start(160, 90);
    wait_for("the video's sound", || heard(&audio, &routing, source));
    assert_eq!(routing.scene_sound_troubles(), []);

    // Paused, the strip goes still.
    scenes
        .set_source_kind(source, video(&tone, true), None)
        .unwrap();
    wait_for("silence", || !heard(&audio, &routing, source));
    scenes
        .set_source_kind(source, video(&tone, false), None)
        .unwrap();
    wait_for("the sound again", || heard(&audio, &routing, source));

    // A video without sound: the reason the item's menu reads.
    scenes
        .set_source_kind(source, video(&silent, false), None)
        .unwrap();
    wait_for("why it is not heard", || {
        routing.scene_sound_troubles().iter().any(|(of, trouble)| {
            *of == source && trouble.path == silent && trouble.problem == SoundProblem::NoSound
        })
    });
    services.preview.stop();
    assert!(audio.stop());
}

/// A video only the Mobile canvas shows has its sound from the view of that
/// canvas, before anything is recorded or streamed (ADR-0419).
#[test]
fn a_video_only_the_mobile_canvas_shows_is_heard_from_its_view() {
    let folder = Folder::new("mobile");
    let Some(tone) = folder.clip("tone.mp4", true) else {
        return;
    };
    let (services, routing, audio) = wired();
    let scenes = &services.scenes.service;
    let scene = scenes.add_scene(Some("Main")).unwrap();
    scenes.set_active(scene).unwrap();
    let mobile = CanvasTarget::One(StudioCanvas::Mobile);
    let (source, _) = scenes
        .add_source_to(scene, mobile, video(&tone, false), Some("Clip"))
        .unwrap();
    let studio = &services.studio;
    let views = [&studio.mobile_preview, &studio.mobile_program];
    for (name, view) in ["the Preview's sound", "the Program's sound"]
        .into_iter()
        .zip(views)
    {
        let view = view.as_ref().expect("a view of the Mobile canvas");
        view.start(90, 160);
        wait_for(name, || heard(&audio, &routing, source));
        view.stop();
        wait_for("silence", || !heard(&audio, &routing, source));
    }
    // The PC canvas does not show it. What the engine still held of the
    // sound is let out first.
    services.preview.start(160, 90);
    std::thread::sleep(Duration::from_millis(500));
    heard(&audio, &routing, source);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!heard(&audio, &routing, source));
    services.preview.stop();
    assert!(audio.stop());
}
