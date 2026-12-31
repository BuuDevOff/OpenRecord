//! Studio mode in the app (TASK.md 5.7a, ADR-0273): what follows the
//! Program of the one studio the studio row drives, and the studio kept
//! between runs.
//!
//! - [`scene_on_air`]: a recording's `{scene}` names the Program of the
//!   canvas each file records, in studio mode or not.
//! - [`with_mobile_program`]: the Mobile canvas's Program drawn beside the
//!   PC one (ADR-0291).
//! - [`with_kept_studio`]: studio mode, each canvas's Program, Preview,
//!   transition, stinger and preview switch are put back at startup from
//!   [`STUDIO_STATE_FILE`] in the per-user config directory, and written
//!   there after every change, on a thread of their own. A stinger's
//!   images are read then, on another thread, only when one was chosen.
//!   Only while the scenes themselves are kept on disk: a session whose
//!   scenes live in memory neither reads nor writes the file. Startup
//!   waits for that small file alone: no device, no capture and no GPU is
//!   opened for it.
//!
//! Logs carry counts, never a scene's name, the collection's key or a
//! path.

use std::path::Path;
use std::sync::Arc;

use openrecord_application::ports::recorder::SceneOnAir;
use openrecord_application::services::program_preview::PreviewPorts;
use openrecord_application::services::scene::{SceneCollections, SceneService};
use openrecord_application::services::studio::saved::{
    OpenCollection, SavedStudio, StudioSaver, StudioStateStore,
};
use openrecord_application::services::studio::stingers::StudioStingers;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::canvas::Size;
use openrecord_domain::studio::StudioCanvas;
use openrecord_media_core::MediaClock;
use openrecord_storage::{JsonStudioStateStore, STUDIO_STATE_FILE};
use openrecord_ui::{ScenePersistence, UiServices};
use tracing::{info, warn};

use crate::preview_media::PreviewMedia;

/// `services` with the scene prepared for the Mobile canvas drawn through
/// `ports` for the Mobile canvas of the stage (ADR-0291): its Preview in
/// studio mode, the active scene out of it. As [`with_mobile_program`]: a
/// thread only while the stage shows it, captures shared with the other
/// views. Its videos are timed on `clock`, the audio engine's: one that
/// only this canvas shows has its sound from here (ADR-0419). As `services`
/// were without a shared studio.
pub(crate) fn with_mobile_preview(
    mut services: UiServices,
    ports: PreviewPorts,
    clock: Arc<dyn MediaClock>,
    media: &PreviewMedia,
) -> UiServices {
    let scenes = Arc::clone(&services.scenes.service);
    let rates = crate::preview_rates(&services, StudioCanvas::Mobile);
    if let Some(studio) = services.studio.shared(&scenes).cloned() {
        services.studio.mobile_preview = Some(Arc::new(
            crate::program_preview(scenes, ports, media)
                .with_canvas(Size::new(1080, 1920))
                .with_rates(rates)
                .with_prepared(studio, StudioCanvas::Mobile)
                .with_sound_clock(clock),
        ));
    }
    services
}

/// `services` with the Mobile canvas's Program of the shared studio drawn
/// through `ports` for a view of its own beside the PC one (ADR-0291), its
/// fades and wipes mixed on the CPU (ADR-0195), timed on `clock`, and the
/// stinger read for the Mobile canvas played over its Program changes. It
/// has a thread only while its view shows it, and reads its captures
/// through the ports it is given, so a source the other views show is
/// captured once. As `services` were without a shared studio.
pub(crate) fn with_mobile_program(
    mut services: UiServices,
    ports: PreviewPorts,
    clock: Arc<dyn MediaClock>,
    media: &PreviewMedia,
) -> UiServices {
    let scenes = Arc::clone(&services.scenes.service);
    let Some(studio) = services.studio.shared(&scenes).cloned() else {
        return services;
    };
    let rates = crate::preview_rates(&services, StudioCanvas::Mobile);
    let program = Arc::new(
        // The standard Mobile canvas, as the PC view has the standard PC one.
        crate::program_preview(scenes, ports, media)
            .with_canvas(Size::new(1080, 1920))
            .with_rates(rates)
            .with_program(studio, StudioCanvas::Mobile, Arc::clone(&clock))
            .with_sound_clock(Arc::clone(&clock))
            .with_transitions(crate::preview::transitions(clock)),
    );
    if let Some(stingers) = &services.studio.stingers {
        let view = Arc::clone(&program);
        // Called under the stingers' lock: it only hands the stinger over.
        stingers.connect(Arc::new(move |canvas, stinger| {
            if canvas == StudioCanvas::Mobile {
                view.set_stinger(stinger);
            }
        }));
    }
    services.studio.mobile_program = Some(program);
    services
}

/// What a recording's `{scene}` names (TASK.md 8.1f): the Program, on the
/// canvas each file records, of the studio the studio row drives; the
/// active scene of `services` without a shared studio.
pub(crate) fn scene_on_air(services: &UiServices) -> Arc<dyn SceneOnAir> {
    on_air_of(
        services.studio.shared(&services.scenes.service),
        &services.scenes.service,
    )
}

