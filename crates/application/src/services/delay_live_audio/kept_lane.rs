//! A destination's lane that keeps sources live past Instant Delay
//! (`TASK.md` 17.9b; ADR-0243, ADR-0302): the audio a delayed lane gives it
//! is the delayed part of its mix, and what it publishes is that part mixed
//! with the live one.
//!
//! [`KeptLane`] stands behind the leak guard and the output timeline, right
//! in front of the streaming lane, so the delayed part it decodes was
//! cleared already and carries the connection's own times. It drives a
//! [`LiveMixLane`] with a segment for each stretch of delayed content. A
//! segment's encoder hands over a little past its end: what overlaps the
//! next is left out, as the output timeline does at a splice.
//!
//! The live part is mixed into delayed content only. While a filler plays
//! in its place (a Replay Loop, the slate) nothing live is heard, so
//! emergency protection holds back the kept sources too.
//!
//! The engine's tap opens at the first audio frame that is mixed: a delay
//! of twenty minutes builds without anybody reading it. Nothing here waits
//! or starts a thread.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use openrecord_domain::audio_routing::InputId;
use openrecord_domain::ids::DestinationId;
use openrecord_media_core::MediaClock;
use tracing::warn;

use super::tap_feed::TapFeed;
use super::{LiveMixError, LiveMixLane, LivePermit, MixFormat};
use crate::ports::audio_engine::{AudioEnginePort, TapConfig, ENGINE_SAMPLE_RATE};
use crate::ports::live_audio::{LiveAudioError, LiveMixCodecs, LiveMixFeed};
use crate::ports::muxing::TrackIndex;
use crate::ports::streaming::{StreamPacket, Track};
use crate::services::audio_plan::live_split::live_tap;
use crate::services::delay_controller::source::{
    Content, DelayLane, LaneRefusal, ProtectionChange, Segment,
};
use crate::services::delay_controller::store_source::StorePacket;
use crate::services::delay_timeline::feed::FedLane;
use crate::services::delay_timeline::GivenBefore;
use crate::services::recording_audio::AAC_FRAME_SAMPLES;

/// How far behind the output's clock the live part is read. A whole AAC
/// frame is mixed at once (21.3 ms at 48 kHz), so its last sample must have
/// left the engine: the frame, two engine blocks of 10 ms and some room.
pub const MARGIN: Duration = Duration::from_millis(50);

/// Channels of a destination's mix (ADR-0021).
const CHANNELS: u8 = 2;

/// Opens the codecs of a mixed track, given the configuration record of the
/// stored part. The composition root gives it: the port has no portable
/// adapter.
pub type LiveCodecs =
    Arc<dyn Fn(&[u8]) -> Result<Box<dyn LiveMixCodecs>, LiveAudioError> + Send + Sync>;

/// What a destination that keeps sources live needs to mix them in, as the
/// program's audio planned it.
#[derive(Clone)]
pub struct KeptMix {
    /// The destination.
    pub destination: DestinationId,
    /// The leave to mix the kept inputs in.
    pub permit: LivePermit,
    /// The stream's audio track that carries the delayed part.
    pub entry: u8,
    /// The engine that makes the live part.
    pub engine: Arc<dyn AudioEnginePort>,
    /// The codecs of the mixed track.
    pub codecs: LiveCodecs,
    /// What keeps the engine's mixes split: held while anything reads
    /// them, let go of with the last.
    pub split: Arc<dyn std::any::Any + Send + Sync>,
}

impl fmt::Debug for KeptMix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeptMix")
            .field("destination", &self.destination)
            .field("entry", &self.entry)
            .finish_non_exhaustive()
    }
}

/// The engine's tap of a live part.
enum Tap {
    /// Nothing was mixed yet.
    NotOpened,
    Open(TapFeed),
    /// The engine has no tap for it: silence.
    Refused,
}

