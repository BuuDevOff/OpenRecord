//! Content the viewers of a delayed stream do not see, saved as a clip
//! (TASK.md 17.5c, 17.5e; ADR-0300): the span an Instant Skip jumped over,
//! or what was left to play when the stream stopped.
//!
//! A [`ClipSpan`] holds a cursor of the store at the delay the span was
//! played at, so the store keeps the span until it is written, even once
//! the stream ended: the ring file goes when the last cursor does. It holds
//! the delay's storage too ([`ClipSpan::keeping`]): the replay buffer alone
//! would move the store to its own smaller memory, and the span would go. The
//! scheduler hands it to a [`ClipSaver`], which writes it on a thread of its
//! own: neither the lanes nor the store's writer wait for the disk.
//!
//! [`DelayClip::write`] reads the span once and writes it as it reads, so
//! twenty minutes take no more memory than a packet. The file starts at
//! zero on a keyframe: the one at or before the span's first packet. Video
//! after a gap waits for the next keyframe; a new encoder session ends the
//! clip, as its packets cannot follow in one file.

#[cfg(test)]
mod tests;

use std::fmt;
use std::time::Duration;

use bytes::Bytes;
use openrecord_media_core::Timestamp;
use thiserror::Error;

use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{Container, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig};
use crate::services::packet_store::hook::StoreHold;
use crate::services::packet_store::{Cursor, KeyframeEntry, PacketStore, Read, StoreError};

/// How long the last packets may take to reach the store once they were
/// captured.
const SETTLE: Duration = Duration::from_secs(1);

/// How often the store is asked for them.
const RETRY: Duration = Duration::from_millis(20);

/// Where a span ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipEnd {
    /// Before this position of the store.
    Position(u64),
    /// With what was captured at this time of the media clock, in
    /// nanoseconds.
    Captured(i64),
}

/// Why a span was not written.
#[derive(Debug, Error)]
pub enum ClipError {
    /// The store holds no keyframe of the span any more.
    #[error("nothing of the span is held")]
    Empty,
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// The muxer refused the tracks or a packet, or the sink failed.
    #[error(transparent)]
    Mux(#[from] MuxError),
}

/// Writes the spans the user asked to save.
pub trait ClipSaver: Send + Sync + fmt::Debug {
    /// Save `clip`. Never blocks: the delay's scheduler calls it.
    fn save(&self, clip: ClipSpan);
}

/// A span of the store to save, kept there until it is dropped.
#[derive(Debug)]
pub struct ClipSpan {
    cursor: Cursor,
    from: u64,
    end: ClipEnd,
    audio: Option<usize>,
    hold: Option<StoreHold>,
}

impl ClipSpan {
    /// The span from position `from` to `end`, read through `cursor`, whose
    /// delay keeps it in the store, with the first `audio` audio tracks
    /// (every one when `None`).
    #[must_use]
    pub fn new(cursor: Cursor, from: u64, end: ClipEnd, audio: Option<usize>) -> Self {
        Self {
            cursor,
            from,
            end,
            audio,
            hold: None,
        }
    }

    /// Keep the delay's storage with `hold` until the clip is written or
    /// given up.
    #[must_use]
    pub fn keeping(mut self, hold: StoreHold) -> Self {
        self.hold = Some(hold);
        self
    }

    /// Its first position.
    #[must_use]
    pub fn from(&self) -> u64 {
        self.from
    }

    /// Where it ends.
    #[must_use]
    pub fn end(&self) -> ClipEnd {
        self.end
    }

