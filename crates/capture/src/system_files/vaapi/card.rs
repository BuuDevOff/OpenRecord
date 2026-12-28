//! A graphics card that decodes one format: its display, its context, the
//! surfaces pictures are decoded in and what reads them back.

use std::ffi::{c_char, c_int, c_uint, c_void};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::super::video::{Fault, Planes, Surface};
use super::library::Library;
use super::sys::{self, Plain, VAEnum, VAGenericID};

/// Where the kernel lists graphics cards.
const DEVICES: &str = "/dev/dri";

/// Surfaces one video may take: those kept to predict from, those waiting
/// for their turn and those being read.
const MOST_SURFACES: usize = 48;

/// What a card is asked to decode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Format {
    /// The profiles that decode it, the narrowest first.
    pub(super) profiles: &'static [VAEnum],
    /// 10 bits a sample rather than 8.
    pub(super) ten: bool,
    /// The size pictures are stored in.
    pub(super) size: (u32, u32),
}

/// The render nodes of this computer, in order.
fn render_nodes() -> Vec<PathBuf> {
    let mut nodes: Vec<PathBuf> = std::fs::read_dir(DEVICES)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().as_encoded_bytes().starts_with(b"renderD"))
        .map(|entry| entry.path())
        .collect();
    nodes.sort();
    nodes
}

/// Drops libva's messages: they name driver files, and every failure is
/// known through its status.
unsafe extern "C" fn quiet(_: *mut c_void, _: *const c_char) {}

/// A libva display, open on a render node. Never closed: closing it unloads
/// the driver, and Mesa's leave functions behind that the threads which used
/// them call as they end, which ends the app (ADR-0394).
struct Display {
    va: &'static Library,
    handle: sys::VADisplay,
    _file: File,
}

// SAFETY: libva's calls may come from any thread (`va.h`: a display is
// shared by the threads of a process, and drivers lock their own state).
unsafe impl Send for Display {}
// SAFETY: as above.
unsafe impl Sync for Display {}

