//! The audio effects of the plugins that run, for the effect chains of the
//! mixer (ADR-0449).

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::plugin::PluginId;

use super::plugin_sounds::{PluginSoundRefusal, PluginSoundSource};

/// Sound to process in place.
#[derive(Debug)]
pub struct EffectBlock<'a> {
    /// Samples per second.
    pub sample_rate: u32,
    /// Channels, 1 to 8, interleaved in `samples`.
    pub channels: u8,
    /// The samples.
    pub samples: &'a mut [f32],
}

/// What plugins do to the sound of the mixer. Nothing here is for the
/// audio thread: a thread between the two waits for the plugin.
pub trait PluginEffects: Send + Sync + fmt::Debug {
    /// The installed plugins that make an effect. Reads files: not for the
    /// thread of the interface.
    fn effects(&self) -> Vec<PluginSoundSource>;

    /// Have `plugin` process `block`, the next one of `place`, waiting at
    /// most `patience`. A place is one effect of one chain: a plugin used
    /// in two keeps them apart by it.
    ///
    /// # Errors
    ///
    /// [`PluginSoundRefusal`] when it did not; the samples are then as they
    /// were.
    fn process(
        &self,
        plugin: &PluginId,
        place: u32,
        block: EffectBlock<'_>,
        patience: Duration,
    ) -> Result<(), PluginSoundRefusal>;

    /// `place` is gone: `plugin` can forget it.
    fn end(&self, plugin: &PluginId, place: u32);

    /// Count `blocks` of `plugin` that had not come back when they were
    /// due.
    fn count_late(&self, plugin: &PluginId, blocks: u64);
}

/// No plugin makes an effect: a build or a test without a plugin host.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoPluginEffects;

impl NoPluginEffects {
    /// It, shared.
    #[must_use]
    pub fn shared() -> Arc<dyn PluginEffects> {
        Arc::new(Self)
    }
}

impl PluginEffects for NoPluginEffects {
    fn effects(&self) -> Vec<PluginSoundSource> {
        Vec::new()
    }

    fn process(
        &self,
        _: &PluginId,
        _: u32,
        _: EffectBlock<'_>,
        _: Duration,
    ) -> Result<(), PluginSoundRefusal> {
        Err(PluginSoundRefusal::NotRunning)
    }

    fn end(&self, _: &PluginId, _: u32) {}

    fn count_late(&self, _: &PluginId, _: u64) {}
}
