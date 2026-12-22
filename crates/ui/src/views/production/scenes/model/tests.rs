use std::sync::Arc;

use openrecord_application::errors::ApplicationError;
use openrecord_application::ports::scenes::{SceneCollectionRepository, SceneDocument};
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::Size;
use openrecord_domain::source::{CaptureTarget, TextAlign};

use super::*;

/// A service holding one scene named `Main` with colour sources added in
/// the order of `names`, so the last one is in front.
fn scene_with(names: &[&str]) -> (SceneService, SceneId, Vec<SceneItemId>) {
    let service = SceneService::in_memory();
    let scene = service.add_scene(Some("Main")).unwrap();
    let items = names
        .iter()
        .map(|name| {
            service
                .add_source(scene, SourceKindTag::Color.default_kind(), Some(name))
                .unwrap()
                .1
        })
        .collect();
    (service, scene, items)
}

/// The rows of `scene` as shown, members indented by two spaces.
fn shown(service: &SceneService, scene: SceneId) -> Vec<String> {
    let snapshot = service.snapshot();
    let scene = snapshot.scene(scene).unwrap();
    source_rows(&snapshot, scene, &HashSet::new(), &Selection::default())
        .into_iter()
        .map(|row| {
            if row.group.is_some() {
                format!("  {}", row.name)
            } else {
                row.name
            }
        })
        .collect()
}

fn scene_of(service: &SceneService, scene: SceneId) -> Scene {
    service.snapshot().scene(scene).unwrap().clone()
}

/// Drop `dragged` on `target` through the service, as the rail does.
fn drop_on(service: &SceneService, scene: SceneId, dragged: SceneItemId, target: SceneItemId) {
    let to = item_drop(&scene_of(service, scene), dragged, target).expect("a drop");
    service.move_item(scene, dragged, to, None).unwrap();
}

#[test]
fn scene_rows_follow_the_users_order_and_mark_the_active_scene() {
    let service = SceneService::in_memory();
    let a = service.add_scene(Some("A")).unwrap();
    let b = service.add_scene(Some("B")).unwrap();
    service.set_active(b).unwrap();
    let rows = scene_rows(&service.snapshot(), service.active());
    assert_eq!(
        rows,
        [
            SceneRow {
                id: a,
                name: "A".into(),
                active: false
            },
            SceneRow {
                id: b,
                name: "B".into(),
                active: true
            },
        ]
    );
}

#[test]
fn hosts_are_counted_once_each() {
    let service = SceneService::in_memory();
    let overlay = service.add_scene(Some("Overlay")).unwrap();
    let one = service.add_scene(Some("One")).unwrap();
    let two = service.add_scene(Some("Two")).unwrap();
    service.add_nested_scene(one, overlay).unwrap();
    service.add_nested_scene(one, overlay).unwrap();
    assert_eq!(host_count(&service.snapshot(), overlay), 1);
    service.add_nested_scene(two, overlay).unwrap();
    assert_eq!(host_count(&service.snapshot(), overlay), 2);
    assert_eq!(host_count(&service.snapshot(), one), 0);
}

#[test]
fn the_tree_lists_the_front_first_with_members_under_their_group() {
    let (service, scene, items) = scene_with(&["Back", "Middle", "Front"]);
    let group = service.group_items(scene, &items[..2]).unwrap();
    assert_eq!(
        shown(&service, scene),
        ["Front", "Group", "  Middle", "  Back"]
    );

    let snapshot = service.snapshot();
    let main = snapshot.scene(scene).unwrap();
    let collapsed: HashSet<SceneItemId> = [group].into_iter().collect();
    let rows = source_rows(&snapshot, main, &collapsed, &Selection::default());
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[1].kind,
        RowKind::Group {
            members: 2,
            expanded: false
        }
    );
    assert_eq!(rows[1].caption, "Group · 2 items");
    assert_eq!(rows[0].caption, "Color · 1920×1080");
}

