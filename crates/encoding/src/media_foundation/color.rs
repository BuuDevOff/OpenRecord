//! The colour of the pictures, as the media types of an encoder say it
//! (ADR-0130).

use openrecord_media_core::{
    ColorPrimaries, ColorRange, ColorSpace, MatrixCoefficients, TransferFunction,
};
use windows::core::GUID;
use windows::Win32::Media::MediaFoundation::{
    MFNominalRange_0_255, MFNominalRange_16_235, MFVideoPrimaries_BT709, MFVideoTransFunc_709,
    MFVideoTransferMatrix_BT2020_10, MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_BT709,
    MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
};

/// The attributes that say `color` to an encoder, for its stream: the
/// matrix and the range, which are what a canvas chooses (Microsoft's
/// software H.264 encoder writes the range and leaves the rest out). None
/// for SDR BT.709 in limited range, which players take a stream without
/// them for, so that the usual colour asks nothing new of an encoder.
pub(super) fn color_attributes(color: ColorSpace) -> Vec<(&'static GUID, u32)> {
    if color == ColorSpace::BT709_SDR {
        return Vec::new();
    }
    let matrix = match color.matrix {
        MatrixCoefficients::Bt709 => Some(MFVideoTransferMatrix_BT709),
        MatrixCoefficients::Bt601 => Some(MFVideoTransferMatrix_BT601),
        MatrixCoefficients::Bt2020Ncl => Some(MFVideoTransferMatrix_BT2020_10),
        MatrixCoefficients::Identity => None,
    };
    let range = match color.range {
        ColorRange::Limited => MFNominalRange_16_235,
        ColorRange::Full => MFNominalRange_0_255,
    };
    let mut said = vec![(&MF_MT_VIDEO_NOMINAL_RANGE, range.0.cast_unsigned())];
    said.extend(matrix.map(|matrix| (&MF_MT_YUV_MATRIX, matrix.0.cast_unsigned())));
    if color.primaries == ColorPrimaries::Bt709 && color.transfer == TransferFunction::Bt709 {
        said.push((
            &MF_MT_VIDEO_PRIMARIES,
            MFVideoPrimaries_BT709.0.cast_unsigned(),
        ));
        said.push((
            &MF_MT_TRANSFER_FUNCTION,
            MFVideoTransFunc_709.0.cast_unsigned(),
        ));
    }
    said
}
