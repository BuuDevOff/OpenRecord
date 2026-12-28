//! Edits that encode some pictures of a finished file again: a cut to the
//! exact frame (`TASK.md` 18.4b, ADR-0405) and a tall version framed by the
//! user (18.4c, ADR-0406).
//!
//! The [`VideoEditor`] says which pictures; they are decoded by the
//! system's video file reader, one at a time, encoded by a session of the
//! program's encoder opened for them ([`EditEncoders`]) and handed back.
//! Everything else, the sound first, is copied.
//!
//! An exact cut joins new pictures to the file's own, so both must have the
//! same codec configuration. The encoders that may have made the file are
//! tried in turn; when none writes that configuration, nothing is written
//! and the failure says so ([`RemuxError::Differs`]).

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use openrecord_media_core::{FrameRate, TransferFunction, VideoFrame};
use tracing::{info, warn};

use super::{RemuxFailure, RemuxService};
use crate::cancellation::CancellationToken;
use crate::ports::compositor::FrameConverter;
use crate::ports::encoding::{EncodedPacket, VideoCodec, VideoEncoder};
use crate::ports::muxing::VideoTrackConfig;
use crate::ports::program::{VideoFileReader, VideoFileStream};
use crate::ports::remux::edit::{Edit, EditPlan, EditWriter, EditedVideo, TallFrame, VideoEditor};
use crate::ports::remux::{RemuxError, Remuxed};
use crate::services::clip_storage::guessed_kbps;
use crate::services::delay_protection::clip::ClipEncoders;
use crate::services::delay_protection::slate::feed_video;

/// Why the pictures of a file are not the ones its samples announce.
const OTHER_PICTURES: &str = "The pictures of this video could not be read one by one.";

/// Opens encoders for edits.
pub trait EditEncoders: Send + Sync {
    /// Those that may have made `video`, the likeliest first, none when
    /// none could. May probe the hardware.
    fn like(&self, video: &EditedVideo) -> Vec<ClipEncoders>;

    /// One for a new video of `size` at `frame_rate`, whose pictures are
    /// encoded in the order they are shown; `None` when there is none.
    fn of_size(&self, size: (u32, u32), frame_rate: FrameRate) -> Option<ClipEncoders>;
}

/// What edits are made with.
#[derive(Clone)]
pub struct EditPorts {
    /// Plans them and writes the new files.
    pub files: Arc<dyn VideoEditor>,
    /// Decodes the pictures.
    pub videos: Arc<dyn VideoFileReader>,
    /// Encodes them.
    pub encoders: Arc<dyn EditEncoders>,
}

impl fmt::Debug for EditPorts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditPorts").finish_non_exhaustive()
    }
}

impl RemuxService {
    /// Encode pictures again with `edits` where a cut or a tall version
    /// needs it.
    #[must_use]
    pub fn with_edits(mut self, edits: Option<EditPorts>) -> Self {
        self.edits = edits;
        self
    }

    /// Whether [`Self::cut_exact`] and [`Self::tall`] can work here.
    #[must_use]
    pub const fn edits(&self) -> bool {
        self.edits.is_some()
    }

    /// Keep the part of `source` from the picture shown at `start` to the
    /// last one shown before `end`, in a new file next to it. Only the
    /// pictures the cut needs are encoded.
    ///
    /// # Errors
    ///
    /// Why nothing was written; [`RemuxFailure::leaves_keyframes`] says
    /// whether [`Self::cut`] is still possible.
    pub fn cut_exact(
        &self,
        source: &Path,
        part: (Duration, Duration),
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        let ports = self.edits.as_ref().ok_or(RemuxFailure::NoEdits)?;
        let plan = planned(ports, source, part, Edit::Exact)?;
        let transfer = plan.video.color_space.transfer;
        let hdr = matches!(
            transfer,
            TransferFunction::SmpteSt2084 | TransferFunction::HlgBt2100
        );
        if hdr && !plan.stretches.is_empty() {
            return Err(RemuxFailure::HighDynamicRange);
        }
        let encoders = if plan.stretches.is_empty() {
            Vec::new()
        } else {
            let like = ports.encoders.like(&plan.video);
            if like.is_empty() {
                return Err(RemuxError::Differs.into());
            }
            like
        };
        self.edited(ports, &plan, &encoders, None, cancel)
    }

