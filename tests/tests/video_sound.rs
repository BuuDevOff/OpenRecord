//! The sound of a scene's videos beside their pictures, end to end
//! (ADR-0333): real files read by Media Foundation, shown on the program
//! canvas and played by the audio engine through the routing, on one
//! clock. ffmpeg writes the files, a white flash and a beep at the same
//! instants, into a temporary folder; no device is opened. Without ffmpeg
//! on `PATH` the tests say so and skip.
//!
//! The canvas stamps the frame that shows a flash and the engine the
//! block that holds a beep with that clock: what a recording lines up.

#![cfg(windows)]

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use openrecord_application::in_memory::{InMemoryAudioRoutingRepository, UnavailablePresetCodec};
use openrecord_application::ports::audio::NoRealtimeThreads;
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, AudioTapStream, SoundProblem, TapConfig, TapId,
};
use openrecord_application::ports::capture::{
    VideoCaptureConfig, VideoCaptureOpenResult, VideoCapturePort,
};
use openrecord_application::ports::compositor::{
    CanvasFormat, CompositorError, Scene, SceneComposer,
};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::program_canvas::{CanvasConfig, CanvasPorts, ProgramCanvas};
use openrecord_application::services::scene::SceneService;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::{AudioEngine, AudioEngineConfig};
use openrecord_capture::audio_file::MediaFoundationAudioFiles;
use openrecord_capture::video_file::MediaFoundationVideoFiles;
use openrecord_capture::ImageFileLoader;
use openrecord_domain::ids::SourceId;
use openrecord_domain::source::{MediaPlaylist, SourceKind, VideoFile};
use openrecord_media_core::{
    ColorSpace, FrameRate, MediaClock, PixelFormat, SystemMediaClock, Timestamp, VideoFrame,
};

