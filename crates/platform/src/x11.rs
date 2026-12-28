//! What several modules ask of the X server (ADR-0398): a connection, and
//! the monitors with their refresh rates. The protocol in Rust, so that
//! Open Record starts where no X library is installed.
//!
//! Source: the RandR extension,
//! <https://gitlab.freedesktop.org/xorg/proto/xorgproto/-/blob/master/randrproto.txt>.

use openrecord_application::ports::exposure::FrameRate;
use x11rb::connection::Connection;
use x11rb::errors::ReplyError;
use x11rb::protocol::randr::{ConnectionExt as _, ModeFlag, ModeInfo};
use x11rb::protocol::xproto::Window;
use x11rb::rust_connection::RustConnection;

/// Whether this session is one of Wayland, where the X server, if any,
/// only knows the windows of X11 programs.
pub(crate) fn wayland_session() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

/// A connection to the X server of this session and the number of its
/// default screen; `None` when there is none.
pub(crate) fn connect() -> Option<(RustConnection, usize)> {
    std::env::var_os("DISPLAY").filter(|name| !name.is_empty())?;
    x11rb::connect(None).ok()
}

/// The root window of screen `screen`.
pub(crate) fn root(connection: &RustConnection, screen: usize) -> Option<Window> {
    connection
        .setup()
        .roots
        .get(screen)
        .map(|screen| screen.root)
}

/// A monitor in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Monitor {
    /// Left, top, right and bottom on the root window, the last two
    /// exclusive.
    pub(crate) bounds: [i32; 4],
    /// The rate of its current mode, when the server tells it.
    pub(crate) rate: Option<FrameRate>,
}

impl Monitor {
    /// How many pixels of `other` are on it.
    pub(crate) fn overlap(&self, other: [i32; 4]) -> i64 {
        let [left, top, right, bottom] = self.bounds;
        let side = |low: i32, high: i32| i64::from(high) - i64::from(low);
        let width = side(left.max(other[0]), right.min(other[2])).max(0);
        let height = side(top.max(other[1]), bottom.min(other[3])).max(0);
        width * height
    }
}

/// The monitors of the screen whose root window is `root` (RandR 1.5).
pub(crate) fn monitors(
    connection: &RustConnection,
    root: Window,
) -> Result<Vec<Monitor>, ReplyError> {
    let version = connection.randr_query_version(1, 5)?.reply()?;
    if (version.major_version, version.minor_version) < (1, 5) {
        return Ok(Vec::new());
    }
    let found = connection.randr_get_monitors(root, true)?.reply()?;
    let resources = connection
        .randr_get_screen_resources_current(root)?
        .reply()?;
    let time = resources.config_timestamp;
    let rate_of = |output: u32| -> Option<FrameRate> {
        let output = connection
            .randr_get_output_info(output, time)
            .ok()?
            .reply()
            .ok()?;
        let crtc = connection
            .randr_get_crtc_info(output.crtc, time)
            .ok()?
            .reply()
            .ok()?;
        rate(resources.modes.iter().find(|mode| mode.id == crtc.mode)?)
    };
    Ok(found
        .monitors
        .iter()
        .map(|monitor| {
            let (left, top) = (i32::from(monitor.x), i32::from(monitor.y));
            Monitor {
                bounds: [
                    left,
                    top,
                    left + i32::from(monitor.width),
                    top + i32::from(monitor.height),
                ],
                rate: monitor.outputs.iter().copied().find_map(rate_of),
            }
        })
        .collect())
}

/// The pictures a second of `mode`, exactly: its pixel clock over the
/// pixels of a whole picture, borders included.
fn rate(mode: &ModeInfo) -> Option<FrameRate> {
    let mut clock = mode.dot_clock;
    let mut pixels = u32::from(mode.htotal).checked_mul(u32::from(mode.vtotal))?;
    if mode.mode_flags.contains(ModeFlag::DOUBLE_SCAN) {
        pixels = pixels.checked_mul(2)?;
    }
    if mode.mode_flags.contains(ModeFlag::INTERLACE) {
        clock = clock.checked_mul(2)?;
    }
    let rate = FrameRate {
        num: clock,
        den: pixels,
    };
    // A driver without modes of its own answers one of a hertz or none.
    (rate.is_valid() && clock / pixels > 1).then_some(rate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(dot_clock: u32, htotal: u16, vtotal: u16, mode_flags: ModeFlag) -> ModeInfo {
        ModeInfo {
            dot_clock,
            htotal,
            vtotal,
            mode_flags,
            ..ModeInfo::default()
        }
    }

    #[test]
    fn a_mode_gives_its_exact_rate() {
        let hertz =
            |found: Option<FrameRate>| found.map(|rate| f64::from(rate.num) / f64::from(rate.den));
        // 1920x1080 at 60 Hz (CTA-861).
        let full = mode(148_500_000, 2200, 1125, ModeFlag::default());
        assert_eq!(hertz(rate(&full)), Some(60.0));
        let interlaced = mode(74_250_000, 2200, 1125, ModeFlag::INTERLACE);
        assert_eq!(hertz(rate(&interlaced)), Some(60.0));
        let double = mode(148_500_000, 2200, 1125, ModeFlag::DOUBLE_SCAN);
        assert_eq!(hertz(rate(&double)), Some(30.0));
        assert_eq!(rate(&mode(0, 0, 0, ModeFlag::default())), None);
    }

    #[test]
    fn a_window_is_shared_out_between_monitors() {
        let left = Monitor {
            bounds: [0, 0, 1920, 1080],
            rate: None,
        };
        let right = Monitor {
            bounds: [1920, 0, 3840, 1080],
            rate: None,
        };
        let window = [1820, 100, 2220, 200];
        assert_eq!(left.overlap(window), 100 * 100);
        assert_eq!(right.overlap(window), 300 * 100);
        assert_eq!(left.overlap([5000, 0, 6000, 10]), 0);
    }
}
