//! The colour of the pictures, as CoreVideo and VideoToolbox say it
//! (macOS, ADR-0130, ADR-0386).

#![allow(unsafe_code)]
#![warn(clippy::undocumented_unsafe_blocks)]

use objc2_core_foundation::CFString;
use objc2_core_video::{
    kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_EBU_3213,
    kCVImageBufferColorPrimaries_ITU_R_2020, kCVImageBufferColorPrimaries_ITU_R_709_2,
    kCVImageBufferColorPrimaries_P3_D65, kCVImageBufferColorPrimaries_SMPTE_C,
    kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_2100_HLG,
    kCVImageBufferTransferFunction_ITU_R_709_2, kCVImageBufferTransferFunction_Linear,
    kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ, kCVImageBufferTransferFunction_sRGB,
    kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_2020,
    kCVImageBufferYCbCrMatrix_ITU_R_601_4, kCVImageBufferYCbCrMatrix_ITU_R_709_2,
};
use objc2_video_toolbox::{
    kVTCompressionPropertyKey_ColorPrimaries, kVTCompressionPropertyKey_TransferFunction,
    kVTCompressionPropertyKey_YCbCrMatrix,
};
use openrecord_media_core::{ColorPrimaries, ColorSpace, MatrixCoefficients, TransferFunction};

/// One thing the stream says of its colour.
#[derive(Debug, Clone, Copy)]
pub struct Said {
    /// The key on each picture.
    pub attachment: &'static CFString,
    /// The property of the session.
    pub property: &'static CFString,
    /// What both hold.
    pub value: &'static CFString,
}

/// The primaries, the transfer function and the matrix of `color`. The
/// range is said by the pixel format of the pictures, and an identity
/// matrix, which no 4:2:0 picture has, is left out.
pub fn said(color: ColorSpace) -> Vec<Said> {
    // SAFETY: reads of constants CoreVideo and VideoToolbox define since
    // macOS 10.15 at the latest.
    unsafe {
        let primaries = match color.primaries {
            ColorPrimaries::Bt709 => kCVImageBufferColorPrimaries_ITU_R_709_2,
            ColorPrimaries::Bt601Ntsc => kCVImageBufferColorPrimaries_SMPTE_C,
            ColorPrimaries::Bt601Pal => kCVImageBufferColorPrimaries_EBU_3213,
            ColorPrimaries::Bt2020 => kCVImageBufferColorPrimaries_ITU_R_2020,
            ColorPrimaries::DisplayP3 => kCVImageBufferColorPrimaries_P3_D65,
        };
        let transfer = match color.transfer {
            TransferFunction::Bt709 => kCVImageBufferTransferFunction_ITU_R_709_2,
            TransferFunction::Srgb => kCVImageBufferTransferFunction_sRGB,
            TransferFunction::SmpteSt2084 => kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ,
            TransferFunction::HlgBt2100 => kCVImageBufferTransferFunction_ITU_R_2100_HLG,
            TransferFunction::Linear => kCVImageBufferTransferFunction_Linear,
        };
        let matrix = match color.matrix {
            MatrixCoefficients::Bt709 => Some(kCVImageBufferYCbCrMatrix_ITU_R_709_2),
            MatrixCoefficients::Bt601 => Some(kCVImageBufferYCbCrMatrix_ITU_R_601_4),
            MatrixCoefficients::Bt2020Ncl => Some(kCVImageBufferYCbCrMatrix_ITU_R_2020),
            MatrixCoefficients::Identity => None,
        };
        let mut said = vec![
            Said {
                attachment: kCVImageBufferColorPrimariesKey,
                property: kVTCompressionPropertyKey_ColorPrimaries,
                value: primaries,
            },
            Said {
                attachment: kCVImageBufferTransferFunctionKey,
                property: kVTCompressionPropertyKey_TransferFunction,
                value: transfer,
            },
        ];
        said.extend(matrix.map(|value| Said {
            attachment: kCVImageBufferYCbCrMatrixKey,
            property: kVTCompressionPropertyKey_YCbCrMatrix,
            value,
        }));
        said
    }
}
