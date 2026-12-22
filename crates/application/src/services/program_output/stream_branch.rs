//! The stream's branch of the fan-out, behind a timestamp guard of its
//! own (ADR-0100), and what the program side of a running stream
//! reports: the packets that guard left out and the frames the program
//! lost (ADR-0132).
//!
//! The recording's muxer runs a guard in front of its writer; the stream
//! had none, and each destination's lane only refused a packet whose
//! time went backwards, then sent the pictures that referenced it. Here
//! the fan-out checks every packet once, before any destination sees it:
//! a rejected video packet and the pictures after it are left out until
//! the next keyframe, which is asked of the encoder at once, so every
//! destination resumes on a picture it can decode. A guard of its own
//! keeps the stream's verdicts apart from the recording's, whose times
//! are shifted to its own start.

use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::TrackIndex;
use crate::ports::streaming::StreamPacket;
use crate::services::mux_loop::timestamp_guard::{
    TimestampBounds, TimestampGuard, TimestampReport, TimestampReportHandle,
};
use crate::services::streaming::StreamSink;

/// The guard's track of the stream's video.
const VIDEO: TrackIndex = 0;

/// The guard's track of the stream's first audio track; the others
/// follow it, each judged on its own.
const AUDIO: TrackIndex = 1;

/// The stream the fan-out offers packets to, and its guard.
pub(super) struct StreamBranch {
    sink: StreamSink,
    guard: TimestampGuard,
    /// A video packet was left out and no keyframe passed since.
    resync: bool,
    /// A keyframe is to be asked of the encoder, once per resync: asked
    /// on every packet, an encoder that answers a few frames late would
    /// make several keyframes in a row, which the recording sharing it
    /// would pay for.
    ask: bool,
}

impl StreamBranch {
    /// A branch to `sink`, and a view of its guard's report.
    pub(super) fn new(sink: StreamSink) -> (Self, TimestampReportHandle) {
        let guard = TimestampGuard::new(TimestampBounds::default());
        let handle = guard.handle();
        (
            Self {
                sink,
                guard,
                resync: false,
                ask: false,
            },
            handle,
        )
    }

    /// Offer video `packet` to every destination when the guard lets it
    /// through; whether it did.
    pub(super) fn offer_video(&mut self, packet: &EncodedPacket) -> bool {
        if !self.guard.check(VIDEO, packet).writes() {
            self.ask |= !self.resync;
            self.resync = true;
            return false;
        }
        if packet.is_keyframe {
            self.resync = false;
        }
        self.sink.push(StreamPacket::video(packet.clone()));
        true
    }

    /// Offer `packet` of the stream's audio track `index` to every
    /// destination when the guard lets it through; whether it did. Each
    /// destination's lane keeps it, renumbered, only when it publishes
    /// that track (ADR-0136); all of them hold the same bytes.
    pub(super) fn offer_audio(&mut self, index: u8, packet: &EncodedPacket) -> bool {
        if !self
            .guard
            .check(AUDIO + usize::from(index), packet)
            .writes()
        {
            return false;
        }
        self.sink.push(StreamPacket::audio(index, packet.clone()));
        true
    }

    /// Whether the encoder should make its next frame a keyframe: a
    /// destination went live or cleared its queue, or a video packet was
    /// just left out. Reading clears both requests.
    pub(super) fn wants_keyframe(&mut self) -> bool {
        // Both are read: the sink's flag clears on reading.
        self.sink.wants_keyframe() | std::mem::take(&mut self.ask)
    }

    /// The stream left the fan-out: publish the guard's final report and
    /// log it when it is not clean.
    pub(super) fn end(mut self) {
        self.guard.finish();
    }
}

/// How the program side of a running stream fares, the same for every
/// destination: what each destination does with what it is offered is in
/// its own status (`StreamStatusPort`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamHealth {
    /// Video frames the program lost between the capture and the encoder
    /// since the stream started: no destination got them.
    pub frames_lost: u64,
    /// What the stream's timestamp guard left out or reported since the
    /// stream started (ADR-0100).
    pub timestamps: TimestampReport,
}

/// What [`StreamHealth`] is read from while a stream runs.
#[derive(Debug, Clone)]
pub(super) struct StreamWatch {
    pub(super) timestamps: TimestampReportHandle,
    /// The pipeline's lost frames when the stream joined it.
    pub(super) lost_at_start: u64,
    /// The last count read while the pipeline ran.
    pub(super) lost: u64,
}

impl StreamWatch {
    /// The health now, with `lost_so_far` the pipeline's lost frames when
    /// it still runs.
    pub(super) fn health(&mut self, lost_so_far: Option<u64>) -> StreamHealth {
        if let Some(lost) = lost_so_far {
            self.lost = lost.saturating_sub(self.lost_at_start);
        }
        StreamHealth {
            frames_lost: self.lost,
            timestamps: self.timestamps.get(),
        }
    }
}
