//! Linux: frames in CPU memory are copied into the session's input buffers
//! (ADR-0401).

use openrecord_application::ports::encoding::EncoderError;
use openrecord_media_core::{FrameStorage, PixelFormat, Timestamp, VideoFrame};

use super::NvencEncoder;
use crate::config::Settings;
use crate::device::{Device, Guard};
use crate::error::{map_failure, Phase};
use crate::session::{Bitstream, Input, Nv12, Session};

/// The frames [`check`] takes.
pub(super) const STORAGE: FrameStorage = FrameStorage::Cpu;

/// A frame [`check`] accepted.
pub(super) type Picture<'a> = Nv12<'a>;

/// The input of a submitted picture: the buffer its frame was copied into.
#[derive(Debug, Clone, Copy)]
pub(super) struct Held(Input);

impl Held {
    pub(super) const fn input(self) -> Input {
        self.0
    }
}

/// The input buffers no picture uses: as many as there are bitstream
/// buffers, so a free one of those comes with a free one of these.
#[derive(Debug)]
pub(super) struct Inputs {
    free: Vec<Input>,
}

impl Inputs {
    /// The inputs of an encoder of `pictures` pictures in flight.
    pub(super) fn open(
        session: &mut Session,
        settings: &Settings,
        pictures: usize,
    ) -> Result<Self, EncoderError> {
        let free = (0..pictures)
            .map(|_| session.create_input(settings.width, settings.height))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|failure| map_failure(&failure, Phase::Open, session.attached().is_lost()))?;
        Ok(Self { free })
    }
}

/// `frame` as this encoder takes it: an NV12 frame of `expected` size in
/// CPU memory.
pub(super) fn check<'a>(
    frame: &'a VideoFrame,
    expected: (u32, u32),
    _device: &Device,
) -> Result<Picture<'a>, EncoderError> {
    let VideoFrame::Cpu {
        format,
        width,
        height,
        stride,
        data,
        ..
    } = frame
    else {
        return Err(EncoderError::InvalidFrame(
            "NVENC encodes CPU frames here, not textures".into(),
        ));
    };
    if *format != PixelFormat::Nv12 || (*width, *height) != expected {
        return Err(EncoderError::InvalidFrame(format!(
            "a {width}x{height} {format:?} frame; this encoder takes {}x{} NV12",
            expected.0, expected.1
        )));
    }
    Nv12::new(data, *stride, expected).ok_or_else(|| {
        EncoderError::InvalidFrame(format!(
            "{} bytes with stride {stride} do not hold a {width}x{height} NV12 frame",
            data.len()
        ))
    })
}

impl NvencEncoder {
    /// Copy the frame into a free input and submit it into `output`.
    pub(super) fn submit(
        &mut self,
        guard: &Guard<'_>,
        picture: &Picture<'_>,
        pts: Timestamp,
        output: Bitstream,
    ) -> Result<(), EncoderError> {
        let Some(input) = self.inputs.free.pop() else {
            return Err(EncoderError::EncoderBusy);
        };
        let submitted = self
            .session
            .write_input(guard, input, picture)
            .map_err(|failure| self.encode_error(&failure))
            .and_then(|pitch| self.encode(guard, Held(input), pitch, pts, output));
        if submitted.is_err() {
            self.inputs.free.push(input);
        }
        submitted
    }

    /// Take back the inputs of the pictures in `done`, which the caller
    /// then clears.
    #[allow(clippy::unnecessary_wraps)] // As on Windows, where unmapping fails.
    pub(super) fn release_done(&mut self, _guard: &Guard<'_>) -> Result<(), EncoderError> {
        self.inputs
            .free
            .extend(self.done.iter().map(|entry| entry.input.input()));
        Ok(())
    }
}
