//! What the watch says of missing sound, read by read.

use std::sync::{Arc, Mutex};

use openrecord_application::ports::audio::AudioStreamMetrics;
use openrecord_application::ports::audio_engine::{SourceSyncMetrics, MAX_METER_CHANNELS};
use openrecord_domain::audio_routing::default_document;
use openrecord_domain::audio_routing::InputKind;

use super::*;

fn source(key: SourceKey, status: SourceStatus) -> SourceMetrics {
    SourceMetrics {
        key,
        status,
        endpoint: None,
        matched_by_name: false,
        format: None,
        device: AudioStreamMetrics::default(),
        packets: 0,
        frames: 0,
        overrun_frames: 0,
        underrun_blocks: 0,
        idle_blocks: 0,
        idle_resumes: 0,
        gap_frames: 0,
        discontinuities: 0,
        timestamp_errors: 0,
        resyncs: 0,
        reopens: 0,
        open_failures: 0,
        sync: SourceSyncMetrics::default(),
    }
}

/// The default routing, whose one input is Desktop Audio, with an input
/// of `kind`; and the key of that input.
fn with_input(name: &str, kind: InputKind) -> (RoutingDocument, SourceKey) {
    let mut document = default_document();
    document
        .add_input_command(name, kind)
        .apply(&mut document)
        .unwrap();
    let key = SourceKey(document.inputs.last().unwrap().id.get());
    (document, key)
}

/// `count` reads of `status` for the input `key`: everything said.
fn reads(
    missing: &mut BTreeMap<SourceKey, Missing>,
    document: &RoutingDocument,
    key: SourceKey,
    status: SourceStatus,
    count: u32,
) -> Vec<SoundNews> {
    (0..count)
        .flat_map(|_| follow(missing, document, &[source(key, status)]))
        .collect()
}

#[test]
fn an_input_that_stays_missing_is_said_once_and_so_is_its_return() {
    let (document, mic) = with_input("Mic", InputKind::DefaultCapture);
    let mut missing = BTreeMap::new();
    let lost = SourceStatus::Reconnecting;
    let back = SourceStatus::Running;
    let said = reads(&mut missing, &document, mic, lost, MISSING_READS - 1);
    assert_eq!(said, [], "a device that closes and opens again");
    assert_eq!(reads(&mut missing, &document, mic, back, 1), []);
    let said = reads(&mut missing, &document, mic, lost, MISSING_READS * 3);
    assert_eq!(said, [SoundNews::Missing("Mic".into())]);
    let said = reads(&mut missing, &document, mic, back, 3);
    assert_eq!(said, [SoundNews::Back("Mic".into())]);
    let said = reads(&mut missing, &document, mic, lost, MISSING_READS);
    assert_eq!(said, [SoundNews::Missing("Mic".into())], "a second loss");
    // Muted, then not: it is missed again.
    let mut muted = document.clone();
    muted.inputs.last_mut().unwrap().strip.muted = true;
    assert_eq!(reads(&mut missing, &muted, mic, lost, MISSING_READS), []);
    let said = reads(&mut missing, &document, mic, lost, MISSING_READS);
    assert_eq!(said, [SoundNews::Missing("Mic".into())]);
}

#[test]
fn an_input_opened_for_the_first_time_is_not_missing() {
    let (document, mic) = with_input("Mic", InputKind::DefaultCapture);
    let mut missing = BTreeMap::new();
    let starting = SourceStatus::Starting;
    assert_eq!(reads(&mut missing, &document, mic, starting, 20), []);
}

#[test]
fn a_closed_application_and_an_input_only_heard_are_not_missing() {
    let game = InputKind::Application {
        executable: "game.exe".into(),
    };
    let (document, key) = with_input("Game", game);
    let mut missing = BTreeMap::new();
    let lost = SourceStatus::Reconnecting;
    assert_eq!(reads(&mut missing, &document, key, lost, 20), []);
    let (mut document, key) = with_input("Mic", InputKind::DefaultCapture);
    document.inputs.last_mut().unwrap().monitor = MonitorMode::MonitorOnly;
    assert_eq!(reads(&mut missing, &document, key, lost, 20), []);
}

#[test]
fn silence_is_said_once_for_what_runs_and_again_for_the_next() {
    let said = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&said);
    let mut watch = SoundWatch::new(
        Box::new(default_document),
        // A stream without sound; a recording alone has some.
        Box::new(|live| live),
        Box::new(Vec::clear),
        Box::new(|| recording(false)),
        Box::new(move |news| heard.lock().unwrap().push(news)),
    );
    let steps = STEPS_PER_READ * 4;
    for _ in 0..steps {
        watch.step(None, true, false);
    }
    assert_eq!(*said.lock().unwrap(), []);
    for _ in 0..steps {
        watch.step(None, true, true);
    }
    assert_eq!(*said.lock().unwrap(), [SoundNews::Silent]);
    watch.step(None, false, false);
    watch.step(None, true, true);
    assert_eq!(said.lock().unwrap().len(), 2);
}

