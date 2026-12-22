//! Encoded audio that comes out of its encoder before the video it plays
//! with (ADR-0340).
//!
//! A video encoder may hold several frames (a lookahead, pictures in
//! flight) while the audio of those frames is already encoded, so audio
//! reaches the pipeline's outputs ahead of the video. An output that
//! starts at a keyframe cannot place that audio before the keyframe has
//! come out: it is held here meanwhile, per track and bounded.

use std::collections::VecDeque;
use std::time::Duration;

use openrecord_media_core::Timestamp;

use crate::ports::encoding::EncodedPacket;

/// The longest span of audio held per track: more than the 32 frames of
/// the deepest hardware lookahead at 24 fps (1.3 s), with room for the
/// reordering of B-frames and a slow first picture. A track of 32-bit
/// float 7.1 PCM then holds 3 MB, one of AAC 40 kB.
pub(crate) const MAX_LEAD: Duration = Duration::from_secs(2);

/// Most packets held per track, whatever their times say: over five
/// times what two seconds make, as an AAC, FLAC or PCM packet lasts 21 ms
/// or more.
pub(crate) const MAX_LEAD_PACKETS: usize = 512;

/// `a` comes before `b`, exactly, whatever their time bases.
pub(crate) fn before(a: Timestamp, b: Timestamp) -> bool {
    i128::from(a.ticks) * i128::from(b.time_base_hz)
        < i128::from(b.ticks) * i128::from(a.time_base_hz)
}

/// Whether `from` to `to` lasts longer than [`MAX_LEAD`].
fn too_long(from: Timestamp, to: Timestamp) -> bool {
    match (from.as_nanos(), to.as_nanos()) {
        (Ok(from), Ok(to)) => u64::try_from(to.saturating_sub(from))
            .is_ok_and(|span| Duration::from_nanos(span) > MAX_LEAD),
        _ => false,
    }
}

/// The held audio of each track, oldest first.
#[derive(Debug, Default)]
pub(crate) struct AudioLead {
    tracks: Vec<VecDeque<EncodedPacket>>,
}

impl AudioLead {
    /// Hold `packet` of `track`. Returns what no longer fits the bounds,
    /// oldest first: nothing in normal use.
    pub(crate) fn hold(&mut self, track: usize, packet: EncodedPacket) -> Vec<EncodedPacket> {
        if self.tracks.len() <= track {
            self.tracks.resize_with(track + 1, VecDeque::new);
        }
        let held = &mut self.tracks[track];
        let newest = packet.pts;
        held.push_back(packet);
        let mut over = Vec::new();
        while held.len() > MAX_LEAD_PACKETS
            || held
                .front()
                .is_some_and(|oldest| too_long(oldest.pts, newest))
        {
            over.extend(held.pop_front());
        }
        over
    }

    /// The oldest packet of `track`, let go when `wanted` takes its
    /// presentation time.
    pub(crate) fn take_if(
        &mut self,
        track: usize,
        wanted: impl FnOnce(Timestamp) -> bool,
    ) -> Option<EncodedPacket> {
        self.tracks
            .get_mut(track)?
            .pop_front_if(|oldest| wanted(oldest.pts))
    }

    /// How many tracks held something so far.
    pub(crate) fn tracks(&self) -> usize {
        self.tracks.len()
    }

    /// Every packet held, with its track.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (usize, &EncodedPacket)> {
        self.tracks
            .iter()
            .enumerate()
            .flat_map(|(track, held)| held.iter().map(move |packet| (track, packet)))
    }

    /// Let go of everything.
    pub(crate) fn clear(&mut self) {
        self.tracks.clear();
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;

    use super::*;
    use crate::ports::encoding::PacketFraming;

    fn packet(ticks: i64) -> EncodedPacket {
        let at = Timestamp::new(ticks, 48_000);
        EncodedPacket {
            video_codec: None,
            framing: PacketFraming::Raw,
            data: Bytes::new(),
            pts: at,
            dts: at,
            is_keyframe: true,
        }
    }

    fn ticks(packets: &[EncodedPacket]) -> Vec<i64> {
        packets.iter().map(|packet| packet.pts.ticks).collect()
    }

    #[test]
    fn each_track_holds_two_seconds_and_gives_up_its_oldest() {
        let mut lead = AudioLead::default();
        for at in (0..=96_000).step_by(480) {
            assert_eq!(lead.hold(1, packet(at)).len(), 0, "{at}");
        }
        assert_eq!(ticks(&lead.hold(1, packet(96_480))), [0]);
        // Another track has its own room.
        assert_eq!(lead.hold(0, packet(96_480)).len(), 0);
        assert_eq!(lead.iter().count(), 202);
        // A jump lets go of all it leaves behind.
        assert_eq!(lead.hold(1, packet(960_000)).len(), 201);
        assert_eq!(lead.iter().count(), 2);
    }

    #[test]
    fn packets_without_a_length_are_bounded_by_their_number() {
        let mut lead = AudioLead::default();
        let over: usize = (0..600).map(|_| lead.hold(0, packet(7)).len()).sum();
        assert_eq!(over, 600 - MAX_LEAD_PACKETS);
        assert_eq!(lead.iter().count(), MAX_LEAD_PACKETS);
    }

    #[test]
    fn the_oldest_leaves_only_when_wanted() {
        let mut lead = AudioLead::default();
        lead.hold(0, packet(0));
        lead.hold(0, packet(480));
        let end = Timestamp::new(1, 100);
        assert!(lead.take_if(0, |at| before(at, end)).is_some());
        assert!(lead.take_if(0, |at| before(at, end)).is_none());
        assert!(lead.take_if(3, |_| true).is_none(), "an unknown track");
        lead.clear();
        assert_eq!(lead.iter().count(), 0);
    }
}
