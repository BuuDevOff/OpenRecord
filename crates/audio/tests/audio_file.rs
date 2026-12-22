//! Audio files as routing inputs, through the offline engine (ADR-0173).
//!
//! Every file is generated into a temporary folder and played by a
//! manually driven engine whose device backend has no device at all:
//! the file streams are paced by the test (`pump_audio_files`), block by
//! block, on a manual media clock. Nothing opens a device.

use std::sync::Arc;
use std::time::Duration;

use openrecord_application::ports::audio::{
    AudioEndpointId, AudioFlow, DeviceRef, EndpointSelector, StreamMode,
};
use openrecord_application::ports::audio_engine::{audio_file_endpoint, AudioFileSource};
use openrecord_application::ports::audio_engine::{
    AudioEnginePort, GraphPlan, MixPlan, NodeKey, SourceKey, SourceMetrics, SourcePlan,
};
use openrecord_audio::files::wav::WavSample;
use openrecord_audio::testing::fake_backend::FakeDeviceBackend;
use openrecord_audio::testing::signal::{goertzel_amplitude, sine};
use openrecord_audio::testing::wav_file::{TempFolder, WavSpec};
use openrecord_audio::{AudioEngine, AudioEngineConfig, ManualDriver};
use openrecord_media_core::{ManualMediaClock, MediaClock, Timestamp};

const KEY: SourceKey = SourceKey(1);

/// A manually driven engine over a backend without devices.
struct Rig {
    clock: Arc<ManualMediaClock>,
    engine: AudioEngine,
    driver: ManualDriver,
    folder: TempFolder,
    blocks: u64,
}

impl Rig {
    fn new(drift_correction: bool) -> Self {
        let clock = Arc::new(ManualMediaClock::new());
        clock.set(Timestamp::from_nanos(10_000_000_000)).unwrap();
        let config = AudioEngineConfig {
            drift_correction,
            ..AudioEngineConfig::default()
        };
        let (engine, driver) = AudioEngine::manual(
            &config,
            Arc::new(FakeDeviceBackend::new()),
            Arc::clone(&clock) as Arc<dyn MediaClock>,
        )
        .unwrap();
        Self {
            clock,
            engine,
            driver,
            folder: TempFolder::new("audio-file"),
            blocks: 0,
        }
    }

    /// Write `bytes` as `name` and play it as source `key`'s file.
    fn play(&self, key: SourceKey, name: &str, bytes: &[u8], looping: bool) -> String {
        let path = self.folder.write(name, bytes);
        let path = path.to_str().unwrap().to_owned();
        self.play_path(key, &path, looping);
        path
    }

    fn play_path(&self, key: SourceKey, path: &str, looping: bool) {
        self.engine
            .set_audio_files(vec![AudioFileSource::new(key, path, looping)]);
        self.apply(&[file_source(key, path)], None);
    }

    fn apply(&self, sources: &[SourcePlan], graph: Option<GraphPlan>) {
        self.engine
            .apply(MixPlan {
                sources: sources.to_vec(),
                graph,
                effects: None,
            })
            .unwrap();
    }

    /// Advance to the next block's deadline, deliver the file packets
    /// due, render the block.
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

