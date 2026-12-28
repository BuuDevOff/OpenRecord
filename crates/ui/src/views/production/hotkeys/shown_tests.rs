//! The keys the Production tab's controls name follow the shortcuts the
//! user bound (ADR-0160): `aria-keyshortcuts`, the Record description
//! and the status line's hints, checked in a headless window with a
//! screen reader attached (ADR-0040).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use gpui::{px, size, TestAppContext, VisualTestContext, Window};
use openrecord_application::ports::preferences::HotkeyOverrides;
use openrecord_application::ports::recorder::{
    RecordedFile, Recorder, RecorderError, RecorderStatus,
};

use super::{set_shortcuts, shortcut_table, shown_shortcut, ShortcutTable};
use crate::services::UiServices;
use crate::theme::{Appearance, ThemeSettings};
use crate::views::a11y_audit;
use crate::views::production::actions::{CHAT, PERFORMANCE, RECORD};
use crate::views::production::controls::Hint;
use crate::views::production::scenes::keys::{aria_shortcut, shortcut_label};
use crate::views::production::ProductionView;

/// One display frame at 60 Hz.
const FRAME: Duration = Duration::from_micros(16_667);

fn frames(cx: &mut VisualTestContext, count: u32) {
    for _ in 0..count {
        cx.executor().advance_clock(FRAME);
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
        cx.run_until_parked();
    }
}

/// A recorder ready to record, so that Record describes what it does.
struct ReadyRecorder;

impl Recorder for ReadyRecorder {
    fn status(&self) -> RecorderStatus {
        RecorderStatus::Ready {
            setup: "Primary display.".into(),
            last: None,
            problem: None,
        }
    }

    fn start(&self) -> Result<PathBuf, RecorderError> {
        Err(RecorderError::Busy)
    }

    fn stop(&self) -> Result<RecordedFile, RecorderError> {
        Err(RecorderError::NotRecording)
    }
}

/// Production at 1440 x 900 over in-memory services and a ready
/// recorder, with a screen reader attached.
fn open() -> (VisualTestContext, gpui::Entity<ProductionView>) {
    let mut app = TestAppContext::single();
    let services = UiServices {
        recorder: Arc::new(ReadyRecorder),
        ..UiServices::in_memory()
    };
    services.scenes.service.add_scene(None).unwrap();
    app.set_global(services);
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1440.0), px(900.0)), |_, cx| ProductionView::new(cx));
    let view = window.root(&mut app).expect("the window holds Production");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    cx.run_until_parked();
    cx.simulate_accessibility_activation();
    frames(&mut cx, 10);
    (cx, view)
}

/// Every node that names keys, by element and source, with those keys.
fn named_keys(cx: &mut VisualTestContext) -> Vec<(String, String)> {
    a11y_audit::tree(cx)
        .nodes
        .into_iter()
        .filter_map(|node| {
            let keys = node.shortcut?;
            Some((format!("{} at {}", node.element, node.source), keys))
        })
        .collect()
}

/// New keys for every shortcut of the tab: Ctrl+Alt (Cmd+Control on
/// macOS) with a letter, each one checked against the table as it grows.
fn every_shortcut_moved(cx: &mut VisualTestContext) -> HotkeyOverrides {
    cx.update(|_, cx| {
        let modifiers = if cfg!(target_os = "macos") {
            "ctrl-cmd-"
        } else {
            "ctrl-alt-"
        };
        let mut letters = ('a'..='z').map(|letter| format!("{modifiers}{letter}"));
        let mut table = shortcut_table(cx);
        let ids: Vec<&str> = table.rows().iter().map(|row| row.id).collect();
        for id in ids {
            let overrides = letters
                .by_ref()
                .find_map(|keys| table.with(id, &keys).ok())
                .expect("a free letter for every shortcut");
            table = ShortcutTable::new(&overrides);
        }
        let mut overrides = HotkeyOverrides::new();
        for row in table.rows() {
            assert!(table.is_changed(row.id), "{} kept its keys", row.id);
            let keys = table.keys(row.id).expect("a row of the tab");
            assert!(overrides.set(row.id, keys));
        }
        overrides
    })
}

#[test]
fn every_control_names_the_keys_bound_now_not_the_defaults() {
    let (mut cx, _view) = open();
    let before = named_keys(&mut cx);
    let defaults: Vec<(String, String, &str)> = cx.update(|_, cx| {
        shortcut_table(cx)
            .rows()
            .iter()
            .map(|row| (row.default.clone(), aria_shortcut(&row.default), row.id))
            .collect()
    });
    // Record, the chat, the performance panel, the mixer and preview
    // only are on screen from the start.
    let named_defaults: Vec<&(String, String)> = before
        .iter()
        .filter(|(_, keys)| defaults.iter().any(|(_, aria, _)| aria == keys))
        .collect();
    assert!(
        named_defaults.len() >= 5,
        "the tab's controls name their keys: {before:?}"
    );

    let overrides = every_shortcut_moved(&mut cx);
    cx.update(|_, cx| set_shortcuts(cx, &overrides));
    frames(&mut cx, 3);
    let after = named_keys(&mut cx);

    for (element, old) in named_defaults {
        let (default, _, id) = defaults
            .iter()
            .find(|(_, aria, _)| aria == old)
            .expect("a default of the tab");
        let new = aria_shortcut(overrides.get(id).expect("every shortcut moved"));
        let now = after
            .iter()
            .find(|(drawn, _)| drawn == element)
            .map(|(_, keys)| keys.as_str());
        assert_eq!(
            now,
            Some(new.as_str()),
            "{element} named {default} and should name the new keys"
        );
    }
}

#[test]
fn the_record_description_and_the_hover_hints_name_the_keys_bound_now() {
    let (mut cx, view) = open();
    let overrides = every_shortcut_moved(&mut cx);
    cx.update(|_, cx| set_shortcuts(cx, &overrides));
    frames(&mut cx, 3);

    let record = cx.update(|_, cx| shown_shortcut(cx, RECORD));
    assert_ne!(record.label.as_ref(), RECORD.label);
    let new_record = shortcut_label(
        overrides
            .get("production::ToggleRecord")
            .expect("Record moved"),
    );
    assert_eq!(record.label.as_ref(), new_record);
    let tree = a11y_audit::tree(&mut cx);
    let described = tree
        .nodes
        .iter()
        .find(|node| node.element.contains("record") && node.role == "Button")
        .and_then(|node| node.description.clone())
        .expect("Record has a description");
    assert!(described.contains(&new_record), "{described}");
    assert!(!described.contains(RECORD.label), "{described}");

    for (hint, shortcut) in [(Hint::Chat, CHAT), (Hint::Readout, PERFORMANCE)] {
        let label = cx.update(|_, cx| shown_shortcut(cx, shortcut).label);
        view.update(&mut cx, |view, cx| view.hover(hint, true, cx));
        frames(&mut cx, 1);
        let status = a11y_audit::tree(&mut cx)
            .nodes
            .into_iter()
            .find(|node| node.role == "Status" && node.element.contains("transport-status"))
            .and_then(|node| node.label)
            .expect("the status line is named by its sentence");
        assert!(status.contains(label.as_ref()), "{status}");
        assert!(!status.contains(shortcut.label), "{status}");
        view.update(&mut cx, |view, cx| view.hover(hint, false, cx));
    }
}
