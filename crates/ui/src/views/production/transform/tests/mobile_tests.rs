//! The editor on the items of the Mobile canvas (ADR-0419): its numbers are
//! in the pixels of that canvas, and its edits change that canvas alone.

use openrecord_domain::studio::StudioCanvas;

use super::*;

const MOBILE: StudioCanvas = StudioCanvas::Mobile;

impl Rig {
    fn select_mobile(&mut self, items: &[SceneItemId]) {
        let rail = self.view.read_with(&self.cx, |view, _| view.scenes.clone());
        rail.update(&mut self.cx, |rail, cx| {
            rail.clear_from_canvas(MOBILE, cx);
            for item in items {
                rail.toggle_from_canvas(ItemOn::new(MOBILE, *item), cx);
            }
        });
        let focus = self.view.read_with(&self.cx, |view, _| view.focus.clone());
        self.cx.update(|window, cx| window.focus(&focus, cx));
        frames(&mut self.cx, 2);
    }

    /// The items `canvas` shows.
    fn items(&self, canvas: StudioCanvas) -> Vec<SceneItem> {
        let snapshot = self.service.snapshot();
        let scene = snapshot.scene(SCENE).expect("the scene");
        scene.items_on(canvas).to_vec()
    }

    fn title(&mut self) -> String {
        let editor = self.editor();
        editor
            .read_with(&self.cx, |editor, _| editor.title())
            .expect("something is edited")
    }
}

#[test]
fn numbers_typed_go_to_the_mobile_canvas_alone() {
    let mut rig = open();
    let pc = rig.items(StudioCanvas::Pc);
    rig.select_mobile(&[FIRST]);
    rig.open_editor();
    assert_eq!(rig.title(), "Color, on Mobile");
    assert_eq!(rig.text(Field::X), "100");
    retype(&mut rig, "320");
    tap(&mut rig, "enter");
    assert_eq!(rig.items(MOBILE)[0].transform.position.x, 320.0);
    assert_eq!(rig.items(StudioCanvas::Pc), pc);
    assert_eq!(rig.service.undo_depth(), 1);
    assert_eq!(rig.text(Field::X), "320", "still on the item");

    // The next edit is of the list the first one made.
    tap(&mut rig, "up");
    assert_eq!(rig.items(MOBILE)[0].transform.position.x, 321.0);
    assert_eq!(rig.items(StudioCanvas::Pc), pc);
}

#[test]
fn a_held_arrow_that_makes_the_list_is_one_entry() {
    let mut rig = open();
    rig.select_mobile(&[FIRST]);
    rig.open_editor();
    hold(&mut rig, "up", 9);
    assert_eq!(rig.items(MOBILE)[0].transform.position.x, 110.0);
    assert_eq!(rig.position(FIRST), (100.0, 100.0));
    assert_eq!(rig.service.undo_depth(), 1);
    tap(&mut rig, UNDO_KEYS[0]);
    let snapshot = rig.service.snapshot();
    assert!(!snapshot
        .scene(SCENE)
        .is_some_and(Scene::has_own_mobile_items));
    frames(&mut rig.cx, 1);
    assert_eq!(rig.title(), "Color, on Mobile", "still edited");
    assert_eq!(rig.text(Field::X), "100");
}

#[test]
fn items_are_aligned_on_the_portrait_canvas() {
    let mut rig = open();
    rig.select_mobile(&[FIRST]);
    rig.open_editor();
    // Its right edge on that of the canvas: 1080 pixels wide.
    let editor = rig.editor();
    editor.update(&mut rig.cx, |editor, cx| {
        editor.press(super::super::Stop::Align(super::super::Align::Right), cx);
    });
    frames(&mut rig.cx, 1);
    assert_eq!(rig.items(MOBILE)[0].transform.position.x, 1080.0 - 400.0);
    assert_eq!(rig.position(FIRST), (100.0, 100.0));
}

/// The number typed goes to its item, whose canvas gets its list by that
/// edit, and the drag begun by the same press goes on in the new list.
#[test]
fn a_press_on_the_mobile_canvas_applies_what_was_typed_and_drags() {
    let mut rig = open();
    rig.cx.update(|window, _| window.activate_window());
    frames(&mut rig.cx, 1);
    let pc = rig.items(StudioCanvas::Pc);
    rig.select_mobile(&[SECOND]);
    rig.open_editor();
    retype(&mut rig, "900");
    // The first colour, 400 x 200 at (100, 100), clear of the editor.
    let bounds = rig
        .cx
        .debug_bounds("stage-canvas-mobile")
        .expect("the Mobile canvas");
    let at = |x: f32, y: f32| {
        gpui::point(
            bounds.left() + bounds.size.width * (x / 1080.0),
            bounds.top() + bounds.size.height * (y / 1920.0),
        )
    };
    let (from, to) = (at(300.0, 200.0), at(400.0, 800.0));
    rig.cx
        .simulate_mouse_down(from, gpui::MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 1);
    rig.cx
        .simulate_mouse_move(to, Some(gpui::MouseButton::Left), Modifiers::none());
    frames(&mut rig.cx, 2);
    rig.cx
        .simulate_mouse_up(to, gpui::MouseButton::Left, Modifiers::none());
    frames(&mut rig.cx, 2);
    let mobile = rig.items(MOBILE);
    assert_eq!(mobile[1].transform.position.x, 900.0);
    let y = mobile[0].transform.position.y;
    assert!((y - 700.0).abs() < 40.0, "{y}");
    assert_eq!(rig.items(StudioCanvas::Pc), pc);
    assert_eq!(rig.service.undo_depth(), 2);
}
