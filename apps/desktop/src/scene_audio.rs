//! The sound of the scenes, heard through the audio routing: their audio
//! files (ADR-0274), and their videos and media playlists (ADR-0304).
//!
//! A thread of its own waits for the scenes or the studio to change and
//! then brings the routing in step
//! ([`AudioRoutingService::follow_scene_audio`]): a new source with sound
//! gets an input in the mixer, heard while the scene on air places it.
//! In studio mode that is the PC Program, from the copy of the scenes it
//! is composed from (ADR-0273): what is prepared in the Preview is not
//! heard before the transition. The thread only waits at startup: it
//! opens no device and no file; the engine reads the files once it runs
//! (ADR-0173).

use std::sync::Arc;

use futures::executor::block_on;
use futures::future::{select, Either};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::studio::StudioCanvas;
use openrecord_ui::UiServices;
use tracing::warn;

/// [`follow`] the studio of `services`, or their scenes alone when they
/// have no studio.
pub(crate) fn follow_scenes(
    services: &UiServices,
    routing: Arc<AudioRoutingService>,
) -> Arc<AudioRoutingService> {
    let studio = services.studio.service.clone();
    let studio = studio
        .unwrap_or_else(|| Arc::new(StudioService::new(Arc::clone(&services.scenes.service))));
    follow(&studio, routing)
}

/// Keep `routing` in step with the sources with sound of the scenes of
/// `studio`, now and after every change of the scenes or of the Program,
/// for as long as the process runs. Returns `routing`, for the mixer.
fn follow(
    studio: &Arc<StudioService>,
    routing: Arc<AudioRoutingService>,
) -> Arc<AudioRoutingService> {
    let mut scenes = studio.scenes().subscribe();
    let mut program = studio.subscribe();
    let (studio, followed) = (Arc::clone(studio), Arc::clone(&routing));
    let spawned = std::thread::Builder::new()
        .name("openrecord-scene-audio".to_owned())
        .spawn(move || loop {
            sync(&studio, &followed);
            let changed = select(Box::pin(scenes.changed()), Box::pin(program.changed()));
            let gone = match block_on(changed) {
                Either::Left((event, _)) => event.is_none(),
                Either::Right((event, _)) => event.is_none(),
            };
            if gone {
                break;
            }
        });
    if let Err(error) = spawned {
        warn!(%error, "the sound of the scenes is not heard in this session");
    }
    routing
}

/// Bring `routing` in step with what `studio` has on air once.
fn sync(studio: &StudioService, routing: &AudioRoutingService) {
    let scenes = studio.scenes();
    studio.reconcile();
    let (collection, scene) = match studio.program_scenes(StudioCanvas::Pc) {
        Some(collection) => (collection, studio.program(StudioCanvas::Pc)),
        None => (scenes.snapshot(), scenes.active()),
    };
    if let Err(error) = routing.follow_scene_audio(&collection, scene, &scenes.sounds()) {
        warn!(%error, "the sound of the scenes did not reach the routing");
    }
}

#[cfg(test)]
#[path = "scene_audio_tests.rs"]
mod tests;
