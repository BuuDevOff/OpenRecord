//! An encoder that did not open, tried again when it is asked something
//! else: counted on a slot, then through the app's own program with
//! Microsoft's software encoder on WARP. No hardware encoder is opened.

use std::cell::Cell;
use std::sync::Arc;

use openrecord_application::services::encoder_settings::encoder_choice::PassedOver;
use openrecord_application::services::program_output::{ProgramLauncher, ProgramRate};
use openrecord_domain::canvas::Size;
use openrecord_gpu::d3d11::AdapterPreference;

use super::super::media_foundation_tests::{program, HARDWARE, SOFTWARE};
use super::super::prepared::{PreparedSlot, SceneDevice};
use super::super::DisplayBackend;
use super::*;

fn on(path: VideoPath) -> Prepared {
    Prepared {
        path,
        device: None,
        display: DisplayBackend::Duplication,
        encoder: None,
        scene_device: SceneDevice::on(AdapterPreference::Warp),
        passed: Vec::new(),
    }
}

/// A canvas `width` wide, asked of the graphics card's encoder.
fn wide(width: u32) -> Asked {
    let (_, config) = HARDWARE.encoder(ProgramRate::Recording);
    Asked {
        config: VideoEncoderConfig { width, ..config },
        then: HARDWARE.rate_control(ProgramRate::Stream { max_kbps: None }),
    }
}

/// A computer whose card's encoder opens up to 4096 pixels wide.
struct Card {
    slot: PreparedSlot,
    tries: Cell<u32>,
}

impl Card {
    /// The path of a start that asks for `width`.
    fn start(&self, width: u32) -> VideoPath {
        let prepared = self.slot.for_ask(
            || on(HARDWARE),
            |_| None,
            |_| Some(wide(width)),
            |first, asked| {
                assert_eq!(first.path, HARDWARE, "the first encoder again");
                self.tries.set(self.tries.get() + 1);
                (asked.config.width > 4096).then(|| on(SOFTWARE))
            },
        );
        if prepared.path == HARDWARE && width > 4096 {
            let next = |_: &Prepared| Some(on(SOFTWARE));
            let ask = |_: &Prepared| Some(wide(width));
            return self.slot.replace(&prepared, ask, next).unwrap().path;
        }
        prepared.path
    }
}

#[test]
fn a_refused_size_put_back_has_the_encoder_tried_once() {
    let card = Card {
        slot: PreparedSlot::default(),
        tries: Cell::new(0),
    };
    assert_eq!(card.start(1920), HARDWARE);
    assert_eq!(card.start(5120), SOFTWARE);
    // The same again tries nothing.
    for _ in 0..3 {
        assert_eq!(card.start(5120), SOFTWARE);
    }
    assert_eq!(card.tries.get(), 0);
    // Another size does, once; then starts of both in turn try nothing.
    for _ in 0..3 {
        assert_eq!(card.start(1920), HARDWARE);
        assert_eq!(card.start(5120), SOFTWARE);
    }
    assert_eq!(card.tries.get(), 1);
    assert_eq!(card.start(7680), SOFTWARE);
    assert_eq!(card.start(7680), SOFTWARE);
    assert_eq!(card.tries.get(), 2);
}

/// An output that joins a pipeline takes its encoder, whatever it asks.
#[test]
fn nothing_is_tried_while_a_pipeline_runs() {
    let card = Card {
        slot: PreparedSlot::default(),
        tries: Cell::new(0),
    };
    assert_eq!(card.start(5120), SOFTWARE);
    let pipeline = card.slot.in_use();
    assert_eq!(card.start(1920), SOFTWARE);
    assert_eq!(card.tries.get(), 0);
    drop(pipeline);
    assert_eq!(card.start(1920), HARDWARE);
    assert_eq!(card.tries.get(), 1);
}

#[test]
fn only_the_last_answers_are_kept() {
    let first = Arc::new(on(HARDWARE));
    let mut refusals = Refusals::of(Arc::clone(&first));
    for width in 0..40 {
        refusals.note(wide(width), Arc::new(on(SOFTWARE)));
        refusals.note(wide(width), Arc::new(on(SOFTWARE)));
    }
    assert_eq!(refusals.answers.len(), KEPT);
    let known = refusals.answer(wide(39), |_, _| panic!("known"));
    assert_eq!(known.path, SOFTWARE);
    let forgotten = refusals.answer(wide(0), |_, _| None);
    assert!(Arc::ptr_eq(&forgotten, &first));
}

/// Settings > Video asks for a canvas Microsoft's encoder refuses, then
/// has the former one back: Record and Go Live are on that encoder again,
/// without the application being started again.
#[test]
fn the_program_is_on_its_encoder_again_once_the_canvas_it_refused_is_changed() {
    let test = "the_program_is_on_its_encoder_again_once_the_canvas_it_refused_is_changed";
    let Some(program) = program(test) else {
        return;
    };
    let store = program.preferences().expect("the canvases are kept");
    let resize = |size| {
        let mut set = store.canvas_set().unwrap().expect("a set");
        let pc = set.canvases()[0].id();
        let settings = openrecord_domain::canvas::CanvasSettings {
            size,
            ..set.canvases()[0].settings()
        };
        set.set_settings(pc, settings).unwrap();
        store.save_canvas_set(Some(&set)).unwrap();
    };
    let start = |rate| {
        let pipeline = program.launch(rate).expect("it starts");
        let path = program.prepared.get().unwrap().path;
        drop(pipeline);
        // Its encoder closes on a thread of its own.
        let closed = (0..500).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            !program.prepared.is_in_use()
        });
        assert!(closed, "the pipeline ended");
        path
    };
    assert_eq!(start(ProgramRate::Recording), SOFTWARE);
    let fine = Size::new(640, 360);
    // Wider than the encoder takes, and not heavy to compose.
    resize(Size::new(8192, 128));
    assert_eq!(start(ProgramRate::Recording), VideoPath::SoftwareAv1);
    assert!(program.fallback_note().is_some());
    assert_eq!(program.path_at_start(), VideoPath::SoftwareAv1);

    resize(fine);
    assert_eq!(program.path_at_start(), SOFTWARE);
    assert_eq!(program.fallback_note(), None, "Settings and Record say so");
    assert_eq!(program.choice_now().unwrap().passed, [] as [PassedOver; 0]);
    let stream = ProgramRate::Stream {
        max_kbps: Some(1_500),
    };
    assert_eq!(start(stream), SOFTWARE);

    resize(Size::new(8192, 128));
    assert_eq!(program.path_at_start(), VideoPath::SoftwareAv1);
}
