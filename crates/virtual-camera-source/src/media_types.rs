//! Media Foundation media types built from the shared format table, and
//! the reverse lookup used when a consumer picks one.

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use windows::Win32::Foundation::E_UNEXPECTED;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, MFCreateMediaType, MFMediaType_Video, MFNominalRange_16_235, MFVideoFormat_NV12,
    MFVideoFormat_YUY2, MFVideoInterlace_Progressive, MFVideoTransferMatrix_BT709,
    MF_MT_ALL_SAMPLES_INDEPENDENT, MF_MT_DEFAULT_STRIDE, MF_MT_FIXED_SIZE_SAMPLES,
    MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SAMPLE_SIZE, MF_MT_SUBTYPE, MF_MT_VIDEO_NOMINAL_RANGE,
    MF_MT_YUV_MATRIX,
};
use windows_core::GUID;

use crate::shared::formats::{self, Fourcc, MediaFormat, MEDIA_FORMATS};

/// The video subtype of `fourcc`.
fn subtype(fourcc: Fourcc) -> GUID {
    match fourcc {
        Fourcc::Nv12 => MFVideoFormat_NV12,
        Fourcc::Yuy2 => MFVideoFormat_YUY2,
    }
}

/// Two 32-bit values packed as Media Foundation expects (`MFSetAttributeSize`).
fn pack(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

fn unpack(value: u64) -> (u32, u32) {
    let high = u32::try_from(value >> 32).unwrap_or(u32::MAX);
    let low = u32::try_from(value & u64::from(u32::MAX)).unwrap_or(u32::MAX);
    (high, low)
}

/// The media type describing `format`: progressive, square pixels, every
/// sample a key frame, fixed sample size, tightly packed rows, BT.709
/// limited range (what Open Record's converter writes).
pub(crate) fn create(format: &MediaFormat) -> windows_core::Result<IMFMediaType> {
    let (Some(stride), Some(len)) = (format.stride(), format.frame_len()) else {
        return Err(E_UNEXPECTED.into());
    };
    let len = u32::try_from(len).map_err(|_| windows_core::Error::from(E_UNEXPECTED))?;
    // SAFETY: plain calls on a new media type; every GUID is a constant.
    unsafe {
        let media_type = MFCreateMediaType()?;
        media_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        media_type.SetGUID(&MF_MT_SUBTYPE, &subtype(format.fourcc))?;
        media_type.SetUINT64(&MF_MT_FRAME_SIZE, pack(format.width, format.height))?;
        media_type.SetUINT64(&MF_MT_FRAME_RATE, pack(format.fps_num, format.fps_den))?;
        media_type.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        media_type.SetUINT32(
            &MF_MT_INTERLACE_MODE,
            u32::try_from(MFVideoInterlace_Progressive.0).unwrap_or(2),
        )?;
        media_type.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        media_type.SetUINT32(&MF_MT_FIXED_SIZE_SAMPLES, 1)?;
        media_type.SetUINT32(&MF_MT_SAMPLE_SIZE, len)?;
        media_type.SetUINT32(&MF_MT_DEFAULT_STRIDE, stride)?;
        media_type.SetUINT32(
            &MF_MT_YUV_MATRIX,
            u32::try_from(MFVideoTransferMatrix_BT709.0).unwrap_or(1),
        )?;
        media_type.SetUINT32(
            &MF_MT_VIDEO_NOMINAL_RANGE,
            u32::try_from(MFNominalRange_16_235.0).unwrap_or(2),
        )?;
        Ok(media_type)
    }
}

/// Every advertised media type, in table order (default first).
pub(crate) fn create_all() -> windows_core::Result<Vec<Option<IMFMediaType>>> {
    MEDIA_FORMATS
        .iter()
        .map(|format| create(format).map(Some))
        .collect()
}

/// The table entry `media_type` describes, if it is one of ours. Only the
/// subtype, size and rate are compared; the table fixes the rest.
pub(crate) fn describe(media_type: &IMFMediaType) -> Option<MediaFormat> {
    // SAFETY: plain reads from a live media type.
    let (major, sub, size, rate) = unsafe {
        (
            media_type.GetGUID(&MF_MT_MAJOR_TYPE).ok()?,
            media_type.GetGUID(&MF_MT_SUBTYPE).ok()?,
            media_type.GetUINT64(&MF_MT_FRAME_SIZE).ok()?,
            media_type.GetUINT64(&MF_MT_FRAME_RATE).ok()?,
        )
    };
    if major != MFMediaType_Video {
        return None;
    }
    let fourcc = [Fourcc::Nv12, Fourcc::Yuy2]
        .into_iter()
        .find(|fourcc| subtype(*fourcc) == sub)?;
    let (width, height) = unpack(size);
    let (fps_num, fps_den) = unpack(rate);
    formats::find(
        &MEDIA_FORMATS,
        &MediaFormat::new(width, height, fourcc, fps_num, fps_den),
    )
}
