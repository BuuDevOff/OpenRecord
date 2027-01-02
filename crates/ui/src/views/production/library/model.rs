//! What the recordings library shows and allows, worked out from what the
//! ports answered. Pure, so every case is unit-tested.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui::SharedString;
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recording_library::{
    Library, LibraryEntry, LibraryKind, LibraryState,
};
use openrecord_application::ports::recovery::{display_name, plain_bytes, plain_duration};
use openrecord_application::ports::remux::stems::{StemError, StemsExported};
use openrecord_application::services::recording_library::{arrange, LibraryFilter, LibraryOrder};
use openrecord_application::services::remux::stems::StemFailure;

use super::clips::{Favourites, Shelf};
use crate::locale::{fill, service_words, text, Key, Language};

/// Why the list is empty while the library has no lister.
pub const UNAVAILABLE: Key = Key::LibraryUnavailable;
/// Before the first answer.
pub const READING: Key = Key::LibraryReading;
/// Nothing names a recordings folder.
pub const NO_FOLDER: Key = Key::LibraryNoFolder;
/// Why Open folder waits: no folder was listed yet.
pub const NO_FOLDER_YET: Key = Key::LibraryNoFolderYet;
/// The folder holds no recording.
pub const EMPTY: Key = Key::LibraryEmpty;
/// The folder holds no recording Open Record made.
pub const NO_RECORDINGS: Key = Key::LibraryNoRecordings;
/// The folder holds no replay.
pub const NO_REPLAYS: Key = Key::LibraryNoReplays;
/// The folder holds no screenshot.
pub const NO_SCREENSHOTS: Key = Key::LibraryNoScreenshots;
/// The folder holds recordings, none of them shown by the filter.
pub const NO_MATCH: Key = Key::LibraryNoMatch;
/// The Library tab lists files, none of them found by the search or shown
/// by the filters.
pub const NO_RESULT: Key = Key::LibraryNoResult;
/// Why Convert to MP4 is disabled without a remuxer.
pub const CONVERT_UNAVAILABLE: Key = Key::LibraryConvertUnavailable;
/// Why Delete is disabled without a way to delete files.
pub const DELETE_UNAVAILABLE: Key = Key::LibraryDeleteUnavailable;
/// Why Delete is disabled where the system's recycle bin is not reached.
pub const TRASH_UNAVAILABLE: Key = Key::LibraryTrashUnavailable;
/// Why Delete is disabled on the file being recorded.
pub const DELETE_RECORDING: Key = Key::LibraryDeleteRecording;
/// Why Export stems is disabled without an exporter.
pub const STEMS_UNAVAILABLE: Key = Key::LibraryStemsUnavailable;
/// Why a row's Convert, Export stems or Delete waits for another step.
pub const BUSY: Key = Key::LibraryBusy;
/// What Convert to MP4 does.
pub const CONVERT_HINT: Key = Key::LibraryConvertHint;
/// What Export stems does.
pub const STEMS_HINT: Key = Key::LibraryStemsHint;
/// The question's answer that removes the file.
pub const DELETE_LABEL: Key = Key::LibraryDelete;
/// The question's answer that keeps it.
pub const KEEP_LABEL: Key = Key::LibraryKeep;

/// How long ago the files shown were made, at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Period {
    /// Whenever they were made.
    #[default]
    Any,
    /// In the last 24 hours.
    Day,
    /// In the last 7 days.
    Week,
    /// In the last 30 days.
    Month,
}

impl Period {
    /// Every period, in the order the control lists them.
    pub const ALL: [Self; 4] = [Self::Any, Self::Day, Self::Week, Self::Month];

    /// Whether a file made at `at` is shown at `now`. A file of an unknown
    /// date is only shown with [`Self::Any`].
    fn admits(self, at: Option<SystemTime>, now: SystemTime) -> bool {
        let days = match self {
            Self::Any => return true,
            Self::Day => 1,
            Self::Week => 7,
            Self::Month => 30,
        };
        // A file dated after now was just made, by another clock.
        at.is_some_and(|at| {
            now.duration_since(at).unwrap_or(Duration::ZERO)
                <= Duration::from_secs(days * 24 * 60 * 60)
        })
    }
}

/// Whether `name` holds every word of `query`, in any order and whatever
/// the case.
fn found(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| name.contains(word))
}

/// Why there is no list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// A sentence of the catalog.
    Said(Key),
    /// A sentence a port wrote, shown as it came.
    Port(SharedString),
}

/// How the last conversion or deletion ended, said in the language of
/// the moment it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The recording was converted to the file `name`.
    Converted {
        /// The new file's name.
        name: String,
    },
    /// The conversion was cancelled.
    Cancelled,
    /// The recording `name` was not converted.
    NotConverted {
        /// The recording's name.
        name: String,
        /// Why, in the port's words.
        failure: String,
    },
    /// The file `name` was moved to the recycle bin.
    Deleted {
        /// The file's name.
        name: String,
    },
    /// The file `name` was not deleted.
    NotDeleted {
        /// The file's name.
        name: String,
        /// Why, in the port's words.
        reason: String,
    },
    /// `count` stems were written to the folder `folder`; each track of
    /// `skipped` was left out, with why in the port's words.
    StemsExported {
        /// How many files were written.
        count: usize,
        /// The folder's name.
        folder: String,
        /// The tracks left out and why.
        skipped: Vec<(String, String)>,
    },
    /// The stem export was cancelled.
    StemsCancelled,
    /// Open folder found the recordings folder gone.
    FolderMissing,
    /// Show in folder found the file `name` gone.
    Missing {
        /// The file's name.
        name: String,
    },
    /// A part of a file was saved as `name`.
    PartSaved {
        /// The new file's name.
        name: String,
        /// Whether it is a vertical version.
        tall: bool,
    },
    /// The saving of a part was cancelled.
    PartCancelled {
        /// Whether it is a vertical version.
        tall: bool,
    },
    /// No part of the file `name` was saved.
    PartNotSaved {
        /// The file's name.
        name: String,
        /// Why, in the port's words.
        failure: String,
        /// Whether it is a vertical version.
        tall: bool,
    },
    /// The mark of the clip `name` could not be kept.
    NotMarked {
        /// The clip's name.
        name: String,
    },
    /// The stems of the recording `name` were not exported.
    StemsNotExported {
        /// The recording's name.
        name: String,
        /// Why, in the port's words.
        failure: String,
    },
}

