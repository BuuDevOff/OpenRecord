//! What a recording records (TASK.md 8.1f, ADR-0191): which canvas, the
//! PC canvas, the Mobile canvas or both as two files from one start, and
//! which of the routing's recorded audio tracks go into its files.
//!
//! [`RecordingSelection`] is what the Recording page of Settings saves in
//! the preferences. At every start the recorder turns it into the
//! canvases of the canvas set it records ([`recorded_canvases`]) and the
//! tracks a launcher keeps ([`RecordedTracks`]). A canvas the selection
//! names must be enabled on the Video page: a choice is never moved to
//! another canvas. A track the selection names that the routing no
//! longer records is left out; tracks the routing records later are left
//! out too, until they are chosen.
//!
//! [`check_tracks`] answers whether the chosen container takes the chosen
//! tracks' codecs, by the matrix of ADR-0070, so that the page says so
//! before a start would be refused.

use std::fmt;

use openrecord_domain::audio_routing::limits::MAX_TRACKS;
use openrecord_domain::audio_routing::RoutingDocument;
use openrecord_domain::canvas::{CanvasMode, CanvasSet};
use openrecord_domain::ids::{AudioTrackId, CanvasId};

use crate::ports::audio_engine::TapId;
use crate::ports::encoding::AudioCodec;
use crate::ports::muxing::{check_codecs, Codec, Incompatibility};
use crate::ports::recorder::RecordingContainer;
use crate::services::recording_audio::{port_codec, AudioRecordingPlan};

/// Which canvases a recording records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RecordedCanvases {
    /// The PC canvas, as recordings always were.
    #[default]
    Pc,
    /// The Mobile canvas.
    Mobile,
    /// Both, as two files from one start: the PC canvas's first.
    Both,
}

impl RecordedCanvases {
    /// Every choice, in the order the Recording page offers them.
    pub const ALL: [Self; 3] = [Self::Pc, Self::Mobile, Self::Both];

    /// The modes of the canvases recorded, in file order.
    #[must_use]
    pub const fn modes(self) -> &'static [CanvasMode] {
        match self {
            Self::Pc => &[CanvasMode::Pc],
            Self::Mobile => &[CanvasMode::Mobile],
            Self::Both => &[CanvasMode::Pc, CanvasMode::Mobile],
        }
    }

    /// The name the preferences file stores.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Pc => "pc",
            Self::Mobile => "mobile",
            Self::Both => "both",
        }
    }

    /// The choice stored as `name`, if it is one.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.as_str() == name)
    }
}

/// Which of the routing's recorded audio tracks go into a recording.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum RecordedTracks {
    /// Every track the routing records, as recordings always were.
    #[default]
    All,
    /// These tracks only, by identifier, in increasing order, each once;
    /// none records no sound.
    Only(Vec<AudioTrackId>),
}

impl RecordedTracks {
    /// The tracks of `ids`, in increasing order, each once.
    #[must_use]
    pub fn only(ids: impl IntoIterator<Item = AudioTrackId>) -> Self {
        let mut ids: Vec<AudioTrackId> = ids.into_iter().collect();
        ids.sort_unstable();
        ids.dedup();
        Self::Only(ids)
    }

    /// Whether every recorded track goes in.
    #[must_use]
    pub fn is_all(&self) -> bool {
        matches!(self, Self::All)
    }

    /// Whether track `id` goes in, if the routing records it.
    #[must_use]
    pub fn keeps(&self, id: AudioTrackId) -> bool {
        match self {
            Self::All => true,
            Self::Only(ids) => ids.binary_search(&id).is_ok(),
        }
    }

    /// Whether it may be kept: at most [`MAX_TRACKS`] identifiers, in
    /// increasing order, each once.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        match self {
            Self::All => true,
            Self::Only(ids) => {
                ids.len() <= MAX_TRACKS && ids.windows(2).all(|pair| pair[0] < pair[1])
            }
        }
    }

    /// The positions, among the recorded tracks whose engine taps are
    /// `taps` in file order, of the tracks that go in. A tap that is not
    /// a track's (a bus streamed as it is) never goes in a selection of
    /// [`Self::Only`].
    #[must_use]
    pub fn kept_positions(&self, taps: &[TapId]) -> Vec<usize> {
        taps.iter()
            .enumerate()
            .filter(|(_, tap)| match tap {
                TapId::Track(id) => self.keeps(*id),
                _ => self.is_all(),
            })
            .map(|(at, _)| at)
            .collect()
    }

    /// Leave out of `plan`, a recording's own plan whose tracks are all
    /// recorded, the tracks that do not go in. The default playback track
    /// stays the default when it is kept; otherwise the first kept track
    /// becomes it. Never used on a program's shared plan, whose tracks
    /// after the recorded ones are streamed.
    pub fn filter_plan(&self, plan: &mut AudioRecordingPlan) {
        if self.is_all() {
            return;
        }
        plan.tracks.retain(|track| match track.tap {
            TapId::Track(id) => self.keeps(id),
            _ => false,
        });
        if !plan.tracks.iter().any(|track| track.default) {
            if let Some(first) = plan.tracks.first_mut() {
                first.default = true;
            }
        }
    }
}

