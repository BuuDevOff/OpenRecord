//! The Recording box and the channels' boxes of the patchbay (ADR-0471),
//! in the window of [`super::tests`]: what is drawn, a wire made and taken
//! away with the pointer and from the keyboard, what the line under the
//! graph says of each, and what a recording or a stream that runs
//! refuses.

use std::sync::Arc;

use gpui::{Modifiers, MouseButton, MouseMoveEvent, MouseUpEvent};
use openrecord_application::ports::live::{GoLive, LiveError, LiveStatus};
use openrecord_application::services::destinations::DestinationDraft;
use openrecord_domain::audio_routing::node_editor::geometry::point;
use openrecord_domain::audio_routing::node_editor::{Item, SceneNode, Sink, SinkError};
use openrecord_domain::audio_routing::{
    single_track_document, DestinationMix, MixRef, NodeRef, Point, RoutingDocument,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::menu::Line;
use super::sinks::{kind, notice_words, sink_name, Channel};
use super::tests::{frames, open_with_sinks, Rig};
use crate::locale::{text, Key, Language, Reason};
use crate::services::UiServices;

/// The routing of a new profile with a second track, "Track 2", that
/// nothing records yet, placed under the first.
fn two_tracks() -> (RoutingDocument, NodeRef, NodeRef) {
    let mut document = single_track_document();
    let add = document.add_track_command("Track 2");
    add.apply(&mut document).expect("a track");
    let first = NodeRef::Track(document.tracks[0].id);
    let second = NodeRef::Track(document.tracks[1].id);
    let placed = document
        .editor
        .positions
        .iter()
        .find(|(node, _)| *node == first);
    let at = placed.expect("the first is placed").1;
    let under = point(at.x, at.y + 128.0);
    document.editor.positions.push((second, under));
    (document, first, second)
}

/// The services of a profile with one saved channel, "Main".
fn services() -> (UiServices, DestinationId) {
    let services = UiServices::in_memory();
    let draft = DestinationDraft {
        platform: PlatformId::custom(),
        channel: "Main".to_owned(),
        protocol: Protocol::Rtmps,
        ingest_url: Some("rtmps://live.example.invalid/app".to_owned()),
        enabled: true,
    };
    let saved = services.destination_service.add(&draft, None);
    saved.expect("the channel is saved");
    let id = services.destinations.list().expect("the channels")[0].id;
    (services, id)
}

/// The patchbay of [`two_tracks`] with the Recording box and the box of
/// "Main", the whole graph in view.
fn rig() -> (Rig, NodeRef, NodeRef, Sink) {
    let (services, id) = services();
    let (document, first, second) = two_tracks();
    let mut rig = open_with_sinks(document, &services);
    rig.focus();
    rig.key("f");
    frames(&mut rig.cx, 2);
    (rig, first, second, Sink::Channel(id))
}

fn words(rig: &Rig) -> String {
    rig.view.read_with(&rig.cx, |view, _| view.words())
}

/// The centre of the box of `item`.
fn centre(rig: &Rig, item: Item) -> Point {
    rig.view
        .read_with(&rig.cx, |v, _| {
            v.scene().node(item).map(|n| n.rect.center())
        })
        .expect("the box is drawn")
}

/// The output port of `node`.
fn output(rig: &Rig, node: NodeRef) -> Point {
    rig.view
        .read_with(&rig.cx, |v, _| {
            v.scene().node(Item::Node(node)).map(SceneNode::output_port)
        })
        .expect("the node is drawn")
}

fn hover(rig: &mut Rig, at: Point) {
    let position = rig.screen(at);
    rig.cx.simulate_event(MouseMoveEvent {
        position,
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    frames(&mut rig.cx, 1);
}

/// The tracks the recording keeps, in the file's order.
fn recorded(rig: &Rig) -> Vec<NodeRef> {
    let recording = rig.routing.draft().routes.recording;
    recording
        .iter()
        .map(|entry| NodeRef::Track(entry.track))
        .collect()
}

#[gpui::test]
fn the_recording_and_each_channel_are_boxes_wired_from_what_they_carry() {
    let (rig, first, _, main) = rig();
    let master = NodeRef::Bus(rig.routing.draft().master().expect("a master").id);
    rig.view.read_with(&rig.cx, |view, _| {
        let scene = view.scene();
        let title = |sink| scene.node(Item::Sink(sink)).map(|node| node.title.clone());
        assert_eq!(title(Sink::Recording).as_deref(), Some("Recording"));
        assert_eq!(title(main).as_deref(), Some("Main"));
        let wires: Vec<_> = scene
            .wires()
            .iter()
            .map(|wire| (wire.from, wire.to, wire.own))
            .collect();
        // The one track is recorded; the channel carries the stream mix,
        // which nobody chose for it.
        assert_eq!(
            wires,
            [(first, Sink::Recording, true), (master, main, false)]
        );
        assert_eq!(view.stats().wires, 2, "both are drawn");
        // A sink takes sound and gives none.
        let recording = scene.node(Item::Sink(Sink::Recording)).expect("drawn");
        assert!(recording.has_input && !recording.has_output);
    });
}

#[gpui::test]
fn the_line_under_the_graph_names_a_box_and_what_it_carries() {
    let (mut rig, first, _, main) = rig();
    // The Recording box selected: what feeds it, and its name.
    let at = centre(&rig, Item::Sink(Sink::Recording));
    rig.click(at);
    assert_eq!(words(&rig), "Desktop Audio → Track 1 → Recording");
    // The channel pointed at: the stream mix it carries.
    let at = centre(&rig, Item::Sink(main));
    hover(&mut rig, at);
    assert_eq!(words(&rig), "Desktop Audio → Master → Main");
    // A track pointed at: where its sound ends.
    let at = centre(&rig, Item::Node(first));
    hover(&mut rig, at);
    assert_eq!(words(&rig), "Desktop Audio → Track 1 → Recording");
}

#[gpui::test]
fn a_second_track_wired_to_the_recording_is_a_second_track_of_the_file() {
    let (mut rig, first, second, _) = rig();
    assert_eq!(recorded(&rig), [first]);
    let recording = centre(&rig, Item::Sink(Sink::Recording));
    rig.click(output(&rig, second));
    assert_eq!(words(&rig), "Where does Track 2 go? Esc to cancel.");
    hover(&mut rig, recording);
    assert_eq!(words(&rig), "Connect Track 2 to Recording");
    rig.click(recording);
    assert_eq!(recorded(&rig), [first, second], "in the tracks' order");
    assert_eq!(
        rig.view.read_with(&rig.cx, |v, _| v.stats().wires),
        3,
        "the new wire is drawn"
    );
    // The same two clicks take it away; undo brings it back.
    rig.click(output(&rig, second));
    hover(&mut rig, recording);
    assert_eq!(words(&rig), "Disconnect Track 2 from Recording");
    rig.click(recording);
    assert_eq!(recorded(&rig), [first]);
    rig.key("secondary-z");
    assert_eq!(recorded(&rig), [first, second], "one undo step");
}

#[gpui::test]
fn the_last_track_of_the_recording_stays_and_the_line_says_why() {
    let (mut rig, first, _, _) = rig();
    let recording = centre(&rig, Item::Sink(Sink::Recording));
    rig.click(output(&rig, first));
    hover(&mut rig, recording);
    assert_eq!(words(&rig), "a recording keeps at least one track");
    rig.click(recording);
    assert_eq!(recorded(&rig), [first]);
}

#[gpui::test]
fn a_wire_is_made_from_the_keyboard_alone() {
    let (mut rig, first, second, _) = rig();
    // Tab order is the boxes' order: walk to Track 2 with the arrows.
    rig.key("enter");
    let selected = |rig: &Rig| rig.view.read_with(&rig.cx, |v, _| v.selection().clone());
    let mut steps = 0;
    while !selected(&rig).has_item(Item::Node(second)) {
        steps += 1;
        assert!(steps < 12, "Track 2 is reached with the arrows");
        rig.key(if steps % 2 == 1 { "right" } else { "down" });
    }
    rig.key("enter");
    let mut steps = 0;
    while words(&rig) != "Connect Track 2 to Recording" {
        steps += 1;
        assert!(steps < 12, "the recording is reached: {}", words(&rig));
        rig.key(if steps % 2 == 1 { "right" } else { "up" });
    }
    rig.key("enter");
    assert_eq!(recorded(&rig), [first, second]);
}

#[gpui::test]
fn a_channel_carries_one_sound_and_a_second_wire_replaces_the_first() {
    let (mut rig, first, second, main) = rig();
    let Sink::Channel(id) = main else {
        unreachable!("a channel");
    };
    let mix = |rig: &Rig| rig.routing.draft().routes.destination_mix(id).cloned();
    let track = |node| match node {
        NodeRef::Track(id) => Some(DestinationMix::Follow(MixRef::Track(id))),
        _ => None,
    };
    let at = centre(&rig, Item::Sink(main));
    assert_eq!(mix(&rig), None, "the stream mix");
    rig.click(output(&rig, second));
    hover(&mut rig, at);
    assert_eq!(words(&rig), "Send Track 2 to Main in place of Master");
    rig.click(at);
    assert_eq!(mix(&rig), track(second));
    // One sound: the other track takes its place, it is not added.
    rig.click(output(&rig, first));
    hover(&mut rig, at);
    assert_eq!(words(&rig), "Send Track 1 to Main in place of Track 2");
    rig.click(at);
    assert_eq!(mix(&rig), track(first));
    let wires = rig.view.read_with(&rig.cx, |v, _| v.wired_into(main));
    assert_eq!(wires, [first], "one wire into the channel");
    // Taken away, the channel carries the stream mix again.
    rig.click(output(&rig, first));
    rig.click(at);
    assert_eq!(mix(&rig), None);
}

/// Go Live as a stream that runs.
struct OnAir;

impl GoLive for OnAir {
    fn status(&self) -> LiveStatus {
        LiveStatus::Live { destinations: 1 }
    }

    fn start(&self) -> Result<usize, LiveError> {
        Err(LiveError::Unavailable("not in this test".into()))
    }

    fn stop(&self) -> Result<(), LiveError> {
        Err(LiveError::Unavailable("not in this test".into()))
    }

    fn retry(&self, _: DestinationId) -> Result<(), LiveError> {
        Err(LiveError::Unavailable("not in this test".into()))
    }
}

#[gpui::test]
fn no_wire_changes_while_a_stream_runs() {
    let (services, _) = services();
    let services = UiServices {
        live: Arc::new(OnAir),
        ..services
    };
    let (document, first, second) = two_tracks();
    let mut rig = open_with_sinks(document, &services);
    rig.focus();
    rig.key("f");
    frames(&mut rig.cx, 2);
    let recording = centre(&rig, Item::Sink(Sink::Recording));
    rig.click(output(&rig, second));
    rig.click(recording);
    frames(&mut rig.cx, 2);
    assert_eq!(recorded(&rig), [first], "nothing changed");
    let english = text(Key::AudioOutputsRun, Language::English);
    assert_eq!(words(&rig), english);
    assert!(notice_words(english, Language::French).starts_with("Ces réglages"));
}

#[gpui::test]
fn the_menu_of_a_box_lists_its_wires_and_takes_one_away() {
    let (mut rig, first, second, _) = rig();
    let recording = centre(&rig, Item::Sink(Sink::Recording));
    rig.click(output(&rig, second));
    rig.click(recording);
    // From the keyboard: the box selected, then the Menu key.
    rig.click(recording);
    rig.key("shift-f10");
    frames(&mut rig.cx, 2);
    let entries = |rig: &Rig| -> Vec<(String, bool)> {
        rig.view.read_with(&rig.cx, |v, _| {
            let lines = v.menu_lines().into_iter();
            lines
                .filter_map(|line| match line {
                    Line::Entry(e) => Some((e.label, e.disabled.is_none())),
                    _ => None,
                })
                .collect()
        })
    };
    assert_eq!(
        entries(&rig),
        [
            ("Take Track 1 away".to_owned(), true),
            ("Take Track 2 away".to_owned(), true)
        ]
    );
    let at = rig
        .cx
        .debug_bounds("patchbay-menu-item-1")
        .expect("the entry is drawn")
        .center();
    rig.cx.simulate_click(at, Modifiers::none());
    frames(&mut rig.cx, 2);
    assert_eq!(recorded(&rig), [first]);
    // The last one stays, and the entry says why.
    let at = rig.screen(recording);
    rig.press(MouseButton::Right, at, Modifiers::none());
    rig.cx.simulate_event(MouseUpEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Right,
        click_count: 1,
    });
    frames(&mut rig.cx, 2);
    let reason = rig.view.read_with(&rig.cx, |v, _| {
        v.menu_lines().into_iter().find_map(|line| match line {
            Line::Entry(e) => e.disabled,
            _ => None,
        })
    });
    assert_eq!(
        reason.as_deref(),
        Some("a recording keeps at least one track")
    );
}

#[test]
fn the_boxes_and_every_refusal_are_said_in_english_and_in_french() {
    let channels = [Channel {
        id: DestinationId::from_raw(7),
        name: "Main".to_owned(),
    }];
    let main = Sink::Channel(DestinationId::from_raw(7));
    for (language, recording, one, many, channel, own) in [
        (
            Language::English,
            "Recording",
            "File with 1 audio track",
            "File with 3 audio tracks",
            "Stream channel",
            "Stream channel, its own mix",
        ),
        (
            Language::French,
            "Enregistrement",
            "Fichier à 1 piste audio",
            "Fichier à 3 pistes audio",
            "Chaîne de diffusion",
            "Chaîne de diffusion, son propre mix",
        ),
    ] {
        assert_eq!(sink_name(Sink::Recording, &channels, language), recording);
        // A channel keeps the name its user gave it.
        assert_eq!(sink_name(main, &channels, language), "Main");
        assert_eq!(kind(Sink::Recording, 1, false, language), one);
        assert_eq!(kind(Sink::Recording, 3, false, language), many);
        assert_eq!(kind(main, 1, false, language), channel);
        assert_eq!(kind(main, 0, true, language), own);
    }
    let refusals = [
        SinkError::NotATrack,
        SinkError::NotAMix,
        SinkError::NotStreamed,
        SinkError::TooWide,
        SinkError::AlreadyWired,
        SinkError::NotWired,
        SinkError::LastRecordedTrack,
        SinkError::KeepsStreamMix,
        SinkError::TooMany { limit: 8 },
    ];
    for refusal in refusals {
        let english = refusal.to_string();
        let french = Reason::from(english.clone()).said_in(Language::French);
        assert_ne!(french, english, "{english} has a French sentence");
    }
    let french = Reason::from(SinkError::TooMany { limit: 8 }.to_string());
    assert_eq!(
        french.said_in(Language::French),
        "au plus 8 chaînes portent un son qui leur est propre"
    );
}
