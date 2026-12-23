//! The engine tap of every output, and the audio tracks a stream carries
//! (TASK.md 6.1i, 6.1j; ADR-0136).
//!
//! Each output of the routing ([`Output`]) reads one engine tap:
//! monitoring its Monitor bus, a recorded track its track, the streaming
//! mix and a destination that follows a mix that bus or track, the VOD
//! track its track, and a destination with a mix of its own its
//! destination node. Two outputs that read the same mix share one tap,
//! so one encoder serves both.
//!
//! [`add_stream_outputs`] adds to a recording plan the tracks a stream
//! needs beyond the recorded ones and says which of them each destination
//! publishes: its own mix (or the streaming mix), then the VOD track.
//! [`add_delayed_parts`] adds the delayed part of each destination that
//! keeps sources live past Instant Delay (ADR-0243). A
//! transport that carries one audio track sends the first only; the VOD
//! track reaches a platform only through a transport that carries a
//! second one.

use openrecord_domain::audio_routing::{
    ChannelLayout, MixRef, Output, OutputMix, ValidatedRouting,
};
use openrecord_domain::ids::DestinationId;

use super::live_split::delayed_tap;
use super::mix_tap;
use crate::ports::audio_engine::{TapId, ENGINE_SAMPLE_RATE};
use crate::ports::encoding::{AudioCodec, AudioEncoderConfig};
use crate::services::recording_audio::{
    AudioRecordingPlan, AudioTrackPlan, AAC_FRAME_SAMPLES, MAX_RECORDED_AUDIO_TRACKS,
    STREAM_BITRATE_KBPS,
};
use crate::services::streaming::AudioSelection;

/// The tap that carries `mix`.
#[must_use]
pub fn output_tap(mix: OutputMix) -> TapId {
    match mix {
        OutputMix::Mix(mix) => mix_tap(mix),
        OutputMix::Custom(destination) => TapId::Destination(destination),
    }
}

/// Every output of `routing` with the tap it reads, in the order of
/// [`Routes::outputs`](openrecord_domain::audio_routing::Routes::outputs).
#[must_use]
pub fn output_taps(routing: &ValidatedRouting) -> Vec<(Output, TapId)> {
    routing
        .document()
        .routes
        .outputs()
        .into_iter()
        .map(|(output, mix)| (output, output_tap(mix)))
        .collect()
}

/// The audio tracks of a stream and what each destination publishes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamAudio {
    /// Tracks of the plan the stream carries, in the order of the stream
    /// layout's audio tracks.
    pub tracks: Vec<usize>,
    /// The plan track of the streaming mix, as
    /// [`AudioRecordingPlan::add_stream`] chose it: the first of
    /// [`Self::tracks`] when there is one.
    pub streaming: Option<usize>,
    /// What a destination without a mix of its own publishes: indices
    /// into [`Self::tracks`], the streaming mix first, then the VOD
    /// track. Empty when the stream has no sound.
    pub default: Vec<u8>,
    /// What each destination with a mix of its own publishes, its own
    /// mix first, then the VOD track. A destination whose mix cannot be
    /// streamed (more than two channels, or no room left) publishes
    /// [`Self::default`] and is not listed.
    pub destinations: Vec<(DestinationId, Vec<u8>)>,
    /// What each destination that keeps sources live past Instant Delay
    /// publishes while it is delayed: the delayed part of its mix in place
    /// of the mix, then the VOD track.
    pub delayed: Vec<(DestinationId, Vec<u8>)>,
}

impl StreamAudio {
    /// The delayed part `destination` publishes while it is delayed, when
    /// it keeps sources live: the entry of its first track.
    #[must_use]
    pub fn delayed_part(&self, destination: DestinationId) -> Option<u8> {
        self.delayed
            .iter()
            .find(|(id, _)| *id == destination)
            .and_then(|(_, selection)| selection.first().copied())
    }

    /// What `destination` publishes.
    #[must_use]
    pub fn selection(&self, destination: DestinationId) -> &[u8] {
        self.destinations
            .iter()
            .find(|(id, _)| *id == destination)
            .map_or(self.default.as_slice(), |(_, selection)| selection)
    }

    /// What each destination publishes, for
    /// [`StreamingService::start_routed`](crate::services::streaming::StreamingService::start_routed).
    /// A stream with no sound selects no track for anyone.
    #[must_use]
    pub fn audio_selection(&self) -> AudioSelection {
        AudioSelection {
            default: Some(self.default.clone()),
            destinations: self.destinations.clone(),
            delayed: self.delayed.clone(),
        }
    }

    /// The plan track a destination's selection entry `index` reads.
    #[must_use]
    pub fn plan_track(&self, index: u8) -> Option<usize> {
        self.tracks.get(usize::from(index)).copied()
    }
}