/// What the Recording page saves: the canvases and the tracks recorded.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct RecordingSelection {
    /// The canvases recorded.
    pub canvases: RecordedCanvases,
    /// The audio tracks recorded.
    pub tracks: RecordedTracks,
}

impl RecordingSelection {
    /// Whether it may be kept ([`RecordedTracks::is_valid`]).
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.tracks.is_valid()
    }
}

/// A canvas a recording records, as its file names say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCanvas {
    /// The canvas.
    pub id: CanvasId,
    /// Its name, which `{canvas}` puts in the file name.
    pub name: String,
    /// Its mode.
    pub mode: CanvasMode,
}

/// Why a selection cannot be recorded as it is, in one sentence for the
/// user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionProblem {
    /// No enabled canvas has the mode the selection records.
    CanvasOff(CanvasMode),
    /// The container does not take a chosen track's codec.
    Container(Incompatibility),
}

impl fmt::Display for SelectionProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CanvasOff(CanvasMode::Mobile) => f.write_str(
                "No Mobile canvas is on: turn one on in Settings > Video, or record another canvas.",
            ),
            Self::CanvasOff(_) => f.write_str(
                "No PC canvas is on: turn one on in Settings > Video, or record another canvas.",
            ),
            Self::Container(refused) => write!(
                f,
                "{} does not take {} sound: choose {}, another codec in Settings > Audio, \
                 or no track.",
                short_name(refused),
                refused.codec.name(),
                formats_for(refused.codec)
            ),
        }
    }
}

impl std::error::Error for SelectionProblem {}

/// The short name of the refusing container.
fn short_name(refused: &Incompatibility) -> &'static str {
    RecordingContainer::ending_in(refused.container)
        .map_or_else(|| refused.container.name(), RecordingContainer::short_name)
}

/// The formats that take sound in `codec`, as a sentence offers them.
fn formats_for(codec: Codec) -> &'static str {
    match codec {
        Codec::Audio(AudioCodec::Flac | AudioCodec::Pcm) => "MKV",
        Codec::Audio(AudioCodec::Opus) => "MP4, MKV or WebM",
        _ => "MP4 or MKV",
    }
}

/// The canvases of `set` that `choice` records, in file order: for each
/// mode, the first enabled canvas of that mode.
///
/// # Errors
///
/// [`SelectionProblem::CanvasOff`] for the first mode no enabled canvas
/// has.
pub fn recorded_canvases(
    set: &CanvasSet,
    choice: RecordedCanvases,
) -> Result<Vec<RecordedCanvas>, SelectionProblem> {
    choice
        .modes()
        .iter()
        .map(|&mode| {
            set.enabled()
                .find(|canvas| canvas.settings().mode == mode)
                .map(|canvas| RecordedCanvas {
                    id: canvas.id(),
                    name: canvas.name().to_owned(),
                    mode,
                })
                .ok_or(SelectionProblem::CanvasOff(mode))
        })
        .collect()
}

/// What a recording records when nothing was chosen: the first enabled
/// PC canvas, or, when none is enabled, the launcher's own picture with
/// no canvas name. Never fails, as recordings never did.
#[must_use]
pub fn default_canvases(set: &CanvasSet) -> Vec<RecordedCanvas> {
    recorded_canvases(set, RecordedCanvases::Pc).unwrap_or_default()
}

/// The codecs of the tracks of `document` that `tracks` keeps, in file
/// order: AAC, Opus, FLAC or PCM ([`port_codec`]). A codec this layer does not
/// know is left out: a start refuses such a routing before any container
/// is asked.
#[must_use]
pub fn kept_codecs(document: &RoutingDocument, tracks: &RecordedTracks) -> Vec<AudioCodec> {
    document
        .routes
        .recording
        .iter()
        .filter(|route| tracks.keeps(route.track))
        .filter_map(|route| port_codec(route.encoding.codec))
        .collect()
}

/// Whether `container` takes the tracks of `document` that `tracks`
/// keeps, in the file the recording ends in and in the one it is written
/// in, as [`RecordingContainer::check`] does. The video codec is the launcher's and is checked at the start.
///
/// # Errors
///
/// [`SelectionProblem::Container`] for the first codec refused.
pub fn check_tracks(
    container: RecordingContainer,
    document: &RoutingDocument,
    tracks: &RecordedTracks,
) -> Result<(), SelectionProblem> {
    let kept = kept_codecs(document, tracks);
    let codecs = || kept.iter().copied().map(Codec::Audio);
    check_codecs(container.journaled(), codecs())
        .and_then(|()| check_codecs(container.container(), codecs()))
        .map_err(SelectionProblem::Container)
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod tests;
