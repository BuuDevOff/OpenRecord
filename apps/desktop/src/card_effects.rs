//! The effects of the app's plugins on the graphics card (ADR-0467).
//!
//! The previews, the recorded and streamed program and the virtual camera
//! share one [`CardEffects`], so that an effect is compiled once. The views
//! are built before the plugin host is: there is no effect until [`follow`]
//! gives them the runtime of the run.

use std::sync::{Arc, OnceLock, PoisonError, RwLock, Weak};

use openrecord_application::ports::card_effects::{
    CardEffectPlugins, FileStamp, InstalledEffect,
};
use openrecord_application::ports::compositor::EffectCompiler;
use openrecord_application::services::card_effects::CardEffects;
use openrecord_application::services::plugin_actions::PluginActions;
use openrecord_application::services::plugin_catalog::PluginEvents;
use openrecord_plugins::runtime::PluginRuntime;

/// The plugins of the app, once its host is open.
#[derive(Debug, Default)]
struct AppEffects {
    /// Not kept alive by this: the plugins are stopped when the app drops
    /// its runtime.
    runtime: RwLock<Weak<PluginRuntime>>,
}

impl AppEffects {
    fn runtime(&self) -> Option<Arc<PluginRuntime>> {
        let runtime = self.runtime.read().unwrap_or_else(PoisonError::into_inner);
        runtime.upgrade()
    }
}

impl CardEffectPlugins for AppEffects {
    fn card_effects(&self) -> Vec<InstalledEffect> {
        self.runtime()
            .map_or_else(Vec::new, |runtime| runtime.card_effects())
    }

    fn stamp(&self, file: &str) -> Option<FileStamp> {
        self.runtime()?.stamp(file)
    }

    fn shader(&self, file: &str) -> Option<Arc<str>> {
        self.runtime()?.shader(file)
    }
}

fn app_effects() -> &'static Arc<AppEffects> {
    static EFFECTS: OnceLock<Arc<AppEffects>> = OnceLock::new();
    EFFECTS.get_or_init(Arc::default)
}

/// What makes the shaders ready for the compositor of this system.
#[allow(clippy::unnecessary_wraps)] // A system can be without one.
fn compiler() -> Option<Arc<dyn EffectCompiler>> {
    #[cfg(windows)]
    let compiler = openrecord_compositor::D3d11EffectCompiler;
    #[cfg(not(windows))]
    let compiler = openrecord_compositor::WgpuEffectCompiler;
    Some(Arc::new(compiler))
}

/// The effects of the app's plugins. Starts nothing.
pub(crate) fn shared() -> CardEffects {
    static EFFECTS: OnceLock<CardEffects> = OnceLock::new();
    EFFECTS
        .get_or_init(|| {
            let plugins = Arc::clone(app_effects()) as Arc<dyn CardEffectPlugins>;
            CardEffects::new(plugins, compiler())
        })
        .clone()
}

/// Draw the effects of the plugins of `runtime` from now on, read again at
/// each change `events` counts, and offer what the user can ask of them in
/// `actions`.
pub(crate) fn follow(
    runtime: &Arc<PluginRuntime>,
    events: &Arc<PluginEvents>,
    actions: &Arc<PluginActions>,
) {
    *app_effects()
        .runtime
        .write()
        .unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(runtime);
    let effects = shared();
    effects.offer_actions(Arc::clone(actions));
    events.follow(move || shared().refresh());
    effects.refresh();
}
