//! The [`VideoEditor`] port on files (ADR-0405, ADR-0406): the packets
//! encoded wait in `<new name>.pictures`, then the new file is written like
//! every copy, to a partial file renamed over its empty name. Whatever is
//! unfinished is removed when the writer is dropped.

use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use bytes::Bytes;
use openrecord_application::cancellation::CancellationToken;
use openrecord_application::ports::encoding::EncodedPacket;
use openrecord_application::ports::muxing::VideoTrackConfig;
use openrecord_application::ports::remux::edit::{Edit, EditPlan, EditWriter, VideoEditor};
use openrecord_application::ports::remux::{RemuxError, Remuxed};
use tracing::warn;

use super::{
    partial_path, read_error, remove, take_name, write_error, write_partial_of, FileRemuxer,
    CUT_TAG,
};
use crate::fmp4::CodecTrack;
use crate::remux::{plan_edit, EditParts, Joined, Made};

/// Tag of the name of a tall version of a file.
const VERTICAL_TAG: &str = "vertical";
/// What the file of the packets adds to the name of the new one.
const PICTURES: &str = "pictures";

fn read_edit(
    source: &Path,
    part: (Duration, Duration),
    edit: Edit,
) -> Result<EditParts, RemuxError> {
    let mut input = File::open(source).map_err(|error| {
        warn!(kind = ?error.kind(), "file not opened for an edit");
        RemuxError::Unreadable
    })?;
    plan_edit(&mut input, part, edit).map_err(|error| {
        warn!(%error, "file not edited");
        read_error(&error)
    })
}

impl VideoEditor for FileRemuxer {
    fn plan_edit(
        &self,
        source: &Path,
        part: (Duration, Duration),
        edit: Edit,
    ) -> Result<EditPlan, RemuxError> {
        let parts = read_edit(source, part, edit)?;
        Ok(EditPlan {
            source: source.to_path_buf(),
            asked: part,
            edit,
            start: parts.start,
            end: parts.end,
            stretches: parts.stretches(),
            copied_len: parts.copied_len(),
            source_len: parts.source_len(),
            video: parts.video,
        })
    }

    fn begin(&self, plan: &EditPlan) -> Result<Box<dyn EditWriter>, RemuxError> {
        let parts = read_edit(&plan.source, plan.asked, plan.edit)?;
        if parts.source_len() != plan.source_len || parts.stretches() != plan.stretches {
            return Err(RemuxError::Changed);
        }
        let folder = plan.source.parent().ok_or(RemuxError::Unavailable)?;
        let tag = match plan.edit {
            Edit::Exact => CUT_TAG,
            Edit::Whole => VERTICAL_TAG,
        };
        let extension = if parts.quicktime { "mov" } else { "mp4" };
        let output = take_name(folder, &plan.source, (tag, extension))?;
        let mut waiting = output.clone().into_os_string();
        waiting.push(".");
        waiting.push(PICTURES);
        let waiting = PathBuf::from(waiting);
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&waiting);
        let pictures = opened.map_err(|error| {
            warn!(kind = ?error.kind(), "the file of the pictures was not created");
            remove(&[&output]);
            write_error(&error)
        })?;
        Ok(Box::new(FileEdit {
            source: plan.source.clone(),
            edit: plan.edit,
            parts: Some(parts),
            output,
            waiting,
            pictures: Some(BufWriter::with_capacity(1 << 20, pictures)),
            run: None,
            record: None,
            track: None,
            made: Vec::new(),
            done: false,
        }))
    }
}

/// An edit being written.
struct FileEdit {
    source: PathBuf,
    edit: Edit,
    parts: Option<EditParts>,
    /// The new file: empty, its name taken.
    output: PathBuf,
    /// The packets encoded.
    waiting: PathBuf,
    pictures: Option<BufWriter<File>>,
    /// What the run that is written is encoded as.
    run: Option<(CodecTrack, VideoTrackConfig)>,
    /// The codec configuration of the runs before.
    record: Option<Bytes>,
    /// The video of the new file.
    track: Option<VideoTrackConfig>,
    made: Vec<Vec<Made>>,
    done: bool,
}

