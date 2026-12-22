//! Tests of the VOD track and the channels' mixes on the Audio page: the
//! edits over a document, then the page in a headless window driven from
//! the keyboard over a real routing service.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio_engine::{NodeKey, SourceKey, TapId};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_domain::audio_routing::{
    default_document, validate, BusKind, ChannelLayout, InputKind,
};
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::super::SettingsCategory;
use super::*;
use crate::services::AudioServices;
use crate::theme::{Appearance, ThemeSettings};

/// `document` with `edit` made, which must change it and keep it valid.
fn made(document: &RoutingDocument, edit: ChannelEdit) -> RoutingDocument {
    let mut changed = document.clone();
    changed.routes = edited(document, edit).expect("the edit is offered");
    validate(&changed).expect("the edited document validates");
    changed
}

#[test]
fn the_vod_track_is_none_or_a_track_streams_can_carry() {
    let mut document = default_document();
    document.tracks[4].layout = ChannelLayout::FivePointOne;
    let names: Vec<String> = vod_choices(&document).into_iter().map(|(_, n)| n).collect();
    assert_eq!(
        names,
        ["Track 1", "Track 2", "Track 3", "Track 4", "Track 6"]
    );
    let (sixth, wide) = (document.tracks[5].id, document.tracks[4].id);
    assert_eq!(edited(&document, ChannelEdit::Vod(None)), None);
    assert_eq!(edited(&document, ChannelEdit::Vod(Some(wide))), None);
    let kept = made(&document, ChannelEdit::Vod(Some(sixth)));
    assert_eq!(kept.routes.vod, Some(sixth));
    assert_eq!(made(&kept, ChannelEdit::Vod(None)).routes.vod, None);
}

#[test]
fn a_channel_takes_the_stream_mix_a_bus_a_track_or_a_mix_of_its_own() {
    let mut document = default_document();
    let add = document.add_bus_command("Cue", BusKind::Monitor, ChannelLayout::Stereo);
    add.apply(&mut document).expect("the bus is added");
    let cue = MixRef::Bus(document.buses.last().expect("the bus").id);
    let channel = DestinationId::from_raw(7);
    let other = DestinationId::from_raw(8);
    let mix = |choice| ChannelEdit::Mix { channel, choice };
    assert_eq!(choice_of(&document, channel), MixChoice::Stream);
    assert_eq!(edited(&document, mix(MixChoice::Stream)), None);
    // A monitoring bus is not sent to a platform.
    assert_eq!(edited(&document, mix(MixChoice::Follow(cue))), None);
    let choices = mix_choices(&document, Language::English);
    assert_eq!(choices.first().map(|c| c.0), Some(MixChoice::Stream));
    assert_eq!(choices.last().map(|c| c.0), Some(MixChoice::Own));
    assert!(!choices.iter().any(|(_, name)| name == "Cue"));

    let second = MixRef::Track(document.tracks[1].id);
    let follows = made(&document, mix(MixChoice::Follow(second)));
    assert_eq!(choice_of(&follows, channel), MixChoice::Follow(second));
    assert_eq!(choice_of(&follows, other), MixChoice::Stream);
    assert_eq!(
        mix_caption(&follows, channel, Language::English),
        "Carries Track 2."
    );
    let own = made(&follows, mix(MixChoice::Own));
    let desktop = own.inputs[0].id;
    assert_eq!(own_level(&own, channel, desktop), Some(1.0));
    assert_eq!(own.routes.destination_mixes.len(), 1);
    let back = made(&own, mix(MixChoice::Stream));
    assert_eq!(back.routes.destination_mixes, vec![]);

    // A 5.1 track is not sent: the page says what is.
    let mut wide = follows;
    wide.tracks[1].layout = ChannelLayout::FivePointOne;
    let said = mix_caption(&wide, channel, Language::English);
    assert!(said.contains("the stream mix is sent instead"), "{said}");
}

#[test]
fn an_input_of_an_own_mix_is_left_out_heard_again_and_levelled() {
    let mut document = default_document();
    let channel = DestinationId::from_raw(7);
    document = made(
        &document,
        ChannelEdit::Mix {
            channel,
            choice: MixChoice::Own,
        },
    );
    let desktop = document.inputs[0].id;
    let level = |step_db| ChannelEdit::Level {
        channel,
        input: desktop,
        step_db,
    };
    let heard = |heard| ChannelEdit::Heard {
        channel,
        input: desktop,
        heard,
    };
    let quieter = made(&made(&document, level(-1.0)), level(-1.0));
    let gain = own_level(&quieter, channel, desktop).expect("it is heard");
    assert_eq!(gain_text(gain), "-2.0 dB");
    assert_eq!(edited(&quieter, heard(true)), None);
    let without = made(&quieter, heard(false));
    assert_eq!(own_level(&without, channel, desktop), None);
    assert_eq!(edited(&without, level(1.0)), None);
    // Heard again, at the level it had.
    let back = made(&without, heard(true));
    assert_eq!(own_level(&back, channel, desktop), Some(gain));

    // An input added after the mix is absent until it is turned on.
    let mut later = back;
    let add = later.add_input_command("Microphone", InputKind::DefaultCapture);
    add.apply(&mut later).expect("the input is added");
    let mic = later.inputs.last().expect("the input").id;
    assert_eq!(own_level(&later, channel, mic), None);
    let later = made(
        &later,
        ChannelEdit::Heard {
            channel,
            input: mic,
            heard: true,
        },
    );
    assert_eq!(own_level(&later, channel, mic), Some(1.0));
    // An input the routing does not have, and a channel without a mix.
    let nobody = ChannelEdit::Heard {
        channel,
        input: InputId::from_raw(9_999),
        heard: true,
    };
    assert_eq!(edited(&later, nobody), None);
    let elsewhere = ChannelEdit::Heard {
        channel: DestinationId::from_raw(8),
        input: mic,
        heard: false,
    };
    assert_eq!(edited(&later, elsewhere), None);
}

