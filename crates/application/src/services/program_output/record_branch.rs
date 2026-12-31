//! The recording's branch of the fan-out: from which packet on a
//! recording takes the pipeline's video and audio, and on which timeline.
//!
//! A recording starts at a keyframe. The encoder may hold several frames,
//! while the audio of those frames is encoded already: that audio comes
//! before the keyframe it plays with, and before the recording joined
//! when the keyframe was in the encoder by then. The fan-out keeps it,
//! bounded ([`AudioLead`]), and the branch hands it over right after the
//! keyframe, so every track starts with the picture (ADR-0340).
//!
//! A recording stopped while a stream goes on takes no more pictures, but
//! the sound of its last ones may still be on its way through the mixer
//! and the encoders: the branch stays until every track has come to the
//! end of the last picture ([`RecordBranch::end`]).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::{bounded, Receiver, Sender};
use openrecord_media_core::{FrameRate, Timestamp};
use tracing::warn;

use crate::ports::encoding::EncodedPacket;
use crate::services::audio_lead::{before, AudioLead};

/// What a recording branch did, shared between the fan-out and the
/// recording that owns the branch.
#[derive(Debug, Default)]
pub(super) struct BranchCounters {
    /// Packets discarded before the first keyframe: the recording joined
    /// a running pipeline.
    pub(super) skipped: AtomicU64,
    /// Packets handed to the muxer.
    pub(super) sent: AtomicU64,
    /// Audio packets handed to the muxer.
    pub(super) audio_sent: AtomicU64,
    /// Audio packets presented before the branch's first keyframe.
    pub(super) audio_before_start: AtomicU64,
    /// Audio packets let go while they waited for the first keyframe.
    pub(super) audio_lost_at_start: AtomicU64,
    /// The muxer went away before the branch was detached.
    pub(super) lost_muxer: AtomicBool,
    /// The muxer took no packet for the stall limit while a stream was
    /// attached, and the fan-out cut the branch off (ADR-0246).
    pub(super) stalled: AtomicBool,
}

impl BranchCounters {
    /// Whether the fan-out cut the recording off.
    pub(super) fn is_cut(&self) -> bool {
        self.lost_muxer.load(Ordering::Acquire) || self.stalled.load(Ordering::Acquire)
    }
}

/// What to send to a recording's muxer, outside the branches' lock.
pub(super) struct Delivery {
    pub(super) sender: Sender<EncodedPacket>,
    pub(super) counters: Arc<BranchCounters>,
    pub(super) packet: EncodedPacket,
    pub(super) is_audio: bool,
    /// How long to wait for room in the queue before cutting the
    /// recording off: `Some` while a stream, whose destinations (delayed
    /// ones included) would wait with it, is attached.
    pub(super) stall_limit: Option<Duration>,
}

/// The muxer's queue of one audio track, as a branch is given it.
pub(super) struct TrackQueue {
    pub(super) sender: Sender<EncodedPacket>,
    /// The encoder delay the file says for the track, in its samples:
    /// what a player skips at its start.
    pub(super) priming: u32,
}

/// One audio track of the recording.
struct Sound {
    sender: Sender<EncodedPacket>,
    /// See [`TrackQueue::priming`].
    priming: u32,
    /// Presentation time of the last packet it sent.
    newest: Option<Timestamp>,
}

/// The end of a recording whose sound is still coming.
struct Ending {
    /// The end of its last picture.
    at: Timestamp,
    /// Disconnects when the branch goes.
    _done: Sender<()>,
}

/// The recording side of the fan-out.
pub(super) struct RecordBranch {
    sender: Sender<EncodedPacket>,
    /// The muxer's queue of each recorded audio track, `None` for a
    /// track this recording leaves out (ADR-0191), and for one that came
    /// to the end of a recording being stopped.
    audio: Vec<Option<Sound>>,
    frame_rate: FrameRate,
    /// The end of the last picture sent.
    video_end: Option<Timestamp>,
    ending: Option<Ending>,
    /// Decode time of the first packet sent, subtracted from every packet.
    origin: Option<Timestamp>,
    pub(super) counters: Arc<BranchCounters>,
    /// How long a packet may wait for room in its queues while a stream
    /// is attached.
    stall_limit: Duration,
}

impl RecordBranch {
    /// A branch to the muxer's queues, that starts at the next keyframe.
    pub(super) fn new(
        sender: Sender<EncodedPacket>,
        audio: Vec<Option<TrackQueue>>,
        frame_rate: FrameRate,
        counters: Arc<BranchCounters>,
        stall_limit: Duration,
    ) -> Self {
        let sound = |queue: TrackQueue| Sound {
            sender: queue.sender,
            priming: queue.priming,
            newest: None,
        };
        Self {
            sender,
            audio: audio.into_iter().map(|queue| queue.map(sound)).collect(),
            frame_rate,
            video_end: None,
            ending: None,
            origin: None,
            counters,
            stall_limit,
        }
    }

