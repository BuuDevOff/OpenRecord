//! Tells the plugins that asked how many people watch (ADR-0450).
//!
//! No thread runs until such a plugin does: the plugins' own polling
//! thread, which exists only while a plugin runs, says when one is there.
//! The thread started then looks every two seconds, asks no platform off
//! air, and ends when no such plugin is left.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::{Duration, Instant};

use openrecord_application::ports::chat::ChatSignIns;
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::live::{GoLive, LiveStatus};
use openrecord_application::services::chat::DestinationSignIns;
use openrecord_application::services::viewer_watch::ViewerWatch;
use openrecord_ui::UiServices;
use openrecord_updates::PlatformViewerCounts;

/// How often the thread looks.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// What the thread needs, kept between two of them.
struct Counting {
    /// Whether the thread runs.
    on: AtomicBool,
    sign_ins: Arc<dyn ChatSignIns>,
    destinations: Arc<dyn DestinationRepository>,
    /// The stream is ended by who owns it, not when the thread lets go.
    live: Weak<dyn GoLive>,
}

/// Tell the viewers of the streams of `services` whenever a plugin that
/// asked runs. Without accounts there is nobody to ask as, and without
/// plugins nobody to tell: nothing is set up.
pub(crate) fn start(services: &UiServices) {
    let Some(accounts) = &services.accounts else {
        return;
    };
    let Some(runtime) = crate::plugin_pictures::runtime() else {
        return;
    };
    let destinations = Arc::clone(&services.destinations);
    let counting = Arc::new(Counting {
        on: AtomicBool::new(false),
        sign_ins: Arc::new(DestinationSignIns::new(
            Arc::clone(&destinations),
            Arc::clone(accounts),
        )),
        destinations,
        live: Arc::downgrade(&services.live),
    });
    runtime.when_counting(move || wanted(&counting));
}

/// A plugin that counts the viewers runs: start the thread unless it runs.
fn wanted(counting: &Arc<Counting>) {
    if counting.on.swap(true, Ordering::AcqRel) {
        return;
    }
    let told = Arc::clone(counting);
    let started = thread::Builder::new()
        .name("viewer-counts".into())
        .spawn(move || told.run());
    if let Err(error) = started {
        tracing::warn!(%error, "the viewers are not told to plugins: no thread");
        counting.on.store(false, Ordering::Release);
    }
}

impl Counting {
    fn run(&self) {
        let counts = PlatformViewerCounts::new(Arc::clone(&self.sign_ins));
        let mut watch = ViewerWatch::new(Arc::new(counts));
        while let Some(runtime) = crate::plugin_pictures::runtime() {
            if !runtime.counts_viewers() {
                break;
            }
            let status = self.live.upgrade().map(|live| live.status());
            let on_air = matches!(status, Some(LiveStatus::Live { .. }));
            let destinations = self.destinations.list().unwrap_or_default();
            runtime.tell_viewers(&watch.look(Instant::now(), on_air, &destinations));
            // Not kept while it sleeps: the app drops it at exit.
            drop(runtime);
            thread::sleep(LOOK_EVERY);
        }
        // A plugin that starts now is seen at the next poll, which finds
        // no thread and starts another.
        self.on.store(false, Ordering::Release);
    }
}
