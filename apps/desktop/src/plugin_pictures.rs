//! What the plugins show, for every view of a scene (ADR-0306).
//!
//! The previews, the recorded and streamed program and the virtual camera
//! each keep their own scene inputs, and are built before the plugin host
//! is: they share one [`AppPlugins`], which has nothing to show until
//! [`follow`] gives it the runtime of the run.

use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock, Weak};
use std::time::Duration;

use openrecord_application::ports::plugin_pictures::{
    PictureProblem, PluginPicture, PluginPictures, PluginView,
};
use openrecord_domain::plugin::settings::SourceSetting;
use openrecord_domain::plugin::PluginId;
use openrecord_plugins::runtime::PluginRuntime;

/// The plugins of the app, once its host is open.
#[derive(Debug, Default)]
struct AppPlugins {
    /// Not kept alive by this: the plugins are stopped when the app drops
    /// its runtime.
    runtime: RwLock<Weak<PluginRuntime>>,
}

impl AppPlugins {
    fn runtime(&self) -> Option<Arc<PluginRuntime>> {
        self.runtime
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .upgrade()
    }

    fn follow(&self, runtime: &Arc<PluginRuntime>) {
        *self
            .runtime
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::downgrade(runtime);
    }
}

impl PluginPictures for AppPlugins {
    fn shown(&self, view: &PluginView) -> (u64, PluginPicture) {
        self.runtime().map_or(
            // Never the number of a runtime: what comes after is taken.
            (u64::MAX, PluginPicture::NotRunning),
            |runtime| runtime.shown(view),
        )
    }

    fn want(&self, view: &PluginView, time: Duration) {
        if let Some(runtime) = self.runtime() {
            runtime.want(view, time);
        }
    }

    fn settings(&self, plugin: &PluginId) -> Vec<SourceSetting> {
        self.runtime()
            .map_or_else(Vec::new, |runtime| runtime.settings(plugin))
    }

    fn picture_problem(&self, file: &Path) -> Option<PictureProblem> {
        self.runtime()?.picture_problem(file)
    }

    fn file_problem(&self, file: &Path, extensions: &[String]) -> Option<PictureProblem> {
        self.runtime()?.file_problem(file, extensions)
    }
}

fn app_plugins() -> &'static Arc<AppPlugins> {
    static PLUGINS: OnceLock<Arc<AppPlugins>> = OnceLock::new();
    PLUGINS.get_or_init(Arc::default)
}

/// The runtime of the run, once its host is open and until the app exits.
pub(crate) fn runtime() -> Option<Arc<PluginRuntime>> {
    app_plugins().runtime()
}

/// What the app's plugins show. Starts nothing.
pub(crate) fn shared() -> Arc<dyn PluginPictures> {
    Arc::clone(app_plugins()) as Arc<dyn PluginPictures>
}

/// Show what the plugins of `runtime` show from now on.
pub(crate) fn follow(runtime: &Arc<PluginRuntime>) {
    app_plugins().follow(runtime);
}

#[cfg(test)]
#[path = "plugin_pictures_tests.rs"]
mod tests;