impl EditWriter for FileEdit {
    fn stretch(
        &mut self,
        track: &VideoTrackConfig,
        first: &EncodedPacket,
    ) -> Result<(), RemuxError> {
        let parts = self.parts.as_ref().ok_or(RemuxError::Failed)?;
        let refused = |error: openrecord_application::ports::muxing::MuxError| {
            warn!(%error, "the pictures encoded again cannot be written");
            RemuxError::Differs
        };
        let mut codec = CodecTrack::new(track).map_err(refused)?;
        codec.take_config(first).map_err(refused)?;
        let record = Bytes::from(codec.record(track));
        let video = &parts.video;
        let same = match self.edit {
            Edit::Exact => {
                video.codec == Some(track.codec)
                    && (video.width, video.height) == (track.width, track.height)
                    && parts.record.as_ref() == Some(&record)
            }
            Edit::Whole => true,
        };
        if !same || self.record.as_ref().is_some_and(|before| *before != record) {
            return Err(RemuxError::Differs);
        }
        // What is written in the packets must be that record too.
        codec.sample(first).map_err(refused)?;
        self.track = Some(VideoTrackConfig {
            codec_config: Some(record.clone()),
            ..track.clone()
        });
        self.record = Some(record);
        self.run = Some((codec, track.clone()));
        self.made.push(Vec::new());
        Ok(())
    }

    fn push(&mut self, packet: &EncodedPacket) -> Result<(), RemuxError> {
        let (Some((codec, track)), Some(made), Some(pictures)) =
            (&self.run, self.made.last_mut(), &mut self.pictures)
        else {
            return Err(RemuxError::Failed);
        };
        let sample = codec.sample(packet).map_err(|error| {
            warn!(%error, "a picture encoded again cannot be written");
            RemuxError::Failed
        })?;
        // Whole pictures at the rate they were stamped with.
        let rate = track.frame_rate;
        let counted = i128::from(packet.pts.ticks) * i128::from(rate.num);
        let each = i128::from(packet.pts.time_base_hz.max(1)) * i128::from(rate.den.max(1));
        let picture = usize::try_from((counted + each / 2).div_euclid(each))
            .map_err(|_| RemuxError::Failed)?;
        pictures
            .write_all(&sample)
            .map_err(|error| write_error(&error))?;
        made.push(Made {
            picture,
            size: u32::try_from(sample.len()).map_err(|_| RemuxError::Failed)?,
            sync: packet.is_keyframe,
        });
        Ok(())
    }

    fn finish(mut self: Box<Self>, cancel: &CancellationToken) -> Result<Remuxed, RemuxError> {
        let (Some(parts), Some(pictures)) = (self.parts.take(), self.pictures.take()) else {
            return Err(RemuxError::Failed);
        };
        let pictures = pictures
            .into_inner()
            .map_err(|error| write_error(error.error()))?;
        let file = match &self.track {
            Some(track) => parts.build(&self.made, track),
            None => parts.copied(),
        }
        .map_err(|error| {
            warn!(%error, "the edited file could not be planned");
            RemuxError::Failed
        })?;
        let source = File::open(&self.source).map_err(|_| RemuxError::Unreadable)?;
        let mut input = Joined::new(source, pictures).map_err(|_| RemuxError::Unreadable)?;
        let partial = partial_path(&self.output);
        let bytes = write_partial_of(&mut input, &partial, &file, cancel)?;
        fs::rename(&partial, &self.output).map_err(|error| {
            warn!(kind = ?error.kind(), "edited file not renamed");
            write_error(&error)
        })?;
        self.done = true;
        Ok(Remuxed {
            source: self.source.clone(),
            output: self.output.clone(),
            bytes,
        })
        // The file of the pictures is closed, then removed by the drop.
    }
}

impl Drop for FileEdit {
    fn drop(&mut self) {
        // Closed first: Windows removes no open file.
        self.pictures = None;
        remove(&[&self.waiting]);
        if !self.done {
            remove(&[&partial_path(&self.output), &self.output]);
        }
    }
}

#[cfg(test)]
#[path = "remux_edit_file_tests.rs"]
mod tests;
