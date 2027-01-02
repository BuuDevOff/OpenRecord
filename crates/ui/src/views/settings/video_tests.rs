//! The Canvases section of the Video page (ADR-0130): the rules of what
//! may be typed, checked as plain values, and the section in GPUI's test
//! window (ADR-0040) over in-memory ports, nothing on screen, used from
//! the keyboard alone: Tab to each control, the arrow keys, typing, Enter
//! and Space. No pointer event is sent and no handler is called directly.

use std::sync::Arc;

use gpui::{
    px, size, Entity, FocusHandle, Focusable, KeyDownEvent, KeyUpEvent, Keystroke, TestAppContext,
    VisualTestContext, WeakEntity, Window,
};
use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_domain::canvas::{
    AspectPreset, CanvasColor, CanvasError, CanvasMode, CanvasSet, CanvasSettings, CanvasSetup,
    FrameRate, Size, MAX_CANVASES, MAX_CANVAS_FPS, MAX_CANVAS_PIXELS, MAX_CANVAS_SIDE,
    MIN_CANVAS_SIDE,
};
use openrecord_domain::ids::CanvasId;

use super::video::{
    canvas_summary, color_index, color_label, parse_canvas, parse_rate, parse_size, rate_text,
    refusal, setup_label, shape_index, CanvasField, CanvasNotice, CanvasProblem, CanvasSection,
    ADD_FOCUS, APPLY_FOCUS, COLOR_FOCUS, CUSTOM_SHAPE, DEFAULTS_FOCUS, NOT_A_RATE, NOT_PIXELS,
    NOT_SQUARE, NOT_TALL, NOT_WIDE, ODD, RATE_DENOMINATOR, RATE_HELP, RATE_OUT_OF_RANGE, READING,
    REMOVE_FOCUS, SETUPS, SETUP_FOCUS, SHAPE_FOCUS, SIZE_HELP, SWITCH_FOCUS, TOO_LARGE,
    TOO_MANY_PIXELS, TOO_SMALL,
};
use crate::locale::{starts_a_sentence, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

/// More Tab presses than the page has stops.
const MOST_STOPS: usize = 80;

const fn rate(num: u32, den: u32) -> FrameRate {
    FrameRate { num, den }
}

fn wrong(field: CanvasField, message: Key) -> CanvasProblem {
    CanvasProblem { field, message }
}

#[test]
fn the_messages_state_the_domain_limits() {
    assert_eq!(MIN_CANVAS_SIDE, 128);
    assert_eq!(MAX_CANVAS_SIDE, 8192);
    assert_eq!(MAX_CANVAS_PIXELS, 7680 * 4320);
    assert_eq!(MAX_CANVAS_FPS, 240);
    assert_eq!(MAX_CANVASES, 4);
    for line in [
        NOT_PIXELS,
        TOO_SMALL,
        TOO_LARGE,
        ODD,
        TOO_MANY_PIXELS,
        NOT_WIDE,
        NOT_TALL,
        NOT_SQUARE,
        NOT_A_RATE,
        RATE_OUT_OF_RANGE,
        RATE_DENOMINATOR,
        SIZE_HELP,
        RATE_HELP,
        READING,
    ] {
        for language in Language::ALL {
            let line = text(line, language);
            assert!(starts_a_sentence(line), "{line}");
            assert!(line.ends_with('.') || line.ends_with('…'), "{line}");
        }
    }
}

#[test]
fn typed_sizes_give_the_size_or_say_why_in_their_field() {
    use CanvasField::{Height, Width};
    let pc = CanvasMode::Pc;
    assert_eq!(parse_size("1920", "1080", pc), Ok(Size::new(1920, 1080)));
    assert_eq!(parse_size(" 2560 ", "1080", pc), Ok(Size::new(2560, 1080)));
    assert_eq!(parse_size("8192", "128", pc), Ok(Size::new(8192, 128)));
    assert_eq!(parse_size("", "1080", pc), Err(wrong(Width, NOT_PIXELS)));
    assert_eq!(
        parse_size("1920px", "1080", pc),
        Err(wrong(Width, NOT_PIXELS))
    );
    assert_eq!(
        parse_size("-1920", "1080", pc),
        Err(wrong(Width, NOT_PIXELS))
    );
    assert_eq!(
        parse_size("1920", "10.5", pc),
        Err(wrong(Height, NOT_PIXELS))
    );
    assert_eq!(parse_size("126", "100", pc), Err(wrong(Width, TOO_SMALL)));
    assert_eq!(parse_size("1920", "126", pc), Err(wrong(Height, TOO_SMALL)));
    assert_eq!(parse_size("8194", "1080", pc), Err(wrong(Width, TOO_LARGE)));
    assert_eq!(
        parse_size("99999999999", "1080", pc),
        Err(wrong(Width, TOO_LARGE))
    );
    assert_eq!(parse_size("1921", "1080", pc), Err(wrong(Width, ODD)));
    assert_eq!(parse_size("1920", "1081", pc), Err(wrong(Height, ODD)));
    assert_eq!(
        parse_size("8192", "4320", pc),
        Err(wrong(Height, TOO_MANY_PIXELS))
    );
    assert_eq!(parse_size("7680", "4320", pc), Ok(Size::new(7680, 4320)));
    // The shape the canvas's mode asks for.
    assert_eq!(parse_size("1080", "1920", pc), Err(wrong(Width, NOT_WIDE)));
    assert_eq!(
        parse_size("1920", "1080", CanvasMode::Mobile),
        Err(wrong(Width, NOT_TALL))
    );
    assert_eq!(
        parse_size("1080", "1350", CanvasMode::Square),
        Err(wrong(Width, NOT_SQUARE))
    );
    assert_eq!(
        parse_size("1000", "1000", CanvasMode::Custom),
        Ok(Size::new(1000, 1000))
    );
}

#[test]
fn typed_rates_read_whole_decimal_ntsc_and_fraction_rates() {
    assert_eq!(parse_rate("60"), Ok(rate(60, 1)));
    assert_eq!(parse_rate(" 30 fps"), Ok(rate(30, 1)));
    assert_eq!(parse_rate("240"), Ok(rate(240, 1)));
    assert_eq!(parse_rate("1"), Ok(rate(1, 1)));
    // NTSC rates, however many decimals.
    for (typed, n) in [
        ("29.97", 30),
        ("59.94", 60),
        ("23.976", 24),
        ("23.98", 24),
        ("119.88", 120),
        ("29.970029", 30),
    ] {
        assert_eq!(parse_rate(typed), Ok(rate(n * 1000, 1001)), "{typed}");
    }
    // Other decimals are exact, in lowest terms.
    assert_eq!(parse_rate("12.5"), Ok(rate(25, 2)));
    assert_eq!(parse_rate("30.0"), Ok(rate(30, 1)));
    assert_eq!(parse_rate("47.5"), Ok(rate(95, 2)));
    // Fractions, in lowest terms.
    assert_eq!(parse_rate("30000/1001"), Ok(rate(30_000, 1001)));
    assert_eq!(parse_rate("120 / 2"), Ok(rate(60, 1)));
    let rate_problem = |message| Err(wrong(CanvasField::Rate, message));
    for typed in [
        "", "fast", "30,5", "1/0", "/2", "3.", ".5", "12.3456", "1e2",
    ] {
        assert_eq!(parse_rate(typed), rate_problem(NOT_A_RATE), "{typed}");
    }
    for typed in ["0", "241", "0.5", "1000/1", "99999999999", "250.5"] {
        assert_eq!(
            parse_rate(typed),
            rate_problem(RATE_OUT_OF_RANGE),
            "{typed}"
        );
    }
    assert_eq!(parse_rate("60000/2002"), Ok(rate(30_000, 1001)));
    assert_eq!(parse_rate("30/1003"), rate_problem(RATE_DENOMINATOR));
}

#[test]
fn a_rate_shows_as_text_that_reads_back_as_it() {
    for (shown, value) in [
        ("60", rate(60, 1)),
        ("29.97", rate(30_000, 1001)),
        ("59.94", rate(60_000, 1001)),
        ("23.976", rate(24_000, 1001)),
        ("12.5", rate(25, 2)),
        ("2997/100", rate(2997, 100)),
        ("30/7", rate(30, 7)),
    ] {
        assert_eq!(rate_text(value), shown);
        assert_eq!(parse_rate(shown), Ok(value), "{shown}");
    }
    // From 2 × 1000/1001: 1000/1001 is under the slowest rate.
    for n in 2..=240 {
        let ntsc = rate(n * 1000, 1001);
        assert_eq!(parse_rate(&rate_text(ntsc)), Ok(ntsc), "{n}");
        assert_eq!(parse_rate(&rate_text(rate(n, 1))), Ok(rate(n, 1)));
    }
}

#[test]
fn a_canvas_is_parsed_size_first() {
    assert_eq!(
        parse_canvas("1080", "1920", "30", CanvasMode::Mobile),
        Ok((Size::new(1080, 1920), rate(30, 1)))
    );
    assert_eq!(
        parse_canvas("1", "1", "0", CanvasMode::Mobile),
        Err(wrong(CanvasField::Width, TOO_SMALL))
    );
    assert_eq!(
        parse_canvas("1080", "1920", "0", CanvasMode::Mobile),
        Err(wrong(CanvasField::Rate, RATE_OUT_OF_RANGE))
    );
}

#[test]
fn shapes_setups_and_summaries_read_as_the_page_shows_them() {
    assert_eq!(shape_index(Size::new(1920, 1080)), 0);
    assert_eq!(shape_index(Size::new(720, 1280)), 1);
    assert_eq!(shape_index(Size::new(1080, 1080)), 2);
    assert_eq!(shape_index(Size::new(1080, 1350)), 3);
    assert_eq!(shape_index(Size::new(3440, 1440)), 4);
    assert_eq!(shape_index(Size::new(1920, 800)), CUSTOM_SHAPE);
    assert_eq!(CUSTOM_SHAPE, AspectPreset::ALL.len());
    let en = Language::English;
    let labels: Vec<&str> = SETUPS.iter().map(|setup| setup_label(*setup, en)).collect();
    assert_eq!(
        labels,
        ["PC only", "Mobile only", "PC and Mobile", "Custom"]
    );
    assert_eq!(
        canvas_summary(CanvasSettings::standard_pc(), en),
        "1920 × 1080, 16:9, 60 fps"
    );
    let custom = CanvasSettings {
        size: Size::new(1920, 800),
        frame_rate: rate(30_000, 1001),
        ..CanvasSettings::standard_pc()
    };
    assert_eq!(
        canvas_summary(custom, en),
        "1920 × 800, custom size, 29.97 fps"
    );
    assert_eq!(
        refusal(&CanvasError::NoneEnabled, en),
        "At least one canvas stays on."
    );
    assert_eq!(
        refusal(&CanvasError::TooMany, en),
        "A profile has at most 4 canvases."
    );
    assert_eq!(
        refusal(&CanvasError::DuplicateName, en),
        "Another canvas already has this name."
    );
    // French, around the domain's own names of the shapes.
    let fr = Language::French;
    assert_eq!(setup_label(CanvasSetup::Dual, fr), "PC et Mobile");
    assert_eq!(
        canvas_summary(custom, fr),
        "1920 × 800, taille personnalisée, 29.97 i/s"
    );
    assert_eq!(
        CanvasNotice::Refused(CanvasError::NoneEnabled).text(fr),
        "Au moins un canevas reste allumé."
    );
    assert_eq!(text(Key::VideoCanvasName, en), "Canvas {number}");
}

#[test]
fn a_change_is_shown_at_once_saved_after_the_save_in_flight_and_put_back_if_it_fails() {
    let mut section = CanvasSection::default();
    // Nothing to change or save until the set is read.
    assert!(!section.edit(|set| set.apply_setup(CanvasSetup::PcOnly).map(|_| ())));
    assert_eq!(section.begin_save(), None);
    section.finish_read(CanvasSet::standard());
    assert_eq!(section.setup_index(), 2);
    assert!(!section.custom_open());

    // A change shows at once and starts a save.
    assert!(section.edit(|set| set.apply_setup(CanvasSetup::PcOnly).map(|_| ())));
    assert_eq!(section.setup_index(), 0);
    let first = section.begin_save().expect("a save starts");
    // A change during that save waits for it.
    assert!(section.edit(|set| set.apply_setup(CanvasSetup::MobileOnly).map(|_| ())));
    assert_eq!(section.begin_save(), None);
    assert!(section.finish_save(first, Ok(())));
    let second = section.begin_save().expect("the change is saved next");
    assert_eq!(second.setup(), CanvasSetup::MobileOnly);
    assert!(!section.finish_save(second.clone(), Ok(())));
    assert_eq!(section.notice(), Some(&CanvasNotice::Saved));

    // A refused change says why and changes nothing.
    let mobile = second.canvases()[1].id();
    assert!(!section.edit(|set| set.set_enabled(mobile, false)));
    assert_eq!(
        section
            .notice()
            .map(|notice| notice.text(Language::English)),
        Some("At least one canvas stays on.".to_owned())
    );
    assert_eq!(section.shown(), Some(&second));
    // A change that changes nothing is not saved.
    assert!(!section.edit(|set| set.apply_setup(CanvasSetup::MobileOnly).map(|_| ())));

    // A failed save puts back what was saved.
    assert!(section.edit(|set| set.apply_setup(CanvasSetup::Dual).map(|_| ())));
    let third = section.begin_save().expect("a save starts");
    assert!(!section.finish_save(third, Err("the disk is full".into())));
    assert_eq!(section.shown(), Some(&second));
    assert_eq!(
        section
            .notice()
            .map(|notice| notice.text(Language::English)),
        Some("Could not save the canvases: the disk is full.".to_owned())
    );

    // A custom set opens Custom.
    let mut custom = CanvasSet::standard();
    custom
        .add(
            "Square",
            CanvasSettings::preset(AspectPreset::Square, FrameRate::FPS_30),
            true,
        )
        .unwrap();
    let mut section = CanvasSection::default();
    section.finish_read(custom);
    assert!(section.custom_open());
    assert_eq!(section.setup_index(), 3);
}

/// Let the background executor run, draw a frame, and let what the frame
/// started run too.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// The Settings tab on its Video page, over `preferences`.
fn open(preferences: Arc<dyn PreferencesStore>) -> (VisualTestContext, Entity<SettingsView>) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        preferences,
        ..UiServices::in_memory()
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1280.0), px(900.0)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    view.update(&mut cx, |view, cx| view.select(SettingsCategory::Video, cx));
    frame(&mut cx);
    // Focus starts on the category rail, as after picking Video there.
    let rail = view.read_with(&cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(&mut cx);
    (cx, view)
}

