//! Why the sound of the scenes' files is not heard (ADR-0333), for the
//! items that show them.

use openrecord_domain::audio_routing::InputKind;
use openrecord_domain::ids::SourceId;

use super::AudioRoutingService;
use crate::ports::audio_engine::{SoundTrouble, SourceKey};

impl AudioRoutingService {
    /// The sources of the scenes whose file the engine could not hear, and
    /// why: a video without sound, a format no decoder reads. A source is
    /// here once its file was tried, so once a scene on air showed it, and
    /// until a file of it is heard. Empty without an engine.
    #[must_use]
    pub fn scene_sound_troubles(&self) -> Vec<(SourceId, SoundTrouble)> {
        let (engine, linked) = {
            let inner = self.lock();
            let Some(engine) = inner.engine.clone() else {
                return Vec::new();
            };
            let inputs = inner.applied.document.inputs.iter();
            let linked: Vec<_> = inputs
                .filter_map(|input| match input.kind {
                    InputKind::SceneSource(source) => Some((source, SourceKey(input.id.get()))),
                    _ => None,
                })
                .collect();
            (engine, linked)
        };
        // The routing's lock is not held while the engine answers.
        linked
            .into_iter()
            .filter_map(|(source, key)| Some((source, engine.sound_trouble(key)?)))
            .collect()
    }

    /// The sources of the scenes with a file that is not heard because the
    /// mixer has no room for their input, on air or not. They get one once
    /// there is room and the scenes change. An input the user removed is
    /// not one of them.
    #[must_use]
    pub fn scene_sounds_without_room(&self) -> Vec<SourceId> {
        self.lock().scene_files.without_room()
    }
}

#[cfg(test)]
#[path = "scene_sound_tests.rs"]
mod tests;
