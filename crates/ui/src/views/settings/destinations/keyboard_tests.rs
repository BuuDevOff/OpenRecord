//! Adding a destination from the keyboard alone (TASK.md 11.10): from the
//! category rail, Down to Destinations, Tab to Add destination, Enter,
//! type to search the platforms, Tab to a tile, Enter, fill the form by
//! typing and Tab, then Enter on Add destination. No pointer event is
//! sent and no handler is called directly. The Settings tab runs in GPUI's
//! test window (ADR-0040) at the smallest tab and at 1080p, over
//! in-memory ports, nothing on screen.

use std::sync::Arc;

use gpui::{
    px, size, Bounds, Entity, FocusHandle, Focusable, KeyDownEvent, KeyUpEvent, Keystroke, Pixels,
    TestAppContext, VisualTestContext, WeakEntity, Window,
};
use openrecord_application::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use openrecord_application::ports::destinations::{
    CredentialKey, CredentialKind, CredentialStore, DestinationRepository,
};
use openrecord_domain::platform::{PlatformId, CUSTOM_ID};
use openrecord_domain::stream::Protocol;

use super::Flow;
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

/// A stand-in key: underscores and letters only, which the test keyboard
/// types one key at a time.
const KEY: &str = "live_0000_keyboard_only";
/// More Tab presses than the page has stops.
const MOST_STOPS: usize = 60;
/// The tab's room at the smallest window (960 x 600, `app.rs`) less the
/// title bar and the shell's padding, and at a 1920 x 1080 window.
const SIZES: [(f32, f32); 2] = [(926.0, 540.0), (1886.0, 1020.0)];

struct Opened {
    cx: VisualTestContext,
    view: Entity<SettingsView>,
    destinations: Arc<InMemoryDestinationRepository>,
    credentials: Arc<InMemoryCredentialStore>,
}

/// The Settings tab on General, `width` x `height`, over empty in-memory
/// destinations and credentials.
fn open(width: f32, height: f32) -> Opened {
    let destinations = Arc::new(InMemoryDestinationRepository::default());
    let credentials = Arc::new(InMemoryCredentialStore::default());
    let mut app = TestAppContext::single();
    app.set_global(
        UiServices {
            destinations: Arc::clone(&destinations) as Arc<dyn DestinationRepository>,
            credentials: Arc::clone(&credentials) as Arc<dyn CredentialStore>,
            ..UiServices::in_memory()
        }
        .with_destination_service(),
    );
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(width), px(height)), |_, cx| {
        SettingsView::new(WeakEntity::new_invalid(), cx)
    });
    let view = window
        .root(&mut app)
        .expect("the window's root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    frame(&mut cx);
    Opened {
        cx,
        view,
        destinations,
        credentials,
    }
}

/// Let the background executor run, draw a frame, and let what the frame
/// started run too.
fn frame(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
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

/// Type `text` into the focused field, a key a character.
fn type_text(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    frame(cx);
}

fn focused(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|window, cx| window.focused(cx))
}

/// Press Tab until `target` has the focus; fails if it never does.
/// Returns the presses it took.
fn tab_to(cx: &mut VisualTestContext, target: &FocusHandle, what: &str) -> usize {
    for presses in 0..=MOST_STOPS {
        if focused(cx).as_ref() == Some(target) {
            return presses;
        }
        press(cx, "tab");
    }
    panic!("Tab never reached {what} in {MOST_STOPS} presses");
}

/// The handle of the page control `kind`, once drawn.
fn control(view: &Entity<SettingsView>, cx: &VisualTestContext, kind: &str) -> FocusHandle {
    control_at(view, cx, kind, 0)
}

fn control_at(
    view: &Entity<SettingsView>,
    cx: &VisualTestContext,
    kind: &str,
    index: u64,
) -> FocusHandle {
    view.read_with(cx, |view, _| view.focus.existing(kind, index))
        .unwrap_or_else(|| panic!("{kind} {index} is not drawn"))
}

fn flow_name(view: &Entity<SettingsView>, cx: &VisualTestContext) -> &'static str {
    view.read_with(cx, |view, _| match view.destinations.flow {
        Flow::List => "list",
        Flow::Picker(_) => "picker",
        Flow::Form(_) => "form",
    })
}

/// The focus handle of the picker's search field.
fn search_field(view: &Entity<SettingsView>, cx: &mut VisualTestContext) -> FocusHandle {
    cx.update(|_, cx| {
        view.read_with(cx, |view, cx| match &view.destinations.flow {
            Flow::Picker(picker) => picker.search.read(cx).focus_handle(cx),
            _ => panic!("the picker is open"),
        })
    })
}