#[test]
fn members_of_a_hidden_group_are_not_shown_but_keep_their_flag() {
    let (service, scene, items) = scene_with(&["A", "B"]);
    let group = service.group_items(scene, &items).unwrap();
    service.set_item_visible(scene, group, false).unwrap();
    service.set_item_locked(scene, items[0], true).unwrap();
    let snapshot = service.snapshot();
    let mut selection = Selection::default();
    selection.select_only(items[1]);
    let rows = source_rows(
        &snapshot,
        snapshot.scene(scene).unwrap(),
        &HashSet::new(),
        &selection,
    );
    let member = rows.iter().find(|row| row.item == items[0]).unwrap();
    assert_eq!(member.visibility, Visibility::InHiddenGroup);
    assert!(member.visibility.flag() && !member.visibility.shown() && member.locked);
    assert_eq!(rows[0].visibility, Visibility::Hidden);
    assert!(rows.iter().all(|row| !row.visibility.shown()));
    assert!(
        rows.iter()
            .find(|row| row.item == items[1])
            .unwrap()
            .selected
    );
}

#[test]
fn rows_name_nested_scenes_and_prefer_the_items_own_name() {
    let service = SceneService::in_memory();
    let overlay = service.add_scene(Some("Overlay")).unwrap();
    let main = service.add_scene(Some("Main")).unwrap();
    let nested = service.add_nested_scene(main, overlay).unwrap();
    let (_, camera) = service
        .add_source(main, SourceKindTag::VideoDevice.default_kind(), None)
        .unwrap();
    service.rename_item(main, camera, Some("Desk cam")).unwrap();
    let snapshot = service.snapshot();
    let rows = source_rows(
        &snapshot,
        snapshot.scene(main).unwrap(),
        &HashSet::new(),
        &Selection::default(),
    );
    assert_eq!(rows[0].name, "Desk cam");
    assert_eq!(rows[0].caption, "Video device · not chosen");
    assert_eq!(rows[1].item, nested);
    assert_eq!(rows[1].name, "Overlay");
    assert_eq!(rows[1].caption, "Nested scene");
    assert_eq!(rows[1].kind, RowKind::Scene);
}

#[test]
fn captions_say_what_each_kind_is_set_to() {
    let target = Some(CaptureTarget {
        key: "hwnd:1".into(),
        label: "Browser".into(),
    });
    assert_eq!(
        source_caption(&SourceKindTag::Display.default_kind()),
        "Display · not chosen"
    );
    assert_eq!(
        source_caption(&SourceKind::Window {
            target,
            cursor: true
        }),
        "Window · Browser"
    );
    assert_eq!(
        source_caption(&SourceKind::Image {
            file: Some(r"C:\art\logo.png".into())
        }),
        "Image · logo.png"
    );
    assert_eq!(
        source_caption(&SourceKind::Image {
            file: Some("/home/me/art/".into())
        }),
        "Image · art"
    );
    assert_eq!(
        source_caption(&SourceKindTag::Image.default_kind()),
        "Image · not chosen"
    );
    let slideshow = |slides| {
        source_caption(&SourceKind::Slideshow(
            openrecord_domain::source::Slideshow {
                slides,
                ..Default::default()
            },
        ))
    };
    assert_eq!(
        source_caption(&SourceKindTag::Slideshow.default_kind()),
        "Slideshow · not chosen"
    );
    assert_eq!(
        slideshow(openrecord_domain::source::Slides::Files(vec![
            "a.png".into()
        ])),
        "Slideshow · 1 image"
    );
    assert_eq!(
        slideshow(openrecord_domain::source::Slides::Files(vec![
            "a.png".into(),
            "b.png".into()
        ])),
        "Slideshow · 2 images"
    );
    assert_eq!(
        slideshow(openrecord_domain::source::Slides::Folder(
            r"C:\Pictures\Trip".into()
        )),
        "Slideshow · Trip"
    );
    assert_eq!(
        source_caption(&SourceKind::Color {
            rgba: 0,
            size: Size::new(640, 360)
        }),
        "Color · 640×360"
    );
    assert_eq!(
        source_caption(&SourceKind::Text {
            text: "  Live now\nsecond line".into(),
            size_px: 64,
            rgba: 0,
            align: TextAlign::Left,
            outline: None,
        }),
        "Text · Live now"
    );
    assert_eq!(
        source_caption(&SourceKind::Text {
            text: String::new(),
            size_px: 64,
            rgba: 0,
            align: TextAlign::Left,
            outline: None,
        }),
        "Text · empty"
    );
}