/// Press and release `key`, as a keyboard does, then draw.
fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).expect("a key name");
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    frame(cx);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

/// Press Tab until `target` has the focus; fails if it never does.
fn tab_to(cx: &mut VisualTestContext, target: &FocusHandle, what: &str) {
    for _ in 0..=MOST_STOPS {
        if focused(cx).as_ref() == Some(target) {
            return;
        }
        press(cx, "tab");
    }
    panic!("Tab never reached {what} in {MOST_STOPS} presses");
}

/// The handle of the page control `kind` numbered `index`, once drawn.
fn control(
    view: &Entity<SettingsView>,
    cx: &VisualTestContext,
    kind: &str,
    index: u64,
) -> Option<FocusHandle> {
    view.read_with(cx, |view, _| view.focus.existing(kind, index))
}

fn drawn(
    view: &Entity<SettingsView>,
    cx: &VisualTestContext,
    kind: &str,
    index: u64,
) -> FocusHandle {
    control(view, cx, kind, index).unwrap_or_else(|| panic!("{kind} {index} is not drawn"))
}

/// The width, height and rate fields of the canvas `id`.
fn inputs(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
    id: CanvasId,
) -> [FocusHandle; 3] {
    cx.update(|_, cx| {
        view.read(cx)
            .canvases
            .inputs(id)
            .expect("the canvas's fields are made")
            .map(|input| input.read(cx).focus_handle(cx))
    })
}

