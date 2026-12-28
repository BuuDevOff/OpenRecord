//! Reading the pictures of one monitor or window.

use std::time::{Duration, Instant};

use openrecord_application::ports::capture::{CaptureError, CaptureRegion, DesktopRect};
use tracing::debug;
use x11rb::connection::Connection as _;
use x11rb::errors::ReplyError;
use x11rb::protocol::composite::{ConnectionExt as _, Redirect};
use x11rb::protocol::randr::{ConnectionExt as _, NotifyMask};
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xfixes::ConnectionExt as _;
use x11rb::protocol::xproto::{
    Atom, ChangeWindowAttributesAux, ConnectionExt as _, Drawable, EventMask, ImageFormat,
    MapState, Pixmap, Window,
};
use x11rb::protocol::Event;

use super::segment::Segment;
use super::server::{backend_error, Server};
use super::{monitors, windows};
use crate::linux::pointer::PointerShape;

/// How often the target is looked for again without having been told of a
/// change. A server does not tell of every one: of some monitors, or of a
/// window whose frame alone was hidden and shown, which has a new picture.
const LIST_AGAIN: Duration = Duration::from_millis(500);

/// What a session captures.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Target {
    /// The monitor on this connector.
    Monitor(String),
    Window(Window),
}

/// What a look at the target found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    /// It can be read, and has this size.
    Shown((u32, u32)),
    /// A minimized window: open, with nothing to read.
    Hidden,
    /// A monitor that is not connected now.
    Missing,
    /// A window that was closed.
    Closed,
}

/// Where the target's pixels are.
#[derive(Debug, Clone, Copy)]
struct Place {
    drawable: Drawable,
    /// The target's top-left corner in the drawable.
    corner: (i32, i32),
    /// The target's top-left corner on the root window.
    on_root: (i32, i32),
    /// The child of the root window the target is in; `None` for a
    /// monitor.
    frame: Option<Window>,
}

/// The pointer over the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Pointer {
    pub shape: PointerShape,
    /// Where it points, from the target's top-left corner.
    pub at: (i32, i32),
}

/// Reads one target, over a connection of its own.
#[derive(Debug)]
pub(super) struct Grabber {
    server: Server,
    target: Target,
    /// `None` until looked at, and while there is nothing to read.
    place: Option<Place>,
    look: Look,
    /// Whether something changed since the last look.
    stale: bool,
    looked: Instant,
    /// The off-screen picture of a window, named again on every resize.
    pixmap: Option<Pixmap>,
    segment: Option<Segment>,
    /// Pictures come over the connection, without shared memory.
    plain: bool,
    /// The last picture that came so.
    image: Vec<u8>,
    /// Whether the server keeps the whole picture of the window.
    kept_whole: bool,
}

impl Grabber {
    pub(super) fn new(server: Server, target: Target, plain: bool) -> Result<Self, CaptureError> {
        let plain = plain || !server.extensions.shm || !is_local();
        let mut grabber = Self {
            server,
            target,
            place: None,
            look: Look::Hidden,
            stale: true,
            looked: Instant::now(),
            pixmap: None,
            segment: None,
            plain,
            image: Vec::new(),
            kept_whole: false,
        };
        grabber.watch().map_err(|error| gone_or(&error))?;
        Ok(grabber)
    }

    /// Ask to be told when the target changes, and to keep the whole
    /// picture of a window that others cover.
    fn watch(&mut self) -> Result<(), ReplyError> {
        let conn = &self.server.conn;
        match self.target {
            Target::Monitor(_) => {
                if self.server.extensions.monitors {
                    let changes = NotifyMask::SCREEN_CHANGE
                        | NotifyMask::CRTC_CHANGE
                        | NotifyMask::OUTPUT_CHANGE;
                    conn.randr_select_input(self.server.root, changes)?
                        .check()?;
                }
            }
            Target::Window(window) => {
                let changes = EventMask::STRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE;
                conn.change_window_attributes(
                    window,
                    &ChangeWindowAttributesAux::new().event_mask(changes),
                )?
                .check()?;
                if self.server.extensions.composite {
                    let kept = conn.composite_redirect_window(window, Redirect::AUTOMATIC)?;
                    self.kept_whole = match kept.check() {
                        Ok(()) => true,
                        Err(ReplyError::X11Error(_)) => false,
                        Err(error) => return Err(error),
                    };
                }
            }
        }
        Ok(())
    }

    /// Where the target is now. Costs a request only when the server said
    /// that something changed.
    pub(super) fn look(&mut self) -> Result<Look, ReplyError> {
        while let Some(event) = self.server.conn.poll_for_event()? {
            self.stale |= concerns(&event, &self.target, self.server.atoms._GTK_FRAME_EXTENTS);
        }
        self.stale |= self.looked.elapsed() >= LIST_AGAIN;
        // What is gone or hidden is looked for each time.
        if self.stale || matches!(self.look, Look::Missing | Look::Hidden) {
            self.looked = Instant::now();
            self.release_pixmap();
            self.place = None;
            // Before the requests: what changes meanwhile is a new change.
            self.stale = false;
            self.look = match self.target.clone() {
                Target::Monitor(name) => self.look_at_monitor(&name)?,
                Target::Window(window) => match self.look_at_window(window) {
                    Ok(look) => look,
                    // It cannot be asked any more: it was closed.
                    Err(ReplyError::X11Error(_)) => self.is_open(window)?,
                    Err(error) => return Err(error),
                },
            };
        }
        Ok(self.look)
    }

