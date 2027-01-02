//! Tells the user that sound is missing from what they record or stream.
//!
//! An input whose device is unplugged, or was never there, keeps its
//! track: the engine writes silence and opens the device again when it
//! comes back (ADR-0019). Only Settings > Audio shows it, and whoever
//! records does not look there. [`SoundWatch`] is stepped by the routing
//! conditions' watch, so only while a recording or a stream runs, and
//! says each input that stays missing once, then its return.
//!
//! An input counts as missing after [`MISSING_READS`] reads in a row: a
//! default device changed in Windows, a new sample rate or a headset that
//! changes its Bluetooth profile closes a stream too, and the engine opens
//! the next one well before. Nothing is said while an input is still
//! being opened, and an application, a network source, a file or a plugin
//! that is silent is not missing: those come and go as the user wants.
//!
//! An input that works can still give nothing: only Desktop Audio is there
//! at first, and nothing plays. What is recorded or streamed is then
//! silent from its start, and that is said once, after [`QUIET_READS`]
//! reads in a row. As soon as something was heard, silence is the user's
//! own and is never reported, and the meters are read no more. The
//! recording and the stream are followed apart: the one that starts later
//! has its own first seconds, and a paused recording counts none.

use std::collections::BTreeMap;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, MeterTarget, SourceKey, SourceMetrics, SourceStatus,
};
use openrecord_application::ports::audio_meters::MeterLevels;
use openrecord_application::ports::recorder::RecorderStatus;
use openrecord_domain::audio_routing::{InputKind, MixRef, MonitorMode, RoutingDocument, Strip};

/// The engine is read every this many steps of the watch, twice a second
/// at its period in the app: reading it waits for the thread that opens
/// the devices.
pub const STEPS_PER_READ: u32 = 5;

/// How many reads in a row an input must be missing before it is said: 2.5
/// seconds in the app, longer than the engine's first three attempts to
/// open the device again.
pub const MISSING_READS: u32 = 5;

/// How many reads in a row must be silent before it is said: 10 seconds in
/// the app.
pub const QUIET_READS: u32 = 20;

/// A meter still high at the start proves nothing: it falls 24 dB a second
/// from what played before, 12 from one read to the next. One that fell by
/// less than this was held up by a new sound.
const FALLING_DB: f32 = 6.0;

/// Under this peak nothing is heard. The noise of an open microphone is
/// above it, unless its driver removes the noise: it is then silent until
/// somebody speaks, and is told as the others are.
const QUIET_DBFS: f32 = -80.0;

/// What the watch has to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundNews {
    /// The device of the input of this name is missing.
    Missing(String),
    /// It is back.
    Back(String),
    /// What is recorded or streamed has no sound at all.
    Silent,
    /// It has sound, and nothing was heard in it since it started.
    Quiet,
}

/// The routing in use.
pub type RoutingOf = Box<dyn Fn() -> RoutingDocument + Send>;

/// Whether what runs was started without any sound; `true` is given while
/// the program is live. Must not block.
pub type SilentOf = Box<dyn Fn(bool) -> bool + Send>;

/// The meters of the engine now, without a change to what other readers
/// see, put in the list given. Must not block.
pub type LevelsOf = Box<dyn Fn(&mut Vec<MeterLevels>) + Send>;

/// The main recording now. Those of sources hold other sound.
pub type RecordingOf = Box<dyn Fn() -> RecorderStatus + Send>;

/// Takes what the watch says; only queues.
pub type TellSound = Box<dyn Fn(SoundNews) + Send>;

/// How an input missing at the last reads stands.
#[derive(Debug, Default, Clone, Copy)]
struct Missing {
    reads: u32,
    told: bool,
}

/// What was heard in the recording, or in the stream, since it started.
#[derive(Debug, Default, Clone, Copy)]
struct Heard {
    /// The highest peak of the read before.
    last: Option<f32>,
    /// The silent reads in a row.
    quiet: u32,
    /// Something was heard, or the silence was said.
    settled: bool,
}

