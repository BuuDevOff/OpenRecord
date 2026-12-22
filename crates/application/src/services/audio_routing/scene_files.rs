//! Audio file sources of the scenes, played by the audio engine
//! (ADR-0274).
//!
//! An audio file source of a scene is heard through an input of the
//! routing of kind `InputKind::SceneSource`, linked to it by its source
//! identifier. [`AudioRoutingService::follow_scene_audio`] keeps the
//! routing in step with the scenes:
//!
//! - every audio file source gets such an input, named after the source
//!   and sent to the Master bus, once per session (an input the user then
//!   removes is not added back until the next start);
//! - the engine learns the file of each linked input through the files of
//!   the plan (ADR-0173), and the input's source reads it under the file's
//!   pseudo-endpoint, with the input's trim and sync offset;
//! - the source is heard while the active scene places it, visible, and
//!   muted otherwise; a source that restarts when shown plays from the
//!   start of its file each time it becomes heard.
//!
//! The routing document itself never holds the path: it stays with the
//! scene, where the user chose it.

use std::collections::{BTreeMap, BTreeSet};

use openrecord_domain::audio_routing::limits::MAX_NAME_CHARS;
use openrecord_domain::audio_routing::{
    validate, InputKind, NodeRef, RoutingCommand, RoutingDocument, TapPoint,
};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::{render_list, SceneCollection};
use openrecord_domain::source::SourceKind;
use tracing::warn;

use super::{send, AudioRoutingError, AudioRoutingService};
use crate::ports::audio::{AudioFlow, DeviceRef, EndpointSelector, StreamMode};
use crate::ports::audio_engine::{
    audio_file_endpoint, AudioFileSource, MixPlan, SourceKey, SourcePlan,
};

/// One audio file source, as the routing plays it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SceneAudioFile {
    /// Path of the file. Never logged.
    path: String,
    /// Whether the file starts again at its end.
    looping: bool,
    /// Whether the active scene places the source, so it is heard.
    heard: bool,
}

/// What the routing knows of the scenes' audio file sources.
#[derive(Debug, Default)]
pub(super) struct SceneFiles {
    /// The sources with a file, by source.
    files: BTreeMap<SourceId, SceneAudioFile>,
    /// The sources an input was added for in this session.
    linked: BTreeSet<SourceId>,
}

/// The input of `document` linked to scene source `source`.
fn linked_input(document: &RoutingDocument, source: SourceId) -> Option<SourceKey> {
    document
        .inputs
        .iter()
        .find(|input| input.kind == InputKind::SceneSource(source))
        .map(|input| SourceKey(input.id.get()))
}

/// The name of the input of a source named `name`: a scene takes longer
/// names than the routing, so what does not fit is left out.
fn input_name(name: &str) -> String {
    let fitted: String = name.trim().chars().take(MAX_NAME_CHARS).collect();
    fitted.trim_end().to_owned()
}

impl SceneFiles {
    /// The files of the linked inputs of `document`, for the engine.
    pub(super) fn audio_files(&self, document: &RoutingDocument) -> Vec<AudioFileSource> {
        self.files
            .iter()
            .filter_map(|(source, file)| {
                let key = linked_input(document, *source)?;
                Some(AudioFileSource::new(key, file.path.clone(), file.looping))
            })
            .collect()
    }

    /// Add to `plan` a source for each linked input of `document` whose
    /// scene source has a file: muted while the source is not heard.
    pub(super) fn add_sources(&self, document: &RoutingDocument, plan: &mut MixPlan) {
        for input in &document.inputs {
            let InputKind::SceneSource(source) = input.kind else {
                continue;
            };
            let Some(file) = self.files.get(&source) else {
                continue;
            };
            let key = SourceKey(input.id.get());
            plan.sources.push(SourcePlan {
                key,
                label: input.name.clone(),
                endpoint: EndpointSelector::Device(DeviceRef {
                    flow: AudioFlow::Capture,
                    id: audio_file_endpoint(key, &file.path),
                    name_hint: None,
                }),
                mode: StreamMode::Capture,
                gain: input.trim,
                muted: !file.heard,
                sync_offset: std::time::Duration::from_millis(u64::from(input.sync_offset_ms)),
            });
        }
    }
}

