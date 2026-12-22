//! The display settings over in-memory ports, with no window: what they
//! start from, what each choice puts in force and when they are saved.

use std::sync::Arc;

use gpui::TestAppContext;
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::{
    DisplaySettings, MotionChoice, PreferencesStore, PreviewDetail, UI_SCALE_STEPS,
};
use openrecord_application::ports::system_motion::FixedMotion;
use openrecord_application::ports::workspace::Motion;

use super::*;

/// An app over `store` and a system answering `system`, its display
/// settings read as Production's layout file would give `motion`.
fn app_with(
    store: &Arc<InMemoryPreferencesStore>,
    system: &Arc<FixedMotion>,
    motion: Motion,
) -> TestAppContext {
    let app = TestAppContext::single();
    app.update(|cx| {
        cx.set_global(UiServices {
            preferences: Arc::clone(store) as Arc<dyn PreferencesStore>,
            system_motion: Arc::clone(system) as Arc<dyn SystemMotion>,
            ..UiServices::in_memory()
        });
        init(motion, cx);
    });
    app
}

#[test]
fn without_saved_settings_the_motion_follows_the_system_or_the_older_layout_file() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    // Full in the layout file: System, which follows the system.
    let system = Arc::new(FixedMotion::new(true));
    let app = app_with(&store, &system, Motion::Full);
    app.update(|cx| {
        assert_eq!(settings(cx).motion, MotionChoice::System);
        assert_eq!(settings(cx).ui_scale, 100);
        assert!(cx.reduce_motion(), "the system asks for less motion");
    });
    // Reduced in the layout file stays Reduced, whatever the system says.
    let system = Arc::new(FixedMotion::new(false));
    let app = app_with(&store, &system, Motion::Reduced);
    app.update(|cx| {
        assert_eq!(settings(cx).motion, MotionChoice::Reduced);
        assert!(cx.reduce_motion());
    });
    // A system that cannot be asked: System is Full.
    let system = Arc::new(FixedMotion::unknown());
    let app = app_with(&store, &system, Motion::Full);
    app.update(|cx| {
        assert_eq!(system_reduces(cx), None);
        assert!(!cx.reduce_motion());
    });
    // Nothing was an edit: nothing is saved.
    assert_eq!(store.display_settings().unwrap(), None);
}

#[test]
fn saved_settings_are_put_in_force_at_start() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let saved = DisplaySettings {
        ui_scale: 125,
        motion: MotionChoice::Full,
        preview: PreviewDetail::Balanced,
    };
    store.save_display_settings(saved).unwrap();
    let system = Arc::new(FixedMotion::new(true));
    let app = app_with(&store, &system, Motion::Reduced);
    app.update(|cx| {
        assert_eq!(settings(cx), saved);
        assert!(
            !cx.reduce_motion(),
            "Full overrides the system and the layout"
        );
        assert_eq!(PreviewQuality::current(cx), PreviewQuality::Balanced);
    });
    assert!((tokens::ui_scale() - 1.25).abs() < 1e-6);
    tokens::set_ui_scale(100);
}

#[test]
fn each_motion_choice_sets_the_one_reduce_motion_switch() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let system = Arc::new(FixedMotion::new(false));
    let app = app_with(&store, &system, Motion::Full);
    for (choice, system_says, reduced) in [
        (MotionChoice::System, Some(false), false),
        (MotionChoice::System, Some(true), true),
        (MotionChoice::System, None, false),
        (MotionChoice::Full, Some(true), false),
        (MotionChoice::Reduced, Some(false), true),
        (MotionChoice::Reduced, None, true),
    ] {
        system.set(system_says);
        app.update(|cx| {
            follow_system(cx);
            change(cx, |settings| settings.motion = choice);
            assert_eq!(
                cx.reduce_motion(),
                reduced,
                "{choice:?} with the system at {system_says:?}"
            );
        });
    }
}

#[test]
fn choosing_the_motion_in_force_again_restores_its_switch() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let system = Arc::new(FixedMotion::new(true));
    let app = app_with(&store, &system, Motion::Full);
    app.update(|cx| {
        assert!(cx.reduce_motion());
        // Production sets the switch from the layout file's motion.
        cx.set_reduce_motion(false);
        change(cx, |settings| settings.motion = MotionChoice::System);
        assert!(cx.reduce_motion(), "System, as the system says");
    });
    assert_eq!(store.display_settings().unwrap(), None, "not an edit");
}

