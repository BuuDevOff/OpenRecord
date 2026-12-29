//! The delay of each channel on the Instant Delay page: the warnings in
//! words, and the section in GPUI's test window over in-memory ports,
//! nothing on screen.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::{InMemoryDestinationRepository, InMemoryPreferencesStore};
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::preferences::{
    DelayPlanPreferences, DestinationDelaySetting, PreferencesStore,
};
use openrecord_application::services::delay_multistream::Exposure;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::delay::{DelayError, StreamDelay};
use openrecord_domain::stream::{Destination, Protocol};

use super::{large_drop, moved_lines, plan_lines, Listed, Which, ALLOW, COVER};
use crate::locale::{Language, Locale};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

const PUBLIC: u64 = 3;
const CUSTOM: u64 = 4;

fn delay(seconds: u32) -> StreamDelay {
    StreamDelay::from_seconds(seconds).unwrap()
}

fn listed() -> Vec<Listed> {
    vec![
        Listed {
            id: DestinationId::from_raw(PUBLIC),
            name: "nova_plays".into(),
            exposure: Exposure::Public,
            on: true,
            moved: None,
        },
        Listed {
            id: DestinationId::from_raw(CUSTOM),
            name: "friends".into(),
            exposure: Exposure::Exempt,
            on: true,
            moved: None,
        },
    ]
}

#[test]
fn a_public_channel_allowed_below_the_minimum_is_warned_about_in_words() {
    let mut plan = DelayPlanPreferences {
        per_destination: true,
        minimum: delay(120),
        ..DelayPlanPreferences::DEFAULT
    };
    plan.set(DestinationDelaySetting {
        destination: DestinationId::from_raw(PUBLIC),
        delay: delay(30),
        below_minimum_allowed: true,
        protected: None,
    });
    let lines = plan_lines(&plan, StreamDelay::OFF, &listed(), Language::English);
    assert_eq!(
        lines,
        [(
            true,
            "Warning: nova_plays plays 30 s, below the Competitive Protection minimum of 120 s."
                .to_owned()
        )]
    );
    let lines = plan_lines(&plan, StreamDelay::OFF, &listed(), Language::French);
    assert_eq!(
        lines[0].1,
        "Attention\u{a0}: nova_plays diffuse à 30\u{a0}s, sous le minimum de la protection compétitive de 120\u{a0}s."
    );
    // Not allowed: raised, and said without a warning; the custom server
    // is never named.
    plan.set(DestinationDelaySetting {
        destination: DestinationId::from_raw(PUBLIC),
        delay: delay(30),
        below_minimum_allowed: false,
        protected: None,
    });
    assert_eq!(
        plan_lines(&plan, StreamDelay::OFF, &listed(), Language::English),
        [(
            false,
            "nova_plays plays 120 s: Competitive Protection raised it to the minimum.".to_owned()
        )]
    );
    // No minimum, nothing said.
    plan.minimum = StreamDelay::OFF;
    assert_eq!(
        plan_lines(&plan, delay(5), &listed(), Language::English),
        Vec::new()
    );
}

#[test]
fn a_large_drop_is_found_and_named_and_a_rise_is_not() {
    let before = DelayPlanPreferences {
        minimum: delay(120),
        ..DelayPlanPreferences::DEFAULT
    };
    let after = DelayPlanPreferences {
        minimum: delay(20),
        ..before.clone()
    };
    assert_eq!(
        large_drop(&before, &after, StreamDelay::OFF, &listed()),
        Some(("nova_plays".to_owned(), delay(20)))
    );
    assert_eq!(
        large_drop(&after, &before, StreamDelay::OFF, &listed()),
        None
    );
}

