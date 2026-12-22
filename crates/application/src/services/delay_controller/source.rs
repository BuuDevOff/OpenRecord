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

    /// Play the slate up to `until_ns`.
    fn slate(&mut self, until_ns: i64);

    /// Nothing can play: send nothing until the next splice.
    fn suspend(&mut self);

    /// The output ended: close the destination's stream. The protection
    /// ends with it; the next stream is given its own.
    fn end(&mut self);
}
