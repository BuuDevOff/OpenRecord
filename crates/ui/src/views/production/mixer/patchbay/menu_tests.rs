//! The patchbay's context menus in a headless window (ADR-0169), over
//! the rig of the patchbay's tests: an in-memory routing, nothing on
//! screen. Each entry is run from the pointer or the keyboard and its
//! change checked in the routing's draft, undone in one step.

use std::sync::Arc;

use gpui::{px, Modifiers, MouseButton, MouseUpEvent, Pixels};
use openrecord_application::ports::audio::AudioDeviceError;
use openrecord_application::ports::audio_device_settings::{PlaybackDevice, PlaybackDevices};
use openrecord_domain::audio_routing::defaults::TRACK_COLORS;
use openrecord_domain::audio_routing::node_editor::geometry::point;
use openrecord_domain::audio_routing::node_editor::{
    snap_point, Item, Scene, Selection, GROUP_COLOR,
};
use openrecord_domain::audio_routing::{
    BusId, BusKind, ChannelLayout, DeviceRef, GroupId, NodeRef, Point, ProcessorKind, Rgb,
    RoutingCommand, RoutingDocument,
};

use super::menu::{entry_at, highlight_step, lines, Keys, Line, MenuTarget};
use super::playback::Playback;
use super::tests::{document, frames, open, reopen, Rig, EMPTY_SPOT};
use super::PatchbayView;
use crate::locale::Language;
use crate::services::UiServices;

/// The Aux bus of the rig's document.
fn aux(rig: &Rig) -> BusId {
    rig.routing.draft().buses.last().expect("the aux").id
}

fn document_aux(rig: &Rig) -> NodeRef {
    let draft = rig.routing.draft();
    let aux = draft.buses.iter().find(|bus| bus.kind == BusKind::Aux);
    NodeRef::Bus(aux.expect("the aux").id)
}

fn centre_of(rig: &Rig, node: NodeRef) -> Point {
    rig.view
        .read_with(&rig.cx, |v, _| {
            v.scene().node(Item::Node(node)).map(|n| n.rect.center())
        })
        .expect("the node is drawn")
}

fn right_click(rig: &mut Rig, at: gpui::Point<Pixels>) {
    rig.press(MouseButton::Right, at, Modifiers::none());
    rig.cx.simulate_event(MouseUpEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Right,
        click_count: 1,
    });
    frames(&mut rig.cx, 2);
}

fn right_click_on(rig: &mut Rig, at: Point) {
    let at = rig.screen(at);
    right_click(rig, at);
}

fn target(rig: &Rig) -> Option<MenuTarget> {
    rig.view
        .read_with(&rig.cx, |v, _| v.open_menu().map(|m| m.target))
}

/// The entries of the open menu: label, hint or keys, and whether
/// available.
fn entries(rig: &Rig) -> Vec<(String, Option<String>, bool)> {
    rig.view.read_with(&rig.cx, |v, _| {
        v.menu_lines()
            .into_iter()
            .filter_map(|line| match line {
                Line::Entry(e) => Some((
                    e.label,
                    e.keys.map(Keys::label).or(e.hint.map(str::to_owned)),
                    e.disabled.is_none(),
                )),
                _ => None,
            })
            .collect()
    })
}

/// Click the entry labelled `label` in the open menu.
fn choose(rig: &mut Rig, label: &str) {
    let index = entries(rig)
        .iter()
        .position(|(l, _, _)| l == label)
        .unwrap_or_else(|| panic!("{label} is in the menu: {:?}", entries(rig)));
    let selector = format!("patchbay-menu-item-{index}");
    let at = rig
        .cx
        .debug_bounds(Box::leak(selector.into_boxed_str()))
        .expect("the entry is drawn")
        .center();
    rig.cx.simulate_click(at, Modifiers::none());
    frames(&mut rig.cx, 2);
}

fn patchbay_focused(rig: &mut Rig) -> bool {
    let focus = rig.view.read_with(&rig.cx, |v, _| v.focus_handle());
    rig.cx.update(|window, _| focus.is_focused(window))
}

