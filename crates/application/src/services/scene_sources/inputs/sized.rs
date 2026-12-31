//! The frames of color sources that have an effect of a plugin (ADR-0467).
//!
//! A color is drawn from a frame of a few pixels, stretched by the
//! compositor. An effect works on the pixels it is given: its room, its
//! blur and its shapes would be those of that small frame. A layer with an
//! effect is given the color at the size of its source instead.

use std::collections::HashMap;
use std::sync::Arc;

use openrecord_domain::canvas::Size;
use openrecord_domain::ids::SourceId;
use openrecord_media_core::VideoFrame;

use super::{frame_size, Input};

/// The longest side of such a frame. A larger source has it smaller, in its
/// shape.
const LONG_SIDE: u32 = 3840;

/// The frames made, kept while a layer needs them: the same memory from one
/// picture to the next is what tells that nothing changed (ADR-0429).
#[derive(Default)]
pub(super) struct SizedColors(Vec<SizedColor>);

struct SizedColor {
    source: SourceId,
    /// The small frame it was made of.
    small: Arc<[u8]>,
    frame: VideoFrame,
}

impl SizedColors {
    /// The frame of each color among `wanted`; the others are not needed any
    /// more.
    pub(super) fn show(
        &mut self,
        wanted: &[SourceId],
        entries: &HashMap<SourceId, Input>,
    ) -> impl Iterator<Item = (SourceId, &VideoFrame)> {
        let mut before = std::mem::take(&mut self.0);
        for &source in wanted {
            let Some((small, data, size)) = color(entries.get(&source)) else {
                continue;
            };
            let same = |kept: &SizedColor| {
                kept.source == source
                    && Arc::ptr_eq(&kept.small, data)
                    && frame_size(&kept.frame) == size
            };
            let kept = before.iter().position(same);
            self.0.push(match kept {
                Some(at) => before.swap_remove(at),
                None => SizedColor {
                    source,
                    small: Arc::clone(data),
                    frame: filled(small, size),
                },
            });
        }
        self.0.iter().map(|kept| (kept.source, &kept.frame))
    }
}

/// The frame of `input` and the size to give it, when it is a color.
fn color(input: Option<&Input>) -> Option<(&VideoFrame, &Arc<[u8]>, Size)> {
    let input = input.filter(|input| input.uniform)?;
    let frame = input.frame.as_ref()?;
    let VideoFrame::Cpu { data, .. } = frame else {
        return None;
    };
    let size = input.kind.intrinsic_size()?;
    let long = size.width.max(size.height);
    let within = |side: u32| {
        if long <= LONG_SIDE {
            return side.max(1);
        }
        let shrunk = u64::from(side) * u64::from(LONG_SIDE) / u64::from(long);
        u32::try_from(shrunk).unwrap_or(LONG_SIDE).max(1)
    };
    let size = Size::new(within(size.width), within(size.height));
    Some((frame, data, size))
}

/// `small`, every pixel of which is the same, at `size`.
fn filled(small: &VideoFrame, size: Size) -> VideoFrame {
    match small {
        VideoFrame::Cpu {
            format,
            data,
            color_space,
            pts,
            ..
        } => VideoFrame::Cpu {
            format: *format,
            width: size.width,
            height: size.height,
            stride: size.width * 4,
            data: data[..4]
                .repeat(size.width as usize * size.height as usize)
                .into(),
            color_space: *color_space,
            pts: *pts,
        },
        VideoFrame::Gpu { .. } => small.clone(),
    }
}
