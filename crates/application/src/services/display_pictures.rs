//! [`DisplayPictures`] over the capture ports (ADR-0196): the arrangement
//! from [`RegionCapturePort::display_layout`] named by
//! [`VideoCapturePort::enumerate`], and a picture taken by opening the
//! display through [`open_with_consent`], keeping its first frame, and
//! closing it again.
//!
//! A picture is one frame, scaled down on the CPU; it is taken only when
//! the picker asks and is never recorded, sent or kept. Errors reach the
//! user as one sentence that names no display; the log gets the error
//! without the display's name.

use std::sync::Arc;
use std::time::Duration;

use futures::executor::block_on;
use openrecord_domain::canvas::Size;
use openrecord_domain::source::CaptureTarget;
use openrecord_media_core::{FrameRate, PixelFormat, VideoFrame};
use tracing::warn;

use crate::ports::capture::{
    open_with_consent, CaptureError, DisplayPictures, PlacedDisplay, RegionCapturePort,
    VideoCaptureConfig, VideoCapturePort, VideoSourceKind,
};
use crate::ports::program::PreviewFrame;

/// How long a picture may take before the picker is told it failed.
const FIRST_FRAME_WAIT: Duration = Duration::from_secs(3);

/// The displays' arrangement and pictures, through the capture ports.
pub struct CaptureDisplayPictures {
    video: Arc<dyn VideoCapturePort>,
    layout: Arc<dyn RegionCapturePort>,
    wait: Duration,
}

impl std::fmt::Debug for CaptureDisplayPictures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CaptureDisplayPictures")
            .field("wait", &self.wait)
            .finish_non_exhaustive()
    }
}

impl CaptureDisplayPictures {
    /// Pictures of the displays `video` captures, placed by `layout`;
    /// usually the same adapter twice.
    #[must_use]
    pub fn new(video: Arc<dyn VideoCapturePort>, layout: Arc<dyn RegionCapturePort>) -> Self {
        Self {
            video,
            layout,
            wait: FIRST_FRAME_WAIT,
        }
    }

    /// These pictures, waiting at most `wait` for a frame.
    #[must_use]
    pub fn with_wait(self, wait: Duration) -> Self {
        Self { wait, ..self }
    }
}

impl DisplayPictures for CaptureDisplayPictures {
    fn arrangement(&self) -> Result<Vec<PlacedDisplay>, String> {
        const FAILED: &str = "The displays could not be placed.";
        let layout = block_on(self.layout.display_layout()).map_err(|error| {
            warn!(%error, "placing the displays failed");
            FAILED.to_owned()
        })?;
        let sources = block_on(self.video.enumerate()).map_err(|error| {
            warn!(%error, "listing the displays failed");
            FAILED.to_owned()
        })?;
        Ok(layout
            .into_iter()
            .filter_map(|display| {
                let source = sources.iter().find(|source| {
                    source.kind == VideoSourceKind::Display && source.id == display.source
                })?;
                Some(PlacedDisplay {
                    target: CaptureTarget {
                        key: source.id.as_str().to_owned(),
                        label: source.display_name.clone(),
                    },
                    bounds: display.bounds,
                    pixel_size: Size::new(display.pixel_size.0, display.pixel_size.1),
                    primary: display.primary,
                })
            })
            .collect())
    }

    fn still(&self, key: &str, longest_edge: u32) -> Result<PreviewFrame, String> {
        const FAILED: &str = "No picture of the display could be taken.";
        let sources = block_on(self.video.enumerate()).map_err(|error| {
            warn!(%error, "listing the displays failed");
            FAILED.to_owned()
        })?;
        let source = sources
            .into_iter()
            .find(|source| source.kind == VideoSourceKind::Display && source.id.as_str() == key)
            .ok_or_else(|| "The display is not connected.".to_owned())?;
        let config = VideoCaptureConfig {
            frame_rate: FrameRate::FPS_30,
            capture_cursor: false,
            frame_queue_capacity: 1,
            event_queue_capacity: 8,
        };
        let mut opened = block_on(open_with_consent(self.video.as_ref(), &source, config))
            .map_err(|error| match error {
                CaptureError::PermissionDenied(_) => {
                    "Screen capture is not allowed for Open Record.".to_owned()
                }
                error => {
                    warn!(%error, "opening a display for its picture failed");
                    FAILED.to_owned()
                }
            })?;
        let started = opened.session.start();
        let frame = started
            .map_err(|error| {
                warn!(%error, "starting a display for its picture failed");
                FAILED.to_owned()
            })
            .and_then(|()| {
                opened.frames.recv_timeout(self.wait).map_err(|_| {
                    warn!("no frame of the display arrived for its picture");
                    FAILED.to_owned()
                })
            });
        // Closed before the picture is scaled: nothing keeps capturing.
        if let Err(error) = opened.session.stop() {
            warn!(%error, "stopping a display after its picture failed");
        }
        drop(opened);
        scaled(&frame?.frame, longest_edge).ok_or_else(|| FAILED.to_owned())
    }
}

/// `frame` as opaque BGRA rows, scaled down so that its longer side is
/// at most `longest_edge` pixels, each pixel the average of the pixels
/// it covers. `None` for a frame on the GPU or in a format other than
/// BGRA8 and RGBA8.
pub(crate) fn scaled(frame: &VideoFrame, longest_edge: u32) -> Option<PreviewFrame> {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        return None;
    };
    let swap = match format {
        PixelFormat::Bgra8 => false,
        PixelFormat::Rgba8 => true,
        _ => return None,
    };
    let (width, height, stride) = (*width as usize, *height as usize, *stride as usize);
    if width == 0
        || height == 0
        || stride < width * 4
        || data.len() < stride * (height - 1) + width * 4
    {
        return None;
    }
    let longest = (longest_edge.max(1)) as usize;
    let (out_w, out_h) = if width >= height {
        let out_w = width.min(longest);
        (out_w, (height * out_w).div_ceil(width).max(1))
    } else {
        let out_h = height.min(longest);
        ((width * out_h).div_ceil(height).max(1), out_h)
    };
    let mut bgra = Vec::with_capacity(out_w * out_h * 4);
    for row in 0..out_h {
        let top = row * height / out_h;
        let bottom = ((row + 1) * height / out_h).max(top + 1);
        for column in 0..out_w {
            let left = column * width / out_w;
            let right = ((column + 1) * width / out_w).max(left + 1);
            let mut sum = [0_u64; 3];
            for y in top..bottom {
                let line = &data[y * stride..];
                for x in left..right {
                    let pixel = &line[x * 4..x * 4 + 3];
                    for (total, value) in sum.iter_mut().zip(pixel) {
                        *total += u64::from(*value);
                    }
                }
            }
            let count = ((bottom - top) * (right - left)) as u64;
            let [first, second, third] =
                sum.map(|total| u8::try_from(total / count).unwrap_or(u8::MAX));
            let (blue, red) = if swap { (third, first) } else { (first, third) };
            bgra.extend_from_slice(&[blue, second, red, u8::MAX]);
        }
    }
    Some(PreviewFrame {
        width: u32::try_from(out_w).ok()?,
        height: u32::try_from(out_h).ok()?,
        bgra: bgra.into(),
        sequence: 0,
    })
}

#[cfg(test)]
mod tests;
