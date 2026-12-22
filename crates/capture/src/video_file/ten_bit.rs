//! The colour of 10-bit pictures, from the attributes of their Media
//! Foundation type (ADR-0303).
//!
//! The container, then the decoder, say the primaries, the transfer, the
//! matrix, the range and, for HDR10, the mastering display and content
//! light level. What a decoder's output type leaves out is taken from the
//! track's native type; what neither says is guessed from the rest.

use openrecord_media_core::hdr::{HdrOptions, P010ToBgra};
use openrecord_media_core::{
    ColorPrimaries, ColorRange, ColorSpace, ContentLightLevel, HdrMetadata, MasteringDisplay,
    MatrixCoefficients, TransferFunction, LUMINANCE_UNIT,
};
use windows::core::GUID;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, MFNominalRange_0_255, MFVideoPrimaries_BT2020, MFVideoPrimaries_DCI_P3,
    MFVideoTransFunc_2084, MFVideoTransFunc_HLG, MFVideoTransferMatrix_BT2020_10,
    MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_BT709,
    MF_MT_MAX_FRAME_AVERAGE_LUMINANCE_LEVEL, MF_MT_MAX_LUMINANCE_LEVEL,
    MF_MT_MAX_MASTERING_LUMINANCE, MF_MT_MIN_MASTERING_LUMINANCE, MF_MT_TRANSFER_FUNCTION,
    MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX,
};

/// A `UINT32` attribute of `media_type`; 0, "unknown" for all of those
/// read here, counts as absent.
fn attribute(media_type: &IMFMediaType, key: &GUID) -> Option<u32> {
    // SAFETY: the type is live; an absent attribute or one of another type
    // is an error.
    unsafe { media_type.GetUINT32(key) }
        .ok()
        .filter(|&value| value != 0)
}

/// The HDR transfer `value` names, if it is one.
fn hdr_transfer(value: u32) -> Option<TransferFunction> {
    if value == MFVideoTransFunc_2084.0.cast_unsigned() {
        Some(TransferFunction::SmpteSt2084)
    } else if value == MFVideoTransFunc_HLG.0.cast_unsigned() {
        Some(TransferFunction::HlgBt2100)
    } else {
        None
    }
}

/// Whether `media_type` says its pictures are HDR.
pub(super) fn is_hdr(media_type: &IMFMediaType) -> bool {
    attribute(media_type, &MF_MT_TRANSFER_FUNCTION)
        .and_then(hdr_transfer)
        .is_some()
}

/// The way to BGRA of P010 pictures `height` rows high, described by
/// `output`, then by `native`. `None` for a colour no conversion takes.
pub(super) fn converter(
    output: &IMFMediaType,
    native: Option<&IMFMediaType>,
    height: u32,
) -> Option<P010ToBgra> {
    let read = |key: &GUID| {
        attribute(output, key).or_else(|| native.and_then(|native| attribute(native, key)))
    };
    let space = color_space(read, height);
    let options = HdrOptions::default().with_metadata(&metadata(read, space.primaries));
    P010ToBgra::new(space, options).ok()
}

/// The colour space the attributes given by `read` describe.
fn color_space(read: impl Fn(&GUID) -> Option<u32>, height: u32) -> ColorSpace {
    let transfer = read(&MF_MT_TRANSFER_FUNCTION).and_then(hdr_transfer);
    let named = read(&MF_MT_VIDEO_PRIMARIES);
    let is = |value: i32| named == Some(value.cast_unsigned());
    let primaries = if is(MFVideoPrimaries_BT2020.0) {
        ColorPrimaries::Bt2020
    } else if is(MFVideoPrimaries_DCI_P3.0) {
        ColorPrimaries::DisplayP3
    } else if named.is_none() && transfer.is_some() {
        // HDR10 and HLG are BT.2020 unless they say otherwise.
        ColorPrimaries::Bt2020
    } else {
        // The SD primaries are close enough to be drawn as BT.709, as the
        // NV12 pictures are.
        ColorPrimaries::Bt709
    };
    let named = read(&MF_MT_YUV_MATRIX);
    let is = |value: i32| named == Some(value.cast_unsigned());
    let matrix = if is(MFVideoTransferMatrix_BT2020_10.0) {
        MatrixCoefficients::Bt2020Ncl
    } else if is(MFVideoTransferMatrix_BT709.0) {
        MatrixCoefficients::Bt709
    } else if is(MFVideoTransferMatrix_BT601.0) {
        MatrixCoefficients::Bt601
    } else if primaries == ColorPrimaries::Bt2020 {
        MatrixCoefficients::Bt2020Ncl
    } else {
        match super::YuvMatrix::guess(height) {
            super::YuvMatrix::Bt601 => MatrixCoefficients::Bt601,
            super::YuvMatrix::Bt709 => MatrixCoefficients::Bt709,
        }
    };
    let full = read(&MF_MT_VIDEO_NOMINAL_RANGE) == Some(MFNominalRange_0_255.0.cast_unsigned());
    ColorSpace {
        primaries,
        transfer: transfer.unwrap_or(TransferFunction::Bt709),
        matrix,
        range: if full {
            ColorRange::Full
        } else {
            ColorRange::Limited
        },
    }
}