impl Outcome {
    /// The outcome as a sentence in `language`.
    pub fn say(&self, language: Language) -> String {
        match self {
            Self::Converted { name } => fill(Key::LibraryConverted, language, &[("name", name)]),
            Self::Cancelled => text(Key::LibraryCancelled, language).to_owned(),
            Self::NotConverted { name, failure } => fill(
                Key::LibraryNotConverted,
                language,
                &[("name", name), ("reason", failure)],
            ),
            Self::Deleted { name } => fill(Key::LibraryDeleted, language, &[("name", name)]),
            Self::NotDeleted { name, reason } => fill(
                Key::LibraryNotDeleted,
                language,
                &[("name", name), ("reason", reason)],
            ),
            Self::StemsExported {
                count,
                folder,
                skipped,
            } => {
                let mut said = fill(
                    if *count == 1 {
                        Key::LibraryStemsExportedOne
                    } else {
                        Key::LibraryStemsExportedMany
                    },
                    language,
                    &[("count", &count.to_string()), ("folder", folder)],
                );
                for (track, reason) in skipped {
                    said.push(' ');
                    said.push_str(&fill(
                        Key::LibraryStemSkipped,
                        language,
                        &[("track", track), ("reason", reason)],
                    ));
                }
                said
            }
            Self::StemsCancelled => text(Key::LibraryStemsCancelled, language).to_owned(),
            Self::FolderMissing => text(Key::LibraryFolderMissing, language).to_owned(),
            Self::Missing { name } => fill(Key::LibraryMissing, language, &[("name", name)]),
            Self::PartSaved { name, tall } => fill(
                either(*tall, Key::LibraryTallSaved, Key::LibraryTrimSaved),
                language,
                &[("name", name)],
            ),
            Self::PartCancelled { tall } => text(
                either(*tall, Key::LibraryTallCancelled, Key::LibraryTrimCancelled),
                language,
            )
            .to_owned(),
            Self::PartNotSaved {
                name,
                failure,
                tall,
            } => fill(
                either(*tall, Key::LibraryTallNotSaved, Key::LibraryTrimNotSaved),
                language,
                &[("name", name), ("reason", failure)],
            ),
            Self::NotMarked { name } => fill(Key::LibraryNotMarked, language, &[("name", name)]),
            Self::StemsNotExported { name, failure } => fill(
                Key::LibraryStemsNotExported,
                language,
                &[("name", name), ("reason", failure)],
            ),
        }
    }
}

/// What the list stands on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Listing {
    /// Not read yet.
    NotRead,
    /// A read runs; what was listed before stays shown.
    Reading,
    /// Read: the rows are the folder's.
    Read,
    /// No list: the problem says why.
    Problem(Problem),
}

/// One recording as the list shows it. Its texts are made once, when the
/// list is read, so drawing it builds nothing.
#[allow(clippy::struct_excessive_bools)] // Each is a fact of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// The file. For the screen and the ports, never the logs.
    pub path: PathBuf,
    /// Its name.
    pub name: SharedString,
    /// When, how long, how large, which container.
    pub details: SharedString,
    /// When and how large: what a card of the tab says under the name.
    pub summary: SharedString,
    /// How long it plays, or the size of the picture: what a card says on
    /// its picture.
    pub badge: Option<SharedString>,
    /// Where it stands, when that is not simply finished.
    pub state: Option<Key>,
    /// Whether Convert to MP4 is offered: a finished fragmented MP4, or a
    /// finished Matroska or WebM file whose codecs a classic MP4 holds
    /// (ADR-0177).
    pub convertible: bool,
    /// Whether a part of it can be saved: a finished video.
    pub cuttable: bool,
    /// Whether Export stems is offered: a finished MP4, QuickTime or
    /// Matroska file with an audio track, or whose tracks the scan does
    /// not read (classic MP4 and QuickTime, ADR-0264): the export reads
    /// them, and says so when none has sound.
    pub exportable: bool,
    /// Whether it is being recorded.
    pub recording: bool,
    /// Whether the user marked it as a favourite.
    pub favourite: bool,
    /// Width and height of its picture, for a screenshot.
    pub pixels: Option<(u32, u32)>,
    /// How long it plays, when its samples were read.
    pub duration: Option<Duration>,
}

/// `tall` or `part`, for the outcome of one or the other.
const fn either(is_tall: bool, tall: Key, part: Key) -> Key {
    if is_tall {
        tall
    } else {
        part
    }
}

/// The step that runs on a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Busy {
    /// Converting this recording.
    Converting(PathBuf),
    /// A part of a file is being saved.
    Cutting(PathBuf),
    /// Exporting the audio tracks of this recording.
    ExportingStems(PathBuf),
    /// Deleting this file.
    Deleting(PathBuf),
}

/// Whether a row's action can be used, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Allowed {
    /// It can be pressed.
    Yes,
    /// It is disabled for the reason of this key.
    No(Key),
}

impl Allowed {
    /// Why it is disabled, if it is.
    pub fn reason(self) -> Option<Key> {
        match self {
            Self::Yes => None,
            Self::No(reason) => Some(reason),
        }
    }
}

/// Where Delete sends a file, as the composition root wired it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Deletion {
    /// No way to delete files in this build.
    #[default]
    Unavailable,
    /// The system's recycle bin, where deleted files go, is not reached
    /// on this system.
    NoTrash,
    /// To the system's recycle bin.
    ToTrash,
}

/// What the ports can do, as the composition root wired them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Abilities {
    /// A remuxer that writes classic MP4.
    pub convert: bool,
    /// Where Delete sends a file.
    pub delete: Deletion,
    /// A stem exporter.
    pub stems: bool,
    /// A place to keep the favourites.
    pub favourites: bool,
}

/// The library's state.
#[derive(Debug, Clone)]
pub struct LibraryModel {
    /// The only files of the list: those Open Record made, of this kind.
    /// `None` lists every recording of the folder.
    pub kind: Option<LibraryKind>,
    /// What the list stands on.
    pub listing: Listing,
    /// The recordings the filter shows, in the order chosen.
    pub rows: Vec<Row>,
    /// The order of the rows.
    pub order: LibraryOrder,
    /// Which recordings the rows show.
    pub filter: LibraryFilter,
    /// The words the names shown hold.
    query: String,
    /// How long ago the files shown were made, at most.
    pub period: Period,
    /// Which clips are shown: by game, or the favourites.
    pub shelf: Shelf,
    /// The files marked as favourites.
    pub favourites: Favourites,
    /// The folder listed, for Open folder.
    pub folder: Option<PathBuf>,
    /// Its subfolders the last read could not look into: what they hold is
    /// not listed.
    pub unread_folders: usize,
    /// What the ports can do.
    pub abilities: Abilities,
    /// The step that runs, if any: one at a time.
    pub busy: Option<Busy>,
    /// The file the delete question is about.
    pub question: Option<PathBuf>,
    /// How the last step ended.
    pub message: Option<Outcome>,
    /// How far the stem export that runs is, in whole percent.
    pub progress: Option<u8>,
    /// Counts the reads, so an answer to an older one is dropped.
    reads: u64,
    /// The recordings as the last read listed them, to say the rows again
    /// in another language.
    entries: Vec<LibraryEntry>,
    /// When the last read answered, which the rows' ages count from.
    read_at: SystemTime,
    /// The language the rows are said in.
    language: Language,
}

impl Default for LibraryModel {
    fn default() -> Self {
        Self {
            kind: None,
            listing: Listing::NotRead,
            rows: Vec::new(),
            order: LibraryOrder::default(),
            filter: LibraryFilter::default(),
            query: String::new(),
            period: Period::default(),
            shelf: Shelf::default(),
            favourites: Favourites::default(),
            folder: None,
            unread_folders: 0,
            abilities: Abilities::default(),
            busy: None,
            question: None,
            message: None,
            progress: None,
            reads: 0,
            entries: Vec::new(),
            read_at: SystemTime::UNIX_EPOCH,
            language: Language::English,
        }
    }
}

