//! The sound and the effects of the plugins, for the audio engine
//! (ADR-0342, ADR-0449).
//!
//! The engine is built before the plugin host is: it holds the shared
//! [`AppPluginSounds`], where no plugin runs until [`follow`] gives it the
//! runtime of the run. Settings > Audio lists the plugins through it too.

use std::sync::{Arc, OnceLock, PoisonError, RwLock, Weak};
use std::time::Duration;

use openrecord_application::ports::plugin_effects::{EffectBlock, PluginEffects};
use openrecord_application::ports::plugin_sounds::{
    PluginSoundBlock, PluginSoundRefusal, PluginSoundSource, PluginSounds,
};
use openrecord_domain::plugin::PluginId;
use openrecord_plugins::runtime::PluginRuntime;

/// The plugins of the app, once its host is open.
#[derive(Debug, Default)]
struct AppPluginSounds {
    /// Not kept alive by this: the plugins are stopped when the app drops
    /// its runtime.
    runtime: RwLock<Weak<PluginRuntime>>,
}

impl AppPluginSounds {
    fn runtime(&self) -> Result<Arc<PluginRuntime>, PluginSoundRefusal> {
        let runtime = self.runtime.read().unwrap_or_else(PoisonError::into_inner);
        runtime.upgrade().ok_or(PluginSoundRefusal::NotRunning)
    }
}

impl PluginSounds for AppPluginSounds {
    fn sources(&self) -> Vec<PluginSoundSource> {
        self.runtime()
            .map_or_else(|_| Vec::new(), |runtime| runtime.sources())
    }

    fn ask(&self, plugin: &PluginId, ms: u32) -> Result<u64, PluginSoundRefusal> {
        self.runtime()?.ask(plugin, ms)
    }

    fn take(
        &self,
        plugin: &PluginId,
        number: u64,
    ) -> Result<Option<PluginSoundBlock>, PluginSoundRefusal> {
        self.runtime()?.take(plugin, number)
    }

    fn count_late(&self, plugin: &PluginId) {
        if let Ok(runtime) = self.runtime() {
            PluginSounds::count_late(runtime.as_ref(), plugin);
        }
    }
}

impl PluginEffects for AppPluginSounds {
    fn effects(&self) -> Vec<PluginSoundSource> {
        self.runtime()
            .map_or_else(|_| Vec::new(), |runtime| runtime.effects())
    }

    fn process(
        &self,
        plugin: &PluginId,
        place: u32,
        block: EffectBlock<'_>,
        patience: Duration,
    ) -> Result<(), PluginSoundRefusal> {
        self.runtime()?.process(plugin, place, block, patience)
    }

    fn end(&self, plugin: &PluginId, place: u32) {
        if let Ok(runtime) = self.runtime() {
            runtime.end(plugin, place);
        }
    }

    fn count_late(&self, plugin: &PluginId, blocks: u64) {
        if let Ok(runtime) = self.runtime() {
            PluginEffects::count_late(runtime.as_ref(), plugin, blocks);
        }
    }
}

fn app_sounds() -> &'static Arc<AppPluginSounds> {
    static SOUNDS: OnceLock<Arc<AppPluginSounds>> = OnceLock::new();
    SOUNDS.get_or_init(Arc::default)
}

/// The sound of the app's plugins. Starts nothing.
pub(crate) fn shared() -> Arc<dyn PluginSounds> {
    Arc::clone(app_sounds()) as Arc<dyn PluginSounds>
}

/// The effects of the app's plugins. Starts nothing.
pub(crate) fn effects() -> Arc<dyn PluginEffects> {
    Arc::clone(app_sounds()) as Arc<dyn PluginEffects>
}

/// Hear the plugins of `runtime` from now on.
pub(crate) fn follow(runtime: &Arc<PluginRuntime>) {
    *app_sounds()
        .runtime
        .write()
        .unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(runtime);
}
