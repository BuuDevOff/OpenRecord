//! What a plugin is told beside its media: what the computer plays
//! (ADR-0460), the scenes and the actions the user asks for (ADR-0462).
//!
//! The last of each is kept here, so that a new process is told where
//! things stand and changes close together cost one message. What does not
//! fit in the plugin's queue is told at a later poll. An action is an event
//! and is not kept: one the plugin cannot take now is lost.

use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::ports::media_sessions::NowPlaying;
use openrecord_application::ports::scene_names::ScenesNow;
use openrecord_application::services::plugin_actions::{ActionTarget, Offering};

use super::{send, Outbound, Payload, PluginMedia, State};
use crate::protocol::{HostMessage, Playing};

/// How long a clock may ask for no picture before another takes its place.
const CLOCK_GONE: Duration = Duration::from_secs(2);

/// How far two readings of one clock may be from each other.
const SAME_CLOCK: Duration = Duration::from_millis(250);

/// Most bytes of names told at once; the scenes after them are left out, so
/// that the message fits a frame.
const MAX_NAMES_BYTES: usize = 48 * 1024;

/// The clock of the pictures: its time at one instant.
#[derive(Debug, Clone, Copy)]
struct Clock {
    at: Instant,
    time: Duration,
    /// When it last asked for a picture.
    seen: Instant,
}

impl Clock {
    fn time_of(&self, instant: Instant) -> Duration {
        let since = instant.saturating_duration_since(self.at);
        let before = self.at.saturating_duration_since(instant);
        (self.time + since).saturating_sub(before)
    }
}

/// What the process that runs is told.
#[derive(Debug, Default)]
pub(super) struct Told {
    /// The system said what plays.
    known: bool,
    /// What plays, if anything does.
    playing: Option<NowPlaying>,
    playing_sent: bool,
    /// What the process was told last, with its picture.
    last: Option<NowPlaying>,
    scenes: Option<Arc<ScenesNow>>,
    scenes_sent: bool,
    clock: Option<Clock>,
    offering: Option<Offering>,
}

impl Told {
    /// A process starts or ended: it knows nothing, and offers nothing. The
    /// offering goes back to the caller, to be dropped without the lock.
    pub(super) fn forget(&mut self) -> Option<Offering> {
        self.playing_sent = false;
        self.scenes_sent = false;
        self.last = None;
        self.offering.take()
    }

    /// A picture of `time` is asked for `now`.
    pub(super) fn asked_at(&mut self, time: Duration, now: Instant) {
        if let Some(clock) = &mut self.clock {
            if clock.time_of(now).abs_diff(time) < SAME_CLOCK {
                clock.seen = now;
                return;
            }
            // Each view draws on a clock of its own: the one followed stays
            // while it asks.
            if now.saturating_duration_since(clock.seen) < CLOCK_GONE {
                return;
            }
        }
        self.clock = Some(Clock {
            at: now,
            time,
            seen: now,
        });
        if self.playing.as_ref().is_some_and(|playing| playing.playing) {
            self.playing_sent = false;
        }
    }

    /// `playing` as the plugin reads it.
    fn written(&self, playing: &NowPlaying, now: Instant) -> Playing {
        let mut position = playing.position;
        if playing.playing {
            position += now.saturating_duration_since(playing.at);
        }
        if !playing.length.is_zero() {
            position = position.min(playing.length);
        }
        let ms = |time: Duration| u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
        let time = self
            .clock
            .map_or(Duration::ZERO, |clock| clock.time_of(now));
        Playing {
            player: playing.player.clone(),
            title: playing.title.clone(),
            artist: playing.artist.clone(),
            album: playing.album.clone(),
            playing: playing.playing,
            position_ms: ms(position),
            duration_ms: ms(playing.length),
            at_us: u64::try_from(time.as_micros()).unwrap_or(u64::MAX),
        }
    }

    /// The picture to send with `playing`: the one it has, unless it was
    /// sent with the same piece.
    fn art_for(&self, playing: &NowPlaying) -> Option<Arc<[u8]>> {
        let sent = self
            .last
            .as_ref()
            .is_some_and(|last| playing.is_same_piece(last) && playing.art == last.art);
        playing.art.clone().filter(|_| !sent)
    }
}

