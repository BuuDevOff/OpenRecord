//! The picture of a scene that did not change, sent again instead of
//! composed again (ADR-0429).
//!
//! A composed picture depends on the scene laid out, on the filters of its
//! layers and on the frames of its sources, mask images included, and on
//! nothing else: the canvas's own size and colour never change while it
//! runs, and the time only stamps the picture. [`Still`] keeps the last
//! picture with all of those and hands it back while they are the same.
//!
//! Two frames are the same when they share their pixels, which nothing
//! writes once a frame is published (ADR-0017). The frames compared with
//! are held, so their memory cannot come back with other pixels in it.
//!
//! Only a scene drawn alone is kept. A fade, a wipe or a stinger frame
//! depends on the time, and a picture drawn without filters that failed is
//! tried again on the next slot.
//!
//! A picture is sent again for [`KEPT_FOR`] at most, then composed anew:
//! only composing tells that the graphics device is gone. The virtual
//! camera makes its canvas again once it falls silent, which a picture sent
//! again for ever would hide.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_media_core::VideoFrame;

use super::Laid;
use crate::ports::compositor::{LayerFilter, Scene};

/// How long a picture is sent again before it is composed anew.
pub(super) const KEPT_FOR: Duration = Duration::from_secs(1);

/// What a picture is composed of.
pub(super) struct Made {
    scene: Scene,
    chains: Vec<Vec<LayerFilter>>,
    sources: Vec<VideoFrame>,
}

impl Made {
    /// What `laid`, drawn alone, is composed of; `None` when its picture
    /// also depends on the time.
    pub(super) fn of(laid: &Laid) -> Option<Self> {
        let Laid {
            scene,
            chains,
            sources,
            outgoing,
            over,
        } = laid;
        if outgoing.is_some() || !over.is_empty() || !chains.iter().flatten().all(timeless) {
            return None;
        }
        Some(Self {
            scene: scene.clone(),
            chains: chains.clone(),
            sources: sources.clone(),
        })
    }

    /// Whether both give the same picture.
    fn same(&self, other: &Self) -> bool {
        self.scene == other.scene
            && self.chains == other.chains
            && self.sources.len() == other.sources.len()
            && self
                .sources
                .iter()
                .zip(&other.sources)
                .all(|(one, other)| same_pixels(one, other))
    }
}

/// Whether `filter` gives the same picture whatever the time. A filter that
/// moves must be said here not to: its layers would stand still.
fn timeless(filter: &LayerFilter) -> bool {
    match filter {
        LayerFilter::ColorCorrection(_)
        | LayerFilter::ChromaKey(_)
        | LayerFilter::ImageMask { .. }
        | LayerFilter::Backdrop { .. } => true,
        LayerFilter::Effect(effect) => !effect.program.moves,
    }
}

/// Whether both frames are the same pixels in the same memory, read the
/// same way.
fn same_pixels(one: &VideoFrame, other: &VideoFrame) -> bool {
    match (one, other) {
        (
            VideoFrame::Cpu {
                format,
                width,
                height,
                stride,
                data,
                color_space,
                pts: _,
            },
            VideoFrame::Cpu {
                format: other_format,
                width: other_width,
                height: other_height,
                stride: other_stride,
                data: other_data,
                color_space: other_space,
                pts: _,
            },
        ) => {
            Arc::ptr_eq(data, other_data)
                && (format, width, height, stride, color_space)
                    == (
                        other_format,
                        other_width,
                        other_height,
                        other_stride,
                        other_space,
                    )
        }
        (
            VideoFrame::Gpu {
                format,
                width,
                height,
                handle,
                color_space,
                pts: _,
            },
            VideoFrame::Gpu {
                format: other_format,
                width: other_width,
                height: other_height,
                handle: other_handle,
                color_space: other_space,
                pts: _,
            },
        ) => {
            // The address alone: one resource may be seen through two tables
            // of functions.
            std::ptr::addr_eq(
                Arc::as_ptr(&handle.resource),
                Arc::as_ptr(&other_handle.resource),
            ) && handle.backend == other_handle.backend
                && (format, width, height, color_space)
                    == (other_format, other_width, other_height, other_space)
        }
        _ => false,
    }
}

/// The last picture composed of a scene drawn alone.
pub(super) struct Still {
    last: Option<(Made, VideoFrame, Instant)>,
    kept_for: Duration,
}

impl Still {
    /// Nothing kept yet; a picture is, for `kept_for` at most.
    pub(super) const fn new(kept_for: Duration) -> Self {
        Self {
            last: None,
            kept_for,
        }
    }

    /// The picture kept, when it was composed of what `made` holds and not
    /// too long ago.
    pub(super) fn picture(&self, made: &Made) -> Option<&VideoFrame> {
        let (kept, picture, composed) = self.last.as_ref()?;
        (composed.elapsed() < self.kept_for && kept.same(made)).then_some(picture)
    }

    /// Let go of the picture and the frames it was made of. Before another
    /// is composed, so that no pool lends one more texture for them.
    pub(super) fn forget(&mut self) {
        self.last = None;
    }

    /// Keep `picture`, composed of `made`.
    pub(super) fn keep(&mut self, made: Made, picture: VideoFrame) {
        self.last = Some((made, picture, Instant::now()));
    }
}
