//! The display settings of Settings > Appearance > Display (`TASK.md`
//! 11.8, ADR-0161): the interface scale, the motion and the preview
//! detail, applied to every window at once and kept in the preferences.
//!
//! - **Interface scale**: 80 % to 150 % of the design sizes. Every size
//!   drawn through [`crate::tokens::px`] follows it, the type scale,
//!   spacing, radii, control heights and icons included. GPUI's own
//!   display scale (the system's DPI) applies on top, as before. Above
//!   100 % the scale is lowered, never under 100 %, while the window
//!   would hold less than [`MIN_ROOM`] design pixels ([`fit`]): the
//!   layout is drawn for that room at least.
//! - **Motion**: System follows the system's animation setting (the
//!   [`SystemMotion`] port), read at start and whenever the window comes
//!   back to the front; Full and Reduced override it. GPUI's springs and
//!   animations check [`App::reduce_motion`], one setting, and draw their
//!   end state at once when it is set.
//! - **Preview detail**: how finely the preview stage draws the program
//!   ([`PreviewQuality`], ADR-0095).
//!
//! The settings live in a GPUI global for the session and are saved
//! through the preferences port once they stay unchanged for
//! [`SAVE_DELAY`], on the background executor; a change still waiting
//! is saved when the app quits.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Global, Pixels, Size, Task};
use openrecord_application::ports::preferences::{
    DisplaySettings, MotionChoice, PreferencesStore, PreviewDetail,
};
use openrecord_application::ports::system_motion::SystemMotion;
use openrecord_application::ports::workspace::Motion;

use crate::locale::{self, fill, Key};
use crate::preview_quality::PreviewQuality;
use crate::services::UiServices;
use crate::tokens;

/// How long the settings must stay unchanged before they are saved.
pub(crate) const SAVE_DELAY: Duration = Duration::from_millis(400);

/// The smallest room the views are laid out for, in design pixels: the
/// window's smallest size (`app.rs`), at 100 %.
pub(crate) const MIN_ROOM: (f32, f32) = (960.0, 600.0);

/// The display settings in force, and their pending save.
pub(crate) struct DisplayState {
    settings: DisplaySettings,
    /// What the system said about its animations when last asked.
    system_reduces: Option<bool>,
    /// Changes made, counted.
    edits: u64,
    /// The count of changes last saved.
    saved_edits: u64,
    /// The delayed save of the latest change; a new change replaces it.
    save_task: Option<Task<()>>,
    /// Why the settings could not be read or saved, for the Appearance
    /// page.
    error: Option<DisplayError>,
}

/// Why the display settings could not be read or saved: the store's
/// cause, said in the language of the page that shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum DisplayError {
    /// Reading them failed, so the defaults are in force.
    Read(String),
    /// Saving them failed; they stay in force for the session.
    Save(String),
}

impl Global for DisplayState {}

/// The saved display settings, applied to every window. Without saved
/// ones, the motion of an older build's layout file is kept: Reduced
/// stays Reduced, Full becomes System, which is Full until the system
/// asks for less.
pub(crate) fn init(workspace_motion: Motion, cx: &mut App) {
    let saved = store(cx).map(|store| store.display_settings());
    let (settings, error) = match saved {
        Some(Ok(Some(settings))) if settings.is_valid() => (settings, None),
        Some(Err(error)) => (
            DisplaySettings::DEFAULT,
            Some(DisplayError::Read(error.to_string())),
        ),
        _ => (
            DisplaySettings {
                motion: match workspace_motion {
                    Motion::Reduced => MotionChoice::Reduced,
                    Motion::Full => MotionChoice::System,
                },
                ..DisplaySettings::DEFAULT
            },
            None,
        ),
    };
    let first = !cx.has_global::<DisplayState>();
    cx.set_global(DisplayState {
        settings,
        system_reduces: system(cx).and_then(|system| system.reduces_motion()),
        edits: 0,
        saved_edits: 0,
        save_task: None,
        error,
    });
    if first {
        cx.on_app_quit(|cx| {
            save_now(cx);
            async {}
        })
        .detach();
    }
    apply(cx);
}

/// The display settings in force: the defaults before [`init`].
pub(crate) fn settings(cx: &App) -> DisplaySettings {
    cx.try_global::<DisplayState>()
        .map_or(DisplaySettings::DEFAULT, |state| state.settings)
}

/// What the system said about its animations when last asked: `None`
/// when it cannot be asked.
pub(crate) fn system_reduces(cx: &App) -> Option<bool> {
    cx.try_global::<DisplayState>()
        .and_then(|state| state.system_reduces)
}

/// Why the settings could not be read or saved, if they could not, in
/// the language of the interface.
pub(crate) fn error(cx: &App) -> Option<String> {
    let error = cx.try_global::<DisplayState>()?.error.as_ref()?;
    let (key, cause) = match error {
        DisplayError::Read(cause) => (Key::DisplayReadFailed, cause),
        DisplayError::Save(cause) => (Key::DisplaySaveFailed, cause),
    };
    Some(fill(key, locale::language(cx), &[("error", cause)]))
}

