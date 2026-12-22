//! A mix per streaming destination through the program pipeline (TASK.md
//! 6.1j, 6.1m; ADR-0136, ADR-0152): from a routing document through
//! `add_stream_outputs`, the pipeline encodes each mix once, the fan-out
//! offers every stream track under its own index, and each destination
//! publishes its own mix, then the VOD track. Destinations of one mix,
//! and a recording of it, hold the same encoded bytes.
//!
//! The fake engine fills every block of a tap with that tap's tag and
//! the fake encoder keeps the tag in each packet, so a packet says which
//! mix it was encoded from.

use std::collections::HashMap;
use std::sync::Arc;

use openrecord_domain::audio_routing::{
    default_document, validate, BusKind, ChannelLayout, CustomMixEntry, DestinationMix, MixRef,
    NodeRef, TapPoint,
};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;

use super::fakes::{
    streaming, tap_tag, wait_until, AudioSeen, FakeAudio, FakeEngine, FakeLauncher, KeepingMuxing,
    LaneTransport,
};
use super::*;
use crate::ports::audio_engine::TapId;
use crate::ports::destinations::Secret;
use crate::ports::muxing::TrackIndex;
use crate::ports::streaming::{LinkStatus, StreamStatusPort};
use crate::services::audio_plan::outputs::add_stream_outputs;
use crate::services::destinations::{PublishTarget, ResolvedTarget};
use crate::services::recording_audio::AudioRecordingPlan;
use crate::services::streaming::StreamingService;

/// Engine samples in one frame at 30 fps.
const SAMPLES_PER_FRAME: i64 = 1_600;

/// The destinations of the routing: a custom mix, two following the Aux
/// bus, one following recorded track 1, and one with no mix of its own.
const CUSTOM: u64 = 1;
const ON_AUX: u64 = 2;
const AUX_AGAIN: u64 = 3;
const ON_TRACK: u64 = 4;
const UNLISTED: u64 = 5;
const ALL: [u64; 5] = [CUSTOM, ON_AUX, AUX_AGAIN, ON_TRACK, UNLISTED];

fn target(destination: u64) -> ResolvedTarget {
    let id = DestinationId::from_raw(destination);
    (
        id,
        Ok(PublishTarget {
            destination: id,
            platform: PlatformId::custom(),
            protocol: Protocol::Rtmp,
            server_url: "rtmp://127.0.0.1/live".into(),
            stream_key: Some(Secret::new("test-key")),
            srt_passphrase: None,
        }),
    )
}

/// The taps each destination's mix and the VOD track read.
struct Mixes {
    master: TapId,
    custom: TapId,
    aux: TapId,
    first: TapId,
    vod: TapId,
}

/// The program's audio of a routing with every kind of destination mix:
/// six recorded tracks, the Master bus streamed, track 4 as VOD.
fn routed_audio(engine: &Arc<FakeEngine>) -> (FakeAudio, Mixes) {
    let mut document = default_document();
    let master = document.master().unwrap().id;
    let (first, fourth) = (document.tracks[0].id, document.tracks[3].id);
    let add = document.add_bus_command("Aux", BusKind::Aux, ChannelLayout::Stereo);
    add.apply(&mut document).unwrap();
    let aux = document.buses.last().unwrap().id;
    let desktop = NodeRef::Input(document.inputs[0].id);
    let connect = document.connect_command(desktop, NodeRef::Bus(aux), TapPoint::PreFader);
    connect.apply(&mut document).unwrap();
    document.routes.vod = Some(fourth);
    let id = DestinationId::from_raw;
    document.routes.destination_mixes = vec![
        (
            id(CUSTOM),
            DestinationMix::Custom(vec![CustomMixEntry {
                input: document.inputs[0].id,
                gain: 0.5,
                muted: false,
                tap: TapPoint::PostFader,
            }]),
        ),
        (id(ON_AUX), DestinationMix::Follow(MixRef::Bus(aux))),
        (id(AUX_AGAIN), DestinationMix::Follow(MixRef::Bus(aux))),
        (id(ON_TRACK), DestinationMix::Follow(MixRef::Track(first))),
    ];
    let routing = validate(&document).unwrap();
    let mut plan = AudioRecordingPlan::from_routing(&routing, BackendId::new("fake")).unwrap();
    let recorded = plan.tracks.len();
    let routed = add_stream_outputs(&mut plan, &routing);
    let audio = FakeAudio {
        engine: Arc::clone(engine),
        tracks: plan.tracks.len(),
        recorded,
        streamed: routed.tracks.first().copied(),
        routed: Some(routed),
        plan: Some(plan.tracks),
    };
    let mixes = Mixes {
        master: TapId::Bus(master),
        custom: TapId::Destination(id(CUSTOM)),
        aux: TapId::Bus(aux),
        first: TapId::Track(first),
        vod: TapId::Track(fourth),
    };
    (audio, mixes)
}

