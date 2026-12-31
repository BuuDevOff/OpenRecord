//! Where the program's sound ends, as the editor shows it (ADR-0471): a
//! Recording box and one box per stream channel, each wired from what it
//! carries.
//!
//! The boxes are not nodes of the routing: they draw its
//! [`Routes`](crate::audio_routing::Routes), and a wire made or taken
//! away is a change of the routes, one undo step.
//!
//! - **Recording** takes any number of tracks. A wire from a track means
//!   the track is recorded: each wired track is an audio track of its own
//!   in the file, in the order of the tracks. The last wire cannot be
//!   taken away, since a recording keeps at least one track.
//! - **A stream channel** carries exactly one mix, a track or a bus of
//!   two channels at most. A channel the user never wired carries the
//!   stream mix, like every other one. A second wire into a channel
//!   replaces the first. Taking away the wire a user made gives the
//!   channel the stream mix again; the stream mix itself cannot be taken
//!   away from a channel, only replaced.
//!
//! A channel with a mix of inputs of its own (made in the settings) has
//! no wire: no single box carries what it streams.

use thiserror::Error;

use crate::audio_routing::commands::RoutingCommand;
use crate::audio_routing::encoding::encoding_issues;
use crate::audio_routing::limits::MAX_DESTINATION_MIXES;
use crate::audio_routing::model::{BusKind, NodeRef, RoutingDocument};
use crate::audio_routing::outputs::separation_issues;
use crate::audio_routing::routes::{
    AudioCodecChoice, DestinationMix, MixRef, RecordingTrack, Routes, TrackEncoding,
};
use crate::audio_routing::validate::{validate, RoutingIssue};
use crate::ids::{AudioTrackId, DestinationId};

/// The most channels a mix sent to a platform has.
pub const STREAMED_CHANNELS: u8 = 2;

/// A box where the program's sound ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sink {
    /// The recording: every track wired to it is a track of the file.
    Recording,
    /// A stream channel.
    Channel(DestinationId),
}

/// A wire into a [`Sink`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SinkLink {
    /// The track or the bus it leaves.
    pub from: NodeRef,
    /// The box it enters.
    pub to: Sink,
    /// Whether the user made it. `false` for a channel that carries the
    /// stream mix because nothing else was chosen for it.
    pub own: bool,
}

/// What a new wire does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wiring {
    /// It is added.
    Adds,
    /// It takes the place of the wire from this node: a channel carries
    /// one mix.
    Replaces(NodeRef),
}

/// Why a wire cannot be made or taken away.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum SinkError {
    /// The node does not exist.
    #[error("{0} does not exist")]
    UnknownNode(NodeRef),
    /// Something else than a track wired to the recording.
    #[error("a recording takes tracks only: send this sound to a track first")]
    NotATrack,
    /// Something else than a track or a bus wired to a channel.
    #[error("a channel takes a track or a bus: send this sound to a track first")]
    NotAMix,
    /// A monitoring bus or a device output wired to a channel.
    #[error("a channel cannot carry a monitoring bus or a device output")]
    NotStreamed,
    /// A mix of more than two channels wired to a stream channel.
    #[error("a channel carries two audio channels at most")]
    TooWide,
    /// The wire is there already.
    #[error("these two are already wired")]
    AlreadyWired,
    /// The wire is not there.
    #[error("these two are not wired")]
    NotWired,
    /// The last recorded track.
    #[error("a recording keeps at least one track")]
    LastRecordedTrack,
    /// The stream mix of a channel without a mix of its own.
    #[error("a channel always carries one sound: wire another track to it to replace this one")]
    KeepsStreamMix,
    /// A limit of the document is reached.
    #[error("at most {limit} {what} are allowed")]
    TooMany {
        /// What there are too many of.
        what: &'static str,
        /// The limit.
        limit: usize,
    },
    /// The wire would break a rule of the routing.
    #[error("{0}")]
    Invalid(Box<RoutingIssue>),
}

fn mix_of(node: NodeRef) -> Option<MixRef> {
    match node {
        NodeRef::Bus(id) => Some(MixRef::Bus(id)),
        NodeRef::Track(id) => Some(MixRef::Track(id)),
        _ => None,
    }
}