/// The sources the program shows in `active`, visible, nested scenes and
/// groups included.
fn shown(collection: &SceneCollection, active: Option<SceneId>) -> BTreeSet<SourceId> {
    let Some(list) = active.and_then(|scene| {
        // Sizes do not matter here: unsized sources are listed too.
        render_list(collection, scene, Size::new(1920, 1080), &|_| None).ok()
    }) else {
        return BTreeSet::new();
    };
    list.layers
        .iter()
        .map(|layer| layer.source)
        .chain(list.unsized_sources.iter().copied())
        .collect()
}

impl AudioRoutingService {
    /// Bring the routing in step with the audio file sources of
    /// `collection`, `active` being the scene the program shows: link a
    /// new source to an input of its own, hand the engine every file, hear
    /// the sources `active` places and mute the others, and play from the
    /// start the sources that became heard and restart when shown. Cheap
    /// when nothing changed: call it on every change of the scenes.
    ///
    /// # Errors
    ///
    /// When the input of a new source cannot be added, or the engine
    /// refuses the plan.
    pub fn follow_scene_audio(
        &self,
        collection: &SceneCollection,
        active: Option<SceneId>,
    ) -> Result<(), AudioRoutingError> {
        let audio: Vec<_> = collection
            .sources()
            .iter()
            .filter_map(|source| match &source.kind {
                SourceKind::AudioFile(audio) => Some((source, audio)),
                _ => None,
            })
            .collect();
        for (source, _) in &audio {
            self.link(source.id, &source.name)?;
        }
        let shown = shown(collection, active);
        let files: BTreeMap<SourceId, SceneAudioFile> = audio
            .iter()
            .filter_map(|(source, audio)| {
                Some((
                    source.id,
                    SceneAudioFile {
                        path: audio.file.clone()?,
                        looping: audio.looping,
                        heard: shown.contains(&source.id),
                    },
                ))
            })
            .collect();
        let mut inner = self.lock();
        if inner.scene_files.files == files {
            return Ok(());
        }
        let restarts: Vec<SourceId> = audio
            .iter()
            .filter(|(source, audio)| {
                let now = files.get(&source.id).is_some_and(|file| file.heard);
                let before = inner
                    .scene_files
                    .files
                    .get(&source.id)
                    .is_some_and(|file| file.heard);
                audio.restart_on_activate && now && !before
            })
            .map(|(source, _)| source.id)
            .collect();
        inner.scene_files.files = files;
        let valid = super::applied(&inner);
        send(&inner, &valid)?;
        if let Some(engine) = &inner.engine {
            for source in restarts {
                if let Some(key) = linked_input(valid.document(), source) {
                    engine.restart_audio_file(key);
                }
            }
        }
        Ok(())
    }

    /// Add an input for `source`, named `name` and sent to the Master
    /// bus, unless the draft has one or one was added in this session.
    ///
    /// An input the routing has no room for is not added: it would leave
    /// the draft invalid, and every later edit of the mixer pending. It
    /// is tried again when the scenes change.
    fn link(&self, source: SourceId, name: &str) -> Result<(), AudioRoutingError> {
        if self.lock().scene_files.linked.contains(&source) {
            return Ok(());
        }
        self.lock().scene_files.linked.insert(source);
        let mut full = false;
        self.edit_with(|draft| {
            if linked_input(draft, source).is_some() {
                return None;
            }
            let add = draft.add_input_command(&input_name(name), InputKind::SceneSource(source));
            let master = draft.master().map(|bus| bus.id);
            let command = match (&add, master) {
                (RoutingCommand::AddInput { input, .. }, Some(master)) => {
                    let from = NodeRef::Input(input.id);
                    let connect =
                        draft.connect_command(from, NodeRef::Bus(master), TapPoint::PostFader);
                    RoutingCommand::Batch(vec![add, connect])
                }
                _ => add,
            };
            // A draft the user left invalid stays pending as it was.
            let mut with = draft.clone();
            full = validate(draft).is_ok()
                && (command.apply(&mut with).is_err() || validate(&with).is_err());
            (!full).then_some(command)
        })?;
        if full {
            self.lock().scene_files.linked.remove(&source);
            warn!("the audio routing has no room for a scene's audio file: it is not heard");
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "scene_files_tests.rs"]
mod tests;