fn menu_focused(rig: &mut Rig) -> bool {
    let focus = rig.view.read_with(&rig.cx, |v, _| v.menu_focus.clone());
    rig.cx.update(|window, _| focus.is_focused(window))
}

/// The menu of a sidechain input lists the nodes with a compressor, and
/// makes it key the one chosen, in one undo step.
#[gpui::test]
fn the_menu_of_a_sidechain_input_chooses_what_it_keys() {
    use openrecord_domain::audio_routing::{Effect, EffectChain, EffectKind};

    let mut document = document();
    let kind = ProcessorKind::Sidechain { target: None };
    let add = document.add_processor_command("Key", ChannelLayout::Stereo, kind);
    add.apply(&mut document).expect("a sidechain input");
    let id = document.processors.last().expect("it").id;
    let node = NodeRef::Processor(id);
    let menu = |document: &RoutingDocument| -> Vec<(String, Option<&'static str>, bool)> {
        let scene = Scene::build(document, &[]);
        let target = MenuTarget::Node(node);
        let all = lines(
            document,
            &scene,
            &Selection::default(),
            target,
            false,
            &Playback::default(),
            crate::locale::Language::English,
        );
        let from = all
            .iter()
            .position(|line| matches!(line, Line::Section("Its sound lowers")))
            .expect("the section");
        all.into_iter()
            .skip(from + 1)
            .map_while(|line| match line {
                Line::Entry(e) => Some((e.label, e.hint, e.disabled.is_none())),
                _ => None,
            })
            .collect()
    };
    assert_eq!(menu(&document), [("Nothing".to_owned(), None, false)]);

    let master = NodeRef::Bus(document.master().expect("a master").id);
    let chain = EffectChain::of(&[Effect::default_of(EffectKind::Compressor)]);
    document.effects.insert(master, chain);
    assert_eq!(
        menu(&document),
        [
            ("Nothing".to_owned(), Some("Current"), true),
            ("Master".to_owned(), None, true)
        ]
    );
    let mut rig = open(document);
    let at = centre_of(&rig, node);
    right_click_on(&mut rig, at);
    choose(&mut rig, "Master");
    let keyed = |rig: &Rig| {
        let draft = rig.routing.draft();
        draft.processor(id).expect("it").kind.clone()
    };
    let master_keyed = ProcessorKind::Sidechain {
        target: Some(master),
    };
    assert_eq!(keyed(&rig), master_keyed);
    rig.key("secondary-z");
    assert_eq!(keyed(&rig), ProcessorKind::Sidechain { target: None });
}

/// Playback devices listed for the menu, and how often.
#[derive(Default)]
struct Speakers {
    asked: std::sync::atomic::AtomicUsize,
}

impl PlaybackDevices for Speakers {
    fn playback_devices(&self) -> Result<Vec<PlaybackDevice>, AudioDeviceError> {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let device = |id: &str, name: &str, is_default| PlaybackDevice {
            endpoint_id: id.to_owned(),
            name: name.to_owned(),
            is_default,
        };
        Ok(vec![
            device("speakers", "Speakers", true),
            device("cable", "Virtual cable", false),
        ])
    }
}