/// A delay holds back the program, which every channel then streams: the
/// page says which channel loses its canvas, once a delay is set.
#[test]
fn a_channel_that_loses_its_canvas_to_a_delay_is_told() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    destinations
        .upsert(channel(1, "instagram", "tall"))
        .unwrap();
    let (mut cx, view) = open_over(&preferences, &destinations);
    let told = |view: &Entity<SettingsView>, cx: &VisualTestContext, target, language| {
        let shown = view.read_with(cx, |view, _| view.delay.plan.shown.clone());
        let (plan, channels) = shown.expect("the channels are read");
        moved_lines(&plan, target, &channels, language)
    };
    assert_eq!(
        told(&view, &cx, StreamDelay::OFF, Language::English),
        Vec::<String>::new()
    );
    assert_eq!(
        told(&view, &cx, delay(30), Language::English),
        ["With a delay, tall streams the PC canvas instead of Mobile. To keep Mobile, set every delay to 0."]
    );
    assert_eq!(
        told(&view, &cx, delay(30), Language::French),
        ["Avec un délai, tall diffuse le canevas PC au lieu de Mobile. Pour garder Mobile, mettez tous les délais à 0."]
    );
    // The minimum of Competitive Protection is a delay too.
    submit(&view, &mut cx, Which::Minimum, "120");
    let lines = told(&view, &cx, StreamDelay::OFF, Language::English);
    assert_eq!(lines.len(), 1, "{lines:?}");
}

#[test]
fn the_settings_of_a_removed_channel_are_dropped_when_the_section_reads() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut plan = DelayPlanPreferences::DEFAULT;
    for id in [PUBLIC, 99] {
        plan.set(DestinationDelaySetting {
            destination: DestinationId::from_raw(id),
            delay: delay(30),
            below_minimum_allowed: true,
            protected: None,
        });
    }
    preferences.save_delay_plan(&plan).unwrap();
    let (_cx, _view) = open(&preferences);
    let kept = saved(&preferences);
    assert!(kept.setting(DestinationId::from_raw(PUBLIC)).is_some());
    assert_eq!(kept.setting(DestinationId::from_raw(99)), None);
}

fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

fn channel(id: u64, platform: &str, name: &str) -> Destination {
    Destination {
        id: DestinationId::from_raw(id),
        platform: PlatformId::new(platform),
        channel: name.into(),
        protocol: Protocol::Rtmp,
        ingest_url: Some("rtmp://127.0.0.1/live".into()),
        enabled: true,
    }
}

fn open(preferences: &Arc<InMemoryPreferencesStore>) -> (VisualTestContext, Entity<SettingsView>) {
    open_over(
        preferences,
        &Arc::new(InMemoryDestinationRepository::default()),
    )
}

/// The page over `destinations`, given the two channels first.
fn open_over(
    preferences: &Arc<InMemoryPreferencesStore>,
    destinations: &Arc<InMemoryDestinationRepository>,
) -> (VisualTestContext, Entity<SettingsView>) {
    open_in(preferences, destinations, "en-US", 1280.0)
}

/// The same in the language of `tag`, in a window `width` wide.
fn open_in(
    preferences: &Arc<InMemoryPreferencesStore>,
    destinations: &Arc<InMemoryDestinationRepository>,
    tag: &str,
    width: f32,
) -> (VisualTestContext, Entity<SettingsView>) {
    destinations
        .upsert(channel(PUBLIC, "youtube", "nova_plays"))
        .unwrap();
    destinations
        .upsert(channel(CUSTOM, "custom", "friends"))
        .unwrap();
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences: Arc::clone(preferences) as Arc<dyn PreferencesStore>,
        destinations: Arc::clone(destinations) as Arc<dyn DestinationRepository>,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    app.set_global(Locale::from_system_tags([tag]));
    let window = app.open_window(size(px(width), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window.root(&mut app).expect("the window's root");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::InstantDelay, cx);
    });
    frame(&mut cx);
    frame(&mut cx);
    (cx, view)
}

fn saved(preferences: &InMemoryPreferencesStore) -> DelayPlanPreferences {
    preferences.delay_plan().unwrap().expect("a plan was saved")
}

/// Put `typed` in the field of `which`, then press Enter in it.
fn submit(view: &Entity<SettingsView>, cx: &mut VisualTestContext, which: Which, typed: &str) {
    let input = view.read_with(cx, |view, _| {
        let row = &view.delay.plan;
        match which {
            Which::Minimum => row.minimum.as_ref().map(|field| field.input.clone()),
            Which::Channel(id) => row
                .channels
                .iter()
                .find(|(channel, _)| *channel == id)
                .map(|(_, field)| field.input.clone()),
        }
        .expect("the field is made")
    });
    input.update(cx, |input, cx| input.set_text(typed, cx));
    view.update(cx, |view, cx| view.plan_typed(which, cx));
    view.update(cx, |view, cx| view.save_plan_field(which, cx));
    frame(cx);
}

