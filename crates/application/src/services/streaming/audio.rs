//! Which audio tracks of a stream each destination publishes (TASK.md
//! 6.1j; ADR-0136).
//!
//! A stream's layout lists every audio track the program encodes for it:
//! the streaming mix, each destination's own mix, the VOD track. A
//! destination publishes a selection of them, in its own order: its mix
//! as its first track, then the VOD track. Its connection is opened with
//! a layout of the video and the selected tracks only, and each packet
//! of a selected track reaches it renumbered to its place in the
//! selection; packets of the other tracks never enter its queue. The
//! transport still carries only as many of the selected tracks as it can,
//! from the first.

use std::sync::Arc;

use openrecord_domain::ids::DestinationId;

use crate::ports::streaming::{StreamLayout, StreamPacket, Track};

/// The audio tracks each destination publishes: indices into the
/// stream layout's audio tracks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioSelection {
    /// What a destination not listed publishes. `None`: every audio
    /// track of the layout, in its order.
    pub default: Option<Vec<u8>>,
    /// Destinations with a selection of their own.
    pub destinations: Vec<(DestinationId, Vec<u8>)>,
    /// What a destination publishes in place of the above while a cursor
    /// feeds it: the delayed part of a mix that keeps sources live
    /// (ADR-0243).
    pub delayed: Vec<(DestinationId, Vec<u8>)>,
}

impl AudioSelection {
    /// Every destination publishes every track: the stream's own layout.
    #[must_use]
    pub fn all() -> Self {
        Self::default()
    }

    /// The selection of a stream that feeds the destinations of `fed` from
    /// cursors: each publishes its delayed part, when it has one.
    #[must_use]
    pub fn fed_by_cursors(mut self, fed: &[DestinationId]) -> Self {
        for (destination, selection) in std::mem::take(&mut self.delayed) {
            if fed.contains(&destination) {
                self.destinations.retain(|(id, _)| *id != destination);
                self.destinations.push((destination, selection));
            }
        }
        self
    }

    /// What `destination` publishes; `None` for every track.
    #[must_use]
    pub fn of(&self, destination: DestinationId) -> Option<&[u8]> {
        self.destinations
            .iter()
            .find(|(id, _)| *id == destination)
            .map(|(_, selection)| selection.as_slice())
            .or(self.default.as_deref())
    }

    /// Check every selection against `layout`: each index names one of
    /// its audio tracks, at most once per selection.
    pub(crate) fn check(&self, layout: &StreamLayout) -> Result<(), SelectionProblem> {
        let selections = self
            .default
            .iter()
            .map(|s| (None, s))
            .chain(self.destinations.iter().map(|(id, s)| (Some(*id), s)));
        for (destination, selection) in selections {
            for (at, track) in selection.iter().enumerate() {
                if usize::from(*track) >= layout.audio.len() || selection[..at].contains(track) {
                    return Err(SelectionProblem {
                        destination,
                        track: *track,
                    });
                }
            }
        }
        Ok(())
    }
}

/// An audio selection that names a track the layout lacks, or one track
/// twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SelectionProblem {
    /// The destination; `None` for the default selection.
    pub destination: Option<DestinationId>,
    /// The track.
    pub track: u8,
}

/// The layout one destination publishes and where each of the stream's
/// audio tracks goes in it.
#[derive(Debug, Clone)]
pub(crate) struct LaneAudio {
    /// The video and the selected audio tracks.
    pub layout: Arc<StreamLayout>,
    /// For each audio track of the stream, its index in
    /// [`Self::layout`], or `None` when the destination does not publish
    /// it. Empty: every track keeps its index.
    pub map: Box<[Option<u8>]>,
}

impl LaneAudio {
    /// What a destination publishes from `layout` with `selection`
    /// (checked by [`AudioSelection::check`]).
    pub(crate) fn new(layout: &Arc<StreamLayout>, selection: Option<&[u8]>) -> Self {
        let Some(selection) = selection else {
            return Self {
                layout: Arc::clone(layout),
                map: Box::new([]),
            };
        };
        let mut map = vec![None; layout.audio.len()];
        let mut own = StreamLayout {
            video: layout.video.clone(),
            audio: Vec::with_capacity(selection.len()),
        };
        for (index, track) in selection.iter().enumerate() {
            map[usize::from(*track)] = u8::try_from(index).ok();
            own.audio.push(layout.audio[usize::from(*track)].clone());
        }
        Self {
            layout: Arc::new(own),
            map: map.into_boxed_slice(),
        }
    }