    /// Add what the muxer gets of video `packet` to `deliveries`: nothing
    /// before a keyframe has started the branch, and with that keyframe
    /// the audio of `ahead`, which came out before it.
    pub(super) fn offer_video(
        &mut self,
        packet: &EncodedPacket,
        ahead: &AudioLead,
        others_live: bool,
        deliveries: &mut Vec<Delivery>,
    ) {
        if self.ending.is_some() {
            return;
        }
        let starts = self.origin.is_none();
        let origin = match self.origin {
            Some(origin) => origin,
            None if packet.is_keyframe => *self.origin.insert(packet.dts),
            None => {
                self.counters.skipped.fetch_add(1, Ordering::Relaxed);
                return;
            }
        };
        let end = packet.pts.rescale(self.frame_rate.num).ok().map(|at| {
            Timestamp::new(
                at.ticks.saturating_add(i64::from(self.frame_rate.den)),
                self.frame_rate.num,
            )
        });
        self.video_end = match (self.video_end, end) {
            // Pictures shown before the last one sent may follow it.
            (Some(last), Some(end)) if before(end, last) => Some(last),
            (last, end) => end.or(last),
        };
        deliveries.push(self.delivery(
            self.sender.clone(),
            rebased(packet, origin),
            false,
            others_live,
        ));
        if starts {
            for (track, held) in ahead.iter() {
                self.offer_audio(track, held, others_live, deliveries);
            }
        }
    }

    /// Add what the muxer gets of `packet` of audio track `track` to
    /// `deliveries`: nothing presented before the branch's first keyframe,
    /// the encoder delay a player skips aside, nor of a track it leaves
    /// out, the rest on the video's timeline from zero. While that
    /// keyframe has not come, the fan-out keeps it.
    pub(super) fn offer_audio(
        &mut self,
        track: usize,
        packet: &EncodedPacket,
        others_live: bool,
        deliveries: &mut Vec<Delivery>,
    ) {
        let Some(Some(sound)) = self.audio.get_mut(track) else {
            return;
        };
        let Some(origin) = self.origin else {
            return;
        };
        if starts_before(packet, sound.priming, origin) {
            self.counters
                .audio_before_start
                .fetch_add(1, Ordering::Relaxed);
            return;
        }
        if self
            .ending
            .as_ref()
            .is_some_and(|ending| !before(packet.stands_at(), ending.at))
        {
            // The track came to the end: its queue closes.
            self.audio[track] = None;
            return;
        }
        sound.newest = Some(packet.stands_at());
        let sender = sound.sender.clone();
        deliveries.push(self.delivery(sender, rebased(packet, origin), true, others_live));
    }

    /// End the recording at its last picture: no more video, and each
    /// audio track up to the end of that picture. `None` when every track
    /// is there already: the branch can go. Otherwise it stays until
    /// [`Self::has_ended`], and what is returned disconnects when it goes.
    pub(super) fn end(&mut self) -> Option<Receiver<()>> {
        let at = self.video_end?;
        for track in &mut self.audio {
            if track
                .as_ref()
                .is_some_and(|sound| sound.newest.is_some_and(|newest| !before(newest, at)))
            {
                *track = None;
            }
        }
        if self.open_tracks() == 0 {
            return None;
        }
        let (done, ended) = bounded(0);
        self.ending = Some(Ending { at, _done: done });
        Some(ended)
    }

    /// Whether the recording was ended and every audio track came to its
    /// end.
    pub(super) fn has_ended(&self) -> bool {
        self.ending.is_some() && self.open_tracks() == 0
    }

    /// Audio tracks that still take packets.
    pub(super) fn open_tracks(&self) -> usize {
        self.audio.iter().flatten().count()
    }

    /// Whether the branch still waits for its first keyframe and records
    /// audio track `track`.
    fn waits_with(&self, track: usize) -> bool {
        self.origin.is_none() && matches!(self.audio.get(track), Some(Some(_)))
    }

    /// The fan-out let go of a packet of `track` that a decoded picture
    /// has passed: it plays before the first keyframe still to come.
    pub(super) fn audio_passed(&self, track: usize) {
        if self.waits_with(track) {
            self.counters
                .audio_before_start
                .fetch_add(1, Ordering::Relaxed);
        }
    }

    /// The fan-out let go of `packets` of `track` that could wait no
    /// longer for a picture.
    pub(super) fn audio_lost(&self, track: usize, packets: usize) {
        if packets == 0 || !self.waits_with(track) {
            return;
        }
        let before = self
            .counters
            .audio_lost_at_start
            .fetch_add(packets as u64, Ordering::Relaxed);
        if before == 0 {
            warn!("the recording's first keyframe is late: the start of its sound is lost");
        }
    }

    /// A delivery of `packet` through `sender`.
    fn delivery(
        &self,
        sender: Sender<EncodedPacket>,
        packet: EncodedPacket,
        is_audio: bool,
        others_live: bool,
    ) -> Delivery {
        Delivery {
            sender,
            counters: Arc::clone(&self.counters),
            packet,
            is_audio,
            stall_limit: others_live.then_some(self.stall_limit),
        }
    }
}

/// Whether audio `packet` is presented before `origin`, in its own time
/// base, by more than the `priming` samples of its track: the first packet
/// of an encoder with a delay is stamped that much before its first sample,
/// and the muxers place it before the first picture for players to skip.
fn starts_before(packet: &EncodedPacket, priming: u32, origin: Timestamp) -> bool {
    origin
        .rescale(packet.pts.time_base_hz)
        .is_ok_and(|origin| packet.pts.ticks.saturating_add(i64::from(priming)) < origin.ticks)
}

/// `packet` with `origin` taken off both timestamps.
fn rebased(packet: &EncodedPacket, origin: Timestamp) -> EncodedPacket {
    let shift = |at: Timestamp| {
        origin.rescale(at.time_base_hz).map_or(at, |origin| {
            Timestamp::new(at.ticks.saturating_sub(origin.ticks), at.time_base_hz)
        })
    };
    EncodedPacket {
        pts: shift(packet.pts),
        dts: shift(packet.dts),
        ..packet.clone()
    }
}

#[cfg(test)]
mod tests;
