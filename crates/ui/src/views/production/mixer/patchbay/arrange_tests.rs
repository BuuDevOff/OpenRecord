//! The patchbay's tap and arrange controls in a headless window, over
//! the rig of the patchbay's tests: an in-memory routing, nothing on
//! screen. Each change is checked in the routing's draft and undone in
//! one step.

use gpui::{Modifiers, MouseButton, MouseUpEvent};
use openrecord_domain::audio_routing::node_editor::{Item, Scene, Selection};
use openrecord_domain::audio_routing::{
    ChannelLayout, ConnectionId, NodeRef, Point, ProcessorKind, TapPoint,
};

use super::arrange::{tap_command, tappable};
use super::menu::{lines, Keys, Line, MenuTarget};
use super::playback::Playback;
use super::tests::{document, frames, open, Rig};

fn right_click_on(rig: &mut Rig, at: Point) {
    let at = rig.screen(at);
    rig.press(MouseButton::Right, at, Modifiers::none());
    rig.cx.simulate_event(MouseUpEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Right,
        click_count: 1,
    });
    frames(&mut rig.cx, 2);
}

/// The entries of the open menu: label, keys, and why it is
/// unavailable.
fn entries(rig: &Rig) -> Vec<(String, Option<String>, Option<String>)> {
    rig.view.read_with(&rig.cx, |v, _| {
        v.menu_lines()
            .into_iter()
            .filter_map(|line| match line {
                Line::Entry(e) => Some((e.label, e.keys.map(Keys::label), e.disabled)),
                _ => None,
            })
            .collect()
    })
}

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

fn centre_of(rig: &Rig, node: NodeRef) -> Point {
    rig.view
        .read_with(&rig.cx, |v, _| {
            v.scene().node(Item::Node(node)).map(|n| n.rect.center())
        })
        .expect("the node is drawn")
}

fn select(rig: &mut Rig, nodes: &[NodeRef]) {
    let items: Vec<Item> = nodes.iter().copied().map(Item::Node).collect();
    rig.view.update(&mut rig.cx, |v, cx| {
        v.selection.set(items, []);
        cx.notify();
    });
    frames(&mut rig.cx, 1);
}

fn positions(rig: &Rig, nodes: &[NodeRef]) -> Vec<Point> {
    nodes
        .iter()
        .map(|node| rig.position(*node).expect("the node is placed"))
        .collect()
}

fn tap(rig: &Rig, link: ConnectionId) -> TapPoint {
    rig.routing.draft().connection(link).expect("the link").tap
}

/// Desktop Audio, Master and the Aux bus of the rig's document.
fn three_boxes(rig: &Rig) -> [NodeRef; 3] {
    let draft = rig.routing.draft();
    [
        NodeRef::Input(draft.inputs[0].id),
        NodeRef::Bus(draft.master().expect("a master").id),
        NodeRef::Bus(draft.buses.last().expect("the aux").id),
    ]
}