    /// Make a tall version, 9:16, of the part of `source` from `start` to
    /// `end`: what `frame` shows of each picture, encoded again, never
    /// enlarged, with the sound as it is. A new file next to it.
    ///
    /// # Errors
    ///
    /// Why nothing was written.
    pub fn tall(
        &self,
        source: &Path,
        part: (Duration, Duration),
        frame: TallFrame,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        let ports = self.edits.as_ref().ok_or(RemuxFailure::NoEdits)?;
        let plan = planned(ports, source, part, Edit::Whole)?;
        let (left, size) = frame
            .on((plan.video.width, plan.video.height))
            .ok_or(RemuxFailure::AlreadyTall)?;
        let encoders = ports.encoders.of_size(size, plan.video.frame_rate);
        if encoders.is_none() {
            return Err(RemuxFailure::NoEncoder);
        }
        let crop = Some(Crop { left, size });
        self.edited(ports, &plan, encoders.as_slice(), crop, cancel)
    }

    /// Write `plan`, its pictures cut to `crop` and encoded by the first of
    /// `encoders` that fits.
    fn edited(
        &self,
        ports: &EditPorts,
        plan: &EditPlan,
        encoders: &[ClipEncoders],
        crop: Option<Crop>,
        cancel: &CancellationToken,
    ) -> Result<Remuxed, RemuxFailure> {
        let size = crop.map_or((plan.video.width, plan.video.height), |crop| crop.size);
        // The packets are written once apart, then in the new file.
        let len = plan
            .copied_len
            .saturating_add(guessed_len(plan, size).saturating_mul(2));
        let edited = self.write(&plan.source, len, cancel, |token| {
            let mut writer = ports.files.begin(plan)?;
            if !plan.stretches.is_empty() {
                let mut work = Work {
                    stream: ports
                        .videos
                        .open(&plan.source)
                        .map_err(RemuxFailure::Pictures)?,
                    encoders,
                    crop,
                    frame_rate: plan.video.frame_rate,
                    cancel: token,
                };
                for run in &plan.stretches {
                    work.encode(run, writer.as_mut())?;
                }
            }
            Ok(writer.finish(token)?)
        })?;
        info!(
            bytes = edited.bytes,
            encoded = plan.pictures(),
            "part of a file edited"
        );
        Ok(edited)
    }
}

fn planned(
    ports: &EditPorts,
    source: &Path,
    part: (Duration, Duration),
    edit: Edit,
) -> Result<EditPlan, RemuxFailure> {
    ports.files.plan_edit(source, part, edit).map_err(|error| {
        warn!(%error, "edit refused");
        RemuxFailure::Remux(error)
    })
}

/// About how many bytes the pictures of `plan` take at `size`.
fn guessed_len(plan: &EditPlan, (width, height): (u32, u32)) -> u64 {
    let rate = plan.video.frame_rate;
    let per_second = rate.num.div_ceil(rate.den.max(1)).max(1);
    let codec = plan.video.codec.unwrap_or(VideoCodec::H264);
    let kbps = u64::from(guessed_kbps(codec, width, height, per_second));
    kbps * 125 * plan.pictures() as u64 / u64::from(per_second)
}

/// The part of each picture that is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Crop {
    left: u32,
    size: (u32, u32),
}

impl Crop {
    /// What it keeps of `frame`, four bytes a pixel in CPU memory.
    fn of(self, frame: &VideoFrame) -> Option<VideoFrame> {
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
        let (wide, high) = self.size;
        if self.left.checked_add(wide)? > *width || high > *height {
            return None;
        }
        let (from, len) = (self.left as usize * 4, wide as usize * 4);
        let mut kept = Vec::with_capacity(len * high as usize);
        for row in data.chunks(*stride as usize).take(high as usize) {
            kept.extend_from_slice(row.get(from..from + len)?);
        }
        (kept.len() == len * high as usize).then(|| VideoFrame::Cpu {
            format: *format,
            width: wide,
            height: high,
            stride: wide * 4,
            data: Arc::from(kept),
            color_space: *color_space,
            pts: *pts,
        })
    }
}

/// An edit under way.
struct Work<'a> {
    stream: Box<dyn VideoFileStream>,
    /// Those not ruled out yet: every run is encoded by the same one.
    encoders: &'a [ClipEncoders],
    crop: Option<Crop>,
    frame_rate: FrameRate,
    cancel: &'a CancellationToken,
}

