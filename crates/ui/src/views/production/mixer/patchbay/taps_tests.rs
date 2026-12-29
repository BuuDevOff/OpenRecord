//! Where links read their source and the copies of links alone, by the
//! link menu and the keys, in a headless window over the rig of the
//! patchbay's tests: an in-memory routing, nothing on screen. Each change
//! is checked in the routing's draft and undone in one step.

use openrecord_domain::audio_routing::node_editor::{Item, Scene, Selection};
use openrecord_domain::audio_routing::{
    ChannelLayout, ConnectionId, Effect, EffectChain, EffectKind, NodeRef, Point, ProcessorKind,
    RoutingDocument, TapPoint,
};

use super::arrange_tests::{choose, entries, right_click_on};
use super::menu::{lines, Line, MenuTarget};
use super::playback::Playback;
use super::taps::given;
use super::tests::{document, frames, open, Rig};
use crate::locale::{text, Key, Language};

/// Between Master (ends at x 496) and Track 1 (starts at x 640).
const ON_LINK: Point = Point { x: 568.0, y: 24.0 };

fn tap(rig: &Rig, link: ConnectionId) -> TapPoint {
    rig.routing.draft().connection(link).expect("the link").tap
}

/// The link from Master to Track 1.
fn master_link(document: &RoutingDocument) -> ConnectionId {
    let master = NodeRef::Bus(document.master().expect("a master").id);
    let link = document.connections.iter().find(|c| c.from == master);
    link.expect("Master feeds Track 1").id
}

fn notice(rig: &Rig) -> Option<String> {
    rig.view
        .read_with(&rig.cx, |v, _| v.notice().map(str::to_owned))
}

fn hint(rig: &Rig) -> Option<Key> {
    rig.view.read_with(&rig.cx, |v, _| v.hint())
}

fn selected(rig: &Rig) -> Vec<ConnectionId> {
    rig.view.read_with(&rig.cx, |v, _| {
        v.selection().links().iter().copied().collect()
    })
}

#[gpui::test]
fn the_link_menu_and_p_move_a_link_through_the_three_points() {
    let mut rig = open(document());
    let link = master_link(&rig.routing.draft());
    assert_eq!(tap(&rig, link), TapPoint::PostFader);

    right_click_on(&mut rig, ON_LINK);
    let shown = entries(&rig);
    assert!(shown.contains(&("Make pre-fader".to_owned(), Some("P".to_owned()), None)));
    assert!(shown.contains(&("Make pre-effects".to_owned(), None, None)));
    assert!(!shown.iter().any(|(l, _, _)| l == "Make post-fader"));
    choose(&mut rig, "Make pre-effects");
    assert_eq!(tap(&rig, link), TapPoint::PreEffects);
    right_click_on(&mut rig, ON_LINK);
    let shown = entries(&rig);
    assert!(shown.contains(&("Make post-fader".to_owned(), Some("P".to_owned()), None)));
    choose(&mut rig, "Make pre-fader");
    assert_eq!(tap(&rig, link), TapPoint::PreFader);

    // P with the link selected: before the effects, then after the fader.
    rig.key("p");
    assert_eq!(tap(&rig, link), TapPoint::PreEffects);
    rig.key("p");
    assert_eq!(tap(&rig, link), TapPoint::PostFader);
    // One undo step each.
    for before in [
        TapPoint::PreEffects,
        TapPoint::PreFader,
        TapPoint::PreEffects,
        TapPoint::PostFader,
    ] {
        rig.key("secondary-z");
        assert_eq!(tap(&rig, link), before);
    }
}