fn problem(
    view: &Entity<SettingsView>,
    cx: &VisualTestContext,
    which: Which,
) -> Option<DelayError> {
    view.read_with(cx, |view, _| {
        let row = &view.delay.plan;
        match which {
            Which::Minimum => row.minimum.as_ref().and_then(|field| field.problem),
            Which::Channel(id) => row
                .channels
                .iter()
                .find(|(channel, _)| *channel == id)
                .and_then(|(_, field)| field.problem),
        }
    })
}

#[test]
fn the_section_lists_the_channels_and_saves_each_change_at_once() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    let shown = view.read_with(&cx, |view, _| view.delay.plan.shown.clone());
    let (plan, channels) = shown.expect("the plan and the channels are read");
    assert_eq!(plan, DelayPlanPreferences::DEFAULT);
    assert_eq!(channels.len(), 2);
    assert_eq!(channels[0].exposure, Exposure::Public);
    assert_eq!(channels[1].exposure, Exposure::Exempt);
    // Only the public channel has the switch that allows it below.
    view.read_with(&cx, |view, _| {
        assert!(view.focus.existing(ALLOW, PUBLIC).is_some());
        assert!(view.focus.existing(ALLOW, CUSTOM).is_none());
    });

    // A minimum that does not read says why and saves nothing.
    submit(&view, &mut cx, Which::Minimum, "1201");
    assert_eq!(
        problem(&view, &cx, Which::Minimum),
        Some(DelayError::AboveMaximum)
    );
    assert_eq!(preferences.delay_plan().unwrap(), None);
    submit(&view, &mut cx, Which::Minimum, "120");
    assert_eq!(problem(&view, &cx, Which::Minimum), None);
    assert_eq!(saved(&preferences).minimum, delay(120));

    // One delay each, then the public channel's own delay.
    view.update(&mut cx, |view, cx| {
        let plan = view.delay.plan.shown.clone().unwrap().0;
        view.persist_delay_plan(
            DelayPlanPreferences {
                per_destination: true,
                ..plan
            },
            cx,
        );
    });
    frame(&mut cx);
    assert!(saved(&preferences).per_destination);
    let public = DestinationId::from_raw(PUBLIC);
    submit(&view, &mut cx, Which::Channel(public), "30");
    assert_eq!(
        saved(&preferences)
            .setting(public)
            .map(|setting| setting.delay),
        Some(delay(30))
    );

    // Allowed below the minimum, the channel drops from 120 s to 30 s: a
    // large drop, asked first and saved only once the user lowers it.
    view.update(&mut cx, |view, cx| view.toggle_plan_allow(public, cx));
    frame(&mut cx);
    assert!(!saved(&preferences).below_minimum_allowed(public));
    assert!(view.read_with(&cx, |view, _| view.delay.plan.pending.is_some()));
    view.update(&mut cx, |view, cx| view.answer_plan_question(false, cx));
    frame(&mut cx);
    assert!(!saved(&preferences).below_minimum_allowed(public));
    view.update(&mut cx, |view, cx| view.toggle_plan_allow(public, cx));
    frame(&mut cx);
    view.update(&mut cx, |view, cx| view.answer_plan_question(true, cx));
    frame(&mut cx);
    assert!(saved(&preferences).below_minimum_allowed(public));
    let plan = saved(&preferences);
    let lines = plan_lines(&plan, StreamDelay::OFF, &listed(), Language::English);
    assert!(lines.iter().any(|(warns, _)| *warns));
    assert_eq!(
        view.read_with(&cx, |view, _| view.delay.plan.problem.clone()),
        None
    );
}

