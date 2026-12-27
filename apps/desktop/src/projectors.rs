//! What the fullscreen projectors draw in the app (TASK.md 5.7,
//! ADR-0334): a program preview per projector, made as it opens, at the
//! size of the canvas it shows.
//!
//! - A canvas is shown as its outputs get it: its Program in the studio
//!   the studio row drives, with its fades, wipes and stinger.
//! - The Preview is the active scene, as the stage draws it.
//! - A scene is drawn whichever one is active.
//!
//! Each is drawn at the frame rate of the canvas it is shown at
//! ([`rates_of`], ADR-0372).
//!
//! Every projector captures through the port the stage and the Program
//! view share, so a source they show is captured once (ADR-0194). Each
//! has a renderer of its own, which makes its GPU device with its first
//! frame. With no projector open nothing here exists but the feeds'
//! maker: no thread, no renderer and no capture.
//!
//! Logs never name a scene, a canvas or a display.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use openrecord_application::ports::compositor::StingerOverlay;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::program::{PreviewRenderer, ProgramPreview};
use openrecord_application::ports::projector::{ProjectorFeeds, ProjectorWindow};
use openrecord_application::services::program_preview::rate::PreviewedCanvas;
use openrecord_application::services::program_preview::{PreviewPorts, ProgramPreviewService};
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::projector::ProjectorSource;
use openrecord_domain::studio::StudioCanvas;
use openrecord_media_core::MediaClock;
use openrecord_ui::UiServices;

use crate::preview::rate::{program_encoding, rates_of};
use crate::preview_media::PreviewMedia;

/// The ports of a preview that draws with the renderer given.
pub(crate) type PortsOf = Box<dyn Fn(Arc<dyn PreviewRenderer>) -> PreviewPorts + Send + Sync>;

/// Makes the renderer of a projector.
type RendererOf = Box<dyn Fn() -> Arc<dyn PreviewRenderer> + Send + Sync>;

/// `services`, whose projectors draw the scenes and the studio of
/// `services` through `ports` and `media`, timed on `clock`. Call it once
/// the studio is shared: it is the one the projectors follow.
pub(crate) fn with_projectors(
    services: UiServices,
    clock: Arc<dyn MediaClock>,
    ports: PortsOf,
    media: PreviewMedia,
) -> UiServices {
    let drawn_on = Arc::clone(&clock);
    let renderer = Box::new(move || crate::preview::renderer(Arc::clone(&drawn_on)));
    drawn_with(services, clock, ports, renderer, media)
}

/// [`with_projectors`], each projector drawn with a renderer of
/// `renderer`.
fn drawn_with(
    services: UiServices,
    clock: Arc<dyn MediaClock>,
    ports: PortsOf,
    renderer: RendererOf,
    media: PreviewMedia,
) -> UiServices {
    let scenes = Arc::clone(&services.scenes.service);
    let Some(studio) = services.studio.shared(&scenes).cloned() else {
        return services;
    };
    let stingers = Arc::new(Stingers::default());
    if let Some(read) = &services.studio.stingers {
        let kept = Arc::clone(&stingers);
        // Called under the stingers' lock: it only hands the stinger over.
        read.connect(Arc::new(move |canvas, stinger| kept.set(canvas, stinger)));
    }
    UiServices {
        projector_feeds: Some(Arc::new(AppProjectors {
            scenes,
            studio,
            clock,
            ports,
            renderer,
            media,
            stingers,
            preferences: Arc::clone(&services.preferences),
        })),
        ..services
    }
}

/// The stinger read for each canvas, and the open projectors that play
/// it.
#[derive(Default)]
struct Stingers(Mutex<StingersState>);

#[derive(Default)]
struct StingersState {
    /// PC, then Mobile.
    ready: [Option<Arc<dyn StingerOverlay>>; 2],
    /// The projectors of a Program, until they close.
    open: Vec<(StudioCanvas, Weak<ProgramPreviewService>)>,
}

const fn index(canvas: StudioCanvas) -> usize {
    match canvas {
        StudioCanvas::Pc => 0,
        StudioCanvas::Mobile => 1,
    }
}

impl Stingers {
    /// `canvas` plays `stinger` from now on, in the open projectors too.
    fn set(&self, canvas: StudioCanvas, stinger: Option<Arc<dyn StingerOverlay>>) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        for (_, open) in state.open.iter().filter(|(on, _)| *on == canvas) {
            if let Some(open) = open.upgrade() {
                open.set_stinger(stinger.clone());
            }
        }
        state.ready[index(canvas)] = stinger;
    }

    /// `projector` shows the Program of `canvas`, with its stinger.
    fn follow(&self, canvas: StudioCanvas, projector: &Arc<ProgramPreviewService>) {
        let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        state.open.retain(|(_, open)| open.strong_count() > 0);
        projector.set_stinger(state.ready[index(canvas)].clone());
        state.open.push((canvas, Arc::downgrade(projector)));
    }
}

/// The feeds of the app's projectors. See the module documentation.
struct AppProjectors {
    scenes: Arc<SceneService>,
    studio: Arc<StudioService>,
    clock: Arc<dyn MediaClock>,
    ports: PortsOf,
    renderer: RendererOf,
    media: PreviewMedia,
    stingers: Arc<Stingers>,
    /// Where the canvases, and so their frame rates, are kept.
    preferences: Arc<dyn PreferencesStore>,
}

impl ProjectorFeeds for AppProjectors {
    fn feed(&self, window: &ProjectorWindow) -> Arc<dyn ProgramPreview> {
        let preview = crate::program_preview(
            Arc::clone(&self.scenes),
            (self.ports)((self.renderer)()),
            &self.media,
        )
        .with_canvas(window.canvas)
        .with_rates(rates_of(
            Arc::clone(&self.preferences),
            PreviewedCanvas::Canvas(window.source.canvas()),
            Arc::clone(program_encoding()),
        ));
        match window.source {
            ProjectorSource::Canvas(_) => {
                let canvas = StudioCanvas::of_mode(window.mode);
                let program = Arc::new(
                    preview
                        .with_program(Arc::clone(&self.studio), canvas, Arc::clone(&self.clock))
                        .with_transitions(crate::preview::transitions(Arc::clone(&self.clock))),
                );
                self.stingers.follow(canvas, &program);
                program
            }
            ProjectorSource::Preview(_) => Arc::new(preview),
            ProjectorSource::Scene { scene, .. } => Arc::new(preview.with_scene(scene)),
        }
    }
}

#[cfg(test)]
#[path = "projectors_tests.rs"]
mod tests;
