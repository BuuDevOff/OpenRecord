//! A stream with sound from the app's own parts to a real RTMP server
//! (TASK.md 9.4b, ADR-0321): Go Live over the canvases as the composition
//! root wires them, on a computer without NVENC, to `ffmpeg -listen 1` on
//! loopback. The destination's profile takes the Mobile canvas and its
//! sound in mono at 96 kbit/s; ffprobe decodes what the server wrote.
//!
//! The scene is composed by WARP, the picture encoded by rav1e and the
//! sound by Media Foundation, over simulated audio devices: no display,
//! GPU, camera or audio device is opened, and nothing leaves loopback.
//!
//! And a replay of the last second, saved while such a canvas records on
//! with those encoders (TASK.md 8.3, ADR-0121), read back with its picture
//! and every recorded track.
//!
//! Skipped when ffmpeg or ffprobe is not installed, unless
//! `OPENRECORD_REQUIRE_FFMPEG=1`.

use std::net::TcpListener;
use std::process::{Child, Command, Stdio};

use openrecord_application::in_memory::{InMemoryCredentialStore, InMemoryDestinationRepository};
use openrecord_application::ports::destinations::Secret;
use openrecord_application::ports::live::GoLive;
use openrecord_application::ports::streaming::{LinkStatus, StreamStatusPort};
use openrecord_application::services::destinations::{DestinationDraft, DestinationService};
use openrecord_application::services::live::LiveService;
use openrecord_application::services::multi_canvas::{
    CanvasOutputs, CanvasPipelines, CanvasStatuses, CanvasStreams,
};
use openrecord_application::services::program_output::{ProgramOutputs, RecordingTarget};
use openrecord_application::services::recording::RecordingOutput;
use openrecord_application::services::replay_buffer::{ReplayBuffer, ReplaySettings};
use openrecord_application::services::streaming::{StreamingConfig, StreamingService};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformId;
use openrecord_domain::stream::profile::{
    AudioChannels, AudioProfile, CanvasChoice, DestinationProfile,
};
use openrecord_domain::stream::Protocol;
use openrecord_muxing::Muxer;
use openrecord_storage::FsVolumeSpace;
use openrecord_streaming::{RtmpConfig, RtmpTransport};

use super::super::replay::ReplaySaver;
use super::super::windows::canvases::launchers_beside;
use super::super::windows::software_scene_tests::{
    program_with_sound, small_canvases, white_corner,
};
use super::super::windows::{stream_launchers, WindowsProgram};
use super::*;

/// Whether `ffmpeg` and `ffprobe` both run; a failure when they must.
fn tools_present() -> bool {
    let required = std::env::var("OPENRECORD_REQUIRE_FFMPEG").ok();
    if required.as_deref() == Some("0") {
        return false;
    }
    let runs = |tool: &str| {
        Command::new(tool)
            .arg("-version")
            .output()
            .is_ok_and(|output| output.status.success())
    };
    let present = runs("ffmpeg") && runs("ffprobe");
    assert!(
        present || required.as_deref() != Some("1"),
        "ffmpeg and ffprobe are required"
    );
    present
}