impl Work<'_> {
    /// Encode the pictures shown at `run` with the first encoder that
    /// writes what `writer` takes.
    fn encode(
        &mut self,
        run: &[Duration],
        writer: &mut dyn EditWriter,
    ) -> Result<(), RemuxFailure> {
        let mut opened = false;
        while let Some((encoders, others)) = self.encoders.split_first() {
            match encoders.open() {
                Ok(studio) => {
                    opened = true;
                    let (encoder, converter, _) = studio.into_parts();
                    match self.encode_with(run, encoder, converter, writer) {
                        Err(RemuxFailure::Remux(RemuxError::Differs)) => {}
                        ended => return ended,
                    }
                }
                Err(error) => warn!(%error, "no encoder for an edit"),
            }
            self.encoders = others;
        }
        Err(if opened {
            RemuxError::Differs.into()
        } else {
            RemuxFailure::NoEncoder
        })
    }

    fn encode_with(
        &mut self,
        run: &[Duration],
        mut encoder: Box<dyn VideoEncoder + Send>,
        mut converter: Box<dyn FrameConverter>,
        writer: &mut dyn EditWriter,
    ) -> Result<(), RemuxFailure> {
        let refused = |error: &dyn fmt::Display| {
            warn!(%error, "a picture was not encoded again");
            RemuxFailure::NoEncoder
        };
        let mut packets: Vec<EncodedPacket> = Vec::new();
        let mut begun = false;
        self.go_to(run)?;
        for (frames, at) in (0..).zip(run) {
            if self.cancel.is_cancelled() {
                return Err(RemuxError::Cancelled.into());
            }
            let picture = self.picture_at(*at)?.with_pts(self.frame_rate.pts(frames));
            let drawn = converter
                .convert(&picture)
                .map_err(|error| refused(&error))?;
            feed_video(encoder.as_mut(), &drawn, &mut packets).map_err(|error| refused(&error))?;
            hand_over(encoder.as_ref(), &mut packets, &mut begun, writer)?;
        }
        encoder
            .flush(&mut packets)
            .map_err(|error| refused(&error))?;
        hand_over(encoder.as_ref(), &mut packets, &mut begun, writer)
    }

    /// Half the length of a picture.
    fn half(&self) -> Duration {
        self.frame_rate.frame_duration().unwrap_or_default() / 2
    }

    fn go_to(&mut self, run: &[Duration]) -> Result<(), RemuxFailure> {
        // Inside the picture: its time and the reader's are both rounded.
        let first = run.first().copied().unwrap_or_default() + self.half() / 2;
        let at = u64::try_from(first.as_nanos()).unwrap_or(u64::MAX);
        self.stream.seek(at).map_err(RemuxFailure::Pictures)
    }

    /// The next picture, which must be the one shown at `at`.
    fn picture_at(&mut self, at: Duration) -> Result<VideoFrame, RemuxFailure> {
        let other = || RemuxFailure::Pictures(OTHER_PICTURES.to_owned());
        let picture = self
            .stream
            .next_picture()
            .map_err(RemuxFailure::Pictures)?
            .ok_or_else(other)?;
        let read = Duration::from_nanos(picture.at_ns);
        if read.abs_diff(at) > self.half() {
            warn!(
                off_us = u64::try_from(read.abs_diff(at).as_micros()).unwrap_or(u64::MAX),
                "a picture read is not the one its sample announces"
            );
            return Err(other());
        }
        match self.crop {
            Some(crop) => crop.of(&picture.frame).ok_or_else(other),
            None => Ok(picture.frame),
        }
    }
}

/// Give `packets` to `writer`, the first one with what `encoder` says of
/// its video.
fn hand_over(
    encoder: &dyn VideoEncoder,
    packets: &mut Vec<EncodedPacket>,
    begun: &mut bool,
    writer: &mut dyn EditWriter,
) -> Result<(), RemuxFailure> {
    if let (false, Some(first)) = (*begun, packets.first()) {
        let config = encoder.config();
        let track = VideoTrackConfig {
            codec: config.codec,
            width: config.width,
            height: config.height,
            frame_rate: config.frame_rate,
            timescale: config.frame_rate.num,
            codec_config: encoder.codec_config(),
            color_space: config.color_space,
        };
        writer.stretch(&track, first)?;
        *begun = true;
    }
    for packet in packets.drain(..) {
        writer.push(&packet)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "edit_tests.rs"]
mod tests;
