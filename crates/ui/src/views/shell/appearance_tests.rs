//! The appearance across a restart and the system's contrast (TASK.md
//! 11.2c, ADR-0157): a theme edited in one window is saved through the
//! preferences port and a window opened over the same store comes back in
//! it, and the palette follows the system's high-contrast setting, when
//! the window opens and when it comes back to the front, without saving
//! it; its surfaces turn opaque the same way while the system's
//! transparency effects are off (ADR-0157). An edit still waiting for its delayed save is saved when the app
//! quits. Over in-memory services in GPUI's test window (ADR-0040),
//! nothing on screen; the file format itself is tested in
//! `openrecord-storage`.

use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, Window};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::ports::system_contrast::FixedContrast;

use super::{Shell, SAVE_DELAY};
use crate::services::UiServices;
use crate::theme::{
    Appearance, BlurMaterial, Contrast, Percent, ThemeKind, ThemeSettings, Transparency,
};

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// A window over `store` and `contrast`, its appearance read from the
/// store as `app::run` reads it before opening the window.
fn open(
    store: &Arc<InMemoryPreferencesStore>,
    contrast: &Arc<FixedContrast>,
) -> (VisualTestContext, Entity<Shell>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(store) as Arc<dyn PreferencesStore>,
        system_contrast: Arc::clone(contrast) as _,
        ..UiServices::in_memory()
    });
    let saved = store.appearance().expect("the store answers");
    let settings = saved.map_or_else(ThemeSettings::default, ThemeSettings::from_preferences);
    let window = app.open_window(size(px(1440.0), px(900.0)), move |window, cx| {
        Shell::new(settings, window, cx)
    });
    let shell = window
        .root(&mut app)
        .expect("the window's root is the shell");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    for _ in 0..3 {
        frame(&mut cx);
    }
    (cx, shell)
}

/// The settings of the window, as the shell and the views see them.
fn shown(shell: &Entity<Shell>, cx: &mut VisualTestContext) -> (ThemeSettings, ThemeSettings) {
    let own = shell.read_with(cx, |shell, _| *shell.settings());
    let global = cx.update(|_, cx| cx.global::<Appearance>().settings);
    (own, global)
}

/// Let the delayed save run.
fn settle_save(cx: &mut VisualTestContext) {
    cx.executor()
        .advance_clock(SAVE_DELAY + Duration::from_millis(100));
    frame(cx);
}

fn edited() -> ThemeSettings {
    ThemeSettings {
        theme: ThemeKind::LightGlass,
        window_opacity: Percent::new(40),
        blur: Percent::new(0),
        material: BlurMaterial::Mica,
        glow: Percent::new(75),
        light: Percent::new(10),
        opaque: false,
        opaque_canvases: false,
        pointer_sheen: true,
        contrast: Contrast::Standard,
        transparency: Transparency::Standard,
    }
}

#[test]
fn a_saved_theme_is_restored_when_the_window_opens() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    store
        .save_appearance(edited().to_preferences())
        .expect("saved");
    let (mut cx, shell) = open(&store, &Arc::new(FixedContrast::standard()));
    let (own, global) = shown(&shell, &mut cx);
    assert_eq!(own, edited());
    assert_eq!(global, edited());
    let drawn = cx.update(|_, cx| cx.global::<Appearance>().settings.palette().window);
    assert_eq!(drawn, edited().palette().window, "Light Glass drawn");
}

#[test]
fn a_theme_edited_in_one_window_opens_the_next() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let contrast = Arc::new(FixedContrast::standard());
    let (mut cx, shell) = open(&store, &contrast);
    assert_eq!(shown(&shell, &mut cx).0, ThemeSettings::default());
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.update_settings(|settings| *settings = edited(), window, cx);
        });
    });
    settle_save(&mut cx);
    assert_eq!(
        store.appearance().expect("the store answers"),
        Some(edited().to_preferences())
    );
    drop(cx);

    let (mut next, shell) = open(&store, &contrast);
    assert_eq!(shown(&shell, &mut next), (edited(), edited()));
}