/// The menu of a device output lists the playback devices when it opens,
/// and plays the bus on the one chosen, in one undo step.
#[gpui::test]
fn the_menu_of_a_device_output_chooses_the_device_it_plays_on() {
    use std::sync::atomic::Ordering;

    let mut document = document();
    let add = document.add_bus_command("Out", BusKind::Output, ChannelLayout::Stereo);
    add.apply(&mut document).expect("a device output");
    let bus = document.buses.last().expect("it").id;
    let node = NodeRef::Bus(bus);
    document.editor.positions.push((node, point(320.0, 320.0)));
    let mut rig = open(document);
    let speakers = Arc::new(Speakers::default());
    let devices = Arc::clone(&speakers) as Arc<dyn PlaybackDevices>;
    rig.cx.update(|_, cx| {
        cx.set_global(UiServices {
            playback_devices: devices,
            ..UiServices::in_memory()
        });
    });
    let device = |rig: &Rig| {
        let draft = rig.routing.draft();
        draft.device_output(bus).map(|d| d.endpoint_id.clone())
    };
    let devices_in = |rig: &Rig| -> Vec<(String, Option<String>, bool)> {
        let names = ["No device", "Speakers", "Virtual cable"];
        let mut shown = entries(rig);
        shown.retain(|(label, ..)| names.contains(&label.as_str()));
        shown
    };
    // Another bus has no such section, and lists nothing.
    let aux = document_aux(&rig);
    let at = centre_of(&rig, aux);
    right_click_on(&mut rig, at);
    assert_eq!(devices_in(&rig), []);
    assert_eq!(speakers.asked.load(Ordering::SeqCst), 0);
    rig.key("escape");

    let at = centre_of(&rig, node);
    right_click_on(&mut rig, at);
    assert_eq!(speakers.asked.load(Ordering::SeqCst), 1);
    let current = Some("Current".to_owned());
    assert_eq!(
        devices_in(&rig),
        [
            ("No device".to_owned(), current.clone(), true),
            ("Speakers".to_owned(), None, true),
            ("Virtual cable".to_owned(), None, true),
        ]
    );
    choose(&mut rig, "Virtual cable");
    assert_eq!(device(&rig).as_deref(), Some("cable"));
    right_click_on(&mut rig, at);
    assert_eq!(devices_in(&rig)[2].1, current);
    choose(&mut rig, "No device");
    assert_eq!(device(&rig), None);
    rig.key("secondary-z");
    assert_eq!(device(&rig).as_deref(), Some("cable"));
    rig.key("secondary-z");
    assert_eq!(device(&rig), None);
}

/// A device that is not there, a list being read and one that failed are
/// said, in both languages, and cannot be chosen.
#[test]
fn the_menu_of_a_device_output_says_what_cannot_be_chosen() {
    use super::playback::device_lines;

    let mut document = document();
    let add = document.add_bus_command("Out", BusKind::Output, ChannelLayout::Stereo);
    add.apply(&mut document).expect("a device output");
    let bus = document.buses.last().expect("it").id;
    let gone = DeviceRef {
        endpoint_id: "gone".to_owned(),
        name_hint: Some("Old headphones".to_owned()),
        stable_id: None,
    };
    let command = document.device_output_command(bus, Some(gone));
    let command = command.expect("a device output").expect("a change");
    command.apply(&mut document).expect("it plays there");
    for (playback, english) in [
        (Playback::Unread, "Reading the playback devices"),
        (Playback::Failed("a reason".to_owned()), "a reason"),
        (Playback::Read(Vec::new()), "Old headphones (not connected)"),
    ] {
        for language in [Language::English, Language::French] {
            let all = device_lines(&document, NodeRef::Bus(bus), &playback, language);
            let Some(Line::Entry(last)) = all.last() else {
                panic!("an entry");
            };
            let reason = last.disabled.as_deref().expect("not to be chosen");
            let said = format!("{} {reason}", last.label);
            assert!(!said.contains('{'), "{said}");
            if language == Language::English {
                assert!(said.contains(english), "{said}");
            }
        }
    }
}