impl Heard {
    /// Count one read of the highest `peak`, or `None` when nothing could
    /// be measured. Whether the silence has to be said now.
    fn read(&mut self, peak: Option<f32>) -> bool {
        if self.settled {
            return false;
        }
        let before = std::mem::replace(&mut self.last, peak);
        let Some(peak) = peak else {
            return false;
        };
        if peak > QUIET_DBFS {
            self.quiet = 0;
            self.settled = before.is_some_and(|before| peak > before - FALLING_DB);
            return false;
        }
        self.quiet += 1;
        self.settled = self.quiet >= QUIET_READS;
        self.settled
    }
}

/// Follows the inputs of the routing while something runs (see the
/// module).
pub struct SoundWatch {
    routing: RoutingOf,
    silent: SilentOf,
    levels: LevelsOf,
    recording: RecordingOf,
    tell: TellSound,
    missing: BTreeMap<SourceKey, Missing>,
    /// Steps until the next read.
    wait: u32,
    /// Whether [`SoundNews::Silent`] was said of what runs.
    silence_told: bool,
    recorded: Heard,
    streamed: Heard,
    /// What `levels` fills, kept from one read to the next.
    meters: Vec<MeterLevels>,
}

impl SoundWatch {
    /// The inputs of `routing`, `silent`, and the silence of `levels` in
    /// `recording` and in the stream, said to `tell`.
    #[must_use]
    pub fn new(
        routing: RoutingOf,
        silent: SilentOf,
        levels: LevelsOf,
        recording: RecordingOf,
        tell: TellSound,
    ) -> Self {
        Self {
            routing,
            silent,
            levels,
            recording,
            tell,
            missing: BTreeMap::new(),
            wait: 0,
            silence_told: false,
            recorded: Heard::default(),
            streamed: Heard::default(),
            meters: Vec::new(),
        }
    }

    /// Read `engine` while a recording or a stream runs (`runs`), the
    /// program being live or not (`live`), and say what changed. What ran
    /// is forgotten once nothing does: the next recording says again what
    /// it misses.
    pub fn step(&mut self, engine: Option<&dyn AudioEnginePort>, runs: bool, live: bool) {
        if !runs {
            self.missing.clear();
            self.wait = 0;
            self.silence_told = false;
            self.recorded = Heard::default();
            self.streamed = Heard::default();
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        self.wait = STEPS_PER_READ - 1;
        if (self.silent)(live) {
            if !self.silence_told {
                self.silence_told = true;
                (self.tell)(SoundNews::Silent);
            }
            // Which input is missing says nothing more.
            return;
        }
        let Some(engine) = engine else {
            return;
        };
        let document = (self.routing)();
        for news in follow(&mut self.missing, &document, &engine.metrics().sources) {
            (self.tell)(news);
        }
        self.listen(&document, live);
    }

    /// Say that nothing was heard yet in the recording, or in the stream
    /// while `live`. Once for both where both are silent together.
    fn listen(&mut self, document: &RoutingDocument, live: bool) {
        let paused = if let RecorderStatus::Recording { paused, .. } = (self.recording)() {
            paused
        } else {
            self.recorded = Heard::default();
            // Nothing to listen to, as in a pause.
            true
        };
        if paused {
            // What sounds meanwhile is not in the file.
            self.recorded.last = None;
        }
        if !live {
            self.streamed = Heard::default();
        }
        // A missing input is the reason, and is said by its name.
        if !self.missing.is_empty() {
            return;
        }
        let record = !paused && !self.recorded.settled;
        let stream = live && !self.streamed.settled;
        if !record && !stream {
            return;
        }
        (self.levels)(&mut self.meters);
        let peak = |of| highest_peak(document, of, &self.meters);
        let mut quiet = record && self.recorded.read(peak(Output::Recording));
        quiet |= stream && self.streamed.read(peak(Output::Stream));
        if quiet {
            self.recorded.settled |= !paused;
            self.streamed.settled |= live;
            (self.tell)(SoundNews::Quiet);
        }
    }
}

/// What the sound goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Output {
    Recording,
    Stream,
}