#[test]
fn the_system_motion_is_followed_when_asked_again_and_only_under_system() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let system = Arc::new(FixedMotion::new(false));
    let app = app_with(&store, &system, Motion::Full);
    app.update(|cx| assert!(!cx.reduce_motion()));
    // Turned off in the system, away from the window: seen when asked.
    system.set(Some(true));
    app.update(|cx| {
        assert!(!cx.reduce_motion(), "not before the window asks");
        follow_system(cx);
        assert!(cx.reduce_motion());
        assert_eq!(system_reduces(cx), Some(true));
    });
    // Full overrides it, and a later answer leaves Full alone.
    app.update(|cx| change(cx, |settings| settings.motion = MotionChoice::Full));
    system.set(Some(false));
    app.update(|cx| {
        follow_system(cx);
        assert!(!cx.reduce_motion());
    });
    system.set(Some(true));
    app.update(|cx| {
        follow_system(cx);
        assert!(!cx.reduce_motion());
    });
}

#[test]
fn every_scale_step_sizes_the_tokens_and_a_scale_between_steps_is_ignored() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let system = Arc::new(FixedMotion::unknown());
    let app = app_with(&store, &system, Motion::Full);
    for percent in UI_SCALE_STEPS {
        app.update(|cx| change(cx, |settings| settings.ui_scale = percent));
        let wanted = f32::from(percent) / 100.0;
        assert!((tokens::ui_scale() - wanted).abs() < 1e-6, "{percent}");
        app.update(|cx| assert_eq!(settings(cx).ui_scale, percent));
    }
    app.update(|cx| change(cx, |settings| settings.ui_scale = 175));
    app.update(|cx| assert_eq!(settings(cx).ui_scale, 150));
    assert!((tokens::ui_scale() - 1.5).abs() < 1e-6);
    tokens::set_ui_scale(100);
}

#[test]
fn changes_are_saved_once_they_stay_unchanged_for_the_delay() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let system = Arc::new(FixedMotion::unknown());
    let app = app_with(&store, &system, Motion::Full);
    app.update(|cx| {
        change(cx, |settings| settings.ui_scale = 110);
        change(cx, |settings| settings.preview = PreviewDetail::Low);
    });
    app.run_until_parked();
    assert_eq!(
        store.display_settings().unwrap(),
        None,
        "not before the delay"
    );
    app.executor().advance_clock(SAVE_DELAY / 2);
    app.update(|cx| change(cx, |settings| settings.motion = MotionChoice::Reduced));
    app.executor().advance_clock(SAVE_DELAY / 2);
    app.run_until_parked();
    assert_eq!(
        store.display_settings().unwrap(),
        None,
        "the last change waits"
    );
    app.executor().advance_clock(SAVE_DELAY);
    app.run_until_parked();
    assert_eq!(
        store.display_settings().unwrap(),
        Some(DisplaySettings {
            ui_scale: 110,
            motion: MotionChoice::Reduced,
            preview: PreviewDetail::Low,
        })
    );
    app.update(|cx| assert_eq!(error(cx), None));
    app.update(|cx| change(cx, |settings| settings.ui_scale = 100));
}

#[test]
fn a_store_that_keeps_no_display_settings_is_reported_on_save() {
    let system = Arc::new(FixedMotion::unknown());
    let app = TestAppContext::single();
    app.update(|cx| {
        cx.set_global(UiServices {
            preferences: Arc::new(Bare) as Arc<dyn PreferencesStore>,
            system_motion: Arc::clone(&system) as Arc<dyn SystemMotion>,
            ..UiServices::in_memory()
        });
        init(Motion::Full, cx);
        change(cx, |settings| settings.preview = PreviewDetail::Balanced);
    });
    app.executor().advance_clock(SAVE_DELAY * 2);
    app.run_until_parked();
    app.update(|cx| {
        let english = error(cx).expect("the failed save is reported");
        assert!(
            english.starts_with("Could not save the display settings"),
            "{english}"
        );
        // Still in force for the session.
        assert_eq!(PreviewQuality::current(cx), PreviewQuality::Balanced);
        // Said again in the language the interface speaks now.
        cx.set_global(crate::locale::Locale::from_system_tags(["fr-FR"]));
        let french = error(cx).expect("the failed save is still reported");
        assert!(
            french.starts_with("Impossible d’enregistrer les réglages d’affichage"),
            "{french}"
        );
    });
}