#[gpui::test]
fn the_node_menu_mutes_recolours_renames_groups_and_removes() {
    let mut rig = open(document());
    let bus = aux(&rig);
    let node = NodeRef::Bus(bus);
    let at = centre_of(&rig, node);

    right_click_on(&mut rig, at);
    assert_eq!(target(&rig), Some(MenuTarget::Node(node)));
    assert!(rig
        .view
        .read_with(&rig.cx, |v, _| v.selection().has_item(Item::Node(node))));
    assert!(menu_focused(&mut rig), "the menu takes the focus");
    let shown = entries(&rig);
    for label in ["Rename…", "Mute", "Group", "Remove", "Red"] {
        assert!(
            shown.iter().any(|(l, _, on)| l == label && *on),
            "{label}: {shown:?}"
        );
    }

    // Mute: one undo step, and the focus is back on the graph.
    choose(&mut rig, "Mute");
    assert_eq!(target(&rig), None);
    assert!(rig.routing.draft().bus(bus).unwrap().strip.muted);
    assert!(patchbay_focused(&mut rig));
    rig.key("secondary-z");
    assert!(!rig.routing.draft().bus(bus).unwrap().strip.muted);

    // Recolour: kept in the routing document, and shown as current.
    let first = rig.routing.draft().bus(bus).unwrap().color;
    right_click_on(&mut rig, at);
    choose(&mut rig, "Red");
    assert_eq!(rig.routing.draft().bus(bus).unwrap().color, TRACK_COLORS[3]);
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().bus(bus).unwrap().color, first);
    rig.key("secondary-y");
    assert_eq!(rig.routing.draft().bus(bus).unwrap().color, TRACK_COLORS[3]);
    right_click_on(&mut rig, at);
    assert!(entries(&rig).contains(&("Red".to_owned(), Some("Current".to_owned()), true)));
    rig.key("escape");

    // Rename: the field opens with the name, Enter renames.
    right_click_on(&mut rig, at);
    choose(&mut rig, "Rename…");
    assert!(rig.prompt_open());
    rig.type_text("Effects");
    rig.key("enter");
    assert_eq!(rig.routing.draft().bus(bus).unwrap().name, "Effects");
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().bus(bus).unwrap().name, "Aux");
    rig.key("secondary-y");
    assert_eq!(rig.routing.draft().bus(bus).unwrap().name, "Effects");

    // Group: the selection in a new group.
    right_click_on(&mut rig, at);
    choose(&mut rig, "Group");
    let groups = rig.routing.draft().editor.groups;
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].nodes, vec![node]);
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().editor.groups.len(), 0);
    rig.key("secondary-y");
    assert_eq!(rig.routing.draft().editor.groups.len(), 1);

    // The colour and the name come back after a restart.
    let repository = rig.repository.clone();
    drop(rig);
    let mut rig = reopen(repository);
    let saved = rig.routing.draft();
    let bus_saved = saved.bus(bus).expect("the bus is kept");
    assert_eq!(
        (bus_saved.name.as_str(), bus_saved.color),
        ("Effects", TRACK_COLORS[3])
    );

    // Remove, undone in one step.
    let at = centre_of(&rig, node);
    right_click_on(&mut rig, at);
    choose(&mut rig, "Remove");
    assert!(rig.routing.draft().bus(bus).is_none());
    rig.key("secondary-z");
    assert!(rig.routing.draft().bus(bus).is_some());
}

#[gpui::test]
fn an_input_takes_a_colour_and_goes_back_to_none() {
    let mut rig = open(document());
    let input = NodeRef::Input(rig.routing.draft().inputs[0].id);
    let at = centre_of(&rig, input);
    right_click_on(&mut rig, at);
    assert_eq!(target(&rig), Some(MenuTarget::Node(input)));
    // Every swatch, and no colour, which is the current one.
    let shown = entries(&rig);
    assert!(
        shown.contains(&("No colour".to_owned(), Some("Current".to_owned()), true)),
        "{shown:?}"
    );
    assert!(shown.contains(&("Red".to_owned(), None, true)), "{shown:?}");

    // Recolour: one undo step, the box and its links drawn in it.
    choose(&mut rig, "Red");
    assert_eq!(rig.routing.draft().inputs[0].color, Some(TRACK_COLORS[3]));
    let drawn = rig.view.read_with(&rig.cx, |v, _| {
        let scene = v.scene();
        let node = scene.node(Item::Node(input)).map(|n| n.color);
        let links: Vec<_> = scene
            .links()
            .iter()
            .filter(|l| l.from == input)
            .map(|l| l.color)
            .collect();
        (node, links)
    });
    assert_eq!(drawn.0, Some(Some(TRACK_COLORS[3])));
    let first = drawn.1.first().expect("a link leaves the input");
    assert_eq!(*first, Some(TRACK_COLORS[3]));
    assert!(
        drawn.1.iter().all(|c| *c == Some(TRACK_COLORS[3])),
        "{drawn:?}"
    );
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().inputs[0].color, None);
    rig.key("secondary-y");
    assert_eq!(rig.routing.draft().inputs[0].color, Some(TRACK_COLORS[3]));
    right_click_on(&mut rig, at);
    let shown = entries(&rig);
    assert!(shown.contains(&("Red".to_owned(), Some("Current".to_owned()), true)));
    assert!(shown.contains(&("No colour".to_owned(), None, true)));

    // Kept after a restart.
    rig.key("escape");
    let repository = rig.repository.clone();
    drop(rig);
    let mut rig = reopen(repository);
    assert_eq!(rig.routing.draft().inputs[0].color, Some(TRACK_COLORS[3]));

    // No colour: back to none, one undo step.
    let at = centre_of(&rig, input);
    right_click_on(&mut rig, at);
    choose(&mut rig, "No colour");
    assert_eq!(rig.routing.draft().inputs[0].color, None);
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().inputs[0].color, Some(TRACK_COLORS[3]));

    // F2 renames the one node selected.
    rig.key("f2");
    assert!(rig.prompt_open());
    rig.type_text("Desk");
    rig.key("enter");
    assert_eq!(rig.routing.draft().inputs[0].name, "Desk");
    rig.key("secondary-z");
    assert_ne!(rig.routing.draft().inputs[0].name, "Desk");
}