struct Rig {
    launcher: Arc<FakeLauncher>,
    engine: Arc<FakeEngine>,
    muxing: Arc<KeepingMuxing>,
    outputs: ProgramOutputs,
    transport: Arc<LaneTransport>,
    service: StreamingService,
    mixes: Mixes,
}

impl Rig {
    fn new(transport: LaneTransport) -> Self {
        let engine = Arc::new(FakeEngine::default());
        let (audio, mixes) = routed_audio(&engine);
        let launcher = Arc::new(FakeLauncher::with_audio(audio));
        let muxing = Arc::new(KeepingMuxing::default());
        let outputs = ProgramOutputs::new(
            Arc::clone(&launcher) as Arc<dyn ProgramLauncher>,
            Arc::clone(&muxing) as Arc<dyn MuxingPort>,
        );
        let transport = Arc::new(transport);
        let service = streaming(Arc::clone(&transport));
        Self {
            launcher,
            engine,
            muxing,
            outputs,
            transport,
            service,
            mixes,
        }
    }

    /// Go live on every destination with the pipeline's selection, and
    /// return the layout the stream was started with.
    fn go_live(&self) -> StreamLayout {
        let mut started = None;
        self.outputs
            .start_stream_routed(None, |layout, audio| {
                started = Some(layout.clone());
                self.service.start_routed(
                    ALL.iter().copied().map(target).collect(),
                    layout,
                    &audio,
                    &|_, _| Ok(()),
                )
            })
            .expect("the stream starts");
        wait_until("every destination to go live", || {
            let statuses = self.service.statuses();
            statuses.len() == ALL.len()
                && statuses
                    .iter()
                    .all(|status| matches!(status.status, LinkStatus::Live { .. }))
        });
        started.expect("the layout")
    }

    /// Feed `frames` frames of video and their audio, waiting for every
    /// destination to receive the video.
    fn feed(&self, frames: i64) {
        let start = self.launcher.capture.next_index();
        let before: Vec<usize> = ALL
            .iter()
            .map(|id| self.transport.received(*id).len())
            .collect();
        let mut fed = 0;
        while fed < frames {
            let step = (frames - fed).min(10);
            self.engine
                .feed_until((start + fed + step) * SAMPLES_PER_FRAME);
            assert_eq!(self.launcher.capture.feed(step), step);
            fed += step;
            let want = usize::try_from(fed).unwrap();
            wait_until("every destination to keep up", || {
                ALL.iter()
                    .zip(&before)
                    .all(|(id, before)| self.transport.received(*id).len() >= before + want)
            });
        }
    }

    /// What `destination` received of stream track `track`.
    fn track(&self, destination: u64, track: usize) -> Vec<AudioSeen> {
        self.transport
            .received_audio(destination)
            .into_iter()
            .filter(|seen| seen.track == track)
            .collect()
    }
}

/// The one tag every packet of `packets` carries.
fn tag_of(packets: &[AudioSeen]) -> f32 {
    let first = packets.first().expect("packets").tag;
    assert!(
        packets
            .iter()
            .all(|seen| seen.tag.to_bits() == first.to_bits()),
        "packets of more than one mix: {packets:?}"
    );
    first
}

