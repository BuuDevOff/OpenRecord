//! The effects plugins have for the graphics card (ADR-0455), as the
//! plugin host gives them to [`CardEffects`](crate::services::card_effects::CardEffects).

use std::fmt;
use std::sync::Arc;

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
    /// The effect, while the plugin is turned on.
    pub on: Option<EffectSource>,
}

/// The effects of the installed plugins.
pub trait CardEffectPlugins: fmt::Debug + Send + Sync {
    /// All of them. Reads files: not for a thread that draws, nor for that
    /// of the interface.
    fn card_effects(&self) -> Vec<InstalledEffect>;
}
