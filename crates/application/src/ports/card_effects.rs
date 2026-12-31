//! The effects plugins have for the graphics card (ADR-0455), as the
//! plugin host gives them to [`CardEffects`](crate::services::card_effects::CardEffects).

use std::fmt;
use std::sync::Arc;
use std::time::SystemTime;

use openrecord_domain::plugin::effect::EffectDescription;
use openrecord_domain::plugin::PluginId;

/// What an effect is made of.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectSource {
    /// Its passes and what the user sets.
    pub description: EffectDescription,
    /// Its shaders in WGSL, by place.
    pub shaders: Vec<Arc<str>>,
}

/// An installed plugin that is an effect.
#[derive(Debug, Clone, PartialEq)]
pub struct InstalledEffect {
    /// The plugin.
    pub plugin: PluginId,
    /// Its name.
    pub name: String,
    /// How it describes itself, turned on or not; `None` when its files
    /// cannot be read.
    pub described: Option<EffectDescription>,
    /// The effect, while the plugin is turned on.
    pub on: Option<EffectSource>,
}

/// What tells that a file changed: its size and when it was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    /// In bytes.
    pub bytes: u64,
    /// When it was last written, where the system says so.
    pub written: Option<SystemTime>,
}

/// The effects of the installed plugins, and the shaders of the user's own.
/// Every call reads files: not for a thread that draws, nor for that of the
/// interface.
pub trait CardEffectPlugins: fmt::Debug + Send + Sync {
    /// All of them.
    fn card_effects(&self) -> Vec<InstalledEffect>;

    /// What tells whether the user's `file` changed; `None` when it is not
    /// there.
    fn stamp(&self, file: &str) -> Option<FileStamp>;

    /// The WGSL of the user's `file`; `None` when it cannot be read, is no
    /// text or is longer than a shader may be.
    fn shader(&self, file: &str) -> Option<Arc<str>>;
}