/// Pictures of the files per second.
const FPS: f64 = 30.0;
/// Time between two frames of the canvas, in milliseconds.
const SLOT_MS: f64 = 10.0;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "openrecord-video-sound-{name}-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    /// A two-second H.264 and AAC clip, white and beeping for 100 ms from
    /// one second in; without sound unless `sound`. `None` without ffmpeg.
    fn clip(&self, name: &str, sound: bool) -> Option<String> {
        let path = self.0.join(name);
        let on = "between(t,1,1.0999)";
        let pictures = format!(
            "color=black:s=160x90:r=30:d=2,drawbox=c=white:t=fill:enable='{on}',format=yuv420p"
        );
        let beep = format!("aevalsrc='0.5*({on})*sin(2*PI*1000*t)':s=44100:d=2");
        let mut command = Command::new("ffmpeg");
        command.args(["-hide_banner", "-nostdin", "-v", "error", "-y"]);
        command.args(["-f", "lavfi", "-i", &pictures]);
        if sound {
            command.args(["-f", "lavfi", "-i", &beep, "-c:a", "aac"]);
        }
        // Pictures stored out of order, as most programs write them.
        command.args(["-c:v", "libx264", "-bf", "2"]);
        let written = command.arg(&path).status();
        if written.is_ok_and(|status| status.success()) {
            return Some(path.to_str().unwrap().to_owned());
        }
        eprintln!("SKIPPED: ffmpeg cannot write an H.264 and AAC MP4 here");
        None
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const CANVAS: CanvasFormat = CanvasFormat {
    width: 16,
    height: 16,
    pixel_format: PixelFormat::I420,
    color_space: ColorSpace::BT709_SDR,
};

/// Clock times, in nanoseconds, at which something started.
type Starts = Arc<Mutex<Vec<i64>>>;

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Notes when the first source turns white.
#[derive(Debug)]
struct Flashes {
    starts: Starts,
    lit: bool,
}

impl SceneComposer for Flashes {
    fn canvas(&self) -> CanvasFormat {
        CANVAS
    }

    fn compose(
        &mut self,
        _scene: &Scene,
        sources: &[VideoFrame],
        pts: Timestamp,
    ) -> Result<VideoFrame, CompositorError> {
        if let Some(VideoFrame::Cpu { data, .. }) = sources.first() {
            let white = data[data.len() / 2] > 128;
            if white && !self.lit {
                lock(&self.starts).push(pts.as_nanos().unwrap());
            }
            self.lit = white;
        }
        let size = (CANVAS.width * CANVAS.height * 3 / 2) as usize;
        Ok(VideoFrame::Cpu {
            format: CANVAS.pixel_format,
            width: CANVAS.width,
            height: CANVAS.height,
            stride: CANVAS.width,
            data: Arc::from(vec![16_u8; size].into_boxed_slice()),
            color_space: CANVAS.color_space,
            pts,
        })
    }
}

/// A scene showing one source on the program canvas, its sound mixed by an
/// engine over fake devices.
struct Rig {
    scenes: Arc<SceneService>,
    source: SourceId,
    routing: AudioRoutingService,
    engine: Arc<AudioEngine>,
    tap: AudioTapStream,
    canvas: VideoCaptureOpenResult,
    flashes: Starts,
    beeps: Vec<i64>,
    /// Frames since the last loud one.
    quiet: u32,
}

impl Rig {
    fn new(kind: SourceKind) -> Self {
        let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
        let scenes = Arc::new(SceneService::in_memory());
        let scene = scenes.add_scene(Some("Main")).unwrap();
        scenes.set_active(scene).unwrap();
        let (source, _) = scenes.add_source(scene, kind, Some("Clip")).unwrap();
        let engine = AudioEngine::start(
            &AudioEngineConfig::default(),
            Arc::new(FakeDeviceBackend::new()),
            Arc::clone(&clock),
            Arc::new(NoRealtimeThreads),
        )
        .unwrap();
        engine.set_file_decoder(Arc::new(MediaFoundationAudioFiles::new()));
        let engine = Arc::new(engine);
        let routing = AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(UnavailablePresetCodec),
        )
        .unwrap();
        routing.attach_engine(Arc::clone(&engine) as _).unwrap();
        routing
            .follow_scene_audio(&scenes.snapshot(), scenes.active(), &scenes.sounds())
            .unwrap();
        let tap = engine
            .open_tap(
                TapId::Master,
                TapConfig {
                    queue_blocks: 1_000,
                },
            )
            .unwrap();
        let flashes = Starts::default();
        let noted = Arc::clone(&flashes);
        let canvas = ProgramCanvas::new(
            Arc::clone(&scenes),
            CanvasPorts {
                capture: None,
                capture_unavailable: "No capture here.".into(),
                images: Arc::new(ImageFileLoader::new()),
                composer: Arc::new(move |_| {
                    Ok(Box::new(Flashes {
                        starts: Arc::clone(&noted),
                        lit: false,
                    }) as Box<dyn SceneComposer>)
                }),
            },
            CanvasConfig {
                canvas: CANVAS,
                background: [0, 0, 0],
            },
            clock,
        )
        .with_video_files(Arc::new(MediaFoundationVideoFiles::new()));
        let config = VideoCaptureConfig {
            frame_rate: FrameRate { num: 100, den: 1 },
            frame_queue_capacity: 8,
            ..VideoCaptureConfig::default()
        };
        let mut canvas = block_on(canvas.open(&canvas.descriptor(), config)).unwrap();
        canvas.session.start().unwrap();
        Self {
            scenes,
            source,
            routing,
            engine,
            tap,
            canvas,
            flashes,
            beeps: Vec::new(),
            quiet: u32::MAX,
        }
    }

    /// Let the canvas and the engine run for a moment, noting the beeps.
    fn run(&mut self) {
        std::thread::sleep(Duration::from_millis(5));
        while self.canvas.frames.try_recv().is_ok() {}
        while let Ok(block) = self.tap.frames.try_recv() {
            let start = block.frame.pts.as_nanos().unwrap();
            for (index, frame) in (0_i64..).zip(block.frame.data.as_chunks::<8>().0) {
                let left = f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]);
                if left.abs() > 0.1 {
                    if self.quiet > 9_600 {
                        self.beeps.push(start + index * 1_000_000_000 / 48_000);
                    }
                    self.quiet = 0;
                } else {
                    self.quiet = self.quiet.saturating_add(1);
                }
            }
        }
    }

    /// Run until a beep and the flash nearest to it are less than a
    /// picture and a slot of the canvas apart. In Matroska the beep is late
    /// by what the AAC encoder put before the sound, 21 ms here, which Media
    /// Foundation leaves in. A loaded machine may draw a flash late, or drop
    /// a block of a beep: the next loop is another chance. A sound that is
    /// off is off in all of them.
    fn wait_for_beep_with_flash(&mut self, what: &str) {
        let deadline = Instant::now() + Duration::from_secs(60);
        let (beeps, flashes) = (self.beeps.len(), lock(&self.flashes).len());
        loop {
            self.run();
            let seen = lock(&self.flashes)[flashes..].to_vec();
            let offsets: Vec<f64> = self.beeps[beeps..]
                .iter()
                .filter_map(|beep| {
                    seen.iter()
                        .map(|flash| flash - beep)
                        .min_by_key(|o| o.abs())
                })
                .map(|offset| {
                    #[allow(clippy::cast_precision_loss)]
                    let ms = offset as f64 / 1e6;
                    ms
                })
                .collect();
            let near = |ms: &&f64| ms.abs() < 1_000.0 / FPS + SLOT_MS;
            if let Some(ms) = offsets.iter().find(near) {
                println!("{what}: the flash is drawn {ms:+.1} ms after its beep");
                return;
            }
            assert!(
                Instant::now() < deadline,
                "{what}: {} beeps, flashes {offsets:?} ms from them",
                self.beeps.len() - beeps
            );
        }
    }

    fn edit(&self, kind: SourceKind) {
        self.scenes
            .set_source_kind(self.source, kind, None)
            .unwrap();
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = self.canvas.session.stop();
        self.engine.shutdown();
    }
}

