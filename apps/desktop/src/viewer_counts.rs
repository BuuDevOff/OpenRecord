//! Tells the plugins that asked how many people watch (ADR-0450).
//!
//! The thread looks every two seconds whether such a plugin runs. Without
//! one it asks nothing of anybody, and off air it asks no platform.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::chat::ChatSignIns;
use openrecord_application::ports::live::LiveStatus;
use openrecord_application::services::chat::DestinationSignIns;
use openrecord_application::services::viewer_watch::ViewerWatch;
use openrecord_ui::UiServices;
use openrecord_updates::PlatformViewerCounts;

/// How often the thread looks.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// Tell the viewers of the streams of `services` from now on, until the
/// plugins are gone. Without accounts there is nobody to ask as, so no
/// thread starts.
pub(crate) fn start(services: &UiServices) {
    let Some(accounts) = &services.accounts else {
        return;
    };
    let destinations = Arc::clone(&services.destinations);
    let sign_ins: Arc<dyn ChatSignIns> = Arc::new(DestinationSignIns::new(
        Arc::clone(&destinations),
        Arc::clone(accounts),
    ));
    // The stream is ended by who owns it, not when this thread lets go.
    let live = Arc::downgrade(&services.live);
    let started = thread::Builder::new()
        .name("viewer-counts".into())
        .spawn(move || {
            let mut watch = ViewerWatch::new(Arc::new(PlatformViewerCounts::new(sign_ins)));
            while let Some(runtime) = crate::plugin_pictures::runtime() {
                if runtime.counts_viewers() {
                    let status = live.upgrade().map(|live| live.status());
                    let on_air = matches!(status, Some(LiveStatus::Live { .. }));
                    let destinations = destinations.list().unwrap_or_default();
                    runtime.tell_viewers(&watch.look(Instant::now(), on_air, &destinations));
                }
                // Not kept while it sleeps: the app drops it at exit.
                drop(runtime);
                thread::sleep(LOOK_EVERY);
            }
        });
    if let Err(error) = started {
        tracing::warn!(%error, "the viewers are not told to plugins: no thread");
    }
}
