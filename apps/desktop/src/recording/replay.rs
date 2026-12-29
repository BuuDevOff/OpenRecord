//! The replay buffer in the app (TASK.md 8.3, ADR-0121): the program
//! pipeline feeds it while a recording or a stream runs, and a save
//! writes what it holds to a new file in the recordings folder while
//! every output goes on.
//!
//! [`ReplaySaver::save`], in order:
//!
//! 1. takes what the buffer holds, a copy or, on the disk, the place of it
//!    (ADR-0404): nothing is saved while it holds nothing;
//! 2. checks that the container chosen for recordings (ADR-0123) takes
//!    the replay's codecs, and refuses by name when it does not;
//! 3. asks the recordings folder where files go and reads its free space,
//!    refusing when the clip would leave less than the headroom (by
//!    default the critical level of ADR-0063, so a save never brings a
//!    running recording to its low-space stop);
//! 4. writes `Replay <date> <time>` there, never replacing a file, and
//!    removes what it wrote when the muxer fails. With a space watch
//!    ([`ReplaySaver::with_space_watch`], ADR-0261) the save holds an
//!    emergency reserve of its own while it writes, read every 2 seconds
//!    off this thread: a read under the stop level or a write that finds
//!    the disk full gives the reserve back so the file finishes, and a
//!    save the full disk still stops says so ([`ReplaySaveError::Full`]).
//!
//! A replay has a recovery journal next to it, as a recording does
//! (ADR-0025), with its final record once the file is whole and synced: a
//! save cut short by a crash or a kill is listed as interrupted and can be
//! repaired, never shown as a finished replay, and one finished in place
//! as classic MP4 or MOV is known for a recording. While it is written the
//! file is listed in progress ([`ReplaySaver::with_outputs_in_use`]).
//!
//! [`ReplaySaver::save_clips`] saves each canvas the user has clips kept of
//! (ADR-0392), the Mobile one in a file whose name ends in `.mobile`.
//!
//! With [`ReplaySaver::with_games`] a clip takes the name of the game it
//! shows after its time (ADR-0389), and goes in a folder of that name when
//! the user asked for one per game.
//!
//! Blocking: call it from a background executor. Logs never carry the
//! folder or the file name.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::muxing::{
    Codec, Container, MuxError, MuxSink, MuxSummary, MuxingPort, SyncWrite, TrackConfig,
};
use openrecord_application::ports::preferences::{ClipLength, ClipPreferences, PreferencesStore};
use openrecord_application::ports::recorder::{LocalTime, RecordingContainer, RecordingFolder};
use openrecord_application::ports::recording_library::MOBILE_CLIP;
use openrecord_application::ports::recovery::RecoveryJournal;
use openrecord_application::ports::volume_space::{
    SpaceThresholds, VolumeSpaceError, VolumeSpaceProbe,
};
use openrecord_application::services::clip_canvases::{ClippedCanvases, NO_MOBILE_CANVAS};
use openrecord_application::services::clip_games::{file_words, GameWatch};
use openrecord_application::services::live::delay::clip::{ClipError, DelayClip};
use openrecord_application::services::multi_canvas::CanvasOutputs;
use openrecord_application::services::packet_store::hook::HookError;
use openrecord_application::services::packet_store::StoreError;
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_application::services::recorder_space::{is_full, OutputSpaceWatch, WatchedOutput};
use openrecord_application::services::replay_buffer::{
    ReplayBuffer, ReplayClip, ReplayError, ReplaySettings,
};
use openrecord_recovery::{
    create_journal_file, create_recording_file, journal_container, journal_path_for, JournalHeader,
    JournalWriter, RecordingFile,
};
use tracing::{error, info, warn};

use crate::recovery::{InUse, OutputsInUse};

/// Names tried per save: the stem, then `-2` up to this.
const MAX_NAMES: u32 = 99;

/// A saved replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedReplay {
    /// The file. For the user's screen, never for the logs.
    pub path: PathBuf,
    /// Length of the file in bytes.
    pub bytes: u64,
    /// Video time it holds.
    pub duration: Duration,
}

/// What one press saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedClips {
    /// The files, one per canvas; never empty.
    pub clips: Vec<SavedReplay>,
    /// Why a second canvas is not among them.
    pub missed: Option<ReplaySaveError>,
}

/// Why no replay was saved. Each sentence is for the user's screen and
/// holds no path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplaySaveError {
    /// No replay buffer is attached to the program.
    Off,
    /// The buffer holds nothing yet: no recording or stream has run since
    /// it started, or no keyframe came yet.
    Empty,
    /// The buffer is fed by this canvas, the program's, which nothing
    /// records or streams, while another one runs.
    OtherCanvas(String),
    /// The container chosen for recordings does not take a codec of the
    /// replay, such as `WebM cannot hold H.264 video.`
    Container(String),
    /// The recordings folder cannot take files; the reason is the
    /// folder's own sentence.
    Folder(String),
    /// Free space could not be read.
    Space(VolumeSpaceError),
    /// The clip and the headroom do not fit.
    NotEnoughSpace {
        /// Bytes free on the volume.
        available: u64,
        /// Bytes the clip and the headroom need together.
        needed: u64,
    },
    /// Every name for this second is taken.
    Names,
    /// The disk filled up while the replay was written, even with the
    /// reserve given back; nothing is left on disk.
    Full,
    /// The choices about clips could not be read.
    Choices,
    /// Clips are kept of the Mobile canvas only, which is off.
    NoMobile,
    /// One canvas was saved and this one was not.
    OtherSaved(Box<ReplaySaveError>),
    /// The file could not be created or written.
    Write,
}

impl std::fmt::Display for ReplaySaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Off => f.write_str("The replay buffer is off."),
            Self::Empty => {
                f.write_str("The replay buffer holds nothing yet: record, go live or keep clips ready first.")
            }
            Self::OtherCanvas(name) => write!(
                f,
                "The replay buffer keeps the {name} canvas only: record or stream that canvas first."
            ),
            Self::Container(sentence) | Self::Folder(sentence) => f.write_str(sentence),
            Self::Space(error) => write!(f, "{error}"),
            Self::NotEnoughSpace { .. } => {
                f.write_str("There is not enough free disk space for the replay.")
            }
            Self::Names => f.write_str("Too many replays have the same name."),
            Self::Full => f.write_str(
                "The disk filled up while the replay was saved, so it was not kept: free some space and save again.",
            ),
            Self::NoMobile => f.write_str(NO_MOBILE_CANVAS),
            Self::OtherSaved(reason) => {
                write!(f, "Only one of the two canvases was saved. {reason}")
            }
            Self::Choices => f.write_str("The clip settings could not be read."),
            Self::Write => f.write_str("The replay could not be written."),
        }
    }
}

impl std::error::Error for ReplaySaveError {}

/// A replay buffer with the defaults of ADR-0121 (15 s in at most
/// 64 MiB), for the program to feed until the saved settings are read.
#[must_use]
pub fn replay_buffer() -> Arc<ReplayBuffer> {
    Arc::new(ReplayBuffer::new(ReplaySettings::default()))
}

