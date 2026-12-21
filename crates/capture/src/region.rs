//! Region cropping shared by the capture backends (ADR-0107).
//!
//! A [`RegionTracker`] holds the region a session was opened with and
//! follows the source's size: the region is checked once at open, then
//! clamped each time the source changes size. While no pixel of it is left
//! inside the source, the session delivers nothing and reports
//! `SignalLost`; once the source grows back over it, `SignalRestored`.
//! Nothing outside the requested rectangle is ever delivered, so a region
//! that hides part of a display or window keeps hiding it across resizes.
//!
//! Backends that copy on the GPU use the tracker's effective region as the
//! copy box; [`crop_cpu_frame`] crops frames that are already in CPU
//! memory.

use std::sync::Arc;

use openrecord_application::ports::capture::{CaptureEvent, CaptureRegion, CaptureRegionError};
use openrecord_media_core::{PixelFormat, VideoFrame};

/// The region of one session and the source size it was last clamped to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionTracker {
    requested: CaptureRegion,
    source: (u32, u32),
    effective: Option<CaptureRegion>,
}

/// What one frame became once cropped by [`RegionTracker::crop`].
#[derive(Debug)]
pub struct Cropped {
    /// The cropped frame, or `None` when no pixel of the region is left
    /// inside the source (or the frame cannot be cropped on the CPU).
    pub frame: Option<VideoFrame>,
    /// The event the session reports because of this frame, if any.
    pub event: Option<CaptureEvent>,
}

impl RegionTracker {
    /// Track `requested` on a source that is `source` = (width, height)
    /// now.
    ///
    /// # Errors
    ///
    /// The region is empty or does not lie entirely inside the source.
    pub fn new(requested: CaptureRegion, source: (u32, u32)) -> Result<Self, CaptureRegionError> {
        let requested = requested.validate(source)?;
        Ok(Self {
            requested,
            source,
            effective: Some(requested),
        })
    }

    /// The region the session was opened with.
    #[must_use]
    pub fn requested(&self) -> CaptureRegion {
        self.requested
    }

    /// The source size the region was last clamped to.
    #[must_use]
    pub fn source_size(&self) -> (u32, u32) {
        self.source
    }

    /// The part of the requested region inside the source, `None` while
    /// there is none.
    #[must_use]
    pub fn effective(&self) -> Option<CaptureRegion> {
        self.effective
    }

    /// Follow the source to `source` = (width, height). Returns
    /// `SignalLost` when the region just left the source entirely,
    /// `SignalRestored` when part of it just came back, and `None`
    /// otherwise.
    pub fn resize(&mut self, source: (u32, u32)) -> Option<CaptureEvent> {
        if source == self.source {
            return None;
        }
        let was_visible = self.effective.is_some();
        self.source = source;
        self.effective = self.requested.clamp_to(source);
        match (was_visible, self.effective.is_some()) {
            (true, false) => Some(CaptureEvent::SignalLost),
            (false, true) => Some(CaptureEvent::SignalRestored),
            _ => None,
        }
    }

    /// Follow the size of `frame`, then crop it to the effective region.
    #[must_use]
    pub fn crop(&mut self, frame: &VideoFrame) -> Cropped {
        let event = self.resize(frame_size(frame));
        let frame = self
            .effective
            .and_then(|region| crop_cpu_frame(frame, region));
        Cropped { frame, event }
    }
}

/// Width and height of `frame`.
fn frame_size(frame: &VideoFrame) -> (u32, u32) {
    match frame {
        VideoFrame::Cpu { width, height, .. } | VideoFrame::Gpu { width, height, .. } => {
            (*width, *height)
        }
    }
}

/// Bytes per pixel of the packed formats a CPU crop handles.
fn packed_bytes_per_pixel(format: PixelFormat) -> Option<usize> {
    match format {
        PixelFormat::Bgra8 | PixelFormat::Rgba8 => Some(4),
        PixelFormat::Nv12
        | PixelFormat::P010
        | PixelFormat::I420
        | PixelFormat::I422
        | PixelFormat::I444 => None,
    }
}

