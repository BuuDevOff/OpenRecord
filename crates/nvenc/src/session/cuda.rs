//! Linux: the inputs are NVENC's own buffers, which a frame in CPU memory
//! is copied into (ADR-0401).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use super::{guard_intact, null_handle, unknown_handle, Handle, Session};
use crate::device::Guard;
use crate::error::{status, Failure};
use crate::sys::{self, Guarded, Plain};

/// An NV12 input buffer of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Input(pub(super) Handle);

/// The input buffers of a session, each with its size in pixels.
#[derive(Debug, Default)]
pub(crate) struct Inputs {
    buffers: Vec<(Input, u32, u32)>,
}

impl Inputs {
    /// Whether `input` is one of the session's.
    pub(super) fn holds(&self, input: Input) -> bool {
        self.buffers.iter().any(|(known, ..)| *known == input)
    }
}

/// An NV12 picture in CPU memory: its luma rows, then half as many rows of
/// interleaved chroma, all `stride` bytes apart.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Nv12<'a> {
    data: &'a [u8],
    stride: usize,
    width: u32,
    height: u32,
}

impl<'a> Nv12<'a> {
    /// The picture in `data`, or `None` when it is too short for that size.
    pub(crate) fn new(data: &'a [u8], stride: u32, (width, height): (u32, u32)) -> Option<Self> {
        let picture = Self {
            data,
            stride: stride as usize,
            width,
            height,
        };
        let last = picture.rows().checked_sub(1)?;
        let needed = picture
            .stride
            .checked_mul(last)?
            .checked_add(width as usize)?;
        (width > 0 && stride >= width && data.len() >= needed).then_some(picture)
    }

    /// The rows of both planes.
    const fn rows(&self) -> usize {
        self.height as usize + self.height as usize / 2
    }

    /// Copy the picture to rows `pitch` bytes apart.
    ///
    /// # Safety
    ///
    /// `target` must be valid for writes of `pitch` bytes for each row, and
    /// `pitch` at least the width.
    unsafe fn copy_to(&self, target: *mut u8, pitch: usize) {
        let width = self.width as usize;
        for (row, line) in self.data.chunks(self.stride).take(self.rows()).enumerate() {
            // SAFETY: `line` holds `width` bytes: `new` checked the length
            // of the data up to the end of the last row. The target has
            // room for them at `row * pitch` by this function's contract,
            // and is the driver's memory, apart from `data`.
            unsafe {
                std::ptr::copy_nonoverlapping(line.as_ptr(), target.add(row * pitch), width);
            }
        }
    }
}

impl Session {
    /// A new NV12 input buffer of `width` × `height` pixels.
    pub(crate) fn create_input(&mut self, width: u32, height: u32) -> Result<Input, Failure> {
        let (create, name) = entry!(self.api, create_input_buffer, "nvEncCreateInputBuffer")?;
        let mut params = Guarded::with_fill(sys::CreateInputBuffer::zeroed(), self.guard_fill);
        params.value.version = sys::version::CREATE_INPUT_BUFFER;
        params.value.width = width;
        params.value.height = height;
        params.value.buffer_fmt = sys::BUFFER_FORMAT_NV12;
        // SAFETY: live, initialized encoder; versioned structure followed by
        // slack.
        let code = unsafe { create(self.encoder.0, params.as_mut_ptr()) };
        self.check(name, code)?;
        guard_intact(name, &params)?;
        let input = Input(Handle(params.value.input_buffer));
        if input.0 .0.is_null() {
            return Err(null_handle(name));
        }
        self.inputs.buffers.push((input, width, height));
        Ok(input)
    }

    /// Copy `picture` into `input`, which no queued picture is read from.
    /// Returns the pitch of its rows there.
    pub(crate) fn write_input(
        &mut self,
        guard: &Guard<'_>,
        input: Input,
        picture: &Nv12<'_>,
    ) -> Result<u32, Failure> {
        let (lock, lock_name) = entry!(self.api, lock_input_buffer, "nvEncLockInputBuffer")?;
        let (unlock, unlock_name) =
            entry!(self.api, unlock_input_buffer, "nvEncUnlockInputBuffer")?;
        self.check_guard(lock_name, guard)?;
        if !self
            .inputs
            .buffers
            .contains(&(input, picture.width, picture.height))
        {
            return Err(unknown_handle(lock_name));
        }
        let mut params = Guarded::with_fill(sys::LockInputBuffer::zeroed(), self.guard_fill);
        params.value.version = sys::version::LOCK_INPUT_BUFFER;
        params.value.input_buffer = input.0 .0;
        // SAFETY: live encoder; versioned structure followed by slack,
        // naming an input buffer of this session.
        let code = unsafe { lock(self.encoder.0, params.as_mut_ptr()) };
        self.check(lock_name, code)?;
        let (target, pitch) = (params.value.buffer_data_ptr, params.value.pitch);
        let writable = !target.is_null() && pitch >= picture.width;
        if writable {
            // SAFETY: while the buffer is locked, the driver gives its
            // memory at `bufferDataPtr`: the NV12 planes of a buffer made
            // for this very size, one after the other, in rows of `pitch`
            // bytes, which is at least the width.
            unsafe { picture.copy_to(target.cast(), pitch as usize) };
        }
        // SAFETY: the buffer was locked above; nothing writes to it any
        // more.
        let code = unsafe { unlock(self.encoder.0, input.0 .0) };
        self.check(unlock_name, code)?;
        guard_intact(lock_name, &params)?;
        if !writable {
            return Err(Failure {
                call: lock_name,
                status: status::GENERIC,
                detail: format!("the driver gave no memory, or rows of {pitch} bytes"),
            });
        }
        Ok(pitch)
    }

    /// Release every input left, before the encoder is destroyed.
    pub(super) fn release_inputs(&mut self, encoder: sys::Encoder) {
        let Some(destroy) = self.api.destroy_input_buffer else {
            return;
        };
        for (input, ..) in self.inputs.buffers.drain(..) {
            // SAFETY: an input buffer of this live session, released once.
            let _ = unsafe { destroy(encoder, input.0 .0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_are_copied_from_one_stride_to_another() {
        // 4x2 in rows of 6: two of luma, one of chroma, without the last
        // row's padding.
        let data = [
            1, 2, 3, 4, 99, 99, 5, 6, 7, 8, 99, 99, 128, 129, 130, 131_u8,
        ];
        let picture = Nv12::new(&data, 6, (4, 2)).unwrap();
        let mut target = [0_u8; 15];
        // SAFETY: three rows of five bytes.
        unsafe { picture.copy_to(target.as_mut_ptr(), 5) };
        assert_eq!(
            target,
            [1, 2, 3, 4, 0, 5, 6, 7, 8, 0, 128, 129, 130, 131, 0]
        );
    }

    #[test]
    fn a_picture_shorter_than_its_size_is_refused() {
        let data = [0_u8; 16];
        assert!(Nv12::new(&data, 6, (4, 2)).is_some());
        assert!(
            Nv12::new(&data[..15], 6, (4, 2)).is_none(),
            "one byte short"
        );
        assert!(Nv12::new(&data, 3, (4, 2)).is_none(), "rows overlap");
        assert!(Nv12::new(&data, 0, (0, 0)).is_none(), "nothing");
        assert!(Nv12::new(&data, u32::MAX, (4, u32::MAX)).is_none());
    }
}