#[test]
fn a_video_is_heard_with_its_pictures_through_loops_pause_and_play() {
    let folder = Folder::new("video");
    let Some(path) = folder.clip("clip.mp4", true) else {
        return;
    };
    let video = |paused| {
        SourceKind::VideoFile(VideoFile {
            file: Some(path.clone()),
            paused,
            ..VideoFile::default()
        })
    };
    let mut rig = Rig::new(video(false));
    rig.wait_for_beep_with_flash("first pass");
    rig.wait_for_beep_with_flash("next loop");
    rig.edit(video(true));
    let paused = Instant::now();
    while paused.elapsed() < Duration::from_millis(600) {
        rig.run();
    }
    let heard = rig.beeps.len();
    while paused.elapsed() < Duration::from_millis(3_200) {
        rig.run();
    }
    assert_eq!(rig.beeps.len(), heard, "a paused video is silent");
    rig.edit(video(false));
    rig.wait_for_beep_with_flash("after a pause");
    assert_eq!(rig.routing.scene_sound_troubles(), []);
}

#[test]
fn a_playlist_is_heard_with_its_pictures_through_next_and_says_which_is_silent() {
    let folder = Folder::new("playlist");
    let (Some(first), Some(silent), Some(last)) = (
        folder.clip("first.mp4", true),
        folder.clip("silent.mp4", false),
        folder.clip("last.mkv", true),
    ) else {
        return;
    };
    let playlist = MediaPlaylist {
        files: vec![first, silent.clone(), last],
        ..MediaPlaylist::default()
    };
    let mut rig = Rig::new(SourceKind::MediaPlaylist(playlist.clone()));
    rig.wait_for_beep_with_flash("first file");
    let next = MediaPlaylist {
        cue: playlist.next_cue(0).unwrap(),
        ..playlist.clone()
    };
    rig.edit(SourceKind::MediaPlaylist(next.clone()));
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        rig.run();
        let troubles = rig.routing.scene_sound_troubles();
        if let [(source, trouble)] = &troubles[..] {
            assert_eq!(*source, rig.source);
            assert_eq!(trouble.path, silent);
            assert_eq!(trouble.problem, SoundProblem::NoSound);
            break;
        }
        assert!(Instant::now() < deadline, "the silent file is not said");
    }
    let last = MediaPlaylist {
        cue: next.next_cue(1).unwrap(),
        ..next
    };
    rig.edit(SourceKind::MediaPlaylist(last.clone()));
    rig.wait_for_beep_with_flash("the file cued next");
    assert_eq!(rig.routing.scene_sound_troubles(), [], "heard again");
    let back = MediaPlaylist {
        cue: last.previous_cue(3).unwrap(),
        ..last
    };
    rig.edit(SourceKind::MediaPlaylist(back));
    rig.wait_for_beep_with_flash("the file cued before");
}
