//! An encoder of the driver: its config, context, surfaces and buffers,
//! freed together. Every call that encodes is here.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use std::ffi::{c_int, c_void};
use std::ptr;
use std::sync::Arc;

use openrecord_application::ports::encoding::EncoderError;

use super::bits::Nal;
use super::choice::VaEntry;
use super::device::Display;
use super::library::{backend_error, Library};
use super::sys::{self, Plain, VAGenericID, VA_INVALID_ID};

/// Pictures handed over and not read back yet, at most: the encoder works
/// on one while the next is copied.
pub const SLOTS: usize = 2;
/// Reconstructed pictures: the one being written and the one it reads, for
/// each picture in flight.
const RECONSTRUCTED: usize = SLOTS + 1;
/// Surfaces of an encoder.
const SURFACES: u32 = 5;
/// Pieces a coded buffer is read in, at most: a list that does not end is
/// a driver's mistake.
const MAX_SEGMENTS: usize = 256;

/// An NV12 picture in memory.
#[derive(Debug, Clone, Copy)]
pub struct Nv12<'a> {
    /// The luma rows, then the chroma rows, `stride` bytes apart; at least
    /// `stride * (height + height / 2)` bytes.
    pub data: &'a [u8],
    /// Width in pixels, even.
    pub width: usize,
    /// Height in pixels, even.
    pub height: usize,
    /// Bytes from one row to the next.
    pub stride: usize,
}

/// One encoder on a display.
#[derive(Debug)]
pub struct Context {
    display: Arc<Display>,
    config: VAGenericID,
    encoder: VAGenericID,
    /// [`SLOTS`] surfaces for the pictures in, then [`RECONSTRUCTED`].
    surfaces: Vec<VAGenericID>,
    coded: Vec<VAGenericID>,
    /// An image pictures go through when the driver does not show the
    /// memory of its surfaces.
    image: Option<sys::VAImage>,
    size: (u32, u32),
    /// Whether the driver sets the status of a coded buffer.
    status: bool,
    /// Whether pictures are written into the surfaces' own memory.
    direct: bool,
}

impl Context {
    /// An encoder of `entry` with the rate control `control`, given the
    /// headers `packed`, for pictures of `size`, whole macroblocks.
    pub fn open(
        display: Arc<Display>,
        entry: &VaEntry,
        control: u32,
        packed: u32,
        size: (u32, u32),
    ) -> Result<Self, EncoderError> {
        // Dropped on the way out, it frees what was made so far.
        let mut this = Self {
            display,
            config: VA_INVALID_ID,
            encoder: VA_INVALID_ID,
            surfaces: Vec::new(),
            coded: Vec::new(),
            image: None,
            size,
            // Mesa up to version 22 at least leaves the field as the
            // memory was (`vlVaMapBuffer`).
            status: !entry.is_mesa(),
            direct: entry.shows_surfaces(),
        };
        let va = Arc::clone(&this.display.va);
        let handle = this.display.handle;
        let mut attributes = vec![
            sys::VAConfigAttrib {
                r#type: sys::VAConfigAttribRTFormat,
                value: sys::VA_RT_FORMAT_YUV420,
            },
            sys::VAConfigAttrib {
                r#type: sys::VAConfigAttribRateControl,
                value: control,
            },
        ];
        if packed != 0 {
            attributes.push(sys::VAConfigAttrib {
                r#type: sys::VAConfigAttribEncPackedHeaders,
                value: packed,
            });
        }
        // SAFETY: the display is initialized, the array has the length
        // given, and the identifier is written on success only.
        let status = unsafe {
            (va.create_config)(
                handle,
                entry.profile,
                entry.entrypoint,
                attributes.as_mut_ptr(),
                int(attributes.len()),
                &raw mut this.config,
            )
        };
        va.check(status, "create the encoder's config")?;
        let mut format = sys::VASurfaceAttrib {
            r#type: sys::VASurfaceAttribPixelFormat,
            flags: sys::VA_SURFACE_ATTRIB_SETTABLE,
            value: sys::VAGenericValue::integer(sys::VA_FOURCC_NV12.cast_signed()),
        };
        let mut surfaces = vec![VA_INVALID_ID; SURFACES as usize];
        // SAFETY: as above; the array has room for as many surfaces as are
        // asked for.
        let status = unsafe {
            (va.create_surfaces)(
                handle,
                sys::VA_RT_FORMAT_YUV420,
                size.0,
                size.1,
                surfaces.as_mut_ptr(),
                SURFACES,
                &raw mut format,
                1,
            )
        };
        va.check(status, "create the surfaces")?;
        this.surfaces = surfaces;
        // SAFETY: a config and surfaces of this display.
        let status = unsafe {
            (va.create_context)(
                handle,
                this.config,
                size.0.cast_signed(),
                size.1.cast_signed(),
                sys::VA_PROGRESSIVE,
                this.surfaces.as_mut_ptr(),
                int(this.surfaces.len()),
                &raw mut this.encoder,
            )
        };
        va.check(status, "create the encoder")?;
        // No picture is larger than its samples, its headers aside.
        let most = size.0 * size.1 * 3 / 2 + 65_536;
        for _ in 0..SLOTS {
            let mut coded = VA_INVALID_ID;
            // SAFETY: a context of this display; without data, the driver
            // only allocates.
            let status = unsafe {
                (va.create_buffer)(
                    handle,
                    this.encoder,
                    sys::VAEncCodedBufferType,
                    most,
                    1,
                    ptr::null_mut(),
                    &raw mut coded,
                )
            };
            va.check(status, "create a buffer for the stream")?;
            this.coded.push(coded);
        }
        Ok(this)
    }

