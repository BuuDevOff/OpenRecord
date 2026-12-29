//! The sound of the scenes, heard through the audio routing: their audio
//! files (ADR-0274), and their videos and media playlists (ADR-0304).
//!
//! A thread of its own waits for the scenes or the studio to change and
//! then brings the routing in step
//! ([`AudioRoutingService::follow_scene_audio`]): a new source with sound
//! gets an input in the mixer, heard while the scene on air places it.
//! In studio mode that is the PC Program, from the copy of the scenes it
//! is composed from (ADR-0273): what is prepared in the Preview is not
//! heard before the transition. The Mobile Program is heard too once its
//! scene is arranged on that canvas, from its own copy, while a Mobile
//! canvas is on in Settings > Video (ADR-0419). The thread only waits at
//! startup: it opens no device and no file; the engine reads the files once
//! it runs (ADR-0173).
//!
//! Nothing says when a canvas is turned on or off: the canvases, kept in
//! memory, are read again every [`CANVASES_READ_EVERY`], and only while the
//! Mobile Program would be heard.

use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::Thread;
use std::time::{Duration, Instant};

use futures::future::{select, Either};
use futures::{Future, FutureExt};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::canvas::CanvasSet;
use openrecord_domain::studio::StudioCanvas;
use openrecord_ui::UiServices;
use tracing::error;

/// How often the canvases that are on are read again while the Mobile
/// Program has items of its own.
const CANVASES_READ_EVERY: Duration = Duration::from_secs(1);

/// Whether a Mobile canvas is on.
type MobileOn = Box<dyn Fn() -> bool + Send>;

/// [`follow`] the studio of `services`, or their scenes alone when they
/// have no studio.
pub(crate) fn follow_scenes(
    services: &UiServices,
    routing: Arc<AudioRoutingService>,
) -> Arc<AudioRoutingService> {
    let studio = services.studio.service.clone();
    let studio = studio
        .unwrap_or_else(|| Arc::new(StudioService::new(Arc::clone(&services.scenes.service))));
    let preferences = Arc::clone(&services.preferences);
    let mobile_on = Box::new(move || has_mobile(preferences.as_ref()));
    follow(&studio, routing, mobile_on)
}

/// Whether a canvas that is on is a Mobile one: the standard canvases when
/// none are kept.
fn has_mobile(preferences: &dyn PreferencesStore) -> bool {
    let set = preferences.canvas_set().ok().flatten();
    set.unwrap_or_else(CanvasSet::standard)
        .enabled()
        .any(|canvas| StudioCanvas::of_mode(canvas.settings().mode) == StudioCanvas::Mobile)
}

/// Wakes a thread that is parked.
struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Keep `routing` in step with the sources with sound of the scenes of
/// `studio`, now and after every change of the scenes, of a Program or of
/// what `mobile_on` says, for as long as the process runs. Returns
/// `routing`, for the mixer.
fn follow(
    studio: &Arc<StudioService>,
    routing: Arc<AudioRoutingService>,
    mobile_on: MobileOn,
) -> Arc<AudioRoutingService> {
    let mut scenes = studio.scenes().subscribe();
    let mut program = studio.subscribe();
    let (studio, followed) = (Arc::clone(studio), Arc::clone(&routing));
    let spawned = std::thread::Builder::new()
        .name("openrecord-scene-audio".to_owned())
        .spawn(move || loop {
            let on = mobile_on();
            let depends = sync(&studio, &followed, on);
            let changed = select(Box::pin(scenes.changed()), Box::pin(program.changed()));
            let gone = changed.map(|event| match event {
                Either::Left((event, _)) => event.is_none(),
                Either::Right((event, _)) => event.is_none(),
            });
            // Turned on or off, the Mobile canvas counts as a change.
            let turned = || mobile_on() != on;
            if wait(gone, depends.then_some(CANVASES_READ_EVERY), turned) == Some(true) {
                break;
            }
        });
    if let Err(error) = spawned {
        error!(%error, "the sound of the scenes is not heard in this session");
    }
    routing
}

/// Wait for `event` and return what it gives, or `None` once `turned` says
/// so, asked every `every`; without `every` only the event is waited for.
fn wait<T>(
    mut event: impl Future<Output = T> + Unpin,
    every: Option<Duration>,
    turned: impl Fn() -> bool,
) -> Option<T> {
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut asked = Instant::now();
    loop {
        if let Poll::Ready(value) = event.poll_unpin(&mut context) {
            return Some(value);
        }
        let Some(every) = every else {
            std::thread::park();
            continue;
        };
        let left = every.saturating_sub(asked.elapsed());
        if !left.is_zero() {
            std::thread::park_timeout(left);
            continue;
        }
        asked = Instant::now();
        if turned() {
            return None;
        }
    }
}

/// Bring `routing` in step with what `studio` has on air once, the Mobile
/// canvas being used when `mobile_on`. Returns whether that made or would
/// make a difference: the Mobile Program has items of its own.
fn sync(studio: &StudioService, routing: &AudioRoutingService, mobile_on: bool) -> bool {
    studio.reconcile();
    let (scene, collection, opened) = studio.now_on_air(StudioCanvas::Pc);
    let (mobile, scenes, mobile_opened) = studio.now_on_air(StudioCanvas::Mobile);
    // Identifiers are per collection (ADR-0129): one opened in between is
    // followed at the change it makes.
    let mobile = mobile
        .filter(|_| mobile_opened == opened)
        .filter(|scene| scenes.shows_own_mobile_items(*scene));
    let heard = mobile.filter(|_| mobile_on).map(|scene| (&*scenes, scene));
    routing.follow_scene_collection(opened);
    let sounds = studio.scenes().sounds();
    if let Err(error) = routing.follow_scene_audio(&collection, scene, heard, &sounds) {
        error!(%error, "the sound of the scenes did not reach the routing");
    }
    mobile.is_some()
}

#[cfg(test)]
#[path = "scene_audio_tests.rs"]
mod tests;