/// The server, killed when dropped so a failing test leaves no process.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// ffprobe's `entries` of the streams of `path` chosen by `select`, every
/// frame decoded, one line per stream.
fn probe(path: &Path, select: &str, entries: &str) -> String {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-select_streams", select])
        .args(["-show_entries", entries, "-of", "csv=p=0"])
        .arg(path)
        .output()
        .expect("ffprobe runs");
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "ffprobe: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// The app's sound over the simulated devices, its two inputs running.
fn app_sound(
    backend: &FakeDeviceBackend,
    clock: &Arc<dyn MediaClock>,
    scratch: &Scratch,
) -> Arc<AppAudio> {
    let audio = AppAudio::start(
        engine_parts(backend, clock),
        Some(saved_routing(&scratch.0)),
        AudioEncoders::platform(),
    )
    .with_hold_blocks(30_000);
    wait_for_streams(backend, 2);
    Arc::new(audio)
}

#[test]
fn a_replay_of_real_encoders_is_saved_while_the_recording_goes_on() {
    if !mf_available() {
        println!("SKIPPED: the AAC encoder is missing");
        return;
    }
    let scratch = Scratch::new("live-replay");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let _feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = app_sound(&backend, &clock, &scratch);
    let set = small_canvases();
    let program = program_with_sound(white_corner(), &clock, &set, Some(Arc::clone(&audio)));
    let canvas = launchers_beside(program)(&set.canvases()[1]).expect("composed");
    let outputs = Arc::new(ProgramOutputs::new(canvas as _, Arc::new(Muxer::default())));
    let replay = Arc::new(ReplayBuffer::new(
        ReplaySettings::new(5, 8 * 1024 * 1024).expect("within the bounds"),
    ));
    outputs.set_replay(Some(Arc::clone(&replay)));
    let folder = scratch.0.join("replays");
    let replays = ReplaySaver::new(
        Arc::clone(&outputs),
        folder_service(
            Arc::new(InMemoryPreferencesStore::default()),
            Some(folder.clone()),
            None,
        ),
        Arc::new(FsVolumeSpace),
        Arc::new(Muxer::default()),
    )
    .with_headroom(0);

    outputs
        .start_recording(RecordingTarget {
            container: Container::Mkv,
            sync_policy: SyncPolicy::Never,
            output: RecordingOutput {
                sink: Box::new(Vec::<u8>::new()),
                journal: None,
            },
        })
        .expect("the canvas records");
    let deadline = Instant::now() + Duration::from_secs(120);
    while replay.status().span < Duration::from_secs(1) {
        assert!(Instant::now() < deadline, "nothing to replay");
        std::thread::sleep(Duration::from_millis(50));
    }
    let saved = replays.save().expect("a replay is saved");
    assert!(outputs.is_recording(), "the recording goes on");
    assert!(saved.duration >= Duration::from_secs(1), "{saved:?}");
    outputs.stop_recording().expect("it stops");

    let movie = fmp4::read(&std::fs::read(&saved.path).unwrap()).expect("a fragmented MP4");
    let kinds: Vec<&[u8]> = movie
        .tracks
        .iter()
        .map(|track| &track.handler[..])
        .collect();
    // The picture, then the tracks the routing records.
    assert_eq!(kinds[0], b"vide");
    assert!(kinds.len() > 1, "a replay without sound");
    assert!(kinds[1..].iter().all(|kind| *kind == b"soun"));
    for track in &movie.tracks {
        assert!(!track.samples.is_empty(), "an empty track");
    }
    assert!(audio.stop());
}

/// Go Live on the canvases of `program`, wired as `recording::canvases`
/// and `main` do.
struct Wired {
    live: LiveService,
    statuses: CanvasStatuses,
    destinations: Arc<DestinationService>,
}

fn wired(program: &Arc<WindowsProgram>) -> Wired {
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(program) as _,
        Arc::new(Muxer::default()),
    ));
    let pipelines = CanvasPipelines::new(
        program.preferences().unwrap(),
        Arc::clone(program),
        Arc::clone(&outputs),
        Arc::new(Muxer::default()),
        launchers_beside(Arc::clone(program)),
    )
    .with_stream_launchers(stream_launchers(Arc::clone(program)));
    let rtmp = || {
        StreamingService::new(
            Arc::new(RtmpTransport::new(RtmpConfig::default())),
            StreamingConfig::default(),
        )
    };
    let streaming = Arc::new(rtmp());
    let streams = Arc::new(CanvasStreams::new(
        Arc::new(pipelines) as Arc<dyn CanvasOutputs>,
        rtmp,
    ));
    let statuses = CanvasStatuses::new(
        Arc::clone(&streaming) as Arc<dyn StreamStatusPort>,
        Arc::clone(&streams),
    );
    let destinations = Arc::new(DestinationService::new(
        Arc::new(InMemoryDestinationRepository::default()),
        Arc::new(InMemoryCredentialStore::default()),
    ));
    let live =
        LiveService::new(outputs, streaming, Arc::clone(&destinations)).with_canvases(streams);
    Wired {
        live,
        statuses,
        destinations,
    }
}