    /// The surface of the pictures in `slot`.
    pub fn input(&self, slot: usize) -> VAGenericID {
        self.surfaces[slot % SLOTS]
    }

    /// The buffer of the stream of `slot`.
    pub fn coded(&self, slot: usize) -> VAGenericID {
        self.coded[slot % SLOTS]
    }

    /// The surface the `number`th picture is reconstructed in.
    pub fn reconstructed(&self, number: usize) -> VAGenericID {
        self.surfaces[SLOTS + number % RECONSTRUCTED]
    }

    /// Copy `picture` into the surface of `slot`, its last column and row
    /// repeated up to whole macroblocks.
    ///
    /// Straight into the surface's memory where that is safe
    /// ([`VaEntry::shows_surfaces`]), through an image of ours elsewhere.
    pub fn upload(&mut self, slot: usize, picture: Nv12<'_>) -> Result<(), EncoderError> {
        let surface = self.input(slot);
        let va = Arc::clone(&self.display.va);
        let handle = self.display.handle;
        if self.direct {
            let mut image = sys::VAImage::zeroed();
            // SAFETY: a surface of this display that no picture in flight
            // uses.
            let status = unsafe { (va.derive_image)(handle, surface, &raw mut image) };
            if status == sys::VA_STATUS_SUCCESS {
                let filled =
                    Layout::of(&image, self.size).map(|layout| self.fill(&image, layout, picture));
                // SAFETY: the image was derived above and is unmapped.
                unsafe { (va.destroy_image)(handle, image.image_id) };
                if let Ok(filled) = filled {
                    return filled;
                }
            }
            tracing::debug!("the driver does not show its surfaces; copying through an image");
            self.direct = false;
        }
        let image = if let Some(image) = self.image {
            image
        } else {
            *self.image.insert(self.nv12_image()?)
        };
        self.fill(&image, Layout::of(&image, self.size)?, picture)?;
        let (width, height) = self.size;
        // SAFETY: a surface and an unmapped image of this display, of the
        // same size.
        let status = unsafe {
            (va.put_image)(
                handle,
                surface,
                image.image_id,
                0,
                0,
                width,
                height,
                0,
                0,
                width,
                height,
            )
        };
        va.check(status, "copy a picture to the card")
    }

    /// An NV12 image as large as the surfaces.
    fn nv12_image(&self) -> Result<sys::VAImage, EncoderError> {
        let (va, handle) = (&self.display.va, self.display.handle);
        // SAFETY: the display is initialized.
        let most = unsafe { (va.max_image_formats)(handle) };
        let mut formats =
            vec![sys::VAImageFormat::zeroed(); usize::try_from(most).unwrap_or(0).max(1)];
        let mut count = 0;
        // SAFETY: the array has room for as many as the driver says.
        let status =
            unsafe { (va.query_image_formats)(handle, formats.as_mut_ptr(), &raw mut count) };
        va.check(status, "list the image formats")?;
        formats.truncate(usize::try_from(count).unwrap_or(0));
        let mut format = formats
            .into_iter()
            .find(|format| format.fourcc == sys::VA_FOURCC_NV12)
            .ok_or_else(|| backend_error("the driver has no NV12 images".to_owned()))?;
        let mut image = sys::VAImage::zeroed();
        // SAFETY: a format the driver listed; the image is written on
        // success only.
        let status = unsafe {
            (va.create_image)(
                handle,
                &raw mut format,
                self.size.0.cast_signed(),
                self.size.1.cast_signed(),
                &raw mut image,
            )
        };
        va.check(status, "create an image")?;
        Ok(image)
    }