#[gpui::test]
fn the_node_menu_aligns_and_spreads_the_selected_boxes_in_one_undo_step_each() {
    let mut rig = open(document());
    let boxes = three_boxes(&rig);
    let before = positions(&rig, &boxes);

    // One box: nothing to line up, so no Arrange entries.
    select(&mut rig, &boxes[..1]);
    let at = centre_of(&rig, boxes[0]);
    right_click_on(&mut rig, at);
    assert!(!entries(&rig)
        .iter()
        .any(|(l, _, _)| l == "Align left edges"));
    rig.key("escape");

    // Two boxes: aligned, but not spread.
    select(&mut rig, &boxes[..2]);
    let at = centre_of(&rig, boxes[0]);
    right_click_on(&mut rig, at);
    let shown = entries(&rig);
    assert!(shown.contains(&("Align top edges".to_owned(), None, None)));
    assert!(shown.contains(&(
        "Distribute vertically".to_owned(),
        None,
        Some("Select 3 boxes or more".to_owned())
    )));
    rig.key("escape");

    // Three boxes: left edges on the leftmost, as one undo step.
    select(&mut rig, &boxes);
    let at = centre_of(&rig, boxes[2]);
    right_click_on(&mut rig, at);
    choose(&mut rig, "Align left edges");
    let left = before.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let aligned = positions(&rig, &boxes);
    for (at, was) in aligned.iter().zip(&before) {
        assert_eq!(at.x.to_bits(), left.to_bits(), "{aligned:?}");
        assert_eq!(at.y.to_bits(), was.y.to_bits(), "{aligned:?}");
    }
    rig.key("secondary-z");
    assert_eq!(positions(&rig, &boxes), before);

    // Spread top to bottom: the middle box halfway between the others.
    select(&mut rig, &boxes);
    let at = centre_of(&rig, boxes[2]);
    right_click_on(&mut rig, at);
    choose(&mut rig, "Distribute vertically");
    let mut ys: Vec<f32> = positions(&rig, &boxes).iter().map(|p| p.y).collect();
    ys.sort_by(f32::total_cmp);
    assert!(
        ((ys[1] - ys[0]) - (ys[2] - ys[1])).abs() < 1e-3,
        "equal gaps: {ys:?}"
    );
    rig.key("secondary-z");
    assert_eq!(positions(&rig, &boxes), before);
    assert_eq!(
        rig.view
            .read_with(&rig.cx, |v, _| v.notice().map(str::to_owned)),
        None
    );
}

#[gpui::test]
fn the_link_menu_and_p_move_a_link_before_and_after_the_fader() {
    let mut rig = open(document());
    let draft = rig.routing.draft();
    let master = NodeRef::Bus(draft.master().expect("a master").id);
    let link = draft
        .connections
        .iter()
        .find(|c| c.from == master)
        .expect("Master feeds Track 1")
        .id;
    assert_eq!(tap(&rig, link), TapPoint::PostFader);
    // Between Master (ends at x 496) and Track 1 (starts at x 640).
    let on_link = Point { x: 568.0, y: 40.0 };

    right_click_on(&mut rig, on_link);
    assert!(entries(&rig).contains(&("Make pre-fader".to_owned(), Some("P".to_owned()), None)));
    choose(&mut rig, "Make pre-fader");
    assert_eq!(tap(&rig, link), TapPoint::PreFader);
    right_click_on(&mut rig, on_link);
    assert!(entries(&rig)
        .iter()
        .any(|(l, _, off)| l == "Make post-fader" && off.is_none()));
    rig.key("escape");

    // P with the link selected: back after the fader, one undo step.
    rig.key("p");
    assert_eq!(tap(&rig, link), TapPoint::PostFader);
    rig.key("secondary-z");
    assert_eq!(tap(&rig, link), TapPoint::PreFader);
    rig.key("secondary-z");
    assert_eq!(tap(&rig, link), TapPoint::PostFader);
}

#[test]
fn a_link_out_of_a_processor_keeps_its_tap() {
    let mut document = document();
    document
        .add_processor_command(
            "Gain",
            ChannelLayout::Stereo,
            ProcessorKind::Gain { gain: 1.0 },
        )
        .apply(&mut document)
        .expect("a processor");
    let processor = NodeRef::Processor(document.processors[0].id);
    let track = NodeRef::Track(document.tracks[1].id);
    document
        .connect_command(processor, track, TapPoint::PostFader)
        .apply(&mut document)
        .expect("a link");
    let link = document.connections.last().expect("the link").id;

    assert_eq!(tappable(&document, &[link]), Vec::<ConnectionId>::new());
    assert_eq!(
        tap_command(&document, &[link], TapPoint::PreFader),
        Ok(None)
    );
    let scene = Scene::build(&document, &[]);
    let mut selection = Selection::default();
    selection.set([], [link]);
    let menu = lines(
        &document,
        &scene,
        &selection,
        MenuTarget::Link(link),
        false,
        &Playback::default(),
        crate::locale::Language::English,
    );
    let tap_entry = menu
        .iter()
        .find_map(|line| match line {
            Line::Entry(e) if e.label.starts_with("Make") => Some(e),
            _ => None,
        })
        .expect("the tap entry");
    assert_eq!(
        tap_entry.disabled.as_deref(),
        Some("A processor has no fader")
    );
}