/// What a read answered.
#[derive(Debug, Clone, PartialEq)]
pub enum ReadAnswer {
    /// The library of the folder.
    Listed(Library),
    /// No list, for this reason.
    Problem(String),
    /// No folder to list.
    NoFolder,
}

impl LibraryModel {
    /// Start a read; returns its number.
    pub fn begin_read(&mut self) -> u64 {
        self.reads += 1;
        self.listing = Listing::Reading;
        self.reads
    }

    /// The read `read` answered `answer` at `now`, with `abilities`.
    /// Returns `false` when a newer read was started meanwhile: the answer
    /// is dropped.
    pub fn apply_read(
        &mut self,
        read: u64,
        answer: ReadAnswer,
        abilities: Abilities,
        now: SystemTime,
    ) -> bool {
        if read != self.reads {
            return false;
        }
        self.abilities = abilities;
        match answer {
            ReadAnswer::Listed(library) => {
                self.entries = library.entries;
                if let Some(kind) = self.kind {
                    // A clip brought from another program is shown as such.
                    self.entries.retain(|entry| {
                        (entry.made_here || entry.brought.is_some()) && entry.kind() == kind
                    });
                }
                self.read_at = now;
                self.keep_shelf();
                self.say_rows();
                self.folder = Some(library.folder);
                self.unread_folders = library.unreadable_folders;
                self.listing = Listing::Read;
            }
            ReadAnswer::NoFolder => {
                self.clear_rows();
                self.listing = Listing::Problem(Problem::Said(NO_FOLDER));
            }
            ReadAnswer::Problem(reason) => {
                self.clear_rows();
                self.listing = Listing::Problem(Problem::Port(reason.into()));
            }
        }
        self.drop_stale_question();
        true
    }

    /// A question about a file no longer shown goes.
    fn drop_stale_question(&mut self) {
        if let Some(asked) = &self.question {
            if !self.rows.iter().any(|row| &row.path == asked) {
                self.question = None;
            }
        }
    }

    /// Show the rows in the order after the current one.
    pub fn next_order(&mut self) {
        self.order = self.order.next();
        self.say_rows();
    }

    /// Show the rows of the filter after the current one.
    pub fn next_filter(&mut self) {
        self.filter = self.filter.next();
        self.say_rows();
        self.drop_stale_question();
    }

    /// Show the rows in `order`.
    pub fn show_order(&mut self, order: LibraryOrder) {
        self.order = order;
        self.say_rows();
    }

    /// Show the files `filter` admits.
    pub fn show_filter(&mut self, filter: LibraryFilter) {
        self.filter = filter;
        self.say_rows();
        self.drop_stale_question();
    }

    /// Show the files made in `period`.
    pub fn show_period(&mut self, period: Period) {
        self.period = period;
        self.say_rows();
        self.drop_stale_question();
    }

    /// Show the clips of `shelf`.
    pub fn show_shelf(&mut self, chosen: Shelf) {
        self.shelf = chosen;
        self.say_rows();
        self.drop_stale_question();
    }

    /// The favourites are now `favourites`.
    pub fn show_favourites(&mut self, favourites: Favourites) {
        self.favourites = favourites;
        self.say_rows();
        self.drop_stale_question();
    }

    /// The files the last read listed, those hidden included.
    pub(super) fn entries(&self) -> &[LibraryEntry] {
        &self.entries
    }

    /// Show the files whose name holds the words of `query`.
    pub fn search(&mut self, query: &str) {
        if self.query != query {
            query.clone_into(&mut self.query);
            self.say_rows();
            self.drop_stale_question();
        }
    }

    /// How many files there are, those the search and the filters hide
    /// included.
    pub fn total(&self) -> usize {
        self.entries.len()
    }

    /// List the files of `kind` alone from the next read on; those listed
    /// go until then.
    pub fn show_kind(&mut self, kind: LibraryKind) {
        self.kind = Some(kind);
        self.listing = Listing::NotRead;
        self.filter = LibraryFilter::default();
        self.shelf = Shelf::default();
        self.question = None;
        self.message = None;
        self.clear_rows();
    }

    /// Why the list has no file, once read.
    fn empty(&self) -> Key {
        match self.kind {
            None => EMPTY,
            Some(LibraryKind::Recording) => NO_RECORDINGS,
            Some(LibraryKind::Replay) => NO_REPLAYS,
            Some(LibraryKind::Screenshot) => NO_SCREENSHOTS,
        }
    }

    /// No lister: the list says so.
    pub fn unavailable(&mut self) {
        self.listing = Listing::Problem(Problem::Said(UNAVAILABLE));
        self.clear_rows();
    }

    /// Say the rows in `language` from now on: they are made again when
    /// it is not the one they are said in. The view calls it as it draws.
    pub fn speak(&mut self, language: Language) {
        if self.language != language {
            self.language = language;
            self.say_rows();
        }
    }

    /// Make the rows from the entries the filter shows, in the order and
    /// the language of the model.
    fn say_rows(&mut self) {
        self.rows = arrange(&self.entries, self.order, self.filter)
            .into_iter()
            .filter(|entry| {
                self.period.admits(entry.modified, self.read_at)
                    && found(&entry.name, &self.query)
                    && self.on_shelf(entry)
            })
            .map(|entry| Row {
                favourite: self.favourites.has(&entry.path),
                ..row(entry, self.read_at, self.language)
            })
            .collect();
    }

    /// Forget the rows, the entries they were made from and the folder
    /// they were in.
    fn clear_rows(&mut self) {
        self.folder = None;
        self.unread_folders = 0;
        self.rows.clear();
        self.entries.clear();
    }

    /// What the list says in place of rows, if anything, in `language`.
    pub fn placeholder(&self, language: Language) -> Option<SharedString> {
        let said = |key| Some(SharedString::new_static(text(key, language)));
        match &self.listing {
            Listing::NotRead => said(READING),
            Listing::Reading if self.rows.is_empty() => said(READING),
            Listing::Problem(Problem::Said(key)) => said(*key),
            Listing::Problem(Problem::Port(reason)) => Some(service_words(reason).into()),
            Listing::Read if self.entries.is_empty() => said(self.empty()),
            Listing::Read if self.rows.is_empty() && self.kind.is_some() => said(NO_RESULT),
            Listing::Read if self.rows.is_empty() => said(NO_MATCH),
            Listing::Reading | Listing::Read => None,
        }
    }

    /// How the last step ended, as a sentence in `language`.
    pub fn message(&self, language: Language) -> Option<SharedString> {
        self.message
            .as_ref()
            .map(|outcome| outcome.say(language).into())
    }

    /// That the list lacks what some subfolders hold, if it does, as a
    /// sentence in `language`.
    pub fn unread(&self, language: Language) -> Option<SharedString> {
        let key = match self.unread_folders {
            0 => return None,
            1 => Key::LibraryUnreadFolder,
            _ => Key::LibraryUnreadFolders,
        };
        let count = self.unread_folders.to_string();
        Some(fill(key, language, &[("count", &count)]).into())
    }