fn typed(view: &Entity<SettingsView>, cx: &mut VisualTestContext, id: CanvasId) -> [String; 3] {
    cx.update(|_, cx| {
        view.read(cx)
            .canvases
            .inputs(id)
            .expect("the canvas's fields are made")
            .map(|input| input.read(cx).text().to_owned())
    })
}

/// Empty the focused field and type `text` into it.
fn retype(cx: &mut VisualTestContext, text: &str) {
    press(cx, "end");
    for _ in 0..24 {
        press(cx, "backspace");
    }
    cx.simulate_input(text);
    frame(cx);
}

fn shown(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Option<CanvasSet> {
    view.read_with(cx, |view, _| view.canvases.shown().cloned())
}

fn notice(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Option<CanvasNotice> {
    view.read_with(cx, |view, _| view.canvases.notice().cloned())
}

#[test]
fn the_page_opens_with_the_saved_canvases() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let mut set = CanvasSet::standard();
    let mobile = set.canvases()[1].id();
    set.set_frame_rate(mobile, rate(30_000, 1001)).unwrap();
    set.apply_setup(CanvasSetup::MobileOnly).unwrap();
    preferences.save_canvas_set(Some(&set)).unwrap();
    let (mut cx, view) = open(preferences);
    assert_eq!(shown(&view, &cx), Some(set));
    assert_eq!(typed(&view, &mut cx, mobile), ["1080", "1920", "29.97"]);
    // Only the canvas that is on shows outside Custom.
    let pc = CanvasId::from_raw(1);
    assert!(control(&view, &cx, SHAPE_FOCUS, pc.get()).is_none());
    assert!(control(&view, &cx, SHAPE_FOCUS, mobile.get()).is_some());
}

#[test]
fn the_setup_the_shapes_and_the_fields_are_set_and_saved_from_the_keyboard() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    assert_eq!(shown(&view, &cx), Some(CanvasSet::standard()));
    let (pc, mobile) = (CanvasId::from_raw(1), CanvasId::from_raw(2));

    // The setup: Tab to it, then the arrow keys. Each pick is saved.
    let setup = drawn(&view, &cx, SETUP_FOCUS, 0);
    tab_to(&mut cx, &setup, "the setup");
    for (key, wanted) in [
        ("left", CanvasSetup::MobileOnly),
        ("home", CanvasSetup::PcOnly),
        ("right", CanvasSetup::MobileOnly),
        ("right", CanvasSetup::Dual),
    ] {
        press(&mut cx, key);
        let saved = preferences.canvas_set().unwrap();
        let setup_saved = saved.as_ref().map_or(CanvasSetup::Dual, CanvasSet::setup);
        assert_eq!(setup_saved, wanted, "after {key}");
        // The standard set is kept as no choice.
        assert_eq!(saved.is_none(), wanted == CanvasSetup::Dual, "after {key}");
    }
    assert_eq!(notice(&view, &cx), Some(CanvasNotice::Saved));

    // The PC canvas's shape: Ultrawide at its standard size.
    let shape = drawn(&view, &cx, SHAPE_FOCUS, pc.get());
    tab_to(&mut cx, &shape, "the PC canvas's shape");
    press(&mut cx, "end");
    // The custom size changes nothing until a size is typed.
    assert_eq!(preferences.canvas_set().unwrap(), None);
    press(&mut cx, "left");
    let saved = preferences.canvas_set().unwrap().expect("a set");
    assert_eq!(
        saved.get(pc).unwrap().settings().size,
        AspectPreset::Ultrawide.default_size()
    );
    assert_eq!(typed(&view, &mut cx, pc), ["3440", "1440", "60"]);

    // A size that breaks a limit is refused in its field, Apply is not
    // offered and Enter saves nothing.
    let [width, _, frame_rate] = inputs(&view, &mut cx, pc);
    tab_to(&mut cx, &width, "the PC canvas's width");
    retype(&mut cx, "3441");
    assert!(control(&view, &cx, APPLY_FOCUS, pc.get()).is_none());
    press(&mut cx, "enter");
    assert_eq!(preferences.canvas_set().unwrap(), Some(saved.clone()));
    // A good size and rate, typed and applied with Apply.
    retype(&mut cx, "2560");
    tab_to(&mut cx, &frame_rate, "the PC canvas's frame rate");
    retype(&mut cx, "59.94");
    let apply = drawn(&view, &cx, APPLY_FOCUS, pc.get());
    tab_to(&mut cx, &apply, "Apply");
    press(&mut cx, "enter");
    // Apply goes once applied; the focus goes back to the width.
    assert_eq!(focused(&mut cx), Some(width.clone()));
    let saved = preferences.canvas_set().unwrap().expect("a set");
    let settings = saved.get(pc).unwrap().settings();
    assert_eq!(settings.size, Size::new(2560, 1440));
    assert_eq!(settings.frame_rate, rate(60_000, 1001));
    assert_eq!(typed(&view, &mut cx, pc), ["2560", "1440", "59.94"]);

    // The Mobile canvas's rate, applied with Enter in its field.
    let [_, _, mobile_rate] = inputs(&view, &mut cx, mobile);
    tab_to(&mut cx, &mobile_rate, "the Mobile canvas's frame rate");
    retype(&mut cx, "30");
    press(&mut cx, "enter");
    let saved = preferences.canvas_set().unwrap().expect("a set");
    assert_eq!(
        saved.get(mobile).unwrap().settings().frame_rate,
        rate(30, 1)
    );
    assert_eq!(saved.setup(), CanvasSetup::Dual);

    // Use defaults puts the standard set back: nothing is kept.
    let defaults = drawn(&view, &cx, DEFAULTS_FOCUS, 0);
    tab_to(&mut cx, &defaults, "Use defaults");
    press(&mut cx, "enter");
    assert_eq!(focused(&mut cx), Some(setup));
    assert_eq!(preferences.canvas_set().unwrap(), None);
    assert_eq!(shown(&view, &cx), Some(CanvasSet::standard()));
    assert_eq!(typed(&view, &mut cx, pc), ["1920", "1080", "60"]);
}