/// The AAC plan track that reads `tap`, added as a streamed track when
/// no AAC track reads it yet (a track recorded in FLAC or PCM is never
/// streamed, ADR-0226). `None` when the mix is not mono or stereo or the
/// plan is full.
fn track_for(
    plan: &mut AudioRecordingPlan,
    tap: TapId,
    name: String,
    layout: ChannelLayout,
) -> Option<usize> {
    if let Some(index) = plan
        .tracks
        .iter()
        .position(|track| track.tap == tap && track.encoder.codec == AudioCodec::Aac)
    {
        return plan.tracks[index].streamable().then_some(index);
    }
    let channels = layout.channel_count();
    if !(1..=2).contains(&channels) || plan.tracks.len() >= MAX_RECORDED_AUDIO_TRACKS {
        return None;
    }
    plan.tracks.push(AudioTrackPlan {
        tap,
        name,
        language: *b"und",
        default: false,
        encoder: AudioEncoderConfig {
            codec: AudioCodec::Aac,
            sample_rate: ENGINE_SAMPLE_RATE,
            channels,
            bitrate_kbps: STREAM_BITRATE_KBPS,
        },
        frame_samples: AAC_FRAME_SAMPLES,
    });
    Some(plan.tracks.len() - 1)
}

/// Add to `plan` the delayed part of the mix of each of `destinations`,
/// encoded as the mix is, and say in `audio` that each publishes it in
/// place of its mix while it is delayed. A destination the plan has no room
/// for is left out: all its sources stay delayed. Returns those that were
/// added.
pub fn add_delayed_parts(
    plan: &mut AudioRecordingPlan,
    audio: &mut StreamAudio,
    destinations: &[DestinationId],
) -> Vec<DestinationId> {
    let mut added = Vec::new();
    for destination in destinations {
        let name = format!("Destination {} without its live sources", destination.get());
        let tap = delayed_tap(*destination);
        let Some(track) = track_for(plan, tap, name, ChannelLayout::Stereo) else {
            continue;
        };
        let Ok(entry) = u8::try_from(audio.tracks.len()) else {
            continue;
        };
        audio.tracks.push(track);
        let selection = std::iter::once(entry)
            .chain(audio.selection(*destination).iter().skip(1).copied())
            .collect();
        audio.delayed.push((*destination, selection));
        added.push(*destination);
    }
    added
}

/// The name and layout of a mix, `None` when the routing lacks it.
fn describe(routing: &ValidatedRouting, mix: OutputMix) -> Option<(String, ChannelLayout)> {
    let document = routing.document();
    match mix {
        OutputMix::Mix(MixRef::Bus(id)) => document.bus(id).map(|b| (b.name.clone(), b.layout)),
        OutputMix::Mix(MixRef::Track(id)) => document.track(id).map(|t| (t.name.clone(), t.layout)),
        // A destination node is stereo (ADR-0021).
        OutputMix::Custom(id) => Some((format!("Destination {}", id.get()), ChannelLayout::Stereo)),
    }
}

/// Add the tracks a stream needs to `plan` (after the recorded ones) and
/// return what the stream carries: the streaming mix as
/// [`AudioRecordingPlan::add_stream`] chooses it, each destination's own
/// mix and the VOD track, every mix encoded once however many outputs
/// read it.
pub fn add_stream_outputs(
    plan: &mut AudioRecordingPlan,
    routing: &ValidatedRouting,
) -> StreamAudio {
    let routes = &routing.document().routes;
    let streamed = plan.add_stream(routing);
    let mut own = Vec::with_capacity(routes.destination_mixes.len());
    for (destination, _) in &routes.destination_mixes {
        let Some(mix) = routes.destination_output(*destination) else {
            continue;
        };
        let index = describe(routing, mix)
            .and_then(|(name, layout)| track_for(plan, output_tap(mix), name, layout));
        if let Some(index) = index {
            own.push((*destination, index));
        }
    }
    let vod = routes.vod.and_then(|track| {
        let mix = OutputMix::Mix(MixRef::Track(track));
        let (name, layout) = describe(routing, mix)?;
        track_for(plan, output_tap(mix), name, layout)
    });

    let mut audio = StreamAudio {
        streaming: streamed,
        ..StreamAudio::default()
    };
    let mut position = |index: usize| -> u8 {
        let at = audio
            .tracks
            .iter()
            .position(|t| *t == index)
            .unwrap_or_else(|| {
                audio.tracks.push(index);
                audio.tracks.len() - 1
            });
        u8::try_from(at).unwrap_or(u8::MAX)
    };
    let mut select = |first: Option<usize>| -> Vec<u8> {
        let mut selection = Vec::with_capacity(2);
        if let Some(first) = first {
            selection.push(position(first));
        }
        if let Some(vod) = vod.filter(|vod| Some(*vod) != first) {
            selection.push(position(vod));
        }
        selection
    };
    let default = select(streamed);
    let destinations: Vec<(DestinationId, Vec<u8>)> = own
        .into_iter()
        .map(|(destination, index)| (destination, select(Some(index))))
        .collect();
    audio.default = default;
    audio.destinations = destinations;
    audio
}