    /// Whether Refresh can be pressed.
    pub fn can_refresh(&self) -> bool {
        self.listing != Listing::Reading && !matches!(self.listing, Listing::NotRead)
    }

    /// Whether Convert to MP4 can be pressed on a row that offers it
    /// ([`Row::convertible`]).
    pub fn convert(&self) -> Allowed {
        if !self.abilities.convert {
            Allowed::No(CONVERT_UNAVAILABLE)
        } else if self.busy.is_some() {
            Allowed::No(BUSY)
        } else {
            Allowed::Yes
        }
    }

    /// Whether `row`'s Delete can be pressed.
    pub fn delete(&self, row: &Row) -> Allowed {
        if self.abilities.delete == Deletion::Unavailable {
            Allowed::No(DELETE_UNAVAILABLE)
        } else if self.abilities.delete == Deletion::NoTrash {
            Allowed::No(TRASH_UNAVAILABLE)
        } else if row.recording {
            Allowed::No(DELETE_RECORDING)
        } else if self.busy.is_some() {
            Allowed::No(BUSY)
        } else {
            Allowed::Yes
        }
    }

    /// The row of `path`.
    pub fn row(&self, path: &Path) -> Option<&Row> {
        self.rows.iter().find(|row| row.path == path)
    }

    /// Ask whether to delete `path`. Returns `false` when Delete cannot
    /// be pressed on it.
    pub fn ask_delete(&mut self, path: &Path) -> bool {
        let Some(row) = self.row(path) else {
            return false;
        };
        if self.delete(row) != Allowed::Yes {
            return false;
        }
        self.question = Some(path.to_path_buf());
        true
    }

    /// Drop the question. Returns the file it was about.
    pub fn keep(&mut self) -> Option<PathBuf> {
        self.question.take()
    }

    /// The question was answered Delete: begin the deletion. Returns the
    /// file, or `None` when nothing was asked or it can no longer be
    /// deleted.
    pub fn confirm_delete(&mut self) -> Option<PathBuf> {
        let path = self.question.take()?;
        let row = self.row(&path)?;
        if self.delete(row) != Allowed::Yes {
            return None;
        }
        self.busy = Some(Busy::Deleting(path.clone()));
        self.message = None;
        Some(path)
    }

    /// Begin converting `path`. Returns `false` when Convert cannot be
    /// pressed on it.
    pub fn begin_convert(&mut self, path: &Path) -> bool {
        let Some(row) = self.row(path) else {
            return false;
        };
        if !row.convertible || self.convert() != Allowed::Yes {
            return false;
        }
        self.busy = Some(Busy::Converting(path.to_path_buf()));
        self.message = None;
        true
    }

    /// Whether a part of the file at `path` can be saved now (ADR-0390);
    /// `None` when it is not a finished video, or nothing here cuts one.
    pub fn cut(&self, path: &Path) -> Option<Allowed> {
        let cuttable = self.abilities.convert && self.row(path)?.cuttable;
        cuttable.then(|| {
            if self.busy.is_some() {
                Allowed::No(BUSY)
            } else {
                Allowed::Yes
            }
        })
    }

    /// Begin saving a part of `path`. Returns `false` when it cannot be.
    pub fn begin_cut(&mut self, path: &Path) -> bool {
        if self.cut(path) != Some(Allowed::Yes) {
            return false;
        }
        self.busy = Some(Busy::Cutting(path.to_path_buf()));
        self.message = None;
        true
    }

    /// Whether a part of `path` is being saved.
    pub fn is_cutting(&self, path: &Path) -> bool {
        matches!(&self.busy, Some(Busy::Cutting(busy)) if busy == path)
    }

    /// Whether Export stems can be pressed on a row that offers it
    /// ([`Row::exportable`]).
    pub fn stems(&self) -> Allowed {
        if !self.abilities.stems {
            Allowed::No(STEMS_UNAVAILABLE)
        } else if self.busy.is_some() {
            Allowed::No(BUSY)
        } else {
            Allowed::Yes
        }
    }

    /// Begin exporting the stems of `path`. Returns `false` when Export
    /// stems cannot be pressed on it.
    pub fn begin_stems(&mut self, path: &Path) -> bool {
        let Some(row) = self.row(path) else {
            return false;
        };
        if !row.exportable || self.stems() != Allowed::Yes {
            return false;
        }
        self.busy = Some(Busy::ExportingStems(path.to_path_buf()));
        self.progress = Some(0);
        self.message = None;
        true
    }

    /// The stem export that runs is at `percent`. Returns whether that
    /// changes what is shown.
    pub fn stem_progress(&mut self, percent: u8) -> bool {
        if !matches!(self.busy, Some(Busy::ExportingStems(_))) {
            return false;
        }
        let percent = Some(percent.min(100));
        let changed = self.progress != percent;
        self.progress = percent;
        changed
    }

    /// Whether the stems of `path` are being exported.
    pub fn is_exporting_stems(&self, path: &Path) -> bool {
        matches!(&self.busy, Some(Busy::ExportingStems(busy)) if busy == path)
    }

    /// The conversion, export or deletion ended; `outcome` says how.
    pub fn finish(&mut self, outcome: Outcome) {
        self.busy = None;
        self.progress = None;
        self.message = Some(outcome);
    }

    /// Whether `path` is being converted.
    pub fn is_converting(&self, path: &Path) -> bool {
        matches!(&self.busy, Some(Busy::Converting(busy)) if busy == path)
    }
}

/// The codecs, as the library labels them, that a conversion copies from a
/// Matroska or WebM recording into a classic MP4 (ADR-0177).
const CLASSIC_CODECS: [&str; 5] = ["av01", "avc1", "hvc1", "mp4a", "Opus"];

/// The row of `entry`, read at `now`, said in `language`.
pub fn row(entry: &LibraryEntry, now: SystemTime, language: Language) -> Row {
    let mut details = vec![entry.modified.map_or_else(
        || text(Key::LibraryDateUnknown, language).to_owned(),
        |at| age(at, now, language),
    )];
    if let Some((width, height)) = entry.pixels {
        details.push(format!("{width} × {height}"));
    }
    if let Some(duration) = entry.duration {
        details.push(language.number(plain_duration(duration)));
    }
    if let Some(bytes) = entry.bytes {
        details.push(language.number(plain_bytes(bytes)));
    }
    if let Some(container) = entry.container {
        details.push(container_label(container, language).to_owned());
    }
    if entry.brought.is_some() {
        details.push(text(Key::LibraryBrought, language).to_owned());
    }
    let mut summary = details[..1].to_vec();
    summary.extend(entry.bytes.map(|bytes| language.number(plain_bytes(bytes))));
    let badge = match entry.pixels {
        Some((width, height)) => Some(format!("{width} × {height}")),
        None => entry.duration.map(clock),
    };
    let tracks_unread = entry.video_tracks == 0 && entry.audio_tracks == 0;
    Row {
        path: entry.path.clone(),
        name: entry.name.clone().into(),
        details: details.join(" · ").into(),
        summary: summary.join(" · ").into(),
        badge: badge.map(Into::into),
        state: state_label(entry.state),
        cuttable: entry.state == LibraryState::Complete
            && entry.pixels.is_none()
            && entry.video_tracks > 0,
        convertible: entry.state == LibraryState::Complete
            && match entry.container {
                Some(Container::FMp4) => true,
                Some(Container::Mkv | Container::WebM) => {
                    entry.video_tracks > 0
                        && entry
                            .codecs
                            .iter()
                            .all(|codec| CLASSIC_CODECS.contains(&codec.as_str()))
                }
                _ => false,
            },
        exportable: entry.state == LibraryState::Complete
            && match entry.container {
                Some(Container::Mp4 | Container::Mov) => entry.audio_tracks > 0 || tracks_unread,
                Some(Container::FMp4 | Container::Mkv) => entry.audio_tracks > 0,
                _ => false,
            },
        recording: entry.state == LibraryState::Recording,
        favourite: false,
        pixels: entry.pixels,
        duration: entry.duration,
    }
}

