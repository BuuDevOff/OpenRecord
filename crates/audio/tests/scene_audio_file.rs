//! Audio file sources of the scenes heard through the routing and the
//! offline engine (ADR-0274).
//!
//! A WAV file is generated into a temporary folder and placed in a scene;
//! the routing service links it to an input and hands the plan to a
//! manually driven engine whose device backend has no device at all. The
//! file is paced by the test (`pump_audio_files`) on a manual media
//! clock. Nothing opens a device.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::in_memory::InMemoryAudioRoutingRepository;
use openrecord_application::ports::audio_engine::{AudioEnginePort, SourceKey, SourceMetrics};
use openrecord_application::ports::audio_routing::AudioPresetCodec;
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::scene::SceneService;
use openrecord_application::ApplicationError;
use openrecord_audio::files::wav::WavSample;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::testing::wav_file::{TempFolder, WavSpec};
use openrecord_audio::{AudioEngine, AudioEngineConfig, ManualDriver};
use openrecord_domain::audio_routing::{InputKind, RoutingPreset};
use openrecord_domain::ids::{SceneId, SourceId};
use openrecord_domain::source::{AudioFile, SourceKind};
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

/// One second of the pattern at 48 kHz.
const FRAMES: usize = 48_000;

/// Presets are not used here.
struct NoPresets;

impl AudioPresetCodec for NoPresets {
    fn encode(&self, _: &RoutingPreset) -> Result<Vec<u8>, ApplicationError> {
        Err(ApplicationError::NotImplemented("presets"))
    }

    fn decode(&self, _: &[u8]) -> Result<RoutingPreset, ApplicationError> {
        Err(ApplicationError::NotImplemented("presets"))
    }
}

struct Rig {
    clock: Arc<ManualMediaClock>,
    engine: Arc<AudioEngine>,
    driver: ManualDriver,
    scenes: SceneService,
    routing: AudioRoutingService,
    main: SceneId,
    other: SceneId,
    source: SourceId,
    blocks: u64,
    // Kept until the end: the file lives in it.
    _folder: TempFolder,
}

impl Rig {
    /// A looping one-second file in scene "Main", which is active, and an
    /// empty scene "Other".
    fn new(restart_on_activate: bool) -> Self {
        let clock = Arc::new(ManualMediaClock::new());
        clock.set(Timestamp::from_nanos(10_000_000_000)).unwrap();
        let (engine, driver) = AudioEngine::manual(
            &AudioEngineConfig {
                drift_correction: false,
                ..AudioEngineConfig::default()
            },
            Arc::new(FakeDeviceBackend::new()),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        )
        .unwrap();
        let engine = Arc::new(engine);
        let routing = AudioRoutingService::open(
            Arc::new(InMemoryAudioRoutingRepository::default()),
            Arc::new(NoPresets),
        )
        .unwrap();
        routing
            .attach_engine(Arc::clone(&engine) as Arc<dyn AudioEnginePort>)
            .unwrap();
        let folder = TempFolder::new("scene-audio-file");
        let bytes = WavSpec::new(48_000, 2, WavSample::F32).bytes(&pattern_file(FRAMES));
        let path = folder.write("bed.wav", &bytes);
        let scenes = SceneService::in_memory();
        let main = scenes.add_scene(Some("Main")).unwrap();
        let other = scenes.add_scene(Some("Other")).unwrap();
        let (source, _) = scenes
            .add_source(
                main,
                SourceKind::AudioFile(AudioFile {
                    file: Some(path.to_str().unwrap().to_owned()),
                    looping: true,
                    restart_on_activate,
                }),
                Some("Music bed"),
            )
            .unwrap();
        scenes.set_active(main).unwrap();
        let rig = Self {
            clock,
            engine,
            driver,
            scenes,
            routing,
            main,
            other,
            source,
            blocks: 0,
            _folder: folder,
        };
        rig.follow();
        rig
    }

    fn follow(&self) {
        self.routing
            .follow_scene_audio(
                &self.scenes.snapshot(),
                self.scenes.active(),
                None,
                &self.scenes.sounds(),
            )
            .unwrap();
    }

    fn show(&self, scene: SceneId) {
        self.scenes.set_active(scene).unwrap();
        self.follow();
    }

    /// The source of the input linked to the audio file.
    fn key(&self) -> SourceKey {
        let document = self.routing.document();
        let input = document
            .inputs
            .iter()
            .find(|input| input.kind == InputKind::SceneSource(self.source))
            .expect("a linked input");
        SourceKey(input.id.get())
    }

