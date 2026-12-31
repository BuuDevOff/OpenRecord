//! Scenes brought from another program (ADR-0425).
//!
//! OBS Studio and Streamlabs Desktop keep their scenes in files of their
//! own. An adapter reads one and gives a collection of ours, with what it
//! could not bring, by name: the user has to know what is left to do.
//!
//! Names are the user's own, and a window's holds its title: they are shown
//! and never logged. Addresses, paths and identifiers of devices are in no
//! note.

use std::path::PathBuf;

use openrecord_domain::source::CaptureTarget;

use super::scene_report::ImportLine;
use super::scenes::SceneDocument;

/// A program whose scenes can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OtherProgram {
    /// OBS Studio.
    ObsStudio,
    /// Streamlabs Desktop, once called Streamlabs OBS.
    Streamlabs,
}

impl OtherProgram {
    /// The name of the program, the same in every language.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::ObsStudio => "OBS Studio",
            Self::Streamlabs => "Streamlabs",
        }
    }
}

/// What an import did not bring of a source or of a scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ImportLoss {
    /// The source captures a sound: sounds are set in the mixer here.
    Sound,
    /// Open Record has no source of this kind.
    Unknown,
    /// The display, the window or the camera was not found: it has to be
    /// chosen again.
    Target,
    /// Its file, its address or its text could not be used: it has to be
    /// set again.
    Content,
    /// A filter was left out.
    Filters,
    /// Something of how it is drawn has no equal here: a blend mode, a
    /// crop, a transform.
    Look,
}

impl ImportLoss {
    /// Every loss, the most important first.
    pub const ALL: [Self; 6] = [
        Self::Target,
        Self::Content,
        Self::Sound,
        Self::Unknown,
        Self::Filters,
        Self::Look,
    ];
}

/// One thing an import did not bring.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImportNote {
    /// The name of the source or of the scene, as the user gave it.
    pub name: String,
    /// What is missing of it.
    pub loss: ImportLoss,
}

/// A collection read from a file.
#[derive(Debug, Clone, PartialEq)]
pub struct SceneImport {
    /// The collection.
    pub document: SceneDocument,
    /// The program that wrote the file, or `None` when it is ours.
    pub program: Option<OtherProgram>,
    /// What was not brought; empty for a file of ours.
    pub notes: Vec<ImportNote>,
    /// What became of each thing of the file (ADR-0457); empty for a file
    /// of ours.
    pub lines: Vec<ImportLine>,
}

impl From<SceneDocument> for SceneImport {
    /// A file of ours: nothing is lost.
    fn from(document: SceneDocument) -> Self {
        Self {
            document,
            program: None,
            notes: Vec::new(),
            lines: Vec::new(),
        }
    }
}

/// A collection another program keeps on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundCollection {
    /// The program.
    pub program: OtherProgram,
    /// Its file, read with
    /// [`SceneCollectionFiles::read_import`](super::scenes::SceneCollectionFiles::read_import).
    /// It holds the user's name: never logged.
    pub path: PathBuf,
}

/// Finds, among what this computer has, what another program's file names.
///
/// Calls may block: the import runs off the UI thread.
pub trait OtherProgramDevices: Send + Sync {
    /// The display the system names `interface`.
    fn display(&self, interface: &str) -> Option<CaptureTarget>;

    /// The camera the system names `interface`.
    fn camera(&self, interface: &str) -> Option<CaptureTarget>;

    /// The window of class `class` of the program `image`, titled `title`
    /// when the file was written. It need not be open.
    fn window(&self, title: &str, class: &str, image: &str) -> Option<CaptureTarget>;

    /// The game that fills the screen, whichever it is.
    fn game(&self) -> Option<CaptureTarget>;
}

/// Finds nothing: every display, window and camera is to be chosen again.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoOtherProgramDevices;

impl OtherProgramDevices for NoOtherProgramDevices {
    fn display(&self, _interface: &str) -> Option<CaptureTarget> {
        None
    }

    fn camera(&self, _interface: &str) -> Option<CaptureTarget> {
        None
    }

    fn window(&self, _title: &str, _class: &str, _image: &str) -> Option<CaptureTarget> {
        None
    }

    fn game(&self) -> Option<CaptureTarget> {
        None
    }
}