/// `region` of a CPU `frame`, in a new buffer with tightly packed rows. The
/// frame itself, shared, when the region covers all of it. `None` for a GPU
/// frame, a planar format, a region not inside the frame, or a buffer too
/// short for the frame's stride and height.
#[must_use]
pub fn crop_cpu_frame(frame: &VideoFrame, region: CaptureRegion) -> Option<VideoFrame> {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        color_space,
        pts,
    } = frame
    else {
        return None;
    };
    let bytes_per_pixel = packed_bytes_per_pixel(*format)?;
    let region = region.validate((*width, *height)).ok()?;
    let stride = usize::try_from(*stride).ok()?;
    let row_len = usize::try_from(*width).ok()?.checked_mul(bytes_per_pixel)?;
    if stride < row_len {
        return None;
    }
    let rows = usize::try_from(*height).ok()?;
    let needed = stride.checked_mul(rows - 1)?.checked_add(row_len)?;
    if data.len() < needed {
        return None;
    }
    if region.covers((*width, *height)) {
        return Some(frame.clone());
    }
    let left = usize::try_from(region.x).ok()? * bytes_per_pixel;
    let cropped_row = usize::try_from(region.width).ok()? * bytes_per_pixel;
    let top = usize::try_from(region.y).ok()?;
    let cropped_rows = usize::try_from(region.height).ok()?;
    let mut bytes = Vec::with_capacity(cropped_row * cropped_rows);
    for row in top..top + cropped_rows {
        let start = row * stride + left;
        bytes.extend_from_slice(&data[start..start + cropped_row]);
    }
    Some(VideoFrame::Cpu {
        format: *format,
        width: region.width,
        height: region.height,
        stride: u32::try_from(cropped_row).ok()?,
        data: Arc::from(bytes),
        color_space: *color_space,
        pts: *pts,
    })
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::{ColorSpace, Timestamp};

    use super::*;

    fn byte(value: u32) -> u8 {
        u8::try_from(value).unwrap()
    }

    /// A BGRA frame whose pixel (x, y) is [x, y, 0xAB, 0xFF], with `pad`
    /// extra bytes at the end of each row.
    fn frame(width: u32, height: u32, pad: u32) -> VideoFrame {
        let stride = width * 4 + pad;
        let mut data = vec![0_u8; (stride * height) as usize];
        for y in 0..height {
            for x in 0..width {
                let at = (y * stride + x * 4) as usize;
                data[at..at + 4].copy_from_slice(&[byte(x), byte(y), 0xAB, 0xFF]);
            }
        }
        VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride,
            data: Arc::from(data),
            color_space: ColorSpace::SRGB,
            pts: Timestamp::from_nanos(7),
        }
    }

    fn pixels(frame: &VideoFrame) -> (u32, u32, Vec<(u8, u8)>) {
        let VideoFrame::Cpu {
            width,
            height,
            stride,
            data,
            ..
        } = frame
        else {
            panic!("not a CPU frame");
        };
        assert_eq!(*stride, width * 4, "rows are tightly packed");
        let pixels = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| (px[0], px[1]))
            .collect();
        (*width, *height, pixels)
    }

    #[test]
    fn a_cpu_frame_is_cropped_to_the_region_whatever_its_row_pitch() {
        let source = frame(8, 6, 12);
        let cropped = crop_cpu_frame(&source, CaptureRegion::new(2, 1, 3, 2)).unwrap();
        let (width, height, pixels) = pixels(&cropped);
        assert_eq!((width, height), (3, 2));
        assert_eq!(pixels, vec![(2, 1), (3, 1), (4, 1), (2, 2), (3, 2), (4, 2)]);
        assert_eq!(cropped.pts(), Timestamp::from_nanos(7));
    }

    #[test]
    fn a_region_covering_the_frame_shares_its_buffer() {
        let source = frame(4, 4, 0);
        let whole = crop_cpu_frame(&source, CaptureRegion::whole(4, 4)).unwrap();
        let (VideoFrame::Cpu { data: a, .. }, VideoFrame::Cpu { data: b, .. }) = (&source, &whole)
        else {
            panic!("not CPU frames");
        };
        assert!(Arc::ptr_eq(a, b));
    }

    #[test]
    fn frames_that_cannot_be_cropped_are_refused() {
        let source = frame(4, 4, 0);
        assert!(crop_cpu_frame(&source, CaptureRegion::new(3, 3, 2, 1)).is_none());
        assert!(crop_cpu_frame(&source, CaptureRegion::new(0, 0, 0, 1)).is_none());
        let VideoFrame::Cpu {
            width,
            height,
            stride,
            data,
            color_space,
            pts,
            ..
        } = source.clone()
        else {
            unreachable!()
        };
        let planar = VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width,
            height,
            stride,
            data: Arc::clone(&data),
            color_space,
            pts,
        };
        assert!(crop_cpu_frame(&planar, CaptureRegion::new(0, 0, 2, 2)).is_none());
        let short = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride,
            data: Arc::from(&data[..data.len() - 1]),
            color_space,
            pts,
        };
        assert!(crop_cpu_frame(&short, CaptureRegion::new(0, 0, 2, 2)).is_none());
        let narrow_stride = VideoFrame::Cpu {
            format: PixelFormat::Bgra8,
            width,
            height,
            stride: 4,
            data,
            color_space,
            pts,
        };
        assert!(crop_cpu_frame(&narrow_stride, CaptureRegion::new(0, 0, 2, 2)).is_none());
    }

    #[test]
    fn the_region_is_checked_against_the_source_at_open() {
        let region = CaptureRegion::new(100, 100, 400, 300);
        let tracker = RegionTracker::new(region, (1920, 1080)).unwrap();
        assert_eq!(tracker.requested(), region);
        assert_eq!(tracker.effective(), Some(region));
        assert_eq!(tracker.source_size(), (1920, 1080));
        assert!(matches!(
            RegionTracker::new(region, (450, 1080)),
            Err(CaptureRegionError::OutsideSource { .. })
        ));
        assert_eq!(
            RegionTracker::new(CaptureRegion::new(0, 0, 0, 0), (1920, 1080)),
            Err(CaptureRegionError::Empty)
        );
    }

    #[test]
    fn a_resize_clamps_the_region_and_restores_it_when_the_source_grows_back() {
        let region = CaptureRegion::new(100, 100, 400, 300);
        let mut tracker = RegionTracker::new(region, (1920, 1080)).unwrap();
        assert_eq!(tracker.resize((1920, 1080)), None);
        // Shrunk across the region: clamped, still delivering.
        assert_eq!(tracker.resize((300, 250)), None);
        assert_eq!(
            tracker.effective(),
            Some(CaptureRegion::new(100, 100, 200, 150))
        );
        // Shrunk past its origin: nothing left, reported once.
        assert_eq!(tracker.resize((80, 80)), Some(CaptureEvent::SignalLost));
        assert_eq!(tracker.effective(), None);
        assert_eq!(tracker.resize((90, 90)), None);
        // Grown back: the requested region again, never larger.
        assert_eq!(
            tracker.resize((3840, 2160)),
            Some(CaptureEvent::SignalRestored)
        );
        assert_eq!(tracker.effective(), Some(region));
    }

    #[test]
    fn cropping_follows_the_size_of_each_frame() {
        let mut tracker = RegionTracker::new(CaptureRegion::new(2, 2, 4, 4), (8, 8)).unwrap();
        let first = tracker.crop(&frame(8, 8, 0));
        assert_eq!(first.event, None);
        assert_eq!(pixels(&first.frame.unwrap()).0, 4);

        let smaller = tracker.crop(&frame(4, 8, 0));
        assert_eq!(smaller.event, None);
        let (width, height, pixels_left) = pixels(&smaller.frame.unwrap());
        assert_eq!((width, height), (2, 4));
        assert_eq!(pixels_left[0], (2, 2));

        let gone = tracker.crop(&frame(2, 2, 0));
        assert_eq!(gone.event, Some(CaptureEvent::SignalLost));
        assert!(gone.frame.is_none());

        let back = tracker.crop(&frame(8, 8, 0));
        assert_eq!(back.event, Some(CaptureEvent::SignalRestored));
        assert_eq!(pixels(&back.frame.unwrap()).0, 4);
    }
}
