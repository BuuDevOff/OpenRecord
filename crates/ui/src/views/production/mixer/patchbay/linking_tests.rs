//! Links made by click and by keyboard, the lit way of a sound and the
//! patchbay's buttons (ADR-0427), in the window of [`super::tests`].

use gpui::{px, Modifiers, MouseButton, MouseMoveEvent};
use openrecord_domain::audio_routing::node_editor::geometry::point;
use openrecord_domain::audio_routing::node_editor::{auto_layout, Item};
use openrecord_domain::audio_routing::{NodeRef, Point, Viewport};

use super::tests::{document, frames, open, Rig};
use crate::components::headless::centre;

/// Desktop Audio's and the Aux bus's boxes, and Desktop Audio's output.
const SOURCE: Point = point(60.0, 24.0);
const AUX: Point = point(400.0, 224.0);
const SOURCE_OUTPUT: Point = point(176.0, 24.0);

fn joined(rig: &Rig) -> bool {
    let draft = rig.routing.draft();
    let input = NodeRef::Input(draft.inputs[0].id);
    let aux = NodeRef::Bus(draft.buses.last().expect("the aux").id);
    let mut links = draft.connections.iter();
    links.any(|link| link.from == input && link.to == aux)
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

fn words(rig: &Rig) -> String {
    rig.view.read_with(&rig.cx, |view, _| view.words())
}

#[gpui::test]
fn a_port_then_a_box_are_joined_and_the_same_two_clicks_part_them() {
    let mut rig = open(document());
    rig.click(SOURCE_OUTPUT);
    assert_eq!(words(&rig), "Where does Desktop Audio go? Esc to cancel.");
    hover(&mut rig, AUX);
    assert_eq!(words(&rig), "Connect Desktop Audio to Aux");
    rig.click(AUX);
    assert!(joined(&rig));
    // The link is made: a click selects again.
    rig.click(AUX);
    assert!(joined(&rig));
    rig.click(SOURCE_OUTPUT);
    hover(&mut rig, AUX);
    assert_eq!(words(&rig), "Disconnect Desktop Audio from Aux");
    rig.click(AUX);
    assert!(!joined(&rig));
    rig.key("secondary-z");
    assert!(joined(&rig), "one undo step");
}

#[gpui::test]
fn a_link_is_made_and_taken_away_from_the_keyboard() {
    let mut rig = open(document());
    rig.focus();
    // The first box, then a link from it: the arrows choose where to.
    rig.key("enter");
    let input = NodeRef::Input(rig.routing.draft().inputs[0].id);
    let selected = |rig: &Rig| rig.view.read_with(&rig.cx, |v, _| v.selection().clone());
    assert!(selected(&rig).has_item(Item::Node(input)));
    for wanted in [true, false] {
        rig.key("enter");
        assert!(words(&rig).ends_with("Desktop Audio from Master"));
        rig.key("down");
        assert!(words(&rig).ends_with("Aux"), "{}", words(&rig));
        rig.key("enter");
        assert_eq!(joined(&rig), wanted);
    }
    // Escape gives a link up first, and leaves the box selected.
    rig.key("enter");
    rig.key("escape");
    assert!(selected(&rig).has_item(Item::Node(input)));
    let links = rig.routing.draft().connections.len();
    rig.key("right");
    let master = NodeRef::Bus(rig.routing.draft().master().expect("a master").id);
    assert!(selected(&rig).has_item(Item::Node(master)), "walked there");
    assert_eq!(rig.routing.draft().connections.len(), links);
}

#[gpui::test]
fn a_box_that_cannot_take_the_link_says_why_and_another_can_be_chosen() {
    let mut rig = open(document());
    // Track 1's output into the Master that feeds it: a loop.
    rig.click(point(816.0, 24.0));
    rig.click(point(400.0, 24.0));
    let notice = rig
        .view
        .read_with(&rig.cx, |v, _| v.notice().map(str::to_owned));
    assert!(notice.expect("a reason").contains("feedback"));
    let links = rig.routing.draft().connections.len();
    rig.click(AUX);
    assert_eq!(rig.routing.draft().connections.len(), links + 1);
}

#[gpui::test]
fn the_pointer_lights_the_way_of_a_sound_once() {
    let mut rig = open(document());
    let paints = |rig: &Rig| rig.view.read_with(&rig.cx, |v, _| v.stats().paints);
    assert!(words(&rig).starts_with("Click the right side"));
    hover(&mut rig, point(400.0, 24.0));
    assert_eq!(
        words(&rig),
        "Desktop Audio \u{2192} Master \u{2192} Track 1"
    );
    let drawn = paints(&rig);
    hover(&mut rig, point(410.0, 26.0));
    frames(&mut rig.cx, 10);
    assert_eq!(paints(&rig), drawn, "still on the same box");
    // On the link into Master, then on a box nothing joins.
    hover(&mut rig, point(248.0, 24.0));
    assert_eq!(
        words(&rig),
        "Desktop Audio \u{2192} Master \u{2192} Track 1"
    );
    hover(&mut rig, AUX);
    assert_eq!(words(&rig), "Aux is not connected to anything.");
    hover(&mut rig, SOURCE);
    assert_eq!(words(&rig), "Desktop Audio \u{2192} Track 1");
}

#[gpui::test]
fn a_link_with_nothing_past_its_two_boxes_is_said_by_them() {
    let mut rig = open(document());
    rig.click(SOURCE_OUTPUT);
    rig.click(AUX);
    let middle = rig.view.read_with(&rig.cx, |view, _| {
        let made = view.document.connections.last().expect("the link").id;
        view.scene.link(made).expect("drawn").curve.at(0.5)
    });
    hover(&mut rig, middle);
    assert_eq!(words(&rig), "Desktop Audio \u{2192} Aux");
}

#[gpui::test]
fn the_buttons_tidy_and_find_without_touching_the_graph_under_them() {
    let mut rig = open(document());
    let press = |rig: &mut Rig, tool| {
        let at = centre(&mut rig.cx, tool);
        rig.press(MouseButton::Left, at, Modifiers::none());
        rig.release(MouseButton::Left, at);
        frames(&mut rig.cx, 2);
    };
    press(&mut rig, "patchbay-tool-tidy");
    let draft = rig.routing.draft();
    assert_eq!(draft.editor.positions, auto_layout(&draft));
    press(&mut rig, "patchbay-tool-zoom-in");
    assert!(rig.camera().viewport.zoom > 1.0);
    press(&mut rig, "patchbay-tool-zoom-reset");
    assert!((rig.camera().viewport.zoom - 1.0).abs() < 1e-4);
    press(&mut rig, "patchbay-tool-find");
    assert!(rig.prompt_open());
}

#[gpui::test]
fn a_graph_never_moved_opens_whole() {
    let mut document = document();
    document.editor.viewport = Viewport::default();
    let mut rig = open(document);
    frames(&mut rig.cx, 2);
    let all = rig
        .view
        .read_with(&rig.cx, |v, _| v.scene().bounds())
        .expect("boxes");
    assert!(rig.camera().visible().contains_rect(&all));
    let top = rig.camera().to_screen(all.min).y;
    assert!(
        gpui::point(px(0.0), px(top)).y > px(40.0),
        "under the buttons"
    );
}
