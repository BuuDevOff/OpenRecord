//! The graphics device of the previews, made beside the rest of a start
//! (ADR-0487).
//!
//! The first device a process makes loads the driver of the graphics card,
//! tens of milliseconds of work. The window's own device was that first
//! one, made once everything else of the start was done, and the previews'
//! came after it. Made first, on a thread of its own, the previews' device
//! has the driver loaded while the main thread reads the settings; the
//! window's then finds it there. No device more is made: the previews take
//! this one.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::services::startup_trace::mark;
use openrecord_gpu::d3d11::{AdapterPreference, D3d11Device};
use tracing::debug;

/// How long the device is kept for previews that do not come: long enough
/// for the slowest start, after which it is given back.
const KEPT_FOR: Duration = Duration::from_secs(15);

/// Make the device the previews share on `card`, on a thread that keeps it
/// until the previews have it. Waits for nothing. A card that makes none is
/// left for the previews to find, which draw without one.
pub(crate) fn make(card: AdapterPreference) {
    let spawned = std::thread::Builder::new()
        .name("openrecord-graphics-start".into())
        .spawn(move || keep(card, KEPT_FOR));
    if let Err(error) = spawned {
        debug!(%error, "the graphics device is made with the first preview");
    }
}

fn keep(card: AdapterPreference, most: Duration) {
    let device = match D3d11Device::shared(card) {
        Ok(device) => device,
        Err(error) => {
            debug!(%error, "no graphics device at the start");
            return;
        }
    };
    mark("graphics driver loaded");
    // Looked at seldom: the start is over in a second or two.
    let looks = Duration::from_millis(500).min(most);
    let mut left = most;
    while Arc::strong_count(&device) == 1 && !left.is_zero() {
        std::thread::sleep(looks.min(left));
        left = left.saturating_sub(looks);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    /// The one test on this card of the software device, which the other
    /// tests of this program share under its name.
    const CARD: AdapterPreference = AdapterPreference::Warp;

    #[test]
    fn the_previews_take_the_device_made_at_the_start() {
        let began = Instant::now();
        let keeper = std::thread::spawn(|| keep(CARD, Duration::from_secs(600)));
        let taken = loop {
            if let Some(device) = D3d11Device::shared_now(CARD) {
                break device;
            }
            assert!(began.elapsed() < Duration::from_secs(60), "no device");
            std::thread::sleep(Duration::from_millis(1));
        };
        let shared = D3d11Device::shared(CARD).unwrap();
        assert_eq!(shared.id(), taken.id(), "one device, not two");
        // Taken, it is the previews' alone.
        keeper.join().unwrap();
    }

    #[test]
    fn a_device_nobody_takes_is_given_back() {
        let began = Instant::now();
        keep(CARD, Duration::from_millis(20));
        assert!(began.elapsed() < Duration::from_secs(60));
    }
}