    /// Look again before the next picture.
    pub(super) fn look_again(&mut self) {
        self.stale = true;
    }

    fn look_at_monitor(&mut self, name: &str) -> Result<Look, ReplyError> {
        let monitors = monitors::list(&self.server)?;
        let Some(monitor) = monitors.into_iter().find(|monitor| monitor.name == name) else {
            return Ok(Look::Missing);
        };
        let DesktopRect {
            x,
            y,
            width,
            height,
        } = monitor.bounds;
        self.place = Some(Place {
            drawable: self.server.root,
            corner: (x, y),
            on_root: (x, y),
            frame: None,
        });
        Ok(Look::Shown((width, height)))
    }

    fn look_at_window(&mut self, window: Window) -> Result<Look, ReplyError> {
        let conn = &self.server.conn;
        let attributes = conn.get_window_attributes(window)?;
        let geometry = conn.get_geometry(window)?;
        let on_root = conn.translate_coordinates(window, self.server.root, 0, 0)?;
        let attributes = attributes.reply()?;
        let geometry = geometry.reply()?;
        let on_root = on_root.reply()?;
        if attributes.map_state != MapState::VIEWABLE {
            return Ok(Look::Hidden);
        }
        let extents = windows::frame_extents(&self.server, window)?;
        let (x, y, width, height) = extents.within((geometry.width.into(), geometry.height.into()));
        let (x, y) = (signed(x), signed(y));
        self.pixmap = self.name_pixmap(window)?;
        let (drawable, border) = match self.pixmap {
            Some(pixmap) => (pixmap, i32::from(geometry.border_width)),
            None => (window, 0),
        };
        self.place = Some(Place {
            drawable,
            corner: (x + border, y + border),
            on_root: (i32::from(on_root.dst_x) + x, i32::from(on_root.dst_y) + y),
            frame: Some(self.frame_of(window)?),
        });
        Ok(Look::Shown((width, height)))
    }

