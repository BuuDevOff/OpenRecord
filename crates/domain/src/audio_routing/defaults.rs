//! The routings a profile can start with (TASK.md 6.1b, 6.1e; ADR-0471).
//!
//! Both hold one input, "Desktop Audio" (loopback of the default
//! playback endpoint; no microphone is ever added by default, ADR-0019),
//! and a stereo Master bus fed by it, feeding Track 1, and streamed. Every
//! track is stereo and recorded in AAC-LC at 160 kbit/s; Track 1 is the
//! default playback track.
//!
//! - [`single_track_document`]: one track, "Track 1". What a profile
//!   without a stored routing starts with (ADR-0471): every source goes
//!   to the Master bus, so everything is on that one track.
//! - [`default_document`]: six tracks, "Track 1" to "Track 6", tracks 2
//!   to 6 empty and ready for per-source mixes. What a profile started
//!   with before ADR-0471; a stored routing that holds it is kept as it
//!   is.
//!
//! Tracks take the first identifiers, so they are tracks 1 to 6 like the
//! engine's default plan.

use openrecord_media_core::ChannelLayout;

use super::ids::{BusId, ConnectionId, InputId};
use super::limits::{DEFAULT_TRACKS, STARTING_TRACKS};
use super::model::{
    Bus, BusKind, Connection, Input, InputKind, Language, NodeRef, Point, Rgb, RoutingDocument,
    Strip, TapPoint, Track,
};
use super::monitoring::MonitorMode;
use super::routes::{MixRef, RecordingTrack, TrackEncoding};
use crate::ids::AudioTrackId;

/// Colours of the default tracks, in order, cycled after the sixth.
pub const TRACK_COLORS: [Rgb; 6] = [
    Rgb::new(0x4F, 0x8C, 0xFF),
    Rgb::new(0x2B, 0xB6, 0x73),
    Rgb::new(0xF5, 0xA6, 0x23),
    Rgb::new(0xE5, 0x48, 0x4D),
    Rgb::new(0x9B, 0x6B, 0xFF),
    Rgb::new(0x12, 0xB5, 0xCB),
];

/// Colour of the Master bus.
pub const MASTER_COLOR: Rgb = Rgb::new(0xE6, 0xE8, 0xEE);

/// A new stereo track named `name`, with the colour for position
/// `index`.
#[must_use]
pub fn new_track(id: AudioTrackId, name: impl Into<String>, index: usize) -> Track {
    Track {
        id,
        name: name.into(),
        color: TRACK_COLORS[index % TRACK_COLORS.len()],
        layout: ChannelLayout::Stereo,
        language: Language::UNDETERMINED,
        metadata: Vec::new(),
        strip: Strip::default(),
    }
}

/// The six-track document described in the module documentation.
#[must_use]
pub fn default_document() -> RoutingDocument {
    document_of(DEFAULT_TRACKS)
}

/// The one-track document described in the module documentation: what a
/// profile without a stored routing starts with.
#[must_use]
pub fn single_track_document() -> RoutingDocument {
    document_of(STARTING_TRACKS)
}