/// The highest peak of what `document` sends to `output`. `None` when that
/// is not measured, or when the user silenced it: every input is muted,
/// turned down to nothing or only listened to, or the mix itself is.
fn highest_peak(document: &RoutingDocument, output: Output, levels: &[MeterLevels]) -> Option<f32> {
    let silenced = |strip: &Strip| strip.muted || strip.gain <= 0.0;
    let wanted = document
        .inputs
        .iter()
        .any(|input| !silenced(&input.strip) && input.monitor != MonitorMode::MonitorOnly);
    if !wanted {
        return None;
    }
    let master = document.master().map(|master| master.id);
    let track = |id| {
        let mut tracks = document.tracks.iter();
        tracks.any(|track| track.id == id && !silenced(&track.strip))
    };
    let bus = |id| {
        let mut buses = document.buses.iter();
        buses.any(|bus| bus.id == id && !silenced(&bus.strip))
    };
    let streamed = document.routes.streaming;
    let sent = |target| match (output, target) {
        (Output::Recording, MeterTarget::Track(id)) => document.routes.is_recorded(id) && track(id),
        (Output::Stream, MeterTarget::Destination(_)) => true,
        (Output::Stream, MeterTarget::Track(id)) => {
            streamed == Some(MixRef::Track(id)) && track(id)
        }
        (Output::Stream, MeterTarget::Bus(id)) => streamed == Some(MixRef::Bus(id)) && bus(id),
        (Output::Stream, MeterTarget::Master) => {
            master.is_some_and(|id| streamed == Some(MixRef::Bus(id)) && bus(id))
        }
        (Output::Recording | Output::Stream, _) => false,
    };
    levels
        .iter()
        .filter(|meter| sent(meter.target))
        .map(|meter| {
            let channels = usize::from(meter.channels).min(meter.peak_dbfs.len());
            let peaks = meter.peak_dbfs[..channels].iter().copied();
            peaks.fold(f32::NEG_INFINITY, f32::max)
        })
        .reduce(f32::max)
}

/// The inputs of `document` that read a sound device and that its outputs
/// hear: not muted, and not kept for the monitoring alone.
fn followed(document: &RoutingDocument) -> impl Iterator<Item = (SourceKey, &str)> {
    document
        .inputs
        .iter()
        .filter(|input| {
            matches!(
                input.kind,
                InputKind::DefaultLoopback
                    | InputKind::Loopback(_)
                    | InputKind::DefaultCapture
                    | InputKind::Capture(_)
            ) && !input.strip.muted
                && input.monitor != MonitorMode::MonitorOnly
        })
        .map(|input| (SourceKey(input.id.get()), input.name.as_str()))
}

/// Count one read of `sources` for each input of `document` in `missing`,
/// and return what there is to say.
fn follow(
    missing: &mut BTreeMap<SourceKey, Missing>,
    document: &RoutingDocument,
    sources: &[SourceMetrics],
) -> Vec<SoundNews> {
    let mut news = Vec::new();
    let mut seen = Vec::new();
    for (key, name) in followed(document) {
        seen.push(key);
        let status = sources
            .iter()
            .find(|source| source.key == key)
            .map_or(SourceStatus::Starting, |source| source.status);
        match status {
            SourceStatus::Starting => {}
            SourceStatus::Running => {
                if missing.remove(&key).is_some_and(|missing| missing.told) {
                    news.push(SoundNews::Back(name.to_owned()));
                }
            }
            SourceStatus::Reconnecting => {
                let missing = missing.entry(key).or_default();
                missing.reads += 1;
                if missing.reads >= MISSING_READS && !missing.told {
                    missing.told = true;
                    news.push(SoundNews::Missing(name.to_owned()));
                }
            }
        }
    }
    // An input muted or removed meanwhile is missed no more.
    missing.retain(|key, _| seen.contains(key));
    news
}

#[cfg(test)]
#[path = "sound_watch_tests.rs"]
mod tests;