    /// Write `picture` into `image`, laid out as `layout`.
    fn fill(
        &self,
        image: &sys::VAImage,
        layout: Layout,
        picture: Nv12<'_>,
    ) -> Result<(), EncoderError> {
        let (va, handle) = (&self.display.va, self.display.handle);
        let mut memory: *mut c_void = ptr::null_mut();
        // SAFETY: the buffer of a live image.
        let status = unsafe { (va.map_buffer)(handle, image.buf, &raw mut memory) };
        va.check(status, "map an image")?;
        let written = if memory.is_null() {
            Err(backend_error("an image maps to no memory".to_owned()))
        } else {
            // SAFETY: the driver mapped `data_size` bytes there, ours alone
            // until they are unmapped below.
            layout.copy(picture, unsafe {
                std::slice::from_raw_parts_mut(memory.cast::<u8>(), image.data_size as usize)
            });
            Ok(())
        };
        // SAFETY: mapped above.
        let status = unsafe { (va.unmap_buffer)(handle, image.buf) };
        written.and_then(|()| va.check(status, "unmap an image"))
    }

    /// Start the list of buffers of a picture.
    pub fn picture(&self) -> Submission<'_> {
        Submission {
            context: self,
            buffers: Vec::with_capacity(12),
        }
    }

    /// Whether the picture of `slot` is encoded. Some drivers only know
    /// once they are waited for, and say no until then.
    pub fn ready(&self, slot: usize) -> bool {
        let mut status = 0;
        // SAFETY: a surface of this display, and an integer to write to.
        let answered = unsafe {
            (self.display.va.query_surface_status)(
                self.display.handle,
                self.input(slot),
                &raw mut status,
            )
        };
        answered == sys::VA_STATUS_SUCCESS && status == sys::VASurfaceReady
    }

    /// Wait for the picture of `slot` and copy its stream.
    pub fn read(&self, slot: usize) -> Result<Vec<u8>, EncoderError> {
        let (va, handle) = (&self.display.va, self.display.handle);
        // SAFETY: a surface of this display.
        let status = unsafe { (va.sync_surface)(handle, self.input(slot)) };
        va.check(status, "wait for a picture")?;
        let coded = self.coded(slot);
        let mut memory: *mut c_void = ptr::null_mut();
        // SAFETY: a coded buffer nothing writes to any more.
        let status = unsafe { (va.map_buffer)(handle, coded, &raw mut memory) };
        va.check(status, "map the stream")?;
        // SAFETY: a mapped coded buffer is a list of segments.
        let stream = unsafe { segments(memory.cast(), self.status) };
        // SAFETY: mapped above.
        let status = unsafe { (va.unmap_buffer)(handle, coded) };
        let stream = stream?;
        va.check(status, "unmap the stream")?;
        Ok(stream)
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        let (va, handle) = (&self.display.va, self.display.handle);
        // SAFETY: each object is of this display, freed once, what uses
        // another before that other. The driver waits for its own work.
        unsafe {
            if let Some(image) = self.image {
                (va.destroy_image)(handle, image.image_id);
            }
            for &coded in &self.coded {
                (va.destroy_buffer)(handle, coded);
            }
            if self.encoder != VA_INVALID_ID {
                (va.destroy_context)(handle, self.encoder);
            }
            if !self.surfaces.is_empty() {
                (va.destroy_surfaces)(handle, self.surfaces.as_mut_ptr(), int(self.surfaces.len()));
            }
            if self.config != VA_INVALID_ID {
                (va.destroy_config)(handle, self.config);
            }
        }
    }
}

/// A count as C's `int`; every one here is small.
fn int(count: usize) -> c_int {
    c_int::try_from(count).unwrap_or(c_int::MAX)
}