/// The Audio page over an in-memory routing and two saved channels, and
/// the channels' identifiers.
fn audio_page() -> (
    Entity<SettingsView>,
    VisualTestContext,
    Arc<AudioRoutingService>,
    Vec<DestinationId>,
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
    let services = UiServices {
        audio,
        ..UiServices::in_memory()
    };
    for channel in ["Main", "Second"] {
        let draft = DestinationDraft {
            platform: PlatformId::custom(),
            channel: channel.to_owned(),
            protocol: Protocol::Rtmps,
            ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
            enabled: true,
        };
        services
            .destination_service
            .add(&draft, None)
            .expect("the channel is saved");
    }
    let ids = services
        .destinations
        .list()
        .expect("the channels")
        .iter()
        .map(|d| d.id)
        .collect();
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
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
    }
    (view, cx, routing, ids)
}

/// Focus the page control named `kind` and `index`, then press `key`.
fn press_on(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    kind: &'static str,
    index: u64,
    key: &'static str,
) {
    let focus = view.update(cx, |view, cx| view.focus.get(kind, index, cx));
    cx.update(|window, cx| window.focus(&focus, cx));
    cx.run_until_parked();
    let keystroke = gpui::Keystroke::parse(key).expect("a key name");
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
fn the_page_gives_each_channel_its_mix_and_the_vod_track_from_the_keyboard() {
    let (view, mut cx, routing, channels) = audio_page();
    let (main, second) = (channels[0], channels[1]);
    view.read_with(&cx, |view, _| {
        let read = view.audio_channels.read.as_ref().expect("read");
        let names: Vec<&str> = read
            .as_ref()
            .expect("the channels")
            .iter()
            .map(|c| c.name.as_str())
            .collect();
        assert_eq!(names, ["Main", "Second"]);
    });

    // End on the VOD choice: the last track.
    press_on(&view, &mut cx, "audio-vod", 0, "end");
    let document = routing.document();
    assert_eq!(document.routes.vod, Some(document.tracks[5].id));

    // End on the first channel's choice: a mix of its own, with a row per
    // input; then 1 dB lower.
    press_on(&view, &mut cx, "audio-channel-mix", main.get(), "end");
    assert_eq!(choice_of(&routing.document(), main), MixChoice::Own);
    let desktop = document.inputs[0].id;
    let row = own_index(main, desktop);
    press_on(&view, &mut cx, "audio-own-lower", row, "enter");
    let gain = own_level(&routing.document(), main, desktop).expect("heard");
    assert_eq!(gain_text(gain), "-1.0 dB");
    // The engine's plan mixes it for that channel alone.
    let plan = routing.plan();
    let graph = plan.graph.expect("a graph");
    let feeds: Vec<_> = graph
        .connections
        .iter()
        .filter(|c| c.to == NodeKey::Destination(main))
        .map(|c| (c.from, c.gain))
        .collect();
    assert_eq!(feeds, [(NodeKey::Input(SourceKey(desktop.get())), gain)]);
    assert_eq!(
        routing.destination_tap(main),
        Some(TapId::Destination(main))
    );
    assert_ne!(
        routing.destination_tap(second),
        Some(TapId::Destination(second))
    );

    // Space leaves the input out; one undo brings it back.
    press_on(&view, &mut cx, "audio-own-heard", row, "space");
    assert_eq!(own_level(&routing.document(), main, desktop), None);
    routing.undo().expect("an undo");
    assert_eq!(own_level(&routing.document(), main, desktop), Some(gain));
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);

    // The second channel takes Master, the option after the stream mix.
    press_on(&view, &mut cx, "audio-channel-mix", second.get(), "right");
    let document = routing.document();
    let master = MixRef::Bus(document.master().expect("a master").id);
    assert_eq!(choice_of(&document, second), MixChoice::Follow(master));
    // Home: the stream mix again, and its entry is gone.
    press_on(&view, &mut cx, "audio-channel-mix", second.get(), "home");
    assert_eq!(routing.document().routes.destination_mixes.len(), 1);
}