/// The live part from the engine, its tap opened at the first read.
struct EngineFeed {
    engine: Arc<dyn AudioEnginePort>,
    destination: DestinationId,
    inputs: BTreeSet<InputId>,
    tap: Tap,
    /// See [`KeptMix::split`]; dropped after the tap.
    _split: Arc<dyn std::any::Any + Send + Sync>,
}

impl LiveMixFeed for EngineFeed {
    fn inputs(&self) -> &BTreeSet<InputId> {
        &self.inputs
    }

    fn sample_rate(&self) -> u32 {
        ENGINE_SAMPLE_RATE
    }

    fn channels(&self) -> u8 {
        CHANNELS
    }

    fn read(&mut self, from_ns: i64, out: &mut [f32]) -> usize {
        if matches!(self.tap, Tap::NotOpened) {
            let tap = self
                .engine
                .open_tap(live_tap(self.destination), TapConfig::default())
                .inspect_err(|error| warn!(%error, "the sources kept live cannot be heard"))
                .ok()
                .filter(|tap| {
                    tap.sample_rate == ENGINE_SAMPLE_RATE && tap.layout.channel_count() == CHANNELS
                });
            self.tap = tap.map_or(Tap::Refused, |tap| {
                Tap::Open(TapFeed::new(tap, self.inputs.clone()))
            });
        }
        match &mut self.tap {
            Tap::Open(feed) => feed.read(from_ns, out),
            Tap::NotOpened | Tap::Refused => 0,
        }
    }
}

/// The streaming lane, as the mixing lane sees it.
struct Behind<L> {
    lane: L,
    entry: u8,
    /// Where the audio sent ends, in samples.
    end: Option<i64>,
}

impl<L: FedLane> DelayLane<StorePacket> for Behind<L> {
    // The guard is in front: the mixing lane is not given its changes.
    fn protect(&mut self, _change: ProtectionChange) {}
    fn splice(&mut self, _segment: Segment) {}

    fn send(
        &mut self,
        packet: StorePacket,
        _content: Content,
        capture_ns: i64,
        _now_ns: i64,
    ) -> Result<(), (StorePacket, LaneRefusal)> {
        let Ok(pts) = packet.packet.pts.rescale(ENGINE_SAMPLE_RATE) else {
            return Ok(());
        };
        if self.end.is_some_and(|end| pts.ticks < end) {
            // The tail of the segment before, or priming: already covered.
            return Ok(());
        }
        self.end = pts.ticks.checked_add(i64::from(AAC_FRAME_SAMPLES));
        self.lane
            .push_captured(StreamPacket::audio(self.entry, packet.packet), capture_ns);
        Ok(())
    }

    fn slate_ready(&self) -> bool {
        false
    }
    fn slate(&mut self, _until_ns: i64) {}
    fn suspend(&mut self) {}
    fn end(&mut self) {}
}

struct Mixing<L> {
    lane: LiveMixLane<Behind<L>>,
    /// Delayed content plays: the live part is mixed in. Otherwise a
    /// filler does, and passes as it is.
    content: bool,
    /// The mix failed: the delayed part passes as it is from then on.
    failed: bool,
}

/// See the module documentation.
pub struct KeptLane<L> {
    entry: u8,
    clock: Arc<dyn MediaClock>,
    mixing: Mutex<Mixing<L>>,
}

impl<L> fmt::Debug for KeptLane<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeptLane")
            .field("entry", &self.entry)
            .finish_non_exhaustive()
    }
}

/// `lane` as it was given back, with why the sources cannot be mixed in.
#[derive(Debug)]
pub struct NotMixed<L> {
    /// The lane: it publishes the delayed part alone.
    pub lane: L,
    /// Why.
    pub error: LiveMixError,
}

