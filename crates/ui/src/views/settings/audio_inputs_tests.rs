//! Tests of the Sources panel of the Audio page: its words, then adding,
//! delaying and removing inputs from the keyboard in a headless window,
//! over a real routing service and a fixed list of devices.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::AudioDeviceError;
use openrecord_application::ports::audio_inputs::AudioInputOffers;
use openrecord_application::ports::plugin_sounds::PluginSoundState;
use openrecord_domain::audio_routing::{
    default_document, NetworkSource, NetworkSourceError, NodeRef,
};
use openrecord_domain::plugin::PluginId;

use super::super::SettingsCategory;
use super::*;
use crate::services::AudioServices;
use crate::theme::{Appearance, ThemeSettings};

fn device(id: &str) -> DeviceRef {
    DeviceRef {
        endpoint_id: id.to_owned(),
        name_hint: Some(format!("The {id}")),
        stable_id: None,
    }
}

fn game() -> InputKind {
    InputKind::Application {
        executable: "game.exe".into(),
    }
}

/// A default microphone, a headset, the default playback device and a
/// game; counts how often it was asked.
#[derive(Default)]
struct Listed {
    asked: AtomicUsize,
    /// Where the plugins that provide sound stand.
    plugins: Mutex<Vec<PluginSoundSource>>,
}

fn tone() -> PluginId {
    PluginId::parse("org.example.tone").expect("an identifier")
}

impl AudioInputOffers for Listed {
    fn offers(&self) -> Result<InputOffers, AudioDeviceError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let offer = |name: Option<&str>, kind| InputOffer {
            name: name.map(str::to_owned),
            kind,
        };
        Ok(InputOffers {
            devices: vec![
                offer(None, InputKind::DefaultCapture),
                offer(Some("The headset"), InputKind::Capture(device("headset"))),
                offer(None, InputKind::DefaultLoopback),
            ],
            applications: vec![offer(Some("A Game"), game())],
            applications_refused: None,
            plugins: vec![offer(Some("A Tone"), InputKind::of_plugin(&tone()))],
        })
    }

    fn plugins(&self) -> Vec<PluginSoundSource> {
        self.plugins.lock().expect("no test panicked").clone()
    }
}

#[test]
fn every_kind_of_source_is_named_in_both_languages() {
    let kinds = [
        InputKind::DefaultCapture,
        InputKind::DefaultLoopback,
        InputKind::Capture(device("headset")),
        InputKind::Loopback(device("headset")),
        game(),
        InputKind::MediaFile {
            path: "C:/Users/someone/music.wav".into(),
            looping: false,
        },
        InputKind::Network(
            NetworkSource::parse("http://192.0.2.7:8000/live.wav").expect("a source"),
        ),
        InputKind::of_plugin(&tone()),
        // One this build cannot play.
        InputKind::Plugin {
            plugin: "org.example.tone".into(),
            source: "second".into(),
        },
    ];
    let words =
        |language| -> Vec<String> { kinds.iter().map(|k| kind_words(k, language)).collect() };
    let english = words(Language::English);
    assert_eq!(english[2], "The headset");
    assert_eq!(english[3], "What The headset plays");
    assert!(english[4].contains("game.exe"));
    assert!(!english[5].contains("someone"), "a path stays out");
    assert!(english[6].contains("http://192.0.2.7:8000/live.wav"));
    for (english, french) in english.iter().zip(words(Language::French)) {
        assert!(!french.is_empty() && (*english != french || english == "The headset"));
    }
}

#[test]
fn a_delay_moves_by_ten_milliseconds_within_its_range() {
    assert_eq!(stepped_delay(0, false), 0);
    assert_eq!(stepped_delay(5, false), 0);
    assert_eq!(stepped_delay(0, true), 10);
    assert_eq!(stepped_delay(995, true), MAX_SYNC_OFFSET_MS);
    assert_eq!(stepped_delay(MAX_SYNC_OFFSET_MS, true), MAX_SYNC_OFFSET_MS);
}