/// `at` as a clock reads it: `1:05`, `1:02:09`.
pub(in crate::views) fn clock(at: Duration) -> String {
    let seconds = at.as_secs();
    let (hours, minutes, seconds) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

/// The container as the list names it, in `language`. The names of the
/// formats are the same in every language; only the fragmented MP4 is
/// described.
pub fn container_label(container: Container, language: Language) -> &'static str {
    match container {
        Container::Mp4 => "MP4",
        Container::FMp4 => text(Key::LibraryFragmentedMp4, language),
        Container::Mkv => "Matroska",
        Container::WebM => "WebM",
        Container::Mov => "QuickTime",
    }
}

/// Where a file stands, when that is not simply finished.
fn state_label(state: LibraryState) -> Option<Key> {
    match state {
        LibraryState::Complete => None,
        LibraryState::Interrupted => Some(Key::LibraryInterrupted),
        LibraryState::Unreadable(_) => Some(Key::LibraryUnreadable),
        LibraryState::Recording => Some(Key::LibraryBeingRecorded),
        LibraryState::NewerVersion => Some(Key::LibraryNewerVersion),
        LibraryState::RepairedCopy => Some(Key::LibraryRepairedCopy),
    }
}

/// How long ago `at` was, from `now`, in `language`: minutes and hours on
/// the day, then days for a week, then the date. The date is the UTC
/// calendar date: the interface has no time zone of its own yet.
pub fn age(at: SystemTime, now: SystemTime, language: Language) -> String {
    let elapsed = now.duration_since(at).unwrap_or(Duration::ZERO).as_secs();
    let count = |key, count: u64| fill(key, language, &[("count", &count.to_string())]);
    match elapsed {
        0..60 => text(Key::LibraryJustNow, language).to_owned(),
        60..3_600 => count(Key::LibraryMinutesAgo, elapsed / 60),
        3_600..86_400 => count(Key::LibraryHoursAgo, elapsed / 3_600),
        86_400..172_800 => text(Key::LibraryYesterday, language).to_owned(),
        172_800..604_800 => count(Key::LibraryDaysAgo, elapsed / 86_400),
        _ => date(at),
    }
}

/// `at`'s UTC calendar date, `2026-12-22`.
fn date(at: SystemTime) -> String {
    let days = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() / 86_400);
    let (year, month, day) = civil_from_days(i64::try_from(days).unwrap_or(0));
    format!("{year:04}-{month:02}-{day:02}")
}

/// The proleptic Gregorian date of `days` after 1970-01-01 (Howard
/// Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (
        year,
        u32::try_from(month).unwrap_or(1),
        u32::try_from(day).unwrap_or(1),
    )
}

/// The file's name, for messages: never its folder.
pub fn name_of(path: &Path) -> String {
    display_name(path)
}

