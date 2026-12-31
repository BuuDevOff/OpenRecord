//! The two source lists, PC and Mobile (ADR-0419): their buttons, their
//! captions, and an edit of one that leaves the other as it is, in GPUI's
//! test window (ADR-0040) over the sample scenes kept in memory, nothing
//! on screen.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    px, size, Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext, Window,
};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::services::scene::SceneService;
use openrecord_application::services::studio::StudioService;
use openrecord_domain::canvas::{CanvasSet, CanvasSetup};
use openrecord_domain::ids::{SceneId, SceneItemId};
use openrecord_domain::scene::{BoundsFit, Crop, ItemContent, Transform, Vec2};
use openrecord_domain::source::{ChatWidget, PortraitPlace, SourceKind, SourceKindTag};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::menus::{Arrangement, Command, MenuAnchor, MenuKind, MenuLine};
use super::{demo, ItemShortcut, RenameTarget, ScenesRail};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::selection::ItemOn;
use crate::views::production::ProductionView;

const PC: StudioCanvas = StudioCanvas::Pc;
const MOBILE: StudioCanvas = StudioCanvas::Mobile;
const FRAME: Duration = Duration::from_micros(16_667);

/// "Main camera", the active sample scene, its Brand group and its camera,
/// which is not in a group; and another scene.
const SCENE: SceneId = SceneId::from_raw(20);
const OTHER: SceneId = SceneId::from_raw(10);
const BRAND: SceneItemId = SceneItemId::from_raw(23);
const CAMERA: SceneItemId = SceneItemId::from_raw(21);

struct Opened {
    cx: VisualTestContext,
    rail: Entity<ScenesRail>,
    service: Arc<SceneService>,
    studio: Arc<StudioService>,
}

fn open() -> Opened {
    open_with(CanvasSetup::Dual, 1440.0, 900.0)
}

fn open_with(setup: CanvasSetup, width: f32, height: f32) -> Opened {
    let repository = Arc::new(InMemorySceneRepository::with(demo::sample()));
    let service = Arc::new(SceneService::new(repository).expect("the sample scenes load"));
    let studio = Arc::new(StudioService::new(Arc::clone(&service)));
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    services.studio.service = Some(Arc::clone(&studio));
    let mut set = CanvasSet::standard();
    set.apply_setup(setup).unwrap();
    services.preferences.save_canvas_set(Some(&set)).unwrap();
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(width), px(height)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    let mut opened = Opened {
        cx,
        rail,
        service,
        studio,
    };
    opened.frames(4);
    opened
}

impl Opened {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.cx.executor().advance_clock(FRAME);
            self.cx.run_until_parked();
            self.cx.update(Window::simulate_next_frame);
            self.cx.run_until_parked();
        }
    }

    fn run(&mut self, command: Command) {
        self.rail.update_in(&mut self.cx, |rail, window, cx| {
            rail.run_command(command, window, cx);
        });
        self.frames(2);
    }

    fn select(&mut self, item: ItemOn) {
        self.rail
            .update(&mut self.cx, |rail, cx| rail.select_from_canvas(item, cx));
        self.frames(1);
    }

    fn bounds(&mut self, selector: &'static str) -> Option<Bounds<Pixels>> {
        self.cx.debug_bounds(selector)
    }

    fn click(&mut self, selector: &'static str) {
        let bounds = self
            .bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not drawn"));
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.frames(2);
    }

    fn menu_kind(&self) -> Option<MenuKind> {
        self.rail
            .read_with(&self.cx, |rail, _| rail.menu.as_ref().map(|open| open.kind))
    }

    /// The text of every line of the menu `kind`.
    fn lines(&self, kind: MenuKind) -> Vec<String> {
        self.rail.read_with(&self.cx, |rail, _| {
            rail.menu_lines(kind)
                .into_iter()
                .filter_map(|line| match line {
                    MenuLine::Entry(entry) => Some(entry.label),
                    MenuLine::Caption(text) => Some(text),
                    MenuLine::Section(title) => Some(format!("# {title}")),
                    MenuLine::Separator => None,
                })
                .collect()
        })
    }

    /// The items of `canvas`, back to front, groups' members left out.
    fn items(&self, canvas: StudioCanvas) -> Vec<SceneItemId> {
        let snapshot = self.service.snapshot();
        let scene = snapshot.scene(SCENE).unwrap();
        scene.items_on(canvas).iter().map(|item| item.id).collect()
    }

    fn found(&self, on: ItemOn) -> openrecord_domain::scene::SceneItem {
        let snapshot = self.service.snapshot();
        let items = snapshot.scene(SCENE).unwrap().items_on(on.canvas);
        openrecord_domain::scene::find(items, on.id)
            .expect("the item is on that canvas")
            .clone()
    }

    fn follows(&self) -> bool {
        let snapshot = self.service.snapshot();
        !snapshot.scene(SCENE).unwrap().has_own_mobile_items()
    }

    fn selected(&self, canvas: StudioCanvas) -> Vec<SceneItemId> {
        self.rail
            .read_with(&self.cx, |rail, _| rail.selected_on(canvas).to_vec())
    }

    /// The caption under `item`.
    fn place(&self, item: ItemOn) -> Option<&'static str> {
        self.rail.read_with(&self.cx, |rail, _| {
            let rows = rail.rows_on(item.canvas).unwrap();
            let row = rows.iter().find(|row| row.item == item.id).unwrap();
            rail.places(row)
        })
    }

    /// The Mobile item that shows what `pc`, an item of the PC list, shows.
    fn on_mobile(&self, pc: SceneItemId) -> ItemOn {
        let content = self.found(ItemOn::pc(pc)).content;
        let snapshot = self.service.snapshot();
        let items = snapshot.scene(SCENE).unwrap().items_on(MOBILE);
        let id = openrecord_domain::scene::walk(items)
            .find(|item| item.content == content)
            .expect("the Mobile canvas shows it")
            .id;
        ItemOn::new(MOBILE, id)
    }
}

