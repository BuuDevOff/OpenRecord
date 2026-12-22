//! The sentences about Record and Go Live follow the services.

use std::sync::Arc;

use gpui::TestAppContext;
use openrecord_application::services::encoder_settings::output::OutputEncoder;
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;

use super::*;
use crate::locale::{text, Language};

/// The facts of a path that draws the canvases and shares its encoder,
/// or does neither.
fn path(whole: bool) -> ProgramFacts {
    ProgramFacts {
        draws_canvases: whole,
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