fn node_of(mix: MixRef) -> NodeRef {
    match mix {
        MixRef::Bus(id) => NodeRef::Bus(id),
        MixRef::Track(id) => NodeRef::Track(id),
    }
}

/// The node `channel` carries and whether the user chose it, or `None`
/// for a mix of inputs of its own and when nothing is streamed.
fn carried(routes: &Routes, channel: DestinationId) -> Option<(NodeRef, bool)> {
    match routes.destination_mix(channel) {
        Some(DestinationMix::Follow(mix)) => Some((node_of(*mix), true)),
        Some(DestinationMix::Custom(_)) => None,
        None => routes.streaming.map(|mix| (node_of(mix), false)),
    }
}

/// Every wire of `document` into the Recording box and into the boxes of
/// `channels`: the recorded tracks in file order, then what each channel
/// carries, in the order given. A node the document lacks has no wire.
#[must_use]
pub fn sink_links(document: &RoutingDocument, channels: &[DestinationId]) -> Vec<SinkLink> {
    let routes = &document.routes;
    let recorded = routes.recording.iter().map(|entry| SinkLink {
        from: NodeRef::Track(entry.track),
        to: Sink::Recording,
        own: true,
    });
    let streamed = channels.iter().filter_map(|channel| {
        let (from, own) = carried(routes, *channel)?;
        Some(SinkLink {
            from,
            to: Sink::Channel(*channel),
            own,
        })
    });
    recorded
        .chain(streamed)
        .filter(|link| document.contains(link.from))
        .collect()
}

/// What a track of `layout` is recorded in when it is first wired to the
/// recording: AAC at its usual bitrate, or Opus when AAC does not take
/// the layout.
fn first_encoding(layout: openrecord_media_core::ChannelLayout) -> TrackEncoding {
    let usual = TrackEncoding::default();
    let codec = if usual.codec.accepts_layout(layout) {
        usual.codec
    } else {
        AudioCodecChoice::Opus
    };
    TrackEncoding {
        codec,
        bitrate_kbps: codec
            .default_bitrate_kbps(layout)
            .unwrap_or(usual.bitrate_kbps),
    }
}

/// The routes with `track` recorded, at its place in the order of the
/// document's tracks.
fn recorded(document: &RoutingDocument, track: AudioTrackId) -> Result<Routes, SinkError> {
    let found = document
        .track(track)
        .ok_or(SinkError::UnknownNode(NodeRef::Track(track)))?;
    let mut routes = document.routes.clone();
    if routes.is_recorded(track) {
        return Err(SinkError::AlreadyWired);
    }
    let position = |id: AudioTrackId| document.tracks.iter().position(|t| t.id == id);
    let rank = position(track);
    let index = routes
        .recording
        .iter()
        .position(|entry| position(entry.track).is_none_or(|other| Some(other) > rank))
        .unwrap_or(routes.recording.len());
    let encoding = first_encoding(found.layout);
    routes
        .recording
        .insert(index, RecordingTrack { track, encoding });
    if routes.default_playback.is_none() {
        routes.default_playback = Some(track);
    }
    Ok(routes)
}

/// The mix `from` is for a channel, when a channel can carry it.
fn streamed(document: &RoutingDocument, from: NodeRef) -> Result<MixRef, SinkError> {
    if !document.contains(from) {
        return Err(SinkError::UnknownNode(from));
    }
    let mix = mix_of(from).ok_or(SinkError::NotAMix)?;
    let layout = match mix {
        MixRef::Bus(id) => {
            let bus = document.bus(id).ok_or(SinkError::UnknownNode(from))?;
            if matches!(bus.kind, BusKind::Monitor | BusKind::Output) {
                return Err(SinkError::NotStreamed);
            }
            bus.layout
        }
        MixRef::Track(id) => {
            document
                .track(id)
                .ok_or(SinkError::UnknownNode(from))?
                .layout
        }
    };
    if layout.channel_count() > STREAMED_CHANNELS {
        return Err(SinkError::TooWide);
    }
    Ok(mix)
}