/// Desktop Audio into Master into Track 1, with `tracks` recorded tracks.
fn document_of(tracks: usize) -> RoutingDocument {
    let mut document = RoutingDocument::empty();
    for index in 0..tracks {
        let id = AudioTrackId::from_raw(document.allocate_id());
        document
            .tracks
            .push(new_track(id, format!("Track {}", index + 1), index));
    }
    let desktop = InputId::from_raw(document.allocate_id());
    document.inputs.push(Input {
        id: desktop,
        name: "Desktop Audio".into(),
        kind: InputKind::DefaultLoopback,
        trim: Input::UNITY_TRIM,
        strip: Strip::default(),
        monitor: MonitorMode::Off,
        sync_offset_ms: 0,
        color: None,
    });
    let master = BusId::from_raw(document.allocate_id());
    document.buses.push(Bus {
        id: master,
        name: "Master".into(),
        kind: BusKind::Master,
        layout: ChannelLayout::Stereo,
        color: MASTER_COLOR,
        strip: Strip::default(),
    });
    let first = document.tracks[0].id;
    for (from, to) in [
        (NodeRef::Input(desktop), NodeRef::Bus(master)),
        (NodeRef::Bus(master), NodeRef::Track(first)),
    ] {
        let id = ConnectionId::from_raw(document.allocate_id());
        document.connections.push(Connection {
            id,
            from,
            to,
            gain: 1.0,
            muted: false,
            tap: TapPoint::PostFader,
            map: None,
        });
    }
    document.routes.recording = document
        .tracks
        .iter()
        .map(|track| RecordingTrack {
            track: track.id,
            encoding: TrackEncoding::default(),
        })
        .collect();
    document.routes.default_playback = Some(first);
    document.routes.streaming = Some(MixRef::Bus(master));
    document.editor.positions = vec![
        (NodeRef::Input(desktop), Point { x: 0.0, y: 0.0 }),
        (NodeRef::Bus(master), Point { x: 320.0, y: 0.0 }),
    ];
    for (row, track) in document.tracks.iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let y = row as f32 * 64.0;
        document
            .editor
            .positions
            .push((NodeRef::Track(track.id), Point { x: 640.0, y }));
    }
    document
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_routing::validate::validate;

    #[test]
    fn six_recorded_tracks_master_into_track_one_and_desktop_audio_only() {
        let document = default_document();
        validate(&document).unwrap();
        assert_eq!(document.tracks.len(), 6);
        let ids: Vec<u64> = document.tracks.iter().map(|t| t.id.get()).collect();
        assert_eq!(ids, [1, 2, 3, 4, 5, 6]);
        assert_eq!(document.tracks[0].name, "Track 1");
        assert_eq!(document.tracks[5].name, "Track 6");
        assert!(document
            .tracks
            .iter()
            .all(|t| t.layout == ChannelLayout::Stereo));
        assert_eq!(document.routes.recording.len(), 6);
        assert_eq!(
            document.routes.default_playback,
            Some(AudioTrackId::from_raw(1))
        );

        assert_eq!(document.inputs.len(), 1);
        assert_eq!(document.inputs[0].name, "Desktop Audio");
        assert_eq!(document.inputs[0].kind, InputKind::DefaultLoopback);
        assert!(document.inputs.iter().all(|i| !i.kind.is_capture()));

        let master = document.master().unwrap();
        assert_eq!(master.name, "Master");
        let pairs: Vec<(NodeRef, NodeRef)> = document
            .connections
            .iter()
            .map(|c| (c.from, c.to))
            .collect();
        assert_eq!(
            pairs,
            [
                (
                    NodeRef::Input(document.inputs[0].id),
                    NodeRef::Bus(master.id)
                ),
                (
                    NodeRef::Bus(master.id),
                    NodeRef::Track(AudioTrackId::from_raw(1))
                ),
            ]
        );
        assert_eq!(document.routes.streaming, Some(MixRef::Bus(master.id)));
        assert_eq!(document.routes.destination_mixes.len(), 0);
    }

    #[test]
    fn a_new_profile_has_one_track_that_holds_everything() {
        let document = single_track_document();
        validate(&document).unwrap();
        assert_eq!(document.tracks.len(), 1);
        let track = document.tracks[0].id;
        assert_eq!(track, AudioTrackId::from_raw(1));
        assert_eq!(document.tracks[0].name, "Track 1");
        assert_eq!(document.tracks[0].layout, ChannelLayout::Stereo);
        // That track alone is recorded, and players select it.
        let recorded: Vec<AudioTrackId> =
            document.routes.recording.iter().map(|r| r.track).collect();
        assert_eq!(recorded, [track]);
        assert_eq!(document.routes.default_playback, Some(track));
        assert_eq!(document.routes.vod, None);
        // Desktop Audio alone, never a microphone, into Master into the
        // track; streams carry Master.
        assert_eq!(document.inputs.len(), 1);
        assert_eq!(document.inputs[0].kind, InputKind::DefaultLoopback);
        let master = document.master().unwrap().id;
        let pairs: Vec<(NodeRef, NodeRef)> = document
            .connections
            .iter()
            .map(|c| (c.from, c.to))
            .collect();
        assert_eq!(
            pairs,
            [
                (NodeRef::Input(document.inputs[0].id), NodeRef::Bus(master)),
                (NodeRef::Bus(master), NodeRef::Track(track)),
            ]
        );
        assert_eq!(document.routes.streaming, Some(MixRef::Bus(master)));
        assert_eq!(document.routes.destination_mixes.len(), 0);
        // Every node has its place in the patchbay.
        assert_eq!(document.editor.positions.len(), 3);
    }

    #[test]
    fn the_two_documents_differ_by_their_tracks_only() {
        let (one, six) = (single_track_document(), default_document());
        // The same track: a choice of tracks kept by its identifier, as
        // the Recording page and the clips keep theirs (ADR-0191), still
        // names it.
        assert_eq!(one.tracks[0].id, six.tracks[0].id);
        assert_eq!(one.tracks[0].name, six.tracks[0].name);
        assert_eq!(one.tracks[0].color, six.tracks[0].color);
        assert_eq!(one.inputs[0].name, six.inputs[0].name);
        assert_eq!(one.master().unwrap().name, six.master().unwrap().name);
        assert_eq!(
            one.routes.recording[0].encoding,
            six.routes.recording[0].encoding
        );
    }
}