#[test]
fn each_destination_publishes_its_own_mix_then_the_vod_track_each_mix_encoded_once() {
    let rig = Rig::new(LaneTransport {
        two_audio_tracks: true,
        ..LaneTransport::default()
    });
    let layout = rig.go_live();
    // Nine tracks encoded: six recorded, the Master bus, the custom mix
    // and the Aux bus. The stream declares the five it carries.
    assert_eq!(layout.audio.len(), 5);
    rig.feed(40);
    rig.outputs.stop_stream().expect("the stream stops");

    let mixes = &rig.mixes;
    let wanted = [
        (CUSTOM, mixes.custom),
        (ON_AUX, mixes.aux),
        (AUX_AGAIN, mixes.aux),
        (ON_TRACK, mixes.first),
        (UNLISTED, mixes.master),
    ];
    for (destination, mix) in wanted {
        let own = rig.track(destination, 0);
        let vod = rig.track(destination, 1);
        assert!(own.len() > 50, "destination {destination}: {own:?}");
        assert_eq!(
            tag_of(&own).to_bits(),
            tap_tag(mix).to_bits(),
            "destination {destination} publishes its own mix first"
        );
        assert_eq!(
            tag_of(&vod).to_bits(),
            tap_tag(mixes.vod).to_bits(),
            "destination {destination} publishes the VOD track second"
        );
        let carried: Vec<usize> = rig
            .transport
            .received_audio(destination)
            .iter()
            .map(|seen| seen.track)
            .filter(|track| *track > 1)
            .collect();
        assert_eq!(carried, Vec::<usize>::new(), "only two tracks");
    }

    // One encoder per mix, not per destination: ten tracks published,
    // nine encoders in all (six of them for the recorded tracks).
    assert_eq!(
        rig.launcher.encoding.audio_opens.load(Ordering::SeqCst),
        9,
        "each mix is encoded once"
    );
    // Two destinations of one mix hold the same encoded packets, not
    // copies; so do all five of the VOD track's.
    let bytes = |destination, track| -> HashMap<i64, usize> {
        rig.track(destination, track)
            .iter()
            .map(|seen| (seen.pts, seen.bytes))
            .collect()
    };
    let (aux, again) = (bytes(ON_AUX, 0), bytes(AUX_AGAIN, 0));
    let shared = aux
        .iter()
        .filter(|(pts, at)| again.get(pts) == Some(at))
        .count();
    assert!(shared > 50, "{shared} packets of the Aux bus shared");
    assert!(aux
        .iter()
        .all(|(pts, at)| again.get(pts).is_none_or(|again| again == at)));
    let vod = bytes(CUSTOM, 1);
    for destination in [ON_AUX, AUX_AGAIN, ON_TRACK, UNLISTED] {
        for (pts, at) in bytes(destination, 1) {
            assert!(vod.get(&pts).is_none_or(|vod| *vod == at), "{destination}");
        }
    }
}

#[test]
fn over_a_transport_of_one_track_each_destination_publishes_its_own_mix_alone() {
    let rig = Rig::new(LaneTransport::default());
    rig.go_live();
    rig.feed(30);
    rig.outputs.stop_stream().expect("the stream stops");
    let mixes = &rig.mixes;
    for (destination, mix) in [
        (CUSTOM, mixes.custom),
        (ON_AUX, mixes.aux),
        (ON_TRACK, mixes.first),
        (UNLISTED, mixes.master),
    ] {
        let audio = rig.transport.received_audio(destination);
        assert!(audio.len() > 30, "destination {destination}: {audio:?}");
        assert!(audio.iter().all(|seen| seen.track == 0), "{destination}");
        assert_eq!(tag_of(&audio).to_bits(), tap_tag(mix).to_bits());
    }
}

