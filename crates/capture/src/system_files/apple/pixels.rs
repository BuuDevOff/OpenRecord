//! The pictures Apple's decoders give, read when they are wanted.

use objc2_core_foundation::{CFRetained, CFString};
use objc2_core_video::{
    kCVImageBufferColorPrimariesKey, kCVImageBufferTransferFunctionKey,
    kCVImageBufferYCbCrMatrixKey, kCVPixelFormatType_420YpCbCr10BiPlanarFullRange,
    kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, kCVReturnSuccess,
    CVColorPrimariesGetIntegerCodePointForString, CVPixelBuffer,
    CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight,
    CVPixelBufferGetHeightOfPlane, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    CVTransferFunctionGetIntegerCodePointForString, CVYCbCrMatrixGetIntegerCodePointForString,
};

use super::super::media::Colour;
use super::super::video::{Planes, Surface};

/// The layout asked of the decoders: luma, then Cb and Cr side by side.
pub(super) const fn layout(ten: bool, full: bool) -> u32 {
    match (ten, full) {
        (false, false) => kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
        (false, true) => kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
        (true, false) => kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange,
        (true, true) => kCVPixelFormatType_420YpCbCr10BiPlanarFullRange,
    }
}

/// A picture in memory of Core Video.
pub(super) struct Pixels(CFRetained<CVPixelBuffer>);

// SAFETY: Core Video counts its references across threads, and the pixels
// are only read, between a lock and an unlock.
unsafe impl Send for Pixels {}

impl Pixels {
    pub(super) const fn new(buffer: CFRetained<CVPixelBuffer>) -> Self {
        Self(buffer)
    }

    pub(super) fn size(&self) -> (u32, u32) {
        let side = |side: usize| u32::try_from(side).unwrap_or(0);
        (
            side(CVPixelBufferGetWidth(&self.0)),
            side(CVPixelBufferGetHeight(&self.0)),
        )
    }

    /// The colour the decoder says it has. Its range is that of the layout.
    pub(super) fn colour(&self) -> Colour {
        let said = |key: &'static CFString,
                    code: extern "C-unwind" fn(Option<&CFString>) -> i32| {
            // SAFETY: no mode is asked for.
            let value = unsafe { self.0.attachment(key, std::ptr::null_mut()) }?;
            u8::try_from(code(value.downcast_ref::<CFString>())).ok()
        };
        // SAFETY: constants of Core Video.
        let (primaries, transfer, matrix) = unsafe {
            (
                kCVImageBufferColorPrimariesKey,
                kCVImageBufferTransferFunctionKey,
                kCVImageBufferYCbCrMatrixKey,
            )
        };
        let format = CVPixelBufferGetPixelFormatType(&self.0);
        Colour {
            primaries: said(primaries, CVColorPrimariesGetIntegerCodePointForString).unwrap_or(0),
            transfer: said(transfer, CVTransferFunctionGetIntegerCodePointForString).unwrap_or(0),
            matrix: said(matrix, CVYCbCrMatrixGetIntegerCodePointForString).unwrap_or(0),
            full: Some(format == layout(false, true) || format == layout(true, true)),
        }
    }

    /// The bytes of plane `index`, which must be locked, and of a row.
    fn plane(&self, index: usize) -> Option<(Vec<u8>, usize)> {
        let pitch = CVPixelBufferGetBytesPerRowOfPlane(&self.0, index);
        let length = pitch.checked_mul(CVPixelBufferGetHeightOfPlane(&self.0, index))?;
        let first = CVPixelBufferGetBaseAddressOfPlane(&self.0, index).cast::<u8>();
        if first.is_null() || length == 0 {
            return None;
        }
        // SAFETY: a locked plane has all its rows of `pitch` bytes from
        // its base address on, and nothing writes to a decoded picture.
        let bytes = unsafe { std::slice::from_raw_parts(first, length) };
        Some((bytes.to_vec(), pitch))
    }
}

impl Surface for Pixels {
    fn planes(&self) -> Option<Planes> {
        let format = CVPixelBufferGetPixelFormatType(&self.0);
        let ten = format == layout(true, false) || format == layout(true, true);
        if !ten && format != layout(false, false) && format != layout(false, true) {
            return None;
        }
        let only_read = CVPixelBufferLockFlags::ReadOnly;
        // SAFETY: the buffer lives; it is unlocked below, with the same flag.
        if unsafe { CVPixelBufferLockBaseAddress(&self.0, only_read) } != kCVReturnSuccess {
            return None;
        }
        let planes = self.plane(0).zip(self.plane(1));
        // SAFETY: locked just above.
        unsafe { CVPixelBufferUnlockBaseAddress(&self.0, only_read) };
        let ((luma, luma_pitch), (chroma, chroma_pitch)) = planes?;
        Some(Planes {
            ten,
            luma,
            luma_pitch,
            chroma,
            chroma_pitch,
        })
    }
}