/// The replay settings `preferences` keep, or the defaults when none are
/// kept, they are out of bounds or they cannot be read.
#[must_use]
pub fn replay_settings(preferences: &dyn PreferencesStore) -> ReplaySettings {
    let kept = match preferences.replay_preferences() {
        Ok(Some(kept)) => kept.settings().unwrap_or_else(|| {
            warn!("the saved replay settings are out of bounds; using the defaults");
            ReplaySettings::default()
        }),
        Ok(None) => ReplaySettings::default(),
        Err(error) => {
            warn!(%error, "the replay settings could not be read; using the defaults");
            ReplaySettings::default()
        }
    };
    kept.where_kept(preferences)
}

/// Saves what the program's replay buffer holds.
pub struct ReplaySaver {
    outputs: Arc<ProgramOutputs>,
    folder: Arc<dyn RecordingFolder>,
    space: Arc<dyn VolumeSpaceProbe>,
    muxing: Arc<dyn MuxingPort>,
    headroom: u64,
    /// Watches free space while a save writes.
    watch: Option<Arc<OutputSpaceWatch>>,
    /// Lists the replay while it is written.
    in_use: Arc<OutputsInUse>,
    /// Where the choices about clips are read at each save.
    preferences: Option<Arc<dyn PreferencesStore>>,
    /// The game a clip shows, for its name.
    games: Option<Arc<GameWatch>>,
    /// The canvases beside the program, which feed no replay.
    canvases: Option<Arc<dyn CanvasOutputs>>,
    /// Tests: the volume the replay's file is written on.
    #[cfg(test)]
    volume: Option<Box<dyn Fn(MuxSink) -> MuxSink + Send + Sync>>,
}

impl std::fmt::Debug for ReplaySaver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplaySaver")
            .field("headroom", &self.headroom)
            .finish_non_exhaustive()
    }
}

impl ReplaySaver {
    /// Save the replay of `outputs` into `folder`'s directory, written
    /// by `muxing` once `space` says it fits with the default headroom
    /// ([`SpaceThresholds::DEFAULT`]'s critical floor).
    #[must_use]
    pub fn new(
        outputs: Arc<ProgramOutputs>,
        folder: Arc<dyn RecordingFolder>,
        space: Arc<dyn VolumeSpaceProbe>,
        muxing: Arc<dyn MuxingPort>,
    ) -> Self {
        Self {
            outputs,
            folder,
            space,
            muxing,
            headroom: SpaceThresholds::DEFAULT.critical_floor,
            watch: None,
            in_use: Arc::default(),
            preferences: None,
            games: None,
            canvases: None,
            #[cfg(test)]
            volume: None,
        }
    }

    /// Hold an emergency reserve of its own while each save writes, read
    /// free space with `watch` meanwhile and give the reserve back so the
    /// file finishes when space runs out (ADR-0261).
    #[must_use]
    pub fn with_space_watch(mut self, watch: Arc<OutputSpaceWatch>) -> Self {
        self.watch = Some(watch);
        self
    }

    /// List each replay in `outputs` while it is written, so that no scan
    /// reads, repairs or removes it meanwhile.
    #[must_use]
    pub fn with_outputs_in_use(mut self, outputs: Arc<OutputsInUse>) -> Self {
        self.in_use = outputs;
        self
    }

    /// Read the tracks and the lengths of clips in `preferences` at each
    /// save, so a choice applies to what the buffer already holds.
    #[must_use]
    pub fn with_clip_choices(mut self, preferences: Arc<dyn PreferencesStore>) -> Self {
        self.preferences = Some(preferences);
        self
    }

    /// Name each clip after the game `games` saw in it.
    #[must_use]
    pub fn with_games(mut self, games: Option<Arc<GameWatch>>) -> Self {
        self.games = games;
        self
    }

    /// The choices about clips. When they cannot be read, no clip is
    /// saved: it could hold a track the user left out.
    fn clip_choices(&self) -> Result<ClipPreferences, ReplaySaveError> {
        let Some(preferences) = &self.preferences else {
            return Ok(ClipPreferences::default());
        };
        preferences.clip_preferences().map_err(|error| {
            warn!(%error, "the choices about clips could not be read");
            ReplaySaveError::Choices
        })
    }

    /// Say which canvas the replay keeps when only one of `canvases`
    /// beside it records or streams.
    #[must_use]
    pub fn with_canvases(mut self, canvases: Option<Arc<dyn CanvasOutputs>>) -> Self {
        self.canvases = canvases;
        self
    }

    /// Why the buffer holds nothing.
    fn nothing_held(&self) -> ReplaySaveError {
        let Some(canvases) = &self.canvases else {
            return ReplaySaveError::Empty;
        };
        let runs = |outputs: &ProgramOutputs| outputs.is_recording() || outputs.is_streaming();
        if runs(&self.outputs) || !canvases.beside().iter().any(|beside| runs(beside)) {
            return ReplaySaveError::Empty;
        }
        canvases
            .primary()
            .and_then(|id| Some(canvases.canvas_set()?.get(id)?.name().to_owned()))
            .map_or(ReplaySaveError::Empty, ReplaySaveError::OtherCanvas)
    }

    /// Tests: write each replay's file on `volume`.
    #[cfg(test)]
    #[must_use]
    pub fn with_volume(mut self, volume: Box<dyn Fn(MuxSink) -> MuxSink + Send + Sync>) -> Self {
        self.volume = Some(volume);
        self
    }

    /// Give the program's replay buffer the settings `preferences` keep
    /// (see [`replay_settings`]). The buffer keeps what it holds within
    /// them; call it again after the settings change.
    pub fn apply_settings(&self, preferences: &dyn PreferencesStore) {
        if let Some(replay) = self.outputs.replay() {
            let settings = replay_settings(preferences);
            replay.set_settings(settings);
            info!(
                seconds = settings.seconds(),
                max_bytes = settings.max_bytes(),
                "replay buffer settings"
            );
        }
    }

    /// Keep at least `bytes` free after a save, rather than the default.
    #[must_use]
    pub fn with_headroom(mut self, bytes: u64) -> Self {
        self.headroom = bytes;
        self
    }

    /// Save what the replay buffer holds now. See the module
    /// documentation for the order of the checks.
    ///
    /// # Errors
    ///
    /// Why nothing was saved; nothing is left on disk then.
    pub fn save(&self) -> Result<SavedReplay, ReplaySaveError> {
        self.save_length(ClipLength::Whole)
    }

    /// [`Self::save`], with only the last seconds `length` asks for, from
    /// the keyframe at or before them, and the audio tracks chosen for
    /// clips.
    ///
    /// # Errors
    ///
    /// As [`Self::save`].
    pub fn save_length(&self, length: ClipLength) -> Result<SavedReplay, ReplaySaveError> {
        let choices = self.clip_choices();
        // Why nothing is held comes before choices that cannot be read.
        let last = choices.as_ref().ok().and_then(|it| last_of(it, length));
        let held = self.held_by_program(last)?;
        self.write_clip(held, &choices?, None)
    }