#[test]
fn a_processor_cannot_be_muted_but_takes_a_colour() {
    let mut document = document();
    let add = document.add_processor_command(
        "Gain",
        ChannelLayout::Stereo,
        ProcessorKind::Gain { gain: 1.0 },
    );
    add.apply(&mut document).expect("a processor");
    let processor = NodeRef::Processor(document.processors[0].id);
    let scene = Scene::build(&document, &[]);
    let mut selection = Selection::default();
    selection.set([Item::Node(processor)], []);
    let menu = lines(
        &document,
        &scene,
        &selection,
        MenuTarget::Node(processor),
        false,
        &Playback::default(),
        crate::locale::Language::English,
    );
    let disabled: Vec<(&str, &str)> = menu
        .iter()
        .filter_map(|line| match line {
            Line::Entry(e) => e.disabled.as_deref().map(|d| (e.label.as_str(), d)),
            _ => None,
        })
        .collect();
    assert_eq!(disabled, vec![("Mute", "A processor has no fader")]);
    // The keys skip the disabled entry.
    assert_eq!(highlight_step(&menu, Some(0), "down"), Some(2));
    assert_eq!(highlight_step(&menu, Some(2), "up"), Some(0));
    assert_eq!(entry_at(&menu, 3).map(|e| e.label.as_str()), Some("Remove"));
    // Its colours end the menu: the seven swatches, then no colour.
    let labels: Vec<&str> = menu
        .iter()
        .filter_map(|line| match line {
            Line::Entry(e) => Some(e.label.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        &labels[4..],
        [
            "Blue",
            "Green",
            "Amber",
            "Red",
            "Violet",
            "Cyan",
            "Silver",
            "No colour"
        ]
    );
    assert_eq!(highlight_step(&menu, None, "end"), Some(labels.len() - 1));
    // A bus has no such entry: it always keeps a colour.
    let master = NodeRef::Bus(document.master().unwrap().id);
    selection.set([Item::Node(master)], []);
    let menu = lines(
        &document,
        &scene,
        &selection,
        MenuTarget::Node(master),
        false,
        &Playback::default(),
        crate::locale::Language::English,
    );
    assert!(!menu
        .iter()
        .any(|line| matches!(line, Line::Entry(e) if e.label == "No colour")));
}

#[gpui::test]
fn the_link_menu_resets_the_gain_mutes_and_removes() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    let master = NodeRef::Bus(draft.master().unwrap().id);
    let link = draft
        .connections
        .iter()
        .find(|c| c.from == master)
        .unwrap()
        .id;
    // Between Master (ends at x 496) and Track 1 (starts at x 640).
    let on_link = point(568.0, 40.0);
    right_click_on(&mut rig, on_link);
    assert_eq!(target(&rig), Some(MenuTarget::Link(link)));
    assert!(entries(&rig).contains(&(
        "Reset gain to 0 dB".to_owned(),
        Some("0".to_owned()),
        false
    )));
    choose(&mut rig, "Mute");
    assert!(rig.routing.draft().connection(link).unwrap().muted);
    right_click_on(&mut rig, on_link);
    choose(&mut rig, "Unmute");
    assert!(!rig.routing.draft().connection(link).unwrap().muted);

    // Raised by 3 dB with the keys, back to 0 dB from the menu.
    for _ in 0..3 {
        rig.key("]");
    }
    assert!(rig.routing.draft().connection(link).unwrap().gain > 1.0);
    right_click_on(&mut rig, on_link);
    choose(&mut rig, "Reset gain to 0 dB");
    assert_eq!(
        rig.routing.draft().connection(link).unwrap().gain.to_bits(),
        1.0_f32.to_bits()
    );
    rig.key("secondary-z");
    assert!(rig.routing.draft().connection(link).unwrap().gain > 1.0);

    right_click_on(&mut rig, on_link);
    choose(&mut rig, "Remove");
    assert!(rig.routing.draft().connection(link).is_none());
    rig.key("secondary-z");
    assert!(rig.routing.draft().connection(link).is_some());
}

#[gpui::test]
fn the_background_menu_adds_pastes_and_fits() {
    let mut rig = open(document());
    let empty = gpui::point(px(EMPTY_SPOT.0), px(EMPTY_SPOT.1));
    right_click(&mut rig, empty);
    let canvas = rig.camera().to_canvas(point(EMPTY_SPOT.0, EMPTY_SPOT.1));
    assert_eq!(
        target(&rig),
        Some(MenuTarget::Background(snap_point(canvas)))
    );
    assert!(entries(&rig).contains(&(
        "Paste".to_owned(),
        Some(
            if cfg!(target_os = "macos") {
                "Cmd+V"
            } else {
                "Ctrl+V"
            }
            .to_owned()
        ),
        false
    )));

    // Add a node: the creation menu opens for that spot.
    let known: Vec<NodeRef> = rig.routing.draft().nodes().collect();
    let before = known.len();
    choose(&mut rig, "Add a node…");
    assert!(rig.prompt_open());
    rig.key("enter");
    let after = rig.routing.draft();
    assert_eq!(after.nodes().count(), before + 1);
    let added = after
        .nodes()
        .find(|n| !known.contains(n))
        .expect("a new node");
    assert_eq!(rig.position(added), Some(snap_point(canvas)));
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().nodes().count(), before);
    rig.key("secondary-y");
    assert_eq!(rig.routing.draft().nodes().count(), before + 1);

    // Paste is offered once something was copied.
    let aux = NodeRef::Bus(aux(&rig));
    let at = centre_of(&rig, aux);
    rig.click(at);
    rig.key("secondary-c");
    right_click(&mut rig, empty);
    choose(&mut rig, "Paste");
    assert_eq!(rig.routing.draft().nodes().count(), before + 2);
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().nodes().count(), before + 1);

    // Fit to view brings the graph back after a pan.
    for _ in 0..12 {
        rig.key("left");
    }
    right_click(&mut rig, empty);
    choose(&mut rig, "Fit to view");
    let bounds = rig
        .view
        .read_with(&rig.cx, |v, _| v.scene().bounds())
        .expect("a graph");
    assert!(rig.camera().visible().contains_rect(&bounds));
}

