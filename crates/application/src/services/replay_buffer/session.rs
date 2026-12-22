//! The replay buffer's packet store and its cursor (TASK.md 17.2d,
//! ADR-0121, ADR-0212).
//!
//! A [`Session`] is one store of encoded packets with its only writer and
//! the replay's cursor. The cursor plays at the replay length, so the
//! store's retention keeps that much content (plus the GOP before it) and
//! no more; the store's medium is the memory cap. A [`View`] is what a
//! reader needs to find the replay's window in the store without the
//! buffer's lock: "the last N seconds" start at the latest keyframe at or
//! before the end of the newest video frame minus N, or at the oldest
//! keyframe the store still holds when the cap let that one go.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::Timestamp;

use super::{lock, ReplaySettings};
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{TrackConfig, TrackIndex};
use crate::services::packet_store::{
    Cursor, Epoch, KeyframeEntry, MemoryMedium, PacketStore, Read, StoreError, StoreSettings,
    StoreWriter, StoredPacket, HEADER_LEN,
};

/// Reads of a window that may start again because the writer let its
/// first keyframe go meanwhile.
const ATTEMPTS: usize = 4;

/// The replay length as the delay its cursor plays at.
fn delay_of(settings: ReplaySettings) -> StreamDelay {
    StreamDelay::from_seconds(settings.seconds()).unwrap_or(StreamDelay::MAX)
}

fn nanos(duration: Duration) -> i64 {
    i64::try_from(duration.as_nanos()).unwrap_or(i64::MAX)
}

/// Why a packet was not appended.
#[derive(Debug)]
pub(super) enum Refused {
    /// The GOP being written, or the keyframe alone, does not fit the
    /// cap: what the buffer held is let go until the next keyframe.
    Oversized,
    /// The store refused the record.
    Store,
}

/// The store, its writer and the replay's cursor.
#[derive(Debug)]
pub(super) struct Session {
    store: PacketStore,
    writer: StoreWriter,
    cursor: Arc<Mutex<Cursor>>,
    capacity: u64,
    epoch: Epoch,
    /// Nothing before this position belongs to the replay: an older
    /// encoder session, or a GOP the cap let go.
    floor: u64,
    /// The position of the keyframe that starts the GOP being written,
    /// once one came after the floor.
    gop: Option<u64>,
    /// The decoding time of the first keyframe after the floor: audio
    /// that plays before it never belongs to a window.
    since: Option<i64>,
    /// The position after the newest record.
    head: u64,
    /// Capture time minus decoding time for the video of this encoder
    /// session, so capture times only grow across sessions.
    offset: i64,
    /// Capture time of the newest video packet appended.
    newest: Option<i64>,
}

impl Session {
    /// A store of `settings.max_bytes()` bytes for `tracks`, whose cursor
    /// keeps `settings.seconds()`.
    pub(super) fn new(
        settings: ReplaySettings,
        tracks: &[TrackConfig],
    ) -> Result<Self, StoreError> {
        let capacity = settings.max_bytes();
        let store_settings = StoreSettings::new(
            Duration::ZERO,
            StoreSettings::DEFAULT_MAX_KEYFRAMES,
            StoreSettings::DEFAULT_MAX_CURSORS,
            StoreSettings::DEFAULT_MAX_EPOCHS,
        )?;
        let (store, mut writer) =
            PacketStore::new(Box::new(MemoryMedium::new(capacity)), store_settings);
        let cursor = store.open_cursor(delay_of(settings))?;
        let epoch = writer.begin_epoch(tracks.to_vec())?;
        Ok(Self {
            store,
            writer,
            cursor: Arc::new(Mutex::new(cursor)),
            capacity,
            epoch,
            floor: 0,
            gop: None,
            since: None,
            head: 0,
            offset: 0,
            newest: None,
        })
    }

    /// Go on from `from`: the same capture times for the same decoding
    /// times, for a store that takes over `from`'s window.
    pub(super) fn carry(&mut self, from: &Session) {
        self.offset = from.offset;
        self.newest = from.newest;
    }

    /// The store, for tests that open other cursors on it.
    #[cfg(test)]
    pub(super) fn store(&self) -> &PacketStore {
        &self.store
    }

