//! The display picker in GPUI's test window (ADR-0040, ADR-0196), over a
//! scene kept in memory and fake displays: nothing on screen, no display
//! captured. Opened from the display source's menu, it places the two
//! fake displays, pictures the chosen one, keeps an area drawn on the
//! picture or typed in its fields, snapped to even pixels and checked
//! against the display, switches displays and the cursor, one undo step
//! each, and closes with Escape.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    point, px, size, Bounds, Entity, Modifiers, MouseButton, Pixels, TestAppContext,
    VisualTestContext,
};
use openrecord_application::in_memory::InMemorySceneRepository;
use openrecord_application::ports::capture::{DesktopRect, DisplayPictures, PlacedDisplay};
use openrecord_application::ports::program::PreviewFrame;
use openrecord_application::ports::scenes::SceneDocument;
use openrecord_application::services::scene::SceneService;
use openrecord_domain::canvas::Size;
use openrecord_domain::ids::{SceneId, SceneItemId, SourceId};
use openrecord_domain::scene::{ItemContent, Scene, SceneCollection, SceneItem};
use openrecord_domain::source::{CaptureTarget, Source, SourceKind, SourceRegion};
use openrecord_domain::studio::StudioCanvas;

use super::{DisplayPicker, Placed, Still};
use crate::services::UiServices;
use crate::test_keys;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::production::scenes::menus::Command;
use crate::views::production::scenes::menus::MenuLine;
use crate::views::production::scenes::source_settings::{settings_lines, CaptureLists};
use crate::views::production::scenes::ScenesRail;
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);
const SCENE: SceneId = SceneId::from_raw(1);
const SCREEN: SourceId = SourceId::from_raw(2);
const SCREEN_ITEM: SceneItemId = SceneItemId::from_raw(3);
const ONE: &str = "display:1";
const TWO: &str = "display:2";

fn target(key: &str) -> CaptureTarget {
    CaptureTarget {
        key: key.to_owned(),
        label: format!("Fake {key}"),
    }
}

fn display_kind(key: &str, cursor: bool) -> SourceKind {
    SourceKind::Display {
        target: Some(target(key)),
        cursor,
    }
}

/// A 1920×1080 main display with a 2560×1440 one to its right, 360
/// pixels higher.
fn arrangement() -> Vec<PlacedDisplay> {
    vec![
        PlacedDisplay {
            target: target(ONE),
            bounds: DesktopRect::new(0, 0, 1920, 1080),
            pixel_size: Size::new(1920, 1080),
            primary: true,
        },
        PlacedDisplay {
            target: target(TWO),
            bounds: DesktopRect::new(1920, -360, 2560, 1440),
            pixel_size: Size::new(2560, 1440),
            primary: false,
        },
    ]
}

/// Fake displays: the arrangement above, or a failure, and a grey
/// picture of the asked size; every picture asked for is counted.
struct FakePictures {
    failing: bool,
    asked: Mutex<Vec<(String, u32)>>,
}

impl DisplayPictures for FakePictures {
    fn arrangement(&self) -> Result<Vec<PlacedDisplay>, String> {
        if self.failing {
            Err("The displays could not be listed.".to_owned())
        } else {
            Ok(arrangement())
        }
    }

    fn still(&self, key: &str, longest_edge: u32) -> Result<PreviewFrame, String> {
        self.asked
            .lock()
            .unwrap()
            .push((key.to_owned(), longest_edge));
        let (width, height) = (64, 36);
        Ok(PreviewFrame {
            width,
            height,
            bgra: vec![0x80; (width * height * 4) as usize].into(),
            sequence: 1,
        })
    }
}

struct Opened {
    cx: VisualTestContext,
    rail: Entity<ScenesRail>,
    service: Arc<SceneService>,
    pictures: Arc<FakePictures>,
}

fn document() -> SceneDocument {
    let screen = Source::new(SCREEN, "Screen", display_kind(ONE, true));
    let collection = SceneCollection::from_parts(
        "Show".into(),
        vec![screen],
        vec![Scene {
            id: SCENE,
            name: "Main".into(),
            items: vec![SceneItem::new(SCREEN_ITEM, ItemContent::Source(SCREEN))],
            mobile_items: None,
        }],
    )
    .unwrap();
    SceneDocument {
        collection,
        active: Some(SCENE),
        next_id: 10,
    }
}