#[gpui::test]
fn the_menu_is_driven_from_the_keyboard() {
    let mut rig = open(document());
    let bus = aux(&rig);
    let at = centre_of(&rig, NodeRef::Bus(bus));
    rig.click(at);

    // Shift+F10: the selection's menu, its first entry highlighted.
    rig.key("shift-f10");
    assert_eq!(target(&rig), Some(MenuTarget::Node(NodeRef::Bus(bus))));
    assert!(menu_focused(&mut rig));
    let highlighted = |rig: &Rig| {
        rig.view
            .read_with(&rig.cx, |v, _| v.open_menu().and_then(|m| m.highlighted))
    };
    assert_eq!(highlighted(&rig), Some(0));
    rig.key("down");
    assert_eq!(highlighted(&rig), Some(1));
    rig.key("enter");
    assert_eq!(target(&rig), None);
    assert!(rig.routing.draft().bus(bus).unwrap().strip.muted);
    assert!(patchbay_focused(&mut rig));

    // The Menu key opens it too; Escape closes it and the graph's keys
    // work again.
    rig.key("menu");
    assert!(target(&rig).is_some());
    rig.key("escape");
    assert_eq!(target(&rig), None);
    assert!(patchbay_focused(&mut rig));
    rig.key("secondary-z");
    assert!(!rig.routing.draft().bus(bus).unwrap().strip.muted);

    // Tab leaves the menu as Escape does; End and Space run the last.
    rig.key("shift-f10");
    rig.key("tab");
    assert_eq!(target(&rig), None);
    rig.key("shift-f10");
    rig.key("end");
    let last = entries(&rig).len() - 1;
    assert_eq!(highlighted(&rig), Some(last));
    rig.key("space");
    assert_eq!(
        rig.routing.draft().bus(bus).unwrap().color,
        openrecord_domain::audio_routing::defaults::MASTER_COLOR
    );

    // With nothing selected, the background's menu.
    rig.key("escape");
    rig.focus();
    rig.key("shift-f10");
    assert!(matches!(target(&rig), Some(MenuTarget::Background(_))));
}

