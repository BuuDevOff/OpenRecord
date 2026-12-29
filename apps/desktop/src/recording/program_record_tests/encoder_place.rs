//! Record next to Go Live through the launcher the app uses (ADR-0262):
//! a recording that can share the stream's encoder runs on the program
//! and reads the running encode, one that cannot gets the launcher of a
//! pipeline of its own, and while live Record says which. The stream goes
//! to an in-process sink, never to the network.

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
use openrecord_application::ports::muxing::Container;
use openrecord_application::ports::recorder::{
    LaunchError, LaunchedRecording, RecordedFile, RecordingContainer, RecordingLauncher,
};
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamLayout, StreamPacket,
    Track, TransportCaps,
};
use openrecord_application::services::destinations::{DestinationError, PublishTarget};
use openrecord_application::services::encoder_profiles::{
    RecordingPlacement, SharingMismatch, ON_STREAM_ENCODER,
};
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_muxing::Muxer;

use super::super::plan::VideoPath;
use super::super::program_record::encoder_place::ProgramEncode;
use super::super::program_record::{ProgramRecorder, ProgramSide};
use super::{rig, wait_until, Scratch, TestProgram};
use crate::sound::NoSound;

/// What a stream that is not shared says under Record.
const OWN_NOTE: &str = "Recording on an encoder of its own: \
                        the stream's encoder cannot change its rate while it runs.";

// --- the stream: an in-process sink that counts video packets ------------

#[derive(Debug, Default)]
struct Sink {
    video: Arc<AtomicU64>,
}

const CAPS: TransportCaps = TransportCaps {
    video: &[VideoCodec::H264, VideoCodec::Av1],
    audio: &[AudioCodec::Aac],
    max_audio_tracks: 1,
};

impl PublishTransport for Sink {
    fn capabilities(&self, protocol: Protocol) -> Option<TransportCaps> {
        matches!(protocol, Protocol::Rtmp).then_some(CAPS)
    }

    fn connect(
        &self,
        _target: &PublishTarget,
        _layout: &StreamLayout,
        _abort: &AbortSignal,
    ) -> Result<Box<dyn PublishConnection>, PublishError> {
        Ok(Box::new(SinkConnection {
            video: Arc::clone(&self.video),
            bytes: 0,
        }))
    }
}

#[derive(Debug)]
struct SinkConnection {
    video: Arc<AtomicU64>,
    bytes: u64,
}

impl PublishConnection for SinkConnection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        self.bytes += packet.packet.data.len() as u64;
        if packet.track == Track::Video {
            self.video.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }

    fn service(&mut self) -> Result<(), PublishError> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), PublishError> {
        Ok(())
    }

    fn bytes_sent(&self) -> u64 {
        self.bytes
    }
}

/// A stream to one custom destination the sink stands for.
pub(in crate::recording) struct Live {
    service: StreamingService,
    video: Arc<AtomicU64>,
}

impl Live {
    pub(in crate::recording) fn new() -> Self {
        let sink = Sink::default();
        let video = Arc::clone(&sink.video);
        Self {
            service: StreamingService::new(Arc::new(sink), StreamingConfig::DEFAULT),
            video,
        }
    }

    pub(in crate::recording) fn start(&self, outputs: &ProgramOutputs) {
        let id = DestinationId::from_raw(1);
        let target: (DestinationId, Result<PublishTarget, DestinationError>) = (
            id,
            Ok(PublishTarget {
                destination: id,
                platform: PlatformId::custom(),
                protocol: Protocol::Rtmp,
                server_url: "rtmp://127.0.0.1/live".into(),
                stream_key: Some(Secret::new("test-key")),
                srt_passphrase: None,
            }),
        );
        outputs
            .start_stream(Some(500), |layout| self.service.start(vec![target], layout))
            .expect("the stream starts");
    }

    pub(in crate::recording) fn sent(&self) -> u64 {
        self.video.load(Ordering::Relaxed)
    }
}

// --- a launcher of its own whose recordings record nothing ---------------

/// A launcher of a pipeline of its own that starts a recording and counts
/// its starts and stops.
#[derive(Default)]
pub(super) struct Counted {
    pub(super) started: AtomicUsize,
    pub(super) stopped: Arc<AtomicUsize>,
}

struct CountedRun {
    stopped: Arc<AtomicUsize>,
}

