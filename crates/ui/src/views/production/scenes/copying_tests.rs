//! Copy and Paste in the menus of the rail, from one scene to another.

use openrecord_domain::scene::{ChromaKey, ItemContent, SourceFilter};
use openrecord_domain::source::SourceKindTag;
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::building_tests::Rig;
use super::menus::MenuKind;
use super::Pane;
use crate::views::production::selection::ItemOn;

fn offers(rig: &Rig, kind: MenuKind, label: &str) -> bool {
    rig.entries(kind).iter().any(|entry| entry.label == label)
}

#[test]
fn a_source_is_copied_to_another_scene_from_its_menu_and_undone() {
    let mut rig = Rig::open();
    let game = rig.service.add_scene(Some("Game")).unwrap();
    let talk = rig.service.add_scene(Some("Talk")).unwrap();
    let color = SourceKindTag::Color.default_kind();
    let (backdrop, item) = rig
        .service
        .add_source(game, color, Some("Backdrop"))
        .unwrap();
    rig.frames(2);
    assert!(!offers(&rig, MenuKind::Scene(talk), "Paste “Backdrop”"));

    rig.run(MenuKind::Item(ItemOn::pc(item)), "Copy");
    let told = rig.told().expect("it says what to do next");
    assert!(told.contains("choose Paste"), "{told}");
    rig.run(MenuKind::Scene(talk), "Paste “Backdrop”");
    let pasted = rig.service.snapshot().scene(talk).unwrap().items.clone();
    assert_eq!(pasted.len(), 1);
    assert_eq!(pasted[0].content, ItemContent::Source(backdrop));
    assert_eq!(rig.service.active(), Some(game), "the scene shown stays");
    assert_eq!(rig.told().as_deref(), Some("Pasted into “Talk”."));

    // Under Add, it goes in the scene shown, and is selected.
    rig.run(
        MenuKind::AddSource(CanvasTarget::One(StudioCanvas::Pc)),
        "Paste “Backdrop”",
    );
    let items = rig.service.snapshot().scene(game).unwrap().items.clone();
    assert_eq!(items.len(), 2);
    let selected = rig.rail.read_with(&rig.cx, |rail, _| {
        rail.selected_on(StudioCanvas::Pc).to_vec()
    });
    assert_eq!(selected, [items[1].id]);

    // Undo names the paste and takes it back.
    rig.run(MenuKind::SceneMore, "Undo paste item");
    assert_eq!(rig.service.snapshot().scene(game).unwrap().items.len(), 1);

    // Once removed, what was copied says it is gone.
    rig.service.remove_items(game, &[item]).unwrap();
    rig.frames(2);
    let entries = rig.entries(MenuKind::AddSource(CanvasTarget::One(StudioCanvas::Pc)));
    assert_eq!(entries[0].label, "Paste");
    assert_eq!(
        entries[0].disabled.as_deref(),
        Some("What you copied is no longer there")
    );
}

#[test]
fn a_scene_pasted_into_itself_is_refused_in_words() {
    let mut rig = Rig::open();
    let game = rig.service.add_scene(Some("Game")).unwrap();
    let overlay = rig.service.add_scene(Some("Overlay")).unwrap();
    let nested = rig.service.add_nested_scene(game, overlay).unwrap();
    rig.frames(2);
    rig.run(MenuKind::Item(ItemOn::pc(nested)), "Copy");
    let revision = rig.service.revision();
    rig.run(MenuKind::Scene(overlay), "Paste “Overlay”");
    assert_eq!(rig.service.revision(), revision);
    let pane = rig.rail.read_with(&rig.cx, |rail, _| {
        rail.notice.as_ref().map(|(pane, _)| *pane)
    });
    assert_eq!(pane, Some(Pane::Scenes), "{:?}", rig.notice());
}

#[test]
fn filters_are_copied_to_a_source_of_another_scene() {
    let mut rig = Rig::open();
    let game = rig.service.add_scene(Some("Game")).unwrap();
    let talk = rig.service.add_scene(Some("Talk")).unwrap();
    let color = || SourceKindTag::Color.default_kind();
    let (_, plain) = rig.service.add_source(talk, color(), None).unwrap();
    let (_, keyed) = rig.service.add_source(game, color(), Some("Cam")).unwrap();
    rig.frames(2);
    let blocked = |rig: &Rig| {
        let entries = rig.entries(MenuKind::Item(ItemOn::pc(keyed)));
        let copy = entries.iter().find(|entry| entry.label == "Copy filters");
        copy.expect("the entry").disabled.clone()
    };
    assert_eq!(blocked(&rig).as_deref(), Some("It has no filter"));
    let key = SourceFilter::ChromaKey(ChromaKey::default());
    rig.service
        .add_item_filter(game, keyed, key.clone())
        .unwrap();
    rig.frames(2);
    rig.run(MenuKind::Item(ItemOn::pc(keyed)), "Copy filters");

    rig.service.set_active(talk).unwrap();
    rig.frames(2);
    rig.run(MenuKind::Item(ItemOn::pc(plain)), "Paste filters of “Cam”");
    let snapshot = rig.service.snapshot();
    assert_eq!(snapshot.item(talk, plain).unwrap().filters, [key]);
    assert_eq!(rig.notice(), None);
}
