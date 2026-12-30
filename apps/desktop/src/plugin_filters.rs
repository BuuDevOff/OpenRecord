//! The sources filtered by plugins, for every view of a scene (ADR-0451).
//!
//! The previews, the recorded and streamed program and the virtual camera
//! share one [`FilteredSources`], so that a source shown in several is
//! filtered once. The views are built before the plugin host is: no plugin
//! filters anything until [`follow`] gives them the runtime of the run.

use std::sync::{Arc, OnceLock, PoisonError, RwLock, Weak};
use std::time::Duration;

use openrecord_application::ports::plugin_filters::{FilterRefusal, PluginFilters, RgbaPicture};
use openrecord_application::ports::plugin_sounds::PluginSoundSource;
use openrecord_application::services::filtered_sources::FilteredSources;
use openrecord_domain::plugin::PluginId;
use openrecord_plugins::runtime::PluginRuntime;

/// The plugins of the app, once its host is open.
#[derive(Debug, Default)]
struct AppPluginFilters {
    /// Not kept alive by this: the plugins are stopped when the app drops
    /// its runtime.
    runtime: RwLock<Weak<PluginRuntime>>,
}

impl AppPluginFilters {
    fn runtime(&self) -> Option<Arc<PluginRuntime>> {
        let runtime = self.runtime.read().unwrap_or_else(PoisonError::into_inner);
        runtime.upgrade()
    }
}

impl PluginFilters for AppPluginFilters {
    fn filters(&self) -> Vec<PluginSoundSource> {
        self.runtime()
            .map_or_else(Vec::new, |runtime| runtime.filters())
    }

    fn filtering(&self, plugin: &PluginId) -> Option<u64> {
        self.runtime()?.filtering(plugin)
    }

    fn filter(
        &self,
        plugin: &PluginId,
        place: u32,
        picture: RgbaPicture,
        time: Duration,
        patience: Duration,
    ) -> Result<RgbaPicture, FilterRefusal> {
        let runtime = self.runtime().ok_or(FilterRefusal::NotRunning)?;
        runtime.filter(plugin, place, picture, time, patience)
    }

    fn end_filter(&self, plugin: &PluginId, place: u32) {
        if let Some(runtime) = self.runtime() {
            runtime.end_filter(plugin, place);
        }
    }

    fn count_late_filter(&self, plugin: &PluginId) {
        if let Some(runtime) = self.runtime() {
            runtime.count_late_filter(plugin);
        }
    }
}

fn app_filters() -> &'static Arc<AppPluginFilters> {
    static FILTERS: OnceLock<Arc<AppPluginFilters>> = OnceLock::new();
    FILTERS.get_or_init(Arc::default)
}

/// The sources the app's plugins filter. Starts nothing.
pub(crate) fn shared() -> FilteredSources {
    static SOURCES: OnceLock<FilteredSources> = OnceLock::new();
    SOURCES
        .get_or_init(|| {
            let plugins = Arc::clone(app_filters()) as Arc<dyn PluginFilters>;
            // Nothing reads the graphics card: the inspector says that a
            // source whose picture is there is shown without its filter.
            FilteredSources::new(plugins, None)
        })
        .clone()
}

/// Filter with the plugins of `runtime` from now on.
pub(crate) fn follow(runtime: &Arc<PluginRuntime>) {
    *app_filters()
        .runtime
        .write()
        .unwrap_or_else(PoisonError::into_inner) = Arc::downgrade(runtime);
}
