//! What the controller reads and where it sends what it plays.
//!
//! [`DelaySource`] is the packet store as the controller needs it: a
//! keyframe index and readers. The shared store of 17.2a is one
//! ([`super::store_source`]); the tests use a store of their own. Two
//! readers serve a destination: the cursor of the delayed content and the
//! one of the Replay Loop.
//!
//! [`DelayLane`] is the destination as the controller sees it: the leak
//! guard (17.6a), the output timeline (17.4a), the prepared slate (17.6c)
//! and the lane (17.4c) behind one interface, so that each can be wired
//! or swapped without the controller. The controller tells the lane every
//! change of the protection before the first packet it plays under it, so
//! a guard behind [`DelayLane::protect`] always holds the protection the
//! controller plays to.

use openrecord_domain::stream::delay::StreamDelay;

use crate::services::delay_cinema::retimer::Retiming;
use crate::services::delay_flashback::skip::SkipJump;
use crate::services::delay_protection::guard::ActiveProtection;

/// A stored video keyframe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keyframe<E> {
    /// Its position in the store; positions only grow.
    pub position: u64,
    /// The encoder session it belongs to.
    pub epoch: E,
    /// Its capture time on the media clock, in nanoseconds.
    pub capture_ns: i64,
}

/// A stored packet, read by a [`SourceReader`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceItem<P, E> {
    /// Its position in the store.
    pub position: u64,
    /// The encoder session it belongs to.
    pub epoch: E,
    /// Its capture time on the media clock, in nanoseconds.
    pub capture_ns: i64,
    /// Whether it is a video packet.
    pub is_video: bool,
    /// Whether it is a video keyframe.
    pub is_keyframe: bool,
    /// The packet, as the lane takes it.
    pub packet: P,
}

impl<P, E: Copy> SourceItem<P, E> {
    /// The keyframe this item is, if it is one.
    pub fn keyframe(&self) -> Option<Keyframe<E>> {
        (self.is_video && self.is_keyframe).then_some(Keyframe {
            position: self.position,
            epoch: self.epoch,
            capture_ns: self.capture_ns,
        })
    }
}

/// What a reader read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceRead<P, E> {
    /// Nothing newer is stored yet.
    Pending,
    /// A packet.
    Item(SourceItem<P, E>),
    /// Packets the store had to drop here (the hand-off was full).
    Gap {
        /// The gap record's position.
        position: u64,
        /// Capture time of the first packet dropped, in nanoseconds.
        capture_ns: i64,
    },
}

/// Why a reader could not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceError {
    /// The store let go of the reader's position.
    Overrun {
        /// The position the reader stood at.
        position: u64,
    },
    /// The record at the position does not check out.
    Corrupt {
        /// The record's position.
        position: u64,
    },
    /// The store's medium failed.
    Failed,
}

/// The packet store as the controller reads it.
pub trait DelaySource {
    /// What a packet is handed to the lane as.
    type Packet;
    /// An encoder session.
    type Epoch: Copy + Eq + std::fmt::Debug;
    /// A reader of the store.
    type Reader: SourceReader<Packet = Self::Packet, Epoch = Self::Epoch>;

    /// A new reader, at the newest position.
    ///
    /// # Errors
    ///
    /// [`SourceError::Failed`] when the store cannot give one.
    fn open_reader(&self) -> Result<Self::Reader, SourceError>;

    /// The latest held keyframe captured at or before `at_ns`, of `epoch`
    /// if one is given: never a newer one.
    fn keyframe_at_or_before(
        &self,
        at_ns: i64,
        epoch: Option<Self::Epoch>,
    ) -> Option<Keyframe<Self::Epoch>>;

    /// The oldest held keyframe at or after `position`, of `epoch` if one
    /// is given.
    fn keyframe_from(
        &self,
        position: u64,
        epoch: Option<Self::Epoch>,
    ) -> Option<Keyframe<Self::Epoch>>;
}

/// One reader of the store.
pub trait SourceReader {
    /// What a packet is handed to the lane as.
    type Packet;
    /// An encoder session.
    type Epoch;

    /// The position the next read starts at.
    fn position(&self) -> u64;

    /// Go to `keyframe`. If the store no longer holds it, the next read
    /// fails with [`SourceError::Overrun`].
    fn seek(&mut self, keyframe: &Keyframe<Self::Epoch>);

    /// Go past the newest record: read only what comes next.
    fn seek_newest(&mut self);

    /// Read the next record.
    ///
    /// # Errors
    ///
    /// Why the record cannot be read; the reader must seek to go on.
    fn next(&mut self) -> Result<SourceRead<Self::Packet, Self::Epoch>, SourceError>;

    /// Ask the store to keep content `delay` behind the newest for this
    /// reader (retention follows the largest such delay).
    fn retain(&mut self, delay: StreamDelay);
}

/// What content a packet handed to the lane holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Content {
    /// The delayed stream.
    Delayed,
    /// A Replay Loop of content already broadcast, as filler.
    Replay,
}

/// What a new segment of the output plays; the timeline splices at its
/// first packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Segment {
    /// The delayed stream from a keyframe.
    Delayed,
    /// A Replay Loop from a keyframe.
    Replay,
    /// The emergency slate.
    Slate,
    /// The clip the user chose to fill a delay, looped as the slate is.
    Clip,
    /// Content decoded and encoded again: a replay with its sign or in slow
    /// motion, or a catch-up at a higher speed.
    Retimed,
}

/// A change of the protection, which the lane's leak guard follows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProtectionChange {
    /// Protection on: content captured at or after `boundary_ns` leaves no
    /// earlier than its capture time plus `delay`.
    Activate {
        /// The protection boundary `T_a`, in nanoseconds.
        boundary_ns: i64,
        /// The delay.
        delay: StreamDelay,
    },
    /// The delay raised at the command, the boundary kept.
    Raise(StreamDelay),
    /// The delay lowered on the user's confirmed command; 0 turns
    /// protection off.
    Lower(StreamDelay),
}

