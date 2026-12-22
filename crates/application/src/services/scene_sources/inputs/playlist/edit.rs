//! A media playlist edited while it plays (ADR-0295): the file playing
//! goes on from where it is.
//!
//! The helper thread walks the list it was started with, so a changed
//! list, order or loop starts another one at the same moment of the same
//! file. The former player keeps the picture moving until the new one has
//! caught up with the clock ([`Relay`]), so nothing stands still or jumps
//! back meanwhile. A file removed from the list gives way to the next one
//! still listed.

use std::sync::Arc;

use openrecord_domain::source::MediaPlaylist;
use openrecord_media_core::{Timestamp, VideoFrame};

use super::{nanos, NowPlaying, PlaylistPlayer};
use crate::ports::program::VideoFileReader;

/// Longest the former player goes on while the new one catches up, once
/// that one has a picture.
const CATCH_UP_NS: i128 = 1_000_000_000;

/// The former player of an edited list, until the new one took over.
pub(super) struct Relay {
    former: Box<PlaylistPlayer>,
    /// The clock time at which the new one takes over with whatever
    /// picture it has.
    until_ns: i128,
}

/// Where a playlist is.
struct Place {
    position: u64,
    /// How far into that position's file, in nanoseconds.
    into_ns: u64,
    /// Whether the playlist played its last file to the end.
    ended: bool,
}

impl PlaylistPlayer {
    /// Follow `new` settings in place, at clock time `now`. Only a cue
    /// makes the playlist jump; a pause keeps the picture, and any other
    /// edit goes on with the file playing.
    pub(in super::super) fn follow(
        &mut self,
        new: &MediaPlaylist,
        now: Timestamp,
        reader: Option<&Arc<dyn VideoFileReader>>,
    ) {
        if new.cue != self.settings.cue {
            *self = Self::open(new, now, new.cue.position, 0, reader);
            return;
        }
        let same_walk = new.files == self.settings.files
            && new.looping == self.settings.looping
            && new.order == self.settings.order;
        if same_walk {
            self.switch_paused(new.paused, now);
            self.settings = new.clone();
            return;
        }
        let place = self.place(now);
        let kept = self.settings.place_in(place.position, new);
        if !kept.same_file || self.problem.is_some() {
            // What it showed was taken off the list, or nothing played.
            *self = Self::open(new, now, kept.position, 0, reader);
            return;
        }
        let expected = new.item_at(kept.position).map(|item| NowPlaying {
            position: kept.position,
            item,
        });
        let next = kept.position.saturating_add(1);
        if place.ended && new.item_at(next).is_some() {
            *self = Self::open(new, now, next, 0, reader);
        } else if place.ended {
            // Still past the last file: the last picture stays.
            self.switch_paused(new.paused, now);
            self.settings = new.clone();
            if let (Some((playing, _)), Some(expected)) = (&mut self.playing, expected) {
                *playing = expected;
            }
        } else {
            let opened = Self::open(new, now, kept.position, place.into_ns, reader);
            let mut former = std::mem::replace(self, opened);
            former.switch_paused(new.paused, now);
            self.expected = expected;
            // A second edit before the first took over: the one that
            // still has the picture goes on.
            self.relay = if former.frame.is_some() {
                former.relay = None;
                Some(Relay {
                    former: Box::new(former),
                    until_ns: nanos(now) + CATCH_UP_NS,
                })
            } else {
                former.relay.take()
            };
        }
    }

    /// Where the playlist is at clock time `now`.
    fn place(&self, now: Timestamp) -> Place {
        let played = self.played_ns(now);
        let end = self.ending.ended_ns().unwrap_or(u64::MAX);
        let (position, started_ns) = match (self.playing, self.expected) {
            (Some((playing, started_ns)), _) => (playing.position, started_ns),
            (None, Some(expected)) => (expected.position, 0),
            (None, None) => (self.opened_at, 0),
        };
        Place {
            position,
            into_ns: played.min(end).saturating_sub(started_ns),
            ended: played >= end,
        }
    }

    /// The playlist at clock time `now`, as [`place`](Self::place) says
    /// it, for when it is shown again.
    pub(super) fn position_and_time(&self, now: Timestamp) -> (u64, u64) {
        let place = self.place(now);
        (place.position, place.into_ns)
    }

    /// Whether the helper read to the end and left.
    #[cfg(test)]
    pub(in super::super) fn ended(&self) -> bool {
        self.ending.ended_ns().is_some()
    }

    /// Whether the picture shown is the one of the clock's time: the next
    /// one is there and not due yet.
    fn caught_up(&self) -> bool {
        self.frame.is_some() && self.pending.is_some()
    }

    /// The former player, while it still has the picture.
    pub(super) fn former(&self) -> Option<&PlaylistPlayer> {
        self.relay.as_ref().map(|relay| relay.former.as_ref())
    }

    /// The frame of the former player, while it still has the picture.
    pub(super) fn relayed(&self) -> Option<&VideoFrame> {
        self.relay
            .as_ref()
            .and_then(|relay| relay.former.frame.as_ref())
    }

    /// Move the former player to `now`, or let it go once this one took
    /// over; `true` when the picture changed.
    pub(super) fn poll_relay(&mut self, now: Timestamp, changed: bool) -> bool {
        let Some(relay) = &self.relay else {
            return changed;
        };
        let late = self.frame.is_some() && nanos(now) >= relay.until_ns;
        if self.problem.is_some() || self.caught_up() || late {
            self.relay = None;
            return true;
        }
        self.relay
            .as_mut()
            .is_some_and(|relay| relay.former.advance(now))
    }
}