/// Each canvas has a colour of its own, picked with the arrow keys, kept
/// through a change of its size and drawn back when the page opens again.
#[test]
fn each_canvas_keeps_a_colour_of_its_own() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let (pc, mobile) = (CanvasId::from_raw(1), CanvasId::from_raw(2));
    let colour = drawn(&view, &cx, COLOR_FOCUS, mobile.get());
    tab_to(&mut cx, &colour, "the Mobile canvas's colour");
    press(&mut cx, "right");
    press(&mut cx, "right");
    press(&mut cx, "right");
    let [_, _, mobile_rate] = inputs(&view, &mut cx, mobile);
    tab_to(&mut cx, &mobile_rate, "the Mobile canvas's frame rate");
    retype(&mut cx, "30");
    press(&mut cx, "enter");

    let saved = preferences.canvas_set().unwrap().expect("a set");
    let settings = |id| saved.get(id).unwrap().settings();
    assert_eq!(settings(mobile).color, CanvasColor::Rec601Full.space());
    assert_eq!(settings(mobile).frame_rate, rate(30, 1));
    assert_eq!(settings(pc), CanvasSettings::standard_pc());

    let en = Language::English;
    assert_eq!(
        color_label(CanvasColor::ALL[color_index(settings(mobile))], en),
        "Rec. 601, full range"
    );
    assert_eq!(
        color_label(CanvasColor::ALL[color_index(settings(pc))], en),
        "Rec. 709"
    );
}

