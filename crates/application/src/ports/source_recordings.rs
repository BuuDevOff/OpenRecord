//! The recordings of sources the user keeps (ADR-0465): what each records,
//! how and where, and the port that saves them.

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use openrecord_domain::naming::FileNameTemplate;
use openrecord_domain::scene::normalize_name;
use openrecord_domain::source_recording::{
    SourceRecordingId, SourceTarget, SourceVideo, MAX_SOURCE_RECORDINGS,
};
use openrecord_domain::stream::profile::StreamCodec;

use crate::errors::ApplicationError;
use crate::ports::encoding::VideoCodec;
use crate::ports::recorder::{RecordedTracks, RecordingContainer};
use crate::ports::scenes::CollectionKey;

/// The most folders remembered for the recovery scan besides those in use.
pub const MAX_PAST_FOLDERS: usize = 16;

/// One recording of a source, as the user set it up.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceRecording {
    /// Its identifier, never reused.
    pub id: SourceRecordingId,
    /// Its name: trimmed, 1 to 100 characters.
    pub name: String,
    /// What it shows.
    pub target: SourceTarget,
    /// The collection the target is of: identifiers are per collection
    /// (ADR-0129). `None` for a canvas, and for a collection of no library.
    pub collection: Option<CollectionKey>,
    /// How its picture is encoded.
    pub video: SourceVideo,
    /// What it is written in.
    pub container: RecordingContainer,
    /// The recorded tracks its files hold: every one, some, or none.
    pub tracks: RecordedTracks,
    /// Where it is written; the recordings folder when `None`.
    pub folder: Option<PathBuf>,
    /// What its files are named after.
    pub file_name: FileNameTemplate,
    /// The keys that start and stop it, in the syntax of the shortcuts.
    pub shortcut: Option<String>,
    /// Whether it starts and stops with the main recording.
    pub with_main: bool,
}

impl SourceRecording {
    /// A recording of `target` named `name`, as a new one is set up: 1920 ×
    /// 1080 at 60 pictures a second in H.264, in MP4, with every track, named
    /// after `name` and the time.
    #[must_use]
    pub fn new(
        id: SourceRecordingId,
        name: impl Into<String>,
        target: SourceTarget,
        collection: Option<CollectionKey>,
    ) -> Self {
        let name = name.into();
        Self {
            id,
            file_name: named_after(&name),
            name,
            target,
            collection,
            video: SourceVideo::default(),
            container: RecordingContainer::default(),
            tracks: RecordedTracks::All,
            folder: None,
            shortcut: None,
            with_main: false,
        }
    }

    /// Whether everything in it can be asked for, its container included.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        normalize_name(&self.name).is_ok_and(|name| name == self.name)
            && self.video.is_valid()
            && self.tracks.is_valid()
            && self.takes_its_codec()
            && self
                .folder
                .as_ref()
                .is_none_or(|folder| folder.is_absolute())
    }

    /// Whether its container holds its codec.
    #[must_use]
    pub fn takes_its_codec(&self) -> bool {
        self.container.check(self.codec(), &[]).is_ok()
    }

    /// The codec its picture is encoded in.
    #[must_use]
    pub const fn codec(&self) -> VideoCodec {
        match self.video.codec {
            StreamCodec::H264 => VideoCodec::H264,
            StreamCodec::Hevc => VideoCodec::Hevc,
            StreamCodec::Av1 => VideoCodec::Av1,
        }
    }

    /// Whether its files have no sound.
    #[must_use]
    pub fn is_silent(&self) -> bool {
        matches!(&self.tracks, RecordedTracks::Only(ids) if ids.is_empty())
    }
}

/// A pattern of `name` and the time. A character no file name holds is left
/// out, and a brace is written as text.
#[must_use]
pub fn named_after(name: &str) -> FileNameTemplate {
    let mut text = String::new();
    for ch in name.trim().chars().take(40) {
        match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => {}
            '{' => text.push_str("{{"),
            '}' => text.push_str("}}"),
            ch => text.push(ch),
        }
    }
    FileNameTemplate::parse(&format!("{} {{date}} {{time}}", text.trim())).unwrap_or_default()
}

/// Everything that is saved.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SavedSourceRecordings {
    /// The recordings, in the order they are listed.
    pub recordings: Vec<SourceRecording>,
    /// Folders recordings went to before, oldest first: one that a crash cut
    /// short may still be there.
    pub past_folders: Vec<PathBuf>,
}

