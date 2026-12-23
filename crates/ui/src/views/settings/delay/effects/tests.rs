//! What plays beside the delayed content, on the Instant Delay page
//! (`TASK.md` 17.7, 17.10b), in GPUI's test window over in-memory ports,
//! nothing on screen.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::{InMemoryPreferencesStore, InMemorySceneLibrary};
use openrecord_application::ports::preferences::{
    DelayEffectsPreferences, DelayFiller, DelayPolicyPreferences, DelayProfile, PreferencesStore,
};
use openrecord_application::ports::scenes::CollectionKey;
use openrecord_application::services::scene::SceneCollections;

use super::{speed_text, Switch, CATCH_UP, FILLER, FILLER_SCENE, REPLAYS, SLOW};
use crate::locale::{Language, Locale};
use crate::native::file_dialog::{FakeFileDialogs, Picked};
use crate::services::{ScenePersistence, SceneServices, UiServices};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

#[test]
fn a_speed_is_written_as_each_language_writes_it() {
    let said = |speed, language| speed_text(speed, language);
    assert_eq!(said(50, Language::English), "0.5x");
    assert_eq!(said(125, Language::English), "1.25x");
    assert_eq!(said(200, Language::English), "2x");
    assert_eq!(said(125, Language::French), "1,25\u{a0}×");
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The page over `preferences` in `profile`, with the scenes named.
fn open(
    preferences: &Arc<InMemoryPreferencesStore>,
    profile: DelayProfile,
    scenes: &[&str],
) -> (VisualTestContext, Entity<SettingsView>, Rc<FakeFileDialogs>) {
    open_over(preferences, profile, scenes, UiServices::in_memory().scenes)
}

/// The same over the collection `edited` has open.
fn open_over(
    preferences: &Arc<InMemoryPreferencesStore>,
    profile: DelayProfile,
    scenes: &[&str],
    edited: SceneServices,
) -> (VisualTestContext, Entity<SettingsView>, Rc<FakeFileDialogs>) {
    preferences
        .save_delay_policy(DelayPolicyPreferences {
            profile,
            ..DelayPolicyPreferences::DEFAULT
        })
        .unwrap();
    let mut app = TestAppContext::single();
    let services = UiServices {
        preferences: Arc::clone(preferences) as Arc<dyn PreferencesStore>,
        scenes: edited,
        ..UiServices::in_memory()
    };
    for name in scenes {
        services.scenes.service.add_scene(Some(name)).unwrap();
    }
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::from_system_tags(["en-US"]));
    let dialogs = app.update(FakeFileDialogs::install);
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window.root(&mut app).expect("the window's root");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::InstantDelay, cx);
    });
    frame(&mut cx);
    frame(&mut cx);
    (cx, view, dialogs)
}

/// Give the control `id` at `index` the focus and press `key` on it.
fn press(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    (id, index): (&str, u64),
    key: &str,
) {
    let focus = view
        .read_with(cx, |view, _| view.focus.existing(id, index))
        .unwrap_or_else(|| panic!("{id} {index} is not drawn"));
    cx.update(|window, cx| window.focus(&focus, cx));
    frame(cx);
    crate::test_keys::press(cx, key);
    frame(cx);
}

fn drawn(view: &Entity<SettingsView>, cx: &VisualTestContext, id: &str) -> bool {
    view.read_with(cx, |view, _| view.focus.existing(id, 0).is_some())
}

#[test]
fn each_profile_shows_what_it_plays_and_nothing_is_saved_by_looking() {
    for (profile, clips, codecs) in [
        (DelayProfile::Competitive, false, false),
        (DelayProfile::Balanced, true, false),
        (DelayProfile::Cinematic, true, true),
    ] {
        let preferences = Arc::new(InMemoryPreferencesStore::default());
        let (cx, view, _) = open(&preferences, profile, &[]);
        assert_eq!(drawn(&view, &cx, FILLER), clips, "{profile:?}");
        assert_eq!(drawn(&view, &cx, REPLAYS), clips, "{profile:?}");
        assert_eq!(drawn(&view, &cx, SLOW), codecs, "{profile:?}");
        assert_eq!(drawn(&view, &cx, CATCH_UP), codecs, "{profile:?}");
        assert_eq!(drawn(&view, &cx, Switch::Sign.id()), codecs, "{profile:?}");
        assert!(drawn(&view, &cx, Switch::SkipMarked.id()));
        assert_eq!(preferences.delay_effects().unwrap(), None);
    }
}

