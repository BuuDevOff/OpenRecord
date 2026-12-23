//! Audio file sources of the scenes, and the sound of their videos and
//! media playlists, played by the audio engine (ADR-0274, ADR-0304).
//!
//! An audio file source of a scene is heard through an input of the
//! routing of kind `InputKind::SceneSource`, linked to it by its source
//! identifier. [`AudioRoutingService::follow_scene_audio`] keeps the
//! routing in step with the scenes:
//!
//! - every audio file source, and every video or playlist with a file,
//!   gets such an input, named after the source
//!   and sent to the Master bus, once per session (an input the user then
//!   removes is not added back until the next start, or until another
//!   scene collection is opened);
//! - the engine learns the file of each linked input through the files of
//!   the plan (ADR-0173), and the input's source reads it under the file's
//!   pseudo-endpoint, with the input's trim and sync offset;
//! - the source is heard while the active scene places it, visible, and
//!   muted otherwise; a source that restarts when shown plays from the
//!   start of its file each time it becomes heard;
//! - a video or a playlist is heard as it is shown: its input reads the
//!   sound that follows the picture, from the scenes' [`SoundBoard`].
//!
//! Source identifiers are per collection (ADR-0129). After a switch
//! ([`AudioRoutingService::follow_scene_collection`]) an input is the one
//! of the new collection's source that has its number: it takes that
//! source's name, unless the user gave it one of their own.
//!
//! The routing document itself never holds the path: it stays with the
//! scene, where the user chose it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use openrecord_domain::audio_routing::limits::MAX_NAME_CHARS;
use openrecord_domain::audio_routing::{
    validate, Input, InputKind, NodeRef, RoutingCommand, RoutingDocument, TapPoint,
};
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::scene::{render_list, SceneCollection};
use openrecord_domain::source::SourceKind;
use tracing::warn;

use super::{send, AudioRoutingError, AudioRoutingService};
use crate::ports::audio::{AudioFlow, DeviceRef, EndpointSelector, StreamMode};
use crate::ports::audio_engine::{
    audio_file_endpoint, followed_sound_endpoint, AudioFileSource, FollowedSound, MixPlan,
    SoundTimeline, SourceKey, SourcePlan,
};
use crate::services::scene::sounds::SoundBoard;

/// What a source of the scenes plays.
#[derive(Clone)]
enum Played {
    /// A file from its start.
    File {
        /// Path of the file. Never logged.
        path: String,
        /// Whether the file starts again at its end.
        looping: bool,
    },
    /// The sound of what its picture shows.
    Followed(Arc<SoundTimeline>),
}

impl PartialEq for Played {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::File { path, looping },
                Self::File {
                    path: other,
                    looping: other_looping,
                },
            ) => path == other && looping == other_looping,
            (Self::Followed(timeline), Self::Followed(other)) => Arc::ptr_eq(timeline, other),
            _ => false,
        }
    }
}

impl std::fmt::Debug for Played {
    // The path is user data: left out.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::File { .. } => "File",
            Self::Followed(_) => "Followed",
        })
    }
}

/// One source with sound, as the routing plays it.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct SceneAudioFile {
    played: Played,
    /// Whether the scene on air places the source, so it is heard.
    heard: bool,
}

/// What the routing knows of the scenes' audio file sources.
#[derive(Debug, Default)]
pub(super) struct SceneFiles {
    /// The sources with a file, by source.
    files: BTreeMap<SourceId, SceneAudioFile>,
    /// The sources of the open collection an input was added for in this
    /// session, and the name each input was given.
    linked: BTreeMap<SourceId, String>,
    /// The same of the collections open before, by a source of which an
    /// input may still be named.
    former: BTreeMap<SourceId, String>,
    /// The scene service's `opened()` of the collection followed.
    opened: u64,
    /// Whether `files` are still those of the collection before.
    switched: bool,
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
    /// The sources with a file that got no input: the routing had no room
    /// for one more ([`AudioRoutingService::link`]). Nothing right after a
    /// switch, until the new collection is followed.
    pub(super) fn without_room(&self) -> Vec<SourceId> {
        if self.switched {
            return Vec::new();
        }
        let sources = self.files.keys().copied();
        sources
            .filter(|source| !self.linked.contains_key(source))
            .collect()
    }

    /// The files of the linked inputs of `document`, for the engine.
    pub(super) fn audio_files(&self, document: &RoutingDocument) -> Vec<AudioFileSource> {
        self.files
            .iter()
            .filter_map(|(source, file)| {
                let Played::File { path, looping } = &file.played else {
                    return None;
                };
                let key = linked_input(document, *source)?;
                Some(AudioFileSource::new(key, path.clone(), *looping))
            })
            .collect()
    }

