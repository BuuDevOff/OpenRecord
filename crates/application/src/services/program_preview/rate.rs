//! How often a preview draws (ADR-0372): as often as the encoder of the
//! canvas it shows is given a picture.
//!
//! The rate is not a number of the preview's. It comes from a
//! [`RateSource`], read when the preview starts and every [`READ_EVERY`]
//! while it runs, so a rate changed in Settings is followed without a
//! restart. [`rates_on`] reads it from the canvas set.
//!
//! The display the preview's own window is on limits it
//! ([`PreviewRates::shown_at`]): a picture it cannot show is not drawn.

use std::sync::Arc;
use std::time::Duration;

use openrecord_domain::canvas::{CanvasSet, ConfiguredCanvas};
use openrecord_domain::ids::CanvasId;
use openrecord_domain::studio::StudioCanvas;
use openrecord_media_core::FrameRate;

/// How often a running preview reads its rates again.
pub(super) const READ_EVERY: Duration = Duration::from_millis(100);

/// The rates of one preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewRates {
    /// Pictures a second the preview draws.
    pub drawn: FrameRate,
    /// Pictures a second its captures are asked for: the same for every
    /// preview, so that they share one capture of a source whatever their
    /// own rates (ADR-0194). Never slower than `drawn`.
    pub captured: FrameRate,
}

impl PreviewRates {
    /// Drawn and captured at `rate`.
    #[must_use]
    pub const fn both(rate: FrameRate) -> Self {
        Self {
            drawn: rate,
            captured: rate,
        }
    }

    /// The same, on a display that shows `refresh` pictures a second: no
    /// more than that are drawn, nor captured for it. Where the display's
    /// rate is not known, these rates alone count.
    #[must_use]
    pub fn shown_at(self, refresh: Option<FrameRate>) -> Self {
        let Some(refresh) = refresh.filter(|refresh| refresh.is_valid()) else {
            return self;
        };
        let limited = |rate| {
            if outruns(rate, refresh) {
                refresh
            } else {
                rate
            }
        };
        Self {
            drawn: limited(self.drawn),
            captured: limited(self.captured),
        }
    }
}

/// Whether `rate` is faster than a display of `refresh`, and not its nearly
/// equal: 60 on a display of 59.94, which Windows may also call 59, is
/// drawn at 60, whose one picture too many a quarter of a minute nobody
/// sees.
fn outruns(rate: FrameRate, refresh: FrameRate) -> bool {
    let cross = |a: FrameRate, b: FrameRate| u64::from(a.num) * u64::from(b.den);
    // More than 2 % faster.
    cross(rate, refresh).saturating_mul(100) > cross(refresh, rate).saturating_mul(102)
}

/// Reads the rates of a preview; `None` while they cannot be read, and the
/// preview keeps those it has. Called on the preview's thread.
pub type RateSource = Arc<dyn Fn() -> Option<PreviewRates> + Send + Sync>;

/// The canvas a preview shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewedCanvas {
    /// The first enabled canvas a canvas of the studio stands for.
    Studio(StudioCanvas),
    /// One canvas of the set.
    Canvas(CanvasId),
}

/// The rates of a preview of `canvas` on `set`, a canvas of a rate being
/// encoded at `encoded` of it. A canvas that is not on, which nothing
/// encodes, is previewed at the rate of the first that is, the program's.
/// `None` when no canvas is on.
#[must_use]
pub fn rates_on(
    set: &CanvasSet,
    canvas: PreviewedCanvas,
    encoded: impl Fn(FrameRate) -> FrameRate,
) -> Option<PreviewRates> {
    let rate_of = |canvas: &ConfiguredCanvas| encoded(canvas.settings().frame_rate);
    let shown = set.enabled().find(|on| match canvas {
        PreviewedCanvas::Studio(studio) => StudioCanvas::of_mode(on.settings().mode) == studio,
        PreviewedCanvas::Canvas(id) => on.id() == id,
    });
    let drawn = rate_of(shown.or_else(|| set.enabled().next())?);
    let captured =
        set.enabled().map(rate_of).fold(
            drawn,
            |fastest, rate| {
                if rate.exceeds(fastest) {
                    rate
                } else {
                    fastest
                }
            },
        );
    Some(PreviewRates { drawn, captured })
}
