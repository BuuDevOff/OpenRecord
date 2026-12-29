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
//!
//! A [`Shared`] is the same window over the packet store the program's
//! pipeline already writes ([`StoreHook`]): the replay is one more cursor
//! of it, holds it awake, and stores nothing of its own.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use openrecord_domain::stream::delay::StreamDelay;
use openrecord_media_core::Timestamp;

use super::clip::{InOrder, APART};
use super::{lock, plays_from, rebased, shifted, ReplayError, ReplaySettings};
use crate::ports::clips::ClipStorage;
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{ContainerWriter, TrackConfig, TrackIndex};
use crate::ports::packet_store::{ReplayDisk, ReplayNeed};
use crate::services::clip_storage::MAX_VIDEO_KBPS;
use crate::services::packet_store::hook::{HookError, MoveProgress, StoreHold, StoreHook};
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
            last: None,
            tracks: None,
        }
    }
}

/// What the program's pipeline writes into the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StoredRates {
    /// The video's rate, in kilobits per second: the encoder's own, or a
    /// guess when it keeps a quality
    /// ([`guessed_kbps`](crate::services::clip_storage::guessed_kbps)).
    pub video_kbps: u32,
    /// Video frames per second, rounded up.
    pub frames_per_second: u32,
    /// The tracks stored for the replay alone, in kilobits per second.
    pub extra_kbps: u32,
}

/// What the replay buffer asks of the shared store.
pub(super) fn need(settings: ReplaySettings, rates: StoredRates) -> ReplayNeed {
    ReplayNeed {
        seconds: settings.seconds(),
        max_bytes: settings.max_bytes(),
        extra_kbps: rates.extra_kbps,
        disk: settings.is_on_disk().then_some(ReplayDisk {
            video_kbps: rates.video_kbps.clamp(1, MAX_VIDEO_KBPS),
            frames_per_second: rates.frames_per_second,
            or_memory: true,
        }),
    }
}

/// How much longer than the replay a save's cursor keeps content, in
/// seconds: the store goes on writing while the save reads.
const SAVE_ROOM: u32 = 30;

/// A window left in the store until it is written.
#[derive(Debug, Clone)]
pub(super) struct Stored {
    view: View,
    /// Keep the store on the medium it has meanwhile; none for a store that
    /// was frozen, which is the clip's own.
    holds: Option<Arc<[StoreHold]>>,
}

impl Stored {
    /// How long the window is; `None` when nothing is held.
    pub(super) fn span(&self) -> Option<Duration> {
        self.view.begin().map(|start| start.span)
    }

    /// The bytes of the clip, a header for each packet included; all those
    /// of the store from its start while the store is still written.
    pub(super) fn bytes(&self) -> u64 {
        if self.holds.is_none() {
            let sum = |bytes: &mut u64, visited: Visited<'_>| {
                *bytes += HEADER_LEN as u64 + u64::from(visited.packet.length);
            };
            if let Ok(Some(clip)) = self.view.read(false, sum) {
                return clip.gathered;
            }
        }
        self.view
            .begin()
            .map_or(0, |start| self.view.head.saturating_sub(start.key.position))
    }

    /// Keep the last `length` alone.
    pub(super) fn shorten(&mut self, length: Duration) {
        if self.holds.is_none() {
            let length = nanos(length);
            self.view.last = Some(self.view.last.map_or(length, |last| last.min(length)));
        } else {
            self.view.length = self.view.length.min(nanos(length));
        }
    }

    /// Keep the tracks that have a place in `places`, which are in order.
    pub(super) fn keep(&mut self, places: &[Option<usize>]) {
        if let Some(tracks) = &self.view.tracks {
            self.view.tracks = Some(
                tracks
                    .iter()
                    .zip(places)
                    .filter_map(|(track, place)| place.map(|_| *track))
                    .collect(),
            );
        }
    }

    /// Write the window and return its length.
    pub(super) fn write(&self, writer: &mut dyn ContainerWriter) -> Result<Duration, ReplayError> {
        self.view.write(writer)
    }
}