fn open_with(failing: bool) -> Opened {
    let repository = Arc::new(InMemorySceneRepository::with(document()));
    let service = Arc::new(SceneService::new(repository).expect("the scene loads"));
    let pictures = Arc::new(FakePictures {
        failing,
        asked: Mutex::new(Vec::new()),
    });
    let mut services = UiServices::in_memory();
    services.scenes.service = Arc::clone(&service);
    services.display_pictures = Arc::clone(&pictures) as Arc<dyn DisplayPictures>;
    let mut app = TestAppContext::single();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    cx.run_until_parked();
    frames(&mut cx, 10);
    let rail = view.read_with(&cx, |view, _| view.scenes.clone());
    Opened {
        cx,
        rail,
        service,
        pictures,
    }
}

/// The picker opened from the source's menu, with the arrangement and
/// the picture in.
fn open_picker(failing: bool) -> Opened {
    let mut o = open_with(failing);
    o.rail.update_in(&mut o.cx, |rail, window, cx| {
        rail.run_command(Command::ChooseArea(SCREEN), window, cx);
    });
    frames(&mut o.cx, 4);
    o
}

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
    }
}

fn picker(o: &Opened) -> Option<Entity<DisplayPicker>> {
    o.rail.read_with(&o.cx, |rail, _| {
        rail.picker.as_ref().map(|(p, _)| p.clone())
    })
}

fn stored(o: &Opened) -> (SourceKind, Option<SourceRegion>) {
    let snapshot = o.service.snapshot();
    let source = snapshot.source(SCREEN).unwrap();
    (source.kind.clone(), source.region)
}

fn fields(o: &Opened) -> [String; 4] {
    let picker = picker(o).expect("the picker is open");
    picker.read_with(&o.cx, DisplayPicker::field_texts)
}

fn notice(o: &Opened) -> Option<String> {
    let picker = picker(o).expect("the picker is open");
    picker.read_with(&o.cx, |picker, _| {
        picker.notice.as_ref().map(ToString::to_string)
    })
}

fn bounds(o: &mut Opened, selector: &'static str) -> Bounds<Pixels> {
    o.cx.debug_bounds(selector)
        .unwrap_or_else(|| panic!("{selector} is drawn"))
}

/// Type `texts` in the four fields, then press Enter in the last one.
fn type_area(o: &mut Opened, texts: [&str; 4]) {
    let picker = picker(o).expect("the picker is open");
    let last = picker.update_in(&mut o.cx, |picker, window, cx| {
        for (input, text) in picker.fields.iter().zip(texts) {
            input.update(cx, |input, cx| input.set_text(text, cx));
        }
        let last = picker.fields[3].clone();
        window.focus(&gpui::Focusable::focus_handle(last.read(cx), cx), cx);
        last
    });
    frames(&mut o.cx, 1);
    drop(last);
    o.cx.simulate_keystrokes("enter");
    frames(&mut o.cx, 2);
}

#[test]
fn the_picker_places_the_displays_and_pictures_the_chosen_one() {
    let mut o = open_picker(false);
    let picker = picker(&o).expect("the menu entry opens the picker");
    picker.read_with(&o.cx, |picker, _| {
        assert_eq!(picker.placed, Placed::Listed(arrangement()));
        assert!(matches!(&picker.still, Still::Shown { key, .. } if key == ONE));
        assert_eq!(picker.chosen().map(|d| d.target.key.as_str()), Some(ONE));
    });
    assert_eq!(
        *o.pictures.asked.lock().unwrap(),
        vec![(ONE.to_owned(), super::PICTURE_EDGE)]
    );
    assert_eq!(fields(&o), ["0", "0", "1920", "1080"].map(String::from));
    // The second display is drawn to the right of the first and higher.
    let first = bounds(&mut o, "display-tile-0");
    let second = bounds(&mut o, "display-tile-1");
    assert!(second.origin.x > first.origin.x + first.size.width);
    assert!(second.origin.y < first.origin.y);
    assert!(second.size.width > first.size.width);
    // The picture keeps the display's 16:9.
    let picture = bounds(&mut o, "display-picture");
    let ratio = f32::from(picture.size.width) / f32::from(picture.size.height);
    assert!((ratio - 16.0 / 9.0).abs() < 0.02, "{ratio}");
}