/// A stereo meter of `target` whose right channel peaks at `peak`.
fn meter(target: MeterTarget, peak: f32) -> MeterLevels {
    let mut peak_dbfs = [f32::NEG_INFINITY; MAX_METER_CHANNELS];
    peak_dbfs[1] = peak;
    MeterLevels {
        target,
        channels: 2,
        peak_dbfs,
        hold_dbfs: peak_dbfs,
        rms_dbfs: peak_dbfs,
        clip_mask: 0,
        blocks: 1,
    }
}

const NOTHING: f32 = f32::NEG_INFINITY;

/// How many times the silence is said over `reads`.
fn quiet_said(heard: &mut Heard, peak: Option<f32>, reads: u32) -> usize {
    (0..reads).filter(|_| heard.read(peak)).count()
}

#[test]
fn a_silence_from_the_start_is_said_once() {
    let mut heard = Heard::default();
    assert_eq!(quiet_said(&mut heard, Some(NOTHING), QUIET_READS - 1), 0);
    assert_eq!(quiet_said(&mut heard, Some(NOTHING), QUIET_READS * 3), 1);
}

#[test]
fn a_silence_after_a_sound_is_not_said() {
    let mut heard = Heard::default();
    assert_eq!(quiet_said(&mut heard, Some(NOTHING), QUIET_READS - 1), 0);
    assert_eq!(quiet_said(&mut heard, Some(-40.0), 1), 0);
    assert_eq!(quiet_said(&mut heard, Some(NOTHING), QUIET_READS * 3), 0);
    // A word as soon as it starts, over what played before.
    let mut heard = Heard::default();
    for peak in [-20.0, -32.0, -30.0, -42.0] {
        assert!(!heard.read(Some(peak)));
    }
    assert_eq!(quiet_said(&mut heard, Some(NOTHING), QUIET_READS * 3), 0);
}

#[test]
fn a_meter_still_falling_at_the_start_hides_no_silence() {
    let mut heard = Heard::default();
    for peak in [0.0, -12.0, -24.0, -36.0, -48.0, -60.0, -72.0] {
        assert!(!heard.read(Some(peak)));
    }
    assert_eq!(quiet_said(&mut heard, Some(NOTHING), QUIET_READS), 1);
}

#[test]
fn what_is_not_measured_is_not_silent() {
    let mut heard = Heard::default();
    assert_eq!(quiet_said(&mut heard, None, QUIET_READS * 3), 0);
    for output in [Output::Recording, Output::Stream] {
        assert_eq!(highest_peak(&default_document(), output, &[]), None);
    }
}

#[test]
fn only_what_is_recorded_or_streamed_counts() {
    let document = default_document();
    let track = MeterTarget::Track(document.tracks[0].id);
    // The Master bus is streamed; a recording does not hold it.
    let levels = [meter(track, NOTHING), meter(MeterTarget::Master, -12.0)];
    let peak = |output, levels: &[MeterLevels]| highest_peak(&document, output, levels);
    assert_eq!(peak(Output::Recording, &levels), Some(NOTHING));
    assert_eq!(peak(Output::Stream, &levels), Some(-12.0));
    // An input heard that reaches neither.
    let input = MeterTarget::Source(SourceKey(document.inputs[0].id.get()));
    let levels = [meter(track, NOTHING), meter(input, -12.0)];
    assert_eq!(peak(Output::Recording, &levels), Some(NOTHING));
    assert_eq!(peak(Output::Stream, &levels), None);
}

#[test]
fn the_noise_of_a_microphone_is_a_sound_and_what_is_left_under_it_is_not() {
    let mut heard = Heard::default();
    assert_eq!(quiet_said(&mut heard, Some(-70.0), 2), 0);
    assert!(heard.settled);
    let mut heard = Heard::default();
    assert_eq!(quiet_said(&mut heard, Some(-91.0), QUIET_READS), 1);
}

#[test]
fn what_the_user_silenced_is_not_reported() {
    let document = default_document();
    let track = MeterTarget::Track(document.tracks[0].id);
    let levels = [meter(track, NOTHING), meter(MeterTarget::Master, NOTHING)];
    let silenced = |change: &dyn Fn(&mut RoutingDocument), output| {
        let mut document = document.clone();
        change(&mut document);
        highest_peak(&document, output, &levels)
    };
    for output in [Output::Recording, Output::Stream] {
        assert_eq!(silenced(&|_| {}, output), Some(NOTHING));
        let muted = silenced(&|document| document.inputs[0].strip.muted = true, output);
        assert_eq!(muted, None, "the input, in {output:?}");
        let down = silenced(&|document| document.inputs[0].strip.gain = 0.0, output);
        assert_eq!(down, None, "its fader, in {output:?}");
    }
    let tracks = |document: &mut RoutingDocument| {
        for track in &mut document.tracks {
            track.strip.muted = true;
        }
    };
    assert_eq!(silenced(&tracks, Output::Recording), None);
    let buses = |document: &mut RoutingDocument| {
        for bus in &mut document.buses {
            bus.strip.muted = true;
        }
    };
    assert_eq!(silenced(&buses, Output::Stream), None);
}