/// The first issue `after` has that `document` does not: a wire is
/// refused while it is made, before it reaches the routing.
fn new_issue(document: &RoutingDocument, after: &RoutingDocument) -> Option<RoutingIssue> {
    let issues = |document: &RoutingDocument| {
        let mut issues = validate(document).err().unwrap_or_default();
        issues.extend(encoding_issues(document));
        issues.extend(separation_issues(document));
        issues
    };
    let before = issues(document);
    issues(after)
        .into_iter()
        .find(|issue| !before.contains(issue))
}

/// `command`, unless it brings a new issue.
fn checked(
    document: &RoutingDocument,
    command: RoutingCommand,
) -> Result<RoutingCommand, SinkError> {
    let mut trial = document.clone();
    if command.apply(&mut trial).is_ok() {
        if let Some(issue) = new_issue(document, &trial) {
            return Err(SinkError::Invalid(Box::new(issue)));
        }
    }
    Ok(command)
}

/// The command that wires `from` to `to`, and what it does to the wires
/// there.
fn wiring(
    document: &RoutingDocument,
    from: NodeRef,
    to: Sink,
) -> Result<(RoutingCommand, Wiring), SinkError> {
    match to {
        Sink::Recording => {
            if !document.contains(from) {
                return Err(SinkError::UnknownNode(from));
            }
            let NodeRef::Track(track) = from else {
                return Err(SinkError::NotATrack);
            };
            let routes = recorded(document, track)?;
            let command = RoutingCommand::SetRoutes(Box::new(routes));
            Ok((checked(document, command)?, Wiring::Adds))
        }
        Sink::Channel(channel) => {
            let mix = streamed(document, from)?;
            let routes = &document.routes;
            let before = carried(routes, channel);
            if before.is_some_and(|(node, _)| node == from) {
                return Err(SinkError::AlreadyWired);
            }
            let own = routes.destination_mix(channel).is_some();
            if !own && routes.destination_mixes.len() >= MAX_DESTINATION_MIXES {
                return Err(SinkError::TooMany {
                    what: "channel mixes",
                    limit: MAX_DESTINATION_MIXES,
                });
            }
            // The stream mix is what a channel without a choice carries.
            let chosen = (routes.streaming != Some(mix)).then_some(DestinationMix::Follow(mix));
            let command = RoutingCommand::SetDestinationMix {
                destination: channel,
                mix: chosen,
            };
            let wiring = before.map_or(Wiring::Adds, |(node, _)| Wiring::Replaces(node));
            Ok((checked(document, command)?, wiring))
        }
    }
}

/// What wiring `from` to `to` would do.
///
/// # Errors
///
/// Why the wire cannot be made: see [`SinkError`].
pub fn check_wire(
    document: &RoutingDocument,
    from: NodeRef,
    to: Sink,
) -> Result<Wiring, SinkError> {
    wiring(document, from, to).map(|(_, wiring)| wiring)
}

/// Wire `from` to `to`, as one undo step: the track is recorded, or the
/// channel carries `from` in place of what it carried.
///
/// # Errors
///
/// Why the wire cannot be made: see [`SinkError`].
pub fn wire_command(
    document: &RoutingDocument,
    from: NodeRef,
    to: Sink,
) -> Result<RoutingCommand, SinkError> {
    wiring(document, from, to).map(|(command, _)| command)
}

