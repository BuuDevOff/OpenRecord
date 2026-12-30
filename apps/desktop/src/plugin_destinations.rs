//! The plugins that take the stream, for Go Live (ADR-0452).
//!
//! The streaming services are built before the plugin host is, one for
//! each canvas: they share these [`PluginDestinations`], where no plugin
//! runs until [`follow`] gives them the runtime of the run.

use std::sync::{Arc, OnceLock};

use openrecord_plugins::destinations::PluginDestinations;
use openrecord_plugins::runtime::PluginRuntime;

/// The plugins of the app, as destinations. Starts nothing.
pub(crate) fn shared() -> Arc<PluginDestinations> {
    static DESTINATIONS: OnceLock<Arc<PluginDestinations>> = OnceLock::new();
    Arc::clone(DESTINATIONS.get_or_init(Arc::default))
}

/// Hand the streams to the plugins of `runtime` from now on.
pub(crate) fn follow(runtime: &Arc<PluginRuntime>) {
    shared().follow(runtime);
}