impl SavedSourceRecordings {
    /// Whether every recording is valid, none has the identifier of another
    /// and there are not too many.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let ids = |at: usize| self.recordings[..at].iter().map(|kept| kept.id);
        self.recordings.len() <= MAX_SOURCE_RECORDINGS
            && self.past_folders.len() <= MAX_PAST_FOLDERS
            && self
                .recordings
                .iter()
                .enumerate()
                .all(|(at, recording)| recording.is_valid() && ids(at).all(|id| id != recording.id))
    }

    /// The folders of their own the recordings go or went to, each once.
    #[must_use]
    pub fn folders(&self) -> Vec<PathBuf> {
        let chosen = self
            .recordings
            .iter()
            .filter_map(|kept| kept.folder.as_ref());
        let mut folders: Vec<PathBuf> = Vec::new();
        for folder in chosen.chain(&self.past_folders) {
            if !folders.contains(folder) {
                folders.push(folder.clone());
            }
        }
        folders
    }

    /// Remember `folder`, letting the oldest go.
    pub fn remember(&mut self, folder: PathBuf) {
        self.past_folders.retain(|past| *past != folder);
        self.past_folders.push(folder);
        let extra = self.past_folders.len().saturating_sub(MAX_PAST_FOLDERS);
        self.past_folders.drain(..extra);
    }
}

/// Where the recordings of sources are kept. Calls may block on the disk.
pub trait SourceRecordingStore: Send + Sync {
    /// What is saved; nothing when nothing was.
    ///
    /// # Errors
    ///
    /// When it cannot be read.
    fn load(&self) -> Result<SavedSourceRecordings, ApplicationError>;

    /// Save `recordings` in place of what is there.
    ///
    /// # Errors
    ///
    /// When it cannot be written; what is there stays.
    fn save(&self, recordings: &SavedSourceRecordings) -> Result<(), ApplicationError>;
}

/// Recordings of sources kept for this run only.
#[derive(Debug, Default)]
pub struct InMemorySourceRecordings(Mutex<SavedSourceRecordings>);

impl SourceRecordingStore for InMemorySourceRecordings {
    fn load(&self) -> Result<SavedSourceRecordings, ApplicationError> {
        Ok(self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn save(&self, recordings: &SavedSourceRecordings) -> Result<(), ApplicationError> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = recordings.clone();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use openrecord_domain::ids::SourceId;

    use super::*;

    fn recording(id: u64) -> SourceRecording {
        let target = SourceTarget::Source(SourceId::from_raw(1));
        SourceRecording::new(SourceRecordingId::from_raw(id), "Camera", target, None)
    }

    #[test]
    fn a_new_recording_is_valid_and_named_after_its_source() {
        let new = recording(1);
        assert!(new.is_valid());
        assert_eq!(new.file_name.as_str(), "Camera {date} {time}");
        assert!(!new.is_silent());
    }

    #[test]
    fn a_name_no_file_can_have_still_gives_a_pattern() {
        assert_eq!(named_after("a/b: {c}?").as_str(), "ab {{c}} {date} {time}");
        assert_eq!(named_after("???").as_str(), "{date} {time}");
    }

    #[test]
    fn a_container_that_does_not_hold_the_codec_is_refused() {
        let webm = SourceRecording {
            container: RecordingContainer::WebM,
            ..recording(1)
        };
        assert!(!webm.is_valid());
    }

    #[test]
    fn two_recordings_never_have_one_identifier() {
        let mut saved = SavedSourceRecordings {
            recordings: vec![recording(1), recording(2)],
            past_folders: Vec::new(),
        };
        assert!(saved.is_valid());
        saved.recordings[1].id = saved.recordings[0].id;
        assert!(!saved.is_valid());
    }

    #[test]
    fn the_folders_used_are_kept_up_to_a_limit() {
        let mut saved = SavedSourceRecordings::default();
        for n in 0..MAX_PAST_FOLDERS + 3 {
            saved.remember(PathBuf::from(format!("folder-{n}")));
        }
        saved.remember(PathBuf::from("folder-5"));
        assert_eq!(saved.past_folders.len(), MAX_PAST_FOLDERS);
        assert_eq!(saved.folders()[0], PathBuf::from("folder-3"));
        assert_eq!(saved.folders().last(), Some(&PathBuf::from("folder-5")));
    }
}