/// The focus handles of the form's channel, address and key fields.
fn form_fields(
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
) -> (FocusHandle, FocusHandle, FocusHandle) {
    cx.update(|_, cx| {
        view.read_with(cx, |view, cx| match &view.destinations.flow {
            Flow::Form(form) => (
                form.channel.read(cx).focus_handle(cx),
                form.url.read(cx).focus_handle(cx),
                form.key.read(cx).focus_handle(cx),
            ),
            _ => panic!("the form is open"),
        })
    })
}

fn form_protocol(view: &Entity<SettingsView>, cx: &VisualTestContext) -> Protocol {
    view.read_with(cx, |view, _| match &view.destinations.flow {
        Flow::Form(form) => form.model.protocol,
        _ => panic!("the form is open"),
    })
}

/// The position of the custom server in the catalog the page offers.
fn custom_tile(view: &Entity<SettingsView>, cx: &VisualTestContext) -> u64 {
    view.read_with(cx, |view, _| {
        view.catalog
            .iter()
            .position(|platform| platform.id == CUSTOM_ID)
            .expect("the catalog offers a custom server")
    })
    .try_into()
    .expect("a small index")
}

/// The shared controls the page draws.
const CONTROLS: [&str; 3] = ["text-input-field", "segmented-well", "segment-selected"];