    /// Render `blocks` blocks and return source `key`'s output, left and
    /// right, after its trim.
    fn render(&mut self, key: SourceKey, blocks: usize) -> (Vec<f32>, Vec<f32>) {
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for _ in 0..blocks {
            self.step();
            // No stream open: nothing in the source's slot, silence.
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

    fn metrics(&self, key: SourceKey) -> SourceMetrics {
        self.engine
            .metrics()
            .sources
            .into_iter()
            .find(|s| s.key == key)
            .expect("the source is planned")
    }
}

fn file_source(key: SourceKey, path: &str) -> SourcePlan {
    SourcePlan {
        key,
        label: "Music".to_owned(),
        endpoint: EndpointSelector::Device(DeviceRef {
            flow: AudioFlow::Capture,
            id: audio_file_endpoint(key, path),
            name_hint: None,
        }),
        mode: StreamMode::Capture,
        gain: 1.0,
        muted: false,
        sync_offset: Duration::ZERO,
    }
}

/// Left and right of frame `n` of the reference pattern: never zero,
/// never repeating within a few hundred frames, exact in every format.
fn pattern(n: usize) -> (f64, f64) {
    #[allow(clippy::cast_precision_loss)]
    let left = ((n % 251) + 1) as f64 / 512.0;
    #[allow(clippy::cast_precision_loss)]
    let right = -(((n % 241) + 1) as f64) / 512.0;
    (left, right)
}

fn pattern_file(frames: usize) -> Vec<f64> {
    (0..frames)
        .flat_map(|n| {
            let (l, r) = pattern(n);
            [l, r]
        })
        .collect()
}

/// Index of the first non-zero sample.
fn first_sound(samples: &[f32]) -> usize {
    samples
        .iter()
        .position(|s| *s != 0.0)
        .expect("the file is heard")
}

/// Check that `left`/`right` play the pattern of a `frames`-frame file
/// from `start` on, `count` frames, the file wrapping when `looping`.
#[allow(clippy::cast_possible_truncation)]
fn assert_pattern(left: &[f32], right: &[f32], start: usize, frames: usize, count: usize) {
    for i in 0..count {
        let (l, r) = pattern(i % frames);
        assert_eq!(left[start + i], l as f32, "left, frame {i}");
        assert_eq!(right[start + i], r as f32, "right, frame {i}");
    }
}

#[test]
fn a_48_khz_file_plays_bit_exact_through_its_loop_seam() {
    let mut rig = Rig::new(false);
    // 1.3 s: more than the reader's half-second ring, so it wraps.
    let frames = 62_400;
    let bytes = WavSpec::new(48_000, 2, WavSample::F32).bytes(&pattern_file(frames));
    rig.play(KEY, "pattern.wav", &bytes, true);
    let (left, right) = rig.render(KEY, 400);
    let start = first_sound(&left);
    assert!(left[..start].iter().all(|s| *s == 0.0));
    assert!(right[..start].iter().all(|s| *s == 0.0));
    let count = left.len() - start;
    assert!(count > 2 * frames, "{count} frames heard: two seams");
    assert_pattern(&left, &right, start, frames, count);
    let metrics = rig.metrics(KEY);
    assert_eq!(metrics.reopens, 0);
    assert_eq!(metrics.open_failures, 0);
    assert_eq!(metrics.underrun_blocks, 0);
    assert_eq!(metrics.format.unwrap().sample_rate, 48_000);
}

#[test]
fn every_sample_format_reaches_the_mix_unchanged() {
    for sample in [
        WavSample::U8,
        WavSample::I16,
        WavSample::I24,
        WavSample::I32,
        WavSample::F32,
        WavSample::F64,
    ] {
        let mut rig = Rig::new(false);
        let frames = 4_800;
        let bytes = WavSpec::new(48_000, 2, sample).bytes(&pattern_file(frames));
        rig.play(KEY, "format.wav", &bytes, true);
        let (left, right) = rig.render(KEY, 60);
        if sample == WavSample::U8 {
            // The pattern's steps of 1/512 need 10 bits: an 8-bit file
            // holds the nearest of its 256 levels, exactly, and its
            // first frame rounds to silence.
            let level = |v: f64| (v * 128.0).round() / 128.0;
            let first = (0..frames).find(|&n| level(pattern(n).0) != 0.0).unwrap();
            let start = first_sound(&left) - first;
            for i in 0..2 * frames {
                let (l, r) = pattern(i % frames);
                #[allow(clippy::cast_possible_truncation)]
                let expected = (level(l) as f32, level(r) as f32);
                assert_eq!((left[start + i], right[start + i]), expected, "frame {i}");
            }
        } else {
            let start = first_sound(&left);
            assert_pattern(&left, &right, start, frames, 2 * frames);
        }
    }
}

/// Play a 1 kHz tone of amplitude 0.5 stored at `rate` with `channels`
/// and measure it in the mix, at 48 kHz, after a second.
fn tone_level(rate: u32, channels: u16, sample: WavSample, mask: Option<u32>) -> (f64, f64) {
    let mut rig = Rig::new(true);
    let tone = sine(1_000.0, 0.5, rate, rate as usize * 2);
    let samples: Vec<f64> = tone
        .iter()
        .flat_map(|&s| std::iter::repeat_n(f64::from(s), usize::from(channels)))
        .collect();
    let spec = WavSpec {
        extensible: mask,
        ..WavSpec::new(rate, channels, sample)
    };
    rig.play(KEY, "tone.wav", &spec.bytes(&samples), true);
    let (left, right) = rig.render(KEY, 150);
    // The last half second: 500 whole periods.
    let window = 24_000;
    let at = left.len() - window;
    (
        goertzel_amplitude(&left[at..], 1_000.0, 48_000),
        goertzel_amplitude(&right[at..], 1_000.0, 48_000),
    )
}

#[test]
fn files_at_other_rates_are_resampled_to_the_engine_rate() {
    for (rate, sample) in [
        (44_100, WavSample::I16),
        (96_000, WavSample::I24),
        (22_050, WavSample::F32),
        (8_000, WavSample::I32),
    ] {
        let (left, right) = tone_level(rate, 2, sample, None);
        // A tone read at the wrong rate would land elsewhere: 1 kHz
        // keeps its amplitude only if the rate is converted.
        assert!((left - 0.5).abs() < 0.01, "{rate} Hz left {left}");
        assert!((right - 0.5).abs() < 0.01, "{rate} Hz right {right}");
    }
}

#[test]
fn mono_and_surround_files_are_mapped_to_the_stereo_input() {
    let (left, right) = tone_level(44_100, 1, WavSample::I16, None);
    assert!((left - 0.5).abs() < 0.01, "mono left {left}");
    assert!((right - 0.5).abs() < 0.01, "mono right {right}");
    // 5.1 (FL FR FC LFE BL BR) with the tone on every channel: the
    // engine's downmix gives each side more than one channel's worth.
    let (left, right) = tone_level(48_000, 6, WavSample::I16, Some(0x3F));
    assert!(
        left > 0.5 && (left - right).abs() < 1e-6,
        "5.1 {left} {right}"
    );
}

#[test]
fn a_file_that_does_not_loop_goes_silent_and_stays_open() {
    let mut rig = Rig::new(false);
    let frames = 9_600;
    let bytes = WavSpec::new(48_000, 2, WavSample::I16).bytes(&pattern_file(frames));
    rig.play(KEY, "once.wav", &bytes, false);
    let (left, right) = rig.render(KEY, 200);
    let start = first_sound(&left);
    assert_pattern(&left, &right, start, frames, frames);
    let end = start + frames;
    assert!(left[end..].iter().all(|s| *s == 0.0));
    assert!(right[end..].iter().all(|s| *s == 0.0));
    assert!(
        left.len() - end > 48_000,
        "a second of silence after the end"
    );
    // The engine did not take the end of the file for a lost device.
    let metrics = rig.metrics(KEY);
    assert_eq!(metrics.reopens, 0);
    assert_eq!(metrics.open_failures, 0);
    assert_eq!(metrics.underrun_blocks, 0);
}

#[test]
fn a_loop_setting_changed_while_playing_applies_without_a_reopen() {
    let mut rig = Rig::new(false);
    let frames = 9_600;
    let bytes = WavSpec::new(48_000, 2, WavSample::I16).bytes(&pattern_file(frames));
    let path = rig.play(KEY, "bed.wav", &bytes, false);
    rig.render(KEY, 5);
    // Same file, same endpoint: only the setting changes.
    rig.engine
        .set_audio_files(vec![AudioFileSource::new(KEY, path.as_str(), true)]);
    rig.apply(&[file_source(KEY, &path)], None);
    // The reader had read the whole file, end included, into its ring; it
    // sees the setting at its next wake-up (every 2 ms) and goes on from
    // the first frame. A manual engine renders far faster than real time,
    // so give it that moment.
    std::thread::sleep(Duration::from_millis(50));
    let (left, right) = rig.render(KEY, 100);
    let start = first_sound(&left);
    let heard = left.len() - start;
    assert!(heard > 3 * frames, "{heard} frames heard");
    // The file plays on through its end, three times over, from
    // wherever the window starts.
    let offset = (0..frames)
        .find(|&n| {
            let (l, r) = pattern(n);
            #[allow(clippy::cast_possible_truncation)]
            let found = (left[start].to_bits(), right[start].to_bits())
                == ((l as f32).to_bits(), (r as f32).to_bits());
            found
        })
        .unwrap();
    for i in 0..heard {
        let (l, r) = pattern((offset + i) % frames);
        #[allow(clippy::cast_possible_truncation)]
        let expected = (l as f32, r as f32);
        assert_eq!((left[start + i], right[start + i]), expected, "frame {i}");
    }
    assert_eq!(rig.metrics(KEY).reopens, 0);
}

#[test]
fn a_restart_plays_the_file_from_its_first_frame() {
    let mut rig = Rig::new(false);
    let frames = 9_600;
    let bytes = WavSpec::new(48_000, 2, WavSample::I16).bytes(&pattern_file(frames));
    rig.play(KEY, "jingle.wav", &bytes, false);
    rig.render(KEY, 150);
    // Long ended: silence.
    let (left, _) = rig.render(KEY, 10);
    assert!(left.iter().all(|s| *s == 0.0));
    assert!(rig.engine.restart_audio_file(KEY));
    assert!(!rig.engine.restart_audio_file(SourceKey(99)));
    let (left, right) = rig.render(KEY, 60);
    let start = first_sound(&left);
    assert_pattern(&left, &right, start, frames, frames);
    assert!(left[start + frames..].iter().all(|s| *s == 0.0));

    // A restart in the middle of a looping file starts it over at once.
    // One second long, so no seam of its own comes before the restart.
    let frames = 48_000;
    let bytes = WavSpec::new(48_000, 2, WavSample::I16).bytes(&pattern_file(frames));
    let mut rig = Rig::new(false);
    rig.play(KEY, "loop.wav", &bytes, true);
    rig.render(KEY, 37);
    assert!(rig.engine.restart_audio_file(KEY));
    let (left, right) = rig.render(KEY, 60);
    // What was buffered before the restart plays out first; then the
    // file starts again at frame 0.
    let first = (0..left.len())
        .find(|&i| {
            let (l, r) = pattern(0);
            #[allow(clippy::cast_possible_truncation)]
            let found = (left[i].to_bits(), right[i].to_bits())
                == ((l as f32).to_bits(), (r as f32).to_bits());
            found
        })
        .expect("the first frame plays again");
    assert!(first < 48_000 / 10, "restarted within 100 ms: {first}");
    assert_pattern(&left, &right, first, frames, left.len() - first);
}

#[test]
fn the_trim_and_the_strip_set_the_file_s_volume() {
    let mut rig = Rig::new(false);
    let frames = 4_800;
    let bytes = WavSpec::new(48_000, 2, WavSample::F32).bytes(&pattern_file(frames));
    let path = rig.play(KEY, "volume.wav", &bytes, true);
    let mut source = file_source(KEY, &path);
    source.gain = 0.5;
    let mut graph = GraphPlan::default_for(std::slice::from_ref(&source));
    let input = graph
        .nodes
        .iter_mut()
        .find(|n| n.key == NodeKey::Input(KEY))
        .unwrap();
    input.gain = 0.25;
    rig.apply(&[source], Some(graph));
    rig.render(KEY, 40);
    for _ in 0..10 {
        rig.step();
        let trimmed = rig.driver.source_output(KEY).unwrap()[0].clone();
        let strip = rig.driver.node_output(NodeKey::Input(KEY)).unwrap();
        for (frame, value) in trimmed.iter().enumerate() {
            assert!(*value != 0.0);
            // Trim 0.5 on the file, then the fader at 0.25: both exact.
            assert_eq!(strip.channel(0)[frame], value * 0.25);
        }
        // Every block holds the pattern's loudest left sample, halved.
        let largest = trimmed.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
        #[allow(clippy::cast_possible_truncation)]
        let full = (pattern(250).0 * 0.5) as f32;
        assert_eq!(largest, full);
    }
}

#[test]
fn a_missing_or_unreadable_file_leaves_the_input_silent_and_is_retried() {
    let mut rig = Rig::new(false);
    let missing = rig.folder.path().join("missing.wav");
    let missing = missing.to_str().unwrap().to_owned();
    rig.play_path(KEY, &missing, true);
    let (left, _) = rig.render(KEY, 30);
    assert!(left.iter().all(|s| *s == 0.0));
    let metrics = rig.metrics(KEY);
    assert!(metrics.open_failures >= 1);
    assert!(metrics.endpoint.is_none());

    // Not a WAV file: refused the same way, by its format.
    let mut rig = Rig::new(false);
    rig.play(KEY, "notes.wav", b"just some text, not audio", true);
    let (left, _) = rig.render(KEY, 30);
    assert!(left.iter().all(|s| *s == 0.0));
    assert!(rig.metrics(KEY).open_failures >= 1);

    // A file endpoint nobody registered is not found either.
    let mut rig = Rig::new(false);
    rig.apply(&[file_source(KEY, "never-registered.wav")], None);
    rig.render(KEY, 10);
    assert!(rig.metrics(KEY).open_failures >= 1);
}

#[test]
fn a_file_written_after_the_plan_is_picked_up_by_the_retries() {
    let mut rig = Rig::new(false);
    let path = rig.folder.path().join("later.wav");
    let path_text = path.to_str().unwrap().to_owned();
    rig.play_path(KEY, &path_text, true);
    rig.render(KEY, 10);
    let frames = 4_800;
    let bytes = WavSpec::new(48_000, 2, WavSample::I16).bytes(&pattern_file(frames));
    std::fs::write(&path, bytes).unwrap();
    // Retries back off up to 5 s.
    let (left, right) = rig.render(KEY, 1_000);
    let start = first_sound(&left);
    assert_pattern(&left, &right, start, frames, 2 * frames);
}

#[test]
fn another_path_reopens_the_input_on_the_new_file() {
    let mut rig = Rig::new(false);
    let frames = 4_800;
    let first = WavSpec::new(48_000, 2, WavSample::I16).bytes(&pattern_file(frames));
    let first_path = rig.play(KEY, "first.wav", &first, true);
    rig.render(KEY, 30);
    let silence = WavSpec::new(48_000, 2, WavSample::I16).bytes(&vec![0.0; frames * 2]);
    let second_path = rig.play(KEY, "second.wav", &silence, true);
    assert_ne!(
        audio_file_endpoint(KEY, &first_path),
        audio_file_endpoint(KEY, &second_path)
    );
    rig.render(KEY, 30);
    let (left, _) = rig.render(KEY, 30);
    assert!(left.iter().all(|s| *s == 0.0), "the silent file plays");
    let metrics = rig.metrics(KEY);
    assert_eq!(
        metrics.endpoint,
        Some(audio_file_endpoint(KEY, &second_path))
    );
    // The endpoint the engine reports never carries the path.
    let shown = metrics.endpoint.unwrap();
    assert!(!shown.as_str().contains("second"));
    assert_ne!(shown, AudioEndpointId::new(second_path));
}

#[test]
fn a_device_source_and_a_file_mix_side_by_side() {
    let backend = FakeDeviceBackend::new();
    backend.add_endpoint(
        "speakers",
        "Speakers",
        AudioFlow::Render,
        openrecord_audio::testing::fake_backend::default_format(48_000, 2),
    );
    let clock = Arc::new(ManualMediaClock::new());
    clock.set(Timestamp::from_nanos(10_000_000_000)).unwrap();
    let (engine, _driver) = AudioEngine::manual(
        &AudioEngineConfig::default(),
        Arc::new(backend.clone()),
        Arc::clone(&clock) as Arc<dyn MediaClock>,
    )
    .unwrap();
    // The backend's devices are listed; files are not devices.
    let listed = engine.endpoints().unwrap();
    assert_eq!(listed.len(), 1);
    let folder = TempFolder::new("audio-file-mix");
    let path = folder.write(
        "bed.wav",
        &WavSpec::new(48_000, 2, WavSample::I16).bytes(&pattern_file(480)),
    );
    let path = path.to_str().unwrap();
    engine.set_audio_files(vec![AudioFileSource::new(SourceKey(2), path, true)]);
    let desktop = SourcePlan {
        key: SourceKey(1),
        label: "Desktop".to_owned(),
        endpoint: EndpointSelector::Default(AudioFlow::Render),
        mode: StreamMode::Loopback,
        gain: 1.0,
        muted: false,
        sync_offset: Duration::ZERO,
    };
    engine
        .apply(MixPlan {
            sources: vec![desktop, file_source(SourceKey(2), path)],
            graph: None,
            effects: None,
        })
        .unwrap();
    assert_eq!(backend.running_streams().len(), 1, "one device stream");
    let metrics = engine.metrics();
    let file = metrics
        .sources
        .iter()
        .find(|s| s.key == SourceKey(2))
        .unwrap();
    assert_eq!(file.format.unwrap().channels, 2);
    assert_eq!(file.open_failures, 0);
}