/// Why the lane did not take a packet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LaneRefusal {
    /// The lane's queue is full: the packet is offered again later.
    Full,
    /// The leak guard refused the packet: protection was violated.
    Refused,
}

/// Where content played at another speed stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetimeUntil {
    /// Before the keyframe at this position.
    Position(u64),
    /// At the last keyframe that leaves the output at least `target_ns`
    /// behind the capture, `lag_ns` behind being where it begins.
    Lag {
        /// The delay when it begins, in nanoseconds.
        lag_ns: i64,
        /// The delay to reach, in nanoseconds.
        target_ns: i64,
    },
}

/// What content played at another speed does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RetimeStep {
    /// It is played up to the time asked.
    Playing,
    /// It ended `length_ns` after it began; the stored content goes on at
    /// the keyframe at `resume`.
    Ended {
        /// The keyframe's position.
        resume: u64,
        /// How long it played.
        length_ns: i64,
    },
    /// It cannot go on: stored packets must play instead.
    Failed,
}

/// The destination as the controller sees it; see the module
/// documentation.
pub trait DelayLane<P> {
    /// Follow a change of the protection.
    fn protect(&mut self, change: ProtectionChange);

    /// The next packets begin a new segment of `segment`.
    fn splice(&mut self, segment: Segment);

    /// Send `packet`, captured at `capture_ns`, at `now_ns`.
    ///
    /// # Errors
    ///
    /// The packet back, with why the lane did not take it.
    fn send(
        &mut self,
        packet: P,
        content: Content,
        capture_ns: i64,
        now_ns: i64,
    ) -> Result<(), (P, LaneRefusal)>;

    /// Whether the emergency slate is prepared for this connection.
    fn slate_ready(&self) -> bool;

    /// Play the slate, or the user's clip in a [`Segment::Clip`], up to
    /// `until_ns`.
    fn slate(&mut self, until_ns: i64);

    /// Whether the clip the user chose to fill a delay is prepared for this
    /// connection. By default there is none.
    fn clip_ready(&self) -> bool {
        false
    }

    /// Begin to make the content from the keyframe at `start` on, played
    /// as `retiming` says, until `until`, held `behind` the newest content.
    /// Whether it could begin; by default nothing here plays content at
    /// another speed. Nothing is sent before a [`Segment::Retimed`].
    fn retime(
        &mut self,
        start: u64,
        until: RetimeUntil,
        retiming: Retiming,
        behind: StreamDelay,
    ) -> bool {
        let _ = (start, until, retiming, behind);
        false
    }

    /// Whether enough of it is made to begin; `None` once it failed or when
    /// there is none.
    fn retimed_ready(&self) -> Option<bool> {
        None
    }

    /// Send what is due `played_ns` after it began, at `now_ns`.
    fn retimed(&mut self, played_ns: i64, now_ns: i64) -> RetimeStep {
        let _ = (played_ns, now_ns);
        RetimeStep::Failed
    }

    /// Let go of content being played at another speed.
    fn drop_retimed(&mut self) {}

    /// Nothing can play: send nothing until the next splice.
    fn suspend(&mut self);

    /// The output ended: close the destination's stream. The protection
    /// ends with it; the next stream is given its own.
    fn end(&mut self);
}

/// What the controller asks a [`DelayDirector`] for a replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplayAsk<E> {
    /// The connection's encoder session.
    pub epoch: E,
    /// Capture time of the first content not played yet, in nanoseconds:
    /// nothing from it on may be replayed.
    pub hold_ns: i64,
    /// Capture time from which the content is the stream's, in nanoseconds:
    /// nothing before it was ever public.
    pub public_from_ns: i64,
    /// The protection in force.
    pub protection: Option<ActiveProtection>,
    /// Now, in nanoseconds.
    pub now_ns: i64,
}

/// What the controller asks a [`DelayDirector`] while it catches up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkipAsk<E> {
    /// The connection's encoder session.
    pub epoch: E,
    /// The position played next.
    pub next_position: u64,
    /// The delay now, in nanoseconds.
    pub lag_ns: i64,
    /// The delay to reach.
    pub target: StreamDelay,
}

/// Chooses what a destination replays and jumps over (Smart Flashback and
/// Smart Skip, `TASK.md` 17.7a and 17.7c). The controller checks what it
/// answers against the protection all the same, and the leak guard after
/// it.
pub trait DelayDirector<E>: Send + std::fmt::Debug {
    /// Whether it chooses the replays: when it does and finds none, none
    /// plays. Otherwise the controller replays the last moments.
    fn chooses_replays(&self) -> bool;

    /// The first keyframe of the content to replay now and the keyframe
    /// after it, counted as replayed; `None` when nothing qualifies.
    fn replay(&mut self, ask: &ReplayAsk<E>) -> Option<(Keyframe<E>, Keyframe<E>)>;

    /// The latest part of what was captured from `from_ns` up to `to_ns`
    /// that the user lets be replayed, when the controller replays the last
    /// moments itself; `None` for no part of it. By default all of it.
    fn replayable(&self, from_ns: i64, to_ns: i64) -> Option<(i64, i64)> {
        (from_ns < to_ns).then_some((from_ns, to_ns))
    }

    /// Delayed video captured at `capture_ns` was sent.
    fn sent(&mut self, capture_ns: i64);

    /// What is sent next does not follow what was sent last.
    fn cut(&mut self);

    /// The next marked span to jump over, from a keyframe not played yet.
    fn skip(&mut self, ask: &SkipAsk<E>) -> Option<SkipJump<E>>;
}