/// The replay's cursor of the store the program's pipeline writes.
#[derive(Debug)]
pub(super) struct Shared {
    cursor: Arc<Mutex<Cursor>>,
    store: PacketStore,
    hook: Arc<StoreHook>,
    /// Keeps the store awake; dropped after the cursor.
    _hold: StoreHold,
    rates: StoredRates,
    /// The bytes the store missed when it was last given more room.
    short: u64,
    /// The disk refused more room: it is not asked again.
    full: bool,
    /// The store's track of each track of the replay.
    tracks: Arc<[TrackIndex]>,
    /// Nothing before this position belongs to the replay: an earlier
    /// pipeline wrote it.
    from: u64,
    /// Where the pipeline stopped feeding the replay, and the capture time
    /// of its newest record then.
    until: Option<(u64, Option<i64>)>,
}

impl Shared {
    /// A cursor of the store of `hook` that keeps `settings.seconds()`,
    /// for a replay whose tracks are the store's `tracks`, written at
    /// `rates`.
    pub(super) fn new(
        hook: &Arc<StoreHook>,
        settings: ReplaySettings,
        tracks: Vec<TrackIndex>,
        rates: StoredRates,
    ) -> Result<Self, HookError> {
        let hold = hook.hold_replay(need(settings, rates))?;
        let store = hold.store().ok_or_else(|| {
            HookError::Thread("the packet store went to sleep as it was taken".to_owned())
        })?;
        let cursor = store
            .open_cursor(delay_of(settings))
            .map_err(|error| HookError::Thread(error.to_string()))?;
        let stats = store.stats();
        Ok(Self {
            cursor: Arc::new(Mutex::new(cursor)),
            store,
            hook: Arc::clone(hook),
            _hold: hold,
            rates,
            short: stats.short_bytes,
            full: false,
            tracks: tracks.into(),
            from: stats.newest,
            until: None,
        })
    }

    /// Keep what `settings` say from now on. A medium that cannot be made
    /// leaves the one in use.
    pub(super) fn set_settings(&mut self, settings: ReplaySettings) {
        if let Err(error) = self.hook.refit_replay(need(settings, self.rates)) {
            tracing::warn!(%error, "the replay keeps the memory it had");
        }
        self.full = false;
        lock(&self.cursor).set_delay(delay_of(settings));
    }

    /// Give the file on the disk room for the rate the encoder turned out
    /// to have, once the file was too small for the length. A disk that
    /// refuses leaves the file there is, which holds less than asked.
    pub(super) fn grow(&mut self, settings: ReplaySettings) {
        if self.full
            || !matches!(self.storage(), ClipStorage::Disk { .. })
            || self.hook.move_progress() == MoveProgress::Moving
        {
            return;
        }
        let stats = self.store.stats();
        if stats.short_bytes <= self.short || stats.span < Duration::from_secs(1) {
            return;
        }
        self.short = stats.short_bytes;
        let bits = u128::from(stats.held_bytes) * 8;
        let kbps = u32::try_from(bits / stats.span.as_millis().max(1)).unwrap_or(u32::MAX);
        // A quarter more, so that a busier scene still fits.
        let wanted = kbps.max(self.rates.video_kbps);
        let wanted = wanted.saturating_add(wanted / 4).min(MAX_VIDEO_KBPS);
        if wanted <= self.rates.video_kbps {
            return;
        }
        let rates = StoredRates {
            video_kbps: wanted,
            ..self.rates
        };
        let mut larger = need(settings, rates);
        if let Some(disk) = &mut larger.disk {
            disk.or_memory = false;
        }
        match self.hook.refit_replay(larger) {
            Ok(()) => {
                tracing::info!(video_kbps = wanted, "the clips' file is made larger");
                self.rates = rates;
            }
            Err(error) => {
                tracing::warn!(%error, "the clips' file stays as it is and holds less than asked");
                self.full = true;
            }
        }
    }

    /// What the store is sized for.
    pub(super) fn rates(&self) -> StoredRates {
        self.rates
    }