#[test]
fn custom_adds_switches_and_removes_canvases_from_the_keyboard() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let (mut cx, view) = open(Arc::clone(&preferences) as Arc<dyn PreferencesStore>);
    let (pc, mobile) = (CanvasId::from_raw(1), CanvasId::from_raw(2));
    assert!(control(&view, &cx, ADD_FOCUS, 0).is_none());

    // Custom opens the switches, Remove and Add canvas, and saves nothing.
    let setup = drawn(&view, &cx, SETUP_FOCUS, 0);
    tab_to(&mut cx, &setup, "the setup");
    press(&mut cx, "end");
    assert!(view.read_with(&cx, |view, _| view.canvases.custom_open()));
    assert_eq!(preferences.canvas_set().unwrap(), None);

    // Add canvas, three times: a fourth canvas is the most.
    let add = drawn(&view, &cx, ADD_FOCUS, 0);
    tab_to(&mut cx, &add, "Add canvas");
    press(&mut cx, "enter");
    let saved = preferences.canvas_set().unwrap().expect("a set");
    assert_eq!(saved.canvases().len(), 3);
    assert_eq!(saved.canvases()[2].name(), "Canvas 3");
    assert_eq!(saved.setup(), CanvasSetup::Custom);
    press(&mut cx, "enter");
    assert_eq!(
        preferences
            .canvas_set()
            .unwrap()
            .map(|set| set.canvases().len()),
        Some(MAX_CANVASES)
    );
    // Add canvas is no longer offered: Enter adds nothing.
    press(&mut cx, "enter");
    assert_eq!(
        preferences
            .canvas_set()
            .unwrap()
            .map(|set| set.canvases().len()),
        Some(MAX_CANVASES)
    );

    // Remove the fourth, with Tab and Enter.
    let fourth = shown(&view, &cx).unwrap().canvases()[3].id();
    let remove = drawn(&view, &cx, REMOVE_FOCUS, fourth.get());
    tab_to(&mut cx, &remove, "Remove");
    press(&mut cx, "enter");
    // The canvas goes; Add canvas takes the focus.
    assert_eq!(focused(&mut cx), Some(add.clone()));
    let saved = preferences.canvas_set().unwrap().expect("a set");
    assert_eq!(saved.canvases().len(), 3);
    assert!(saved.get(fourth).is_none());

    // Switch the third and the PC canvas off with Space: Mobile only.
    let third = saved.canvases()[2].id();
    for id in [third, pc] {
        let switch = drawn(&view, &cx, SWITCH_FOCUS, id.get());
        tab_to(&mut cx, &switch, "a canvas's switch");
        press(&mut cx, "space");
        assert!(!preferences
            .canvas_set()
            .unwrap()
            .expect("a set")
            .is_enabled(id));
    }
    let saved = preferences.canvas_set().unwrap().expect("a set");
    assert_eq!(saved.setup(), CanvasSetup::MobileOnly);
    // The last canvas that is on stays on, and says so.
    let switch = drawn(&view, &cx, SWITCH_FOCUS, mobile.get());
    tab_to(&mut cx, &switch, "the Mobile canvas's switch");
    press(&mut cx, "space");
    assert!(preferences
        .canvas_set()
        .unwrap()
        .expect("a set")
        .is_enabled(mobile));
    assert_eq!(
        notice(&view, &cx).map(|notice| notice.text(Language::English)),
        Some("At least one canvas stays on.".to_owned())
    );
}
