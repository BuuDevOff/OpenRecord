//! The rates the recordings of sources need their sources captured at.

use std::sync::{Arc, Mutex, PoisonError};

use openrecord_media_core::FrameRate;

use crate::services::multi_canvas::canvas_capture::FastestRate;

/// The rates asked now, shared between the recordings of sources, which say
/// them, and the captures of the canvases, which open at the fastest.
#[derive(Debug, Clone, Default)]
pub struct CaptureRates(Arc<Mutex<Vec<FrameRate>>>);

impl CaptureRates {
    /// Ask for `rates` from now on.
    pub fn set(&self, rates: Vec<FrameRate>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = rates;
    }

    /// The fastest asked now.
    #[must_use]
    pub fn fastest(&self) -> Option<FrameRate> {
        let rates = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        rates.iter().copied().reduce(faster)
    }

    /// The fastest of these and of `other`, read at each open.
    #[must_use]
    pub fn with(&self, other: FastestRate) -> FastestRate {
        let asked = self.clone();
        Arc::new(move || match (other(), asked.fastest()) {
            (Some(one), Some(two)) => Some(faster(one, two)),
            (one, two) => one.or(two),
        })
    }
}

fn faster(one: FrameRate, two: FrameRate) -> FrameRate {
    if two.exceeds(one) {
        two
    } else {
        one
    }
}