#[test]
fn enter_chooses_the_focused_display_and_renames_nothing() {
    let mut o = open_picker(false);
    let picker = picker(&o).expect("the picker is open");
    picker.update_in(&mut o.cx, |picker, window, cx| {
        window.focus(&picker.tiles[1], cx);
    });
    frames(&mut o.cx, 1);
    // On macOS Return is also the rail's Rename.
    test_keys::press(&mut o.cx, "enter");
    frames(&mut o.cx, 2);
    assert_eq!(stored(&o).0, display_kind(TWO, true));
    assert!(o.rail.read_with(&o.cx, |rail, _| rail.rename.is_none()));
}

#[test]
fn typed_numbers_are_snapped_and_kept_as_one_undo_step() {
    let mut o = open_picker(false);
    let depth = o.service.undo_depth();
    type_area(&mut o, ["101", "51", "1281", "720"]);
    let kept = SourceRegion::new(102, 52, 1280, 718);
    assert_eq!(stored(&o), (display_kind(ONE, true), Some(kept)));
    assert_eq!(fields(&o), ["102", "52", "1280", "718"].map(String::from));
    assert_eq!(o.service.undo_depth(), depth + 1);
    assert_eq!(notice(&o), None);
    // Undone elsewhere, the fields follow.
    o.service.undo().unwrap();
    frames(&mut o.cx, 2);
    assert_eq!(stored(&o).1, None);
    assert_eq!(fields(&o), ["0", "0", "1920", "1080"].map(String::from));
}

#[test]
fn the_whole_display_typed_is_stored_as_no_area() {
    let mut o = open_picker(false);
    o.service
        .set_source_region(SCREEN, Some(SourceRegion::new(0, 0, 640, 360)), None)
        .unwrap();
    frames(&mut o.cx, 2);
    assert_eq!(fields(&o), ["0", "0", "640", "360"].map(String::from));
    type_area(&mut o, ["0", "0", "1920", "1080"]);
    assert_eq!(stored(&o).1, None);
}

#[test]
fn an_area_outside_the_display_or_not_a_number_is_refused_with_the_reason() {
    let mut o = open_picker(false);
    let depth = o.service.undo_depth();
    type_area(&mut o, ["1000", "0", "1000", "100"]);
    assert_eq!(
        notice(&o).as_deref(),
        Some("The area must fit inside the display, 1920 × 1080 pixels.")
    );
    type_area(&mut o, ["0", "0", "wide", "100"]);
    assert_eq!(
        notice(&o).as_deref(),
        Some("Enter the width as a whole number of pixels.")
    );
    let invalid = picker(&o)
        .unwrap()
        .read_with(&o.cx, |picker, _| picker.invalid);
    assert_eq!(invalid, Some(super::Field::Width));
    assert_eq!(stored(&o).1, None);
    assert_eq!(o.service.undo_depth(), depth);
}

#[test]
fn dragging_on_the_picture_keeps_the_rectangle_snapped() {
    let mut o = open_picker(false);
    let picture = bounds(&mut o, "display-picture");
    let at = |fx: f32, fy: f32| {
        point(
            picture.origin.x + picture.size.width * fx,
            picture.origin.y + picture.size.height * fy,
        )
    };
    let left = MouseButton::Left;
    o.cx.simulate_mouse_down(at(0.25, 0.25), left, Modifiers::none());
    o.cx.simulate_mouse_move(at(0.5, 0.4), left, Modifiers::none());
    frames(&mut o.cx, 1);
    let drawing = picker(&o)
        .unwrap()
        .read_with(&o.cx, |picker, _| picker.drawing());
    assert!(drawing.is_some(), "the rectangle is drawn while dragging");
    assert_eq!(stored(&o).1, None, "nothing is kept before the release");
    o.cx.simulate_mouse_move(at(0.75, 0.75), left, Modifiers::none());
    o.cx.simulate_mouse_up(at(0.75, 0.75), left, Modifiers::none());
    frames(&mut o.cx, 2);
    let (_, region) = stored(&o);
    let region = region.expect("the rectangle is kept");
    assert_eq!(region.problem(), None, "on even pixels");
    // A quarter of 1920×1080 to three quarters, within a pixel of the
    // picture's rounding.
    assert!(
        region.x.abs_diff(480) <= 4 && region.y.abs_diff(270) <= 4,
        "{region:?}"
    );
    assert!(region.right().abs_diff(1440) <= 4, "{region:?}");
    assert!(region.bottom().abs_diff(810) <= 4, "{region:?}");
    let texts = fields(&o);
    assert_eq!(texts[2], region.width.to_string());
}