/// Tell the process that runs what it was not told yet.
pub(super) fn tell(state: &mut State, now: Instant) {
    let State { told, wire, .. } = state;
    let Some(wire) = wire else {
        return;
    };
    if told.known && !told.playing_sent && wire.roles.plays {
        let playing = told.playing.clone();
        let art = playing.as_ref().and_then(|playing| told.art_for(playing));
        let bytes = art.as_ref().map_or(0, |art| art.len());
        let message = HostMessage::NowPlaying {
            playing: playing.as_ref().map(|playing| told.written(playing, now)),
            // At most 4 MiB, as the port gives them.
            art_bytes: u32::try_from(bytes).unwrap_or(0),
        };
        let payload = art.map_or(Payload::None, Payload::Art);
        let outbound = Outbound {
            message,
            payload,
            _queued: None,
            _alone: None,
        };
        if send(&wire.outbound, outbound).is_ok() {
            told.playing_sent = true;
            told.last = playing;
        }
    }
    if let Some(scenes) = told
        .scenes
        .as_ref()
        .filter(|_| wire.roles.reads_scenes && !told.scenes_sent)
    {
        let message = HostMessage::Scenes {
            active: scenes.active.clone(),
            names: those_that_fit(&scenes.names),
        };
        told.scenes_sent = send(&wire.outbound, message.into()).is_ok();
    }
}

/// The first of `names` that fit one message.
fn those_that_fit(names: &[String]) -> Vec<String> {
    let mut left = MAX_NAMES_BYTES;
    names
        .iter()
        .map_while(|name| {
            // Quotes, a comma, and a `\` before what needs one.
            left = left.checked_sub(name.len() * 2 + 3)?;
            Some(name.clone())
        })
        .collect()
}

impl PluginMedia {
    /// Tell the plugin what plays, if it may know and something changed;
    /// kept for its next process.
    pub fn tell_playing(&self, playing: Option<&NowPlaying>) {
        let mut state = self.state();
        let told = &mut state.told;
        let same = match (&told.playing, playing) {
            (None, None) => true,
            (Some(before), Some(playing)) => playing.goes_on_from(before),
            _ => false,
        };
        if told.known && same {
            return;
        }
        told.known = true;
        told.playing = playing.cloned();
        told.playing_sent = false;
        tell(&mut state, Instant::now());
    }

    /// What plays is not watched any more: what was known is let go.
    pub(crate) fn forget_playing(&self) {
        let mut state = self.state();
        state.told.known = false;
        state.told.playing = None;
        state.told.last = None;
    }

    /// Tell the plugin the scenes, if it may know and they changed; kept for
    /// its next process.
    pub fn tell_scenes(&self, scenes: &Arc<ScenesNow>) {
        let mut state = self.state();
        if state.told.scenes.as_ref() == Some(scenes) {
            return;
        }
        state.told.scenes = Some(Arc::clone(scenes));
        state.told.scenes_sent = false;
        tell(&mut state, Instant::now());
    }

    /// Whether a process that is told what plays runs.
    #[must_use]
    pub fn hears_playing(&self) -> bool {
        let state = self.state();
        state.wire.as_ref().is_some_and(|wire| wire.roles.plays)
    }

    /// Whether a process that is told the scenes runs.
    #[must_use]
    pub fn reads_scenes(&self) -> bool {
        let state = self.state();
        state
            .wire
            .as_ref()
            .is_some_and(|wire| wire.roles.reads_scenes)
    }

    /// Keep the actions of the process that runs offered until it ends;
    /// withdrawn at once when none does.
    pub(crate) fn keep_offering(&self, offering: Offering) {
        let mut state = self.state();
        let gone = if state.wire.is_some() {
            state.told.offering.replace(offering)
        } else {
            Some(offering)
        };
        drop(state);
        drop(gone);
    }
}

impl ActionTarget for PluginMedia {
    fn press(&self, action: &str) -> bool {
        let state = self.state();
        let wire = state.wire.as_ref().filter(|wire| wire.roles.acts);
        wire.is_some_and(|wire| {
            let action = action.to_owned();
            send(&wire.outbound, HostMessage::Action { action }.into()).is_ok()
        })
    }
}

#[cfg(test)]
mod tests;