/// The bytes of a list of coded segments, whose status is read when the
/// driver sets it.
///
/// # Safety
///
/// `segment` is null or a mapped coded buffer.
unsafe fn segments(
    mut segment: *const sys::VACodedBufferSegment,
    status: bool,
) -> Result<Vec<u8>, EncoderError> {
    let mut stream = Vec::new();
    for _ in 0..MAX_SEGMENTS {
        if segment.is_null() {
            return Ok(stream);
        }
        // SAFETY: the caller's contract: a segment of the list.
        let piece = unsafe { segment.read() };
        let wrong =
            sys::VA_CODED_BUF_STATUS_SLICE_OVERFLOW_MASK | sys::VA_CODED_BUF_STATUS_BAD_BITSTREAM;
        if status && piece.status & wrong != 0 {
            return Err(backend_error(format!(
                "the driver says a picture is not usable (status {:#x})",
                piece.status
            )));
        }
        if !piece.buf.is_null() {
            // SAFETY: the driver keeps `size` bytes there while the buffer
            // is mapped.
            stream.extend_from_slice(unsafe {
                std::slice::from_raw_parts(piece.buf.cast::<u8>(), piece.size as usize)
            });
        }
        segment = piece.next.cast();
    }
    Err(backend_error("the stream's list does not end".to_owned()))
}

/// The buffers of one picture, freed when it was handed over or given up.
#[derive(Debug)]
pub struct Submission<'a> {
    context: &'a Context,
    buffers: Vec<VAGenericID>,
}

/// `VAEncMiscParameterBuffer`: a type, then the parameter itself.
#[repr(C)]
#[derive(Clone, Copy)]
struct Misc<T> {
    r#type: sys::VAEnum,
    data: T,
}

// SAFETY: `repr(C)`, an integer and plain data.
unsafe impl<T: Plain> Plain for Misc<T> {}

impl Submission<'_> {
    fn va(&self) -> (&Library, sys::VADisplay) {
        (&self.context.display.va, self.context.display.handle)
    }

    /// `size` bytes at `data` as a buffer of `kind`.
    ///
    /// # Safety
    ///
    /// `data` points to `size` bytes, laid out as `kind` says.
    unsafe fn buffer(
        &mut self,
        kind: sys::VAEnum,
        size: usize,
        data: *const c_void,
    ) -> Result<(), EncoderError> {
        let mut buffer = VA_INVALID_ID;
        let (va, handle) = self.va();
        // SAFETY: the caller's contract; the driver copies the data and
        // does not write to it.
        let status = unsafe {
            (va.create_buffer)(
                handle,
                self.context.encoder,
                kind,
                u32::try_from(size).unwrap_or(0),
                1,
                data.cast_mut(),
                &raw mut buffer,
            )
        };
        va.check(status, "hand over a picture's parameters")?;
        self.buffers.push(buffer);
        Ok(())
    }

    /// Add a parameter buffer of `kind`.
    pub fn parameter<T: Plain>(
        &mut self,
        kind: sys::VAEnum,
        parameter: &T,
    ) -> Result<(), EncoderError> {
        // SAFETY: a structure of libva's, whole.
        unsafe { self.buffer(kind, size_of::<T>(), ptr::from_ref(parameter).cast()) }
    }

    /// Add a miscellaneous parameter of `kind`.
    pub fn misc<T: Plain>(&mut self, kind: sys::VAEnum, data: T) -> Result<(), EncoderError> {
        self.parameter(
            sys::VAEncMiscParameterBufferType,
            &Misc { r#type: kind, data },
        )
    }

    /// Add a header of `kind`, `units` one after the other. Only the last
    /// may end inside a byte.
    pub fn header(&mut self, kind: u32, units: &[Nal]) -> Result<(), EncoderError> {
        let Some((last, before)) = units.split_last() else {
            return Ok(());
        };
        let start: usize = before.iter().map(|unit| unit.bytes.len()).sum();
        self.parameter(
            sys::VAEncPackedHeaderParameterBufferType,
            &sys::VAEncPackedHeaderParameterBuffer {
                r#type: kind,
                bit_length: u32::try_from(start * 8 + last.bit_length).unwrap_or(0),
                has_emulation_bytes: 1,
                ..Plain::zeroed()
            },
        )?;
        let bytes: Vec<u8> = units
            .iter()
            .flat_map(|unit| unit.bytes.iter().copied())
            .collect();
        // SAFETY: the bytes of a vector.
        unsafe {
            self.buffer(
                sys::VAEncPackedHeaderDataBufferType,
                bytes.len(),
                bytes.as_ptr().cast(),
            )
        }
    }

    /// Have the picture of `slot` encoded with these buffers.
    pub fn encode(mut self, slot: usize) -> Result<(), EncoderError> {
        let context = self.context;
        let (va, handle) = (&context.display.va, context.display.handle);
        // SAFETY: a context and a surface of this display.
        let status = unsafe { (va.begin_picture)(handle, context.encoder, context.input(slot)) };
        va.check(status, "begin a picture")?;
        // SAFETY: buffers of this context, alive until this value drops. A
        // picture that was begun is always ended.
        let (rendered, ended) = unsafe {
            (
                (va.render_picture)(
                    handle,
                    context.encoder,
                    self.buffers.as_mut_ptr(),
                    int(self.buffers.len()),
                ),
                (va.end_picture)(handle, context.encoder),
            )
        };
        va.check(rendered, "describe a picture")?;
        va.check(ended, "encode a picture")
    }
}