#[test]
fn each_button_opens_a_menu_that_adds_to_its_canvases() {
    for (selector, target, pc, mobile) in [
        ("scene-rail-add-source", CanvasTarget::Both, 1, 1),
        ("scene-rail-add-to-pc", CanvasTarget::One(PC), 1, 0),
        ("scene-rail-add-to-mobile", CanvasTarget::One(MOBILE), 0, 1),
    ] {
        let mut o = open();
        let before = [o.items(PC).len(), o.items(MOBILE).len()];
        o.click(selector);
        assert_eq!(
            o.menu_kind(),
            Some(MenuKind::AddSource(target)),
            "{selector}"
        );
        o.run(Command::AddSource(target, SourceKindTag::Color));
        let after = [o.items(PC).len(), o.items(MOBILE).len()];
        assert_eq!(after, [before[0] + pc, before[1] + mobile], "{selector}");
        let canvas = if pc == 1 { PC } else { MOBILE };
        assert_eq!(o.selected(canvas).len(), 1, "{selector}");
        assert_eq!(o.selected(canvas.other()).len(), 0, "{selector}");
    }
}

#[test]
fn the_caption_says_which_canvases_show_a_source() {
    let mut o = open();
    assert_eq!(o.place(ItemOn::pc(CAMERA)), Some("PC and Mobile"));
    assert_eq!(
        o.place(ItemOn::new(MOBILE, CAMERA)),
        Some("PC and Mobile"),
        "while the Mobile canvas follows"
    );
    for (canvas, words) in [(PC, "PC only"), (MOBILE, "Mobile only")] {
        o.run(Command::AddSource(
            CanvasTarget::One(canvas),
            SourceKindTag::Color,
        ));
        let added = o.selected(canvas)[0];
        assert_eq!(o.place(ItemOn::new(canvas, added)), Some(words));
    }
    let camera = o.on_mobile(CAMERA);
    assert_eq!(o.place(camera), Some("PC and Mobile"));
}