    /// Whether a GOP was started since the floor.
    pub(super) fn has_gop(&self) -> bool {
        self.gop.is_some()
    }

    /// Whether audio that plays at `presented` (ns) can belong to a
    /// window: a GOP is open and started at or before it.
    pub(super) fn takes_audio(&self, presented: i64) -> bool {
        self.gop.is_some() && self.since.is_some_and(|since| since <= presented)
    }

    /// Play at the replay length of `settings` from now on.
    pub(super) fn set_length(&self, settings: ReplaySettings) {
        lock(&self.cursor).set_delay(delay_of(settings));
    }

    /// A new encoder session whose first video packet decodes at `at`
    /// (ns): a new epoch, and nothing before it belongs to the replay.
    /// Its capture times go on one frame after the newest one.
    pub(super) fn restart(&mut self, tracks: &[TrackConfig], at: i64, frame: i64) {
        if let Ok(epoch) = self.writer.begin_epoch(tracks.to_vec()) {
            self.epoch = epoch;
        }
        self.drop_held();
        self.offset = self
            .newest
            .map_or(0, |newest| newest.saturating_add(frame).saturating_sub(at));
    }

    /// Let go of everything held: nothing before the head belongs to the
    /// replay any more.
    fn drop_held(&mut self) {
        self.floor = self.head;
        self.gop = None;
        self.since = None;
    }

    /// The capture time of a video packet decoding at `at` (ns).
    pub(super) fn video_capture(&self, at: i64) -> i64 {
        at.saturating_add(self.offset)
    }

    /// The capture time of an audio packet: the newest video's, as the
    /// audio reached the buffer then.
    pub(super) fn audio_capture(&self) -> i64 {
        self.newest.unwrap_or(0)
    }

    /// Append `packet` of `track`, captured at `capture` (ns), unless the
    /// GOP it belongs to would not fit the cap; then everything held is
    /// let go until the next keyframe.
    pub(super) fn append(
        &mut self,
        track: TrackIndex,
        packet: &EncodedPacket,
        capture: i64,
    ) -> Result<(), Refused> {
        let video = track == 0;
        let keyframe = video && packet.is_keyframe;
        let size = HEADER_LEN as u64 + packet.data.len() as u64;
        let start = if keyframe { Some(self.head) } else { self.gop };
        if start.is_some_and(|start| self.head + size - start > self.capacity) {
            self.drop_held();
            return Err(Refused::Oversized);
        }
        let position = self
            .writer
            .append(track, packet, Timestamp::from_nanos(capture))
            .map_err(|_| Refused::Store)?;
        self.head = position + size;
        if video {
            self.newest = Some(self.newest.map_or(capture, |newest| newest.max(capture)));
        }
        if keyframe {
            self.gop = Some(position);
            if self.since.is_none() {
                self.since = packet.dts.as_nanos().ok();
            }
        }
        Ok(())
    }

    /// What a reader needs to find the window of `settings` lasting
    /// until the end of the newest video frame, `frame` ns long.
    pub(super) fn view(&self, settings: ReplaySettings, frame: i64) -> View {
        View {
            store: self.store.clone(),
            cursor: Arc::clone(&self.cursor),
            epoch: self.epoch,
            floor: self.floor,
            head: self.head,
            end: self.newest.map(|newest| newest.saturating_add(frame)),
            length: nanos(settings.duration()),
        }
    }
}

/// One packet of a window, as a reader visits it.
pub(super) struct Visited<'a> {
    /// The record.
    pub packet: &'a StoredPacket,
    /// Its payload, when the reader asked for it.
    pub payload: Option<Bytes>,
}

/// A window read from the store.
pub(super) struct Window<T> {
    /// The keyframe it starts at.
    pub key: KeyframeEntry,
    /// From that keyframe to the end of the newest video frame.
    pub span: Duration,
    /// What the visitor gathered.
    pub gathered: T,
}

/// A replay's window in a store, found without the buffer's lock; see
/// the module documentation.
#[derive(Debug, Clone)]
pub(super) struct View {
    store: PacketStore,
    cursor: Arc<Mutex<Cursor>>,
    epoch: Epoch,
    floor: u64,
    head: u64,
    /// Capture time of the end of the newest video frame.
    end: Option<i64>,
    /// The replay length in ns.
    length: i64,
}

