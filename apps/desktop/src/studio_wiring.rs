//! Studio mode in the app (TASK.md 5.7a, ADR-0273): what follows the
//! Program of the one studio the studio row drives, and the studio kept
//! between runs.
//!
//! - [`scene_on_air`]: a recording's `{scene}` names the PC canvas's
//!   Program, which Record and Go Live compose, in studio mode or not.
//! - [`with_kept_studio`]: studio mode, each canvas's Program, Preview and
//!   transition are put back at startup from [`STUDIO_STATE_FILE`] in the
//!   per-user config directory, and written there after every change, on
//!   a thread of their own. Only while the scenes themselves are kept on
//!   disk: a session whose scenes live in memory neither reads nor
//!   writes the file. Startup only reads that small file: no device, no
//!   capture and no GPU is opened for it.
//!
//! Logs carry counts, never a scene's name, the collection's key or a
//! path.

use std::path::Path;
use std::sync::Arc;

use openrecord_application::ports::recorder::SceneOnAir;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::saved::{
    OpenCollection, StudioSaver, StudioStateStore,
};
use openrecord_application::services::studio::StudioService;
use openrecord_storage::{JsonStudioStateStore, STUDIO_STATE_FILE};
use openrecord_ui::{ScenePersistence, UiServices};
use tracing::{info, warn};

/// What a recording's `{scene}` names (TASK.md 8.1f): the PC canvas's
/// Program of the studio the studio row drives, which Record and Go Live
/// compose; the active scene of `services` without a shared studio.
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
    }
    let saver = Arc::new(StudioSaver::new(studio, store, open, loaded));
    let running = Arc::clone(&saver);
    let spawned = std::thread::Builder::new()
        .name("openrecord-studio-save".to_owned())
        .spawn(move || running.run());
    if let Err(error) = spawned {
        warn!(%error, "studio mode is kept at exit only");
    }
    Some(KeptStudio { saver })
}

#[cfg(test)]
#[path = "studio_wiring_tests.rs"]
mod tests;