#[gpui::test]
fn ctrl_d_and_the_link_menu_duplicate_a_link_alone() {
    let mut document = document();
    let master = NodeRef::Bus(document.master().expect("a master").id);
    let chain = EffectChain::of(&[Effect::default_of(EffectKind::Reverb)]);
    document.effects.insert(master, chain);
    let mut rig = open(document);
    let before = rig.routing.draft();
    let link = master_link(&before);

    right_click_on(&mut rig, ON_LINK);
    rig.key("escape");
    rig.key("secondary-d");
    let draft = rig.routing.draft();
    let copy = draft.connections.last().expect("the copy").clone();
    let own = draft.connection(link).expect("the link").clone();
    assert_eq!(draft.connections.len(), before.connections.len() + 1);
    assert_eq!(draft.buses.len(), before.buses.len(), "no node with it");
    assert_eq!((copy.from, copy.to), (own.from, own.to));
    assert_eq!((copy.gain, copy.muted), (own.gain, own.muted));
    assert_eq!(copy.tap, TapPoint::PreEffects, "the source has effects");
    // The copy is selected, and the view says what it does.
    assert_eq!(selected(&rig), [copy.id]);
    assert_eq!(notice(&rig), None);
    assert_eq!(hint(&rig), Some(Key::PatchCopyPreEffects));
    let said = rig.view.read_with(&rig.cx, |v, _| v.words());
    let copied = crate::locale::text(Key::PatchCopyPreEffects, crate::locale::Language::English);
    assert_eq!(said, copied, "written under the graph");

    // Each is a curve of its own, which a click finds.
    let middles = rig.view.read_with(&rig.cx, |v, _| {
        [link, copy.id].map(|id| v.scene().link(id).expect("drawn").curve.at(0.5))
    });
    for (id, middle) in [link, copy.id].into_iter().zip(middles) {
        rig.click(middle);
        assert_eq!(selected(&rig), [id]);
    }

    // The point the copy reads is not offered to the link, and P passes
    // over it.
    rig.click(middles[0]);
    right_click_on(&mut rig, middles[0]);
    assert!(entries(&rig).contains(&(
        "Make pre-effects".to_owned(),
        None,
        Some("Another link between these boxes already reads there".to_owned())
    )));
    // A third link takes the last point.
    choose(&mut rig, "Duplicate");
    let third = rig.routing.draft().connections.last().unwrap().id;
    assert_eq!(tap(&rig, third), TapPoint::PreFader);
    assert_eq!(hint(&rig), Some(Key::PatchCopyPre));

    // No point is left: the menu says why, and so do the keys.
    rig.key("secondary-d");
    assert_eq!(
        rig.routing.draft().connections.len(),
        before.connections.len() + 2
    );
    let every = "the links between these nodes already read the source at every point";
    assert_eq!(notice(&rig).as_deref(), Some(every));
    assert_eq!(hint(&rig), None);
    rig.key("p");
    assert_eq!(tap(&rig, third), TapPoint::PreFader);
    assert_eq!(notice(&rig).as_deref(), Some(every));

    // One undo step each.
    rig.key("secondary-z");
    rig.key("secondary-z");
    assert_eq!(rig.routing.draft().connections, before.connections);
}

#[gpui::test]
fn twins_are_copied_and_pasted_with_their_boxes() {
    let mut document = document();
    let link = master_link(&document);
    let copy = openrecord_domain::audio_routing::node_editor::duplicate_links_command(
        &mut document,
        &[link],
    );
    copy.expect("a point is free")
        .expect("a copy")
        .apply(&mut document)
        .expect("it applies");
    let own = document.connection(link).expect("the link").clone();
    let mut rig = open(document);
    let count = rig.routing.draft().connections.len();
    // Before the selection: it clicks an empty spot.
    rig.focus();
    rig.view.update(&mut rig.cx, |v, cx| {
        v.selection
            .set([own.from, own.to].map(Item::Node), Vec::new());
        cx.notify();
    });
    frames(&mut rig.cx, 1);
    rig.key("secondary-c");
    rig.key("secondary-v");
    let draft = rig.routing.draft();
    assert_eq!(draft.connections.len(), count + 2);
    let taps: Vec<TapPoint> = draft.connections[count..].iter().map(|c| c.tap).collect();
    assert_eq!(taps, [TapPoint::PostFader, TapPoint::PreFader]);
}

#[test]
fn a_link_out_of_a_processor_reads_before_its_effects_but_has_no_fader() {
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

    assert_eq!(given(&document, &[link], TapPoint::PreFader), []);
    assert_eq!(given(&document, &[link], TapPoint::PreEffects), [link]);
    let scene = Scene::build(&document, &[]);
    let mut selection = Selection::default();
    selection.set([], [link]);
    let taps: Vec<(String, Option<String>, bool)> = lines(
        &document,
        &scene,
        &selection,
        MenuTarget::Link(link),
        false,
        &Playback::default(),
        Language::English,
    )
    .into_iter()
    .filter_map(|line| match line {
        Line::Entry(e) if e.label.starts_with("Make") => {
            Some((e.label, e.disabled, e.keys.is_some()))
        }
        _ => None,
    })
    .collect();
    assert_eq!(
        taps,
        [
            (
                "Make pre-fader".to_owned(),
                Some("A processor has no fader".to_owned()),
                false
            ),
            ("Make pre-effects".to_owned(), None, true),
        ]
    );
}

#[test]
fn what_is_said_of_a_copy_is_in_both_languages() {
    for key in [
        Key::PatchCopyPreEffects,
        Key::PatchCopyPre,
        Key::PatchCopyPost,
        Key::PatchCopies,
    ] {
        assert!(text(key, Language::English).contains("add"));
        assert!(text(key, Language::French).contains("additionne"));
    }
    let refused = crate::locale::Reason::from(
        openrecord_domain::audio_routing::node_editor::EditError::EveryTapRead.to_string(),
    );
    assert!(refused
        .said_in(Language::French)
        .contains("tous les endroits"));
}
