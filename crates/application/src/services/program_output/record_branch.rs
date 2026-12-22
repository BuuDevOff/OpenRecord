//! The recording's branch of the fan-out: from which packet on a
//! recording takes the pipeline's video and audio, and on which timeline.
//!
//! A recording starts at a keyframe. The encoder may hold several frames,
//! while the audio of those frames is encoded already: that audio comes
//! before the keyframe it plays with, and before the recording joined
//! when the keyframe was in the encoder by then. The fan-out keeps it,
//! bounded ([`AudioLead`]), and the branch hands it over right after the
//! keyframe, so every track starts with the picture (ADR-0340).

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crossbeam_channel::Sender;
use openrecord_media_core::Timestamp;
use tracing::warn;

use crate::ports::encoding::EncodedPacket;
use crate::services::audio_lead::AudioLead;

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

/// The recording side of the fan-out.
pub(super) struct RecordBranch {
    sender: Sender<EncodedPacket>,
    /// The muxer's queue of each recorded audio track, `None` for a
    /// track this recording leaves out (ADR-0191).
    audio: Vec<Option<Sender<EncodedPacket>>>,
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
        audio: Vec<Option<Sender<EncodedPacket>>>,
        counters: Arc<BranchCounters>,
        stall_limit: Duration,
    ) -> Self {
        Self {
            sender,
            audio,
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
        let starts = self.origin.is_none();
        let origin = match self.origin {
            Some(origin) => origin,
            None if packet.is_keyframe => *self.origin.insert(packet.dts),
            None => {
                self.counters.skipped.fetch_add(1, Ordering::Relaxed);
                return;
            }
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
    /// `deliveries`: nothing presented before the branch's first keyframe
    /// nor of a track it leaves out, the rest on the video's timeline from
    /// zero. While that keyframe has not come, the fan-out keeps it.
    pub(super) fn offer_audio(
        &mut self,
        track: usize,
        packet: &EncodedPacket,
        others_live: bool,
        deliveries: &mut Vec<Delivery>,
    ) {
        let Some(Some(sender)) = self.audio.get(track) else {
            return;
        };
        let Some(origin) = self.origin else {
            return;
        };
        if starts_before(packet, origin) {
            self.counters
                .audio_before_start
                .fetch_add(1, Ordering::Relaxed);
            return;
        }
        let sender = sender.clone();
        deliveries.push(self.delivery(sender, rebased(packet, origin), true, others_live));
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
/// base.
fn starts_before(packet: &EncodedPacket, origin: Timestamp) -> bool {
    origin
        .rescale(packet.pts.time_base_hz)
        .is_ok_and(|origin| packet.pts.ticks < origin.ticks)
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