#[test]
fn selection_picks_toggles_extends_and_forgets_removed_items() {
    let id = SceneItemId::from_raw;
    let order = [id(5), id(4), id(3), id(2)];
    let mut selection = Selection::default();
    selection.select_only(id(4));
    selection.toggle(id(2));
    assert_eq!(selection.items(), [id(4), id(2)]);
    selection.toggle(id(4));
    assert_eq!(selection.items(), [id(2)]);
    assert_eq!(selection.cursor(), Some(id(4)));

    selection.select_only(id(4));
    selection.extend_to(id(2), &order);
    assert_eq!(selection.items(), [id(4), id(3), id(2)]);
    assert_eq!(selection.cursor(), Some(id(2)));
    // The range is measured from the last row picked without Shift.
    selection.extend_to(id(5), &order);
    assert_eq!(selection.items(), [id(5), id(4)]);
    assert_eq!(selection.cursor(), Some(id(5)));

    // Without a cursor, Shift click selects one row.
    let mut fresh = Selection::default();
    fresh.extend_to(id(3), &order);
    assert_eq!(fresh.items(), [id(3)]);

    let (service, scene, items) = scene_with(&["A", "B"]);
    let mut selection = Selection::default();
    selection.select_only(items[0]);
    selection.toggle(items[1]);
    service.remove_items(scene, &items[1..]).unwrap();
    assert!(selection.prune(Some(&scene_of(&service, scene))));
    assert_eq!(selection.items(), &items[..1]);
    assert_eq!(selection.cursor(), Some(items[0]));
    assert!(!selection.prune(Some(&scene_of(&service, scene))));
    assert!(selection.prune(None));
    assert_eq!(selection.items(), []);
}

#[test]
fn list_keys_step_and_jump_and_stop_at_the_ends() {
    let order = [10, 20, 30];
    assert_eq!(step(&order, Some(20), "up"), Some(10));
    assert_eq!(step(&order, Some(10), "up"), Some(10));
    assert_eq!(step(&order, Some(20), "down"), Some(30));
    assert_eq!(step(&order, Some(30), "down"), Some(30));
    assert_eq!(step(&order, Some(20), "home"), Some(10));
    assert_eq!(step(&order, Some(20), "end"), Some(30));
    assert_eq!(step(&order, None, "down"), Some(10));
    assert_eq!(step(&order, None, "up"), Some(30));
    assert_eq!(step(&order, Some(20), "left"), None);
    assert_eq!(step::<i32>(&[], None, "down"), None);
}