    /// The clip of the span, ready to write.
    ///
    /// # Errors
    ///
    /// [`ClipError::Empty`] when the store holds no keyframe of it.
    pub fn clip(mut self) -> Result<DelayClip, ClipError> {
        let store = self.cursor.store();
        let mut keys = Vec::new();
        store.held_keyframes(&mut keys);
        let key = keys
            .iter()
            .rev()
            .find(|key| key.position <= self.from)
            .or_else(|| keys.iter().find(|key| key.position >= self.from))
            .copied()
            .filter(|key| match self.end {
                ClipEnd::Position(end) => key.position < end,
                ClipEnd::Captured(end) => key.capture.ticks <= end,
            })
            .ok_or(ClipError::Empty)?;
        let mut tracks = store
            .epoch_tracks(key.epoch)
            .ok_or(ClipError::Empty)?
            .to_vec();
        if let Some(audio) = self.audio {
            tracks.truncate(audio + 1);
        }
        self.cursor.seek_keyframe_from(key.position, None);
        if self.cursor.position() != key.position {
            return Err(ClipError::Empty);
        }
        Ok(DelayClip {
            store,
            cursor: self.cursor,
            key,
            end: self.end,
            tracks,
            _hold: self.hold,
        })
    }
}

/// A clip read from the store as it is written; see the module
/// documentation.
#[derive(Debug)]
pub struct DelayClip {
    store: PacketStore,
    cursor: Cursor,
    key: KeyframeEntry,
    end: ClipEnd,
    tracks: Vec<TrackConfig>,
    /// Dropped after the cursor.
    _hold: Option<StoreHold>,
}

impl DelayClip {
    /// The tracks, video first.
    #[must_use]
    pub fn tracks(&self) -> &[TrackConfig] {
        &self.tracks
    }

    /// The bytes it takes at most, headers of the store included.
    #[must_use]
    pub fn estimate(&self) -> u64 {
        let end = match self.end {
            ClipEnd::Position(end) => end,
            ClipEnd::Captured(_) => self.store.stats().newest,
        };
        end.saturating_sub(self.key.position)
    }

    /// Write the clip into `sink` as `container` through `muxing`, on the
    /// calling thread. Returns the muxer's summary and the video time
    /// written.
    ///
    /// # Errors
    ///
    /// Why the store, the muxer or the sink failed; the sink then holds a
    /// partial file.
    pub fn write(
        mut self,
        muxing: &dyn MuxingPort,
        container: Container,
        sink: MuxSink,
    ) -> Result<(MuxSummary, Duration), ClipError> {
        let mut writer = muxing.open(container, self.tracks.clone(), sink)?;
        let origin = self.key.dts;
        let started = self.key.pts.as_nanos().unwrap_or(0);
        let mut last = started;
        let mut payload = Vec::new();
        let mut wait_for_key = false;
        let mut waited = Duration::ZERO;
        loop {
            if matches!(self.end, ClipEnd::Position(end) if self.cursor.position() >= end) {
                break;
            }
            let record = match self.cursor.next(&mut payload)? {
                Read::Pending => {
                    // The last frames may still be on their way.
                    if waited >= SETTLE {
                        break;
                    }
                    waited += RETRY;
                    std::thread::sleep(RETRY);
                    continue;
                }
                Read::Epoch(epoch) if epoch == self.key.epoch => continue,
                Read::Epoch(_) => break,
                Read::Gap(_) => {
                    wait_for_key = true;
                    continue;
                }
                Read::Packet(record) => record,
            };
            if matches!(self.end, ClipEnd::Captured(end) if record.capture.ticks > end) {
                if record.track == 0 {
                    break;
                }
                // Audio may reach the store before the video of its time.
                continue;
            }
            if record.track >= self.tracks.len() {
                continue;
            }
            if record.track == 0 {
                if wait_for_key && !record.is_keyframe {
                    continue;
                }
                wait_for_key = false;
                last = last.max(record.pts.as_nanos().unwrap_or(last));
            } else if record.pts.as_nanos().is_ok_and(|pts| pts < started) {
                continue;
            }
            let packet = rebased(record.packet(Bytes::copy_from_slice(&payload)), origin);
            writer.write_packet(record.track, &packet)?;
        }
        let summary = writer.finish()?;
        let frame = match self.tracks.first() {
            Some(TrackConfig::Video(video)) => video.frame_rate.frame_duration(),
            _ => None,
        };
        let played = Duration::from_nanos(u64::try_from(last - started).unwrap_or(0));
        Ok((summary, played + frame.unwrap_or_default()))
    }
}

/// `packet` with `origin` taken off both timestamps, never below zero.
fn rebased(mut packet: EncodedPacket, origin: Timestamp) -> EncodedPacket {
    let shift = |at: Timestamp| {
        origin.rescale(at.time_base_hz).map_or(at, |origin| {
            Timestamp::new(
                at.ticks.saturating_sub(origin.ticks).max(0),
                at.time_base_hz,
            )
        })
    };
    packet.pts = shift(packet.pts);
    packet.dts = shift(packet.dts);
    packet
}
