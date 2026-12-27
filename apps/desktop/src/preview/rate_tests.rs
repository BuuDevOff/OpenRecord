//! The rate each preview of the app draws at, from the canvases kept in
//! memory: nothing is captured, drawn or probed.

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::services::encoder_settings::output::OutputEncoder;
use openrecord_application::services::program_preview::rate::PreviewRates;
use openrecord_domain::ids::CanvasId;
use openrecord_domain::studio::StudioCanvas;
use openrecord_media_core::FrameRate;

use super::*;

const PC: CanvasId = CanvasId::from_raw(1);
const MOBILE: CanvasId = CanvasId::from_raw(2);

fn fps(num: u32) -> FrameRate {
    FrameRate { num, den: 1 }
}

/// Keeps the standard canvases, both on, at `pc` and `mobile`.
fn keep(preferences: &InMemoryPreferencesStore, pc: u32, mobile: u32) {
    let mut set = CanvasSet::standard();
    set.set_enabled(MOBILE, true).unwrap();
    set.set_frame_rate(PC, fps(pc)).unwrap();
    set.set_frame_rate(MOBILE, fps(mobile)).unwrap();
    preferences.save_canvas_set(Some(&set)).unwrap();
}

/// An encoder that takes 30 pictures a second at most.
struct Slow;

impl OutputEncoderSource for Slow {
    fn output_encoder(&self) -> Option<OutputEncoder> {
        panic!("a preview never makes the program look for an encoder")
    }

    fn encoded_rate(&self, canvas: FrameRate) -> FrameRate {
        if canvas.exceeds(FrameRate::FPS_30) {
            FrameRate::FPS_30
        } else {
            canvas
        }
    }
}

#[test]
fn a_preview_has_the_rate_its_canvas_has_now() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    let of = |canvas| rates_of(Arc::clone(&preferences) as _, canvas, Arc::default());
    let pc = of(PreviewedCanvas::Studio(StudioCanvas::Pc));
    let mobile = of(PreviewedCanvas::Studio(StudioCanvas::Mobile));
    let projector = of(PreviewedCanvas::Canvas(MOBILE));
    assert_eq!(pc(), Some(PreviewRates::both(FrameRate::FPS_60)));
    for (fast, slow) in [(60, 30), (144, 60), (240, 24)] {
        keep(&preferences, fast, slow);
        assert_eq!(pc(), Some(PreviewRates::both(fps(fast))));
        // One capture of a source for both, at the faster rate.
        let slower = PreviewRates {
            drawn: fps(slow),
            captured: fps(fast),
        };
        assert_eq!(mobile(), Some(slower));
        assert_eq!(projector(), Some(slower));
    }
}

#[test]
fn a_preview_follows_an_encoder_that_takes_fewer_pictures() {
    let preferences = Arc::new(InMemoryPreferencesStore::default());
    keep(&preferences, 144, 24);
    let encoding = Arc::new(ProgramEncoding::default());
    let of = |canvas| rates_of(Arc::clone(&preferences) as _, canvas, Arc::clone(&encoding));
    let pc = of(PreviewedCanvas::Studio(StudioCanvas::Pc));
    let mobile = of(PreviewedCanvas::Studio(StudioCanvas::Mobile));
    assert_eq!(pc().unwrap().drawn, fps(144), "not chosen yet");
    encoding.follow(&(Arc::new(Slow) as Arc<dyn OutputEncoderSource>));
    assert_eq!(pc(), Some(PreviewRates::both(fps(30))));
    assert_eq!(mobile().unwrap().drawn, fps(24));
}