#[gpui::test]
fn a_press_elsewhere_closes_or_moves_the_menu() {
    let mut rig = open(document());
    let bus = aux(&rig);
    let at = centre_of(&rig, NodeRef::Bus(bus));
    right_click_on(&mut rig, at);
    assert!(target(&rig).is_some());
    // A right click on the background: its menu instead.
    let empty = gpui::point(px(EMPTY_SPOT.0), px(EMPTY_SPOT.1));
    right_click(&mut rig, empty);
    assert!(matches!(target(&rig), Some(MenuTarget::Background(_))));
    // A left click outside: closed, nothing run.
    let before = rig.routing.draft();
    rig.click(at);
    assert_eq!(target(&rig), None);
    assert_eq!(rig.routing.draft(), before);
}

#[gpui::test]
fn the_menu_closes_when_its_node_goes() {
    let mut rig = open(document());
    let bus = aux(&rig);
    let at = centre_of(&rig, NodeRef::Bus(bus));
    right_click_on(&mut rig, at);
    assert!(target(&rig).is_some());
    // Removed elsewhere, in the mixer or the matrix.
    rig.routing
        .edit(&RoutingCommand::Remove {
            node: NodeRef::Bus(bus),
        })
        .expect("removed");
    rig.view.update(&mut rig.cx, PatchbayView::reload);
    frames(&mut rig.cx, 2);
    assert_eq!(target(&rig), None);
    assert!(patchbay_focused(&mut rig));
}

/// The draft's groups: id, name, collapsed, colour.
fn groups(rig: &Rig) -> Vec<(GroupId, String, bool, Rgb)> {
    rig.routing
        .draft()
        .editor
        .groups
        .iter()
        .map(|g| (g.id, g.name.clone(), g.collapsed, g.color))
        .collect()
}

