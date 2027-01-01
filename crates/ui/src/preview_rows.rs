//! The rows of a preview frame, held as the image the interface draws.
//!
//! A preview frame is read back from the graphics card into a buffer. GPUI
//! draws a `RenderImage`, which owns its bytes: made from the frame by the
//! view, it cost a copy of every picture. [`keeper`] is given to the preview
//! instead, which hands it each buffer: the image is made of the buffer
//! itself, and every view that shows the frame draws that one image.

use std::any::Any;
use std::sync::Arc;

use gpui::RenderImage;
use openrecord_application::ports::program::{KeptRows, PreviewFrame, PreviewRows, RowsKeeper};

/// The image made of a frame's buffer.
struct Shown(Arc<RenderImage>);

impl KeptRows for Shown {
    fn rows(&self) -> &[u8] {
        self.0.as_bytes(0).unwrap_or_default()
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }
}

/// What a preview keeps its rows with, for the interface to draw them
/// without a copy.
#[must_use]
pub fn keeper() -> RowsKeeper {
    Arc::new(|rows, width, height| match of_rows(rows, width, height) {
        Ok(image) => PreviewRows::kept(Arc::new(Shown(image))),
        // Not the bytes of that size: kept as they are, and never drawn.
        Err(rows) => rows.into(),
    })
}

/// `rows` as a GPUI image, or `rows` back when they are not those of a
/// `width` × `height` picture. GPUI draws a `RenderImage`'s bytes as BGRA
/// whatever the buffer's pixel type says, so the rows stay as they are.
fn of_rows(rows: Vec<u8>, width: u32, height: u32) -> Result<Arc<RenderImage>, Vec<u8>> {
    if rows.len() != width as usize * height as usize * 4 {
        return Err(rows);
    }
    match image::RgbaImage::from_raw(width, height, rows) {
        Some(buffer) => Ok(Arc::new(RenderImage::new([image::Frame::new(buffer)]))),
        None => Err(Vec::new()),
    }
}

/// `frame` as a GPUI image: the one its rows are held as, or a copy of
/// them when the preview was given no [`keeper`].
#[must_use]
pub fn image(frame: &PreviewFrame) -> Option<Arc<RenderImage>> {
    if let Some(Shown(image)) = frame.bgra.held_as::<Shown>() {
        return Some(Arc::clone(image));
    }
    of_rows(frame.bgra.to_vec(), frame.width, frame.height).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(bgra: PreviewRows) -> PreviewFrame {
        PreviewFrame {
            width: 2,
            height: 1,
            bgra,
            sequence: 7,
        }
    }

    #[test]
    fn kept_rows_are_the_buffer_and_the_image_drawn() {
        let rows = vec![1, 2, 3, 255, 4, 5, 6, 255];
        let at = rows.as_ptr();
        let kept = frame(keeper()(rows, 2, 1));
        assert_eq!(&*kept.bgra, &[1, 2, 3, 255, 4, 5, 6, 255]);
        assert_eq!(kept.bgra.as_ptr(), at, "the buffer itself");
        let first = image(&kept).unwrap();
        assert_eq!(first.as_bytes(0).map(<[u8]>::as_ptr), Some(at));
        assert!(Arc::ptr_eq(&first, &image(&kept).unwrap()), "one image");
    }

    #[test]
    fn rows_kept_as_they_are_get_an_image_of_their_own() {
        let plain = frame(vec![1, 2, 3, 255, 4, 5, 6, 255].into());
        let drawn = image(&plain).unwrap();
        assert_eq!(drawn.as_bytes(0), Some(&[1, 2, 3, 255, 4, 5, 6, 255][..]));
    }

    #[test]
    fn rows_of_another_size_are_kept_and_not_drawn() {
        let short = frame(keeper()(vec![0; 4], 2, 1));
        assert_eq!(short.bgra.len(), 4);
        assert!(image(&short).is_none());
    }
}