#[test]
fn a_scale_above_100_percent_is_lowered_to_leave_the_smallest_room() {
    // Below or at 100 %, the step itself: the room only grows.
    for percent in [80, 90, 100] {
        for room in [(960.0, 600.0), (3840.0, 2160.0)] {
            let scale = fitted_scale(percent, room);
            assert!((scale - f32::from(percent) / 100.0).abs() < 1e-6);
        }
    }
    // Room for 960 x 600 design pixels at every step from 1440 x 900.
    for percent in [110, 125, 150] {
        let scale = fitted_scale(percent, (1440.0, 900.0));
        assert!((scale - f32::from(percent) / 100.0).abs() < 1e-6);
    }
    // 1280 x 720 holds 600 design pixels of height at 120 % at most.
    assert!((fitted_scale(150, (1280.0, 720.0)) - 1.2).abs() < 1e-6);
    assert!((fitted_scale(110, (1280.0, 720.0)) - 1.1).abs() < 1e-6);
    // The smallest window: 100 %, never less.
    assert!((fitted_scale(150, (960.0, 600.0)) - 1.0).abs() < 1e-6);
    assert!((fitted_scale(125, (800.0, 500.0)) - 1.0).abs() < 1e-6);
    // Whatever the scale, the room left is the smallest one or more.
    for percent in UI_SCALE_STEPS {
        for room in [
            (960.0, 600.0),
            (1280.0, 720.0),
            (1366.0, 768.0),
            (1920.0, 1080.0),
        ] {
            let scale = fitted_scale(percent, room);
            assert!(scale <= 1.0 || room.0 / scale >= MIN_ROOM.0 - 1e-3);
            assert!(scale <= 1.0 || room.1 / scale >= MIN_ROOM.1 - 1e-3);
        }
    }
}

#[test]
fn preview_detail_and_quality_name_the_same_three_choices() {
    for quality in PreviewQuality::ALL {
        assert_eq!(preview_quality(preview_detail(quality)), quality);
    }
}

/// A store of an older build: the required methods only, so the display
/// settings are refused.
struct Bare;

impl PreferencesStore for Bare {
    fn appearance(
        &self,
    ) -> Result<
        Option<openrecord_application::ports::preferences::AppearancePreferences>,
        openrecord_application::errors::ApplicationError,
    > {
        Ok(None)
    }
    fn save_appearance(
        &self,
        _: openrecord_application::ports::preferences::AppearancePreferences,
    ) -> Result<(), openrecord_application::errors::ApplicationError> {
        Ok(())
    }
    fn checks_for_updates(&self) -> Result<bool, openrecord_application::errors::ApplicationError> {
        Ok(true)
    }
    fn save_checks_for_updates(
        &self,
        _: bool,
    ) -> Result<(), openrecord_application::errors::ApplicationError> {
        Ok(())
    }
    fn recordings_folder(
        &self,
    ) -> Result<Option<std::path::PathBuf>, openrecord_application::errors::ApplicationError> {
        Ok(None)
    }
    fn save_recordings_folder(
        &self,
        _: Option<&std::path::Path>,
    ) -> Result<(), openrecord_application::errors::ApplicationError> {
        Ok(())
    }
    fn file_name_template(
        &self,
    ) -> Result<
        Option<openrecord_domain::naming::FileNameTemplate>,
        openrecord_application::errors::ApplicationError,
    > {
        Ok(None)
    }
    fn save_file_name_template(
        &self,
        _: Option<&openrecord_domain::naming::FileNameTemplate>,
    ) -> Result<(), openrecord_application::errors::ApplicationError> {
        Ok(())
    }
    fn camera_name(
        &self,
    ) -> Result<
        Option<openrecord_application::ports::virtual_camera::CameraName>,
        openrecord_application::errors::ApplicationError,
    > {
        Ok(None)
    }
    fn save_camera_name(
        &self,
        _: &openrecord_application::ports::virtual_camera::CameraName,
    ) -> Result<(), openrecord_application::errors::ApplicationError> {
        Ok(())
    }
    fn disk_space_limits(
        &self,
    ) -> Result<
        Option<openrecord_application::ports::preferences::DiskSpaceLimits>,
        openrecord_application::errors::ApplicationError,
    > {
        Ok(None)
    }
    fn save_disk_space_limits(
        &self,
        _: Option<openrecord_application::ports::preferences::DiskSpaceLimits>,
    ) -> Result<(), openrecord_application::errors::ApplicationError> {
        Ok(())
    }
}