    /// Where a store wanted on the disk is.
    pub(super) fn storage(&self) -> ClipStorage {
        if let Some(why) = self.hook.replay_in_memory() {
            return ClipStorage::Refused(why);
        }
        ClipStorage::Disk {
            bytes: self.store.stats().capacity,
        }
    }

    /// Whether the store may hold more than the memory cap of `settings`.
    pub(super) fn outgrows(&self, settings: ReplaySettings) -> bool {
        self.store.stats().capacity > settings.max_bytes()
    }

    /// The window of `settings` left in the store, read through a cursor of
    /// its own; `None` while nothing is held.
    pub(super) fn stored(
        &self,
        settings: ReplaySettings,
        frame: i64,
    ) -> Result<Option<Stored>, StoreError> {
        let holds = self.hook.hold_as_held();
        let room = settings.seconds().saturating_add(SAVE_ROOM);
        let cursor = self.store.open_cursor(
            StreamDelay::from_seconds(room.min(StreamDelay::MAX_SECONDS))
                .unwrap_or(StreamDelay::MAX),
        )?;
        Ok(self.view(settings, frame).map(|view| Stored {
            view: View {
                cursor: Arc::new(Mutex::new(cursor)),
                ..view
            },
            holds: Some(holds.into()),
        }))
    }

    /// The pipeline feeds the replay no more: the window ends here.
    pub(super) fn detach(&mut self) {
        if self.until.is_none() {
            let newest = self.store.newest_capture().map(|at| at.ticks);
            self.until = Some((self.store.stats().newest, newest));
        }
    }

    /// What a reader needs to find the window of `settings`; `None` while
    /// no keyframe came since the replay began.
    pub(super) fn view(&self, settings: ReplaySettings, frame: i64) -> Option<View> {
        self.source().view(&self.cursor, settings, frame)
    }

    /// What finds the replay in the store, or in a frozen one, without the
    /// buffer's lock.
    pub(super) fn source(&self) -> Source {
        Source {
            store: self.store.clone(),
            tracks: Arc::clone(&self.tracks),
            from: self.from,
            until: self.until,
        }
    }
}

/// Where the replay is in the program's store: see [`Shared`]'s fields.
#[derive(Debug)]
pub(super) struct Source {
    store: PacketStore,
    tracks: Arc<[TrackIndex]>,
    from: u64,
    until: Option<(u64, Option<i64>)>,
}

impl Source {
    /// The window of `settings` in the store as it is now, frozen: the
    /// store goes on without the clip, and the clip without it. `None` when
    /// its medium cannot be frozen.
    ///
    /// # Errors
    ///
    /// [`ReplayError::Empty`] while nothing is held.
    pub(super) fn frozen(
        mut self,
        settings: ReplaySettings,
        frame: i64,
    ) -> Option<Result<Stored, ReplayError>> {
        self.store = self.store.freeze()?;
        let cursor = match self.store.open_cursor(delay_of(settings)) {
            Ok(cursor) => Arc::new(Mutex::new(cursor)),
            Err(error) => return Some(Err(error.into())),
        };
        let view = self.view(&cursor, settings, frame);
        Some(
            view.map(|view| Stored { view, holds: None })
                .ok_or(ReplayError::Empty),
        )
    }

    /// [`Shared::view`], read through `cursor`.
    fn view(
        &self,
        cursor: &Arc<Mutex<Cursor>>,
        settings: ReplaySettings,
        frame: i64,
    ) -> Option<View> {
        let (head, newest) = self.until.unwrap_or_else(|| {
            let newest = self.store.newest_capture().map(|at| at.ticks);
            (self.store.stats().newest, newest)
        });
        let newest = newest?;
        let key = self
            .store
            .keyframe_at_or_before(Timestamp::from_nanos(newest), None)
            .filter(|key| key.position >= self.from)?;
        Some(View {
            store: self.store.clone(),
            cursor: Arc::clone(cursor),
            epoch: key.epoch,
            floor: self.from,
            head,
            end: Some(newest.saturating_add(frame)),
            length: nanos(settings.duration()),
            last: None,
            tracks: Some(Arc::clone(&self.tracks)),
        })
    }
}