    /// Save each canvas the user has clips kept of, as [`Self::save_length`]
    /// does. A canvas that holds nothing is left out when another holds
    /// something.
    ///
    /// # Errors
    ///
    /// Why nothing was saved; nothing is left on disk then.
    pub fn save_clips(&self, length: ClipLength) -> Result<SavedClips, ReplaySaveError> {
        let choices = self.clip_choices()?;
        let clipped = ClippedCanvases::of(choices.canvases, self.canvases.as_ref());
        if !clipped.program && clipped.no_mobile {
            return Err(ReplaySaveError::NoMobile);
        }
        let last = last_of(&choices, length);
        // Both are taken before either is written: the same moment.
        let mut held = Vec::new();
        if clipped.program {
            held.push((self.held_by_program(last), None));
        }
        if let Some(mobile) = &clipped.mobile {
            let empty = || ReplaySaveError::Empty;
            held.push((Self::held_by(mobile, last, empty), Some(MOBILE_CLIP)));
        }
        let mut clips = Vec::new();
        let mut missed = None;
        for (held, tag) in held {
            match held.and_then(|held| self.write_clip(held, &choices, tag)) {
                Ok(saved) => clips.push(saved),
                // The first canvas, or a precise reason, is what is told.
                Err(error) if missed.is_none() || missed == Some(ReplaySaveError::Empty) => {
                    missed = Some(error);
                }
                Err(_) => {}
            }
        }
        let nothing_there = |error: &ReplaySaveError| {
            matches!(
                error,
                ReplaySaveError::Empty | ReplaySaveError::OtherCanvas(_)
            )
        };
        match missed {
            Some(error) if clips.is_empty() => Err(error),
            missed => Ok(SavedClips {
                clips,
                missed: missed
                    .filter(|error| !nothing_there(error))
                    .map(|error| ReplaySaveError::OtherSaved(Box::new(error))),
            }),
        }
    }

    fn held_by_program(&self, last: Option<Duration>) -> Result<ReplayClip, ReplaySaveError> {
        Self::held_by(&self.outputs, last, || self.nothing_held())
    }

    /// What the buffer of `outputs` holds now, or the `last` of it; `empty`
    /// says why it holds nothing.
    fn held_by(
        outputs: &ProgramOutputs,
        last: Option<Duration>,
        empty: impl FnOnce() -> ReplaySaveError,
    ) -> Result<ReplayClip, ReplaySaveError> {
        let replay = outputs.replay().ok_or(ReplaySaveError::Off)?;
        replay.take_last(last).map_err(|error| match error {
            ReplayError::Empty => empty(),
            other => {
                if matches!(
                    other,
                    ReplayError::Mux(MuxError::Io(_))
                        | ReplayError::Store(StoreError::Medium(_))
                        | ReplayError::Shared(HookError::Medium(_))
                ) {
                    warn!(error = %other, "the disk refused the replay");
                } else {
                    error!(error = %other, "the replay could not be taken");
                }
                ReplaySaveError::Write
            }
        })
    }

    /// Write `held` with the audio tracks of `choices`, and `tag` at the end
    /// of its name.
    fn write_clip(
        &self,
        held: ReplayClip,
        choices: &ClipPreferences,
        tag: Option<&'static str>,
    ) -> Result<SavedReplay, ReplaySaveError> {
        let clip = held.keeping(&choices.tracks);
        let container = self.folder.recording_container();
        check_container(container, clip.tracks())?;
        let named = Named {
            stem: replay_stem(self.folder.local_time()),
            game: self
                .games
                .as_ref()
                .and_then(|games| games.game_within(clip.duration()))
                .and_then(|game| file_words(&game)),
            own_folder: choices.game_folders,
            tag,
        };
        self.write_new(&named, container, clip.estimate(), |sink| {
            clip.write(self.muxing.as_ref(), container.container(), sink)
                .map_err(|error| Unwritten {
                    full: matches!(
                        &error,
                        ReplayError::Mux(MuxError::Io(error)) if is_full(error)
                    ),
                    error: error.to_string(),
                })
        })
    }

    /// Save `clip`, content the viewers of a delayed stream did not see
    /// (ADR-0300), as [`Self::save`] saves a replay: `Delayed <date>
    /// <time>` in the recordings folder, in the container chosen for
    /// recordings, or in MP4 when that one does not take the stream's
    /// codecs. Reads the clip as it writes it.
    ///
    /// # Errors
    ///
    /// Why nothing was saved; nothing is left on disk then.
    pub fn save_delayed(&self, clip: DelayClip) -> Result<SavedReplay, ReplaySaveError> {
        let chosen = self.folder.recording_container();
        let container = if check_container(chosen, clip.tracks()).is_ok() {
            chosen
        } else {
            // Nobody is there to choose another: the content would be lost.
            check_container(RecordingContainer::FragmentedMp4, clip.tracks())?;
            RecordingContainer::FragmentedMp4
        };
        let named = Named {
            stem: delayed_stem(self.folder.local_time()),
            game: None,
            own_folder: false,
            tag: None,
        };
        self.write_new(&named, container, clip.estimate(), |sink| {
            clip.write(self.muxing.as_ref(), container.container(), sink)
                .map_err(|error| Unwritten {
                    full: matches!(
                        &error,
                        ClipError::Mux(MuxError::Io(error)) if is_full(error)
                    ),
                    error: error.to_string(),
                })
        })
    }

    /// A new file `named` in the recordings folder as `container`, written
    /// by `write`, about `estimate` bytes long: steps 3 and 4 of the
    /// module documentation.
    fn write_new(
        &self,
        named: &Named,
        container: RecordingContainer,
        estimate: u64,
        write: impl FnOnce(MuxSink) -> Result<(MuxSummary, Duration), Unwritten>,
    ) -> Result<SavedReplay, ReplaySaveError> {
        let directory = self.folder.directory().map_err(ReplaySaveError::Folder)?;
        let available = self
            .space
            .space(&directory)
            .map_err(ReplaySaveError::Space)?
            .available;
        let needed = estimate.saturating_add(self.headroom);
        if available < needed {
            warn!(available, needed, "replay refused: not enough free space");
            return Err(ReplaySaveError::NotEnoughSpace { available, needed });
        }
        let directory = named.folder_in(directory);
        let NewReplay {
            path,
            file,
            journal,
            _in_use,
        } = create_new(&directory, named, container, &self.in_use)?;
        let synced = file.sync_handle();
        let watched = self
            .watch
            .as_ref()
            .map(|watch| watch.finish(&directory, estimate));
        let sink: MuxSink = Box::new(file);
        #[cfg(test)]
        let sink = match &self.volume {
            Some(volume) => volume(sink),
            None => sink,
        };
        let sink = match &watched {
            Some(watched) => watched.valve().back_sink(sink),
            None => sink,
        };
        let written = write(sink);
        let synced = written.is_ok()
            && synced.is_ok_and(|file| file.is_some_and(|mut file| file.sync_data().is_ok()));
        let (summary, duration) = match written {
            Ok(written) if synced => written,
            written => {
                let full = matches!(&written, Err(unwritten) if unwritten.full);
                if let Err(unwritten) = written {
                    warn!(error = %unwritten.error, "the replay could not be written");
                } else {
                    warn!("the replay could not be synced");
                }
                drop(journal);
                remove(&path);
                let ran_out = watched
                    .map(WatchedOutput::finish)
                    .is_some_and(|end| end.ran_out);
                return Err(if full || ran_out {
                    ReplaySaveError::Full
                } else {
                    ReplaySaveError::Write
                });
            }
        };
        if watched
            .map(WatchedOutput::finish)
            .is_some_and(|end| end.ran_out)
        {
            warn!("the replay was finished in the room of its emergency reserve");
        }
        // A replay saved as classic MP4 or MOV is written as fragmented MP4
        // and finished in place (ADR-0264), once its journal says it is
        // whole; a finish that fails leaves it fragmented, which players
        // read too. One that stays fragmented gets its length (ADR-0433).
        // The journal of a replay finished as chosen has nothing left to
        // say, and goes (ADR-0423).
        if record_end(&path, journal, &summary) {
            let finished =
                super::finish::Ending::of(container).is_none_or(|ending| ending.apply(&path));
            if finished {
                super::finish::remove_journal(&path);
            }
        }
        let bytes = fs::metadata(&path).map_or(summary.bytes_written, |meta| meta.len());
        info!(
            container = container.short_name(),
            bytes,
            duration_ms = duration.as_millis(),
            "replay saved"
        );
        Ok(SavedReplay {
            path,
            bytes,
            duration,
        })
    }
}