    /// The off-screen picture of `window` at its present size, `None` when
    /// the server keeps none: only what shows on the screen can be read
    /// then.
    fn name_pixmap(&self, window: Window) -> Result<Option<Pixmap>, ReplyError> {
        let conn = &self.server.conn;
        if !self.kept_whole {
            return Ok(None);
        }
        let Ok(pixmap) = conn.generate_id() else {
            return Ok(None);
        };
        match conn.composite_name_window_pixmap(window, pixmap)?.check() {
            Ok(()) => Ok(Some(pixmap)),
            Err(ReplyError::X11Error(_)) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Whether `window` still exists, as a look that has to be made again.
    fn is_open(&mut self, window: Window) -> Result<Look, ReplyError> {
        match self.server.conn.get_geometry(window)?.reply() {
            Ok(_) => {
                self.stale = true;
                Ok(Look::Hidden)
            }
            Err(ReplyError::X11Error(_)) => Ok(Look::Closed),
            Err(error) => Err(error),
        }
    }

    /// The child of the root window that holds `window`: the frame the
    /// window manager gave it, or itself.
    fn frame_of(&self, window: Window) -> Result<Window, ReplyError> {
        let mut at = window;
        loop {
            let parent = self.server.conn.query_tree(at)?.reply()?.parent;
            if parent == self.server.root || parent == x11rb::NONE {
                return Ok(at);
            }
            at = parent;
        }
    }

    /// Read `area` of the target: 32-bit BGR pixels, rows tightly packed.
    /// `None` when there is nothing to read now.
    pub(super) fn read(&mut self, area: CaptureRegion) -> Result<Option<&[u8]>, ReplyError> {
        let Some(place) = self.place else {
            return Ok(None);
        };
        let left = i16::try_from(i64::from(place.corner.0) + i64::from(area.x));
        let top = i16::try_from(i64::from(place.corner.1) + i64::from(area.y));
        let (Ok(left), Ok(top), Ok(width), Ok(height)) = (
            left,
            top,
            u16::try_from(area.width),
            u16::try_from(area.height),
        ) else {
            return Ok(None);
        };
        let len = usize::from(width) * usize::from(height) * 4;
        self.share(len)?;
        let conn = &self.server.conn;
        if let Some(segment) = &self.segment {
            conn.shm_get_image(
                place.drawable,
                left,
                top,
                width,
                height,
                u32::MAX,
                ImageFormat::Z_PIXMAP.into(),
                segment.id,
                0,
            )?
            .reply()?;
            return Ok(segment.bytes().get(..len));
        }
        self.image = conn
            .get_image(
                ImageFormat::Z_PIXMAP,
                place.drawable,
                left,
                top,
                width,
                height,
                u32::MAX,
            )?
            .reply()?
            .data;
        Ok(self.image.get(..len))
    }

    /// Have at least `len` bytes of shared memory, unless pictures come
    /// without.
    fn share(&mut self, len: usize) -> Result<(), ReplyError> {
        if self.plain || self.segment.as_ref().is_some_and(|had| had.len() >= len) {
            return Ok(());
        }
        let conn = &self.server.conn;
        if let Some(small) = self.segment.take() {
            small.detach(conn);
        }
        self.segment = Segment::new(conn, len);
        if self.segment.is_none() {
            // A connection that broke is not a server without shared memory.
            conn.get_input_focus()?.reply()?;
            debug!("no memory shared with the X server: pictures come over the connection");
            self.plain = true;
        }
        Ok(())
    }

    /// The pointer, when it is over the target and shows.
    pub(super) fn pointer(&self) -> Result<Option<Pointer>, ReplyError> {
        let Some(place) = self.place else {
            return Ok(None);
        };
        if !self.server.extensions.pointer {
            return Ok(None);
        }
        let conn = &self.server.conn;
        let cursor = conn.xfixes_get_cursor_image()?;
        let under = conn.query_pointer(self.server.root)?;
        let (cursor, under) = (cursor.reply()?, under.reply()?);
        if place.frame.is_some_and(|frame| under.child != frame) {
            return Ok(None);
        }
        Ok(Some(Pointer {
            shape: PointerShape {
                width: cursor.width.into(),
                height: cursor.height.into(),
                pixels: cursor
                    .cursor_image
                    .iter()
                    .map(|argb| argb.to_le_bytes())
                    .collect(),
                hotspot: (cursor.xhot.into(), cursor.yhot.into()),
            },
            at: (
                i32::from(cursor.x) - place.on_root.0,
                i32::from(cursor.y) - place.on_root.1,
            ),
        }))
    }

    /// Whether pictures come through shared memory.
    #[cfg(test)]
    pub(super) fn is_shared(&self) -> bool {
        self.segment.is_some()
    }

    /// Something of this connection's, by which another one can end it.
    #[cfg(test)]
    pub(super) fn resource(&self) -> u32 {
        let conn = &self.server.conn;
        let id = conn.generate_id().unwrap();
        let made = conn.create_pixmap(24, id, self.server.root, 1, 1);
        made.unwrap().check().unwrap();
        id
    }

    fn release_pixmap(&mut self) {
        if let Some(pixmap) = self.pixmap.take() {
            let _ = self.server.conn.free_pixmap(pixmap);
        }
    }
}

/// Whether `event` can change what a look at `target` finds. `extents` is
/// the name of the property that tells a window's invisible border.
fn concerns(event: &Event, target: &Target, extents: Atom) -> bool {
    match (event, target) {
        (Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_), Target::Monitor(_)) => true,
        (Event::ConfigureNotify(event), Target::Window(window)) => event.window == *window,
        (Event::MapNotify(event), Target::Window(window)) => event.window == *window,
        (Event::UnmapNotify(event), Target::Window(window)) => event.window == *window,
        (Event::ReparentNotify(event), Target::Window(window)) => event.window == *window,
        (Event::DestroyNotify(event), Target::Window(window)) => event.window == *window,
        (Event::PropertyNotify(event), Target::Window(window)) => {
            event.window == *window && event.atom == extents
        }
        _ => false,
    }
}

/// Whether `DISPLAY` names a server of this computer: shared memory with
/// another one would be somebody else's.
fn is_local() -> bool {
    std::env::var("DISPLAY").is_ok_and(|display| names_local(&display))
}

fn names_local(display: &str) -> bool {
    display.starts_with(':') || display.starts_with("unix") || display.starts_with('/')
}

/// The port error for a target that cannot be watched: it is gone, unless
/// the connection is.
fn gone_or(error: &ReplyError) -> CaptureError {
    match error {
        ReplyError::X11Error(_) => CaptureError::SourceClosed,
        ReplyError::ConnectionError(_) => backend_error(error),
    }
}

fn signed(value: u32) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_shared_with_a_server_of_this_computer_only() {
        assert!(names_local(":0"));
        assert!(names_local("unix:1.0"));
        assert!(!names_local("localhost:10.0"));
        assert!(!names_local("192.168.1.2:0"));
    }

    #[test]
    #[ignore = "needs an X server of this computer; run with --ignored"]
    fn pictures_come_through_shared_memory_unless_told_otherwise_live() {
        for plain in [false, true] {
            let server = Server::connect().unwrap();
            let name = monitors::list(&server).unwrap().remove(0).name;
            let mut grabber = Grabber::new(server, Target::Monitor(name), plain).unwrap();
            let Look::Shown(size) = grabber.look().unwrap() else {
                panic!("the monitor is not shown");
            };
            let area = CaptureRegion::whole(size.0, size.1);
            let bytes = grabber.read(area).unwrap().unwrap().len();
            assert_eq!(bytes, size.0 as usize * size.1 as usize * 4);
            assert_eq!(grabber.is_shared(), !plain);
        }
    }
}