#[test]
fn what_the_routing_has_is_not_offered_again() {
    let offers = Listed::default().offers().expect("the offers");
    let document = default_document();
    let left: Vec<&InputKind> = missing(&offers.devices, &document)
        .map(|o| &o.kind)
        .collect();
    assert_eq!(
        left,
        [
            &InputKind::DefaultCapture,
            &InputKind::Capture(device("headset"))
        ]
    );
}

/// The Audio page over an in-memory routing and the fixed list.
fn audio_page() -> (
    Entity<SettingsView>,
    VisualTestContext,
    Arc<AudioRoutingService>,
    Arc<Listed>,
) {
    let routing = Arc::new(
        AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .expect("the routing opens"),
    );
    let mut audio = AudioServices::unavailable("unused");
    audio.routing = Some(Arc::clone(&routing));
    let listed = Arc::new(Listed::default());
    let services = UiServices {
        audio,
        audio_inputs: Arc::clone(&listed) as Arc<dyn AudioInputOffers>,
        ..UiServices::in_memory()
    };
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(960.0), px(720.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(SettingsCategory::Audio, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    (view, cx, routing, listed)
}

/// Focus the page control named `kind` and `index`, then press Enter.
fn press_on(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    kind: &'static str,
    index: u64,
) {
    let focus = view.update(cx, |view, cx| view.focus.get(kind, index, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    let keystroke = gpui::Keystroke::parse("enter").expect("a key name");
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui::KeyUpEvent { keystroke });
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
}

#[test]
fn a_microphone_and_an_application_are_added_delayed_and_removed_from_the_page() {
    let (view, mut cx, routing, listed) = audio_page();
    // Drawing the page lists nothing: the user asks.
    assert_eq!(listed.asked.load(Ordering::SeqCst), 0);
    press_on(&view, &mut cx, "audio-sources-list", 0);
    assert_eq!(listed.asked.load(Ordering::SeqCst), 1);

    // The first offer is the default microphone. It feeds Master.
    press_on(&view, &mut cx, "audio-source-add", 0);
    let document = routing.document();
    assert_eq!(document.inputs.len(), 2);
    let microphone = &document.inputs[1];
    assert_eq!(microphone.name, "Microphone");
    assert_eq!(microphone.kind, InputKind::DefaultCapture);
    let master = NodeRef::Bus(document.master().expect("a master").id);
    assert!(document
        .connections
        .iter()
        .any(|c| c.from == NodeRef::Input(microphone.id) && c.to == master));

    // It is offered no more: the headset is first, then the game.
    press_on(&view, &mut cx, "audio-source-add", 1);
    let document = routing.document();
    assert_eq!(document.inputs[2].name, "A Game");
    assert_eq!(document.inputs[2].kind, game());

    // The microphone 20 ms later, then 10.
    let id = document.inputs[1].id;
    let delay = |routing: &AudioRoutingService| routing.document().inputs[1].sync_offset_ms;
    press_on(&view, &mut cx, "audio-delay-more", id.get());
    press_on(&view, &mut cx, "audio-delay-more", id.get());
    assert_eq!(delay(&routing), 20);
    press_on(&view, &mut cx, "audio-delay-less", id.get());
    assert_eq!(delay(&routing), 10);

    // Removed, and brought back by one undo with its delay.
    press_on(&view, &mut cx, "audio-source-remove", id.get());
    assert_eq!(routing.document().inputs.len(), 2);
    routing.undo().expect("an undo");
    assert_eq!(delay(&routing), 10);
    view.read_with(&cx, |view, _| assert_eq!(view.audio_inputs.problem, None));

    // Leaving the page forgets what was listed.
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::General, cx);
        view.select(SettingsCategory::Audio, cx);
    });
    cx.run_until_parked();
    view.read_with(&cx, |view, _| {
        assert!(!view.audio_inputs.open);
        assert!(view.audio_inputs.offers.is_none());
    });
    assert_eq!(listed.asked.load(Ordering::SeqCst), 1);
}

