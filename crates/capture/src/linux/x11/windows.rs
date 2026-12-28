//! The windows a user could pick, as the window manager lists them (EWMH
//! `_NET_CLIENT_LIST_STACKING`, or `_NET_CLIENT_LIST`).
//!
//! A window is listed when it has a title and an area, is not a part of
//! the desktop (panel, dock, menu, notification) and is not one of this
//! process's own. A minimized window is listed too. Titles are user
//! content: they go into source descriptors and nowhere else, never into
//! logs or errors.

use openrecord_application::ports::capture::{
    CaptureSourceId, VideoCaptureSourceDescriptor, VideoSourceKind,
};
use openrecord_application::services::window_keys::{self, WindowIdentity};
use x11rb::errors::ReplyError;
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, GetPropertyReply, Window};

use super::server::Server;
use super::WINDOW_ID_PREFIX;

/// Longest text property read, in units of four bytes.
const TEXT_UNITS: u32 = 1024;
/// Most windows read of a list.
const LIST_UNITS: u32 = 4096;

/// The capturable windows, front to back where the window manager tells
/// their order.
pub(super) fn list(server: &Server) -> Result<Vec<VideoCaptureSourceDescriptor>, ReplyError> {
    let own = std::process::id();
    let mut sources = Vec::new();
    for window in clients(server)? {
        // A window closed meanwhile is left out.
        match listed(server, window, own) {
            Ok(Some(source)) => sources.push(source),
            Ok(None) | Err(ReplyError::X11Error(_)) => {}
            Err(error @ ReplyError::ConnectionError(_)) => return Err(error),
        }
    }
    Ok(sources)
}

/// The windows the window manager handles, front-most first.
fn clients(server: &Server) -> Result<Vec<Window>, ReplyError> {
    let atoms = &server.atoms;
    for list in [atoms._NET_CLIENT_LIST_STACKING, atoms._NET_CLIENT_LIST] {
        let reply = property(server, server.root, list, LIST_UNITS)?;
        let mut windows: Vec<Window> = reply.value32().map_or_default(Iterator::collect);
        if !windows.is_empty() {
            windows.reverse();
            return Ok(windows);
        }
    }
    Ok(Vec::new())
}

fn listed(
    server: &Server,
    window: Window,
    own: u32,
) -> Result<Option<VideoCaptureSourceDescriptor>, ReplyError> {
    let atoms = &server.atoms;
    let desktop_parts = [
        atoms._NET_WM_WINDOW_TYPE_DESKTOP,
        atoms._NET_WM_WINDOW_TYPE_DOCK,
        atoms._NET_WM_WINDOW_TYPE_MENU,
        atoms._NET_WM_WINDOW_TYPE_NOTIFICATION,
        atoms._NET_WM_WINDOW_TYPE_SPLASH,
        atoms._NET_WM_WINDOW_TYPE_TOOLBAR,
        atoms._NET_WM_WINDOW_TYPE_TOOLTIP,
    ];
    let types = property(server, window, atoms._NET_WM_WINDOW_TYPE, 16)?;
    let is_part = types
        .value32()
        .is_some_and(|mut types| types.any(|kind| desktop_parts.contains(&kind)));
    if is_part || process_of(server, window)? == own {
        return Ok(None);
    }
    let source = describe(server, window)?;
    let shown = !source.display_name.trim().is_empty()
        && source
            .native_resolution
            .is_some_and(|(width, height)| width > 1 && height > 1);
    Ok(shown.then_some(source))
}

/// The source `window` is, whether or not it is listed.
pub(super) fn describe(
    server: &Server,
    window: Window,
) -> Result<VideoCaptureSourceDescriptor, ReplyError> {
    let geometry = server.conn.get_geometry(window)?.reply()?;
    let extents = frame_extents(server, window)?;
    let size = extents.within((geometry.width.into(), geometry.height.into()));
    let process = process_of(server, window)?;
    let identity = WindowIdentity::new(&program_name(process), &class(server, window)?);
    Ok(VideoCaptureSourceDescriptor {
        id: window_id(window, process, &identity),
        kind: VideoSourceKind::Window,
        // User content: never logged.
        display_name: title(server, window)?,
        native_resolution: Some((size.2, size.3)),
        max_frame_rate: None,
        supports_hdr: false,
        has_audio: false,
    })
}

fn window_id(window: Window, process: u32, identity: &WindowIdentity) -> CaptureSourceId {
    CaptureSourceId::new(window_keys::window_key(
        &format!("{WINDOW_ID_PREFIX}{window:x}:{process}"),
        identity,
    ))
}

/// The window and process the identifier `id` names, if this backend
/// handed it out for a window.
pub(super) fn parse_id(id: &str) -> Option<(Window, u32)> {
    let live = window_keys::live_part(id).strip_prefix(WINDOW_ID_PREFIX)?;
    let (window, process) = live.split_once(':')?;
    let window = Window::from_str_radix(window, 16).ok()?;
    let process = process.parse().ok()?;
    (window != 0).then_some((window, process))
}