/// Take the wire from `from` to `to` away, as one undo step: the track is
/// no longer recorded (the default playback track moves to the first
/// track still recorded if it was this one), or the channel carries the
/// stream mix again.
///
/// # Errors
///
/// [`SinkError::NotWired`] without that wire,
/// [`SinkError::LastRecordedTrack`] for the only recorded track and
/// [`SinkError::KeepsStreamMix`] for the stream mix of a channel.
pub fn unwire_command(
    document: &RoutingDocument,
    from: NodeRef,
    to: Sink,
) -> Result<RoutingCommand, SinkError> {
    let routes = &document.routes;
    match to {
        Sink::Recording => {
            let NodeRef::Track(track) = from else {
                return Err(SinkError::NotWired);
            };
            let index = routes
                .recording
                .iter()
                .position(|entry| entry.track == track)
                .ok_or(SinkError::NotWired)?;
            if routes.recording.len() < 2 {
                return Err(SinkError::LastRecordedTrack);
            }
            let mut routes = routes.clone();
            routes.recording.remove(index);
            if routes.default_playback == Some(track) {
                routes.default_playback = routes.recording.first().map(|entry| entry.track);
            }
            Ok(RoutingCommand::SetRoutes(Box::new(routes)))
        }
        Sink::Channel(channel) => match carried(routes, channel) {
            Some((node, own)) if node == from => {
                let stream = routes.streaming.map(node_of);
                if !own || stream == Some(from) {
                    return Err(SinkError::KeepsStreamMix);
                }
                Ok(RoutingCommand::SetDestinationMix {
                    destination: channel,
                    mix: None,
                })
            }
            _ => Err(SinkError::NotWired),
        },
    }
}

#[cfg(test)]
mod tests {
    use openrecord_media_core::ChannelLayout;

    use super::*;
    use crate::audio_routing::defaults::{default_document, single_track_document};
    use crate::audio_routing::model::TapPoint;
    use crate::audio_routing::routes::CustomMixEntry;

    const TWITCH: DestinationId = DestinationId::from_raw(1);
    const YOUTUBE: DestinationId = DestinationId::from_raw(2);

    fn add_track(document: &mut RoutingDocument, name: &str) -> NodeRef {
        let add = document.add_track_command(name);
        add.apply(document).unwrap();
        NodeRef::Track(document.tracks.last().unwrap().id)
    }

    fn add_bus(document: &mut RoutingDocument, name: &str, kind: BusKind) -> NodeRef {
        let add = document.add_bus_command(name, kind, ChannelLayout::Stereo);
        add.apply(document).unwrap();
        NodeRef::Bus(document.buses.last().unwrap().id)
    }

    fn wire(document: &mut RoutingDocument, from: NodeRef, to: Sink) -> RoutingCommand {
        let command = wire_command(document, from, to).unwrap();
        command.apply(document).unwrap()
    }

    fn links(document: &RoutingDocument) -> Vec<(NodeRef, Sink, bool)> {
        sink_links(document, &[TWITCH, YOUTUBE])
            .into_iter()
            .map(|link| (link.from, link.to, link.own))
            .collect()
    }