#[gpui::test]
fn the_group_menu_collapses_recolours_renames_and_ungroups() {
    let mut rig = open(document());
    let bus = NodeRef::Bus(aux(&rig));
    let at = centre_of(&rig, bus);
    right_click_on(&mut rig, at);
    choose(&mut rig, "Group");
    let (group, name, _, color) = groups(&rig)[0].clone();
    assert_eq!((name.as_str(), color), ("Group", GROUP_COLOR));
    let header = rig
        .view
        .read_with(&rig.cx, |v, _| v.scene().frames()[0].header().center());

    // On the frame's title band: the group's menu, its members selected.
    right_click_on(&mut rig, header);
    assert_eq!(target(&rig), Some(MenuTarget::Group(group)));
    assert!(rig
        .view
        .read_with(&rig.cx, |v, _| v.selection().has_item(Item::Node(bus))));
    let shown: Vec<String> = entries(&rig).into_iter().map(|e| e.0).collect();
    assert_eq!(shown[..3], ["Rename…", "Collapse", "Ungroup"]);

    // Collapse, one undo step.
    choose(&mut rig, "Collapse");
    assert!(groups(&rig)[0].2);
    rig.key("secondary-z");
    assert!(!groups(&rig)[0].2);
    rig.key("secondary-y");
    assert!(groups(&rig)[0].2);
    // On the collapsed box: Expand.
    let boxed = rig
        .view
        .read_with(&rig.cx, |v, _| {
            v.scene().node(Item::Group(group)).map(|n| n.rect.center())
        })
        .expect("the group's box");
    right_click_on(&mut rig, boxed);
    assert_eq!(target(&rig), Some(MenuTarget::Group(group)));
    choose(&mut rig, "Expand");
    assert!(!groups(&rig)[0].2);

    // Recolour, kept in the routing document.
    right_click_on(&mut rig, header);
    choose(&mut rig, "Green");
    assert_eq!(groups(&rig)[0].3, TRACK_COLORS[1]);
    rig.key("secondary-z");
    assert_eq!(groups(&rig)[0].3, GROUP_COLOR);
    rig.key("secondary-y");

    // Rename.
    right_click_on(&mut rig, header);
    choose(&mut rig, "Rename…");
    assert!(rig.prompt_open());
    rig.type_text("Returns");
    rig.key("enter");
    assert_eq!(groups(&rig)[0].1, "Returns");
    rig.key("secondary-z");
    assert_eq!(groups(&rig)[0].1, "Group");
    rig.key("secondary-y");

    // Ungroup; the member stays.
    right_click_on(&mut rig, header);
    choose(&mut rig, "Ungroup");
    assert_eq!(groups(&rig), Vec::new());
    assert!(rig.routing.draft().contains(bus));
    rig.key("secondary-z");
    assert_eq!(
        groups(&rig),
        vec![(group, "Returns".to_owned(), false, TRACK_COLORS[1])]
    );

    // Colour and name come back after a restart.
    let repository = rig.repository.clone();
    drop(rig);
    let rig = reopen(repository);
    assert_eq!(
        groups(&rig),
        vec![(group, "Returns".to_owned(), false, TRACK_COLORS[1])]
    );
}

#[test]
fn the_menus_speak_french_when_asked_to() {
    use crate::locale::Language;

    let document = document();
    let scene = Scene::build(&document, &[]);
    let master = NodeRef::Bus(document.master().unwrap().id);
    let mut selection = Selection::default();
    selection.set([Item::Node(master)], []);
    let labels = |target, language| -> Vec<String> {
        lines(
            &document,
            &scene,
            &selection,
            target,
            false,
            &Playback::default(),
            language,
        )
        .into_iter()
        .filter_map(|line| match line {
            Line::Entry(e) => Some(e.label),
            _ => None,
        })
        .collect()
    };
    let english = labels(MenuTarget::Node(master), Language::English);
    let french = labels(MenuTarget::Node(master), Language::French);
    assert_eq!(english[..4], ["Rename…", "Mute", "Group", "Remove"]);
    assert_eq!(french[..4], ["Renommer…", "Couper", "Grouper", "Supprimer"]);
    assert_eq!(
        french[4..],
        ["Bleu", "Vert", "Ambre", "Rouge", "Violet", "Cyan", "Argent"]
    );
    let background = labels(
        MenuTarget::Background(Point { x: 0.0, y: 0.0 }),
        Language::French,
    );
    assert_eq!(
        background,
        ["Ajouter un nœud…", "Coller", "Ajuster à la vue"]
    );
    let reason = lines(
        &document,
        &scene,
        &selection,
        MenuTarget::Background(Point { x: 0.0, y: 0.0 }),
        false,
        &Playback::default(),
        Language::French,
    )
    .into_iter()
    .find_map(|line| match line {
        Line::Entry(e) => e.disabled,
        _ => None,
    });
    assert_eq!(reason.as_deref(), Some("Rien n’a été copié"));
}