/// A plugin that provides sound is offered, added, and its row says where
/// it stands from then on, read with the devices of the page.
#[test]
fn a_plugin_is_added_from_the_page_which_says_how_it_goes() {
    let (view, mut cx, routing, listed) = audio_page();
    let said =
        |cx: &VisualTestContext| view.read_with(cx, |view, _| view.audio_inputs.plugins.clone());
    let read_again = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(super::super::audio_devices::DEVICE_POLL);
        cx.run_until_parked();
    };
    press_on(&view, &mut cx, "audio-sources-list", 0);
    // Two devices, the game, then the plugin.
    press_on(&view, &mut cx, "audio-source-add", 3);
    let input = routing.document().inputs[1].clone();
    assert_eq!(input.name, "A Tone");
    assert_eq!(input.kind, InputKind::of_plugin(&tone()));
    // Where it stands is not read yet: it is not said to be missing.
    let words = audio_plugins::words(&input.kind, said(&cx).as_deref(), Language::English);
    assert_eq!(
        words.as_deref(),
        Some(text(Key::AudioSourcePluginUnread, Language::English))
    );

    // Not listed: it was removed since.
    read_again(&mut cx);
    assert_eq!(said(&cx), Some(Vec::new()));
    let source = |state, late| PluginSoundSource {
        plugin: tone(),
        name: "A Tone".into(),
        state,
        late,
    };
    for (state, late) in [(PluginSoundState::Running, 3), (PluginSoundState::Off, 3)] {
        *listed.plugins.lock().expect("no test panicked") = vec![source(state, late)];
        read_again(&mut cx);
        assert_eq!(said(&cx), Some(vec![source(state, late)]));
    }
}

/// A sound of the network: what is wrong is said under the field, then
/// it is added and heard in the Master mix.
#[test]
fn a_network_sound_is_checked_then_added() {
    let (view, mut cx, routing, _) = audio_page();
    press_on(&view, &mut cx, "audio-network-form", 0);
    let error = |cx: &VisualTestContext| {
        view.read_with(cx, |view, _| {
            view.audio_inputs.network.as_ref().map(|form| form.error)
        })
    };
    let add = |cx: &mut VisualTestContext, typed: &str| {
        let field = view.read_with(cx, |view, _| {
            let form = view.audio_inputs.network.as_ref().expect("the form");
            form.address.clone()
        });
        field.update(cx, |input, cx| input.set_text(typed, cx));
        press_on(&view, cx, "audio-network-add", 0);
    };
    for (typed, wrong) in [
        ("", NetworkSourceError::Address),
        ("https://desk/live.wav", NetworkSourceError::Protocol),
        ("http://me:secret@desk/", NetworkSourceError::Password),
    ] {
        add(&mut cx, typed);
        assert_eq!(error(&cx), Some(Some(wrong)), "{typed}");
        assert_eq!(routing.document().inputs.len(), 1);
    }
    add(&mut cx, " desk:8000/live.wav ");
    assert_eq!(error(&cx), None, "the form closes");
    let document = routing.document();
    let added = &document.inputs[1];
    assert_eq!(added.name, "Network");
    let source = NetworkSource::parse("http://desk:8000/live.wav").expect("a source");
    assert_eq!(added.kind, InputKind::Network(source));
    let master = NodeRef::Bus(document.master().expect("a master").id);
    assert!(document
        .connections
        .iter()
        .any(|c| c.from == NodeRef::Input(added.id) && c.to == master));

    // The form is forgotten with the page.
    press_on(&view, &mut cx, "audio-network-form", 0);
    assert_eq!(error(&cx), Some(None));
    view.update(&mut cx, SettingsView::leave);
    assert_eq!(error(&cx), None);
}