    /// `packet` renumbered for this destination; see [`route`].
    #[cfg(test)]
    fn route(&self, packet: StreamPacket) -> Option<StreamPacket> {
        route(&self.map, packet)
    }
}

/// `packet` renumbered with `map` (see [`LaneAudio::map`]), or `None`
/// when the destination publishes none of the packet's track. A track the
/// stream does not have keeps its index, past every track of the
/// destination, so its queue rejects it as before. Never allocates.
pub(crate) fn route(map: &[Option<u8>], mut packet: StreamPacket) -> Option<StreamPacket> {
    if let Track::Audio(index) = packet.track {
        if let Some(slot) = map.get(usize::from(index)) {
            packet.track = Track::Audio((*slot)?);
        }
    }
    Some(packet)
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use openrecord_media_core::{FrameRate, Timestamp};

    use super::*;
    use crate::ports::encoding::{AudioCodec, EncodedPacket, PacketFraming, VideoCodec};
    use crate::ports::streaming::{AudioTrackInfo, NalFraming, VideoTrackInfo};

    fn layout(tracks: u32) -> Arc<StreamLayout> {
        Arc::new(StreamLayout {
            video: VideoTrackInfo {
                codec: VideoCodec::H264,
                width: 640,
                height: 360,
                frame_rate: FrameRate::FPS_30,
                bitrate_kbps: None,
                decoder_config: Bytes::new(),
                nal_framing: NalFraming::AnnexB,
            },
            audio: (0..tracks)
                .map(|i| AudioTrackInfo {
                    codec: AudioCodec::Aac,
                    sample_rate: 48_000,
                    channels: 2,
                    bitrate_kbps: 100 + i,
                    decoder_config: Bytes::new(),
                })
                .collect(),
        })
    }

    fn audio(index: u8) -> StreamPacket {
        StreamPacket::audio(
            index,
            EncodedPacket {
                video_codec: None,
                framing: PacketFraming::Raw,
                data: Bytes::new(),
                pts: Timestamp::new(0, 1_000),
                dts: Timestamp::new(0, 1_000),
                is_keyframe: true,
            },
        )
    }

    #[test]
    fn a_selection_renumbers_its_tracks_and_drops_the_others() {
        let stream = layout(4);
        let lane = LaneAudio::new(&stream, Some(&[2, 0]));
        let bitrates: Vec<u32> = lane.layout.audio.iter().map(|t| t.bitrate_kbps).collect();
        assert_eq!(bitrates, [102, 100]);
        let routed = |index| lane.route(audio(index)).map(|p| p.track);
        assert_eq!(routed(2), Some(Track::Audio(0)));
        assert_eq!(routed(0), Some(Track::Audio(1)));
        assert_eq!(routed(1), None);
        assert_eq!(routed(3), None);
        // Not a track of the stream: left for the queue to reject.
        assert_eq!(routed(9), Some(Track::Audio(9)));
        let video = StreamPacket::video(audio(0).packet);
        assert_eq!(lane.route(video).map(|p| p.track), Some(Track::Video));

        let every = LaneAudio::new(&stream, None);
        assert!(Arc::ptr_eq(&every.layout, &stream));
        assert_eq!(
            every.route(audio(3)).map(|p| p.track),
            Some(Track::Audio(3))
        );
    }

    #[test]
    fn selections_are_checked_against_the_layout() {
        let stream = layout(2);
        let one = DestinationId::from_raw(1);
        let mut selection = AudioSelection {
            default: Some(vec![0]),
            destinations: vec![(one, vec![1, 0])],
            ..AudioSelection::default()
        };
        selection.check(&stream).unwrap();
        assert_eq!(selection.of(one), Some(&[1, 0][..]));
        assert_eq!(selection.of(DestinationId::from_raw(2)), Some(&[0][..]));
        assert_eq!(AudioSelection::all().of(one), None);

        selection.destinations[0].1 = vec![1, 1];
        assert_eq!(
            selection.check(&stream),
            Err(SelectionProblem {
                destination: Some(one),
                track: 1
            })
        );
        selection.destinations.clear();
        selection.default = Some(vec![2]);
        assert_eq!(
            selection.check(&stream),
            Err(SelectionProblem {
                destination: None,
                track: 2
            })
        );
    }
}
