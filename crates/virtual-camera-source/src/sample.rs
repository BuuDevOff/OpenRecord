//! Building one `IMFSample` from a tightly packed frame.
//!
//! As the Frame Server documentation requires, samples come from
//! `MFCreateSample` and buffers from a standard allocator
//! (`MFCreate2DMediaBuffer`, recommended for system-memory NV12 and YUY2),
//! and carry a QPC-based time and a duration.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use windows::Win32::Foundation::E_UNEXPECTED;
use windows::Win32::Media::MediaFoundation::{
    IMF2DBuffer2, IMFSample, MF2DBuffer_LockFlags_Write, MFCreate2DMediaBuffer, MFCreateSample,
    MFSampleExtension_Token,
};
use windows_core::{IUnknown, Interface};

use crate::shared::formats::{copy_rows, Fourcc, MediaFormat};

fn unexpected() -> windows_core::Error {
    E_UNEXPECTED.into()
}

/// Rows and bytes per row of `format`, both planes of NV12 counted as one
/// run of rows with the same pitch: in a 2D buffer the interleaved chroma
/// plane follows the luma plane with the luma pitch.
fn rows(format: &MediaFormat) -> Option<(usize, usize)> {
    let height = usize::try_from(format.height).ok()?;
    let row_bytes = usize::try_from(format.stride()?).ok()?;
    let rows = match format.fourcc {
        Fourcc::Nv12 => height.checked_add(height.checked_div(2)?)?,
        Fourcc::Yuy2 => height,
    };
    Some((rows, row_bytes))
}

/// A sample of `format` holding `frame`, stamped with `time` and lasting
/// `duration` (100 ns units), carrying the request's `token`.
pub(crate) fn build(
    format: &MediaFormat,
    frame: &[u8],
    time: i64,
    duration: i64,
    token: Option<&IUnknown>,
) -> windows_core::Result<IMFSample> {
    let (rows, row_bytes) = rows(format).ok_or_else(unexpected)?;
    // SAFETY: plain calls creating a sample and a buffer of the
    // negotiated size and layout.
    let (sample, buffer) = unsafe {
        (
            MFCreateSample()?,
            MFCreate2DMediaBuffer(format.width, format.height, format.fourcc.code(), false)?,
        )
    };
    let buffer2d: IMF2DBuffer2 = buffer.cast()?;
    let mut scanline0 = std::ptr::null_mut::<u8>();
    let mut pitch = 0i32;
    let mut start = std::ptr::null_mut::<u8>();
    let mut length = 0u32;
    // SAFETY: all four are valid out-parameters. On success the buffer is
    // locked for writing until Unlock2D below.
    unsafe {
        buffer2d.Lock2DSize(
            MF2DBuffer_LockFlags_Write,
            &raw mut scanline0,
            &raw mut pitch,
            &raw mut start,
            &raw mut length,
        )
    }?;
    let copied = (|| {
        let pitch = usize::try_from(pitch).ok().filter(|p| *p >= row_bytes)?;
        let length = usize::try_from(length).ok()?;
        // Top-down rows (fBottomUp was false), so scanline 0 lies at or
        // after the start of the buffer.
        let offset = scanline0.addr().checked_sub(start.addr())?;
        if start.is_null() || offset > length {
            return None;
        }
        // SAFETY: Lock2DSize returned `start` and `length` as the locked
        // memory of this buffer, writable until Unlock2D; nothing else
        // accesses it meanwhile, and the slice does not outlive the lock.
        let memory = unsafe { std::slice::from_raw_parts_mut(start, length) };
        let target = memory.get_mut(offset..)?;
        copy_rows(frame, row_bytes, target, pitch, row_bytes, rows).then_some(())
    })();
    // SAFETY: unlocks the lock taken above, once.
    unsafe { buffer2d.Unlock2D() }?;
    copied.ok_or_else(unexpected)?;
    // SAFETY: plain calls on the new buffer and sample.
    unsafe {
        let contiguous = buffer2d.GetContiguousLength()?;
        buffer.SetCurrentLength(contiguous)?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
        if let Some(token) = token {
            sample.SetUnknown(&MFSampleExtension_Token, token)?;
        }
    }
    Ok(sample)
}