/// ffmpeg receiving one stream on loopback into `file`, and its port.
fn receive_into(file: &Path) -> (Server, u16) {
    // ffmpeg binds the port next; nothing else is asked to meanwhile.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let server = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error"])
        .args(["-listen", "1", "-timeout", "60", "-i"])
        .arg(format!("rtmp://127.0.0.1:{port}/live/test-stream"))
        .args(["-c", "copy"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("ffmpeg starts");
    (Server(server), port)
}

/// Wait until `pictures` were sent to `id`, connecting again while the
/// server is not listening yet.
fn stream_pictures(wired: &Wired, id: DestinationId, pictures: u64) {
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let all = wired.statuses.statuses();
        let status = all.first().expect("the destination's status");
        let sent = status.counters.video_frames_sent;
        if sent >= pictures {
            return;
        }
        if matches!(status.status, LinkStatus::Failed { .. }) {
            assert_eq!(sent, 0, "it failed while live: {:?}", status.status);
            let _ = wired.live.retry(id);
        }
        assert!(Instant::now() < deadline, "too few pictures: {status:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_app_streams_a_canvas_with_its_destinations_sound_to_a_real_server() {
    if !tools_present() || !mf_available() {
        println!("SKIPPED: ffmpeg, ffprobe or the AAC encoder is missing");
        return;
    }
    let scratch = Scratch::new("live-server");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let _feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = app_sound(&backend, &clock, &scratch);
    let set = small_canvases();
    let program = program_with_sound(white_corner(), &clock, &set, Some(Arc::clone(&audio)));
    let wired = wired(&program);

    let file = scratch.0.join("received.mkv");
    let (mut server, port) = receive_into(&file);
    let draft = DestinationDraft {
        platform: PlatformId::custom(),
        channel: "test_channel".into(),
        protocol: Protocol::Rtmp,
        ingest_url: Some(format!("rtmp://127.0.0.1:{port}/live")),
        enabled: true,
    };
    let key = Secret::new("test-stream".to_owned());
    let id = wired.destinations.add(&draft, Some(key)).unwrap();
    let profile = DestinationProfile {
        canvas: CanvasChoice::Canvas(set.canvases()[1].id()),
        audio: AudioProfile {
            bitrate_kbps: 96,
            channels: AudioChannels::Mono,
        },
        ..DestinationProfile::default()
    };
    wired.destinations.set_profile(id, &profile, &set).unwrap();

    assert_eq!(wired.live.start(), Ok(1));
    // Six pictures are more than a second, with their sound. Not many
    // more: in a debug build rav1e's rate control overflows on a picture
    // that never changes, after a few seconds.
    stream_pictures(&wired, id, 6);
    wired.live.stop().expect("it stops");
    let deadline = Instant::now() + Duration::from_secs(60);
    while server.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "the server did not finish");
        std::thread::sleep(Duration::from_millis(50));
    }

    let video = probe(&file, "v", "stream=codec_name,width,height,nb_read_frames");
    let (picture, frames) = video.rsplit_once(',').expect("a video stream");
    assert_eq!(picture, "av1,144,256", "the Mobile canvas");
    assert!(frames.parse::<u32>().unwrap() >= 6, "{video}");
    let sound = probe(&file, "a", "stream=codec_name,channels,nb_read_frames");
    let (track, frames) = sound.rsplit_once(',').expect("an audio stream");
    assert_eq!(track, "aac,1", "the destination's mono sound");
    // 1.2 s of six pictures at 5 fps are 56 AAC frames of 1024 samples.
    assert!(frames.parse::<u32>().unwrap() >= 40, "{sound}");
    assert!(audio.stop());
}