#[cfg(test)]
mod tests {
    use openrecord_domain::audio_routing::{
        default_document, validate, BusKind, CustomMixEntry, DestinationMix, NodeRef,
        RoutingDocument, TapPoint,
    };

    use super::*;
    use crate::ports::encoding::BackendId;

    #[test]
    fn a_delayed_part_takes_the_place_of_the_mix_and_the_vod_track_stays() {
        let mut document = default_document();
        document.routes.streaming = Some(MixRef::Bus(document.master().unwrap().id));
        document.routes.vod = Some(document.tracks[1].id);
        let (mut plan, mut audio) = plan_of(&document);
        let before = audio.clone();
        let kept = DestinationId::from_raw(7);
        assert_eq!(audio.delayed_part(kept), None);
        assert_eq!(add_delayed_parts(&mut plan, &mut audio, &[kept]), [kept]);
        plan.validate().unwrap();
        // The stream carries one track more, which reads the delayed part.
        assert_eq!(audio.tracks[..before.tracks.len()], before.tracks[..]);
        let entry = audio.delayed_part(kept).expect("its delayed part");
        assert_eq!(usize::from(entry), before.tracks.len());
        let track = audio.plan_track(entry).expect("a track of the plan");
        assert_eq!(plan.tracks[track].tap, delayed_tap(kept));
        // The mix it publishes without a delay, and the VOD track, are the
        // ones of before.
        assert_eq!(audio.selection(kept), before.selection(kept));
        assert_eq!(audio.delayed[0].1[1..], before.default[1..]);
        assert_eq!(before.default.len(), 2, "the streaming mix and the VOD");

        // A plan with no room keeps all of it delayed.
        while plan.tracks.len() < MAX_RECORDED_AUDIO_TRACKS {
            let mut track = plan.tracks[0].clone();
            track.tap =
                TapId::Destination(DestinationId::from_raw(1_000 + plan.tracks.len() as u64));
            plan.tracks.push(track);
        }
        let other = DestinationId::from_raw(8);
        assert_eq!(add_delayed_parts(&mut plan, &mut audio, &[other]), []);
        assert_eq!(audio.delayed_part(other), None);
    }

    fn plan_of(document: &RoutingDocument) -> (AudioRecordingPlan, StreamAudio) {
        let routing = validate(document).unwrap();
        let mut plan = AudioRecordingPlan::from_routing(&routing, BackendId::new("aac")).unwrap();
        let audio = add_stream_outputs(&mut plan, &routing);
        plan.validate().unwrap();
        (plan, audio)
    }

    fn taps(plan: &AudioRecordingPlan, audio: &StreamAudio, selection: &[u8]) -> Vec<TapId> {
        selection
            .iter()
            .map(|i| plan.tracks[audio.plan_track(*i).unwrap()].tap)
            .collect()
    }

    #[test]
    fn every_output_reads_the_tap_of_its_own_mix() {
        let mut document = default_document();
        let add = document.add_bus_command("Monitor", BusKind::Monitor, ChannelLayout::Stereo);
        add.apply(&mut document).unwrap();
        let monitor = document.buses[1].id;
        let master = document.master().unwrap().id;
        let (first, fourth) = (document.tracks[0].id, document.tracks[3].id);
        document.routes.monitoring.bus = Some(monitor);
        document.routes.vod = Some(fourth);
        let (custom, follow) = (DestinationId::from_raw(1), DestinationId::from_raw(2));
        document.routes.destination_mixes = vec![
            (
                custom,
                DestinationMix::Custom(vec![CustomMixEntry {
                    input: document.inputs[0].id,
                    gain: 0.5,
                    muted: false,
                    tap: TapPoint::PostFader,
                }]),
            ),
            (follow, DestinationMix::Follow(MixRef::Track(first))),
        ];
        let routing = validate(&document).unwrap();
        let taps = output_taps(&routing);
        assert_eq!(taps[0], (Output::Monitor, TapId::Bus(monitor)));
        assert_eq!(taps[1], (Output::Recording(first), TapId::Track(first)));
        assert_eq!(taps.len(), 1 + 6 + 1 + 1 + 2);
        assert_eq!(taps[7], (Output::Streaming, TapId::Bus(master)));
        assert_eq!(taps[8], (Output::Vod, TapId::Track(fourth)));
        assert_eq!(
            taps[9],
            (Output::Destination(custom), TapId::Destination(custom))
        );
        assert_eq!(taps[10], (Output::Destination(follow), TapId::Track(first)));
    }