/// Apply `change` to the settings, redraw every window with them, and
/// save them once they stay unchanged for [`SAVE_DELAY`]. A change that
/// would make them invalid is ignored; one that changes nothing saves
/// nothing but puts the settings in force again, over a switch another
/// view may have set.
pub(crate) fn change(cx: &mut App, change: impl FnOnce(&mut DisplaySettings)) {
    if !cx.has_global::<DisplayState>() {
        init(Motion::Full, cx);
    }
    let state = cx.global_mut::<DisplayState>();
    let mut next = state.settings;
    change(&mut next);
    if !next.is_valid() {
        return;
    }
    if next == state.settings {
        apply(cx);
        return;
    }
    state.settings = next;
    state.edits += 1;
    apply(cx);
    schedule_save(cx);
}

/// Ask the system for its animation setting again, and follow it if the
/// motion is System and the answer changed. Not an edit: nothing is
/// saved.
pub(crate) fn follow_system(cx: &mut App) {
    let now = system(cx).and_then(|system| system.reduces_motion());
    let Some(state) = cx.try_global::<DisplayState>() else {
        return;
    };
    if state.system_reduces == now {
        return;
    }
    cx.global_mut::<DisplayState>().system_reduces = now;
    apply(cx);
}

/// The interface scale that `percent` gives in a window `room` logical
/// pixels large: the step itself, unless it is above 100 % and would
/// leave less than [`MIN_ROOM`] design pixels; then the largest factor
/// that leaves it, never under 1.
pub(crate) fn fitted_scale(percent: u16, room: (f32, f32)) -> f32 {
    let chosen = f32::from(percent) / 100.0;
    if chosen <= 1.0 {
        return chosen;
    }
    let fits = (room.0 / MIN_ROOM.0).min(room.1 / MIN_ROOM.1).max(1.0);
    chosen.min(fits)
}

/// Draw at the interface scale that fits a window of `viewport`: the
/// shell calls it first thing in each frame, so every view of the frame
/// is drawn at the same scale.
pub(crate) fn fit(viewport: Size<Pixels>, cx: &App) {
    let room = (f32::from(viewport.width), f32::from(viewport.height));
    tokens::set_ui_scale_factor(fitted_scale(settings(cx).ui_scale, room));
}

/// The preview quality of `detail`.
pub(crate) fn preview_quality(detail: PreviewDetail) -> PreviewQuality {
    match detail {
        PreviewDetail::Full => PreviewQuality::Full,
        PreviewDetail::Balanced => PreviewQuality::Balanced,
        PreviewDetail::Low => PreviewQuality::Low,
    }
}

/// The preview detail of `quality`.
pub(crate) fn preview_detail(quality: PreviewQuality) -> PreviewDetail {
    match quality {
        PreviewQuality::Full => PreviewDetail::Full,
        PreviewQuality::Balanced => PreviewDetail::Balanced,
        PreviewQuality::Low => PreviewDetail::Low,
    }
}

/// Put the settings in force: the scale of every size, the motion of
/// every animation and the preview's detail, then redraw every window,
/// cached views included.
fn apply(cx: &mut App) {
    let Some(state) = cx.try_global::<DisplayState>() else {
        return;
    };
    let settings = state.settings;
    let reduce = settings.motion.reduces(state.system_reduces);
    tokens::set_ui_scale(settings.ui_scale);
    cx.set_reduce_motion(reduce);
    PreviewQuality::choose(preview_quality(settings.preview), cx);
    cx.refresh_windows();
}

fn store(cx: &App) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}

fn system(cx: &App) -> Option<Arc<dyn SystemMotion>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.system_motion))
}

/// Save the settings once they stay unchanged for [`SAVE_DELAY`], on a
/// background thread: the store syncs the disk.
fn schedule_save(cx: &mut App) {
    let Some(store) = store(cx) else {
        return;
    };
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_DELAY).await;
        let (edit, settings) = cx.update(|cx| {
            let state = cx.global::<DisplayState>();
            (state.edits, state.settings)
        });
        let result = cx
            .background_executor()
            .spawn(async move { store.save_display_settings(settings) })
            .await;
        cx.update(|cx| {
            let state = cx.global_mut::<DisplayState>();
            match result {
                Ok(()) => {
                    state.saved_edits = state.saved_edits.max(edit);
                    state.error = None;
                }
                Err(error) => {
                    state.error = Some(DisplayError::Save(error.to_string()));
                }
            }
            cx.refresh_windows();
        });
    });
    cx.global_mut::<DisplayState>().save_task = Some(task);
}

/// Save on this thread a change whose delayed save has not finished, as
/// the app quits. A failure has nowhere left to be shown.
fn save_now(cx: &mut App) {
    let Some(store) = store(cx) else {
        return;
    };
    let Some(state) = cx.try_global::<DisplayState>() else {
        return;
    };
    if state.saved_edits == state.edits {
        return;
    }
    let (edits, settings) = (state.edits, state.settings);
    let _ = store.save_display_settings(settings);
    let state = cx.global_mut::<DisplayState>();
    state.save_task = None;
    state.saved_edits = edits;
}

#[cfg(test)]
mod tests;