#[test]
fn the_eye_the_lock_and_the_order_of_a_list_are_its_own() {
    // High enough for every row of both lists.
    let mut o = open_with(CanvasSetup::Dual, 1440.0, 1800.0);
    o.run(Command::AddSource(
        CanvasTarget::One(MOBILE),
        SourceKindTag::Color,
    ));
    assert!(!o.follows());
    let camera = o.on_mobile(CAMERA);
    let pc_order = o.items(PC);

    let raw = camera.id.get();
    let eye: &'static str = Box::leak(format!("mobile-source-eye-{raw}").into_boxed_str());
    let lock: &'static str = Box::leak(format!("mobile-source-lock-{raw}").into_boxed_str());
    o.click(eye);
    assert!(!o.found(camera).visible);
    assert!(o.found(ItemOn::pc(CAMERA)).visible);
    o.click(lock);
    assert!(o.found(camera).locked);
    assert!(!o.found(ItemOn::pc(CAMERA)).locked);

    let before = o.items(MOBILE);
    o.run(Command::MoveItem(camera, true));
    assert_ne!(o.items(MOBILE), before);
    assert_eq!(o.items(PC), pc_order);

    // Dropped on the front-most row, it goes there, in its list alone.
    let front = *o.items(MOBILE).last().unwrap();
    o.rail.update(&mut o.cx, |rail, cx| {
        rail.drop_item(camera, front, cx);
    });
    assert_eq!(o.items(MOBILE).last(), Some(&camera.id));
    assert_eq!(o.items(PC), pc_order);
}

#[test]
fn an_item_is_put_on_the_other_canvas_and_kept_on_one() {
    let mut o = open();
    o.run(Command::AddSource(
        CanvasTarget::One(PC),
        SourceKindTag::Color,
    ));
    let added = ItemOn::pc(o.selected(PC)[0]);
    let menu = o.lines(MenuKind::Item(added));
    assert!(menu.contains(&"Put on Mobile too".to_owned()), "{menu:?}");
    assert!(menu.contains(&"Remove from PC…".to_owned()), "{menu:?}");

    o.run(Command::PutOnOther(added));
    assert_eq!(o.place(added), Some("PC and Mobile"));
    let menu = o.lines(MenuKind::Item(added));
    assert!(menu.contains(&"Keep on PC only".to_owned()), "{menu:?}");

    o.run(Command::KeepHereOnly(added));
    assert_eq!(o.place(added), Some("PC only"));
    assert!(o.items(PC).contains(&added.id));
}

#[test]
fn the_menu_of_one_canvas_offers_first_what_only_the_other_shows() {
    let mut o = open();
    let mobile = MenuKind::AddSource(CanvasTarget::One(MOBILE));
    let already = "# Already on PC".to_owned();
    assert!(!o.lines(mobile).contains(&already), "nothing yet");
    o.run(Command::AddSource(
        CanvasTarget::One(PC),
        SourceKindTag::Color,
    ));
    let added = o.selected(PC)[0];
    let lines = o.lines(mobile);
    assert_eq!(lines[0], "Add on Mobile only");
    assert_eq!(lines[1], already);
    assert_eq!(lines[3], "# Source", "that source alone: {lines:?}");

    o.run(Command::PutHere(MOBILE, added));
    assert!(!o.lines(mobile).contains(&already));
    assert_eq!(o.selected(MOBILE).len(), 1);
    assert_eq!(o.place(ItemOn::pc(added)), Some("PC and Mobile"));
}

#[test]
fn removing_from_a_list_asks_and_leaves_the_other_alone() {
    let mut o = open();
    let pc = o.items(PC);
    let camera = ItemOn::new(MOBILE, CAMERA);
    o.select(camera);
    o.run(Command::RemoveItems);
    let question = o
        .rail
        .read_with(&o.cx, |rail, _| rail.items_question(MOBILE, &[CAMERA]));
    assert!(
        question.ends_with("This only changes Mobile."),
        "{question}"
    );
    o.rail.update(&mut o.cx, ScenesRail::confirm_removal);
    o.frames(1);
    assert_eq!(o.items(PC), pc);
    assert!(!o.follows());
    assert_eq!(o.items(MOBILE).len(), pc.len() - 1);
    assert_eq!(o.place(ItemOn::pc(CAMERA)), Some("PC only"));
}