    /// The sounds the linked inputs of `document` follow, for the engine.
    pub(super) fn followed_sounds(&self, document: &RoutingDocument) -> Vec<FollowedSound> {
        self.files
            .iter()
            .filter_map(|(source, file)| {
                let Played::Followed(timeline) = &file.played else {
                    return None;
                };
                Some(FollowedSound {
                    key: linked_input(document, *source)?,
                    timeline: Arc::clone(timeline),
                })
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
                    id: match &file.played {
                        Played::File { path, .. } => audio_file_endpoint(key, path),
                        Played::Followed(_) => followed_sound_endpoint(key),
                    },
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
    list.sources().collect()
}

impl AudioRoutingService {
    /// Say which collection the next
    /// [`follow_scene_audio`](Self::follow_scene_audio) is given, by the
    /// scene service's `opened()`: a source of another one is not the
    /// source that had its identifier.
    pub fn follow_scene_collection(&self, opened: u64) {
        let mut inner = self.lock();
        let files = &mut inner.scene_files;
        if files.opened != opened {
            files.opened = opened;
            files.switched = true;
            files.former.append(&mut files.linked);
        }
    }

    /// Bring the routing in step with the audio file sources, the videos
    /// and the playlists of `collection`, `active` being the scene on air
    /// and `sounds` what the pictures say they play: link a new source to an input of its own, hand the engine every file, hear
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
        sounds: &SoundBoard,
    ) -> Result<(), AudioRoutingError> {
        for source in collection.sources() {
            let has_sound = match &source.kind {
                SourceKind::AudioFile(_) => true,
                SourceKind::VideoFile(video) => video.file.is_some(),
                SourceKind::MediaPlaylist(playlist) => !playlist.files.is_empty(),
                _ => false,
            };
            if has_sound {
                self.link(source.id, &source.name)?;
            }
        }
        let shown = shown(collection, active);
        let files: BTreeMap<SourceId, SceneAudioFile> = collection
            .sources()
            .iter()
            .filter_map(|source| {
                let followed = || Played::Followed(sounds.timeline(source.id));
                let played = match &source.kind {
                    SourceKind::AudioFile(audio) => Played::File {
                        path: audio.file.clone()?,
                        looping: audio.looping,
                    },
                    SourceKind::VideoFile(video) if video.file.is_some() => followed(),
                    SourceKind::MediaPlaylist(playlist) if !playlist.files.is_empty() => followed(),
                    _ => return None,
                };
                let heard = shown.contains(&source.id);
                Some((source.id, SceneAudioFile { played, heard }))
            })
            .collect();
        let mut inner = self.lock();
        let switched = std::mem::take(&mut inner.scene_files.switched);
        if inner.scene_files.files == files && !switched {
            return Ok(());
        }
        let restarts: Vec<SourceId> = collection
            .sources()
            .iter()
            .filter(|source| {
                let SourceKind::AudioFile(audio) = &source.kind else {
                    // A video restarts its own sound.
                    return false;
                };
                let now = files.get(&source.id).is_some_and(|file| file.heard);
                let before = inner
                    .scene_files
                    .files
                    .get(&source.id)
                    .is_some_and(|file| file.heard);
                audio.restart_on_activate && now && (switched || !before)
            })
            .map(|source| source.id)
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
    /// bus, unless the draft has one or one was added in this session. One
    /// still named after another collection's source is renamed.
    ///
    /// An input the routing has no room for is not added: it would leave
    /// the draft invalid, and every later edit of the mixer pending. It
    /// is tried again when the scenes change.
    fn link(&self, source: SourceId, name: &str) -> Result<(), AudioRoutingError> {
        let name = input_name(name);
        let former = {
            let mut inner = self.lock();
            let files = &mut inner.scene_files;
            if files.linked.contains_key(&source) {
                return Ok(());
            }
            files.linked.insert(source, name.clone());
            files.former.remove(&source)
        };
        let mut full = false;
        self.edit_with(|draft| {
            let linked = InputKind::SceneSource(source);
            if let Some(input) = draft.inputs.iter().find(|input| input.kind == linked) {
                let renamed = former.as_ref() == Some(&input.name) && input.name != name;
                return renamed.then(|| {
                    RoutingCommand::UpdateInput(Box::new(Input {
                        name,
                        ..input.clone()
                    }))
                });
            }
            let add = draft.add_input_command(name, linked);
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
