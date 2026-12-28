//! What a save writes: a copy of the buffer's window, or the window where
//! it is stored, read as it is written (ADR-0404).

use std::collections::BTreeMap;
use std::fmt;
use std::time::Duration;

use openrecord_media_core::Timestamp;

use super::session::Stored;
use super::{plays_from, rebased, ReplayError, PACKET_OVERHEAD};
use crate::ports::audio_engine::TapId;
use crate::ports::encoding::EncodedPacket;
use crate::ports::muxing::{
    Container, ContainerWriter, MuxError, MuxSink, MuxSummary, MuxingPort, TrackConfig, TrackIndex,
};
use crate::ports::recorder::RecordedTracks;

/// How far apart, in decoding time, the packets of two tracks may be
/// stored: the audio waits for its video at most two seconds.
const APART: i64 = 2_000_000_000;

/// Packets put back in decoding time order while a stored window is read:
/// a couple of seconds of it, never more.
pub(super) struct InOrder<'a> {
    writer: &'a mut dyn ContainerWriter,
    origin: Timestamp,
    waiting: BTreeMap<(i64, bool, u64), (TrackIndex, EncodedPacket)>,
    read: u64,
    newest: i64,
    pub(super) wrote: bool,
}

impl<'a> InOrder<'a> {
    pub(super) fn new(writer: &'a mut dyn ContainerWriter, origin: Timestamp) -> Self {
        Self {
            writer,
            origin,
            waiting: BTreeMap::new(),
            read: 0,
            newest: i64::MIN,
            wrote: false,
        }
    }

    pub(super) fn push(
        &mut self,
        track: TrackIndex,
        packet: EncodedPacket,
    ) -> Result<(), MuxError> {
        let Ok(at) = packet.dts.as_nanos() else {
            return Ok(());
        };
        // The video first at a tie: the file starts on its keyframe.
        self.waiting
            .insert((at, track != 0, self.read), (track, packet));
        self.read += 1;
        self.newest = self.newest.max(at);
        self.write_until(self.newest.saturating_sub(APART))
    }

    /// Write what waits, up to the decoding time `until`.
    pub(super) fn write_until(&mut self, until: i64) -> Result<(), MuxError> {
        while let Some(first) = self.waiting.first_entry() {
            if first.key().0 > until {
                break;
            }
            let (track, packet) = first.remove();
            self.wrote = true;
            self.writer
                .write_packet(track, &rebased(packet, self.origin))?;
        }
        Ok(())
    }
}

/// Where a clip's packets are.
#[derive(Clone)]
enum Body {
    Held(Vec<(TrackIndex, EncodedPacket)>),
    Stored(Stored),
}

/// What the replay buffer held when a save was asked, ready to write.
#[derive(Clone)]
pub struct ReplayClip {
    tracks: Vec<TrackConfig>,
    /// The routing track of each audio track; see
    /// [`ReplayBuffer::name_tracks`].
    taps: Vec<TapId>,
    body: Body,
    duration: Duration,
}

impl fmt::Debug for ReplayClip {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReplayClip")
            .field("tracks", &self.tracks.len())
            .field("packets", &self.packets().len())
            .field("stored", &matches!(self.body, Body::Stored(_)))
            .field("duration", &self.duration)
            .finish_non_exhaustive()
    }
}

impl ReplayClip {
    pub(super) fn held(
        tracks: Vec<TrackConfig>,
        taps: Vec<TapId>,
        packets: Vec<(TrackIndex, EncodedPacket)>,
        duration: Duration,
    ) -> Self {
        Self {
            tracks,
            taps,
            body: Body::Held(packets),
            duration,
        }
    }

    /// The window of `stored`, left where it is.
    pub(super) fn stored(
        tracks: Vec<TrackConfig>,
        taps: Vec<TapId>,
        stored: Stored,
    ) -> Result<Self, ReplayError> {
        Ok(Self {
            tracks,
            taps,
            duration: stored.span().ok_or(ReplayError::Empty)?,
            body: Body::Stored(stored),
        })
    }

    /// The bytes it takes at most, a header for each packet included.
    #[must_use]
    pub fn estimate(&self) -> u64 {
        match &self.body {
            Body::Held(packets) => packets
                .iter()
                .map(|(_, packet)| packet.data.len() as u64 + PACKET_OVERHEAD)
                .sum(),
            Body::Stored(stored) => stored.bytes(),
        }
    }