fn recording(paused: bool) -> RecorderStatus {
    RecorderStatus::Recording {
        path: "recording.mkv".into(),
        recorded: std::time::Duration::ZERO,
        note: None,
        paused,
    }
}

/// A watch over the default routing whose meters show `peak`, and the main
/// recording.
struct Listening {
    watch: SoundWatch,
    main: Arc<Mutex<RecorderStatus>>,
    peak: Arc<Mutex<f32>>,
    /// How often the meters were read.
    looks: Arc<Mutex<u32>>,
    said: Arc<Mutex<Vec<SoundNews>>>,
}

impl Listening {
    fn to(main: RecorderStatus, peak: f32) -> Self {
        let main = Arc::new(Mutex::new(main));
        let peak = Arc::new(Mutex::new(peak));
        let looks = Arc::new(Mutex::new(0));
        let said = Arc::new(Mutex::new(Vec::new()));
        let track = MeterTarget::Track(default_document().tracks[0].id);
        let watch = SoundWatch::new(
            Box::new(default_document),
            Box::new(|_| false),
            Box::new({
                let (peak, looks) = (Arc::clone(&peak), Arc::clone(&looks));
                move |levels| {
                    *looks.lock().unwrap() += 1;
                    let peak = *peak.lock().unwrap();
                    levels.clear();
                    levels.extend([meter(track, peak), meter(MeterTarget::Master, peak)]);
                }
            }),
            Box::new({
                let main = Arc::clone(&main);
                move || main.lock().unwrap().clone()
            }),
            Box::new({
                let said = Arc::clone(&said);
                move |news| said.lock().unwrap().push(news)
            }),
        );
        Self {
            watch,
            main,
            peak,
            looks,
            said,
        }
    }

    /// How many times the silence was said so far, `reads` reads later.
    fn after(&mut self, reads: u32, live: bool) -> usize {
        for _ in 0..reads {
            self.watch.listen(&default_document(), live);
        }
        self.said.lock().unwrap().len()
    }

    fn main_is(&self, status: RecorderStatus) {
        *self.main.lock().unwrap() = status;
    }

    fn sounds(&self, peak: f32) {
        *self.peak.lock().unwrap() = peak;
    }
}

fn nothing_recorded() -> RecorderStatus {
    RecorderStatus::Ready {
        setup: String::new(),
        last: None,
        problem: None,
    }
}

#[test]
fn a_paused_recording_counts_neither_its_silence_nor_its_sound() {
    let mut listening = Listening::to(recording(false), NOTHING);
    assert_eq!(listening.after(QUIET_READS - 1, false), 0);
    listening.main_is(recording(true));
    assert_eq!(listening.after(QUIET_READS * 3, false), 0, "paused");
    // Somebody speaks while it is paused: the file holds none of it.
    listening.sounds(-12.0);
    assert_eq!(listening.after(3, false), 0);
    listening.sounds(NOTHING);
    listening.main_is(recording(false));
    assert_eq!(listening.after(1, false), 1);
}

#[test]
fn a_recording_started_during_a_stream_has_its_own_first_seconds() {
    let mut listening = Listening::to(nothing_recorded(), -12.0);
    assert_eq!(listening.after(5, true), 0, "the stream is heard");
    listening.sounds(NOTHING);
    assert_eq!(listening.after(QUIET_READS * 3, true), 0);
    listening.main_is(recording(false));
    assert_eq!(listening.after(QUIET_READS - 1, true), 0);
    assert_eq!(listening.after(QUIET_READS * 3, true), 1, "said once");
}

#[test]
fn a_stream_and_a_recording_silent_together_are_said_once() {
    let mut listening = Listening::to(nothing_recorded(), NOTHING);
    assert_eq!(listening.after(5, true), 0);
    listening.main_is(recording(false));
    assert_eq!(listening.after(QUIET_READS * 3, true), 1);
}

#[test]
fn the_recordings_of_sources_alone_are_not_listened_to() {
    let mut listening = Listening::to(nothing_recorded(), NOTHING);
    assert_eq!(listening.after(QUIET_READS * 3, false), 0);
    assert_eq!(*listening.looks.lock().unwrap(), 0);
}

#[test]
fn the_meters_are_read_no_more_once_something_was_heard() {
    let mut listening = Listening::to(recording(false), -12.0);
    assert_eq!(listening.after(QUIET_READS, true), 0);
    assert_eq!(*listening.looks.lock().unwrap(), 2);
}