impl LaunchedRecording for CountedRun {
    fn recorded(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn stop(self: Box<Self>) -> Result<RecordedFile, String> {
        self.stopped.fetch_add(1, Ordering::SeqCst);
        Ok(RecordedFile {
            path: "own.mp4".into(),
            recorded: Duration::from_secs(1),
            bytes: 0,
            frames: 0,
            dropped: 0,
            complete: true,
        })
    }
}

impl RecordingLauncher for Counted {
    fn setup(&self) -> Result<String, String> {
        Ok("A pipeline of its own.".into())
    }

    fn launch(&self, path: &std::path::Path) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.launch_in(path, RecordingContainer::FragmentedMp4)
    }

    fn launch_in(
        &self,
        _path: &std::path::Path,
        _container: RecordingContainer,
    ) -> Result<Box<dyn LaunchedRecording>, LaunchError> {
        self.started.fetch_add(1, Ordering::SeqCst);
        Ok(Box::new(CountedRun {
            stopped: Arc::clone(&self.stopped),
        }))
    }
}

// --- tests ---------------------------------------------------------------

/// A program that describes its encode as the app's path `0` does; it
/// never launches (its outputs run on a [`TestProgram`]).
struct PathProgram(VideoPath);

impl ProgramSide for PathProgram {
    fn records(&self) -> bool {
        self.0 == VideoPath::NvencH264
    }

    fn setup(&self) -> Result<String, String> {
        Ok(self.0.setup().to_owned())
    }

    fn video_codec(&self) -> VideoCodec {
        self.encode().stream.codec
    }

    fn encode(&self) -> ProgramEncode {
        ProgramEncode::of_path(self.0)
    }

    fn no_sound(&self) -> Option<NoSound> {
        None
    }

    fn canvas_note(&self) -> Option<String> {
        None
    }
}

/// The launcher on the app's `path`, over outputs that never start.
fn recorder_on(path: VideoPath) -> ProgramRecorder {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::new(TestProgram::new(&clock)) as _,
        Arc::new(Muxer::default()),
    ));
    ProgramRecorder::new(
        Arc::new(PathProgram(path)),
        outputs,
        Arc::new(Counted::default()),
    )
}

/// The app's two encodes, no hardware probed: NVENC, whose rate switches,
/// shares in every container that takes H.264 and leaves WebM to be
/// refused by name; rav1e, whose rate is fixed, never shares.
#[test]
fn the_apps_encodes_place_each_container() {
    let nvenc = recorder_on(VideoPath::NvencH264);
    let rav1e = recorder_on(VideoPath::SoftwareAv1);
    for container in RecordingContainer::ALL {
        let on_nvenc = nvenc.placement(container, true);
        if container.container() == Container::WebM {
            assert!(
                matches!(on_nvenc, RecordingPlacement::Refused(_)),
                "{on_nvenc:?}"
            );
        } else {
            assert_eq!(on_nvenc, RecordingPlacement::Program, "{container}");
        }
        assert_eq!(
            rav1e.placement(container, true),
            RecordingPlacement::OwnEncoder(vec![SharingMismatch::FixedRate]),
            "{container}"
        );
    }
    // Another canvas never reads the program's packets.
    let RecordingPlacement::OwnEncoder(reasons) =
        nvenc.placement(RecordingContainer::FragmentedMp4, false)
    else {
        panic!("another canvas shares");
    };
    assert_eq!(reasons, [SharingMismatch::Source]);
}

/// Live first, then Record: the recording joins the running encode (one
/// launch of the program), says so while live, and goes on once the
/// stream stops; the stream went on through the recording's start.
#[test]
fn a_recording_started_while_live_reads_the_running_encode_and_says_so() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let rig = rig(TestProgram::new(&clock));
    let live = Live::new();
    live.start(&rig.outputs);
    assert!(wait_until(Duration::from_secs(30), || live.sent() > 5));

    let scratch = Scratch::new("joins-live");
    let path = scratch.0.join("clip.mkv");
    let run = rig
        .recorder
        .launch_in(&path, RecordingContainer::Matroska)
        .expect("the recording joins the stream's encode");
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 1);
    assert!(rig.own.asked.lock().unwrap().is_empty());
    assert_eq!(run.note().as_deref(), Some(ON_STREAM_ENCODER));
    let streamed = live.sent();
    assert!(wait_until(Duration::from_secs(30), || live.sent() > streamed + 5));

    // The stream stops; the recording goes on and says nothing more.
    rig.outputs.stop_stream().expect("the stream stops");
    assert!(rig.outputs.is_recording());
    assert_eq!(run.note(), None);
    let recorded = run.recorded();
    assert!(wait_until(Duration::from_secs(30), || run.recorded()
        > recorded + Duration::from_millis(300)));
    assert_eq!(run.ended(), None);
    let file = run.stop().expect("the recording stops");
    assert!(file.complete, "{file:?}");
    assert!(file.frames > 0);
    assert_eq!(rig.program.launches.load(Ordering::SeqCst), 1);
}