#[test]
fn a_dropped_scene_takes_the_place_of_the_row_it_lands_on() {
    let service = SceneService::in_memory();
    let ids: Vec<SceneId> = ["A", "B", "C"]
        .iter()
        .map(|name| service.add_scene(Some(name)).unwrap())
        .collect();
    let names = |service: &SceneService| {
        scene_rows(&service.snapshot(), None)
            .into_iter()
            .map(|row| row.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(scene_drop_index(0, 0, 3), None);
    assert_eq!(scene_drop_index(0, 3, 3), None);
    let to = scene_drop_index(0, 2, 3).unwrap();
    service.move_scene(ids[0], to, None).unwrap();
    assert_eq!(names(&service), ["B", "C", "A"]);
    let to = scene_drop_index(2, 0, 3).unwrap();
    service.move_scene(ids[0], to, None).unwrap();
    assert_eq!(names(&service), ["A", "B", "C"]);

    assert_eq!(scene_step_index(0, 3, true), None);
    assert_eq!(scene_step_index(2, 3, false), None);
    service
        .move_scene(ids[1], scene_step_index(1, 3, true).unwrap(), None)
        .unwrap();
    assert_eq!(names(&service), ["B", "A", "C"]);
    service
        .move_scene(ids[1], scene_step_index(0, 3, false).unwrap(), None)
        .unwrap();
    assert_eq!(names(&service), ["A", "B", "C"]);
}

#[test]
fn a_dropped_item_takes_the_place_of_the_row_it_lands_on_in_its_list() {
    let (service, scene, items) = scene_with(&["A", "B", "C", "D"]);
    assert_eq!(shown(&service, scene), ["D", "C", "B", "A"]);
    // Down the list: B lands on A's row, A moves up one.
    drop_on(&service, scene, items[1], items[0]);
    assert_eq!(shown(&service, scene), ["D", "C", "A", "B"]);
    // Up the list: B lands on D's row, D moves down one.
    drop_on(&service, scene, items[1], items[3]);
    assert_eq!(shown(&service, scene), ["B", "D", "C", "A"]);
    let main = scene_of(&service, scene);
    assert_eq!(item_drop(&main, items[2], items[2]), None);
}

#[test]
fn dropping_on_a_group_or_a_member_moves_into_the_group() {
    let (service, scene, items) = scene_with(&["A", "B", "C", "D"]);
    let group = service.group_items(scene, &items[..2]).unwrap();
    assert_eq!(shown(&service, scene), ["D", "C", "Group", "  B", "  A"]);
    // On the group's row: in front of its members.
    drop_on(&service, scene, items[3], group);
    assert_eq!(shown(&service, scene), ["C", "Group", "  D", "  B", "  A"]);
    // On a member's row: into the group, at that member's place.
    drop_on(&service, scene, items[2], items[0]);
    assert_eq!(
        shown(&service, scene),
        ["Group", "  D", "  B", "  C", "  A"]
    );
    // A member on its own group's row goes to the front of the group.
    drop_on(&service, scene, items[0], group);
    assert_eq!(
        shown(&service, scene),
        ["Group", "  A", "  D", "  B", "  C"]
    );
}

#[test]
fn dropping_a_member_on_a_root_row_takes_it_out_of_the_group() {
    let (service, scene, items) = scene_with(&["A", "B", "C"]);
    let group = service.group_items(scene, &items[..2]).unwrap();
    assert_eq!(shown(&service, scene), ["C", "Group", "  B", "  A"]);
    drop_on(&service, scene, items[1], items[2]);
    assert_eq!(shown(&service, scene), ["B", "C", "Group", "  A"]);
    // The only member is already at the front of its group.
    assert_eq!(item_drop(&scene_of(&service, scene), items[0], group), None);
}

#[test]
fn a_group_never_lands_in_a_group() {
    let (service, scene, items) = scene_with(&["A", "B", "C", "D"]);
    let first = service.group_items(scene, &items[..2]).unwrap();
    let second = service.group_items(scene, &items[2..]).unwrap();
    assert_eq!(
        shown(&service, scene),
        ["Group 2", "  D", "  C", "Group", "  B", "  A"]
    );
    let main = scene_of(&service, scene);
    assert_eq!(item_drop(&main, second, items[0]), None);
    assert!(!can_drop_item(true, true));
    assert!(can_drop_item(true, false));
    assert!(can_drop_item(false, true));
    // A group on another group's row swaps places at the root.
    drop_on(&service, scene, second, first);
    assert_eq!(
        shown(&service, scene),
        ["Group", "  B", "  A", "Group 2", "  D", "  C"]
    );
}

#[test]
fn alt_arrows_move_one_row_within_the_list() {
    let (service, scene, items) = scene_with(&["A", "B", "C"]);
    let main = scene_of(&service, scene);
    assert_eq!(item_step(&main, items[2], true), None);
    assert_eq!(item_step(&main, items[0], false), None);
    let to = item_step(&main, items[0], true).unwrap();
    service.move_item(scene, items[0], to, None).unwrap();
    assert_eq!(shown(&service, scene), ["C", "A", "B"]);
    let main = scene_of(&service, scene);
    let to = item_step(&main, items[2], false).unwrap();
    service.move_item(scene, items[2], to, None).unwrap();
    assert_eq!(shown(&service, scene), ["A", "C", "B"]);

    let group = service.group_items(scene, &items[1..]).unwrap();
    assert_eq!(shown(&service, scene), ["A", "Group", "  C", "  B"]);
    let main = scene_of(&service, scene);
    assert_eq!(item_step(&main, items[2], true), None);
    let to = item_step(&main, items[1], true).unwrap();
    assert_eq!(to.group, Some(group));
    service.move_item(scene, items[1], to, None).unwrap();
    assert_eq!(shown(&service, scene), ["A", "Group", "  B", "  C"]);
}

#[test]
fn grouping_needs_root_items_and_ungrouping_one_group() {
    let (service, scene, items) = scene_with(&["A", "B", "C"]);
    let main = scene_of(&service, scene);
    assert!(!can_group(&main, &[]));
    assert!(can_group(&main, &items[..2]));
    let group = service.group_items(scene, &items[..2]).unwrap();
    let main = scene_of(&service, scene);
    assert!(!can_group(&main, &[items[0]]), "a member");
    assert!(!can_group(&main, &[group]), "a group");
    assert!(can_group(&main, &[items[2]]));
    assert_eq!(group_to_ungroup(&main, &[group]), Some(group));
    assert_eq!(group_to_ungroup(&main, &[group, items[2]]), None);
    assert_eq!(group_to_ungroup(&main, &[items[2]]), None);
}

#[test]
fn nest_choices_skip_the_host_and_block_cycles() {
    let service = SceneService::in_memory();
    let overlay = service.add_scene(Some("Overlay")).unwrap();
    let main = service.add_scene(Some("Main")).unwrap();
    let other = service.add_scene(Some("Other")).unwrap();
    service.add_nested_scene(main, overlay).unwrap();
    let choices = nest_choices(&service.snapshot(), overlay);
    assert_eq!(
        choices,
        [
            NestChoice {
                scene: main,
                name: "Main".into(),
                blocked: Some("Contains this scene"),
            },
            NestChoice {
                scene: other,
                name: "Other".into(),
                blocked: None,
            },
        ]
    );
    assert!(nest_choices(&service.snapshot(), main)
        .iter()
        .all(|choice| choice.blocked.is_none()));
}

#[test]
fn removal_questions_name_what_goes() {
    assert_eq!(
        scene_removal_question("Intro", 0),
        "Remove “Intro”? You can undo."
    );
    assert_eq!(
        scene_removal_question("Overlay", 2),
        "Remove “Overlay”? Also removed from 2 other scenes. You can undo."
    );
    assert!(scene_removal_question("Overlay", 1).contains("1 other scene."));
    let (service, scene, items) = scene_with(&["A", "B", "C"]);
    let main = scene_of(&service, scene);
    let question = |ids: &[SceneItemId]| item_removal_question(&service.snapshot(), &main, ids);
    assert!(question(&items[..1]).starts_with("Remove “A”? Sources"));
    assert!(question(&items[..2]).starts_with("Remove 2 items?"));
    let group = service.group_items(scene, &items[..2]).unwrap();
    let main = scene_of(&service, scene);
    let question = |ids: &[SceneItemId]| item_removal_question(&service.snapshot(), &main, ids);
    assert!(question(&[group]).starts_with("Remove “Group” and the 2 items in it?"));
    assert!(question(&[group, items[0]]).starts_with("Remove 2 items and 1 grouped item?"));
    assert!(question(&[group, items[2]]).starts_with("Remove 2 items and 2 grouped items?"));
}

#[test]
fn refusals_read_as_sentences() {
    assert_eq!(
        describe(&SceneError::DuplicateSceneName),
        "Another scene has this name."
    );
    assert_eq!(
        describe(&SceneError::InvalidName(NameProblem::Empty)),
        "Enter a name."
    );
    assert_eq!(
        describe(&SceneError::IndexOutOfRange),
        "The position is outside the list."
    );
}

#[test]
fn the_removal_question_follows_the_members_of_a_removed_group() {
    let (service, scene, items) = scene_with(&["A", "B", "C"]);
    let group = service.group_items(scene, &items[..2]).unwrap();
    let snapshot = service.snapshot();
    let main = snapshot.scene(scene).unwrap();
    let open = source_rows(&snapshot, main, &HashSet::new(), &Selection::default());
    // Front first: C, then the group with B and A.
    assert_eq!(removal_question_after(&open, &[group]), Some(items[0]));
    assert_eq!(removal_question_after(&open, &[items[2]]), Some(items[2]));
    assert_eq!(removal_question_after(&open, &[items[1]]), Some(items[1]));
    let collapsed = source_rows(
        &snapshot,
        main,
        &HashSet::from([group]),
        &Selection::default(),
    );
    assert_eq!(removal_question_after(&collapsed, &[group]), Some(group));
    assert_eq!(removal_question_after(&open, &[]), None);
}

/// A repository whose saves fail until told otherwise.
#[derive(Default)]
struct FailingRepository {
    fail: std::sync::atomic::AtomicBool,
}

impl SceneCollectionRepository for FailingRepository {
    fn load(&self) -> Result<Option<SceneDocument>, ApplicationError> {
        Ok(None)
    }

    fn save(&self, _: &SceneDocument) -> Result<(), ApplicationError> {
        if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
            Err(ApplicationError::Adapter("the disk is full".into()))
        } else {
            Ok(())
        }
    }
}

#[test]
fn a_change_after_a_failed_save_schedules_another_save() {
    use crate::services::ScenePersistence::{Memory, Saved};
    let repository = Arc::new(FailingRepository::default());
    let service = SceneService::new(repository.clone()).unwrap();
    assert!(!save_due(false, Saved, &service.save_state()));

    service.add_scene(Some("Main")).unwrap();
    assert!(save_due(true, Saved, &service.save_state()));
    assert!(!save_due(true, Memory, &service.save_state()));

    repository
        .fail
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(service.flush().is_err());
    // The next change keeps the state `Failed`, and must still be saved.
    service.add_scene(Some("Intro")).unwrap();
    let failed = service.save_state();
    assert!(matches!(failed, SaveState::Failed(_)), "{failed:?}");
    assert!(save_due(true, Saved, &failed));
    // Nothing changed: no save, even after a failure.
    assert!(!save_due(false, Saved, &failed));

    repository
        .fail
        .store(false, std::sync::atomic::Ordering::SeqCst);
    service.flush().unwrap();
    assert!(!save_due(true, Saved, &service.save_state()));
}

#[test]
fn captions_questions_and_refusals_speak_french() {
    let app = gpui::TestAppContext::single();
    let speak = |language| {
        app.update(|cx| {
            crate::locale::choose(crate::locale::LanguageChoice::Fixed(language), cx);
        });
    };
    let (service, main, items) = scene_with(&["Logo", "Titre"]);
    let snapshot = service.snapshot();
    let scene = scene_of(&service, main);
    speak(Language::French);
    let caption = source_caption(&SourceKindTag::Display.default_kind());
    let slides = source_caption(&SourceKindTag::Slideshow.default_kind());
    let scene_question = scene_removal_question("Intro", 2);
    let one = item_removal_question(&snapshot, &scene, &items[..1]);
    let both = item_removal_question(&snapshot, &scene, &items);
    let refusal = describe(&SceneError::InvalidName(NameProblem::Empty));
    speak(Language::English);
    assert_eq!(caption, "Écran · non choisi");
    assert_eq!(slides, "Diaporama · non choisi");
    assert_eq!(
        scene_question,
        "Supprimer «\u{a0}Intro\u{a0}»\u{a0}? Elle sera aussi retirée de 2\u{a0}autres scènes. \
         Vous pourrez annuler."
    );
    assert!(
        one.starts_with("Supprimer «\u{a0}Logo\u{a0}»\u{a0}? Les sources"),
        "{one}"
    );
    assert!(
        both.starts_with("Supprimer 2\u{a0}éléments\u{a0}? "),
        "{both}"
    );
    assert_eq!(refusal, "Saisissez un nom.");
    assert_eq!(
        describe_in(&SceneError::Cycle, Language::French),
        "Une scène ne peut pas se contenir elle-même."
    );
    assert_eq!(
        describe(&SceneError::Cycle),
        "A scene cannot contain itself.",
        "the thread speaks English again"
    );
}