/// How the stem export of `source` ended with `result`: the files and
/// their folder, each track left out and why, or why nothing was written.
/// It is said in the language of the moment it is drawn.
pub fn stems_message(source: &Path, result: &Result<StemsExported, StemFailure>) -> Outcome {
    match result {
        Ok(done) => Outcome::StemsExported {
            count: done.files.len(),
            folder: name_of(&done.folder),
            skipped: done
                .skipped
                .iter()
                .map(|(track, reason)| (track.clone(), reason.to_string()))
                .collect(),
        },
        Err(StemFailure::Stems(StemError::Cancelled)) => Outcome::StemsCancelled,
        Err(failure) => Outcome::StemsNotExported {
            name: name_of(source),
            failure: failure.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::recording_library::BroughtClip;

    use super::*;

    #[test]
    fn the_stem_export_says_which_tracks_it_can_and_cannot_write() {
        // `StemCodecs` of the app decodes these two and refuses the others.
        for language in [Language::English, Language::French] {
            let hint = text(STEMS_HINT, language);
            for codec in ["AAC", "PCM", "Opus", "FLAC"] {
                assert!(hint.contains(codec), "{codec}: {hint}");
            }
        }
        let hint = text(STEMS_HINT, Language::English);
        assert!(hint.contains("Opus and FLAC tracks are left out"), "{hint}");
    }

    const NOW: Duration = Duration::from_secs(1_798_000_000);

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + NOW
    }

    fn entry(name: &str, state: LibraryState, container: Container) -> LibraryEntry {
        LibraryEntry {
            path: Path::new("Videos").join(name),
            name: name.to_owned(),
            container: Some(container),
            bytes: Some(412_000_000),
            modified: Some(now() - Duration::from_secs(7_200)),
            duration: Some(Duration::from_secs(125)),
            video_tracks: 1,
            audio_tracks: 1,
            codecs: vec!["avc1".to_owned(), "Opus".to_owned()],
            state,
            copy_of: None,
            made_here: true,
            brought: None,
            pixels: None,
        }
    }

    fn library(entries: Vec<LibraryEntry>) -> Library {
        Library {
            folder: PathBuf::from("Videos"),
            entries,
            unreadable_folders: 0,
        }
    }

    fn read(model: &mut LibraryModel, entries: Vec<LibraryEntry>, abilities: Abilities) {
        let read = model.begin_read();
        assert!(model.apply_read(read, ReadAnswer::Listed(library(entries)), abilities, now()));
    }

    const ALL: Abilities = Abilities {
        convert: true,
        delete: Deletion::ToTrash,
        stems: true,
        favourites: true,
    };

    #[test]
    fn a_card_says_when_how_large_and_how_long_it_plays() {
        let mut video = entry("Clip.mp4", LibraryState::Complete, Container::FMp4);
        let card = row(&video, now(), Language::English);
        assert_eq!(card.summary.as_ref(), "2 h ago · 412 MB");
        assert_eq!(card.badge.as_deref(), Some("2:05"));
        video.pixels = Some((1920, 1080));
        video.bytes = None;
        let card = row(&video, now(), Language::English);
        assert_eq!(card.summary.as_ref(), "2 h ago");
        assert_eq!(card.badge.as_deref(), Some("1920 × 1080"));
    }

    #[test]
    fn the_search_and_the_period_narrow_the_rows() {
        let day = Duration::from_hours(24);
        let aged = |name: &str, days: u32| {
            let mut entry = entry(name, LibraryState::Complete, Container::Mp4);
            entry.modified = Some(now() - day * days);
            entry
        };
        let mut undated = aged("Undated Élan.mp4", 0);
        undated.modified = None;
        let mut model = LibraryModel::default();
        model.show_kind(LibraryKind::Recording);
        read(
            &mut model,
            vec![
                aged("Race one.mp4", 0),
                aged("Race two.mp4", 5),
                aged("Talk.mp4", 20),
                aged("Old race.mp4", 90),
                undated,
            ],
            ALL,
        );
        let names = |model: &LibraryModel| -> Vec<String> {
            model.rows.iter().map(|row| row.name.to_string()).collect()
        };
        for (period, count) in [
            (Period::Any, 5),
            (Period::Day, 1),
            (Period::Week, 2),
            (Period::Month, 3),
        ] {
            model.show_period(period);
            assert_eq!(model.rows.len(), count, "{period:?}");
        }
        model.show_period(Period::Any);
        model.search("RACE o");
        assert_eq!(
            names(&model),
            ["Race one.mp4", "Race two.mp4", "Old race.mp4"]
        );
        model.search("two race");
        assert_eq!(names(&model), ["Race two.mp4"]);
        model.search("élan");
        assert_eq!(names(&model), ["Undated Élan.mp4"]);
        model.search("nothing");
        assert_eq!(model.total(), 5);
        assert_eq!(
            model.placeholder(Language::English).as_deref(),
            Some(text(NO_RESULT, Language::English))
        );
        model.search("  ");
        assert_eq!(model.rows.len(), 5);
    }

    #[test]
    fn a_row_says_when_how_long_how_large_and_which_container() {
        let row = row(
            &entry("Clip.mp4", LibraryState::Complete, Container::FMp4),
            now(),
            Language::English,
        );
        assert_eq!(row.name.as_ref(), "Clip.mp4");
        assert_eq!(
            row.details.as_ref(),
            "2 h ago · 2 min 05 s · 412 MB · Fragmented MP4"
        );
        assert_eq!(row.state, None);
        assert!(row.convertible);
        assert!(!row.details.contains("Videos"));
    }

    #[test]
    fn a_clip_brought_from_another_program_is_a_clip_and_says_so() {
        let mut brought = entry("goal.mp4", LibraryState::Complete, Container::Mp4);
        brought.made_here = false;
        brought.brought = Some(BroughtClip {
            game: Some("Hades II".to_owned()),
        });
        let shown = row(&brought, now(), Language::English);
        assert!(shown.details.ends_with("From another program"), "{shown:?}");
        for (kind, count) in [(LibraryKind::Replay, 1), (LibraryKind::Recording, 0)] {
            let mut model = LibraryModel::default();
            model.show_kind(kind);
            read(&mut model, vec![brought.clone()], ALL);
            assert_eq!(model.rows.len(), count, "{kind:?}");
        }
        assert_eq!(brought.game(), Some("Hades II"));
    }

    #[test]
    fn a_kind_lists_only_what_open_record_made_of_it() {
        let recording = entry("Clip.mp4", LibraryState::Complete, Container::FMp4);
        let mut foreign = entry("Holiday.mp4", LibraryState::Complete, Container::Mp4);
        foreign.made_here = false;
        let replay = entry(
            "Replay 2026-12-22 14-03-05.mp4",
            LibraryState::Complete,
            Container::Mp4,
        );
        let mut shot = entry("Shot.png", LibraryState::Complete, Container::Mp4);
        shot.container = None;
        shot.duration = None;
        shot.pixels = Some((1920, 1080));
        let all = vec![recording, foreign, replay, shot];
        let mut model = LibraryModel::default();
        read(&mut model, all.clone(), ALL);
        assert_eq!(model.rows.len(), 4, "the dock lists the folder");
        for (kind, name, empty) in [
            (LibraryKind::Recording, "Clip.mp4", NO_RECORDINGS),
            (
                LibraryKind::Replay,
                "Replay 2026-12-22 14-03-05.mp4",
                NO_REPLAYS,
            ),
            (LibraryKind::Screenshot, "Shot.png", NO_SCREENSHOTS),
        ] {
            model.show_kind(kind);
            assert_eq!(model.rows.len(), 0);
            read(&mut model, all.clone(), ALL);
            let names: Vec<_> = model.rows.iter().map(|row| row.name.as_ref()).collect();
            assert_eq!(names, [name]);
            read(&mut model, Vec::new(), ALL);
            assert_eq!(
                model.placeholder(Language::English).as_deref(),
                Some(text(empty, Language::English))
            );
        }
        read(&mut model, all, ALL);
        assert_eq!(
            model.rows[0].details.as_ref(),
            "2 h ago · 1920 × 1080 · 412 MB"
        );
    }

    #[test]
    fn what_was_not_read_is_left_out_of_the_details() {
        let mut copy = entry(
            "Clip.recovered.mp4",
            LibraryState::RepairedCopy,
            Container::FMp4,
        );
        copy.bytes = None;
        copy.duration = None;
        copy.modified = None;
        copy.container = None;
        let row = row(&copy, now(), Language::English);
        assert_eq!(row.details.as_ref(), "Date unknown");
        assert_eq!(row.state, Some(Key::LibraryRepairedCopy));
        assert!(!row.convertible);
    }

    #[test]
    fn ages_read_plainly_then_turn_into_dates() {
        let ago = |seconds| {
            age(
                now() - Duration::from_secs(seconds),
                now(),
                Language::English,
            )
        };
        assert_eq!(ago(5), "Just now");
        assert_eq!(ago(180), "3 min ago");
        assert_eq!(ago(3 * 3_600), "3 h ago");
        assert_eq!(ago(30 * 3_600), "Yesterday");
        assert_eq!(ago(3 * 86_400), "3 days ago");
        assert_eq!(
            age(now() + Duration::from_secs(60), now(), Language::English),
            "Just now"
        );
        assert_eq!(date(SystemTime::UNIX_EPOCH), "1970-01-01");
        assert_eq!(
            date(SystemTime::UNIX_EPOCH + Duration::from_hours(264_384)),
            "2000-02-29"
        );
        assert_eq!(
            age(
                SystemTime::UNIX_EPOCH + Duration::from_hours(490_656),
                now(),
                Language::English
            ),
            "2025-12-22"
        );
    }

    #[test]
    fn only_what_a_classic_mp4_holds_is_offered_for_conversion() {
        for (state, container, offered) in [
            (LibraryState::Complete, Container::FMp4, true),
            (LibraryState::Complete, Container::Mp4, false),
            (LibraryState::Complete, Container::Mkv, true),
            (LibraryState::Complete, Container::WebM, true),
            (LibraryState::Interrupted, Container::FMp4, false),
            (LibraryState::Recording, Container::FMp4, false),
        ] {
            assert_eq!(
                row(&entry("Clip", state, container), now(), Language::English).convertible,
                offered,
                "{state:?} {container:?}"
            );
        }
        // A Matroska recording converts with the codecs a classic MP4
        // takes, and with no other.
        let matroska = |codecs: &[&str], state| {
            let mut entry = entry("Clip.mkv", state, Container::Mkv);
            entry.codecs = codecs.iter().map(|&codec| codec.to_owned()).collect();
            row(&entry, now(), Language::English).convertible
        };
        assert!(matroska(&["avc1", "mp4a", "mp4a"], LibraryState::Complete));
        assert!(matroska(&["av01"], LibraryState::Complete));
        assert!(!matroska(&["vp09", "mp4a"], LibraryState::Complete));
        assert!(!matroska(&["avc1", "mp4a"], LibraryState::Interrupted));
    }

    #[test]
    fn actions_without_their_port_say_why() {
        let mut model = LibraryModel::default();
        read(
            &mut model,
            vec![entry("Clip.mp4", LibraryState::Complete, Container::FMp4)],
            Abilities::default(),
        );
        let row = model.rows[0].clone();
        assert_eq!(model.convert(), Allowed::No(CONVERT_UNAVAILABLE));
        assert_eq!(model.delete(&row), Allowed::No(DELETE_UNAVAILABLE));
        assert!(!model.ask_delete(&row.path));
        assert!(!model.begin_convert(&row.path));
    }

    #[test]
    fn the_file_being_recorded_cannot_be_deleted() {
        let mut model = LibraryModel::default();
        read(
            &mut model,
            vec![entry("Live.mp4", LibraryState::Recording, Container::FMp4)],
            ALL,
        );
        let row = model.rows[0].clone();
        assert_eq!(model.delete(&row), Allowed::No(DELETE_RECORDING));
        assert!(!model.ask_delete(&row.path));
    }

    #[test]
    fn a_delete_asks_first_and_keep_drops_the_question() {
        let mut model = LibraryModel::default();
        read(
            &mut model,
            vec![entry("Clip.mp4", LibraryState::Complete, Container::FMp4)],
            ALL,
        );
        let path = model.rows[0].path.clone();
        assert!(model.ask_delete(&path));
        assert_eq!(model.keep(), Some(path.clone()));
        assert_eq!(model.confirm_delete(), None, "nothing is asked any more");
        assert!(model.ask_delete(&path));
        assert_eq!(model.confirm_delete(), Some(path.clone()));
        assert_eq!(model.busy, Some(Busy::Deleting(path.clone())));
        // One step at a time.
        let row = model.rows[0].clone();
        assert_eq!(model.delete(&row), Allowed::No(BUSY));
        assert_eq!(model.convert(), Allowed::No(BUSY));
        model.finish(Outcome::Deleted {
            name: "Clip.mp4".to_owned(),
        });
        assert_eq!(model.busy, None);
        assert_eq!(
            model.message(Language::English).as_deref(),
            Some(concat!(
                "Moved Clip.mp4 to the ",
                openrecord_application::recycle_bin_name!(),
                "."
            ))
        );
    }

    #[test]
    fn an_answer_to_an_older_read_is_dropped_and_a_stale_question_goes() {
        let mut model = LibraryModel::default();
        read(
            &mut model,
            vec![entry("Clip.mp4", LibraryState::Complete, Container::FMp4)],
            ALL,
        );
        let path = model.rows[0].path.clone();
        assert!(model.ask_delete(&path));
        let old = model.begin_read();
        let new = model.begin_read();
        assert!(!model.apply_read(old, ReadAnswer::NoFolder, ALL, now()));
        assert_eq!(model.rows.len(), 1);
        assert!(model.apply_read(new, ReadAnswer::Listed(library(Vec::new())), ALL, now()));
        assert_eq!(model.question, None);
        assert_eq!(model.placeholder(Language::English), Some(said(EMPTY)));
    }

    #[test]
    fn the_placeholder_says_why_the_list_is_empty() {
        let mut model = LibraryModel::default();
        assert_eq!(model.placeholder(Language::English), Some(said(READING)));
        assert!(!model.can_refresh());
        let read = model.begin_read();
        model.apply_read(read, ReadAnswer::NoFolder, ALL, now());
        assert_eq!(model.placeholder(Language::English), Some(said(NO_FOLDER)));
        assert!(model.can_refresh());
        let read = model.begin_read();
        model.apply_read(
            read,
            ReadAnswer::Problem("The recordings could not be listed: denied.".to_owned()),
            ALL,
            now(),
        );
        assert_eq!(
            model.placeholder(Language::French).as_deref(),
            Some("The recordings could not be listed: denied."),
            "a port's sentence is shown as it came"
        );
        model.unavailable();
        assert_eq!(model.folder, None, "nothing to open");
        assert_eq!(
            model.placeholder(Language::English),
            Some(said(UNAVAILABLE))
        );
    }

    fn said(key: Key) -> SharedString {
        text(key, Language::English).into()
    }

    #[test]
    fn the_rows_and_the_messages_speak_french_and_follow_a_change() {
        let mut model = LibraryModel::default();
        read(
            &mut model,
            vec![entry(
                "Clip.mp4",
                LibraryState::Interrupted,
                Container::FMp4,
            )],
            ALL,
        );
        assert_eq!(
            model.rows[0].details.as_ref(),
            "2 h ago · 2 min 05 s · 412 MB · Fragmented MP4"
        );
        model.speak(Language::French);
        assert_eq!(
            model.rows[0].details.as_ref(),
            "Il y a 2\u{a0}h · 2 min 05 s · 412 MB · MP4 fragmenté"
        );
        assert_eq!(model.rows[0].state, Some(Key::LibraryInterrupted));
        // A later read keeps the language.
        read(
            &mut model,
            vec![entry("Clip.mp4", LibraryState::Complete, Container::Mkv)],
            ALL,
        );
        assert!(model.rows[0].details.starts_with("Il y a 2\u{a0}h"));
        let ago = |seconds| {
            age(
                now() - Duration::from_secs(seconds),
                now(),
                Language::French,
            )
        };
        assert_eq!(ago(5), "À l’instant");
        assert_eq!(ago(180), "Il y a 3\u{a0}min");
        assert_eq!(ago(30 * 3_600), "Hier");
        assert_eq!(ago(3 * 86_400), "Il y a 3\u{a0}jours");
        model.finish(Outcome::NotDeleted {
            name: "Clip.mp4".to_owned(),
            reason: "access denied".to_owned(),
        });
        assert_eq!(
            model.message(Language::French).as_deref(),
            Some("Impossible de supprimer Clip.mp4\u{a0}: access denied")
        );
        model.unavailable();
        assert_eq!(
            model.placeholder(Language::French).as_deref(),
            Some("La bibliothèque des enregistrements n’est pas disponible dans cette version.")
        );
    }

    #[test]
    fn finished_recordings_with_sound_offer_their_stems() {
        for (state, container, audio, offered) in [
            (LibraryState::Complete, Container::FMp4, 1, true),
            (LibraryState::Complete, Container::Mp4, 6, true),
            (LibraryState::Complete, Container::Mov, 2, true),
            (LibraryState::Complete, Container::Mkv, 3, true),
            (LibraryState::Complete, Container::WebM, 1, false),
            (LibraryState::Complete, Container::Mkv, 0, false),
            (LibraryState::Interrupted, Container::Mkv, 2, false),
            (LibraryState::Recording, Container::FMp4, 2, false),
        ] {
            let mut recording = entry("Clip", state, container);
            recording.audio_tracks = audio;
            assert_eq!(
                row(&recording, now(), Language::English).exportable,
                offered,
                "{state:?} {container:?} {audio}"
            );
        }
        // As the library lists a recording finished in place (ADR-0264):
        // whole, its tracks not read.
        for (state, container, offered) in [
            (LibraryState::Complete, Container::Mp4, true),
            (LibraryState::Complete, Container::Mov, true),
            (LibraryState::Complete, Container::FMp4, false),
            (LibraryState::Interrupted, Container::Mov, false),
        ] {
            let mut unread = entry("Clip", state, container);
            (unread.video_tracks, unread.audio_tracks) = (0, 0);
            unread.codecs.clear();
            assert_eq!(
                row(&unread, now(), Language::English).exportable,
                offered,
                "{state:?} {container:?}, tracks not read"
            );
        }
    }

    #[test]
    fn a_stem_export_runs_alone_and_reports_its_progress() {
        let mut model = LibraryModel::default();
        read(
            &mut model,
            vec![entry("Clip.mkv", LibraryState::Complete, Container::Mkv)],
            Abilities {
                stems: false,
                ..ALL
            },
        );
        let path = model.rows[0].path.clone();
        assert_eq!(model.stems(), Allowed::No(STEMS_UNAVAILABLE));
        assert!(!model.begin_stems(&path));

        model.abilities = ALL;
        assert!(model.begin_stems(&path));
        assert!(model.is_exporting_stems(&path));
        assert_eq!(model.progress, Some(0));
        let row = model.rows[0].clone();
        assert_eq!(model.stems(), Allowed::No(BUSY));
        assert_eq!(model.convert(), Allowed::No(BUSY));
        assert_eq!(
            model.delete(&row),
            Allowed::No(BUSY),
            "never under an export"
        );
        assert!(model.stem_progress(42));
        assert!(!model.stem_progress(42), "the same figure draws nothing");
        assert_eq!(model.progress, Some(42));
        model.finish(Outcome::StemsCancelled);
        assert_eq!((model.busy.clone(), model.progress), (None, None));
        assert!(!model.stem_progress(50), "no export runs");
    }

    #[test]
    fn the_stem_message_names_the_folder_and_every_track_left_out() {
        use openrecord_application::ports::remux::stems::StemRefusal;

        let source = Path::new("Videos").join("Show.mkv");
        let folder = Path::new("Videos").join("Show stems");
        let done = StemsExported {
            source: source.clone(),
            folder: folder.clone(),
            files: vec![folder.join("Mic.wav"), folder.join("Game.wav")],
            bytes: 10,
            skipped: vec![(
                "Old".to_owned(),
                StemRefusal::NoDecoder {
                    codec: "FLAC".into(),
                },
            )],
        };
        assert_eq!(
            stems_message(&source, &Ok(done.clone())).say(Language::English),
            "Exported 2 stems to Show stems. Skipped Old: Open Record cannot decode FLAC tracks yet."
        );
        let french = stems_message(&source, &Ok(done.clone())).say(Language::French);
        let one = StemsExported {
            files: vec![folder.join("Mic.wav")],
            skipped: Vec::new(),
            ..done
        };
        assert_eq!(
            stems_message(&source, &Ok(one)).say(Language::English),
            "Exported 1 stem to Show stems."
        );
        assert_eq!(
            stems_message(&source, &Err(StemFailure::Stems(StemError::Cancelled)))
                .say(Language::English),
            "The export was cancelled; nothing was left behind."
        );
        let full = stems_message(
            &source,
            &Err(StemFailure::NotEnoughSpace {
                available: 1,
                needed: 2,
            }),
        )
        .say(Language::English);
        assert_eq!(
            full,
            "Could not export the stems of Show.mkv: There is not enough free disk space to export the stems."
        );
        assert!(!full.contains("Videos"));
        assert_eq!(
            french,
            "2\u{a0}pistes exportées dans Show stems. Old ignorée\u{a0}: Open Record ne \
             sait pas encore décoder les pistes FLAC."
        );
    }

    #[test]
    fn the_rows_follow_the_order_and_the_filter_chosen() {
        let mut model = LibraryModel::default();
        let mut big = entry("b.mp4", LibraryState::Complete, Container::FMp4);
        big.bytes = Some(900);
        big.modified = Some(now() - Duration::from_secs(60));
        let mut copy = entry(
            "a.recovered.mp4",
            LibraryState::RepairedCopy,
            Container::FMp4,
        );
        copy.bytes = Some(10);
        let live = entry("c.mp4", LibraryState::Recording, Container::FMp4);
        read(&mut model, vec![copy, big, live], ALL);
        let names = |model: &LibraryModel| -> Vec<String> {
            model.rows.iter().map(|row| row.name.to_string()).collect()
        };
        assert_eq!(names(&model), ["b.mp4", "a.recovered.mp4", "c.mp4"]);
        model.next_order();
        assert_eq!(model.order, LibraryOrder::Oldest);
        assert_eq!(names(&model), ["a.recovered.mp4", "c.mp4", "b.mp4"]);

        let b = model.rows[2].path.clone();
        assert!(model.ask_delete(&b));
        model.next_filter();
        assert_eq!(model.filter, LibraryFilter::Finished);
        assert_eq!(names(&model), ["b.mp4"]);
        assert_eq!(
            model.question,
            Some(b),
            "the file asked about is still shown"
        );
        model.next_filter();
        assert_eq!(names(&model), ["a.recovered.mp4"]);
        assert_eq!(model.question, None, "a question about a hidden file goes");
        model.next_filter();
        assert_eq!(model.rows, Vec::new());
        assert_eq!(
            model.placeholder(Language::English).as_deref(),
            Some(text(NO_MATCH, Language::English)),
            "a filter that hides everything says so, not that the folder is empty"
        );

        // A new read keeps the order and the filter.
        read(&mut model, Vec::new(), ALL);
        assert_eq!(model.filter, LibraryFilter::NeedsAttention);
        assert_eq!(
            model.placeholder(Language::English).as_deref(),
            Some(text(EMPTY, Language::English))
        );
    }

    #[test]
    fn delete_waits_for_a_recycle_bin_on_this_system() {
        let mut model = LibraryModel::default();
        read(
            &mut model,
            vec![entry("Clip.mp4", LibraryState::Complete, Container::FMp4)],
            Abilities {
                delete: Deletion::NoTrash,
                ..ALL
            },
        );
        let row = model.rows[0].clone();
        assert_eq!(model.delete(&row), Allowed::No(TRASH_UNAVAILABLE));
        assert!(!model.ask_delete(&row.path));
    }

    #[test]
    fn a_file_gone_from_its_folder_is_said_by_name() {
        let said = Outcome::Missing {
            name: "Clip.mp4".to_owned(),
        }
        .say(Language::English);
        assert!(said.contains("Clip.mp4"), "{said}");
        assert!(!said.contains("Videos"), "{said}");
    }
}