/// Record says that an encoder gave way to another, on the program as on a
/// pipeline of its own, but never instead of saying that the file has no
/// sound.
#[test]
fn an_encoder_that_gave_way_is_told_after_missing_sound() {
    const GAVE_WAY: &str = "Another encoder is used instead.";
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let silent = NoSound::EngineFailed;
    for (records, no_sound, said) in [
        (true, None, GAVE_WAY),
        (true, Some(silent), silent.sentence()),
        // The run of `Counted` has no note of its own.
        (false, None, GAVE_WAY),
    ] {
        let program = Arc::new(TestProgram {
            records,
            no_sound,
            encoder_note: Some(GAVE_WAY.to_owned()),
            ..TestProgram::new(&clock)
        });
        let outputs = Arc::new(ProgramOutputs::new(
            Arc::clone(&program) as _,
            Arc::new(Muxer::default()),
        ));
        let recorder = ProgramRecorder::new(program, outputs, Arc::new(Counted::default()) as _);
        let scratch = Scratch::new(&format!("gave-way-{records}-{}", no_sound.is_some()));
        let run = recorder
            .launch_in(
                &scratch.0.join("clip.mp4"),
                RecordingContainer::FragmentedMp4,
            )
            .expect("the recording starts");
        assert_eq!(run.note().as_deref(), Some(said));
        run.stop().expect("the recording stops");
    }
}

/// An encoder that cannot switch its rate: the recording gets the
/// launcher of its own whether a stream runs or not, says why while live,
/// and stopping either one leaves the other running.
#[test]
fn a_recording_on_a_fixed_rate_encoder_gets_its_own_and_says_why_while_live() {
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let program = Arc::new(TestProgram {
        records: false,
        ..TestProgram::new(&clock)
    });
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as _,
        Arc::new(Muxer::default()),
    ));
    let own = Arc::new(Counted::default());
    let recorder = ProgramRecorder::new(
        Arc::clone(&program),
        Arc::clone(&outputs),
        Arc::clone(&own) as _,
    );
    let live = Live::new();

    // Record first: its own pipeline, nothing said while not live.
    let run = recorder
        .launch_in(
            std::path::Path::new("clip.mp4"),
            RecordingContainer::FragmentedMp4,
        )
        .expect("the launcher of its own starts it");
    assert_eq!(own.started.load(Ordering::SeqCst), 1);
    assert_eq!(program.launches.load(Ordering::SeqCst), 0);
    assert_eq!(run.note(), None);

    // Go Live: the program opens its own encode; Record says why.
    live.start(&outputs);
    assert_eq!(program.launches.load(Ordering::SeqCst), 1);
    assert_eq!(run.note().as_deref(), Some(OWN_NOTE));
    assert!(wait_until(Duration::from_secs(30), || live.sent() > 5));

    // Stopping the recording leaves the stream running.
    run.stop().expect("the recording stops");
    assert_eq!(own.stopped.load(Ordering::SeqCst), 1);
    assert!(outputs.is_streaming());
    let streamed = live.sent();
    assert!(wait_until(Duration::from_secs(30), || live.sent() > streamed + 5));

    // A recording started while live gets its own as well.
    let run = recorder
        .launch_in(
            std::path::Path::new("clip.mkv"),
            RecordingContainer::Matroska,
        )
        .expect("the launcher of its own starts it");
    assert_eq!(own.started.load(Ordering::SeqCst), 2);
    assert_eq!(run.note().as_deref(), Some(OWN_NOTE));
    assert!(!outputs.is_recording(), "the program carries no recording");
    outputs.stop_stream().expect("the stream stops");
    assert_eq!(run.note(), None);
    assert_eq!(run.ended(), None, "the recording outlives the stream");
    run.stop().expect("the recording stops");
    assert_eq!(program.launches.load(Ordering::SeqCst), 1);
}
