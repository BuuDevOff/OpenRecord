//! The scenes' audio files reach the routing from the app's wiring
//! (ADR-0274), with the routing kept in memory and no engine: nothing is
//! opened, no device and no file.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::audio_routing::InputKind;
use openrecord_domain::source::{AudioFile, SourceKind};
use openrecord_storage::JsonAudioPresetCodec;

use super::follow;

/// Wait until `done` holds, for at most ten seconds: the thread may be
/// slow on a loaded machine, never wrong.
fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "waited for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn an_audio_file_added_to_a_scene_gets_its_input_in_the_mixer() {
    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Main")).unwrap();
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(JsonAudioPresetCodec),
        )
        .unwrap(),
    );
    let routing = follow(&scenes, routing);
    let (source, _) = scenes
        .add_source(
            scene,
            SourceKind::AudioFile(AudioFile {
                file: Some("bed.wav".into()),
                ..AudioFile::default()
            }),
            Some("Music bed"),
        )
        .unwrap();
    wait_for("the linked input", || {
        routing
            .document()
            .inputs
            .iter()
            .any(|input| input.kind == InputKind::SceneSource(source) && input.name == "Music bed")
    });
}