/// One packet of a window, as a reader visits it.
pub(super) struct Visited<'a> {
    /// Its track in the replay's tracks.
    pub track: TrackIndex,
    /// The record.
    pub packet: &'a StoredPacket,
    /// Its payload, when the reader asked for it.
    pub payload: Option<Bytes>,
}

/// How the times of a clip start at zero: its window's do, then those of
/// its last seconds.
#[derive(Debug, Clone, Copy)]
pub(super) struct Origin {
    /// The decoding time of the window's keyframe.
    window: Timestamp,
    /// The decoding time of the clip's, from the window's.
    cut: Option<Timestamp>,
}

impl Origin {
    /// Whether audio `packet` plays in the clip.
    pub(super) fn plays(self, packet: &EncodedPacket) -> bool {
        self.takes(packet.pts)
    }

    fn takes(self, pts: Timestamp) -> bool {
        plays_from(pts, self.window)
            && self
                .cut
                .is_none_or(|cut| plays_from(shifted(pts, self.window), cut))
    }

    /// `packet` with the clip's times.
    pub(super) fn rebase(self, packet: EncodedPacket) -> EncodedPacket {
        let packet = rebased(packet, self.window);
        match self.cut {
            Some(cut) => rebased(packet, cut),
            None => packet,
        }
    }
}

/// Where a clip starts in the store, and how long it is.
#[derive(Debug, Clone, Copy)]
struct Start {
    key: KeyframeEntry,
    origin: Origin,
    span: Duration,
}

/// A window read from the store.
pub(super) struct Window<T> {
    /// Its times.
    pub origin: Origin,
    /// From its keyframe to the end of the newest video frame.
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
    /// Only the last nanoseconds of the window, as a clip of it cut by
    /// [`ReplayClip::last`](super::ReplayClip::last) has them.
    last: Option<i64>,
    /// The store's track of each track of the replay; the same when
    /// `None`.
    tracks: Option<Arc<[TrackIndex]>>,
}

impl View {
    /// Bytes of memory the store's medium took so far for the replay: none
    /// while a delay holds it on its own storage.
    pub(super) fn memory(&self, max_bytes: u64) -> u64 {
        let stats = self.store.stats();
        if self.tracks.is_some() && stats.capacity != max_bytes {
            return 0;
        }
        stats.allocated
    }