/// The HDR10 metadata the attributes given by `read` carry. Values that
/// cannot be are left out.
fn metadata(read: impl Fn(&GUID) -> Option<u32>, primaries: ColorPrimaries) -> HdrMetadata {
    let level = |key| {
        read(key)
            .and_then(|nits| u16::try_from(nits).ok())
            .unwrap_or(0)
    };
    let content_light = ContentLightLevel::new(
        level(&MF_MT_MAX_LUMINANCE_LEVEL),
        level(&MF_MT_MAX_FRAME_AVERAGE_LUMINANCE_LEVEL),
    )
    .ok();
    // The peak is in whole nits, the black in steps of 0.0001 nit.
    let mastering_display = read(&MF_MT_MAX_MASTERING_LUMINANCE).and_then(|peak| {
        let black = read(&MF_MT_MIN_MASTERING_LUMINANCE).unwrap_or(0);
        MasteringDisplay::from_nits(
            primaries,
            f64::from(peak),
            f64::from(black) * LUMINANCE_UNIT,
        )
        .ok()
    });
    HdrMetadata {
        mastering_display,
        content_light,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Attributes as a media type would hold them.
    fn attributes(set: &[(GUID, i32)]) -> impl Fn(&GUID) -> Option<u32> + Copy + '_ {
        move |key| {
            set.iter()
                .find(|(known, _)| known == key)
                .map(|(_, value)| value.cast_unsigned())
        }
    }

    #[test]
    fn hdr10_as_a_decoder_describes_it_gives_its_space_and_peak() {
        // What the HEVC decoder writes for an HDR10 file: no matrix.
        let set = [
            (MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_2084.0),
            (MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT2020.0),
            (MF_MT_MAX_LUMINANCE_LEVEL, 600),
            (MF_MT_MAX_FRAME_AVERAGE_LUMINANCE_LEVEL, 200),
            (MF_MT_MAX_MASTERING_LUMINANCE, 1000),
            (MF_MT_MIN_MASTERING_LUMINANCE, 1),
        ];
        let read = attributes(&set);
        assert_eq!(color_space(read, 2160), ColorSpace::BT2020_HDR10);
        let metadata = metadata(read, ColorPrimaries::Bt2020);
        assert_eq!(metadata.content_peak_nits(), Some(600.0));
        let mastering = metadata.mastering_display.expect("a mastering display");
        assert!((mastering.peak_nits() - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn what_is_not_said_is_guessed_from_the_rest() {
        let hlg = [(MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_HLG.0)];
        assert_eq!(
            color_space(attributes(&hlg), 1080),
            ColorSpace {
                transfer: TransferFunction::HlgBt2100,
                ..ColorSpace::BT2020_HDR10
            }
        );
        // 10-bit SDR that says nothing: BT.709 in HD, BT.601 below.
        assert_eq!(color_space(attributes(&[]), 1080), ColorSpace::BT709_SDR);
        assert_eq!(
            color_space(attributes(&[]), 480).matrix,
            MatrixCoefficients::Bt601
        );
        let full = [
            (MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0),
            (MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_0_255.0),
        ];
        assert_eq!(
            color_space(attributes(&full), 480),
            ColorSpace {
                range: ColorRange::Full,
                ..ColorSpace::BT709_SDR
            }
        );
        assert_eq!(
            metadata(attributes(&[]), ColorPrimaries::Bt2020).content_peak_nits(),
            None
        );
    }
}
