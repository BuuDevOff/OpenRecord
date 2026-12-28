//! Whether this Linux desktop composes windows (ADR-0398).
//!
//! Source: the compositing manager's selection,
//! <https://specifications.freedesktop.org/wm-spec/latest/ar01s08.html>.

use x11rb::protocol::xproto::ConnectionExt as _;

/// Whether windows are composed, `None` without a session to ask.
pub(super) fn composited() -> Option<bool> {
    if crate::x11::wayland_session() {
        // A Wayland compositor blends every surface.
        return Some(true);
    }
    let (connection, screen) = crate::x11::connect()?;
    let name = format!("_NET_WM_CM_S{screen}");
    let selection = connection
        .intern_atom(false, name.as_bytes())
        .ok()?
        .reply()
        .ok()?
        .atom;
    let owner = connection
        .get_selection_owner(selection)
        .ok()?
        .reply()
        .ok()?
        .owner;
    Some(owner != x11rb::NONE)
}