impl Drop for Submission<'_> {
    fn drop(&mut self) {
        let (va, handle) = self.va();
        for &buffer in &self.buffers {
            // SAFETY: ours, and `vaEndPicture` has read it.
            unsafe { (va.destroy_buffer)(handle, buffer) };
        }
    }
}

/// Where the rows of an NV12 image are, checked against its size.
#[derive(Debug, Clone, Copy)]
struct Layout {
    width: usize,
    height: usize,
    /// Offset and pitch of the luma and of the chroma rows.
    planes: [(usize, usize); 2],
}

impl Layout {
    fn of(image: &sys::VAImage, (width, height): (u32, u32)) -> Result<Self, EncoderError> {
        let layout = Self {
            width: width as usize,
            height: height as usize,
            planes: [0, 1]
                .map(|plane| (image.offsets[plane] as usize, image.pitches[plane] as usize)),
        };
        let fits = layout
            .planes
            .iter()
            .zip([layout.height, layout.height / 2])
            .all(|(&(offset, pitch), rows)| {
                pitch >= layout.width && offset + pitch * rows <= image.data_size as usize
            });
        if image.format.fourcc != sys::VA_FOURCC_NV12 || image.num_planes < 2 || !fits {
            return Err(backend_error(format!(
                "the driver's image is not NV12 as asked (format {:#x}, {} bytes)",
                image.format.fourcc, image.data_size
            )));
        }
        Ok(layout)
    }

    /// Copy `picture` into `memory`, repeating its edges.
    fn copy(&self, picture: Nv12<'_>, memory: &mut [u8]) {
        let chroma = picture.stride * picture.height;
        let sources = [
            (0, picture.height, self.height, 1),
            (chroma, picture.height / 2, self.height / 2, 2),
        ];
        for ((start, rows, all_rows, step), (offset, pitch)) in sources.into_iter().zip(self.planes)
        {
            for row in 0..all_rows {
                let from = start + row.min(rows - 1) * picture.stride;
                let source = &picture.data[from..from + picture.width];
                let to = &mut memory[offset + row * pitch..][..self.width];
                let (inside, beyond) = to.split_at_mut(picture.width);
                inside.copy_from_slice(source);
                let edge = &source[picture.width - step..];
                for samples in beyond.chunks_exact_mut(step) {
                    samples.copy_from_slice(edge);
                }
            }
        }
    }
}

const _: () = assert!(SURFACES as usize == SLOTS + RECONSTRUCTED);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fills_whole_macroblocks_by_its_edges() {
        let mut image = sys::VAImage::zeroed();
        image.format.fourcc = sys::VA_FOURCC_NV12;
        image.num_planes = 2;
        image.pitches = [20, 20, 0];
        image.offsets = [4, 4 + 20 * 16, 0];
        image.data_size = 4 + 20 * 24;
        let layout = Layout::of(&image, (16, 16)).unwrap();
        // 14 x 14, rows 15 bytes apart, each luma row its own number and
        // chroma pairs of 100 and 200.
        let mut data = Vec::new();
        for row in 0..14 {
            data.extend([row; 14]);
            data.push(0xEE);
        }
        for _ in 0..7 {
            data.extend([100, 200].repeat(7));
            data.push(0xEE);
        }
        let mut memory = vec![0xAA; image.data_size as usize];
        layout.copy(
            Nv12 {
                data: &data,
                width: 14,
                height: 14,
                stride: 15,
            },
            &mut memory,
        );
        for row in 0..16_usize {
            let line = &memory[4 + row * 20..][..20];
            assert_eq!(line[..16], [u8::try_from(row.min(13)).unwrap(); 16]);
            assert_eq!(line[16..], [0xAA; 4], "outside the picture");
        }
        for row in 0..8 {
            assert_eq!(memory[324 + row * 20..][..16], [100, 200].repeat(8));
        }
        image.data_size -= 1;
        assert!(Layout::of(&image, (16, 16)).is_err(), "too small");
    }
}
