//! The shared packet store of 17.2a as a [`DelaySource`].
//!
//! Each reader is a [`Cursor`] of the store with its own payload buffer.
//! A packet leaves as a [`StorePacket`]: the encoded packet with its
//! payload copied out of the buffer, and its track. The store's epoch
//! records are read through: the controller sees the epoch on every
//! packet. A seek to a keyframe the store no longer holds makes the next
//! read an overrun, never a silent jump to a newer keyframe.

use bytes::Bytes;
use openrecord_domain::stream::delay::StreamDelay;

use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::TrackIndex;
use crate::services::packet_store::{Cursor, Epoch, KeyframeEntry, PacketStore, Read, StoreError};
use openrecord_media_core::Timestamp;

use super::source::{DelaySource, Keyframe, SourceError, SourceItem, SourceRead, SourceReader};

/// Where a packet comes from in the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordOrigin {
    /// The record's position.
    pub position: u64,
    /// The encoder session it was written in.
    pub epoch: Epoch,
    /// Its capture time as the store holds it, whatever the controller
    /// says it is: what the leak guard checks.
    pub capture: Timestamp,
}

/// A packet read from the store, as a lane takes it.
#[derive(Debug, Clone)]
pub struct StorePacket {
    /// The packet's track in its epoch's tracks.
    pub track: TrackIndex,
    /// The packet, its payload copied out of the store.
    pub packet: EncodedPacket,
    /// Its record; `None` for a packet made on the way, as a mix of two
    /// parts is.
    pub origin: Option<RecordOrigin>,
}

/// The packet store as the controller reads it.
#[derive(Debug, Clone)]
pub struct StoreSource {
    store: PacketStore,
}

impl StoreSource {
    /// A source over `store`.
    #[must_use]
    pub fn new(store: PacketStore) -> Self {
        Self { store }
    }
}

fn keyframe(entry: KeyframeEntry) -> Option<Keyframe<Epoch>> {
    Some(Keyframe {
        position: entry.position,
        epoch: entry.epoch,
        capture_ns: entry.capture.as_nanos().ok()?,
    })
}

impl DelaySource for StoreSource {
    type Packet = StorePacket;
    type Epoch = Epoch;
    type Reader = StoreReader;

    fn open_reader(&self) -> Result<StoreReader, SourceError> {
        let cursor = self
            .store
            .open_cursor(StreamDelay::OFF)
            .map_err(|_| SourceError::Failed)?;
        Ok(StoreReader {
            cursor,
            payload: Vec::new(),
            lost: None,
        })
    }

    fn keyframe_at_or_before(&self, at_ns: i64, epoch: Option<Epoch>) -> Option<Keyframe<Epoch>> {
        self.store
            .keyframe_at_or_before(Timestamp::from_nanos(at_ns), epoch)
            .and_then(keyframe)
    }

    fn keyframe_from(&self, position: u64, epoch: Option<Epoch>) -> Option<Keyframe<Epoch>> {
        self.store.keyframe_from(position, epoch).and_then(keyframe)
    }
}

/// One reader of the store: a cursor and its payload buffer.
#[derive(Debug)]
pub struct StoreReader {
    cursor: Cursor,
    payload: Vec<u8>,
    /// A keyframe sought that the store no longer held.
    lost: Option<u64>,
}

impl SourceReader for StoreReader {
    type Packet = StorePacket;
    type Epoch = Epoch;

    fn position(&self) -> u64 {
        self.lost.unwrap_or_else(|| self.cursor.position())
    }

    fn seek(&mut self, keyframe: &Keyframe<Epoch>) {
        let found = self
            .cursor
            .seek_keyframe_from(keyframe.position, Some(keyframe.epoch));
        self.lost = (found.map(|entry| entry.position) != Some(keyframe.position))
            .then_some(keyframe.position);
    }

    fn seek_newest(&mut self) {
        self.lost = None;
        self.cursor.seek_newest();
    }

    fn next(&mut self) -> Result<SourceRead<StorePacket, Epoch>, SourceError> {
        if let Some(position) = self.lost {
            return Err(SourceError::Overrun { position });
        }
        loop {
            let read = self
                .cursor
                .next(&mut self.payload)
                .map_err(|error| match error {
                    StoreError::Overrun { position, .. } => SourceError::Overrun { position },
                    StoreError::Corrupt { position } => SourceError::Corrupt { position },
                    _ => SourceError::Failed,
                })?;
            return Ok(match read {
                Read::Pending => SourceRead::Pending,
                Read::Epoch(_) => continue,
                Read::Gap(gap) => SourceRead::Gap {
                    position: gap.position,
                    capture_ns: gap.capture.as_nanos().map_err(|_| SourceError::Corrupt {
                        position: gap.position,
                    })?,
                },
                Read::Packet(stored) => SourceRead::Item(SourceItem {
                    position: stored.position,
                    epoch: stored.epoch,
                    capture_ns: stored
                        .capture
                        .as_nanos()
                        .map_err(|_| SourceError::Corrupt {
                            position: stored.position,
                        })?,
                    is_video: stored.video_codec.is_some(),
                    is_keyframe: stored.is_keyframe,
                    packet: StorePacket {
                        track: stored.track,
                        packet: stored.packet(Bytes::copy_from_slice(&self.payload)),
                        origin: Some(RecordOrigin {
                            position: stored.position,
                            epoch: stored.epoch,
                            capture: stored.capture,
                        }),
                    },
                }),
            });
        }
    }

    fn retain(&mut self, delay: StreamDelay) {
        self.cursor.set_delay(delay);
    }
}
