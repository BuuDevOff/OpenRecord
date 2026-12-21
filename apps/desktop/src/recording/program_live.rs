//! Record on the program pipeline Go Live streams from (ADR-0090),
//! through the recorder service and the launcher the app uses, headless:
//! the primary display into a folder under the system's temporary
//! directory, paused and resumed, then a stream joins it and leaves.
//! The stream goes to an in-process sink, never to the network. The file
//! and its journal are checked, then deleted: they hold whatever was on
//! the screen.
//!
//! Needs an interactive Windows desktop session and an NVIDIA GPU (the
//! program only records with NVENC), so the test is ignored by default:
//!
//! ```text
//! cargo test -p openrecord-desktop --release -- --ignored --nocapture --test-threads=1 program_live
//! ```
//!
//! A second test records the active scene instead (ADR-0061 section 14):
//! the primary display with a colour over a corner, composed on the GPU.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use openrecord_application::in_memory::InMemoryPreferencesStore;
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::encoding::{AudioCodec, VideoCodec};
use openrecord_application::ports::recorder::{Recorder, RecorderStatus};
use openrecord_application::ports::streaming::{
    AbortSignal, PublishConnection, PublishError, PublishTransport, StreamLayout, StreamPacket,
    Track, TransportCaps,
};
use openrecord_application::services::destinations::PublishTarget;
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_application::services::recorder::RecorderService;
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::Protocol;
use openrecord_media_core::{MediaClock, SystemMediaClock};
use openrecord_muxing::{scan_fragmented_mp4, Muxer};
use openrecord_recovery::{journal_path_for, read_journal};

use super::folder_service;
use super::launch::AvLauncher;
use super::program_record::{ProgramRecorder, NO_PAUSE_LIVE};
use super::windows::{EncoderChoice, SceneSource, WgcVideo, WindowsProgram, SCENE_EMPTY};

/// The stream's rate cap, below the program's own.
const STREAM_KBPS: u32 = 2_500;

/// The scratch folder, removed with everything in it when the test ends,
/// whether it passed or not.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the in-process sink received.
#[derive(Debug, Default)]
struct Received {
    video: AtomicU64,
    keyframes: AtomicU64,
    video_bytes: AtomicU64,
    /// Whether the first video packet was a keyframe: 1 yes, 2 no.
    first_key: AtomicU64,
}

/// A transport that keeps nothing but counts: the stream never leaves
/// the process.
#[derive(Debug, Default)]
struct Sink {
    received: Arc<Received>,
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
            received: Arc::clone(&self.received),
            bytes: 0,
        }))
    }
}

#[derive(Debug)]
struct SinkConnection {
    received: Arc<Received>,
    bytes: u64,
}

