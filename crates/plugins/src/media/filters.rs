//! The pictures of sources a plugin filters (ADR-0451).
//!
//! A place is one source a plugin filters. It has one picture on its way at
//! most: the next is refused until the plugin answered.

use std::collections::BTreeMap;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use super::{send, MediaError, Outbound, Payload, PluginMedia};
use crate::protocol::media::filter_bytes;
use crate::protocol::HostMessage;

/// Most sources one plugin filters at once: what bounds the memory of the
/// pictures on their way to it.
pub const MAX_PLACES: usize = 8;

/// A picture the plugin has to answer.
#[derive(Debug)]
struct Handed {
    seq: u64,
    bytes: u32,
    at: Instant,
    /// Somebody still waits for the answer.
    awaited: bool,
    /// The answer, until it is taken.
    filtered: Option<Vec<u8>>,
}

/// The pictures on their way to one plugin and back, by place.
#[derive(Debug, Default)]
pub(super) struct Filters {
    handed: BTreeMap<u32, Handed>,
    /// How often it left a source without its filter by being late. Kept
    /// over the plugin's processes.
    late: u64,
}

impl Filters {
    /// Whether the picture handed over as `seq` is still to come, of
    /// `bytes`.
    pub(super) fn awaits(&self, seq: u64, bytes: u32) -> bool {
        let mut waiting = self.waiting();
        waiting.any(|handed| (handed.seq, handed.bytes) == (seq, bytes))
    }

    /// The picture handed over as `seq` came back; dropped when nobody
    /// waits for it any more.
    pub(super) fn answered(&mut self, seq: u64, filtered: Vec<u8>) {
        let mut handed = self.handed.iter_mut();
        let Some((place, handed)) = handed.find(|(_, handed)| handed.seq == seq) else {
            return;
        };
        if handed.awaited {
            handed.filtered = Some(filtered);
        } else {
            let place = *place;
            self.handed.remove(&place);
        }
    }

    /// Since when the oldest one is waited for.
    pub(super) fn waiting_since(&self) -> Option<Instant> {
        self.waiting().map(|handed| handed.at).min()
    }

    pub(super) fn clear(&mut self) {
        self.handed.clear();
    }

    fn waiting(&self) -> impl Iterator<Item = &Handed> {
        let handed = self.handed.values();
        handed.filter(|handed| handed.filtered.is_none())
    }
}

impl PluginMedia {
    /// Which process of the plugin filters pictures now, `None` when none
    /// does: it does not run, or does not hold `video-filter`.
    #[must_use]
    pub fn filtering(&self) -> Option<u64> {
        let state = self.state();
        let wire = state.wire.as_ref().filter(|wire| wire.roles.filters)?;
        Some(wire.run)
    }

    /// Have the plugin filter `rgba`, a picture of `width` by `height`
    /// pixels of the source `place`, handed over at `time`. Waits at most
    /// `patience`. One picture of a place at a time.
    pub fn filter_picture(
        &self,
        place: u32,
        (width, height): (u32, u32),
        rgba: Vec<u8>,
        time: Duration,
        patience: Duration,
    ) -> Result<Vec<u8>, MediaError> {
        let bytes = filter_bytes(width, height)
            .filter(|bytes| *bytes as usize == rgba.len())
            .ok_or(MediaError::Invalid)?;
        let now = Instant::now();
        let mut state = self.state();
        let wire = state.wire.as_ref().ok_or(MediaError::NotRunning)?;
        if !wire.roles.filters {
            return Err(MediaError::NotTaken);
        }
        let handed = &state.filters.handed;
        if handed.contains_key(&place) || handed.len() >= MAX_PLACES {
            return Err(MediaError::Behind);
        }
        let seq = state.seq + 1;
        send(
            &wire.outbound,
            Outbound {
                message: HostMessage::FilterFrame {
                    seq,
                    instance: place,
                    time_us: u64::try_from(time.as_micros()).unwrap_or(u64::MAX),
                    width,
                    height,
                    bytes,
                },
                payload: Payload::Pixels(rgba),
                _queued: None,
                _alone: None,
            },
        )?;
        state.seq = seq;
        let handed = Handed {
            seq,
            bytes,
            at: now,
            awaited: true,
            filtered: None,
        };
        state.filters.handed.insert(place, handed);
        loop {
            // Another process has none of the pictures of the one before.
            let handed = state.filters.handed.get_mut(&place);
            let Some(handed) = handed.filter(|handed| handed.seq == seq) else {
                return Err(MediaError::NotRunning);
            };
            if let Some(filtered) = handed.filtered.take() {
                state.filters.handed.remove(&place);
                return Ok(filtered);
            }
            let left = patience.saturating_sub(now.elapsed());
            if left.is_zero() {
                handed.awaited = false;
                return Err(MediaError::Behind);
            }
            state = self
                .answered
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Tell the plugin that the source `place` is not filtered any more.
    pub fn end_filter(&self, place: u32) {
        let state = self.state();
        if let Some(wire) = state.wire.as_ref().filter(|wire| wire.roles.filters) {
            let gone = HostMessage::EndFilter { instance: place };
            let _ = send(&wire.outbound, gone.into());
        }
    }

    /// Count a time a source was left without its filter, which was late.
    pub fn missed_filter(&self) {
        self.state().filters.late += 1;
    }

    /// How many of those there were, over every process of the plugin since
    /// Open Record started.
    #[must_use]
    pub fn late_filters(&self) -> u64 {
        self.state().filters.late
    }
}