/// A shortcut set one delay for all while the page was open: a change made
/// on the page does not bring the separate delays back.
#[test]
fn a_change_of_the_page_keeps_what_was_saved_since_it_was_read() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut plan = DelayPlanPreferences {
        per_destination: true,
        ..DelayPlanPreferences::DEFAULT
    };
    preferences.save_delay_plan(&plan).unwrap();
    let (mut cx, view) = open(&preferences);
    plan.per_destination = false;
    preferences.save_delay_plan(&plan).unwrap();
    submit(&view, &mut cx, Which::Minimum, "120");
    let after = saved(&preferences);
    assert_eq!((after.per_destination, after.minimum), (false, delay(120)));
    let shown = view.read_with(&cx, |view, _| view.delay.plan.shown.clone());
    assert_eq!(shown.map(|(plan, _)| plan), Some(after));
}

#[test]
fn each_channel_can_be_covered_or_left_out_by_the_user() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(&preferences);
    // Every channel has the switch, also the custom server.
    view.read_with(&cx, |view, _| {
        assert!(view.focus.existing(COVER, PUBLIC).is_some());
        assert!(view.focus.existing(COVER, CUSTOM).is_some());
    });
    submit(&view, &mut cx, Which::Minimum, "120");
    let (public, custom) = (
        DestinationId::from_raw(PUBLIC),
        DestinationId::from_raw(CUSTOM),
    );
    let raised = |plan: &DelayPlanPreferences| {
        plan_lines(plan, StreamDelay::OFF, &listed(), Language::English)
            .into_iter()
            .map(|(_, line)| line)
            .collect::<Vec<_>>()
    };
    assert_eq!(raised(&saved(&preferences)).len(), 1, "the platform's only");

    // The custom server covered: raised to the minimum, and it may now be
    // allowed below it.
    view.update(&mut cx, |view, cx| view.toggle_plan_cover(custom, cx));
    frame(&mut cx);
    frame(&mut cx);
    assert_eq!(saved(&preferences).protected(custom), Some(true));
    assert!(raised(&saved(&preferences))[1].starts_with("friends plays 120 s"));
    view.read_with(&cx, |view, _| {
        assert!(view.focus.existing(ALLOW, CUSTOM).is_some());
    });
    // Back as its platform says.
    view.update(&mut cx, |view, cx| view.toggle_plan_cover(custom, cx));
    frame(&mut cx);
    assert_eq!(saved(&preferences).protected(custom), None);

    // The platform's channel left out: every channel would drop from
    // 120 s to live, asked first.
    view.update(&mut cx, |view, cx| view.toggle_plan_cover(public, cx));
    frame(&mut cx);
    assert_eq!(saved(&preferences).protected(public), None);
    view.update(&mut cx, |view, cx| view.answer_plan_question(true, cx));
    frame(&mut cx);
    assert_eq!(saved(&preferences).protected(public), Some(false));
    assert_eq!(raised(&saved(&preferences)), Vec::<String>::new());
}

#[test]
fn a_channel_keeps_room_for_its_name_beside_its_switches() {
    // The minimum window, and French, whose words are the longest.
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let plan = DelayPlanPreferences {
        per_destination: true,
        ..DelayPlanPreferences::DEFAULT
    };
    preferences.save_delay_plan(&plan).unwrap();
    for width in [960.0, 1100.0, 1280.0, 1440.0] {
        let destinations = Arc::new(InMemoryDestinationRepository::default());
        let (mut cx, _view) = open_in(&preferences, &destinations, "fr-FR", width);
        let about = cx.debug_bounds("delay-plan-about").expect("a channel");
        assert!(about.size.width >= px(180.0), "{width}: {about:?}");
    }
}

#[test]
fn a_channel_added_since_the_page_was_left_is_listed_when_it_comes_back() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    let (mut cx, view) = open_over(&preferences, &destinations);
    let names = |cx: &VisualTestContext| {
        view.read_with(cx, |view, _| {
            let (_, channels) = view.delay.plan.shown.clone().expect("the section is read");
            channels
                .into_iter()
                .map(|channel| channel.name)
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(names(&cx).len(), 2);
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Destinations, cx);
    });
    frame(&mut cx);
    destinations
        .upsert(channel(5, "twitch", "nova_live"))
        .unwrap();
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::InstantDelay, cx);
    });
    frame(&mut cx);
    frame(&mut cx);
    assert!(names(&cx).contains(&"nova_live".to_owned()));
}