impl View {
    /// Bytes of memory the store's medium took so far.
    pub(super) fn memory(&self) -> u64 {
        self.store.stats().allocated
    }

    /// The keyframe the window starts at: the latest one at or before
    /// the end minus the length, or the oldest one held after the floor.
    fn start(&self) -> Option<KeyframeEntry> {
        let end = self.end?;
        let at = Timestamp::from_nanos(end.saturating_sub(self.length));
        let entry = match self.store.keyframe_at_or_before(at, Some(self.epoch)) {
            Some(entry) if entry.position >= self.floor => Some(entry),
            _ => self.store.keyframe_from(self.floor, Some(self.epoch)),
        }?;
        (entry.position < self.head).then_some(entry)
    }

    /// Visit every packet of the window in stored order, with its payload
    /// when `payloads` is set: the video from the window's keyframe on,
    /// and the audio that plays at or after that keyframe, including
    /// audio stored just before it while the GOP before is still held.
    /// `None` when nothing is held.
    ///
    /// When the writer lets the window's first keyframe go during the
    /// read, the read starts again from the window as it is then, with
    /// what `T::default()` gives.
    pub(super) fn read<T: Default>(
        &self,
        payloads: bool,
        mut visit: impl FnMut(&mut T, Visited<'_>),
    ) -> Result<Option<Window<T>>, StoreError> {
        let mut cursor = lock(&self.cursor);
        let mut last = None;
        for _ in 0..ATTEMPTS {
            let Some(key) = self.start() else {
                return Ok(None);
            };
            let mut gathered = T::default();
            match self.read_from(&mut cursor, key, payloads, &mut gathered, &mut visit) {
                Ok(true) => {
                    let end = self.end.unwrap_or(key.capture.ticks);
                    let span = u64::try_from(end.saturating_sub(key.capture.ticks)).unwrap_or(0);
                    return Ok(Some(Window {
                        key,
                        span: Duration::from_nanos(span),
                        gathered,
                    }));
                }
                Ok(false) => {}
                Err(error @ (StoreError::Overrun { .. } | StoreError::Corrupt { .. })) => {
                    last = Some(error);
                }
                Err(error) => return Err(error),
            }
        }
        Err(last.unwrap_or(StoreError::Overrun {
            position: self.floor,
            oldest: self.floor,
        }))
    }

    /// One read of the window from `key`; `false` when `key` was let go
    /// before the cursor reached it.
    fn read_from<T>(
        &self,
        cursor: &mut Cursor,
        key: KeyframeEntry,
        payloads: bool,
        gathered: &mut T,
        visit: &mut impl FnMut(&mut T, Visited<'_>),
    ) -> Result<bool, StoreError> {
        let Ok(key_dts) = key.dts.as_nanos() else {
            return Ok(false);
        };
        // Audio that plays after the keyframe may be stored a little
        // before it: start at the keyframe before, or at the oldest record
        // when there is none after the floor.
        let before = Timestamp::from_nanos(key.capture.ticks.saturating_sub(1));
        match self.store.keyframe_at_or_before(before, Some(self.epoch)) {
            Some(entry) if entry.position >= self.floor => {
                cursor.seek_keyframe_from(entry.position, Some(self.epoch));
            }
            _ => cursor.seek_oldest(),
        }
        if cursor.position() > key.position {
            return Ok(false);
        }
        let mut buffer = Vec::new();
        while cursor.position() < self.head {
            let read = if payloads {
                cursor.next(&mut buffer)?
            } else {
                cursor.skip()?
            };
            let Read::Packet(packet) = read else {
                if read == Read::Pending {
                    break;
                }
                continue;
            };
            if packet.position < self.floor || packet.epoch != self.epoch {
                continue;
            }
            let wanted = if packet.track == 0 {
                packet.position >= key.position
            } else {
                packet.pts.as_nanos().is_ok_and(|pts| pts >= key_dts)
            };
            if !wanted {
                continue;
            }
            let payload = payloads.then(|| Bytes::from(std::mem::take(&mut buffer)));
            visit(
                gathered,
                Visited {
                    packet: &packet,
                    payload,
                },
            );
        }
        Ok(true)
    }
}