#[test]
fn the_first_mobile_change_takes_the_selection_to_the_new_items() {
    let mut o = open();
    let camera = ItemOn::new(MOBILE, CAMERA);
    o.select(camera);
    // Both lists show that identifier; only one of them has it selected.
    assert_eq!(o.selected(MOBILE), [CAMERA]);
    assert_eq!(o.selected(PC).len(), 0);
    o.rail.read_with(&o.cx, |rail, _| {
        let drawn = |canvas| {
            let rows = rail.rows_on(canvas).unwrap();
            rows.iter().filter(|row| row.selected).count()
        };
        assert_eq!([drawn(PC), drawn(MOBILE)], [0, 1]);
    });
    o.rail.update(&mut o.cx, |rail, cx| {
        rail.collapsed.insert(ItemOn::new(MOBILE, BRAND));
        rail.open_menu(
            MenuKind::Item(camera),
            MenuAnchor::Element,
            rail.focus.mobile_sources.clone(),
            cx,
        );
    });

    // Something else, the stage or a shortcut, makes the list.
    let moved = Transform {
        position: Vec2::new(12.0, 34.0),
        ..Transform::IDENTITY
    };
    o.service
        .set_item_transforms_on(SCENE, MOBILE, &[(CAMERA, moved)], None)
        .unwrap();
    o.frames(2);
    assert!(!o.follows());
    let copy = o.on_mobile(CAMERA);
    assert_ne!(copy.id, CAMERA);
    assert_eq!(o.selected(MOBILE), [copy.id]);
    assert_eq!(o.menu_kind(), Some(MenuKind::Item(copy)));
    o.rail.read_with(&o.cx, |rail, _| {
        assert_eq!(rail.collapsed.len(), 1);
        assert!(rail
            .collapsed
            .iter()
            .all(|group| group.canvas == MOBILE && group.id != BRAND));
    });

    // Undone, they have the PC identifiers again, on the Mobile canvas.
    o.service.undo().unwrap();
    o.frames(2);
    assert!(o.follows());
    assert_eq!(o.selected(MOBILE), [CAMERA]);
    assert_eq!(o.selected(PC).len(), 0);
    assert_eq!(o.menu_kind(), Some(MenuKind::Item(camera)));
    o.rail.read_with(&o.cx, |rail, _| {
        assert_eq!(rail.collapsed.len(), 1);
        assert!(rail.collapsed.contains(&ItemOn::new(MOBILE, BRAND)));
    });
}

#[test]
fn fit_and_fill_use_the_canvas_of_the_item() {
    let mut o = open();
    let before = o.found(ItemOn::pc(CAMERA)).transform;
    o.run(Command::Arrange(
        ItemOn::new(MOBILE, CAMERA),
        Arrangement::Fill,
    ));
    assert_eq!(o.found(ItemOn::pc(CAMERA)).transform, before);
    let camera = o.on_mobile(CAMERA);
    let bounds = o.found(camera).transform.bounds.expect("it fills a box");
    assert_eq!(bounds.fit, BoundsFit::Cover);
    assert_eq!((bounds.size.x, bounds.size.y), (1080.0, 1920.0));

    o.rail.update(&mut o.cx, |rail, cx| {
        rail.run_item_shortcut(camera, ItemShortcut::Fit, cx);
    });
    let bounds = o.found(camera).transform.bounds.unwrap();
    assert_eq!(bounds.fit, BoundsFit::Contain);
    assert_eq!((bounds.size.x, bounds.size.y), (1080.0, 1920.0));
    assert_eq!(o.found(ItemOn::pc(CAMERA)).transform, before);
}

#[test]
fn what_is_copied_is_pasted_on_the_canvas_whose_menu_is_used() {
    let mut o = open();
    let pc = o.items(PC).len();
    o.run(Command::CopyItems(ItemOn::pc(CAMERA)));
    o.run(Command::PasteItems(SCENE, MOBILE));
    assert_eq!(o.items(PC).len(), pc);
    assert_eq!(o.items(MOBILE).len(), pc + 1);
    assert_eq!(o.selected(MOBILE).len(), 1);
}

#[test]
fn studio_mode_lists_what_the_mobile_canvas_prepares() {
    let mut o = open();
    assert!(o.studio.enter());
    o.studio
        .set_preview(CanvasTarget::One(MOBILE), OTHER)
        .unwrap();
    o.frames(2);
    let shown = o.rail.read_with(&o.cx, |rail, _| {
        [rail.scene_id_on(PC), rail.scene_id_on(MOBILE)]
    });
    assert_eq!(shown, [Some(SCENE), Some(OTHER)]);
    assert!(o.studio.leave());
    o.frames(2);
    let shown = o.rail.read_with(&o.cx, |rail, _| rail.scene_id_on(MOBILE));
    assert_eq!(shown, Some(SCENE));
}

