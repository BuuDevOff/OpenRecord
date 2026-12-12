//! The picture shown when no live frame is available: a dark frame with a
//! dim bar in the middle, generated procedurally (no image assets).

use super::formats::{Fourcc, MediaFormat};

/// Luma of the background: dark gray in limited range.
pub const BACKGROUND_LUMA: u8 = 24;
/// Luma of the bar.
pub const BAR_LUMA: u8 = 64;
/// Neutral chroma.
pub const NEUTRAL_CHROMA: u8 = 128;

/// Whether pixel (`x`, `y`) lies on the bar of a `width`x`height` frame.
fn on_bar(x: usize, y: usize, width: usize, height: usize) -> bool {
    let bar_width = width.checked_div(6).unwrap_or(0);
    let bar_height = height.checked_div(54).unwrap_or(0).max(2);
    let left = width.saturating_sub(bar_width).checked_div(2).unwrap_or(0);
    let top = height
        .saturating_sub(bar_height)
        .checked_div(2)
        .unwrap_or(0);
    x >= left
        && x < left.saturating_add(bar_width)
        && y >= top
        && y < top.saturating_add(bar_height)
}

/// Fill the start of `out` with the placeholder in `format`, tightly
/// packed. Returns `false`, writing nothing, if `out` is too short or the
/// format is invalid.
#[must_use]
pub fn fill(format: &MediaFormat, out: &mut [u8]) -> bool {
    let (Some(len), Some(stride)) = (format.frame_len(), format.stride()) else {
        return false;
    };
    let (Ok(width), Ok(height), Ok(stride)) = (
        usize::try_from(format.width),
        usize::try_from(format.height),
        usize::try_from(stride),
    ) else {
        return false;
    };
    let Some(out) = out.get_mut(..len) else {
        return false;
    };
    let luma = |x: usize, y: usize| {
        if on_bar(x, y, width, height) {
            BAR_LUMA
        } else {
            BACKGROUND_LUMA
        }
    };
    match format.fourcc {
        Fourcc::Nv12 => {
            let (plane, chroma) = out.split_at_mut(len.saturating_sub(len.saturating_div(3)));
            for (y, row) in plane.chunks_mut(stride).enumerate() {
                for (x, value) in row.iter_mut().enumerate() {
                    *value = luma(x, y);
                }
            }
            chroma.fill(NEUTRAL_CHROMA);
        }
        Fourcc::Yuy2 => {
            for (y, row) in out.chunks_mut(stride).enumerate() {
                for (pair, pixels) in row.chunks_mut(4).enumerate() {
                    let x = pair.saturating_mul(2);
                    let values = [
                        luma(x, y),
                        NEUTRAL_CHROMA,
                        luma(x.saturating_add(1), y),
                        NEUTRAL_CHROMA,
                    ];
                    for (to, from) in pixels.iter_mut().zip(values) {
                        *to = from;
                    }
                }
            }
        }
    }
    true
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
mod tests {
    use super::*;

    #[test]
    fn nv12_placeholder_is_dark_with_a_centered_bar_and_neutral_chroma() {
        let format = MediaFormat::new(64, 54, Fourcc::Nv12, 30, 1);
        let mut out = vec![0u8; format.frame_len().unwrap()];
        assert!(fill(&format, &mut out));
        let (luma, chroma) = out.split_at(64 * 54);
        assert_eq!(luma[0], BACKGROUND_LUMA);
        assert_eq!(luma[27 * 64 + 32], BAR_LUMA);
        assert!(chroma.iter().all(|&c| c == NEUTRAL_CHROMA));
    }

    #[test]
    fn yuy2_placeholder_interleaves_neutral_chroma() {
        let format = MediaFormat::new(64, 54, Fourcc::Yuy2, 30, 1);
        let mut out = vec![0u8; format.frame_len().unwrap()];
        assert!(fill(&format, &mut out));
        assert_eq!(&out[..4], &[BACKGROUND_LUMA, 128, BACKGROUND_LUMA, 128]);
        let center = 27 * 128 + 64;
        assert_eq!(&out[center..center + 4], &[BAR_LUMA, 128, BAR_LUMA, 128]);
    }

    #[test]
    fn short_buffers_and_invalid_formats_are_refused() {
        let format = MediaFormat::new(64, 54, Fourcc::Nv12, 30, 1);
        let mut out = vec![7u8; 100];
        assert!(!fill(&format, &mut out));
        assert!(out.iter().all(|&b| b == 7));
        let odd = MediaFormat::new(63, 54, Fourcc::Nv12, 30, 1);
        assert!(!fill(&odd, &mut vec![0u8; 10_000]));
    }
}