impl PublishConnection for SinkConnection {
    fn send(&mut self, packet: &StreamPacket) -> Result<(), PublishError> {
        let size = packet.packet.data.len() as u64;
        self.bytes += size;
        if packet.track == Track::Video {
            let received = &self.received;
            let _ = received.first_key.compare_exchange(
                0,
                if packet.packet.is_keyframe { 1 } else { 2 },
                Ordering::AcqRel,
                Ordering::Acquire,
            );
            received.video.fetch_add(1, Ordering::Relaxed);
            received.video_bytes.fetch_add(size, Ordering::Relaxed);
            if packet.packet.is_keyframe {
                received.keyframes.fetch_add(1, Ordering::Relaxed);
            }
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

/// The one destination, a custom server the sink stands for.
fn target() -> (
    DestinationId,
    Result<PublishTarget, openrecord_application::services::destinations::DestinationError>,
) {
    let id = DestinationId::from_raw(1);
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

/// The journal next to `path` ends with a durable record of the file.
fn check_journal(path: &std::path::Path, bytes: u64, frames: u64, fragments: u64) {
    let journal = read_journal(&std::fs::read(journal_path_for(path)).expect("journal"))
        .expect("a readable journal");
    let finalized = journal.finalized.expect("a final journal record");
    assert!(finalized.durable);
    assert_eq!(finalized.committed.bytes_written, bytes);
    assert_eq!(finalized.committed.samples, frames);
    assert_eq!(finalized.committed.fragments, fragments);
    println!("journal: final record durable, matches the file");
}

/// The recorder the app builds, on the program pipeline, writing into
/// `folder`, composing `scene` when given; `None` when the program does
/// not record (no NVENC).
fn recorder_on_the_program(
    folder: PathBuf,
    scene: Option<SceneSource>,
) -> Option<(RecorderService, Arc<ProgramOutputs>)> {
    let clock = Arc::new(SystemMediaClock::new()) as Arc<dyn MediaClock>;
    // The picture only: this test opens no audio endpoint.
    let program = WindowsProgram::new(EncoderChoice::Auto, None, Arc::clone(&clock));
    let program = Arc::new(match scene {
        Some(scene) => program.with_scene(scene),
        None => program,
    });
    if !program.records() {
        return None;
    }
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as _,
        Arc::new(Muxer::default()),
    ));
    let own = Arc::new(AvLauncher::new(
        WgcVideo::new(EncoderChoice::Auto),
        None,
        Arc::clone(&clock),
    ));
    let recorder = RecorderService::new(
        Arc::new(ProgramRecorder::new(
            Arc::clone(&program),
            Arc::clone(&outputs),
            own,
        )),
        folder_service(
            Arc::new(InMemoryPreferencesStore::default()),
            Some(folder),
            None,
        ),
    );
    Some((recorder, outputs))
}

#[test]
#[ignore = "records the primary display for about 10 s with NVENC; run by hand, see the module docs"]
fn records_on_the_program_while_a_stream_joins_and_leaves() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("info,openrecord=debug")
        .with_test_writer()
        .try_init();
    let scratch = Scratch(
        std::env::temp_dir().join(format!("openrecord-program-live-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&scratch.0);
    let folder = scratch.0.join("Open Record");
    let Some((recorder, outputs)) = recorder_on_the_program(folder.clone(), None) else {
        println!("SKIPPED: no NVENC here, Record keeps a pipeline of its own");
        return;
    };
    let sink = Arc::new(Sink::default());
    let received = Arc::clone(&sink.received);
    let streaming = StreamingService::new(sink, StreamingConfig::DEFAULT);

    let RecorderStatus::Ready { setup, .. } = recorder.status() else {
        panic!("nothing can be recorded: {:?}", recorder.status());
    };
    let path = recorder.start().expect("the recording starts");
    assert_eq!(path.parent(), Some(folder.as_path()));
    std::thread::sleep(Duration::from_secs(2));

    recorder.pause().expect("it pauses");
    std::thread::sleep(Duration::from_secs(1));
    recorder.resume().expect("it resumes");
    std::thread::sleep(Duration::from_secs(2));

    // A stream joins: the encoder switches to the stream's rate.
    let joining = Instant::now();
    outputs
        .start_stream(Some(STREAM_KBPS), |layout| {
            streaming.start(vec![target()], layout)
        })
        .expect("the stream joins the recording");
    let join = joining.elapsed();
    assert_eq!(
        recorder.pause().map_err(|error| error.to_string()),
        Err(NO_PAUSE_LIVE.to_owned()),
        "no pause while live"
    );
    let live_for = Duration::from_secs(3);
    std::thread::sleep(live_for);
    outputs.stop_stream().expect("the stream leaves");
    std::thread::sleep(Duration::from_secs(2));

    let RecorderStatus::Recording { recorded, .. } = recorder.status() else {
        panic!("not recording: {:?}", recorder.status());
    };
    let file = recorder.stop().expect("the recording stops");
    let data = std::fs::read(&file.path).expect("read the recording");
    let scan = scan_fragmented_mp4(&data).expect("a fragmented MP4");
    let streamed_kbps = u32::try_from(received.video_bytes.load(Ordering::Relaxed))
        .map_or(f64::MAX, f64::from)
        * 8.0
        / 1000.0
        / live_for.as_secs_f64();

    println!(
        "\n== program ({} build) ==\nsetup: {setup}\nstream joined in {join:?}; \
         status while recording {:.2} s; recorded {:.2} s (pause left out), {:.2} s in the \
         file; {} frames, {} lost; {} bytes, {} fragments; complete: {}\n\
         stream: {} video packets, {} keyframes, first a keyframe: {}, about {streamed_kbps:.0} kb/s \
         (cap {STREAM_KBPS})",
        if cfg!(debug_assertions) { "debug" } else { "release" },
        recorded.as_secs_f64(),
        file.recorded.as_secs_f64(),
        scan.duration.unwrap_or_default().as_secs_f64(),
        file.frames,
        file.dropped,
        file.bytes,
        scan.fragments,
        file.complete,
        received.video.load(Ordering::Relaxed),
        received.keyframes.load(Ordering::Relaxed),
        received.first_key.load(Ordering::Relaxed) == 1,
    );

    assert!(file.complete, "{file:?}");
    assert!(file.frames > 0, "no frame was recorded");
    assert_eq!(data.len() as u64, file.bytes);
    assert_eq!(scan.readable_len, file.bytes);
    assert_eq!(scan.samples, file.frames);
    // About 10 s ran, 1 s of it paused; the file plays the 9 s left.
    let in_file = scan.duration.unwrap_or_default().as_secs_f64();
    assert!((8.5..9.6).contains(&in_file), "{in_file:.2} s in the file");
    assert!(
        received.video.load(Ordering::Relaxed) > 0,
        "the stream got nothing"
    );
    assert_eq!(
        received.first_key.load(Ordering::Relaxed),
        1,
        "the stream starts at a keyframe"
    );

    check_journal(&file.path, file.bytes, file.frames, scan.fragments);
}

/// The scenes of the scene test: one active scene, the primary display
/// with an opaque colour over its top-left corner; or an empty one.
fn scene_source(with_sources: bool) -> SceneSource {
    use openrecord_application::ports::capture::{VideoCapturePort, VideoSourceKind};
    use openrecord_application::services::scene::SceneService;
    use openrecord_capture::windows::WindowsCapturePort;
    use openrecord_domain::source::{CaptureTarget, SourceKind};

    let scenes = Arc::new(SceneService::in_memory());
    let scene = scenes.add_scene(Some("Live test")).unwrap();
    scenes.set_active(scene).unwrap();
    if with_sources {
        let capture = WindowsCapturePort::new(Arc::new(SystemMediaClock::new()));
        let display = futures::executor::block_on(capture.enumerate())
            .expect("the displays are listed")
            .into_iter()
            .find(|source| source.kind == VideoSourceKind::Display)
            .expect("a display");
        scenes
            .add_source(
                scene,
                SourceKind::Display {
                    target: Some(CaptureTarget {
                        key: display.id.as_str().to_owned(),
                        label: display.display_name,
                    }),
                    cursor: true,
                },
                None,
            )
            .unwrap();
        scenes
            .add_source(
                scene,
                SourceKind::Color {
                    rgba: 0x30_80_ff_ff,
                    size: openrecord_domain::canvas::Size::new(320, 180),
                },
                None,
            )
            .unwrap();
    }
    SceneSource {
        scenes,
        images: Arc::new(openrecord_capture::ImageFileLoader::new()),
    }
}

#[test]
#[ignore = "records the primary display, composed as a scene, for about 5 s with NVENC; run by hand"]
fn records_the_active_scene_on_the_program() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("info,openrecord=debug")
        .with_test_writer()
        .try_init();
    let scratch =
        Scratch(std::env::temp_dir().join(format!("openrecord-scene-live-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&scratch.0);
    let folder = scratch.0.join("Open Record");
    let Some((recorder, _outputs)) =
        recorder_on_the_program(folder.clone(), Some(scene_source(true)))
    else {
        println!("SKIPPED: no NVENC here, Record keeps a pipeline of its own");
        return;
    };
    let RecorderStatus::Ready { setup, .. } = recorder.status() else {
        panic!("nothing can be recorded: {:?}", recorder.status());
    };
    assert!(setup.starts_with("The active scene"), "{setup}");
    let started = Instant::now();
    recorder.start().expect("the recording starts");
    let opened = started.elapsed();
    std::thread::sleep(Duration::from_secs(5));
    let RecorderStatus::Recording { note, .. } = recorder.status() else {
        panic!("not recording: {:?}", recorder.status());
    };
    let file = recorder.stop().expect("the recording stops");
    let data = std::fs::read(&file.path).expect("read the recording");
    let scan = scan_fragmented_mp4(&data).expect("a fragmented MP4");
    let in_file = scan.duration.unwrap_or_default().as_secs_f64();
    println!(
        "\n== scene on the program ({} build) ==\nsetup: {setup}\nopened in {opened:?}; note: {note:?}; \
         {in_file:.2} s in the file; {} frames, {} lost; {} bytes; complete: {}",
        if cfg!(debug_assertions) { "debug" } else { "release" },
        file.frames,
        file.dropped,
        file.bytes,
        file.complete,
    );
    assert_eq!(note, None, "every source of the scene is drawn");
    assert!(file.complete, "{file:?}");
    assert_eq!(scan.samples, file.frames);
    assert!((4.5..5.6).contains(&in_file), "{in_file:.2} s in the file");
    // 30 frames a second, a still screen included: the canvas composes on
    // every slot.
    let per_second = f64::from(u32::try_from(file.frames).unwrap()) / in_file;
    assert!((27.0..=31.0).contains(&per_second), "{per_second:.1} fps");
    check_journal(&file.path, file.bytes, file.frames, scan.fragments);
}

#[test]
#[ignore = "records an empty scene for about 2 s with NVENC; run by hand"]
fn an_empty_scene_records_black_and_says_so() {
    let scratch = Scratch(
        std::env::temp_dir().join(format!("openrecord-empty-scene-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&scratch.0);
    let Some((recorder, _outputs)) =
        recorder_on_the_program(scratch.0.join("Open Record"), Some(scene_source(false)))
    else {
        println!("SKIPPED: no NVENC here");
        return;
    };
    recorder.start().expect("the recording starts");
    std::thread::sleep(Duration::from_secs(2));
    let RecorderStatus::Recording { note, .. } = recorder.status() else {
        panic!("not recording: {:?}", recorder.status());
    };
    let file = recorder.stop().expect("the recording stops");
    println!("empty scene: note {note:?}; {} frames", file.frames);
    assert_eq!(note.as_deref(), Some(SCENE_EMPTY));
    assert!(file.complete && file.frames > 40, "{file:?}");
}
