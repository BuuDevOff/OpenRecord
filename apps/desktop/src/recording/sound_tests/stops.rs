//! Many recordings with sound, one after the other, on the program Go
//! Live streams from: how long each stop takes, whether each file reads
//! back whole, and whether the memory, the handles and the working set of
//! the process stay where they were (ADR-0479).
//!
//! The picture is a colour composed by WARP and encoded by Microsoft's
//! software encoder, the devices are simulated: no window, no screen, no
//! graphics card. The engine waits as the app's does before it mixes a
//! block, not the longer wait of the other tests here, so a stop is timed
//! as the app stops. Run it alone, it is a measure:
//!
//! ```text
//! cargo test -p openrecord-desktop --release -- --ignored --nocapture --test-threads=1 many_recordings
//! ```
//!
//! `OPENRECORD_STOP_RUNS` is how many recordings, 100 when unset, and
//! `OPENRECORD_STOP_RECORDS_MS` how long each runs, 700 when unset. Built
//! with `--features heap-sites` and `OPENRECORD_HEAP_SITES=PREFIX`, it
//! also writes what holds the heap to `PREFIX.rest.txt`,
//! `PREFIX.recording.txt`, `PREFIX.stopped.txt` and `PREFIX.end.txt`.
//! `OPENRECORD_STOP_ROUTING=starting` records with the routing a new
//! profile starts with, one recorded track and the mix a stream would
//! carry, instead of the saved one with its six tracks.

use openrecord_application::ports::audio_engine::AudioEnginePort as _;
use openrecord_application::ports::resources::ResourceMonitor;
use openrecord_application::services::program_output::ProgramOutputs;
use openrecord_platform::resources::SystemResourceMonitor;

use super::super::program_record::ProgramRecorder;
use super::super::stamp::stamped_muxer;
use super::super::system::system_encoder_tests::{program_with, wait_for, Never};
use super::*;

/// How long after a stop the process is read.
const SETTLES: Duration = Duration::from_millis(400);

/// Private memory, in MiB, that the floor of the last fifth of the
/// recordings may be above that of the second fifth before the test says
/// that it grows.
const GROWS: f64 = 2.0;

/// What the process holds after a recording.
#[derive(Debug, Clone, Copy)]
struct Held {
    private: u64,
    resident: u64,
    handles: u64,
}

fn held(monitor: &SystemResourceMonitor) -> Held {
    Held {
        private: monitor.sample().process_memory_bytes.unwrap_or(0),
        resident: monitor.working_set_bytes().unwrap_or(0),
        handles: monitor.open_handles().unwrap_or(0),
    }
}

/// The times the stop says in its log (`..._ms`), kept by name: what each
/// stage of a stop waited, over all the recordings.
#[derive(Clone, Default)]
struct Stages(Arc<std::sync::Mutex<std::collections::BTreeMap<&'static str, Vec<f64>>>>);

impl tracing::field::Visit for Stages {
    fn record_f64(&mut self, field: &tracing::field::Field, value: f64) {
        if field.name().ends_with("_ms") {
            let mut stages = self.0.lock().unwrap();
            stages.entry(field.name()).or_default().push(value);
        }
    }

    fn record_debug(&mut self, _: &tracing::field::Field, _: &dyn std::fmt::Debug) {}
}

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Stages {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        event.record(&mut self.clone());
    }
}

/// The middle value of `values`.
fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[sorted.len() / 2]
}

/// The value 95 in 100 of `values` stay under.
fn p95(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)]
}

#[allow(clippy::cast_precision_loss)] // bytes shown in MiB
fn mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

/// The engine the app starts, with the wait the app gives it, on the fake
/// devices.
fn app_engine(backend: &FakeDeviceBackend, clock: &Arc<dyn MediaClock>) -> EngineParts {
    EngineParts {
        config: AudioEngineConfig::default(),
        ..engine_parts(backend, clock)
    }
}