impl Display {
    /// The display of `node`, opened the first time it is asked for;
    /// `None` when it did not open then.
    fn get(va: &'static Library, node: &PathBuf) -> Option<&'static Self> {
        static OPEN: Mutex<Vec<(PathBuf, Option<&'static Display>)>> = Mutex::new(Vec::new());
        let mut open = locked(&OPEN);
        if let Some((_, display)) = open.iter().find(|(path, _)| path == node) {
            return *display;
        }
        let display = Self::open(va, node).map(|display| &*Box::leak(Box::new(display)));
        open.push((node.clone(), display));
        display
    }

    fn open(va: &'static Library, node: &PathBuf) -> Option<Self> {
        let open = File::options().read(true).write(true).open(node);
        let file = open
            .inspect_err(|error| {
                tracing::info!(kind = %error.kind(), "a graphics card could not be opened");
            })
            .ok()?;
        // SAFETY: an open descriptor, kept open for as long as the display.
        let handle = unsafe { (va.get_display_drm)(file.as_raw_fd()) };
        if handle.is_null() {
            return None;
        }
        let (mut major, mut minor) = (0, 0);
        // SAFETY: a live display, a callback that touches nothing, and two
        // integers to write to.
        let status = unsafe {
            (va.set_error_callback)(handle, Some(quiet), ptr::null_mut());
            (va.set_info_callback)(handle, Some(quiet), ptr::null_mut());
            (va.initialize)(handle, &raw mut major, &raw mut minor)
        };
        va.check(status, "starting a driver").ok()?;
        Some(Self {
            va,
            handle,
            _file: file,
        })
    }

    /// The first of the profiles of `format` this card decodes.
    fn profile(&self, format: &Format) -> Option<VAEnum> {
        let va = self.va;
        // SAFETY: the display is started. The arrays have room for as many
        // values as the driver says it writes.
        let profiles = unsafe {
            list((va.max_profiles)(self.handle), |array, count| {
                (va.query_profiles)(self.handle, array, count)
            })
        };
        format.profiles.iter().copied().find(|&profile| {
            if !profiles.contains(&profile) {
                return false;
            }
            // SAFETY: as above, for a profile the driver listed.
            let entries = unsafe {
                list((va.max_entrypoints)(self.handle), |array, count| {
                    (va.query_entrypoints)(self.handle, profile, array, count)
                })
            };
            entries.contains(&sys::VAEntrypointVLD) && self.takes(profile, format)
        })
    }

    fn takes(&self, profile: VAEnum, format: &Format) -> bool {
        let mut attributes = [
            sys::VAConfigAttribRTFormat,
            sys::VAConfigAttribMaxPictureWidth,
            sys::VAConfigAttribMaxPictureHeight,
        ]
        .map(|r#type| sys::VAConfigAttrib {
            r#type,
            value: sys::VA_ATTRIB_NOT_SUPPORTED,
        });
        // SAFETY: a profile and an entry point the driver listed, and an
        // array of the length given, which it fills in.
        let status = unsafe {
            (self.va.get_config_attributes)(
                self.handle,
                profile,
                sys::VAEntrypointVLD,
                attributes.as_mut_ptr(),
                3,
            )
        };
        let [formats, width, height] = attributes.map(|attribute| attribute.value);
        let fits = |most: u32, side: u32| {
            most == 0 || most == sys::VA_ATTRIB_NOT_SUPPORTED || side <= most
        };
        status == sys::VA_STATUS_SUCCESS
            && formats & render_format(format.ten) != 0
            && fits(width, format.size.0)
            && fits(height, format.size.1)
    }
}

const fn render_format(ten: bool) -> u32 {
    if ten {
        sys::VA_RT_FORMAT_YUV420_10
    } else {
        sys::VA_RT_FORMAT_YUV420
    }
}

/// The enumeration `query` writes into an array of `most` values.
fn list(most: c_int, query: impl FnOnce(*mut VAEnum, *mut c_int) -> sys::VAStatus) -> Vec<VAEnum> {
    let mut values = vec![0; usize::try_from(most).unwrap_or(0).max(1)];
    let mut count = 0;
    if query(values.as_mut_ptr(), &raw mut count) != sys::VA_STATUS_SUCCESS {
        return Vec::new();
    }
    values.truncate(usize::try_from(count).unwrap_or(0));
    values
}

/// The surfaces of a card.
#[derive(Default)]
struct Pool {
    all: Vec<VAGenericID>,
    free: Vec<VAGenericID>,
}

/// A card ready to decode one format.
pub(super) struct Card {
    display: &'static Display,
    format: Format,
    config: VAGenericID,
    context: VAGenericID,
    pool: Mutex<Pool>,
    /// What pictures are copied to before they are read.
    image: Mutex<Option<sys::VAImage>>,
}

impl std::fmt::Debug for Card {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Card")
            .field("format", &self.format)
            .finish_non_exhaustive()
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Card {
    /// The first card that decodes `format`.
    pub(super) fn find(format: Format) -> Option<Arc<Self>> {
        let va = Library::get()?;
        let card = render_nodes().iter().find_map(|node| {
            let display = Display::get(va, node)?;
            let profile = display.profile(&format)?;
            Self::new(display, profile, format).ok()
        });
        if card.is_none() {
            tracing::info!(?format, "no graphics card decodes this");
        }
        card.map(Arc::new)
    }

    fn new(display: &'static Display, profile: VAEnum, format: Format) -> Result<Self, Fault> {
        let va = display.va;
        // From here on, dropping it frees what was made.
        let mut card = Self {
            display,
            format,
            config: sys::VA_INVALID_ID,
            context: sys::VA_INVALID_ID,
            pool: Mutex::default(),
            image: Mutex::default(),
        };
        let mut attribute = sys::VAConfigAttrib {
            r#type: sys::VAConfigAttribRTFormat,
            value: render_format(format.ten),
        };
        // SAFETY: a started display, a profile and an entry point it lists,
        // one attribute and an identifier to write to.
        let status = unsafe {
            (va.create_config)(
                card.display.handle,
                profile,
                sys::VAEntrypointVLD,
                &raw mut attribute,
                1,
                &raw mut card.config,
            )
        };
        va.check(status, "choosing a decoder")?;
        let side = |side: u32| c_int::try_from(side.max(16)).unwrap_or(16);
        // SAFETY: a config of this display; no surface is named, as those
        // used are made one by one.
        let status = unsafe {
            (va.create_context)(
                card.display.handle,
                card.config,
                side(format.size.0),
                side(format.size.1),
                sys::VA_PROGRESSIVE,
                ptr::null_mut(),
                0,
                &raw mut card.context,
            )
        };
        va.check(status, "opening a decoder")?;
        Ok(card)
    }

    pub(super) const fn format(&self) -> &Format {
        &self.format
    }

    /// A surface nothing uses.
    pub(super) fn slot(self: &Arc<Self>) -> Result<Arc<Slot>, Fault> {
        let mut pool = locked(&self.pool);
        let id = match pool.free.pop() {
            Some(id) => id,
            None if pool.all.len() >= MOST_SURFACES => return Err("too many pictures at once"),
            None => {
                let id = self.surface()?;
                pool.all.push(id);
                id
            }
        };
        Ok(Arc::new(Slot {
            card: Arc::clone(self),
            id,
        }))
    }

    fn surface(&self) -> Result<VAGenericID, Fault> {
        let fourcc = self.fourcc();
        let mut attribute = sys::VASurfaceAttrib {
            r#type: sys::VASurfaceAttribPixelFormat,
            flags: sys::VA_SURFACE_ATTRIB_SETTABLE,
            value: sys::VAGenericValue {
                r#type: sys::VAGenericValueTypeInteger,
                value: sys::VAValue {
                    i: fourcc.cast_signed(),
                    rest: 0,
                },
            },
        };
        let mut id = sys::VA_INVALID_ID;
        // SAFETY: a started display, room for one identifier and one
        // attribute.
        let status = unsafe {
            (self.display.va.create_surfaces)(
                self.display.handle,
                render_format(self.format.ten),
                self.format.size.0,
                self.format.size.1,
                &raw mut id,
                1,
                &raw mut attribute,
                1,
            )
        };
        self.display.va.check(status, "making room for a picture")?;
        Ok(id)
    }

    const fn fourcc(&self) -> u32 {
        if self.format.ten {
            sys::VA_FOURCC_P010
        } else {
            sys::VA_FOURCC_NV12
        }
    }

    /// `value` in a buffer of the context.
    pub(super) fn buffer<T: Plain>(
        self: &Arc<Self>,
        kind: VAEnum,
        value: &T,
    ) -> Result<Buffer, Fault> {
        self.raw_buffer(kind, ptr::from_ref(value).cast(), size_of::<T>())
    }

    /// The bytes of a slice in a buffer of the context.
    pub(super) fn data(self: &Arc<Self>, bytes: &[u8]) -> Result<Buffer, Fault> {
        self.raw_buffer(sys::VASliceDataBufferType, bytes.as_ptr(), bytes.len())
    }

    fn raw_buffer(
        self: &Arc<Self>,
        kind: VAEnum,
        from: *const u8,
        size: usize,
    ) -> Result<Buffer, Fault> {
        let mut id = sys::VA_INVALID_ID;
        // SAFETY: a context of this display. The callers give a pointer to
        // `size` bytes, which the call copies and does not write to.
        let status = unsafe {
            (self.display.va.create_buffer)(
                self.display.handle,
                self.context,
                kind,
                c_uint::try_from(size).map_err(|_| "a slice too large")?,
                1,
                from.cast_mut().cast(),
                &raw mut id,
            )
        };
        self.display.va.check(status, "giving a slice")?;
        Ok(Buffer {
            card: Arc::clone(self),
            id,
        })
    }

    /// Decode into `slot` the picture `about` describes, made of `slices`:
    /// each is described, then given.
    pub(super) fn decode(
        &self,
        slot: &Slot,
        about: &[Buffer],
        slices: &[Buffer],
    ) -> Result<(), Fault> {
        let (va, handle) = (self.display.va, self.display.handle);
        let ids = |buffers: &[Buffer]| buffers.iter().map(|buffer| buffer.id).collect::<Vec<_>>();
        let (mut about, mut slices) = (ids(about), ids(slices));
        // SAFETY: the context, the surface and the buffers are of this
        // display and live; a picture begun is ended whatever it says.
        unsafe {
            va.check(
                (va.begin_picture)(handle, self.context, slot.id),
                "starting a picture",
            )?;
            let mut parts = std::iter::once(&mut about[..]).chain(slices.chunks_mut(2));
            let given = parts.try_for_each(|part| {
                let count = c_int::try_from(part.len()).unwrap_or(0);
                let status = (va.render_picture)(handle, self.context, part.as_mut_ptr(), count);
                va.check(status, "giving a picture")
            });
            let ended = va.check((va.end_picture)(handle, self.context), "ending a picture");
            given.and(ended)
        }
    }

    /// Read what is shown of the picture in `id`.
    fn read(&self, id: VAGenericID, shown: (u32, u32, u32, u32)) -> Result<Planes, Fault> {
        let (va, handle) = (self.display.va, self.display.handle);
        // SAFETY: a surface of this display.
        let status = unsafe { (va.sync_surface)(handle, id) };
        // A damaged picture is shown as it is.
        if status != sys::VA_STATUS_ERROR_DECODING_ERROR {
            va.check(status, "waiting for a picture")?;
        }
        let mut image = locked(&self.image);
        if image.is_none() {
            *image = self.image().ok();
        }
        if let Some(image) = image.as_ref() {
            let (width, height) = self.format.size;
            // SAFETY: a surface and an image of this display, of this size.
            let status = unsafe { (va.get_image)(handle, id, 0, 0, width, height, image.image_id) };
            if va.check(status, "copying a picture").is_ok() {
                return self.copy(image, shown);
            }
        }
        // A driver that cannot copy lets the surface itself be read.
        let mut derived = sys::VAImage::zeroed();
        // SAFETY: a surface of this display and an image to write to.
        let status = unsafe { (va.derive_image)(handle, id, &raw mut derived) };
        va.check(status, "reaching a picture")?;
        let planes = self.copy(&derived, shown);
        // SAFETY: made above, and no longer mapped.
        unsafe { (va.destroy_image)(handle, derived.image_id) };
        planes
    }

    /// An image pictures can be copied to.
    fn image(&self) -> Result<sys::VAImage, Fault> {
        let (va, handle) = (self.display.va, self.display.handle);
        // SAFETY: a started display.
        let most = unsafe { (va.max_image_formats)(handle) };
        let mut formats =
            vec![sys::VAImageFormat::zeroed(); usize::try_from(most).unwrap_or(0).max(1)];
        let mut count = 0;
        // SAFETY: room for as many formats as the driver says it writes.
        let status =
            unsafe { (va.query_image_formats)(handle, formats.as_mut_ptr(), &raw mut count) };
        va.check(status, "asking for the formats of images")?;
        formats.truncate(usize::try_from(count).unwrap_or(0));
        let mut format = formats
            .into_iter()
            .find(|format| format.fourcc == self.fourcc())
            .ok_or("no image of this format")?;
        let mut image = sys::VAImage::zeroed();
        let side = |side: u32| c_int::try_from(side).unwrap_or(0);
        // SAFETY: a format the driver listed and an image to write to.
        let status = unsafe {
            (va.create_image)(
                handle,
                &raw mut format,
                side(self.format.size.0),
                side(self.format.size.1),
                &raw mut image,
            )
        };
        va.check(status, "making an image")?;
        Ok(image)
    }

    /// Copy what is shown out of `image`.
    fn copy(
        &self,
        image: &sys::VAImage,
        (x, y, width, height): (u32, u32, u32, u32),
    ) -> Result<Planes, Fault> {
        if image.format.fourcc != self.fourcc() || image.num_planes != 2 {
            return Err("an image of another format");
        }
        let (va, handle) = (self.display.va, self.display.handle);
        let mut start = ptr::null_mut();
        // SAFETY: the buffer of an image of this display.
        let status = unsafe { (va.map_buffer)(handle, image.buf, &raw mut start) };
        va.check(status, "mapping an image")?;
        let mapped = if start.is_null() {
            &[][..]
        } else {
            // SAFETY: mapped until below, `data_size` bytes long, and
            // nothing writes to it: the picture is decoded.
            unsafe { std::slice::from_raw_parts(start.cast::<u8>(), image.data_size as usize) }
        };
        let bytes = if self.format.ten { 2 } else { 1 };
        let plane = |plane: usize, x: u32, y: u32, row: u32, rows: u32| {
            let pitch = image.pitches[plane] as usize;
            let row = row as usize * bytes;
            let first = image.offsets[plane] as usize + y as usize * pitch + x as usize * bytes;
            let mut out = Vec::with_capacity(row * rows as usize);
            for line in 0..rows as usize {
                let from = first + line * pitch;
                out.extend_from_slice(mapped.get(from..from + row)?);
            }
            Some((out, row))
        };
        let across = width.div_ceil(2) * 2;
        let luma = plane(0, x, y, width, height);
        let chroma = plane(1, x / 2 * 2, y / 2, across, height.div_ceil(2));
        // SAFETY: mapped above; what was read is copied.
        unsafe { (va.unmap_buffer)(handle, image.buf) };
        let ((luma, luma_pitch), (chroma, chroma_pitch)) =
            luma.zip(chroma).ok_or("an image too short")?;
        Ok(Planes {
            ten: self.format.ten,
            luma,
            luma_pitch,
            chroma,
            chroma_pitch,
        })
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        let (va, handle) = (self.display.va, self.display.handle);
        let image = locked(&self.image).take();
        let surfaces = &mut locked(&self.pool).all;
        // SAFETY: made on this display and used by nothing any more: what
        // uses them holds the card. Those never made are not freed.
        unsafe {
            if let Some(image) = image {
                (va.destroy_image)(handle, image.image_id);
            }
            if self.context != sys::VA_INVALID_ID {
                (va.destroy_context)(handle, self.context);
            }
            if !surfaces.is_empty() {
                let count = c_int::try_from(surfaces.len()).unwrap_or(0);
                (va.destroy_surfaces)(handle, surfaces.as_mut_ptr(), count);
            }
            if self.config != sys::VA_INVALID_ID {
                (va.destroy_config)(handle, self.config);
            }
        }
    }
}

/// A buffer of a context, freed when dropped.
pub(super) struct Buffer {
    card: Arc<Card>,
    id: VAGenericID,
}

impl Drop for Buffer {
    fn drop(&mut self) {
        let display = &self.card.display;
        // SAFETY: a buffer of this display, freed once.
        unsafe { (display.va.destroy_buffer)(display.handle, self.id) };
    }
}

/// A surface in use, given back when the last one that uses it lets go.
#[derive(Debug)]
pub(super) struct Slot {
    card: Arc<Card>,
    pub(super) id: VAGenericID,
}

impl PartialEq for Slot {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        locked(&self.card.pool).free.push(self.id);
    }
}

/// A picture on the card, and what is shown of it.
pub(super) struct Shown {
    pub(super) slot: Arc<Slot>,
    pub(super) area: (u32, u32, u32, u32),
}

impl Surface for Shown {
    fn planes(&self) -> Option<Planes> {
        let read = self.slot.card.read(self.slot.id, self.area);
        read.inspect_err(|what| tracing::warn!(what, "a decoded picture could not be read"))
            .ok()
    }
}