impl KeptMix {
    /// `lane` with the kept sources mixed in; `record` is the configuration
    /// record its connection announces for the delayed part's track, and
    /// `clock` the media clock the capture stamps on.
    ///
    /// # Errors
    ///
    /// [`NotMixed`] with the lane: the codecs do not open, or the mixed
    /// track is not the one the connection announces.
    pub fn mix_into<L: FedLane>(
        &self,
        lane: L,
        record: &[u8],
        clock: Arc<dyn MediaClock>,
    ) -> Result<KeptLane<L>, NotMixed<L>> {
        let format = MixFormat {
            sample_rate: ENGINE_SAMPLE_RATE,
            channels: CHANNELS,
            frame_samples: AAC_FRAME_SAMPLES,
        };
        let codecs = match (self.codecs)(record) {
            Ok(codecs) => codecs,
            Err(error) => {
                return Err(NotMixed {
                    lane,
                    error: error.into(),
                })
            }
        };
        let feed = EngineFeed {
            engine: Arc::clone(&self.engine),
            destination: self.destination,
            inputs: self.permit.inputs().clone(),
            tap: Tap::NotOpened,
            _split: Arc::clone(&self.split),
        };
        // The lane goes in once nothing can refuse it.
        let mixing = LiveMixLane::new(
            Behind {
                lane: None,
                entry: self.entry,
                end: None,
            },
            self.permit.clone(),
            TrackIndex::from(self.entry) + 1,
            format,
            codecs,
            Box::new(feed),
            MARGIN,
        );
        let announced = |mixing: LiveMixLane<Behind<Option<L>>>| {
            if mixing.sequence_header().map(|header| &header[..]) == Some(record) {
                Ok(mixing)
            } else {
                Err(LiveMixError::Mismatch)
            }
        };
        match mixing.and_then(announced) {
            Ok(mixing) => Ok(KeptLane {
                entry: self.entry,
                clock,
                mixing: Mutex::new(Mixing {
                    lane: mixing.map_inner(|behind| Behind {
                        lane,
                        entry: behind.entry,
                        end: None,
                    }),
                    content: true,
                    failed: false,
                }),
            }),
            Err(error) => Err(NotMixed { lane, error }),
        }
    }
}

impl<L> KeptLane<L> {
    fn mixing(&self) -> MutexGuard<'_, Mixing<L>> {
        // One thread drives the lane: a poisoned lock holds what it had.
        self.mixing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<L: FedLane> FedLane for KeptLane<L> {
    fn push(&self, packet: StreamPacket) {
        self.push_captured(packet, i64::MIN);
    }

    fn push_captured(&self, packet: StreamPacket, capture_ns: i64) {
        let mut mixing = self.mixing();
        if packet.track != Track::Audio(self.entry) || !mixing.content || mixing.failed {
            mixing.lane.inner().lane.push_captured(packet, capture_ns);
            return;
        }
        let now_ns = self.clock.now().as_nanos().unwrap_or(i64::MIN);
        let stored = StorePacket {
            track: TrackIndex::from(self.entry) + 1,
            packet: packet.packet,
            origin: None,
        };
        if let Err((stored, _)) = mixing
            .lane
            .send(stored, Content::Delayed, capture_ns, now_ns)
        {
            // Cleared by the guard: heard as it is, without what was kept
            // live. Nothing is heard early.
            warn!("the sources kept live could not be mixed: a channel goes on without them");
            mixing.failed = true;
            mixing
                .lane
                .inner()
                .lane
                .push_captured(StreamPacket::audio(self.entry, stored.packet), capture_ns);
        }
    }

    fn given_before(&self) -> GivenBefore {
        self.mixing().lane.inner().lane.given_before()
    }

    fn wants_seek(&self) -> bool {
        self.mixing().lane.inner().lane.wants_seek()
    }

    fn begins(&self, content: bool) {
        let mut mixing = self.mixing();
        // The segment before ends: its encoder gives back what it holds.
        mixing.lane.splice(Segment::Delayed);
        mixing.content = content;
        mixing.lane.inner().lane.begins(content);
    }
}