#[test]
fn every_choice_is_saved_as_it_is_made_and_keeps_the_others() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view, _) = open(&preferences, DelayProfile::Cinematic, &[]);
    let saved = || preferences.delay_effects().unwrap().unwrap();
    press(&view, &mut cx, (SLOW, 0), "right");
    assert_eq!(saved().slow_motion, Some(75));
    press(&view, &mut cx, (SLOW, 0), "right");
    assert_eq!(saved().slow_motion, Some(50));
    press(&view, &mut cx, (CATCH_UP, 0), "right");
    assert_eq!(saved().catch_up, Some(105));
    press(&view, &mut cx, (REPLAYS, 0), "right");
    assert_eq!(saved().max_replays, 5);
    for switch in [Switch::Sign, Switch::BroadcastOnly, Switch::SkipMarked] {
        press(&view, &mut cx, (switch.id(), 0), "enter");
    }
    assert_eq!(
        saved(),
        DelayEffectsPreferences {
            filler: DelayFiller::Replay,
            smart_replays: true,
            broadcast_only: false,
            max_replays: 5,
            replay_sign: true,
            slow_motion: Some(50),
            catch_up: Some(105),
            skip_marked: false,
        }
    );
    assert_eq!(
        view.read_with(&cx, |view, _| view.delay.effects.shown().cloned()),
        Some(saved())
    );
}

#[test]
fn a_file_is_asked_for_and_cancelling_keeps_the_last_moments() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view, dialogs) = open(&preferences, DelayProfile::Balanced, &[]);
    press(&view, &mut cx, (FILLER, 0), "right");
    assert_eq!(preferences.delay_effects().unwrap(), None, "cancelled");

    let path = if cfg!(windows) {
        PathBuf::from("C:\\Pictures\\brb.png")
    } else {
        PathBuf::from("/pictures/brb.png")
    };
    dialogs.answer_open(Picked::Chosen(vec![path.clone()]));
    press(&view, &mut cx, (FILLER, 0), "right");
    let saved = preferences.delay_effects().unwrap().unwrap();
    assert_eq!(saved.filler, DelayFiller::Media(path));
}

#[test]
fn a_scene_is_chosen_among_the_users() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view, _) = open(&preferences, DelayProfile::Balanced, &["Game", "BRB"]);
    let scenes: Vec<_> = cx.update(|_, cx| {
        super::scenes(cx)
            .1
            .into_iter()
            .map(|(scene, _)| scene)
            .collect()
    });
    // The right end of the choice: a scene, the first one.
    press(&view, &mut cx, (FILLER, 0), "end");
    let filler = || preferences.delay_effects().unwrap().unwrap().filler;
    let chosen = |index: usize| DelayFiller::Scene {
        scene: scenes[index],
        collection: None,
    };
    assert_eq!(filler(), chosen(0));
    press(&view, &mut cx, (FILLER_SCENE, scenes[1].get()), "enter");
    assert_eq!(filler(), chosen(1));
}

#[test]
fn a_scene_chosen_in_another_collection_is_not_lit_as_this_ones() {
    let collections = Arc::new(
        SceneCollections::open(Arc::new(InMemorySceneLibrary::default()))
            .unwrap()
            .collections,
    );
    let brb = collections.service().add_scene(Some("BRB")).unwrap();
    let first = collections.open_key();
    let other = collections.duplicate(None).unwrap();
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let edited = SceneServices::from_collections(
        Arc::clone(&collections),
        UiServices::in_memory().scenes.files,
        ScenePersistence::Memory,
    );
    let (mut cx, view, _) = open_over(&preferences, DelayProfile::Balanced, &[], edited);
    let filler = || preferences.delay_effects().unwrap().unwrap().filler;
    let of = |collection: &CollectionKey| DelayFiller::Scene {
        scene: brb,
        collection: Some(collection.clone()),
    };
    let state = |view: &Entity<SettingsView>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, cx| {
            let effects = view.delay.effects.shown().cloned().unwrap();
            let (key, scenes) = super::scenes(cx);
            super::chosen_scene(&effects.filler, key.as_ref(), &scenes)
        })
    };
    press(&view, &mut cx, (FILLER, 0), "end");
    assert_eq!(filler(), of(&first));
    assert_eq!(state(&view, &mut cx), Some(Ok(brb)));

    // The same number is there, and is another scene.
    collections.switch(&other).unwrap();
    assert_eq!(state(&view, &mut cx), Some(Err(())), "said to be missing");
    view.update(&mut cx, |_, cx| cx.notify());
    frame(&mut cx);
    press(&view, &mut cx, (FILLER_SCENE, brb.get()), "enter");
    assert_eq!(filler(), of(&other), "chosen here, by the user");
}
