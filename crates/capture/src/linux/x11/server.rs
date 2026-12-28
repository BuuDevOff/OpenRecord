//! The connection to the X server and what it offers.

use openrecord_application::ports::capture::CaptureError;
use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::errors::{ConnectionError, ReplyError};
use x11rb::protocol::composite::{self, ConnectionExt as _};
use x11rb::protocol::randr::{self, ConnectionExt as _};
use x11rb::protocol::shm::{self, ConnectionExt as _};
use x11rb::protocol::xfixes::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{Depth, ImageOrder, Screen, Visualid, Window};
use x11rb::rust_connection::RustConnection;

use super::BACKEND;

x11rb::atom_manager! {
    /// The names this backend asks the server about.
    pub(super) Atoms: AtomsCookie {
        _NET_CLIENT_LIST,
        _NET_CLIENT_LIST_STACKING,
        _NET_WM_NAME,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DESKTOP,
        _NET_WM_WINDOW_TYPE_DOCK,
        _NET_WM_WINDOW_TYPE_MENU,
        _NET_WM_WINDOW_TYPE_NOTIFICATION,
        _NET_WM_WINDOW_TYPE_SPLASH,
        _NET_WM_WINDOW_TYPE_TOOLBAR,
        _NET_WM_WINDOW_TYPE_TOOLTIP,
        _GTK_FRAME_EXTENTS,
        UTF8_STRING,
    }
}

/// Which optional extensions the server has.
#[allow(clippy::struct_excessive_bools)] // Four answers of the server.
#[derive(Debug, Clone, Copy)]
pub(super) struct Extensions {
    /// Lists of monitors (RandR 1.5).
    pub monitors: bool,
    /// Pictures through shared memory.
    pub shm: bool,
    /// The whole picture of a window that others cover (Composite 0.2).
    pub composite: bool,
    /// The picture of the pointer (XFixes 2).
    pub pointer: bool,
}

/// One connection to the X server.
#[derive(Debug)]
pub(super) struct Server {
    pub conn: RustConnection,
    pub root: Window,
    pub root_size: (u32, u32),
    pub atoms: Atoms,
    pub extensions: Extensions,
}

impl Server {
    /// Connect to the server `DISPLAY` names.
    pub(super) fn connect() -> Result<Self, CaptureError> {
        let (conn, screen) = x11rb::connect(None)
            .map_err(|error| CaptureError::InitializationFailed(error.to_string()))?;
        let atoms = Atoms::new(&conn)
            .map_err(ReplyError::from)
            .and_then(AtomsCookie::reply)
            .map_err(|error| backend_error(&error))?;
        let extensions = extensions(&conn).map_err(|error| backend_error(&error))?;
        let root = &conn.setup().roots[screen];
        let (root, root_size) = (
            root.root,
            (
                u32::from(root.width_in_pixels),
                u32::from(root.height_in_pixels),
            ),
        );
        Ok(Self {
            conn,
            root,
            root_size,
            atoms,
            extensions,
        })
    }

    /// Whether this is the X server Wayland desktops keep for X11 programs:
    /// it shows nothing of the desktop.
    pub(super) fn is_xwayland(&self) -> bool {
        let extension = self
            .conn
            .extension_information("XWAYLAND")
            .is_ok_and(|found| found.is_some());
        extension
            || super::monitors::list(self).is_ok_and(|monitors| {
                monitors
                    .iter()
                    .any(|monitor| monitor.name.starts_with("XWAYLAND"))
            })
    }

    /// Check that pictures of `visual` at `depth` are 32-bit BGR pixels,
    /// the only ones read here and those of every current desktop.
    pub(super) fn check_pixels(&self, depth: u8, visual: Visualid) -> Result<(), CaptureError> {
        let setup = self.conn.setup();
        let bits = setup
            .pixmap_formats
            .iter()
            .find(|format| format.depth == depth)
            .map(|format| format.bits_per_pixel);
        let readable = setup.image_byte_order == ImageOrder::LSB_FIRST
            && bits == Some(32)
            && setup
                .roots
                .iter()
                .any(|screen| has_bgr(screen, depth, visual));
        if readable {
            Ok(())
        } else {
            Err(CaptureError::UnsupportedConfig(format!(
                "the X server's {depth}-bit colour format cannot be captured, only 24-bit colour"
            )))
        }
    }

    /// The colour depth and visual of the desktop.
    pub(super) fn root_format(&self) -> (u8, Visualid) {
        self.conn
            .setup()
            .roots
            .iter()
            .find(|screen| screen.root == self.root)
            .map_or((0, 0), |screen| (screen.root_depth, screen.root_visual))
    }
}

fn has_bgr(screen: &Screen, depth: u8, visual: Visualid) -> bool {
    let of_depth = |found: &&Depth| found.depth == depth;
    screen
        .allowed_depths
        .iter()
        .filter(of_depth)
        .flat_map(|depth| &depth.visuals)
        .any(|found| {
            found.visual_id == visual
                && (found.red_mask, found.green_mask, found.blue_mask)
                    == (0x00FF_0000, 0x0000_FF00, 0x0000_00FF)
        })
}

/// Ask for the versions this backend needs, which also turns the
/// extensions on for this connection.
fn extensions(conn: &RustConnection) -> Result<Extensions, ReplyError> {
    let has =
        |name| -> Result<bool, ConnectionError> { Ok(conn.extension_information(name)?.is_some()) };
    let monitors = has(randr::X11_EXTENSION_NAME)? && {
        let version = conn.randr_query_version(1, 5)?.reply()?;
        (version.major_version, version.minor_version) >= (1, 5)
    };
    let shm = has(shm::X11_EXTENSION_NAME)? && conn.shm_query_version()?.reply().is_ok();
    let composite = has(composite::X11_EXTENSION_NAME)? && {
        let version = conn.composite_query_version(0, 4)?.reply()?;
        (version.major_version, version.minor_version) >= (0, 2)
    };
    let pointer = has(xfixes::X11_EXTENSION_NAME)? && {
        conn.xfixes_query_version(5, 0)?.reply()?.major_version >= 2
    };
    Ok(Extensions {
        monitors,
        shm,
        composite,
        pointer,
    })
}

/// The port error for a failed request. X errors carry codes and resource
/// numbers, no text of the user's.
pub(super) fn backend_error(error: &ReplyError) -> CaptureError {
    match error {
        ReplyError::ConnectionError(_) => CaptureError::DeviceLost { recoverable: false },
        ReplyError::X11Error(error) => CaptureError::BackendError {
            backend: BACKEND.into(),
            message: format!("{:?} from the X server", error.error_kind),
        },
    }
}
