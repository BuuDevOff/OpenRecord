//! The audio file sources of the scenes, heard through the audio routing
//! (ADR-0274).
//!
//! A thread of its own waits for the scenes to change and then brings the
//! routing in step ([`AudioRoutingService::follow_scene_audio`]): a new
//! audio file source gets an input in the mixer, the engine plays every
//! chosen file, heard while the active scene places it. The thread only
//! waits at startup: it opens no device and no file; the engine reads the
//! files once it runs (ADR-0173).

use std::sync::Arc;

use futures::executor::block_on;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::scene::SceneService;
use tracing::warn;

/// Keep `routing` in step with the audio file sources of `scenes`, now
/// and after every change of the scenes, for as long as the process runs.
/// Returns `routing`, for the mixer.
pub(crate) fn follow(
    scenes: &Arc<SceneService>,
    routing: Arc<AudioRoutingService>,
) -> Arc<AudioRoutingService> {
    let mut changes = scenes.subscribe();
    let (scenes, followed) = (Arc::clone(scenes), Arc::clone(&routing));
    let spawned = std::thread::Builder::new()
        .name("openrecord-scene-audio".to_owned())
        .spawn(move || {
            sync(&scenes, &followed);
            while block_on(changes.changed()).is_some() {
                sync(&scenes, &followed);
            }
        });
    if let Err(error) = spawned {
        warn!(%error, "the audio files of the scenes are not heard in this session");
    }
    routing
}

/// Bring `routing` in step with `scenes` once.
fn sync(scenes: &SceneService, routing: &AudioRoutingService) {
    if let Err(error) = routing.follow_scene_audio(&scenes.snapshot(), scenes.active()) {
        warn!(%error, "the audio files of the scenes did not reach the routing");
    }
}

#[cfg(test)]
#[path = "scene_audio_tests.rs"]
mod tests;