#[test]
fn a_click_on_the_picture_changes_nothing() {
    let mut o = open_picker(false);
    let depth = o.service.undo_depth();
    let picture = bounds(&mut o, "display-picture");
    o.cx.simulate_click(picture.center(), Modifiers::none());
    frames(&mut o.cx, 2);
    assert_eq!(stored(&o).1, None);
    assert_eq!(o.service.undo_depth(), depth);
}

#[test]
fn another_display_is_kept_whole_in_one_undo_step() {
    let mut o = open_picker(false);
    o.service
        .set_source_region(SCREEN, Some(SourceRegion::new(0, 0, 640, 360)), None)
        .unwrap();
    frames(&mut o.cx, 2);
    let depth = o.service.undo_depth();
    let tile = bounds(&mut o, "display-tile-1");
    o.cx.simulate_click(tile.center(), Modifiers::none());
    frames(&mut o.cx, 4);
    assert_eq!(stored(&o), (display_kind(TWO, true), None));
    assert_eq!(o.service.undo_depth(), depth + 1);
    assert_eq!(fields(&o), ["0", "0", "2560", "1440"].map(String::from));
    assert_eq!(o.pictures.asked.lock().unwrap().last().unwrap().0, TWO);
    o.service.undo().unwrap();
    frames(&mut o.cx, 2);
    assert_eq!(
        stored(&o),
        (
            display_kind(ONE, true),
            Some(SourceRegion::new(0, 0, 640, 360))
        )
    );
}

#[test]
fn the_cursor_switch_flips_the_cursor_and_keeps_the_area_and_the_typing() {
    let mut o = open_picker(false);
    let area = SourceRegion::new(2, 2, 100, 100);
    o.service
        .set_source_region(SCREEN, Some(area), None)
        .unwrap();
    frames(&mut o.cx, 2);
    let picker = picker(&o).unwrap();
    picker.update(&mut o.cx, |picker, cx| {
        picker.fields[0].update(cx, |input, cx| input.set_text("40", cx));
        picker.toggle_cursor(cx);
    });
    frames(&mut o.cx, 2);
    assert_eq!(stored(&o), (display_kind(ONE, false), Some(area)));
    assert_eq!(fields(&o)[0], "40", "a cursor change keeps what is typed");
}

#[test]
fn a_failed_arrangement_says_why_and_offers_no_area() {
    let o = open_picker(true);
    let picker = picker(&o).unwrap();
    picker.read_with(&o.cx, |picker, _| {
        assert_eq!(
            picker.placed,
            Placed::Failed("The displays could not be listed.".to_owned())
        );
        assert!(picker.chosen().is_none());
        assert!(matches!(picker.still, Still::None));
    });
    assert!(o.pictures.asked.lock().unwrap().is_empty());
    assert_eq!(fields(&o), ["", "", "", ""].map(String::from));
}

#[test]
fn escape_closes_the_picker() {
    let mut o = open_picker(false);
    assert!(picker(&o).is_some());
    o.cx.simulate_keystrokes("escape");
    frames(&mut o.cx, 2);
    assert!(picker(&o).is_none());
}

#[test]
fn the_menu_says_which_area_is_kept_and_another_display_drops_it() {
    let mut o = open_with(false);
    let lines = |o: &Opened| {
        let snapshot = o.service.snapshot();
        let item = snapshot.item(SCENE, SCREEN_ITEM).unwrap().clone();
        settings_lines(&snapshot, StudioCanvas::Pc, &item, &CaptureLists::default())
            .into_iter()
            .filter_map(|line| match line {
                MenuLine::Caption(text) => Some(text),
                MenuLine::Entry(entry) if entry.command == Command::ChooseArea(SCREEN) => {
                    Some(entry.label)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(lines(&o).contains(&"Area: whole display".to_owned()));
    assert!(lines(&o).contains(&"Display and area…".to_owned()));
    o.service
        .set_source_region(SCREEN, Some(SourceRegion::new(0, 0, 1280, 720)), None)
        .unwrap();
    assert!(lines(&o).contains(&"Area: 1280 × 720 at 0, 0".to_owned()));

    // Another display chosen from the menu's list is kept whole.
    o.rail.update(&mut o.cx, |rail, cx| {
        rail.captures.displays =
            crate::views::production::scenes::source_settings::Targets::Listed(vec![
                target(ONE),
                target(TWO),
            ]);
        rail.choose_target(SCREEN, 1, cx);
    });
    assert_eq!(stored(&o), (display_kind(TWO, true), None));
}
