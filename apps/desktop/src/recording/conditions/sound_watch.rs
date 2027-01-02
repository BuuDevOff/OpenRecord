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
//! own: a pause is never reported.

use std::collections::BTreeMap;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, MeterTarget, SourceKey, SourceMetrics, SourceStatus,
};
use openrecord_application::ports::audio_meters::MeterLevels;
use openrecord_domain::audio_routing::{InputKind, MixRef, MonitorMode, RoutingDocument};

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

/// Sound at the first reads proves nothing: a meter falls 24 dB a second
/// from what played before the start. 4 seconds in the app, enough to fall
/// from full scale under [`QUIET_DBFS`].
const SETTLING_READS: u32 = 8;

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
/// see. Must not block.
pub type LevelsOf = Box<dyn Fn() -> Vec<MeterLevels> + Send>;

/// Takes what the watch says; only queues.
pub type TellSound = Box<dyn Fn(SoundNews) + Send>;

/// How an input missing at the last reads stands.
#[derive(Debug, Default, Clone, Copy)]
struct Missing {
    reads: u32,
    told: bool,
}

/// What was heard since what runs started.
#[derive(Debug, Default, Clone, Copy)]
struct Heard {
    reads: u32,
    quiet: u32,
    /// Something was heard, or the silence was said.
    settled: bool,
}

impl Heard {
    /// Count one read: `sounds`, or `None` when nothing could be measured.
    /// Whether the silence has to be said now.
    fn read(&mut self, sounds: Option<bool>) -> bool {
        let Some(sounds) = sounds else {
            return false;
        };
        if self.settled {
            return false;
        }
        self.reads += 1;
        if sounds {
            self.quiet = 0;
            self.settled = self.reads > SETTLING_READS;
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
    tell: TellSound,
    missing: BTreeMap<SourceKey, Missing>,
    /// Steps until the next read.
    wait: u32,
    /// Whether [`SoundNews::Silent`] was said of what runs.
    silence_told: bool,
    heard: Heard,
}

impl SoundWatch {
    /// The inputs of `routing`, `silent` and the silence of `levels`, said
    /// to `tell`.
    #[must_use]
    pub fn new(routing: RoutingOf, silent: SilentOf, levels: LevelsOf, tell: TellSound) -> Self {
        Self {
            routing,
            silent,
            levels,
            tell,
            missing: BTreeMap::new(),
            wait: 0,
            silence_told: false,
            heard: Heard::default(),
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
            self.heard = Heard::default();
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
        // A missing input is the reason, and is said by its name.
        if !self.missing.is_empty() {
            return;
        }
        if self.heard.read(sounds(&document, live, &(self.levels)())) {
            (self.tell)(SoundNews::Quiet);
        }
    }
}

/// Whether something is heard in what `document` records, or streams while
/// `live`. `None` when that is not measured, or when every input is muted
/// or only listened to: the user silenced them.
fn sounds(document: &RoutingDocument, live: bool, levels: &[MeterLevels]) -> Option<bool> {
    let wanted = document
        .inputs
        .iter()
        .any(|input| !input.strip.muted && input.monitor != MonitorMode::MonitorOnly);
    if !wanted {
        return None;
    }
    let streamed = match document.routes.streaming {
        Some(MixRef::Bus(id)) if document.master().is_some_and(|master| master.id == id) => {
            Some(MeterTarget::Master)
        }
        Some(MixRef::Bus(id)) => Some(MeterTarget::Bus(id)),
        Some(MixRef::Track(id)) => Some(MeterTarget::Track(id)),
        None => None,
    };
    levels
        .iter()
        .filter(|meter| match meter.target {
            MeterTarget::Track(id) if document.routes.is_recorded(id) => true,
            MeterTarget::Destination(_) => live,
            target => live && Some(target) == streamed,
        })
        .map(|meter| {
            let channels = usize::from(meter.channels).min(meter.peak_dbfs.len());
            meter.peak_dbfs[..channels]
                .iter()
                .any(|peak| *peak > QUIET_DBFS)
        })
        .reduce(|one, other| one || other)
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