/// The process that says it owns `window`, zero when none does.
pub(super) fn process_of(server: &Server, window: Window) -> Result<u32, ReplyError> {
    let reply = property(server, window, server.atoms._NET_WM_PID, 1)?;
    Ok(reply
        .value32()
        .and_then(|mut values| values.next())
        .unwrap_or(0))
}

/// The invisible border some programs draw their own shadow in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Extents {
    left: u32,
    right: u32,
    top: u32,
    bottom: u32,
}

impl Extents {
    /// The visible part (x, y, width, height) of a window of `size`: all
    /// of it when the border makes no sense.
    pub(super) fn within(self, size: (u32, u32)) -> (u32, u32, u32, u32) {
        let left_over = |size: u32, before: u32, after: u32| {
            size.checked_sub(before)?
                .checked_sub(after)
                .filter(|&left| left > 0)
        };
        match (
            left_over(size.0, self.left, self.right),
            left_over(size.1, self.top, self.bottom),
        ) {
            (Some(width), Some(height)) => (self.left, self.top, width, height),
            _ => (0, 0, size.0, size.1),
        }
    }
}

pub(super) fn frame_extents(server: &Server, window: Window) -> Result<Extents, ReplyError> {
    let reply = property(server, window, server.atoms._GTK_FRAME_EXTENTS, 4)?;
    let values: Vec<u32> = reply.value32().map_or_default(Iterator::collect);
    Ok(match values[..] {
        [left, right, top, bottom] => Extents {
            left,
            right,
            top,
            bottom,
        },
        _ => Extents::default(),
    })
}

fn title(server: &Server, window: Window) -> Result<String, ReplyError> {
    let name = property(server, window, server.atoms._NET_WM_NAME, TEXT_UNITS)?;
    if !name.value.is_empty() {
        return Ok(String::from_utf8_lossy(&name.value).into_owned());
    }
    let name = property(server, window, AtomEnum::WM_NAME.into(), TEXT_UNITS)?;
    if name.type_ == server.atoms.UTF8_STRING {
        return Ok(String::from_utf8_lossy(&name.value).into_owned());
    }
    // Latin-1: each byte is its character.
    Ok(name.value.iter().copied().map(char::from).collect())
}

/// The class of `window`: the second of the two strings of `WM_CLASS`.
fn class(server: &Server, window: Window) -> Result<String, ReplyError> {
    let reply = property(server, window, AtomEnum::WM_CLASS.into(), TEXT_UNITS)?;
    Ok(class_of(&reply.value))
}

fn class_of(value: &[u8]) -> String {
    let class = value
        .split(|&byte| byte == 0)
        .nth(1)
        .filter(|class| !class.is_empty())
        .or_else(|| value.split(|&byte| byte == 0).next())
        .unwrap_or_default();
    String::from_utf8_lossy(class).into_owned()
}

/// The file name of the program `process` runs, empty when unknown.
fn program_name(process: u32) -> String {
    if process == 0 {
        return String::new();
    }
    std::fs::read_link(format!("/proc/{process}/exe"))
        .ok()
        .and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

fn property(
    server: &Server,
    window: Window,
    name: Atom,
    units: u32,
) -> Result<GetPropertyReply, ReplyError> {
    server
        .conn
        .get_property(false, window, name, AtomEnum::ANY, 0, units)?
        .reply()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_identifiers_come_back() {
        let id = window_id(
            0x2A0_0007,
            4242,
            &WindowIdentity::new("firefox", "Navigator"),
        );
        assert_eq!(
            id.as_str(),
            "linux.x11.window:2a00007:4242?image=firefox&class=Navigator"
        );
        assert_eq!(parse_id(id.as_str()), Some((0x2A0_0007, 4242)));
        assert_eq!(parse_id("linux.x11.window:0:1"), None);
        assert_eq!(parse_id("linux.x11.window:zz:1"), None);
        assert_eq!(parse_id("linux.x11.display:DP-1"), None);
        assert_eq!(parse_id("windows.window:1:1"), None);
    }

    #[test]
    fn an_invisible_border_is_left_out_unless_it_leaves_nothing() {
        let extents = Extents {
            left: 10,
            right: 20,
            top: 5,
            bottom: 15,
        };
        assert_eq!(extents.within((130, 120)), (10, 5, 100, 100));
        assert_eq!(extents.within((30, 120)), (0, 0, 30, 120));
        assert_eq!(Extents::default().within((7, 8)), (0, 0, 7, 8));
    }

    #[test]
    fn a_class_is_the_second_name() {
        assert_eq!(class_of(b"Navigator\0firefox\0"), "firefox");
        assert_eq!(class_of(b"xterm\0"), "xterm");
        assert_eq!(class_of(b""), "");
    }
}