/// [`scene_on_air`] of `studio` over `scenes`.
fn on_air_of(
    studio: Option<&Arc<StudioService>>,
    scenes: &Arc<SceneService>,
) -> Arc<dyn SceneOnAir> {
    studio.map_or_else(
        || Arc::clone(scenes) as Arc<dyn SceneOnAir>,
        |studio| Arc::clone(studio) as Arc<dyn SceneOnAir>,
    )
}

/// The studio of the run, kept between runs. See [`keep_studio`].
/// Dropping it, at exit, writes the studio once more.
pub(crate) struct KeptStudio {
    saver: Arc<StudioSaver>,
}

impl Drop for KeptStudio {
    /// Write the studio as it is at exit, unless the saving thread
    /// already did. Blocks on the disk.
    fn drop(&mut self) {
        self.saver.save_now();
    }
}

/// `services` with the studio its studio row drives put back as the last
/// run left it and kept from now on ([`keep_studio`]); hold the
/// [`KeptStudio`] until exit.
pub(crate) fn with_kept_studio(services: UiServices) -> (UiServices, Option<KeptStudio>) {
    let kept = keep_studio(&services);
    (services, kept)
}

/// Put back the studio the studio row of `services` drives as the last
/// run left it, and keep it in the per-user config directory from now
/// on. `None`, and nothing read or written, without a shared studio,
/// without a config directory, or while the scenes are kept in memory.
fn keep_studio(services: &UiServices) -> Option<KeptStudio> {
    let Some(dir) = openrecord_storage::config_dir() else {
        warn!("no per-user config directory: studio mode is not kept");
        return None;
    };
    keep_studio_in(services, &dir)
}

/// [`keep_studio`] with the file in `dir`.
fn keep_studio_in(services: &UiServices, dir: &Path) -> Option<KeptStudio> {
    if services.scenes.persistence != ScenePersistence::Saved {
        return None;
    }
    let studio = services.studio.shared(&services.scenes.service)?;
    let opened = match JsonStudioStateStore::open(dir.join(STUDIO_STATE_FILE)) {
        Ok(opened) => opened,
        Err(error) => {
            warn!(%error, "studio mode is not kept");
            return None;
        }
    };
    if let Some(reason) = opened.unread {
        warn!(%reason, "the saved studio mode was not read; it starts off");
    }
    let store: Arc<dyn StudioStateStore> = Arc::new(opened.store);
    let library = services.scenes.library().cloned();
    let collections = library.clone();
    let open: OpenCollection = Arc::new(move || library.as_ref().map(|library| library.open_key()));
    let loaded = store.load().unwrap_or_else(|error| {
        warn!(%error, "the saved studio mode was not read; it starts off");
        None
    });
    if let Some(saved) = &loaded {
        let restored = studio.restore(saved, open().as_ref());
        info!(
            studio_mode = restored.enabled,
            scenes = restored.scenes,
            missing = restored.missing,
            "studio mode put back"
        );
        forget_deleted(studio, collections.as_deref());
    }
    let stingers = services.studio.stingers.as_ref();
    if let (Some(stingers), Some(saved)) = (stingers, &loaded) {
        put_back_stingers(stingers, saved);
    }
    let saver = StudioSaver::new(studio, store, open, loaded);
    let saver = Arc::new(match stingers {
        Some(stingers) => saver.with_stingers(stingers),
        None => saver,
    });
    let running = Arc::clone(&saver);
    let spawned = std::thread::Builder::new()
        .name("openrecord-studio-save".to_owned())
        .spawn(move || running.run());
    if let Err(error) = spawned {
        warn!(%error, "studio mode is kept at exit only");
    }
    Some(KeptStudio { saver })
}

/// Forget the transitions of the pairs of scenes of the collections that are
/// no longer in the library.
fn forget_deleted(studio: &StudioService, collections: Option<&SceneCollections>) {
    if let Some(Ok(listed)) = collections.map(SceneCollections::list) {
        studio.forget_pairs(|key| listed.iter().any(|entry| &entry.key == key));
    }
}

/// Take back the stingers of `saved`, and read the images of those the
/// canvases play on a thread of its own; no thread and no read when none
/// was chosen.
fn put_back_stingers(stingers: &Arc<StudioStingers>, saved: &SavedStudio) {
    stingers.keep(&saved.stingers);
    if !StudioCanvas::ALL
        .iter()
        .any(|canvas| saved.stingers.get(*canvas).is_some())
    {
        return;
    }
    let reading = Arc::clone(stingers);
    let spawned = std::thread::Builder::new()
        .name("openrecord-stingers".to_owned())
        .spawn(move || {
            let read = reading.read_kept();
            info!(canvases = read, "stingers read");
        });
    if let Err(error) = spawned {
        warn!(%error, "the stingers kept are not read; they are drawn as cuts");
    }
}

#[cfg(test)]
#[path = "studio_transitions_tests.rs"]
mod transitions_tests;

#[cfg(test)]
#[path = "studio_wiring_tests.rs"]
mod tests;