/// Refuse a container that does not take the replay's codecs, by name.
fn check_container(
    container: RecordingContainer,
    tracks: &[TrackConfig],
) -> Result<(), ReplaySaveError> {
    let mut video = None;
    let mut audio = Vec::new();
    for track in tracks {
        match track {
            TrackConfig::Video(track) => video = Some(track.codec),
            TrackConfig::Audio(track) => audio.push(track.codec),
        }
    }
    let Some(video) = video else {
        warn!("the replay has no video track");
        return Err(ReplaySaveError::Write);
    };
    container.check(video, &audio).map_err(|refused| {
        error!(%refused, "the recording container does not take the replay's codecs");
        let what = match refused.codec {
            Codec::Video(_) => "video",
            Codec::Audio(_) => "sound",
        };
        ReplaySaveError::Container(format!(
            "{} cannot hold {} {what}.",
            container.short_name(),
            refused.codec
        ))
    })
}

/// Why a clip was not written.
struct Unwritten {
    /// The disk is full.
    full: bool,
    /// The muxer's or the store's words, for the logs.
    error: String,
}

/// How much of what is held `length` asks for by `choices`; `None` for all.
fn last_of(choices: &ClipPreferences, length: ClipLength) -> Option<Duration> {
    let seconds = choices.seconds(length)?;
    Some(Duration::from_secs(u64::from(seconds)))
}

/// `Delayed 2026-12-22 14-03-05`, as [`replay_stem`].
#[must_use]
pub fn delayed_stem(time: LocalTime) -> String {
    replay_stem(time).replacen("Replay", "Delayed", 1)
}

/// `Replay 2026-12-22 14-03-05`: sorts by time, and holds no character a
/// file system refuses.
#[must_use]
pub fn replay_stem(time: LocalTime) -> String {
    format!(
        "Replay {:04}-{:02}-{:02} {:02}-{:02}-{:02}",
        time.year, time.month, time.day, time.hour, time.minute, time.second
    )
}

/// How a new file is named.
struct Named {
    /// What it is and when, as [`replay_stem`].
    stem: String,
    /// The game it shows, as file names take it.
    game: Option<String>,
    /// Whether it goes in the folder of its game.
    own_folder: bool,
    /// What its name ends in, before its extension.
    tag: Option<&'static str>,
}

impl Named {
    /// The name tried at `attempt`, from 1. The number comes before the
    /// game: a game may end in one.
    fn file(&self, attempt: u32, extension: &str) -> String {
        use std::fmt::Write as _;

        let mut name = self.stem.clone();
        if attempt > 1 {
            let _ = write!(name, "-{attempt}");
        }
        if let Some(game) = &self.game {
            let _ = write!(name, " {game}");
        }
        name.push_str(self.tag.unwrap_or_default());
        let _ = write!(name, ".{extension}");
        name
    }

    /// Where it goes in `directory`, made when it is missing. A folder
    /// that cannot be made costs no clip: it goes in `directory`.
    fn folder_in(&self, directory: PathBuf) -> PathBuf {
        let Some(game) = self.game.as_ref().filter(|_| self.own_folder) else {
            return directory;
        };
        let own = directory.join(game);
        match fs::create_dir_all(&own) {
            Ok(()) => own,
            Err(error) => {
                warn!(kind = ?error.kind(), "the folder of a game could not be made");
                directory
            }
        }
    }
}

/// A replay about to be written.
struct NewReplay {
    path: PathBuf,
    file: RecordingFile,
    journal: JournalWriter<File>,
    /// Lists the file while it is written.
    _in_use: InUse,
}

/// A new file `named` in `directory` and its journal, with `-2` up to
/// `-99` after its time when there is one already: an existing file is never opened, and a
/// journal left alone keeps its name taken.
fn create_new(
    directory: &Path,
    named: &Named,
    container: RecordingContainer,
    outputs: &Arc<OutputsInUse>,
) -> Result<NewReplay, ReplaySaveError> {
    let extension = container.extension();
    for attempt in 1..=MAX_NAMES {
        let media = named.file(attempt, extension);
        let path = directory.join(&media);
        if path.exists() || journal_path_for(&path).exists() {
            continue;
        }
        let in_use = outputs.begin(&path);
        match create_files(&path, media, container.journaled()) {
            Ok((file, journal)) => {
                return Ok(NewReplay {
                    path,
                    file,
                    journal,
                    _in_use: in_use,
                })
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                warn!(kind = ?error.kind(), "the replay file could not be created");
                return Err(if is_full(&error) {
                    ReplaySaveError::Full
                } else {
                    ReplaySaveError::Write
                });
            }
        }
    }
    Err(ReplaySaveError::Names)
}

/// The replay's file at `path`, named `media`, and its journal naming
/// `container`; neither is left when one cannot be made.
fn create_files(
    path: &Path,
    media: String,
    container: Container,
) -> io::Result<(RecordingFile, JournalWriter<File>)> {
    let file = create_recording_file(path)?;
    let header = JournalHeader {
        session: 0,
        media,
        container: journal_container(container).into(),
    };
    match create_journal_file(path, &header) {
        Ok(journal) => Ok((file, journal)),
        Err(error) => {
            drop(file);
            if error.kind() == io::ErrorKind::AlreadyExists {
                // Someone else's journal: only the new, empty file goes.
                remove_file(path);
            } else {
                remove(path);
            }
            Err(error)
        }
    }
}

/// Write the final record of the replay at `path`, whole and synced with
/// `summary`, in its journal. When it cannot be, the journal goes: left
/// without its end it would say the replay was cut. Returns whether the
/// journal says the replay is whole.
fn record_end(path: &Path, mut journal: JournalWriter<File>, summary: &MuxSummary) -> bool {
    let recorded = journal.finalize(summary, true);
    drop(journal);
    if let Err(error) = &recorded {
        warn!(kind = ?error.kind(), "the end of a replay could not be journaled");
        remove_file(&journal_path_for(path));
    }
    recorded.is_ok()
}

/// Remove a replay that was not written whole, with its journal.
fn remove(path: &Path) {
    remove_file(path);
    remove_file(&journal_path_for(path));
}