#[test]
fn an_edit_still_waiting_for_its_save_is_saved_when_the_app_quits() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, shell) = open(&store, &Arc::new(FixedContrast::standard()));
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.update_settings(|settings| *settings = edited(), window, cx);
        });
    });
    // Quit before the delayed save runs: the edit is still waiting.
    cx.executor().advance_clock(SAVE_DELAY / 2);
    cx.run_until_parked();
    assert_eq!(store.appearance().expect("the store answers"), None);
    cx.quit();
    assert_eq!(
        store.appearance().expect("the store answers"),
        Some(edited().to_preferences()),
        "saved by the quit"
    );
}

#[test]
fn the_palette_follows_the_system_high_contrast_and_saves_nothing() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    store
        .save_appearance(edited().to_preferences())
        .expect("saved");
    let contrast = Arc::new(FixedContrast::high());
    let (mut cx, shell) = open(&store, &contrast);
    let high = ThemeSettings {
        contrast: Contrast::High,
        ..edited()
    };
    assert_eq!(shown(&shell, &mut cx), (high, high), "high from the start");
    let window = cx.update(|_, cx| cx.global::<Appearance>().settings.palette().window);
    assert!((window.a - 1.0).abs() < f32::EPSILON, "drawn opaque");

    // The user turns high contrast off in the system, then comes back.
    contrast.set_high(false);
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    frame(&mut cx);
    assert_eq!(shown(&shell, &mut cx), (edited(), edited()));

    // And on again.
    contrast.set_high(true);
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    frame(&mut cx);
    assert_eq!(shown(&shell, &mut cx), (high, high));

    // Following the system is not an edit: the saved appearance is the
    // user's, unchanged, and none of it says high contrast.
    settle_save(&mut cx);
    assert_eq!(
        store.appearance().expect("the store answers"),
        Some(edited().to_preferences())
    );
    let edits = shell.read_with(&cx, |shell, _| shell.edits);
    assert_eq!(edits, 0);

    // An edit made in high contrast keeps it on screen and saves the
    // edit alone.
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            shell.update_settings(|settings| settings.glow = Percent::new(5), window, cx);
        });
    });
    settle_save(&mut cx);
    let glow = ThemeSettings {
        glow: Percent::new(5),
        ..edited()
    };
    assert_eq!(
        shown(&shell, &mut cx).1,
        ThemeSettings {
            contrast: Contrast::High,
            ..glow
        }
    );
    assert_eq!(
        store.appearance().expect("the store answers"),
        Some(glow.to_preferences())
    );
}

#[test]
fn the_window_follows_the_system_transparency_effects_and_saves_nothing() {
    let store = Arc::new(InMemoryPreferencesStore::default());
    let system = Arc::new(FixedContrast::standard());
    let glass = ThemeSettings::default();
    let opaque = ThemeSettings {
        transparency: Transparency::Reduced,
        ..glass
    };
    // Off before the start: opaque from the first frame.
    system.set_reduces_transparency(true);
    let (mut cx, shell) = open(&store, &system);
    assert_eq!(shown(&shell, &mut cx), (opaque, opaque));
    let animates = |cx: &mut VisualTestContext, shell: &Entity<Shell>| {
        crate::backdrop::animate_resizes(shown(shell, cx).0)
    };
    assert!(animates(&mut cx, &shell), "nothing is blurred any more");
    let window = cx.update(|_, cx| cx.global::<Appearance>().settings.palette().window);
    assert!((window.a - 1.0).abs() < f32::EPSILON, "drawn opaque");

    // Turned on in the system, then back to the window: the glass the
    // user had, and off again.
    system.set_reduces_transparency(false);
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    frame(&mut cx);
    assert_eq!(shown(&shell, &mut cx), (glass, glass));
    assert!(!animates(&mut cx, &shell));
    system.set_reduces_transparency(true);
    cx.deactivate_window();
    cx.update(|window, _| window.activate_window());
    frame(&mut cx);
    assert_eq!(shown(&shell, &mut cx), (opaque, opaque));

    // Nothing of it is the user's edit.
    settle_save(&mut cx);
    assert_eq!(store.appearance().expect("the store answers"), None);
    assert_eq!(shell.read_with(&cx, |shell, _| shell.edits), 0);
}