#[test]
#[ignore = "records a hundred times with sound, about two minutes; a measure, run alone (see the module)"]
#[allow(clippy::too_many_lines)] // one run: record, stop, read back, count
fn many_recordings_with_sound_stop_whole_and_leave_the_memory_flat() {
    if !mf_available() {
        return;
    }
    let test = "many_recordings_with_sound_stop_whole_and_leave_the_memory_flat";
    let runs: usize = std::env::var("OPENRECORD_STOP_RUNS")
        .ok()
        .and_then(|runs| runs.parse().ok())
        .unwrap_or(100);
    // The stop says its stages in the log; nothing else reads the log of
    // this process, which runs this test alone.
    let stages = Stages::default();
    {
        use tracing_subscriber::layer::SubscriberExt as _;
        let _ = tracing::subscriber::set_global_default(
            tracing_subscriber::registry().with(stages.clone()),
        );
    }
    // How long each recording runs: long ones are for reading the
    // process from outside while it records.
    let records = Duration::from_millis(
        std::env::var("OPENRECORD_STOP_RECORDS_MS")
            .ok()
            .and_then(|length| length.parse().ok())
            .unwrap_or(700),
    );
    // The routing a new profile starts with, or the saved one.
    let starting = std::env::var("OPENRECORD_STOP_ROUTING").is_ok_and(|name| name == "starting");
    let scratch = Scratch::new("stops");
    let clock: Arc<dyn MediaClock> = Arc::new(SystemMediaClock::new());
    let backend = devices();
    let feeder = Feeder::start(backend.clone(), Arc::clone(&clock));
    let audio = Arc::new(AppAudio::start(
        app_engine(&backend, &clock),
        (!starting).then(|| saved_routing(&scratch.0)),
        AudioEncoders::platform(),
    ));
    let Some(program) = program_with(test, Some(Arc::clone(&audio)), &clock) else {
        return;
    };
    wait_for_streams(&backend, if starting { 1 } else { 2 });
    std::thread::sleep(Duration::from_millis(200));
    let outputs = Arc::new(ProgramOutputs::new(
        Arc::clone(&program) as _,
        Arc::new(stamped_muxer()),
    ));
    let recorder = ProgramRecorder::new(program, outputs, Arc::new(Never) as _);
    let monitor = SystemResourceMonitor::new();

    // In a build that counts the heap by call site (`--features
    // heap-sites`), the lists of what holds it before the recordings,
    // during the eleventh, after it and after the last, for
    // `tools/memory/heap_sites.py`.
    #[cfg(feature = "heap-sites")]
    let list = |name: &str| {
        if let Some(prefix) = std::env::var_os("OPENRECORD_HEAP_SITES") {
            let path = format!("{}.{name}.txt", PathBuf::from(prefix).display());
            let _ = openrecord_telemetry::heap_sites::write(Path::new(&path));
        }
    };
    #[cfg(not(feature = "heap-sites"))]
    let list = |_: &str| {};
    list("rest");

    // What the taps of the recordings counted: the blocks that waited in
    // the long ring (ADR-0484), and those that were lost.
    let (mut late, mut dropped) = (0_u64, 0_u64);
    let mut stops = Vec::with_capacity(runs);
    let mut after = Vec::with_capacity(runs);
    for index in 0..runs {
        let path = scratch.0.join(format!("stop-{index}.mp4"));
        let run = recorder
            .launch(&path)
            .expect("the recording starts on the program");
        // Asleep for most of it, so that a long recording is not cut by
        // the wait's own limit nor stirred by its looks.
        std::thread::sleep(records.saturating_sub(Duration::from_millis(700)));
        wait_for("the recording", || run.recorded() >= records);
        if index == 10 {
            list("recording");
        }
        let engine = audio.engine(Duration::ZERO).expect("the engine runs");
        for tap in engine.metrics().taps {
            late = late.max(tap.spilled_blocks);
            dropped += tap.overflow_blocks;
        }
        let asked = Instant::now();
        let file = run.stop().expect("the recording stops");
        let stop = asked.elapsed().as_secs_f64() * 1000.0;
        assert!(file.complete, "recording {index}: {file:?}");
        assert_eq!(file.dropped, 0, "recording {index} lost frames");

        // The file is whole, closed, and holds the sound up to the last
        // picture: no less than the picture but for the encoder's own
        // frame, and no more than its end.
        let data = std::fs::read(&path).expect("the file is closed and readable");
        let movie = fmp4::read(&data).expect("a readable file");
        let tracks = if starting { 2 } else { 7 };
        assert_eq!(
            movie.tracks.len(),
            tracks,
            "the picture and the recorded tracks"
        );
        let video = &movie.tracks[0];
        assert_eq!(video.samples.len() as u64, file.frames);
        let ticks: u64 = video.samples.iter().map(|s| u64::from(s.duration)).sum();
        let span = ticks * u64::from(RATE) / u64::from(video.timescale);
        for track in &movie.tracks[1..] {
            let samples: u64 = track.samples.iter().map(|s| u64::from(s.duration)).sum();
            assert!(
                samples + 4 * 1024 >= span && samples <= span + 4 * 1024,
                "recording {index}: {samples} samples of sound for {span} of picture"
            );
        }
        drop(data);
        std::fs::remove_file(&path).expect("nothing holds the file open");
        let _ = std::fs::remove_file(journal_path_for(&path));

        // What a recording made is let go a little after it: the process
        // is read once that is done.
        std::thread::sleep(SETTLES);
        let now = held(&monitor);
        println!(
            "{index:3}  stop {stop:6.1} ms  {} frames  private {:7.2} MiB  in RAM {:7.2} MiB  {} handles",
            file.frames,
            mib(now.private),
            mib(now.resident),
            now.handles
        );
        stops.push(stop);
        after.push(now);
        if index == 10 {
            list("stopped");
        }
    }
    list("end");
    assert!(audio.stop(), "the engine stops");
    drop(feeder);

    let low = stops.iter().copied().fold(f64::INFINITY, f64::min);
    let high = stops.iter().copied().fold(0.0, f64::max);
    println!(
        "\n== {runs} stops ({} build) ==\nmedian {:.1} ms, P95 {:.1} ms, {low:.1} to {high:.1} ms",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        median(&stops),
        p95(&stops),
    );
    println!("taps: {late} blocks at most waited in the long ring of one, {dropped} lost");
    assert_eq!(dropped, 0, "a tap lost blocks");
    for (stage, times) in stages.0.lock().unwrap().iter() {
        println!(
            "{stage:12} median {:6.1} ms, P95 {:6.1} ms  ({} read)",
            median(times),
            p95(times),
            times.len()
        );
    }
    if runs >= 40 {
        // The first recordings warm what is made once; what matters is
        // whether the rest grows: the fifth of the runs after the first
        // fifth against the last fifth. What a recording made may still
        // be held when the process is read, so each fifth is taken at its
        // lowest: the floor it comes back to.
        let part = runs / 5;
        let early = &after[part..2 * part];
        let late = &after[runs - part..];
        let floor =
            |part: &[Held], field: fn(&Held) -> u64| part.iter().map(field).min().unwrap_or(0);
        let grown = |field: fn(&Held) -> u64| mib(floor(late, field)) - mib(floor(early, field));
        let private = grown(|held| held.private);
        let resident = grown(|held| held.resident);
        let handles = (
            floor(early, |held| held.handles),
            floor(late, |held| held.handles),
        );
        println!(
            "the floor from recordings {}-{} to the last {part}: private {private:+.2} MiB, in RAM {resident:+.2} MiB, \
             handles {} -> {}",
            part,
            2 * part - 1,
            handles.0,
            handles.1,
        );
        assert!(private < GROWS, "the memory grows: {private:+.2} MiB");
        assert!(
            handles.1 <= handles.0 + 4,
            "handles grow: {} -> {}",
            handles.0,
            handles.1
        );
    }
}
