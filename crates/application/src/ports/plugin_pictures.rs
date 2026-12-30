//! The pictures of the plugins that run, for plugin sources (ADR-0306).

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::plugin::settings::{SettingValues, SourceSetting};
use openrecord_domain::plugin::PluginId;
use openrecord_media_core::VideoFrame;

/// A plugin as one source shows it: with what the user set there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginView {
    /// The plugin.
    pub plugin: PluginId,
    /// What the user set, by key; a setting left out has its first value.
    pub settings: SettingValues,
}

/// What a plugin shows.
#[derive(Debug, Clone)]
pub enum PluginPicture {
    /// It does not run: it is not installed, is off, or stopped.
    NotRunning,
    /// It runs and has shown nothing yet, or shows an empty text.
    Nothing,
    /// A picture it drew.
    Frame(VideoFrame),
    /// A text for Open Record to draw.
    Text(Arc<str>),
}

/// Why a picture the user chose for a setting cannot be given to a plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PictureProblem {
    /// It is not there, or cannot be read.
    NotFound,
    /// It is not a picture of a kind plugins are given.
    NotAPicture,
    /// Its file is larger than 16 MiB.
    TooLarge,
}

/// What plugins show. Every call but [`Self::picture_problem`] returns at
/// once: it reads what is there and never waits for a plugin.
pub trait PluginPictures: Send + Sync + fmt::Debug {
    /// What `view` shows, and a number that changes whenever it does.
    fn shown(&self, view: &PluginView) -> (u64, PluginPicture);

    /// Ask for the picture of `view` at `time`, a clock that only goes
    /// forward. Asked at each frame of whoever shows it: ignored while
    /// the plugin does not run or still draws the picture before.
    fn want(&self, view: &PluginView, time: Duration);

    /// What `plugin` lets the user set on each source that shows it; none
    /// while it does not run.
    fn settings(&self, plugin: &PluginId) -> Vec<SourceSetting>;

    /// Why the picture `file` cannot be given to a plugin, if it cannot.
    /// Looks at the file, so it may block on the disk or the network: never
    /// on the interface's thread or while drawing.
    fn picture_problem(&self, file: &Path) -> Option<PictureProblem> {
        let _ = file;
        None
    }
}

/// Why a plugin source is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginSourceProblem {
    /// No plugin is chosen, or its identifier is not one.
    NotChosen,
    /// This build, or this view, has no plugins.
    NotInThisBuild,
    /// The plugin does not run.
    NotRunning,
    /// The text it shows could not be drawn.
    TextNotDrawn,
}

impl PluginSourceProblem {
    /// Every problem.
    pub const ALL: [Self; 4] = [
        Self::NotChosen,
        Self::NotInThisBuild,
        Self::NotRunning,
        Self::TextNotDrawn,
    ];

    /// The problem in a sentence, in English: the interface says it in
    /// the user's language.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NotChosen => "Choose a plugin.",
            Self::NotInThisBuild => "This build cannot show plugins.",
            Self::NotRunning => "This plugin is not running. Turn it on in Settings > Plugins.",
            Self::TextNotDrawn => "The plugin's text could not be drawn.",
        }
    }

    /// The problem [`Self::reason`] says as `reason`.
    #[must_use]
    pub fn of_reason(reason: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|problem| problem.reason() == reason)
    }
}