    /// The tracks, video first.
    pub fn tracks(&self) -> &[TrackConfig] {
        &self.tracks
    }

    /// Every packet with its track, in decoding time order, from zero; none
    /// for a clip that is read as it is written.
    pub fn packets(&self) -> &[(TrackIndex, EncodedPacket)] {
        match &self.body {
            Body::Held(packets) => packets,
            Body::Stored(_) => &[],
        }
    }

    /// Video time from the first keyframe to the end of the last frame.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// The clip with the audio tracks of `chosen` alone, its picture
    /// untouched. A track nobody named goes with every track or with none
    /// of a choice, so a choice never lets a sound through by mistake. The
    /// first track kept is the default one when the usual default is left
    /// out.
    #[must_use]
    pub fn keeping(mut self, chosen: &RecordedTracks) -> Self {
        if chosen.is_all() {
            return self;
        }
        let kept = chosen.kept_positions(&self.taps);
        let mut places = vec![None; self.tracks.len()];
        places[0] = Some(0);
        for (at, old) in kept.iter().enumerate() {
            if let Some(place) = places.get_mut(old + 1) {
                *place = Some(at + 1);
            }
        }
        let mut old = 0;
        self.tracks.retain(|_| {
            old += 1;
            places[old - 1].is_some()
        });
        self.taps = kept.iter().map(|at| self.taps[*at]).collect();
        match &mut self.body {
            Body::Held(packets) => packets.retain_mut(|(track, _)| {
                let place = places.get(*track).copied().flatten();
                if let Some(place) = place {
                    *track = place;
                }
                place.is_some()
            }),
            Body::Stored(stored) => stored.keep(&places),
        }
        let has_default = self
            .tracks
            .iter()
            .any(|track| matches!(track, TrackConfig::Audio(audio) if audio.default));
        if !has_default {
            if let Some(TrackConfig::Audio(first)) = self.tracks.get_mut(1) {
                first.default = true;
            }
        }
        self
    }

    /// The last `length` of the clip, from the keyframe at or before that
    /// moment, as a file starts on one; the whole clip when it is no
    /// longer than that.
    #[must_use]
    pub fn last(mut self, length: Duration) -> Self {
        let Some(from) = self
            .duration
            .checked_sub(length)
            .filter(|from| !from.is_zero())
        else {
            return self;
        };
        let packets = match &mut self.body {
            Body::Held(packets) => packets,
            Body::Stored(stored) => {
                stored.shorten(length);
                self.duration = stored.span().unwrap_or(self.duration);
                return self;
            }
        };
        let from = i64::try_from(from.as_nanos()).unwrap_or(i64::MAX);
        let start = packets.iter().rposition(|(track, packet)| {
            *track == 0 && packet.is_keyframe && packet.dts.as_nanos().is_ok_and(|at| at <= from)
        });
        let Some(key) = start.map(|at| packets[at].1.dts) else {
            return self;
        };
        let Ok(cut) = key.as_nanos() else {
            return self;
        };
        if cut <= 0 {
            return self;
        }
        *packets = std::mem::take(packets)
            .into_iter()
            .filter(|(track, packet)| {
                if *track == 0 {
                    packet.dts.as_nanos().is_ok_and(|at| at >= cut)
                } else {
                    plays_from(packet, key)
                }
            })
            .map(|(track, packet)| (track, rebased(packet, key)))
            .collect();
        self.duration = self
            .duration
            .saturating_sub(Duration::from_nanos(cut.unsigned_abs()));
        self
    }

    /// Write the clip into `sink` as `container` through `muxing`. Returns
    /// the muxer's summary and the video time written.
    ///
    /// # Errors
    ///
    /// Why the store could not be read, the muxer refused the tracks or a
    /// packet, or the sink failed; the sink then holds a partial file.
    pub fn write(
        &self,
        muxing: &dyn MuxingPort,
        container: Container,
        sink: MuxSink,
    ) -> Result<(MuxSummary, Duration), ReplayError> {
        let mut writer = muxing.open(container, self.tracks.clone(), sink)?;
        let duration = match &self.body {
            Body::Held(packets) => {
                for (track, packet) in packets {
                    writer.write_packet(*track, packet)?;
                }
                self.duration
            }
            Body::Stored(stored) => stored.write(writer.as_mut())?,
        };
        Ok((writer.finish()?, duration))
    }
}