#[test]
fn a_recording_and_the_destination_that_follows_its_track_share_the_encoded_packets() {
    let rig = Rig::new(LaneTransport {
        two_audio_tracks: true,
        ..LaneTransport::default()
    });
    rig.go_live();
    rig.feed(20);
    rig.outputs
        .start_recording(RecordingTarget {
            container: Container::FMp4,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the recording starts");
    rig.feed(40);
    wait_until("the recording's audio", || rig.muxing.audio(0).len() > 60);
    rig.outputs.stop_recording().expect("the recording stops");
    rig.outputs.stop_stream().expect("the stream stops");

    // The file holds the six recorded tracks and none of the stream-only
    // mixes.
    let tracks = rig.muxing.tracks(0);
    assert_eq!(tracks.len(), 1 + 6);
    let recorded = rig.muxing.audio(0);
    let in_file = |track: TrackIndex| -> Vec<AudioSeen> {
        recorded
            .iter()
            .copied()
            .filter(|seen| seen.track == track)
            .collect()
    };
    // File track 1 is routing track 1, which ON_TRACK streams; file
    // track 4 is the VOD track every destination streams.
    let first = in_file(1);
    assert_eq!(tag_of(&first).to_bits(), tap_tag(rig.mixes.first).to_bits());
    assert_eq!(
        tag_of(&in_file(4)).to_bits(),
        tap_tag(rig.mixes.vod).to_bits()
    );
    // Every recorded packet of track 1 is one the destination received:
    // the same bytes, not a second encode.
    let streamed: Vec<usize> = rig
        .track(ON_TRACK, 0)
        .iter()
        .map(|seen| seen.bytes)
        .collect();
    assert!(first.len() > 30, "{first:?}");
    for seen in &first {
        assert!(streamed.contains(&seen.bytes), "{seen:?} was encoded again");
    }
    assert_eq!(
        rig.launcher.encoding.audio_opens.load(Ordering::SeqCst),
        9,
        "the recording opens no encoder of its own"
    );
}

#[test]
fn the_fan_out_finds_each_streamed_track_by_its_plan_index() {
    // Plan tracks 6, 3, 7 streamed in that order; 0 to 5 recorded.
    let routes = AudioRoutes::new(9, 6, &[6, 3, 7]);
    let indices: Vec<Option<u8>> = (0..10).map(|track| routes.stream_index(track)).collect();
    assert_eq!(
        indices,
        [
            None,
            None,
            None,
            Some(1),
            None,
            None,
            Some(0),
            Some(2),
            None,
            None
        ]
    );
    assert_eq!(routes.recorded, 6);
    // A stream index past the plan is ignored rather than trusted.
    let routes = AudioRoutes::new(2, 2, &[1, 5]);
    assert_eq!(routes.stream_index(1), Some(0));
    assert_eq!(routes.stream_index(5), None);
}

#[test]
fn a_routed_stream_that_does_not_fit_its_plan_is_refused_before_anything_opens() {
    let engine = Arc::new(FakeEngine::default());
    let (audio, _) = routed_audio(&engine);
    let encoding = Arc::new(super::fakes::FakeEncoding::default());
    let program = |edit: &dyn Fn(&mut ProgramAudio)| {
        let mut program = FakeAudio {
            engine: Arc::clone(&engine),
            tracks: audio.tracks,
            recorded: audio.recorded,
            streamed: audio.streamed,
            routed: audio.routed.clone(),
            plan: audio.plan.clone(),
        }
        .program_for_tests(&encoding);
        edit(&mut program);
        program.validate().map_err(|error| error.to_string())
    };
    program(&|_| {}).expect("the routing's own plan is valid");
    let refused = |edit: &dyn Fn(&mut ProgramAudio)| {
        assert!(matches!(program(edit), Err(error) if error.contains("plan")));
    };
    // A streamed track the plan lacks, or one listed twice.
    refused(&|p| p.routed.as_mut().unwrap().tracks.push(9));
    refused(&|p| p.routed.as_mut().unwrap().tracks.push(0));
    // The streaming mix must lead the stream.
    refused(&|p| p.streamed = Some(0));
    // A destination publishing a track the stream lacks, or one twice.
    refused(&|p| p.routed.as_mut().unwrap().default = vec![0, 5]);
    refused(&|p| p.routed.as_mut().unwrap().destinations[0].1 = vec![2, 2]);
    // Without a streaming mix the stream may lead with another track.
    program(&|p| p.streamed = None).expect("no streaming mix");
}
