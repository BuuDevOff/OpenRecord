//! The sentences about Record and Go Live follow the services.

use std::sync::Arc;

use gpui::{px, size, Entity, TestAppContext, VisualTestContext, WeakEntity, Window};
use openrecord_application::ports::recorder::RecordingSelection;
use openrecord_application::services::encoder_settings::output::OutputEncoder;
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;

use super::*;
use crate::adaptive::tests::{service, FakeOutputs};
use crate::locale::{text, Language};
use crate::theme::{Appearance, ThemeSettings};
use crate::views::settings::{SettingsCategory, SettingsView};

/// The facts of a path that draws the canvases and shares its encoder,
/// or does neither.
fn path(whole: bool) -> ProgramFacts {
    ProgramFacts {
        draws_canvases: whole,
        encodes_small: false,
        shares_encoder: whole,
    }
}

/// A source that knows the facts only.
struct Says(ProgramFacts);

impl OutputEncoderSource for Says {
    fn output_encoder(&self) -> Option<OutputEncoder> {
        None
    }

    fn program_facts(&self) -> Option<ProgramFacts> {
        Some(self.0)
    }
}

/// The page of `category` drawn over `services` on a computer of `facts`.
fn page(
    category: SettingsCategory,
    facts: ProgramFacts,
    services: UiServices,
) -> VisualTestContext {
    shown(category, facts, services).1
}

/// [`page`], with its view.
fn shown(
    category: SettingsCategory,
    facts: ProgramFacts,
    services: UiServices,
) -> (Entity<SettingsView>, VisualTestContext) {
    let mut app = TestAppContext::single();
    app.set_global(UiServices {
        output_encoder: Arc::new(Says(facts)),
        ..services
    });
    app.set_global(Appearance {
        settings: ThemeSettings::default(),
    });
    let window = app.open_window(size(px(1200.0), px(4000.0)), |_, cx| {
        let mut view = SettingsView::new(WeakEntity::new_invalid(), cx);
        view.select(category, cx);
        view
    });
    let view = window.root(&mut app).expect("the root is the view");
    let mut cx = VisualTestContext::from_window(window.into(), &app);
    // What a frame asks for is read, then drawn by the next.
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(Window::simulate_next_frame);
    }
    (view, cx)
}

#[test]
fn a_canvas_the_software_encoder_does_not_record_is_said_under_the_choice() {
    for chosen in RecordedCanvases::ALL {
        for whole in [false, true] {
            let services = UiServices::in_memory();
            services
                .preferences
                .save_recording_selection(Some(&RecordingSelection {
                    canvases: chosen,
                    ..RecordingSelection::default()
                }))
                .expect("kept in memory");
            let mut cx = page(SettingsCategory::Recording, path(whole), services);
            assert_eq!(
                cx.debug_bounds("recording-selection-pc-only").is_some(),
                !whole && chosen != RecordedCanvases::Pc,
                "{chosen:?}, canvases drawn: {whole}"
            );
        }
    }
    assert_eq!(canvases_not_recorded(None, RecordedCanvases::Both), None);
}

#[test]
fn the_replay_says_when_a_recording_does_not_fill_it() {
    for whole in [false, true] {
        let mut cx = page(
            SettingsCategory::Recording,
            path(whole),
            UiServices::in_memory(),
        );
        assert_eq!(
            cx.debug_bounds("recording-replay-stream-only").is_some(),
            !whole,
            "one encoder: {whole}"
        );
    }
    assert_eq!(replay_source(None), None);
}

#[test]
fn the_adaptive_section_offers_no_bitrate_the_encoder_cannot_change() {
    for whole in [false, true] {
        let services = UiServices::in_memory();
        let outputs = Arc::new(FakeOutputs::default());
        let policy = service(Arc::clone(&services.preferences), &outputs);
        let (view, cx) = shown(
            SettingsCategory::Advanced,
            path(whole),
            UiServices {
                adaptive: Some(policy),
                ..services
            },
        );
        let offered = |id| view.read_with(&cx, |view, _| view.focus.existing(id, 0).is_some());
        assert!(offered("adaptive-switch"), "the preview still adapts");
        for id in ["adaptive-recording", "adaptive-floor"] {
            assert_eq!(offered(id), whole, "{id}");
        }
    }
    assert!(!stream_bitrate_fixed(None));
}

#[test]
fn each_path_has_its_own_sentences() {
    let facts = [None, Some(path(false)), Some(path(true))];
    for language in Language::ALL {
        for of in [recorded_picture, canvases_used] {
            let said = facts.map(|facts| text(of(facts), language));
            assert!(said.iter().all(|line| line.ends_with('.')), "{said:?}");
            assert_ne!(said[0], said[1]);
            assert_ne!(said[1], said[2]);
            assert_ne!(said[0], said[2]);
        }
    }
    let said = |facts| text(canvases_used(facts), Language::English);
    assert!(said(Some(path(true))).contains("draw these canvases"));
    assert!(said(Some(path(false))).contains("do not draw these canvases"));
    // The software encoder draws them too, smaller.
    let small = ProgramFacts {
        encodes_small: true,
        shares_encoder: false,
        ..path(true)
    };
    assert_eq!(recorded_picture(Some(small)), Key::RecordingFactScene);
    for language in Language::ALL {
        assert!(text(canvases_used(Some(small)), language).contains("640"));
    }
    assert_eq!(encoder_shared(None), None);
    assert_eq!(encoder_shared(Some(path(true))), Some(Key::StatusShared));
    assert_eq!(encoder_shared(Some(path(false))), Some(Key::StatusSeparate));
}

#[test]
fn the_facts_come_from_the_services() {
    let mut app = TestAppContext::single();
    assert_eq!(app.update(|cx| current(cx)), None);
    app.set_global(UiServices::in_memory());
    assert_eq!(app.update(|cx| current(cx)), None);
    for whole in [false, true] {
        app.set_global(UiServices {
            output_encoder: Arc::new(Says(path(whole))),
            ..UiServices::in_memory()
        });
        assert_eq!(app.update(|cx| current(cx)), Some(path(whole)));
    }
}