    /// The replay's track of the store's track `stored`, if it has it.
    fn track_of(&self, stored: TrackIndex) -> Option<TrackIndex> {
        match &self.tracks {
            Some(tracks) => tracks.iter().position(|track| *track == stored),
            None => Some(stored),
        }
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

    /// The window's last `length` alone.
    pub(super) fn last(mut self, length: Option<Duration>) -> Self {
        self.last = length.map(nanos);
        self
    }

    /// Where the clip starts. Its last seconds are counted in decoding time
    /// from the window's keyframe, as the times of a file are: a capture
    /// time holds how late its packet reached the store as well.
    fn begin(&self) -> Option<Start> {
        let window = self.start()?;
        let end = self.end.unwrap_or(window.capture.ticks);
        let span = end.saturating_sub(window.capture.ticks).max(0);
        let whole = Start {
            key: window,
            origin: Origin {
                window: window.dts,
                cut: None,
            },
            span: Duration::from_nanos(span.unsigned_abs()),
        };
        let Some(from) = self.last.map(|last| span - last).filter(|from| *from > 0) else {
            return Some(whole);
        };
        let mut keys = Vec::new();
        self.store.held_keyframes(&mut keys);
        let cut = keys
            .into_iter()
            .rev()
            .filter(|key| {
                key.epoch == self.epoch && (window.position..self.head).contains(&key.position)
            })
            .map(|key| (key, shifted(key.dts, window.dts)))
            .find(|(_, at)| at.as_nanos().is_ok_and(|at| at <= from));
        Some(match cut {
            Some((key, at)) if key.position > window.position => Start {
                key,
                origin: Origin {
                    cut: Some(at),
                    ..whole.origin
                },
                span: whole.span.saturating_sub(Duration::from_nanos(
                    at.as_nanos().unwrap_or(0).unsigned_abs(),
                )),
            },
            _ => whole,
        })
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
        let mut visit = |gathered: &mut T, visited: Visited<'_>| {
            visit(gathered, visited);
            Ok::<(), StoreError>(())
        };
        let mut last = None;
        for _ in 0..ATTEMPTS {
            let Some(start) = self.begin() else {
                return Ok(None);
            };
            let mut gathered = T::default();
            match self.read_from(&mut cursor, &start, payloads, &mut gathered, &mut visit) {
                Ok(true) => {
                    return Ok(Some(Window {
                        origin: start.origin,
                        span: start.span,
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

    /// Write the window into `writer` as it is read, in decoding time
    /// order, and return its length. It starts at a later keyframe when the
    /// store let the first one go before anything was written.
    fn write(&self, writer: &mut dyn ContainerWriter) -> Result<Duration, ReplayError> {
        let mut cursor = lock(&self.cursor);
        for _ in 0..ATTEMPTS {
            let Some(start) = self.begin() else {
                break;
            };
            let mut order = InOrder::new(&mut *writer, start.origin);
            let read = self.read_from(
                &mut cursor,
                &start,
                true,
                &mut order,
                &mut |order: &mut InOrder<'_>, visited: Visited<'_>| match visited.payload {
                    Some(payload) => Ok(order.push(visited.track, visited.packet.packet(payload))?),
                    None => Ok(()),
                },
            );
            match read {
                Ok(true) => {
                    order.write_until(i64::MAX)?;
                    return Ok(start.span);
                }
                Ok(false) => {}
                Err(ReplayError::Store(StoreError::Overrun { .. })) if !order.wrote => {}
                Err(error) => return Err(error),
            }
        }
        Err(ReplayError::Empty)
    }

    /// One read of the window from `start`; `false` when its keyframe was
    /// let go before the cursor reached it.
    fn read_from<T, E: From<StoreError>>(
        &self,
        cursor: &mut Cursor,
        start: &Start,
        payloads: bool,
        gathered: &mut T,
        visit: &mut impl FnMut(&mut T, Visited<'_>) -> Result<(), E>,
    ) -> Result<bool, E> {
        let key = start.key;
        if key.dts.as_nanos().is_err() {
            return Ok(false);
        }
        // Audio that plays after the keyframe may be stored a little
        // before it: start at the keyframe before, or at the oldest record
        // when there is none after the floor. Inside the window, as far
        // before as audio may wait for its video.
        let ahead = if start.origin.cut.is_some() { APART } else { 1 };
        let before = Timestamp::from_nanos(key.capture.ticks.saturating_sub(ahead));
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
        // After packets the store had to leave out, the video goes on at a
        // keyframe.
        let mut wait_for_key = false;
        while cursor.position() < self.head {
            let read = if payloads {
                cursor.next(&mut buffer)?
            } else {
                cursor.skip()?
            };
            let packet = match read {
                Read::Packet(packet) => packet,
                Read::Pending => break,
                Read::Gap(gap) => {
                    wait_for_key |= gap.position >= key.position;
                    continue;
                }
                Read::Epoch(_) => continue,
            };
            if packet.position < self.floor || packet.epoch != self.epoch {
                continue;
            }
            let Some(track) = self.track_of(packet.track) else {
                continue;
            };
            let wanted = if track == 0 {
                wait_for_key &= !packet.is_keyframe;
                packet.position >= key.position && !wait_for_key
            } else {
                start.origin.takes(packet.pts)
            };
            if !wanted {
                continue;
            }
            let payload = payloads.then(|| Bytes::from(std::mem::take(&mut buffer)));
            visit(
                gathered,
                Visited {
                    track,
                    packet: &packet,
                    payload,
                },
            )?;
        }
        Ok(true)
    }
}
