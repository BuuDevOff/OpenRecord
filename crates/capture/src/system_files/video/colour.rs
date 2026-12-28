//! Decoded pictures to the BGRA the scenes draw.

use std::sync::Arc;

use openrecord_media_core::hdr::{HdrOptions, P010Planes, P010ToBgra, PictureArea};
use openrecord_media_core::{
    ColorPrimaries, ColorRange, ColorSpace, HdrMetadata, MatrixCoefficients, TransferFunction,
};

use super::super::media::Colour;
use super::yuv::{nv12_to_bgra, Area, Nv12, YuvMatrix};
use super::Planes;

/// The colour space `colour` describes, for pictures `height` rows high.
/// What it leaves out is taken from the rest, as on Windows (ADR-0303).
pub(crate) fn space(colour: Colour, height: u32) -> ColorSpace {
    let transfer = match colour.transfer {
        16 => TransferFunction::SmpteSt2084,
        18 => TransferFunction::HlgBt2100,
        _ => TransferFunction::Bt709,
    };
    let hdr = transfer != TransferFunction::Bt709;
    let primaries = match colour.primaries {
        9 => ColorPrimaries::Bt2020,
        11 | 12 => ColorPrimaries::DisplayP3,
        0 | 2 if hdr => ColorPrimaries::Bt2020,
        // Those of standard definition are close enough.
        _ => ColorPrimaries::Bt709,
    };
    let matrix = match colour.matrix {
        1 => MatrixCoefficients::Bt709,
        4..=6 => MatrixCoefficients::Bt601,
        9 | 10 => MatrixCoefficients::Bt2020Ncl,
        _ if primaries == ColorPrimaries::Bt2020 => MatrixCoefficients::Bt2020Ncl,
        _ => match YuvMatrix::guess(height) {
            YuvMatrix::Bt601 => MatrixCoefficients::Bt601,
            YuvMatrix::Bt709 => MatrixCoefficients::Bt709,
        },
    };
    ColorSpace {
        primaries,
        transfer,
        matrix,
        range: if colour.full == Some(true) {
            ColorRange::Full
        } else {
            ColorRange::Limited
        },
    }
}

/// Turns the pictures of one track into BGRA.
#[derive(Debug, Default)]
pub(crate) struct Painter {
    hdr: HdrMetadata,
    /// The way for the last colour space that needed one.
    wide: Option<(ColorSpace, P010ToBgra)>,
}

impl Painter {
    pub(crate) fn new(hdr: HdrMetadata) -> Self {
        Self { hdr, wide: None }
    }

    /// The `width` by `height` picture in `planes` as opaque BGRA rows;
    /// `None` when they are too short for it.
    pub(crate) fn paint(
        &mut self,
        planes: &Planes,
        (width, height): (u32, u32),
        space: ColorSpace,
    ) -> Option<Arc<[u8]>> {
        let narrow = match space.matrix {
            MatrixCoefficients::Bt709 => Some(YuvMatrix::Bt709),
            MatrixCoefficients::Bt601 => Some(YuvMatrix::Bt601),
            _ => None,
        }
        .filter(|_| !planes.ten && space.transfer == TransferFunction::Bt709);
        if let Some(matrix) = narrow {
            let picture = Nv12 {
                luma: &planes.luma,
                luma_pitch: planes.luma_pitch,
                chroma: &planes.chroma,
                chroma_pitch: planes.chroma_pitch,
            };
            let area = Area {
                x: 0,
                y: 0,
                width,
                height,
            };
            return nv12_to_bgra(&picture, area, matrix, space.range == ColorRange::Full);
        }
        if !planes.ten {
            return self.paint(&widened(planes), (width, height), space);
        }
        if self.wide.as_ref().is_none_or(|(known, _)| *known != space) {
            let options = HdrOptions::default().with_metadata(&self.hdr);
            self.wide = Some((space, P010ToBgra::new(space, options).ok()?));
        }
        let (_, way) = self.wide.as_ref()?;
        let picture = P010Planes {
            luma: &planes.luma,
            luma_pitch: planes.luma_pitch,
            chroma: &planes.chroma,
            chroma_pitch: planes.chroma_pitch,
        };
        let area = PictureArea {
            x: 0,
            y: 0,
            width: width as usize,
            height: height as usize,
        };
        way.convert(&picture, area).map(Arc::from)
    }
}

/// 8-bit samples as 10-bit ones.
fn widened(planes: &Planes) -> Planes {
    let wide = |plane: &[u8]| plane.iter().flat_map(|&sample| [0, sample]).collect();
    Planes {
        ten: true,
        luma: wide(&planes.luma),
        luma_pitch: planes.luma_pitch * 2,
        chroma: wide(&planes.chroma),
        chroma_pitch: planes.chroma_pitch * 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_file_leaves_out_is_guessed_from_the_rest() {
        let nothing = Colour::default();
        assert_eq!(space(nothing, 480).matrix, MatrixCoefficients::Bt601);
        assert_eq!(space(nothing, 1080), ColorSpace::BT709_SDR);
        let pq = Colour {
            transfer: 16,
            ..nothing
        };
        assert_eq!(space(pq, 1080), ColorSpace::BT2020_HDR10);
    }

    #[test]
    fn grey_stays_grey_in_either_depth() {
        let planes = Planes {
            ten: false,
            luma: vec![126; 4],
            luma_pitch: 2,
            chroma: vec![128; 2],
            chroma_pitch: 2,
        };
        let mut painter = Painter::default();
        let sdr = ColorSpace::BT709_SDR;
        let narrow = painter.paint(&planes, (2, 2), sdr).unwrap();
        let wide = painter.paint(&widened(&planes), (2, 2), sdr).unwrap();
        for (narrow, wide) in narrow.iter().zip(wide.iter()) {
            assert!(narrow.abs_diff(*wide) <= 1, "{narrow} and {wide}");
        }
        assert!(narrow[0].abs_diff(128) <= 1);
    }
}
