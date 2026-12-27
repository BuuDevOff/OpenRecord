//! How often each preview draws (ADR-0372): as often as the encoder of
//! the canvas it shows is given a picture by Record and Go Live.
//!
//! That is the frame rate of the canvas in Settings > Video, which the
//! program is composed, paced and encoded at, or the lower one the
//! encoder of the processor takes of it (ADR-0321). A stream with an
//! encode of its own may be slower (ADR-0321): it does not slow the
//! preview, since the canvas is recorded at its own rate all the same.
//!
//! Which encoder is used is asked without waiting and without probing:
//! until the program has chosen one, the rate is the canvas's.

use std::sync::{Arc, OnceLock};

use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;
use openrecord_application::services::program_preview::rate::{
    rates_on, PreviewedCanvas, RateSource,
};
use openrecord_domain::canvas::CanvasSet;

/// The encoder of the app's program, once it is wired: the previews are
/// made before it.
#[derive(Default)]
pub(crate) struct ProgramEncoding(OnceLock<Arc<dyn OutputEncoderSource>>);

impl ProgramEncoding {
    /// Read `encoder` from now on; only the first one handed over is.
    pub(crate) fn follow(&self, encoder: &Arc<dyn OutputEncoderSource>) {
        if self.0.set(Arc::clone(encoder)).is_err() {
            tracing::debug!("the previews already follow a program's encoder");
        }
    }
}

/// The encoder of the app's program, read by every preview.
pub(crate) fn program_encoding() -> &'static Arc<ProgramEncoding> {
    static ENCODING: OnceLock<Arc<ProgramEncoding>> = OnceLock::new();
    ENCODING.get_or_init(Arc::default)
}

/// The rates of a preview of `canvas`, one of the canvases kept in
/// `preferences` (the standard ones when none are), as `encoding` encodes
/// it.
pub(crate) fn rates_of(
    preferences: Arc<dyn PreferencesStore>,
    canvas: PreviewedCanvas,
    encoding: Arc<ProgramEncoding>,
) -> RateSource {
    Arc::new(move || {
        // Unread, the preview keeps the rate it has.
        let set = preferences.canvas_set().ok()?;
        rates_on(&set.unwrap_or_else(CanvasSet::standard), canvas, |rate| {
            encoding
                .0
                .get()
                .map_or(rate, |encoder| encoder.encoded_rate(rate))
        })
    })
}

#[cfg(test)]
#[path = "rate_tests.rs"]
mod tests;