    #[test]
    fn a_new_profile_shows_its_track_recorded_and_master_on_every_channel() {
        let document = single_track_document();
        let track = NodeRef::Track(document.tracks[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        assert_eq!(
            links(&document),
            [
                (track, Sink::Recording, true),
                (master, Sink::Channel(TWITCH), false),
                (master, Sink::Channel(YOUTUBE), false),
            ]
        );
        // Without a channel, the Recording box alone has wires.
        assert_eq!(sink_links(&document, &[]).len(), 1);
    }

    #[test]
    fn a_track_added_by_hand_is_recorded_once_wired_to_the_recording() {
        let mut document = single_track_document();
        let first = document.tracks[0].id;
        let second = add_track(&mut document, "Voice");
        let NodeRef::Track(voice) = second else {
            unreachable!()
        };
        // A new track is not recorded until it is wired.
        assert!(!document.routes.is_recorded(voice));
        assert_eq!(
            check_wire(&document, second, Sink::Recording),
            Ok(Wiring::Adds)
        );
        let undo = wire(&mut document, second, Sink::Recording);
        validate(&document).unwrap();
        let recorded: Vec<AudioTrackId> =
            document.routes.recording.iter().map(|r| r.track).collect();
        assert_eq!(recorded, [first, voice], "each wired track, in order");
        assert_eq!(
            document.routes.recording[1].encoding,
            TrackEncoding::default()
        );
        assert_eq!(document.routes.default_playback, Some(first));
        assert_eq!(
            check_wire(&document, second, Sink::Recording),
            Err(SinkError::AlreadyWired)
        );
        // One undo step.
        undo.apply(&mut document).unwrap();
        assert_eq!(document.routes, {
            let mut fresh = single_track_document();
            add_track(&mut fresh, "Voice");
            fresh.routes
        });
    }

    #[test]
    fn recorded_tracks_keep_the_order_of_the_tracks_whatever_the_order_of_the_wires() {
        let mut document = default_document();
        let ids: Vec<AudioTrackId> = document.tracks.iter().map(|t| t.id).collect();
        for id in [ids[1], ids[3], ids[4]] {
            let unwire = unwire_command(&document, NodeRef::Track(id), Sink::Recording).unwrap();
            unwire.apply(&mut document).unwrap();
        }
        for id in [ids[4], ids[1], ids[3]] {
            wire(&mut document, NodeRef::Track(id), Sink::Recording);
        }
        let recorded: Vec<AudioTrackId> =
            document.routes.recording.iter().map(|r| r.track).collect();
        assert_eq!(recorded, ids);
    }

    #[test]
    fn the_recording_takes_tracks_only_and_keeps_one() {
        let mut document = single_track_document();
        let track = NodeRef::Track(document.tracks[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let input = NodeRef::Input(document.inputs[0].id);
        for node in [master, input] {
            assert_eq!(
                check_wire(&document, node, Sink::Recording),
                Err(SinkError::NotATrack)
            );
            assert_eq!(
                unwire_command(&document, node, Sink::Recording),
                Err(SinkError::NotWired)
            );
        }
        assert_eq!(
            unwire_command(&document, track, Sink::Recording),
            Err(SinkError::LastRecordedTrack)
        );
        let gone = NodeRef::Track(AudioTrackId::from_raw(99));
        assert_eq!(
            check_wire(&document, gone, Sink::Recording),
            Err(SinkError::UnknownNode(gone))
        );
        // With a second recorded track, the first can go, and players
        // select the one that stays.
        let second = add_track(&mut document, "Voice");
        wire(&mut document, second, Sink::Recording);
        let unwire = unwire_command(&document, track, Sink::Recording).unwrap();
        unwire.apply(&mut document).unwrap();
        validate(&document).unwrap();
        let NodeRef::Track(voice) = second else {
            unreachable!()
        };
        assert_eq!(document.routes.default_playback, Some(voice));
        assert_eq!(links(&document)[0], (second, Sink::Recording, true));
    }

    #[test]
    fn a_second_wire_into_a_channel_replaces_the_first() {
        let mut document = single_track_document();
        let track = NodeRef::Track(document.tracks[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let voice = add_track(&mut document, "Voice");
        let twitch = Sink::Channel(TWITCH);

        // The channel carries the stream mix until it is wired.
        assert_eq!(
            check_wire(&document, master, twitch),
            Err(SinkError::AlreadyWired)
        );
        assert_eq!(
            check_wire(&document, track, twitch),
            Ok(Wiring::Replaces(master))
        );
        let first = wire(&mut document, track, twitch);
        assert_eq!(
            document.routes.destination_mix(TWITCH),
            Some(&DestinationMix::Follow(mix_of(track).unwrap()))
        );
        // The other channel still carries the stream mix.
        assert!(links(&document).contains(&(master, Sink::Channel(YOUTUBE), false)));

        // A second track: one wire still, the new one.
        assert_eq!(
            check_wire(&document, voice, twitch),
            Ok(Wiring::Replaces(track))
        );
        wire(&mut document, voice, twitch);
        let into_twitch: Vec<_> = links(&document)
            .into_iter()
            .filter(|(_, to, _)| *to == twitch)
            .collect();
        assert_eq!(into_twitch, [(voice, twitch, true)]);
        assert_eq!(document.routes.destination_mixes.len(), 1);
        validate(&document).unwrap();

        // Wiring the stream mix back leaves the channel without a choice.
        wire(&mut document, master, twitch);
        assert_eq!(document.routes.destination_mix(TWITCH), None);
        assert!(links(&document).contains(&(master, twitch, false)));
        // The first wire undone gives the stream mix back too.
        let mut again = single_track_document();
        add_track(&mut again, "Voice");
        let undo = wire(&mut again, track, twitch);
        undo.apply(&mut again).unwrap();
        assert_eq!(again.routes.destination_mix(TWITCH), None);
        drop(first);
    }

    #[test]
    fn a_wire_taken_away_from_a_channel_gives_it_the_stream_mix_again() {
        let mut document = single_track_document();
        let track = NodeRef::Track(document.tracks[0].id);
        let master = NodeRef::Bus(document.master().unwrap().id);
        let twitch = Sink::Channel(TWITCH);
        assert_eq!(
            unwire_command(&document, master, twitch),
            Err(SinkError::KeepsStreamMix)
        );
        assert_eq!(
            unwire_command(&document, track, twitch),
            Err(SinkError::NotWired)
        );
        wire(&mut document, track, twitch);
        let unwire = unwire_command(&document, track, twitch).unwrap();
        unwire.apply(&mut document).unwrap();
        assert_eq!(document.routes.destination_mix(TWITCH), None);
        assert!(links(&document).contains(&(master, twitch, false)));
    }

    #[test]
    fn a_channel_refuses_what_a_stream_cannot_carry() {
        let mut document = single_track_document();
        let input = NodeRef::Input(document.inputs[0].id);
        let monitor = add_bus(&mut document, "Monitor", BusKind::Monitor);
        let twitch = Sink::Channel(TWITCH);
        assert_eq!(
            check_wire(&document, input, twitch),
            Err(SinkError::NotAMix)
        );
        assert_eq!(
            check_wire(&document, monitor, twitch),
            Err(SinkError::NotStreamed)
        );
        let wide = add_track(&mut document, "Surround");
        let NodeRef::Track(id) = wide else {
            unreachable!()
        };
        let layout = document
            .set_track_layout_command(id, ChannelLayout::FivePointOne)
            .unwrap();
        layout.apply(&mut document).unwrap();
        assert_eq!(check_wire(&document, wide, twitch), Err(SinkError::TooWide));
        // An aux bus is a mix like another.
        let aux = add_bus(&mut document, "Music", BusKind::Aux);
        assert_eq!(
            check_wire(&document, aux, twitch),
            Ok(Wiring::Replaces(NodeRef::Bus(
                document.master().unwrap().id
            )))
        );
    }

    #[test]
    fn a_channel_with_a_mix_of_inputs_has_no_wire_until_one_is_made() {
        let mut document = single_track_document();
        let track = NodeRef::Track(document.tracks[0].id);
        let entry = CustomMixEntry {
            input: document.inputs[0].id,
            gain: 1.0,
            muted: false,
            tap: TapPoint::PostFader,
        };
        let own = RoutingCommand::SetDestinationMix {
            destination: TWITCH,
            mix: Some(DestinationMix::Custom(vec![entry])),
        };
        own.apply(&mut document).unwrap();
        assert!(!links(&document)
            .iter()
            .any(|(_, to, _)| *to == Sink::Channel(TWITCH)));
        assert_eq!(
            check_wire(&document, track, Sink::Channel(TWITCH)),
            Ok(Wiring::Adds)
        );
        let undo = wire(&mut document, track, Sink::Channel(TWITCH));
        assert!(links(&document).contains(&(track, Sink::Channel(TWITCH), true)));
        // Undo brings the mix of inputs back.
        undo.apply(&mut document).unwrap();
        assert!(matches!(
            document.routes.destination_mix(TWITCH),
            Some(DestinationMix::Custom(entries)) if entries.len() == 1
        ));
    }

    #[test]
    fn a_track_the_encoders_cannot_take_is_refused_while_wiring() {
        let mut document = single_track_document();
        let wide = add_track(&mut document, "Surround");
        let NodeRef::Track(id) = wide else {
            unreachable!()
        };
        // AAC does not take 7.1, and Opus is what such a track is first
        // recorded in: the wire is made with a codec that takes it.
        let layout = document
            .set_track_layout_command(id, ChannelLayout::SevenPointOne)
            .unwrap();
        layout.apply(&mut document).unwrap();
        wire(&mut document, wide, Sink::Recording);
        let entry = document.routes.recording.last().unwrap();
        assert_eq!(entry.track, id);
        assert!(entry.encoding.accepts(ChannelLayout::SevenPointOne));
        assert_eq!(encoding_issues(&document), Vec::new());
    }
}
