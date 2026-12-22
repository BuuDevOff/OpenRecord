//! [`SplitWriter`]: the split core fed packets by hand rather than by a
//! pipeline, with the same rules (ADR-0083) and the same timestamp guard
//! as a split recording's mux thread (ADR-0100). It writes synthetic
//! packets through real muxers in tests, and serves whoever has encoded
//! packets in hand.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use super::{lock, KeyframeSignal, SplitLog, SplitMux, SplitPlan, SplitSetup};
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{Container, MuxError, TrackConfig, TrackIndex};
use crate::services::mux_loop::timestamp_guard::{TimestampGuard, TimestampReport};
use crate::services::mux_loop::{Durability, MuxLoopReport, SyncPolicy};
use crate::services::recording::RecordingOutput;

/// Writes packets into consecutive files as a split recording does: each
/// file a whole container with its own journal and syncs, the next file
/// starting at a video keyframe once a limit is reached.
pub struct SplitWriter {
    mux: SplitMux,
    signal: Arc<KeyframeSignal>,
    log: Arc<Mutex<SplitLog>>,
    guard: TimestampGuard,
}

impl std::fmt::Debug for SplitWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SplitWriter")
            .field("mux", &self.mux)
            .finish_non_exhaustive()
    }
}

impl SplitWriter {
    /// Open the first file in `first` with `tracks` (the video first),
    /// through `plan.muxing`; the later files come from `plan.next`.
    ///
    /// # Errors
    ///
    /// [`MuxError::Unsupported`] when no limit is set or a limit is zero;
    /// whatever the muxer says when it cannot open the first file.
    pub fn open(
        plan: SplitPlan,
        container: Container,
        tracks: Vec<TrackConfig>,
        first: RecordingOutput,
        policy: SyncPolicy,
    ) -> Result<Self, MuxError> {
        plan.limits.validate().map_err(MuxError::Unsupported)?;
        let RecordingOutput { sink, journal } = first;
        let writer = plan.muxing.open(container, tracks.clone(), sink)?;
        let signal = Arc::new(KeyframeSignal::default());
        let log = Arc::new(Mutex::new(SplitLog::default()));
        let setup = SplitSetup {
            plan,
            container,
            tracks,
            policy,
            signal: Arc::clone(&signal),
            log: Arc::clone(&log),
        };
        let durability = Durability { policy, journal };
        Ok(Self {
            mux: SplitMux::new(setup, writer, durability),
            signal,
            log,
            guard: TimestampGuard::default(),
        })
    }

    /// Write one packet of `track` (0 is the video), unless the timestamp
    /// guard leaves it out.
    ///
    /// # Errors
    ///
    /// A write that failed: call [`Self::abandon`] then.
    pub fn write(&mut self, track: TrackIndex, packet: EncodedPacket) -> Result<(), MuxError> {
        if !self.guard.check(track, &packet).writes() {
            return Ok(());
        }
        self.mux.write(track, packet)
    }

    /// Nothing more comes on audio `track`: the older files no longer
    /// wait for it.
    ///
    /// # Errors
    ///
    /// Finishing a file that waited for it failed: call
    /// [`Self::abandon`] then.
    pub fn close_track(&mut self, track: TrackIndex) -> Result<(), MuxError> {
        self.guard.close(track);
        self.mux.close_track(track)
    }

    /// Whether the size limit asked for a keyframe since the last call:
    /// an encoder fed alongside should make its next frame one.
    pub fn keyframe_wanted(&self) -> bool {
        self.signal.wanted.swap(false, Ordering::SeqCst)
    }

    /// The files closed so far.
    #[must_use]
    pub fn log(&self) -> SplitLog {
        lock(&self.log).clone()
    }

    /// What the timestamp guard left out or reported so far.
    #[must_use]
    pub fn timestamps(&self) -> TimestampReport {
        self.guard.report()
    }

    /// Write what is held and finish every file, oldest first.
    #[must_use]
    pub fn finish(mut self) -> (MuxLoopReport, SplitLog) {
        self.guard.finish();
        let report = self.mux.finish();
        let log = lock(&self.log).clone();
        (report, log)
    }

    /// Stop early, after a failed write or on a cancel: every open file
    /// is finished on a best effort basis, not marked finalized.
    #[must_use]
    pub fn abandon(mut self) -> (MuxLoopReport, SplitLog) {
        self.guard.finish();
        let report = self.mux.cancel();
        let log = lock(&self.log).clone();
        (report, log)
    }
}