    #[test]
    fn the_stream_carries_each_mix_once_and_each_destination_picks_its_own() {
        let mut document = default_document();
        let master = document.master().unwrap().id;
        let (first, fourth) = (document.tracks[0].id, document.tracks[3].id);
        let add = document.add_bus_command("Aux", BusKind::Aux, ChannelLayout::Stereo);
        add.apply(&mut document).unwrap();
        let aux = document.buses[1].id;
        let desktop = NodeRef::Input(document.inputs[0].id);
        let connect = document.connect_command(desktop, NodeRef::Bus(aux), TapPoint::PreFader);
        connect.apply(&mut document).unwrap();
        document.routes.vod = Some(fourth);
        let (custom, on_aux, on_track, again, unlisted) = (
            DestinationId::from_raw(1),
            DestinationId::from_raw(2),
            DestinationId::from_raw(3),
            DestinationId::from_raw(4),
            DestinationId::from_raw(5),
        );
        document.routes.destination_mixes = vec![
            (
                custom,
                DestinationMix::Custom(vec![CustomMixEntry {
                    input: document.inputs[0].id,
                    gain: 0.5,
                    muted: false,
                    tap: TapPoint::PostFader,
                }]),
            ),
            (on_aux, DestinationMix::Follow(MixRef::Bus(aux))),
            (on_track, DestinationMix::Follow(MixRef::Track(first))),
            (again, DestinationMix::Follow(MixRef::Bus(aux))),
        ];
        let (plan, audio) = plan_of(&document);

        // Six recorded tracks, then the Master bus, the custom mix and
        // the Aux bus; track 1 and the VOD track 4 are recorded already.
        assert_eq!(plan.tracks.len(), 9);
        assert_eq!(plan.tracks[6].tap, TapId::Bus(master));
        assert_eq!(plan.tracks[7].tap, TapId::Destination(custom));
        assert_eq!(plan.tracks[7].encoder.channels, 2);
        assert_eq!(plan.tracks[7].encoder.bitrate_kbps, STREAM_BITRATE_KBPS);
        assert_eq!(plan.tracks[8].tap, TapId::Bus(aux));
        assert!(plan.tracks[6..].iter().all(|t| !t.default));

        assert_eq!(audio.tracks, vec![6, 3, 7, 8, 0]);
        assert_eq!(audio.streaming, Some(6));
        let vod = TapId::Track(fourth);
        for (destination, mix) in [
            (unlisted, TapId::Bus(master)),
            (custom, TapId::Destination(custom)),
            (on_aux, TapId::Bus(aux)),
            (again, TapId::Bus(aux)),
            (on_track, TapId::Track(first)),
        ] {
            assert_eq!(
                taps(&plan, &audio, audio.selection(destination)),
                vec![mix, vod],
                "destination {}",
                destination.get()
            );
        }
    }

    #[test]
    fn a_destination_streaming_the_vod_track_publishes_it_once() {
        let mut document = default_document();
        let first = document.tracks[0].id;
        document.routes.vod = Some(first);
        let destination = DestinationId::from_raw(8);
        document.routes.destination_mixes =
            vec![(destination, DestinationMix::Follow(MixRef::Track(first)))];
        let (plan, audio) = plan_of(&document);
        assert_eq!(
            taps(&plan, &audio, audio.selection(destination)),
            vec![TapId::Track(first)]
        );
        let master = document.master().unwrap().id;
        assert_eq!(
            taps(&plan, &audio, &audio.default),
            vec![TapId::Bus(master), TapId::Track(first)]
        );
    }

    #[test]
    fn a_mix_that_cannot_be_streamed_falls_back_to_the_streaming_mix() {
        let mut document = default_document();
        let add =
            document.add_bus_command("Surround", BusKind::Submix, ChannelLayout::FivePointOne);
        add.apply(&mut document).unwrap();
        let surround = document.buses[1].id;
        let destination = DestinationId::from_raw(3);
        document.routes.destination_mixes =
            vec![(destination, DestinationMix::Follow(MixRef::Bus(surround)))];
        let (plan, audio) = plan_of(&document);
        let master = document.master().unwrap().id;
        assert_eq!(audio.destinations.len(), 0);
        assert_eq!(
            taps(&plan, &audio, audio.selection(destination)),
            vec![TapId::Bus(master)]
        );
        assert!(plan.tracks.iter().all(|t| t.tap != TapId::Bus(surround)));
    }
}