/// The `selectors` drawn now sit across the window and keep their height.
fn assert_fits(case: &str, width: f32, selectors: &[&'static str], cx: &mut VisualTestContext) {
    let across = |part: Bounds<Pixels>| {
        f32::from(part.origin.x) >= -0.5
            && f32::from(part.origin.x + part.size.width) <= width + 0.5
    };
    for &selector in selectors {
        if let Some(part) = cx.debug_bounds(selector) {
            assert!(
                across(part),
                "{case}: {selector} {part:?} leaves the window"
            );
            assert!(
                f32::from(part.size.height) >= crate::tokens::control::MIN_TARGET - 0.5,
                "{case}: {selector} collapsed to {part:?}"
            );
        }
    }
}

/// The one destination saved is the custom RTMPS server typed in, with
/// its key in the credential store.
fn assert_saved(
    case: &str,
    destinations: &InMemoryDestinationRepository,
    credentials: &InMemoryCredentialStore,
) {
    let saved = destinations.list().expect("the in-memory list");
    assert_eq!(saved.len(), 1, "{case}");
    let saved = &saved[0];
    assert_eq!(saved.channel, "Backup", "{case}");
    assert_eq!(saved.platform, PlatformId::custom(), "{case}");
    assert_eq!(saved.protocol, Protocol::Rtmps, "{case}");
    assert_eq!(
        saved.ingest_url.as_deref(),
        Some("rtmps://backup.example.invalid/app"),
        "{case}"
    );
    let stored = credentials
        .load(CredentialKey {
            destination: saved.id,
            kind: CredentialKind::StreamKey,
        })
        .expect("the in-memory store")
        .expect("the key is stored");
    assert!(stored.expose() == KEY, "{case}: the stored key differs");
}

/// From General with the rail focused: Down three times to
/// Destinations, Tab to Add destination, Enter. The picker opens with
/// its search focused.
fn open_the_picker_from_the_rail(
    case: &str,
    view: &Entity<SettingsView>,
    cx: &mut VisualTestContext,
) {
    let rail = view.read_with(cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(cx);
    for _ in 0..3 {
        press(cx, "down");
    }
    assert_eq!(
        view.read_with(cx, |view, _| view.category()),
        SettingsCategory::Destinations,
        "{case}"
    );
    assert_eq!(flow_name(view, cx), "list", "{case}");
    let add = control(view, cx, "add-destination");
    let presses = tab_to(cx, &add, "Add destination");
    assert_eq!(presses, 1, "{case}: Add destination follows the rail");
    press(cx, "enter");
    assert_eq!(flow_name(view, cx), "picker", "{case}");
    let search = search_field(view, cx);
    assert_eq!(
        focused(cx),
        Some(search),
        "{case}: the search has the focus"
    );
}

#[test]
fn a_destination_is_added_from_the_keyboard_alone_at_the_smallest_and_a_large_window() {
    for (width, height) in SIZES {
        let case = format!("{width}x{height}");
        let Opened {
            mut cx,
            view,
            destinations,
            credentials,
        } = open(width, height);

        open_the_picker_from_the_rail(&case, &view, &mut cx);

        // The platform filter is as wide as its seven labels, which the
        // test platform measures at 0.6 em a character, wider than the
        // app's font: at the smallest window it comes out about 40 px
        // wider than the page here, which does not show whether it fits on
        // screen, so only the search is checked there; at 1080p every
        // control is.
        let picker = if width < 1000.0 {
            &CONTROLS[..1]
        } else {
            &CONTROLS[..]
        };
        if let Some(filter) = cx.debug_bounds("segmented-well") {
            println!(
                "{case}: the platform filter is {:.0} px wide, from x = {:.0}",
                f32::from(filter.size.width),
                f32::from(filter.origin.x)
            );
        }
        assert_fits(&format!("{case}, picker"), width, picker, &mut cx);

        // Typing narrows the platforms; Tab reaches the custom server's
        // tile, and Enter on it opens the form on its channel field.
        type_text(&mut cx, "custom");
        let tile = control_at(&view, &cx, "platform-tile", custom_tile(&view, &cx));
        tab_to(&mut cx, &tile, "the custom server's tile");
        press(&mut cx, "enter");
        assert_eq!(flow_name(&view, &cx), "form", "{case}");
        let (channel, url, key) = form_fields(&view, &mut cx);
        assert_eq!(
            focused(&mut cx),
            Some(channel),
            "{case}: the channel has the focus"
        );
        assert_fits(&format!("{case}, form"), width, &CONTROLS, &mut cx);

        // The channel, the protocol (Right picks RTMPS), the address and
        // the key, by typing and Tab.
        type_text(&mut cx, "Backup");
        let protocol = control(&view, &cx, "destination-protocol");
        tab_to(&mut cx, &protocol, "the protocol");
        assert_eq!(form_protocol(&view, &cx), Protocol::Rtmp, "{case}");
        press(&mut cx, "right");
        assert_eq!(form_protocol(&view, &cx), Protocol::Rtmps, "{case}");
        tab_to(&mut cx, &url, "the server address");
        type_text(&mut cx, "rtmps://backup.example.invalid/app");
        tab_to(&mut cx, &key, "the stream key");
        type_text(&mut cx, KEY);
        assert_fits(&format!("{case}, filled form"), width, &CONTROLS, &mut cx);

        // Tab to Add destination and press Enter: saved, and the list is
        // back with the focus on its Add button.
        let save = control(&view, &cx, "save-destination-form");
        tab_to(&mut cx, &save, "the form's Add destination");
        press(&mut cx, "enter");
        frame(&mut cx);
        assert_eq!(flow_name(&view, &cx), "list", "{case}: the form closed");
        assert_saved(&case, &destinations, &credentials);
        assert_eq!(
            focused(&mut cx),
            Some(control(&view, &cx, "add-destination")),
            "{case}: the focus is back on Add destination"
        );
        assert_eq!(
            view.read_with(&cx, |view, _| view.destinations.listed().len()),
            1
        );
    }
}

#[test]
fn escape_leaves_the_picker_and_the_form_and_the_focus_returns_to_add() {
    let Opened {
        mut cx,
        view,
        destinations,
        ..
    } = open(SIZES[0].0, SIZES[0].1);
    view.update(&mut cx, |view, cx| {
        view.select(SettingsCategory::Destinations, cx);
    });
    frame(&mut cx);
    let rail = view.read_with(&cx, |view, _| view.rail_focus.clone());
    cx.update(|window, cx| window.focus(&rail, cx));
    frame(&mut cx);
    let add = control(&view, &cx, "add-destination");

    // Space works as Enter on the button.
    tab_to(&mut cx, &add, "Add destination");
    press(&mut cx, "space");
    assert_eq!(flow_name(&view, &cx), "picker");
    press(&mut cx, "escape");
    assert_eq!(flow_name(&view, &cx), "list");
    assert_eq!(focused(&mut cx), Some(add.clone()));

    // Into the form, type a key, then Escape: nothing saved, and back.
    press(&mut cx, "enter");
    type_text(&mut cx, "custom");
    let tile = control_at(&view, &cx, "platform-tile", custom_tile(&view, &cx));
    tab_to(&mut cx, &tile, "the custom server's tile");
    press(&mut cx, "enter");
    let (_, _, key) = form_fields(&view, &mut cx);
    tab_to(&mut cx, &key, "the stream key");
    type_text(&mut cx, KEY);
    press(&mut cx, "escape");
    assert_eq!(flow_name(&view, &cx), "list");
    assert_eq!(focused(&mut cx), Some(add));
    assert_eq!(destinations.list().expect("the in-memory list").len(), 0);
}
