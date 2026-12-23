//! The sound of the plugins that run, for plugin inputs of the routing
//! (ADR-0342).

use std::fmt;
use std::sync::Arc;

use openrecord_domain::plugin::PluginId;

/// Why a plugin gives no sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginSoundRefusal {
    /// It does not run, or provides no sound; what it was asked before is
    /// lost.
    NotRunning,
    /// It has not given what it was asked already: nothing more was
    /// asked.
    Behind,
}

/// A block of a plugin's sound.
#[derive(Debug, Clone, PartialEq)]
pub struct PluginSoundBlock {
    /// Samples per second.
    pub sample_rate: u32,
    /// Channels, 1 to 8, interleaved in `samples`.
    pub channels: u8,
    /// The samples, all finite; none when the block is silent.
    pub samples: Vec<f32>,
}

/// Where a plugin that provides sound stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginSoundState {
    /// It runs.
    Running,
    /// It is starting.
    Starting,
    /// The user turned it off, or it was not started in this run.
    Off,
    /// It stopped by a fault: it starts again on its own, or was turned
    /// off after too many.
    Stopped,
}

/// An installed plugin that provides sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginSoundSource {
    /// The plugin.
    pub plugin: PluginId,
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub state: PluginSoundState,
    /// Blocks of its sound that were not ready when they were due since
    /// Open Record started: silence was played in their place.
    pub late: u64,
}

/// What plugins give to hear. Nothing here waits for a plugin, and
/// nothing is for the audio thread: a thread between the two asks ahead
/// and takes what is due.
pub trait PluginSounds: Send + Sync + fmt::Debug {
    /// The installed plugins that provide sound. Reads files: not for the
    /// thread of the interface.
    fn sources(&self) -> Vec<PluginSoundSource>;

    /// Ask `plugin` for its next `ms` milliseconds; the number to take
    /// them with. Growing with each block asked.
    ///
    /// # Errors
    ///
    /// [`PluginSoundRefusal`] when it was not asked.
    fn ask(&self, plugin: &PluginId, ms: u32) -> Result<u64, PluginSoundRefusal>;

    /// Take the block asked for as `number`, and forget those before it;
    /// `None` while the plugin makes it.
    ///
    /// # Errors
    ///
    /// [`PluginSoundRefusal::NotRunning`] when it will never come.
    fn take(
        &self,
        plugin: &PluginId,
        number: u64,
    ) -> Result<Option<PluginSoundBlock>, PluginSoundRefusal>;

    /// Count a block of `plugin` that was not ready when it was due.
    fn count_late(&self, plugin: &PluginId);
}

/// No plugin gives any sound: a build or a test without a plugin host.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPluginSounds;

impl NoPluginSounds {
    /// It, shared.
    #[must_use]
    pub fn shared() -> Arc<dyn PluginSounds> {
        Arc::new(Self)
    }
}

impl PluginSounds for NoPluginSounds {
    fn sources(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn ask(&self, _: &PluginId, _: u32) -> Result<u64, PluginSoundRefusal> {
        Err(PluginSoundRefusal::NotRunning)
    }

    fn take(&self, _: &PluginId, _: u64) -> Result<Option<PluginSoundBlock>, PluginSoundRefusal> {
        Err(PluginSoundRefusal::NotRunning)
    }

    fn count_late(&self, _: &PluginId) {}
}
