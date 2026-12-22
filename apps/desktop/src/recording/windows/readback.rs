//! Scenes composed by Direct3D 11 for a consumer on the CPU: the virtual
//! camera's writer (ADR-0180), the software AV1 encoder (ADR-0321) and
//! the Media Foundation encoders (ADR-0324).
//!
//! [`ReadBack`] composes on its device and copies each finished NV12
//! frame to the CPU once. [`Shrink`] hands the software AV1 encoder those
//! frames at the size it keeps up with, whatever the canvas's own size:
//! a scene is laid out in the pixels of its canvas, so it is composed at
//! that size and made smaller afterwards.

use std::sync::Arc;

use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, FrameConverter, ProgramTransition, Scene, SceneComposer,
    TransitionComposer,
};
use openrecord_compositor::D3d11Compositor;
use openrecord_gpu::d3d11::{read_texture, D3d11Device, PooledTexture};
use openrecord_media_core::{PixelFormat, Timestamp, VideoFrame};

/// The Direct3D 11 compositor, its frames read back to the CPU.
#[derive(Debug)]
pub(super) struct ReadBack {
    inner: D3d11Compositor,
}

impl ReadBack {
    /// The compositor of `canvas` on `device`.
    ///
    /// # Errors
    ///
    /// Why the device cannot compose it.
    pub(super) fn new(
        device: &Arc<D3d11Device>,
        canvas: CanvasFormat,
    ) -> Result<Self, CompositorError> {
        D3d11Compositor::new(Arc::clone(device), canvas).map(|inner| Self { inner })
    }
}

impl FrameConverter for ReadBack {
    fn canvas(&self) -> CanvasFormat {
        FrameConverter::canvas(&self.inner)
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        let drawn = self.inner.convert(frame)?;
        read_back(self.inner.device(), &drawn)
    }
}

impl SceneComposer for ReadBack {
    fn canvas(&self) -> CanvasFormat {
        SceneComposer::canvas(&self.inner)
    }

    fn compose(
        &mut self,
        scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let frame = SceneComposer::compose(&mut self.inner, scene, sources, pts)?;
        read_back(self.inner.device(), &frame)
    }
}

impl TransitionComposer for ReadBack {
    fn compose_transition(
        &mut self,
        frame: &ProgramTransition<'_>,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        let mixed = TransitionComposer::compose_transition(&mut self.inner, frame, sources, pts)?;
        read_back(self.inner.device(), &mixed)
    }
}

/// `frame`, an NV12 texture of `device`, copied to the CPU with the
/// texture's row pitch as stride. A CPU frame is returned as it is.
fn read_back(device: &D3d11Device, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
    let VideoFrame::Gpu {
        format,
        width,
        height,
        handle,
        color_space,
        pts,
    } = frame
    else {
        return Ok(frame.clone());
    };
    let failed = |error: openrecord_gpu::GpuError| {
        CompositorError::Unsupported(format!("the composed frame cannot be read: {error}"))
    };
    let texture = PooledTexture::from_handle(handle, device).map_err(failed)?;
    let image = {
        let guard = device.lock_context();
        read_texture(&guard, texture.texture()).map_err(failed)?
    };
    Ok(VideoFrame::Cpu {
        format: *format,
        width: *width,
        height: *height,
        stride: image.stride,
        data: Arc::from(image.data.into_boxed_slice()),
        color_space: *color_space,
        pts: *pts,
    })
}

/// Makes CPU NV12 frames of any size the size of its canvas: each sample
/// is the mean of the samples it covers. A frame of the canvas's own size
/// is handed on as it is.
#[derive(Debug, Clone, Copy)]
pub(super) struct Shrink {
    canvas: CanvasFormat,
}

impl Shrink {
    /// Frames for an encoder of `canvas`, NV12 with even sides.
    pub(super) const fn new(canvas: CanvasFormat) -> Self {
        Self { canvas }
    }
}

impl FrameConverter for Shrink {
    fn canvas(&self) -> CanvasFormat {
        self.canvas
    }

    fn convert(&mut self, frame: &VideoFrame) -> Result<VideoFrame, CompositorError> {
        let VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width,
            height,
            stride,
            data,
            color_space,
            pts,
        } = frame
        else {
            return Err(CompositorError::InvalidFrame(
                "not a CPU NV12 frame of the program canvas".into(),
            ));
        };
        let from = Plane::sides(*width, *height);
        let to = Plane::sides(self.canvas.width, self.canvas.height);
        if from == to {
            return Ok(frame.clone());
        }
        let stride = *stride as usize;
        let luma = stride * from.1;
        if stride < from.0 || data.len() < luma + stride * (from.1 / 2) {
            return Err(CompositorError::InvalidFrame(
                "the program canvas's frame is cut short".into(),
            ));
        }
        let mut shrunk = Vec::with_capacity(to.0 * to.1 * 3 / 2);
        let plane = |data, channels, sides: (usize, usize)| Plane {
            data,
            stride,
            width: sides.0,
            height: sides.1,
            channels,
        };
        plane(&data[..luma], 1, from).shrink_into(&mut shrunk, to);
        let halves = |(width, height): (usize, usize)| (width / 2, height / 2);
        plane(&data[luma..], 2, halves(from)).shrink_into(&mut shrunk, halves(to));
        Ok(VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width: self.canvas.width,
            height: self.canvas.height,
            stride: self.canvas.width,
            data: Arc::from(shrunk.into_boxed_slice()),
            color_space: *color_space,
            pts: *pts,
        })
    }
}