#[test]
fn without_a_mobile_canvas_there_is_one_list_and_one_button() {
    let mut o = open_with(CanvasSetup::PcOnly, 1440.0, 900.0);
    assert!(o
        .bounds("source-tree")
        .is_none_or(|b| b.size.width > px(0.0)));
    assert!(o.bounds("sources-of-pc").is_none());
    assert!(o.bounds("sources-of-mobile").is_none());
    assert!(o.bounds("scene-rail-add-to-pc").is_none());
    assert!(o.bounds("mobile-source-row-21").is_none());
    assert!(o.bounds("source-row-21").is_some());
    assert_eq!(o.place(ItemOn::pc(CAMERA)), None);
    let menu = o.lines(MenuKind::Item(ItemOn::pc(CAMERA)));
    assert!(menu.contains(&"Remove…".to_owned()), "{menu:?}");
    assert!(!menu.iter().any(|line| line.contains("Mobile")), "{menu:?}");

    // Nothing done there gives the scene a Mobile list.
    o.click("scene-rail-add-source");
    o.run(Command::AddSource(CanvasTarget::Both, SourceKindTag::Color));
    o.run(Command::NestScene(CanvasTarget::Both, OTHER));
    o.run(Command::CopyItems(ItemOn::pc(CAMERA)));
    o.run(Command::PasteItems(SCENE, PC));
    o.select(ItemOn::pc(CAMERA));
    o.run(Command::RemoveItems);
    o.rail.update(&mut o.cx, ScenesRail::confirm_removal);
    o.frames(1);
    assert!(!o.items(PC).contains(&CAMERA));
    assert!(o.follows());
}

#[test]
fn the_keyboard_works_on_the_list_that_has_the_focus() {
    let mut o = open();
    o.run(Command::AddSource(
        CanvasTarget::One(MOBILE),
        SourceKindTag::Color,
    ));
    let added = o.selected(MOBILE)[0];
    let pc = o.items(PC);
    o.rail.update_in(&mut o.cx, |rail, window, cx| {
        window.focus(&rail.focus.mobile_sources, cx);
    });
    o.frames(1);
    o.cx.simulate_keystrokes("down");
    o.frames(1);
    let next = o.selected(MOBILE);
    assert_eq!(next.len(), 1);
    assert_ne!(next[0], added);
    assert_eq!(o.selected(PC).len(), 0);
    o.cx.simulate_keystrokes("alt-up");
    o.frames(1);
    assert_eq!(o.items(MOBILE).last(), Some(&next[0]));
    assert_eq!(o.items(PC), pc);
    o.cx.simulate_keystrokes("delete");
    o.frames(1);
    assert!(o.rail.read_with(&o.cx, |rail, _| rail.removal.is_some()));
}

#[test]
fn both_lists_have_room_and_the_more_button_opens_the_menu() {
    for (width, height) in [(926.0, 540.0), (1440.0, 900.0)] {
        let mut o = open_with(CanvasSetup::Dual, width, height);
        let panel = o.bounds("sources-panel").expect("the panel is drawn");
        let pc = o.bounds("sources-of-pc").expect("the PC list is drawn");
        let mobile = o.bounds("sources-of-mobile").expect("the Mobile one too");
        assert!(pc.bottom() <= mobile.top(), "{pc:?} over {mobile:?}");
        assert!(pc.left() >= panel.left() && pc.right() <= panel.right());
        assert!(pc.size.height >= px(80.0) && mobile.size.height >= px(80.0));
    }
    let mut o = open();
    o.click("source-more-23");
    assert_eq!(o.menu_kind(), Some(MenuKind::Item(ItemOn::pc(BRAND))));
    assert!(matches!(
        o.found(ItemOn::pc(BRAND)).content,
        ItemContent::Group(_)
    ));
}

#[test]
fn a_name_being_typed_goes_on_when_the_mobile_list_is_made() {
    let mut o = open();
    let camera = ItemOn::new(MOBILE, CAMERA);
    o.run(Command::RenameItem(camera));
    let target = |o: &Opened| {
        o.rail.read_with(&o.cx, |rail, _| {
            rail.rename.as_ref().map(|open| open.target)
        })
    };
    assert_eq!(target(&o), Some(RenameTarget::Item(SCENE, camera)));
    o.service.remove_items_on(SCENE, MOBILE, &[BRAND]).unwrap();
    o.frames(2);
    let copy = o.on_mobile(CAMERA);
    assert_ne!(copy, camera);
    assert_eq!(target(&o), Some(RenameTarget::Item(SCENE, copy)));
    o.service.undo().unwrap();
    o.frames(2);
    assert_eq!(target(&o), Some(RenameTarget::Item(SCENE, camera)));
}

