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

use std::collections::BTreeMap;

use openrecord_application::ports::audio_engine::{
    AudioEnginePort, SourceKey, SourceMetrics, SourceStatus,
};
use openrecord_domain::audio_routing::{InputKind, MonitorMode, RoutingDocument};

/// The engine is read every this many steps of the watch, twice a second
/// at its period in the app: reading it waits for the thread that opens
/// the devices.
pub const STEPS_PER_READ: u32 = 5;

/// How many reads in a row an input must be missing before it is said: 2.5
/// seconds in the app, longer than the engine's first three attempts to
/// open the device again.
pub const MISSING_READS: u32 = 5;

/// What the watch has to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundNews {
    /// The device of the input of this name is missing.
    Missing(String),
    /// It is back.
    Back(String),
    /// What is recorded or streamed has no sound at all.
    Silent,
}

/// The routing in use.
pub type RoutingOf = Box<dyn Fn() -> RoutingDocument + Send>;

/// Whether what runs was started without any sound; `true` is given while
/// the program is live. Must not block.
pub type SilentOf = Box<dyn Fn(bool) -> bool + Send>;

/// Takes what the watch says; only queues.
pub type TellSound = Box<dyn Fn(SoundNews) + Send>;

/// How an input missing at the last reads stands.
#[derive(Debug, Default, Clone, Copy)]
struct Missing {
    reads: u32,
    told: bool,
}

/// Follows the inputs of the routing while something runs (see the
/// module).
pub struct SoundWatch {
    routing: RoutingOf,
    silent: SilentOf,
    tell: TellSound,
    missing: BTreeMap<SourceKey, Missing>,
    /// Steps until the next read.
    wait: u32,
    /// Whether [`SoundNews::Silent`] was said of what runs.
    silence_told: bool,
}

impl SoundWatch {
    /// The inputs of `routing`, and `silent`, said to `tell`.
    #[must_use]
    pub fn new(routing: RoutingOf, silent: SilentOf, tell: TellSound) -> Self {
        Self {
            routing,
            silent,
            tell,
            missing: BTreeMap::new(),
            wait: 0,
            silence_told: false,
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
        for news in follow(
            &mut self.missing,
            &(self.routing)(),
            &engine.metrics().sources,
        ) {
            (self.tell)(news);
        }
    }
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