/// Remove one file of a replay; one already gone is fine.
fn remove_file(path: &Path) {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            warn!(kind = ?error.kind(), "a file of a replay could not be removed");
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::sync::Mutex;

    use openrecord_application::ports::encoding::{
        AudioCodec, EncodedPacket, PacketFraming, VideoCodec,
    };
    use openrecord_application::ports::muxing::{
        AudioTrackConfig, Checkpoint, Container, ContainerWriter, MuxError, MuxSink, MuxSummary,
        TrackIndex, VideoTrackConfig,
    };
    use openrecord_application::ports::recording_library::{LibraryState, RecordingLibrary};
    use openrecord_application::ports::startup_recovery::ActiveOutputs;
    use openrecord_application::ports::volume_space::VolumeSpace;
    use openrecord_application::services::live::delay::clip::{ClipEnd, ClipSpan};
    use openrecord_application::services::packet_store::{
        MemoryMedium, PacketStore, StoreSettings,
    };
    use openrecord_application::services::program_output::{
        ProgramLauncher, ProgramPipeline, ProgramRate,
    };
    use openrecord_application::stand_ins::InMemoryVolumeSpace;
    use openrecord_domain::stream::delay::StreamDelay;
    use openrecord_media_core::{ColorSpace, FrameRate, Timestamp};
    use openrecord_recovery::FileRecordingLibrary;

    use super::*;

    const TIME: LocalTime = LocalTime {
        year: 2026,
        month: 12,
        day: 22,
        hour: 14,
        minute: 3,
        second: 5,
    };

    /// Free space well above the default headroom (1 GiB).
    const PLENTY: u64 = 1 << 40;

    /// A folder under the system's temporary directory, removed on drop.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("openrecord-replay-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn files(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The recordings folder of these tests, in `container`.
    struct Folder {
        dir: Result<PathBuf, String>,
        container: RecordingContainer,
    }

    impl RecordingFolder for Folder {
        fn directory(&self) -> Result<PathBuf, String> {
            self.dir.clone()
        }

        fn local_time(&self) -> LocalTime {
            TIME
        }

        fn recording_container(&self) -> RecordingContainer {
            self.container
        }
    }

    /// `name` alone, as [`Scratch::files`] lists it: the journal of a whole
    /// replay goes (ADR-0423).
    fn alone(name: &str) -> Vec<String> {
        vec![name.to_owned()]
    }

    fn folder(dir: &Path, container: RecordingContainer) -> Arc<Folder> {
        Arc::new(Folder {
            dir: Ok(dir.to_owned()),
            container,
        })
    }

    fn space(available: u64) -> Arc<InMemoryVolumeSpace> {
        Arc::new(InMemoryVolumeSpace::new(Ok(VolumeSpace {
            available,
            total: available.saturating_mul(2),
        })))
    }

    /// A muxer that writes one line per packet, `<container> <track>
    /// <dts>`, and fails at packet `fail_at`.
    #[derive(Debug, Default)]
    struct LineMuxer {
        fail_at: Option<usize>,
        opened: Mutex<Vec<Container>>,
    }

    struct LineWriter {
        sink: Option<MuxSink>,
        container: Container,
        written: usize,
        bytes: u64,
        fail_at: Option<usize>,
    }

    impl std::fmt::Debug for LineWriter {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("LineWriter")
                .field("written", &self.written)
                .finish_non_exhaustive()
        }
    }

    impl ContainerWriter for LineWriter {
        fn write_packet(
            &mut self,
            track: TrackIndex,
            packet: &EncodedPacket,
        ) -> Result<(), MuxError> {
            if self.fail_at == Some(self.written) {
                return Err(MuxError::Io(io::Error::new(
                    io::ErrorKind::StorageFull,
                    "no space left on the device",
                )));
            }
            let line = format!("{} {track} {}\n", self.container.name(), packet.dts.ticks);
            let sink = self.sink.as_mut().expect("open");
            sink.write_all(line.as_bytes()).map_err(MuxError::Io)?;
            self.written += 1;
            self.bytes += line.len() as u64;
            Ok(())
        }

        fn finish(&mut self) -> Result<MuxSummary, MuxError> {
            self.sink.take();
            Ok(MuxSummary {
                bytes_written: self.bytes,
                samples: self.written as u64,
                ..MuxSummary::default()
            })
        }

        fn checkpoint(&self) -> Checkpoint {
            Checkpoint::default()
        }

        fn sync(&mut self) -> Result<(), MuxError> {
            Ok(())
        }
    }

    impl MuxingPort for LineMuxer {
        fn supported_containers(&self) -> Vec<Container> {
            vec![Container::FMp4, Container::Mkv, Container::WebM]
        }

        fn open(
            &self,
            container: Container,
            _tracks: Vec<TrackConfig>,
            sink: MuxSink,
        ) -> Result<Box<dyn ContainerWriter>, MuxError> {
            self.opened.lock().unwrap().push(container);
            Ok(Box::new(LineWriter {
                sink: Some(sink),
                container,
                written: 0,
                bytes: 0,
                fail_at: self.fail_at,
            }))
        }
    }

    fn tracks(video: VideoCodec) -> Vec<TrackConfig> {
        vec![
            TrackConfig::Video(VideoTrackConfig {
                codec: video,
                width: 160,
                height: 90,
                frame_rate: FrameRate::FPS_30,
                timescale: 90_000,
                codec_config: None,
                color_space: ColorSpace::BT709_SDR,
            }),
            TrackConfig::Audio(AudioTrackConfig {
                codec: AudioCodec::Aac,
                sample_rate: 48_000,
                channels: 2,
                timescale: 48_000,
                codec_config: None,
                priming_samples: 0,
                frame_samples: 1_024,
                name: "Track 1".into(),
                language: *b"und",
                default: true,
                avg_bitrate: 160_000,
                max_bitrate: 160_000,
            }),
        ]
    }

    fn packet(video: Option<VideoCodec>, at: Timestamp, key: bool) -> EncodedPacket {
        EncodedPacket {
            video_codec: video,
            framing: PacketFraming::Raw,
            data: vec![0x5a; 100].into(),
            pts: at,
            dts: at,
            is_keyframe: key,
        }
    }

    /// Two seconds of 30 fps video with a keyframe each second, and an
    /// audio packet every 1024 samples at 48 kHz.
    fn filled(video: VideoCodec) -> Arc<ReplayBuffer> {
        let replay = replay_buffer();
        replay.begin(tracks(video)).unwrap();
        let mut audio = 0_i64;
        for frame in 0..60_i64 {
            let at = Timestamp::new(frame * 3_000, 90_000);
            replay.push(0, &packet(Some(video), at, frame % 30 == 0));
            // Audio up to this frame's time.
            while audio * 1_024 * 90_000 <= frame * 3_000 * 48_000 {
                let at = Timestamp::new(audio * 1_024, 48_000);
                replay.push(1, &packet(None, at, true));
                audio += 1;
            }
        }
        replay
    }

    /// A program that never starts: the replay only rides on one.
    struct NoProgram;

    impl ProgramLauncher for NoProgram {
        fn setup(&self) -> Result<String, String> {
            Err("none".into())
        }

        fn launch(&self, _rate: ProgramRate) -> Result<ProgramPipeline, String> {
            Err("none".into())
        }
    }

    fn outputs_with(replay: Option<Arc<ReplayBuffer>>) -> Arc<ProgramOutputs> {
        let outputs = Arc::new(ProgramOutputs::new(
            Arc::new(NoProgram),
            Arc::new(LineMuxer::default()),
        ));
        outputs.set_replay(replay);
        outputs
    }

    fn saver(
        outputs: Arc<ProgramOutputs>,
        folder: Arc<Folder>,
        space: Arc<InMemoryVolumeSpace>,
        muxer: Arc<LineMuxer>,
    ) -> ReplaySaver {
        ReplaySaver::new(outputs, folder, space, muxer)
    }

    #[test]
    fn the_program_holds_a_replay_buffer_with_the_default_settings() {
        let replay = replay_buffer();
        assert_eq!(replay.settings(), ReplaySettings::default());
        assert_eq!(replay.settings().seconds(), 15);
        assert_eq!(replay.settings().max_bytes(), 64 * 1024 * 1024);
    }

    #[test]
    fn the_saved_replay_settings_reach_the_buffer() {
        use openrecord_application::in_memory::InMemoryPreferencesStore;
        use openrecord_application::ports::preferences::ReplayPreferences;
        let preferences = InMemoryPreferencesStore::default();
        assert_eq!(replay_settings(&preferences), ReplaySettings::default());
        preferences
            .save_replay_preferences(Some(ReplayPreferences {
                seconds: 30,
                max_mib: 128,
            }))
            .unwrap();
        let replay = replay_buffer();
        let saver = ReplaySaver::new(
            outputs_with(Some(Arc::clone(&replay))),
            folder(Path::new("unused"), RecordingContainer::FragmentedMp4),
            space(PLENTY),
            Arc::new(LineMuxer::default()),
        );
        saver.apply_settings(&preferences);
        assert_eq!(replay.settings().seconds(), 30);
        assert_eq!(replay.settings().max_bytes(), 128 * 1024 * 1024);
        // Without a buffer there is nothing to set.
        saver_without_buffer().apply_settings(&preferences);
    }

    fn saver_without_buffer() -> ReplaySaver {
        ReplaySaver::new(
            outputs_with(None),
            folder(Path::new("unused"), RecordingContainer::FragmentedMp4),
            space(PLENTY),
            Arc::new(LineMuxer::default()),
        )
    }

    #[test]
    fn a_save_writes_the_held_clip_in_the_recording_container() {
        // WebM takes no AAC: see the refusal below.
        for container in [
            RecordingContainer::FragmentedMp4,
            RecordingContainer::Matroska,
        ] {
            let scratch = Scratch::new(container.extension());
            let muxer = Arc::new(LineMuxer::default());
            let saver = saver(
                outputs_with(Some(filled(VideoCodec::Av1))),
                folder(&scratch.0, container),
                space(PLENTY),
                Arc::clone(&muxer),
            );
            let written = saver.save().expect("the replay is saved");
            let name = format!("Replay 2026-12-22 14-03-05.{}", container.extension());
            assert_eq!(written.path, scratch.0.join(&name));
            assert_eq!(scratch.files(), alone(&name));
            assert_eq!(*muxer.opened.lock().unwrap(), vec![container.container()]);
            let text = fs::read_to_string(&written.path).unwrap();
            assert_eq!(written.bytes, text.len() as u64);
            // Both GOPs: the buffer holds the length (15 s) and more.
            let video: Vec<_> = text
                .lines()
                .filter(|line| line.rsplit(' ').nth(1) == Some("0"))
                .collect();
            assert_eq!(video.len(), 60, "{text}");
            assert!(text.lines().all(|line| line.starts_with(container.name())));
            assert!(text
                .lines()
                .any(|line| line.rsplit(' ').nth(1) == Some("1")));
            assert_eq!(written.duration, Duration::from_secs(2));
        }
    }

    /// A clip the real muxer takes: AV1 OBUs with their record and AAC
    /// with its configuration, two seconds with a keyframe each second.
    fn real_clip() -> Arc<ReplayBuffer> {
        let replay = replay_buffer();
        let mut tracks = tracks(VideoCodec::Av1);
        if let TrackConfig::Video(video) = &mut tracks[0] {
            video.codec_config = Some(vec![0x81, 0x00, 0x0C, 0x00].into());
        }
        if let TrackConfig::Audio(audio) = &mut tracks[1] {
            audio.codec_config = Some(vec![0x11, 0x90].into());
        }
        replay.begin(tracks).unwrap();
        let obu = |kind: u8, payload: &[u8]| {
            let mut out = vec![(kind << 3) | 0x02, u8::try_from(payload.len()).unwrap()];
            out.extend_from_slice(payload);
            out
        };
        let mut audio = 0_i64;
        for frame in 0..60_i64 {
            let at = Timestamp::new(frame * 3_000, 90_000);
            let key = frame % 30 == 0;
            let mut data = obu(2, &[]);
            if key {
                data.extend(obu(1, &[0xAA, 0xBB, 0xCC]));
            }
            data.extend(obu(6, &[0x5a; 40]));
            replay.push(
                0,
                &EncodedPacket {
                    video_codec: Some(VideoCodec::Av1),
                    framing: PacketFraming::Obu,
                    data: data.into(),
                    pts: at,
                    dts: at,
                    is_keyframe: key,
                },
            );
            while audio * 1_024 * 90_000 <= frame * 3_000 * 48_000 {
                let at = Timestamp::new(audio * 1_024, 48_000);
                replay.push(1, &packet(None, at, true));
                audio += 1;
            }
        }
        replay
    }

    #[test]
    fn a_replay_saved_as_classic_mp4_or_mov_is_finished_in_place() {
        for (container, brand) in [
            (RecordingContainer::ClassicMp4, b"isom"),
            (RecordingContainer::Mov, b"qt  "),
        ] {
            let scratch = Scratch::new(&format!("classic-{container:?}"));
            let saver = ReplaySaver::new(
                outputs_with(Some(real_clip())),
                folder(&scratch.0, container),
                space(PLENTY),
                Arc::new(openrecord_muxing::Muxer::default()),
            );
            let written = saver.save().expect("the replay is saved");
            let name = format!("Replay 2026-12-22 14-03-05.{}", container.extension());
            assert_eq!(written.path, scratch.0.join(&name));
            assert_eq!(scratch.files(), alone(&name));
            let data = fs::read(&written.path).unwrap();
            assert_eq!(written.bytes, data.len() as u64);
            assert_eq!(&data[8..12], brand, "{container}");
            // ftyp, then one mdat over the fragments, then the moov.
            let ftyp = usize::try_from(u32::from_be_bytes(data[..4].try_into().unwrap())).unwrap();
            assert_eq!(&data[ftyp + 4..ftyp + 8], b"mdat", "{container}");
            let mdat = usize::try_from(u64::from_be_bytes(
                data[ftyp + 8..ftyp + 16].try_into().unwrap(),
            ))
            .unwrap();
            assert_eq!(&data[ftyp + mdat + 4..ftyp + mdat + 8], b"moov");
        }
    }

    #[test]
    fn a_replay_that_stays_fragmented_says_its_length() {
        let scratch = Scratch::new("length");
        let saver = ReplaySaver::new(
            outputs_with(Some(real_clip())),
            folder(&scratch.0, RecordingContainer::FragmentedMp4),
            space(PLENTY),
            Arc::new(openrecord_muxing::Muxer::default()),
        );
        let written = saver.save().expect("the replay is saved");
        let data = fs::read(&written.path).unwrap();
        let mvhd = data.windows(4).position(|kind| kind == b"mvhd").unwrap();
        let length = u32::from_be_bytes(data[mvhd + 20..mvhd + 24].try_into().unwrap());
        assert_ne!(length, 0, "Windows' player would show a live video");
    }

    /// What the recordings library lists of `scratch`.
    fn listed(scratch: &Scratch) -> Vec<(String, LibraryState)> {
        FileRecordingLibrary::default()
            .list(&scratch.0, &[])
            .expect("listed")
            .entries
            .into_iter()
            .map(|entry| (entry.name, entry.state))
            .collect()
    }

    #[test]
    fn a_saved_replay_is_listed_as_finished_in_every_mp4_container() {
        for container in [
            RecordingContainer::FragmentedMp4,
            RecordingContainer::ClassicMp4,
            RecordingContainer::Mov,
            RecordingContainer::Matroska,
        ] {
            let scratch = Scratch::new(&format!("listed-{container:?}"));
            let saver = ReplaySaver::new(
                outputs_with(Some(real_clip())),
                folder(&scratch.0, container),
                space(PLENTY),
                Arc::new(openrecord_muxing::Muxer::default()),
            );
            saver.save().expect("the replay is saved");
            let name = format!("Replay 2026-12-22 14-03-05.{}", container.extension());
            assert_eq!(
                listed(&scratch),
                [(name, LibraryState::Complete)],
                "{container:?}"
            );
        }
    }

    /// The real muxer, copying the folder it writes into to `cut` once a
    /// fragment boundary is reached before the end: what a process killed
    /// there leaves.
    struct KilledMidway {
        dir: PathBuf,
        cut: PathBuf,
        in_use: Arc<OutputsInUse>,
    }

    struct KilledWriter {
        inner: Box<dyn ContainerWriter>,
        dir: PathBuf,
        cut: PathBuf,
        in_use: Arc<OutputsInUse>,
        done: bool,
    }

    impl std::fmt::Debug for KilledWriter {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("KilledWriter").finish_non_exhaustive()
        }
    }

    impl ContainerWriter for KilledWriter {
        fn write_packet(
            &mut self,
            track: TrackIndex,
            packet: &EncodedPacket,
        ) -> Result<(), MuxError> {
            self.inner.write_packet(track, packet)?;
            if !self.done && self.inner.checkpoint().committed.fragments == 1 {
                self.done = true;
                assert_eq!(self.in_use.in_progress().files.len(), 1, "listed");
                for entry in fs::read_dir(&self.dir).unwrap() {
                    let entry = entry.unwrap();
                    fs::copy(entry.path(), self.cut.join(entry.file_name())).unwrap();
                }
            }
            Ok(())
        }

        fn finish(&mut self) -> Result<MuxSummary, MuxError> {
            self.inner.finish()
        }

        fn checkpoint(&self) -> Checkpoint {
            self.inner.checkpoint()
        }

        fn sync(&mut self) -> Result<(), MuxError> {
            self.inner.sync()
        }
    }

    impl MuxingPort for KilledMidway {
        fn supported_containers(&self) -> Vec<Container> {
            openrecord_muxing::Muxer::default().supported_containers()
        }

        fn open(
            &self,
            container: Container,
            tracks: Vec<TrackConfig>,
            sink: MuxSink,
        ) -> Result<Box<dyn ContainerWriter>, MuxError> {
            Ok(Box::new(KilledWriter {
                inner: openrecord_muxing::Muxer::default().open(container, tracks, sink)?,
                dir: self.dir.clone(),
                cut: self.cut.clone(),
                in_use: Arc::clone(&self.in_use),
                done: false,
            }))
        }
    }

    #[test]
    fn a_save_killed_between_two_fragments_is_never_listed_as_finished() {
        let scratch = Scratch::new("killed");
        let cut = Scratch::new("killed-left");
        let in_use = Arc::new(OutputsInUse::default());
        let saver = ReplaySaver::new(
            outputs_with(Some(real_clip())),
            folder(&scratch.0, RecordingContainer::FragmentedMp4),
            space(PLENTY),
            Arc::new(KilledMidway {
                dir: scratch.0.clone(),
                cut: cut.0.clone(),
                in_use: Arc::clone(&in_use),
            }),
        )
        .with_outputs_in_use(Arc::clone(&in_use));
        saver.save().expect("the replay is saved");
        assert_eq!(
            listed(&cut),
            [(
                "Replay 2026-12-22 14-03-05.mp4".to_owned(),
                LibraryState::Interrupted
            )]
        );
        assert_eq!(in_use.in_progress().files, Vec::<PathBuf>::new());
    }

    /// The frames `from..to` of a store fed two seconds of `video`, as the
    /// delay hands them over.
    fn delayed_span(video: VideoCodec, from: i64, to: i64) -> DelayClip {
        let (store, mut writer) = PacketStore::new(
            Box::new(MemoryMedium::new(1024 * 1024)),
            StoreSettings::default(),
        );
        let cursor = store.open_cursor(StreamDelay::MAX).unwrap();
        writer.begin_epoch(tracks(video)).unwrap();
        for frame in 0..90_i64 {
            let at = Timestamp::new(frame * 3_000, 90_000);
            writer
                .append(0, &packet(Some(video), at, frame % 30 == 0), at)
                .unwrap();
        }
        let key = |frame: i64| {
            store
                .keyframe_at_or_before(Timestamp::new(frame * 3_000, 90_000), None)
                .unwrap()
                .position
        };
        let (from, to) = (key(from), key(to));
        ClipSpan::new(cursor, from, ClipEnd::Position(to), None)
            .clip()
            .unwrap()
    }

    #[test]
    fn unseen_content_is_saved_as_a_replay_is_under_a_name_of_its_own() {
        let scratch = Scratch::new("delayed");
        let muxer = Arc::new(LineMuxer::default());
        let saver = saver(
            outputs_with(None),
            folder(&scratch.0, RecordingContainer::Matroska),
            space(PLENTY),
            Arc::clone(&muxer) as _,
        );
        let clip = saver
            .save_delayed(delayed_span(VideoCodec::H264, 30, 60))
            .unwrap();
        assert_eq!(clip.duration, Duration::from_secs(1));
        assert_eq!(scratch.files(), alone("Delayed 2026-12-22 14-03-05.mkv"));
        let text = fs::read_to_string(&clip.path).unwrap();
        assert_eq!(text.lines().count(), 30, "the span alone");
        let first = format!("{} 0 0", Container::Mkv.name());
        assert_eq!(text.lines().next(), Some(first.as_str()), "from zero");
        assert_eq!(clip.bytes, text.len() as u64);
    }

    #[test]
    fn unseen_content_the_chosen_container_cannot_hold_is_saved_as_mp4() {
        // WebM takes neither H.264 nor AAC, and nobody is there to choose.
        let scratch = Scratch::new("delayed-webm");
        let muxer = Arc::new(LineMuxer::default());
        let saver = saver(
            outputs_with(None),
            folder(&scratch.0, RecordingContainer::WebM),
            space(PLENTY),
            Arc::clone(&muxer) as _,
        );
        let clip = saver
            .save_delayed(delayed_span(VideoCodec::H264, 0, 60))
            .unwrap();
        assert_eq!(clip.path.extension().unwrap(), "mp4");
        assert_eq!(*muxer.opened.lock().unwrap(), [Container::FMp4]);
    }

    #[test]
    fn unseen_content_that_does_not_fit_leaves_no_file() {
        let scratch = Scratch::new("delayed-full");
        let full = saver(
            outputs_with(None),
            folder(&scratch.0, RecordingContainer::Matroska),
            space(1_000),
            Arc::new(LineMuxer::default()),
        );
        assert!(matches!(
            full.save_delayed(delayed_span(VideoCodec::H264, 0, 60)),
            Err(ReplaySaveError::NotEnoughSpace { .. })
        ));
        let failing = saver(
            outputs_with(None),
            folder(&scratch.0, RecordingContainer::Matroska),
            space(PLENTY),
            Arc::new(LineMuxer {
                fail_at: Some(5),
                ..LineMuxer::default()
            }),
        );
        assert_eq!(
            failing.save_delayed(delayed_span(VideoCodec::H264, 0, 60)),
            Err(ReplaySaveError::Full)
        );
        assert_eq!(scratch.files(), Vec::<String>::new());
    }

    #[test]
    fn a_second_save_in_the_same_second_takes_the_next_name() {
        let scratch = Scratch::new("names");
        let saver = saver(
            outputs_with(Some(filled(VideoCodec::Av1))),
            folder(&scratch.0, RecordingContainer::FragmentedMp4),
            space(PLENTY),
            Arc::new(LineMuxer::default()),
        );
        saver.save().unwrap();
        let second = saver.save().unwrap();
        assert_eq!(
            second.path,
            scratch.0.join("Replay 2026-12-22 14-03-05-2.mp4")
        );
        assert_eq!(scratch.files().len(), 2, "no journal is left");
    }

    #[test]
    fn a_save_the_muxer_fails_leaves_no_file() {
        let scratch = Scratch::new("fails");
        let saver = saver(
            outputs_with(Some(filled(VideoCodec::Av1))),
            folder(&scratch.0, RecordingContainer::FragmentedMp4),
            space(PLENTY),
            Arc::new(LineMuxer {
                fail_at: Some(10),
                ..LineMuxer::default()
            }),
        );
        // The muxer's write found the disk full: the save says so.
        assert_eq!(saver.save(), Err(ReplaySaveError::Full));
        assert_eq!(scratch.files(), Vec::<String>::new());
    }

    #[test]
    fn nothing_is_written_without_a_buffer_or_while_it_is_empty() {
        let scratch = Scratch::new("empty");
        let off = saver(
            outputs_with(None),
            folder(&scratch.0, RecordingContainer::FragmentedMp4),
            space(PLENTY),
            Arc::new(LineMuxer::default()),
        );
        assert_eq!(off.save(), Err(ReplaySaveError::Off));
        let empty = saver(
            outputs_with(Some(replay_buffer())),
            folder(&scratch.0, RecordingContainer::FragmentedMp4),
            space(PLENTY),
            Arc::new(LineMuxer::default()),
        );
        assert_eq!(empty.save(), Err(ReplaySaveError::Empty));
        assert_eq!(scratch.files(), Vec::<String>::new());
    }

    #[test]
    fn a_container_that_does_not_take_the_codecs_is_refused_by_name() {
        let scratch = Scratch::new("webm");
        let muxer = Arc::new(LineMuxer::default());
        let saver = saver(
            outputs_with(Some(filled(VideoCodec::H264))),
            folder(&scratch.0, RecordingContainer::WebM),
            space(PLENTY),
            Arc::clone(&muxer),
        );
        assert_eq!(
            saver.save(),
            Err(ReplaySaveError::Container(
                "WebM cannot hold H.264 video.".into()
            ))
        );
        let saver = ReplaySaver::new(
            outputs_with(Some(filled(VideoCodec::Av1))),
            folder(&scratch.0, RecordingContainer::WebM),
            space(PLENTY),
            Arc::clone(&muxer) as _,
        );
        assert_eq!(
            saver.save(),
            Err(ReplaySaveError::Container(
                "WebM cannot hold AAC sound.".into()
            ))
        );
        assert_eq!(scratch.files(), Vec::<String>::new());
        assert!(muxer.opened.lock().unwrap().is_empty());
    }

    #[test]
    fn a_save_that_would_leave_less_than_the_headroom_is_refused() {
        let scratch = Scratch::new("space");
        let probe = space(1024);
        let saver = saver(
            outputs_with(Some(filled(VideoCodec::Av1))),
            folder(&scratch.0, RecordingContainer::FragmentedMp4),
            Arc::clone(&probe),
            Arc::new(LineMuxer::default()),
        )
        .with_headroom(512);
        assert!(matches!(
            saver.save(),
            Err(ReplaySaveError::NotEnoughSpace { available: 1024, needed }) if needed > 1024
        ));
        assert_eq!(probe.asked(), vec![scratch.0.clone()]);
        assert_eq!(scratch.files(), Vec::<String>::new());
        probe.set(Err(VolumeSpaceError::Unreadable));
        assert_eq!(
            saver.save(),
            Err(ReplaySaveError::Space(VolumeSpaceError::Unreadable))
        );
        assert_eq!(scratch.files(), Vec::<String>::new());
    }

    #[test]
    fn a_folder_that_cannot_take_files_says_why() {
        let saver = saver(
            outputs_with(Some(filled(VideoCodec::Av1))),
            Arc::new(Folder {
                dir: Err("The folder is gone.".into()),
                container: RecordingContainer::FragmentedMp4,
            }),
            space(PLENTY),
            Arc::new(LineMuxer::default()),
        );
        assert_eq!(
            saver.save(),
            Err(ReplaySaveError::Folder("The folder is gone.".into()))
        );
    }

    #[test]
    fn every_sentence_names_no_path() {
        for error in [
            ReplaySaveError::Off,
            ReplaySaveError::Empty,
            ReplaySaveError::Names,
            ReplaySaveError::Full,
            ReplaySaveError::Write,
            ReplaySaveError::Space(VolumeSpaceError::Unavailable),
            ReplaySaveError::NotEnoughSpace {
                available: 1,
                needed: 2,
            },
        ] {
            let sentence = error.to_string();
            assert!(sentence.ends_with('.'), "{sentence}");
            assert!(
                !sentence.contains('\\') && !sentence.contains('/'),
                "{sentence}"
            );
        }
        assert_eq!(replay_stem(TIME), "Replay 2026-12-22 14-03-05");
    }

    /// Clips of one canvas or of both (ADR-0392).
    mod canvases;

    /// Clips named and sorted by game (ADR-0389).
    mod games;

    /// A save under its free-space watch (ADR-0261).
    mod space;
}