/// What only the Mobile list had is let go when it is undone.
#[test]
fn an_undone_mobile_source_is_not_selected_any_more() {
    let mut o = open();
    o.run(Command::AddSource(
        CanvasTarget::One(MOBILE),
        SourceKindTag::Color,
    ));
    assert_eq!(o.selected(MOBILE).len(), 1);
    o.service.undo().unwrap();
    o.frames(2);
    assert!(o.follows());
    assert_eq!(o.selected(MOBILE).len(), 0);
    assert_eq!(o.selected(PC).len(), 0);
}

/// With the Mobile canvas turned off, its list is not drawn: nothing may
/// give it the focus.
#[test]
fn turning_the_mobile_canvas_off_brings_the_keyboard_to_the_pc_list() {
    let mut o = open();
    o.select(ItemOn::new(MOBILE, CAMERA));
    o.cx.update(|_, cx| {
        let mut set = CanvasSet::standard();
        set.apply_setup(CanvasSetup::PcOnly).unwrap();
        let services = cx.global::<UiServices>();
        services.preferences.save_canvas_set(Some(&set)).unwrap();
    });
    o.rail.update(&mut o.cx, ScenesRail::refresh_canvases);
    o.frames(2);
    assert!(o.bounds("mobile-source-row-21").is_none());
    o.rail.read_with(&o.cx, |rail, _| {
        assert_eq!(rail.selected_canvas(), PC);
        assert_eq!(rail.pane_focus(), rail.focus.sources);
        assert_eq!(rail.selected_on(PC).len(), 0);
    });
}

/// A chat stands at its portrait place on a Mobile canvas that follows,
/// without the crop it has on the PC one: Fit starts from that.
#[test]
fn fit_on_mobile_leaves_the_pc_crop_of_a_chat_behind() {
    let mut o = open();
    let widget = ChatWidget {
        portrait: Some(PortraitPlace::Bottom),
        ..ChatWidget::default()
    };
    let (_, chat) = o
        .service
        .add_source(SCENE, SourceKind::ChatWidget(widget), None)
        .unwrap();
    let cropped = Transform {
        crop: Crop {
            left: 40,
            ..Crop::default()
        },
        ..Transform::IDENTITY
    };
    o.service
        .set_item_transform(SCENE, chat, cropped, None)
        .unwrap();
    o.frames(2);
    o.run(Command::Arrange(
        ItemOn::new(MOBILE, chat),
        Arrangement::Fit,
    ));
    let copy = o.on_mobile(chat);
    assert_ne!(copy.id, chat);
    assert_eq!(o.found(copy).transform.crop, Crop::default());
    assert_eq!(o.found(ItemOn::pc(chat)).transform, cropped);
}

#[test]
fn the_eye_of_a_list_that_follows_makes_it_its_own() {
    let mut o = open_with(CanvasSetup::Dual, 1440.0, 1800.0);
    o.click("mobile-source-eye-21");
    assert!(!o.follows());
    assert!(o.found(ItemOn::pc(CAMERA)).visible);
    let camera = o.on_mobile(CAMERA);
    assert!(!o.found(camera).visible);
    o.service.undo().unwrap();
    o.frames(2);
    assert!(o.follows());
    assert!(o.found(ItemOn::new(MOBILE, CAMERA)).visible);
}

