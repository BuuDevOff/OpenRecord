//! The monitors of the X desktop, through RandR.

use openrecord_application::ports::capture::{
    CaptureSourceId, DesktopRect, DisplayLayout, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_media_core::FrameRate;
use x11rb::errors::ReplyError;
use x11rb::protocol::randr::{
    ConnectionExt as _, GetScreenResourcesCurrentReply, ModeFlag, ModeInfo,
};
use x11rb::protocol::xproto::ConnectionExt as _;

use super::server::Server;
use super::DISPLAY_ID_PREFIX;

/// The name of the whole desktop where the server cannot list monitors.
const WHOLE_DESKTOP: &str = "screen";

/// One monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Monitor {
    /// The connector it is on, such as `DP-1`.
    pub name: String,
    pub primary: bool,
    /// Its place on the root window.
    pub bounds: DesktopRect,
    pub refresh: Option<FrameRate>,
}

/// Every active monitor, primary first.
pub(super) fn list(server: &Server) -> Result<Vec<Monitor>, ReplyError> {
    if !server.extensions.monitors {
        return Ok(whole_desktop(server));
    }
    let conn = &server.conn;
    let resources = conn.randr_get_screen_resources_current(server.root)?;
    let found = conn.randr_get_monitors(server.root, true)?.reply()?;
    // The refresh rates are a bonus: their failure hides no monitor.
    let resources = resources.reply().ok();
    let mut monitors = Vec::with_capacity(found.monitors.len());
    for monitor in found.monitors {
        let name = conn.get_atom_name(monitor.name)?.reply()?.name;
        let refresh = resources.as_ref().and_then(|resources| {
            monitor
                .outputs
                .iter()
                .find_map(|&output| output_refresh(server, resources, output))
        });
        monitors.push(Monitor {
            name: String::from_utf8_lossy(&name).into_owned(),
            primary: monitor.primary,
            bounds: DesktopRect::new(
                monitor.x.into(),
                monitor.y.into(),
                monitor.width.into(),
                monitor.height.into(),
            ),
            refresh,
        });
    }
    if monitors.is_empty() {
        return Ok(Vec::new());
    }
    Ok(primary_first(monitors))
}

/// The desktop as one monitor.
fn whole_desktop(server: &Server) -> Vec<Monitor> {
    vec![Monitor {
        name: WHOLE_DESKTOP.into(),
        primary: true,
        bounds: DesktopRect::new(0, 0, server.root_size.0, server.root_size.1),
        refresh: None,
    }]
}

/// One primary monitor, first: the first listed where the user chose none.
fn primary_first(mut monitors: Vec<Monitor>) -> Vec<Monitor> {
    let primary = monitors
        .iter()
        .position(|monitor| monitor.primary)
        .unwrap_or(0);
    let mut first = monitors.remove(primary);
    first.primary = true;
    monitors.insert(0, first);
    monitors
}

fn output_refresh(
    server: &Server,
    resources: &GetScreenResourcesCurrentReply,
    output: u32,
) -> Option<FrameRate> {
    let conn = &server.conn;
    let at = resources.config_timestamp;
    let crtc = conn
        .randr_get_output_info(output, at)
        .ok()?
        .reply()
        .ok()?
        .crtc;
    let mode = conn.randr_get_crtc_info(crtc, at).ok()?.reply().ok()?.mode;
    refresh(resources.modes.iter().find(|info| info.id == mode)?)
}

/// The refresh rate of `mode`, to a thousandth of a hertz.
fn refresh(mode: &ModeInfo) -> Option<FrameRate> {
    let mut lines = u64::from(mode.vtotal);
    if mode.mode_flags.contains(ModeFlag::DOUBLE_SCAN) {
        lines *= 2;
    }
    let mut clock = u64::from(mode.dot_clock);
    if mode.mode_flags.contains(ModeFlag::INTERLACE) {
        clock *= 2;
    }
    let pixels = u64::from(mode.htotal) * lines;
    let thousandths = (clock * 1000).checked_div(pixels)?;
    let rate = FrameRate {
        num: u32::try_from(thousandths).ok()?,
        den: 1000,
    };
    (thousandths > 1000).then_some(rate)
}

fn id(monitor: &Monitor) -> CaptureSourceId {
    CaptureSourceId::new(format!("{DISPLAY_ID_PREFIX}{}", monitor.name))
}

pub(super) fn descriptor(monitor: &Monitor) -> VideoCaptureSourceDescriptor {
    VideoCaptureSourceDescriptor {
        id: id(monitor),
        kind: VideoSourceKind::Display,
        display_name: format!(
            "{}{}",
            monitor.name,
            if monitor.primary { " (primary)" } else { "" }
        ),
        native_resolution: Some((monitor.bounds.width, monitor.bounds.height)),
        max_frame_rate: monitor.refresh,
        supports_hdr: false,
        has_audio: false,
    }
}

/// Where each of `monitors` sits, in the same order, from the primary
/// one's top-left corner.
pub(super) fn layout(monitors: &[Monitor]) -> Vec<DisplayLayout> {
    let origin = monitors
        .iter()
        .find(|monitor| monitor.primary)
        .map_or((0, 0), |monitor| (monitor.bounds.x, monitor.bounds.y));
    monitors
        .iter()
        .map(|monitor| DisplayLayout {
            source: id(monitor),
            bounds: DesktopRect::new(
                monitor.bounds.x - origin.0,
                monitor.bounds.y - origin.1,
                monitor.bounds.width,
                monitor.bounds.height,
            ),
            pixel_size: (monitor.bounds.width, monitor.bounds.height),
            primary: monitor.primary,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(name: &str, x: i32, primary: bool) -> Monitor {
        Monitor {
            name: name.into(),
            primary,
            bounds: DesktopRect::new(x, 0, 1920, 1080),
            refresh: None,
        }
    }

    #[test]
    fn the_primary_monitor_comes_first_and_is_the_origin() {
        let monitors = primary_first(vec![monitor("DP-1", 0, false), monitor("DP-2", 1920, true)]);
        let layout = layout(&monitors);
        assert_eq!(layout[0].source.as_str(), "linux.x11.display:DP-2");
        assert_eq!(layout[0].bounds.x, 0);
        assert_eq!(layout[1].bounds.x, -1920);
        assert!(layout[0].primary && !layout[1].primary);
        assert_eq!(descriptor(&monitors[0]).display_name, "DP-2 (primary)");
    }

    #[test]
    fn without_a_primary_monitor_the_first_is_it() {
        let monitors = primary_first(vec![monitor("A", 0, false), monitor("B", 1920, false)]);
        assert_eq!(monitors[0].name, "A");
        assert!(monitors[0].primary && !monitors[1].primary);
    }

    #[test]
    fn refresh_rates_come_from_the_mode_timings() {
        let mode = ModeInfo {
            dot_clock: 148_500_000,
            htotal: 2200,
            vtotal: 1125,
            ..ModeInfo::default()
        };
        assert_eq!(
            refresh(&mode),
            Some(FrameRate {
                num: 60_000,
                den: 1000
            })
        );
        assert_eq!(refresh(&ModeInfo::default()), None);
    }
}
