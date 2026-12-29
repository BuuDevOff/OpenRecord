//! What the rail asks right after a source is added.

use openrecord_domain::source::{SourceKind, SourceKindTag};
use openrecord_domain::studio::CanvasTarget;

use super::building_tests::Rig;
use super::menus::MenuKind;
use super::model::kind_label;
use super::RenameTarget;
use crate::views::production::selection::ItemOn;

#[test]
fn a_source_with_nothing_chosen_opens_its_menu_or_its_field_once_added() {
    let mut rig = Rig::open();
    let scene = rig.service.add_scene(Some("Game")).unwrap();
    rig.frames(2);
    for tag in SourceKindTag::ALL {
        rig.run(MenuKind::AddSource(CanvasTarget::Both), kind_label(tag));
        let snapshot = rig.service.snapshot();
        let item = snapshot.scene(scene).unwrap().items.last();
        let item = item.expect("the source was added").id;
        let (menu, field) = rig.rail.read_with(&rig.cx, |rail, _| {
            (
                rail.menu.as_ref().map(|open| open.kind),
                rail.rename.as_ref().map(|rename| rename.target),
            )
        });
        match tag {
            SourceKindTag::Text | SourceKindTag::Network => {
                assert_eq!(
                    field,
                    Some(RenameTarget::Text(scene, ItemOn::pc(item))),
                    "{tag:?}"
                );
                assert_eq!(menu, None, "{tag:?}");
            }
            SourceKindTag::Color | SourceKindTag::ChatWidget | SourceKindTag::AlertWidget => {
                assert_eq!((menu, field), (None, None), "{tag:?}");
            }
            _ => {
                assert_eq!(menu, Some(MenuKind::Item(ItemOn::pc(item))), "{tag:?}");
                assert_eq!(field, None, "{tag:?}");
            }
        }
        rig.cx.simulate_keystrokes("escape");
        rig.frames(2);
        let closed = rig.rail.read_with(&rig.cx, |rail, _| {
            rail.menu.is_none() && rail.rename.is_none()
        });
        assert!(closed, "{tag:?}: Escape leaves the source as it is");
    }
    let count = rig.service.snapshot().scene(scene).unwrap().items.len();
    assert_eq!(count, SourceKindTag::ALL.len());
}

/// The words typed right after Add are the text shown.
#[test]
fn a_text_is_typed_as_soon_as_it_is_added() {
    let mut rig = Rig::open();
    rig.service.add_scene(Some("Game")).unwrap();
    rig.frames(2);
    rig.run(
        MenuKind::AddSource(CanvasTarget::Both),
        kind_label(SourceKindTag::Text),
    );
    rig.cx.simulate_input("Back soon");
    rig.cx.simulate_keystrokes("enter");
    rig.frames(2);
    let snapshot = rig.service.snapshot();
    let SourceKind::Text { text, .. } = &snapshot.sources()[0].kind else {
        panic!("a text was added");
    };
    assert_eq!(text, "Back soon");
}