/// A source only the Mobile canvas shows is named, grouped, copied and
/// asked about like one of the PC canvas.
#[test]
fn a_mobile_only_source_is_renamed_grouped_and_copied() {
    let mut o = open();
    o.run(Command::AddSource(
        CanvasTarget::One(MOBILE),
        SourceKindTag::Color,
    ));
    let added = ItemOn::new(MOBILE, o.selected(MOBILE)[0]);
    let pc = o.items(PC);
    let count = o.items(MOBILE).len();

    o.run(Command::RenameItem(added));
    o.cx.simulate_keystrokes("secondary-a");
    o.cx.simulate_input("Backdrop");
    o.cx.simulate_keystrokes("enter");
    o.frames(2);
    let question = o
        .rail
        .read_with(&o.cx, |rail, _| rail.items_question(MOBILE, &[added.id]));
    assert!(question.contains("Backdrop"), "{question}");

    o.select(added);
    o.run(Command::Group);
    let group = ItemOn::new(MOBILE, o.selected(MOBILE)[0]);
    assert!(o.found(group).is_group());
    let menu = o.lines(MenuKind::Item(group));
    assert!(menu.contains(&"Ungroup".to_owned()), "{menu:?}");
    o.run(Command::Ungroup(group));
    assert_eq!(o.items(MOBILE).len(), count);

    let added = ItemOn::new(MOBILE, *o.items(MOBILE).last().unwrap());
    o.run(Command::CopyItems(added));
    o.run(Command::PasteItems(SCENE, MOBILE));
    assert_eq!(o.items(MOBILE).len(), count + 1);
    assert_eq!(o.items(PC), pc);
    o.run(Command::PasteItems(SCENE, PC));
    assert_eq!(o.items(PC).len(), pc.len() + 1);
}

#[test]
fn a_source_placed_again_is_told_apart_and_counted() {
    let mut o = open();
    let ItemContent::Source(camera) = o.found(ItemOn::pc(CAMERA)).content else {
        panic!("a source");
    };
    let sources = o.service.snapshot().sources().len();
    let count = |o: &Opened, item: ItemOn| {
        o.rail.read_with(&o.cx, |rail, _| {
            let rows = rail.rows_on(item.canvas).unwrap();
            let row = rows.iter().find(|row| row.item == item.id).unwrap();
            (row.instances, rail.row_description(row).to_string())
        })
    };
    let before = count(&o, ItemOn::pc(CAMERA)).0;

    // On the PC canvas alone, with nothing to choose: no menu opens.
    o.run(Command::PlaceSource(CanvasTarget::One(PC), camera));
    let second = ItemOn::pc(o.selected(PC)[0]);
    assert_ne!(second.id, CAMERA);
    assert_eq!(o.menu_kind(), None);
    assert_eq!(o.service.snapshot().sources().len(), sources);
    assert_eq!(o.place(second), Some("PC only"));
    assert_eq!(o.place(ItemOn::pc(CAMERA)), Some("PC and Mobile"));
    let (instances, said) = count(&o, second);
    assert_eq!(instances, before + 1);
    assert!(
        said.contains(&format!("used in {instances} places")),
        "{said}"
    );

    // The menu of the Mobile list offers that instance, not the other.
    o.run(Command::PutOnOther(second));
    assert_eq!(o.place(second), Some("PC and Mobile"));
    assert_eq!(count(&o, second).0, instances, "a pair is one place");
    let mobile = o.items(MOBILE).len();
    o.run(Command::KeepHereOnly(second));
    assert_eq!(o.items(MOBILE).len(), mobile - 1);
    assert_eq!(o.place(second), Some("PC only"));
    assert_eq!(o.place(ItemOn::pc(CAMERA)), Some("PC and Mobile"));

    // Removing it says what stays, and keeps the others.
    let question = o
        .rail
        .read_with(&o.cx, |rail, _| rail.items_question(PC, &[second.id]));
    assert!(question.contains("Its source stays in"), "{question}");
    o.select(second);
    o.run(Command::RemoveItems);
    o.rail.update(&mut o.cx, ScenesRail::confirm_removal);
    o.frames(1);
    assert!(o.service.snapshot().source(camera).is_some());
    assert_eq!(count(&o, ItemOn::pc(CAMERA)).0, before);
}

#[test]
fn without_a_mobile_canvas_a_source_placed_again_makes_no_list() {
    let mut o = open_with(CanvasSetup::PcOnly, 1440.0, 900.0);
    let ItemContent::Source(camera) = o.found(ItemOn::pc(CAMERA)).content else {
        panic!("a source");
    };
    let before = o.items(PC).len();
    o.run(Command::PlaceSource(CanvasTarget::Both, camera));
    assert_eq!(o.items(PC).len(), before + 1);
    assert_eq!(o.selected(PC).len(), 1);
    assert!(o.follows());
}