    fn step(&mut self) {
        let deadline = self.driver.next_deadline_ns();
        let now = self.clock.now().ticks;
        if deadline > now {
            self.clock
                .advance(Duration::from_nanos(u64::try_from(deadline - now).unwrap()));
        }
        self.driver.pump_audio_files();
        self.driver.run_block();
        self.blocks += 1;
        if self.blocks.is_multiple_of(5) {
            self.driver.control_tick();
        }
    }

    /// Render `blocks` blocks and return the linked source's output,
    /// left and right.
    fn render(&mut self, blocks: usize) -> (Vec<f32>, Vec<f32>) {
        let key = self.key();
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for _ in 0..blocks {
            self.step();
            if let Some([l, r, ..]) = self.driver.source_output(key) {
                left.extend_from_slice(l);
                right.extend_from_slice(r);
            } else {
                left.extend_from_slice(&[0.0; 480]);
                right.extend_from_slice(&[0.0; 480]);
            }
        }
        (left, right)
    }

    fn metrics(&self) -> SourceMetrics {
        let key = self.key();
        self.engine
            .metrics()
            .sources
            .into_iter()
            .find(|source| source.key == key)
            .expect("the linked input has a source")
    }
}

/// Left and right of frame `n` of the reference pattern: never zero, and
/// no pair repeats within the file.
fn pattern(n: usize) -> (f32, f32) {
    #[allow(clippy::cast_precision_loss)]
    let left = ((n % 251) + 1) as f32 / 512.0;
    #[allow(clippy::cast_precision_loss)]
    let right = -(((n % 241) + 1) as f32) / 512.0;
    (left, right)
}

fn pattern_file(frames: usize) -> Vec<f64> {
    (0..frames)
        .flat_map(|n| {
            let (l, r) = pattern(n);
            [f64::from(l), f64::from(r)]
        })
        .collect()
}

/// The frame of the pattern whose left and right are at `i`, if any.
fn frame_at(left: &[f32], right: &[f32], i: usize) -> Option<usize> {
    (0..FRAMES).find(|&n| pattern(n) == (left[i], right[i]))
}

/// Check that from `start`, `count` frames play the pattern from frame
/// `from`, wrapping at the end of the file.
fn assert_pattern(left: &[f32], right: &[f32], start: usize, from: usize, count: usize) {
    for i in 0..count {
        let expected = pattern((from + i) % FRAMES);
        assert_eq!((left[start + i], right[start + i]), expected, "frame {i}");
    }
}

#[test]
fn a_scene_s_audio_file_is_heard_while_its_scene_is_active() {
    let mut rig = Rig::new(true);
    let (left, right) = rig.render(60);
    let start = left
        .iter()
        .position(|s| *s != 0.0)
        .expect("the file is heard");
    assert_eq!(frame_at(&left, &right, start), Some(0), "from its start");
    assert_pattern(&left, &right, start, 0, left.len() - start);

    // Another scene: the input is muted, the stream stays open.
    rig.show(rig.other);
    rig.render(10);
    let (left, right) = rig.render(20);
    assert!(left.iter().chain(&right).all(|s| *s == 0.0), "silent");
    let metrics = rig.metrics();
    assert_eq!(metrics.reopens, 0);
    assert_eq!(metrics.open_failures, 0);
}

#[test]
fn coming_back_plays_the_file_from_its_start() {
    let mut rig = Rig::new(true);
    rig.render(37);
    rig.show(rig.other);
    rig.render(20);
    rig.show(rig.main);
    let (left, right) = rig.render(60);
    // What the engine buffered before the restart plays out first, as
    // the restart's own test says; then the file's first frame.
    let first = (0..left.len())
        .find(|&i| (left[i], right[i]) == pattern(0))
        .expect("the first frame plays again");
    assert!(first < 48_000 / 10, "restarted within 100 ms: {first}");
    assert_pattern(&left, &right, first, 0, left.len() - first);
    assert_eq!(rig.metrics().reopens, 0);
}

#[test]
fn a_file_that_plays_on_is_not_restarted_when_shown_again() {
    let mut rig = Rig::new(false);
    rig.render(37);
    rig.show(rig.other);
    rig.render(20);
    rig.show(rig.main);
    rig.render(10);
    let (left, right) = rig.render(10);
    let at = frame_at(&left, &right, 0).expect("the file is heard again");
    // It played on, silent, while hidden: well past its first half
    // second, never back at its start.
    assert!(at > 48_000 / 2, "plays on from frame {at}");
    assert_pattern(&left, &right, 0, at, left.len());
}