/// One plane of an NV12 frame: luma, or the chroma pairs.
struct Plane<'a> {
    data: &'a [u8],
    stride: usize,
    /// In samples of `channels` bytes.
    width: usize,
    height: usize,
    channels: usize,
}

impl Plane<'_> {
    const fn sides(width: u32, height: u32) -> (usize, usize) {
        (width as usize, height as usize)
    }

    /// Append the plane at `(width, height)`, row after row.
    fn shrink_into(&self, out: &mut Vec<u8>, (width, height): (usize, usize)) {
        // The samples each output column and row covers, one at least.
        let covered = |at: usize, of: usize, from: usize| {
            let start = at * from / of;
            (start, ((at + 1) * from / of).max(start + 1))
        };
        let columns: Vec<(usize, usize)> =
            (0..width).map(|x| covered(x, width, self.width)).collect();
        let mut sums = vec![0_u32; width * self.channels];
        for y in 0..height {
            sums.fill(0);
            let (top, bottom) = covered(y, height, self.height);
            for row in top..bottom {
                let row = &self.data[row * self.stride..][..self.width * self.channels];
                for (sums, (left, right)) in sums.chunks_exact_mut(self.channels).zip(&columns) {
                    let samples = &row[left * self.channels..right * self.channels];
                    for sample in samples.chunks_exact(self.channels) {
                        for (sum, value) in sums.iter_mut().zip(sample) {
                            *sum += u32::from(*value);
                        }
                    }
                }
            }
            for (sums, (left, right)) in sums.chunks_exact(self.channels).zip(&columns) {
                let count = u32::try_from((right - left) * (bottom - top)).unwrap_or(1);
                out.extend(
                    sums.iter()
                        .map(|sum| u8::try_from((sum + count / 2) / count).unwrap_or(u8::MAX)),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::ColorSpace;

    use super::*;

    fn canvas(width: u32, height: u32) -> CanvasFormat {
        CanvasFormat {
            width,
            height,
            pixel_format: PixelFormat::Nv12,
            color_space: ColorSpace::BT709_SDR,
        }
    }

    fn nv12(width: u32, height: u32, stride: u32, data: Vec<u8>) -> VideoFrame {
        VideoFrame::Cpu {
            format: PixelFormat::Nv12,
            width,
            height,
            stride,
            data: Arc::from(data.into_boxed_slice()),
            color_space: ColorSpace::BT709_SDR,
            pts: Timestamp::from_nanos(7),
        }
    }

    #[test]
    fn a_frame_is_averaged_down_to_the_encoders_size_without_its_padding() {
        // 4 × 4 with two bytes of padding per row, to 2 × 2.
        #[rustfmt::skip]
        let data = vec![
            10, 20, 100, 100, 99, 99,
            30, 40, 100, 100, 99, 99,
             0,  0, 200, 204, 99, 99,
             0,  4, 200, 204, 99, 99,
            10, 200, 20, 100, 99, 99,
            30, 202, 40, 101, 99, 99,
        ];
        let shrunk = Shrink::new(canvas(2, 2))
            .convert(&nv12(4, 4, 6, data))
            .unwrap();
        let VideoFrame::Cpu {
            data, stride, pts, ..
        } = &shrunk
        else {
            panic!("a CPU frame");
        };
        assert_eq!((*stride, *pts), (2, Timestamp::from_nanos(7)));
        assert_eq!(&data[..], &[25, 100, 1, 202, 25, 151]);
        assert_eq!(shrunk.size(), (2, 2));
    }

    #[test]
    fn a_frame_of_the_encoders_size_is_handed_on_and_a_short_one_refused() {
        let mut shrink = Shrink::new(canvas(2, 2));
        let same = nv12(2, 2, 2, vec![1, 2, 3, 4, 5, 6]);
        let VideoFrame::Cpu { data, .. } = shrink.convert(&same).unwrap() else {
            panic!("a CPU frame");
        };
        assert_eq!(&data[..], &[1, 2, 3, 4, 5, 6]);
        assert!(shrink.convert(&nv12(4, 4, 4, vec![0; 16])).is_err());
        assert!(shrink.convert(&nv12(4, 4, 2, vec![0; 64])).is_err());
    }

    #[test]
    fn a_portrait_canvas_keeps_its_picture_upright() {
        // 1080 × 1920: white above, black below.
        let (width, height) = (1080_usize, 1920_usize);
        let mut data = vec![235; width * height / 2];
        data.extend(vec![16; width * height / 2]);
        data.extend(vec![128; width * height / 2]);
        let shrunk = Shrink::new(canvas(360, 640))
            .convert(&nv12(1080, 1920, 1080, data))
            .unwrap();
        let VideoFrame::Cpu { data, .. } = shrunk else {
            panic!("a CPU frame");
        };
        assert_eq!(data.len(), 360 * 640 * 3 / 2);
        assert!(data[..360 * 320].iter().all(|luma| *luma == 235));
        assert!(data[360 * 320..360 * 640].iter().all(|luma| *luma == 16));
        assert!(data[360 * 640..].iter().all(|chroma| *chroma == 128));
    }
}
