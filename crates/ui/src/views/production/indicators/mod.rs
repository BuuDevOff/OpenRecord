//! The compact resource indicators of the transport bar (`TASK.md` 11.6,
//! ADR-0162): CPU, GPU, memory and video memory of Open Record, and,
//! while the outputs run, the video encoder's load where a port gives
//! it, the frames the program pipeline dropped and the disk space left
//! where the recording is written.
//!
//! Each indicator has a level, from thresholds that colour it, and a
//! sentence that explains it in its tooltip. The levels:
//!
//! - CPU and GPU follow how busy the whole computer is (the busiest GPU
//!   engine for the GPU): high from 85 %, very high from 95 %. Open
//!   Record's own share is the figure shown; a computer busy with other
//!   work starves the outputs just the same.
//! - Memory follows the share of the computer's memory in use: high
//!   from 90 %, very high from 95 %.
//! - The encoder: high from 85 % of its load, very high from 95 %.
//! - Dropped frames: the count since the outputs started is shown, and
//!   it is high while it rises from one read to the next, very high
//!   when more than 1 % of the frames of that interval were lost. A
//!   count that stopped rising is quiet again.
//! - Disk space takes the level of the recorder's watch, under the
//!   limits set in Settings (ADR-0063): low, then under the stop level.
//!
//! A figure not measured is a dash and quiet; so is every rate while
//! sampling primes or has stopped. Everything here is pure and built
//! once per sample, so drawing the bar formats nothing. The sentences are
//! said in the language [`crate::locale::current`] gives at the sample,
//! so a change of language shows at the next one (ADR-0158).

mod draw;
#[cfg(test)]
mod tests;

use gpui::SharedString;
use openrecord_application::ports::resources::{
    DroppedFrames, FreeSpace, OutputSnapshot, ResourceSnapshot,
};
use openrecord_application::ports::volume_space::SpaceLevel;

use super::readout::{bytes, percent};
use crate::components::StatusTone;
use crate::locale::{fill, text, Key, Language};

pub(super) use draw::readout_button;

/// How much attention an indicator asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Level {
    /// Nothing to see: the figure in muted text.
    #[default]
    Normal,
    /// High: the figure in full text over an amber line.
    High,
    /// Very high: the figure in error text over a red line.
    VeryHigh,
}

impl Level {
    /// The tone of the line under the figure, `None` while normal.
    pub fn tone(self) -> Option<StatusTone> {
        match self {
            Self::Normal => None,
            Self::High => Some(StatusTone::Warning),
            Self::VeryHigh => Some(StatusTone::Danger),
        }
    }

    /// How the accessible name says a figure at this level.
    fn spoken(self) -> Key {
        match self {
            Self::Normal => Key::IndicatorSpoken,
            Self::High => Key::IndicatorSpokenHigh,
            Self::VeryHigh => Key::IndicatorSpokenVeryHigh,
        }
    }
}

/// Where a percentage turns high and very high.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    /// High from this percentage.
    pub high: f32,
    /// Very high from this percentage.
    pub very_high: f32,
}

impl Thresholds {
    /// How busy the computer's processor or its busiest GPU engine is.
    pub const BUSY: Self = Self {
        high: 85.0,
        very_high: 95.0,
    };
    /// The share of the computer's memory in use.
    pub const MEMORY: Self = Self {
        high: 90.0,
        very_high: 95.0,
    };
    /// The video encoder's load.
    pub const ENCODER: Self = Self {
        high: 85.0,
        very_high: 95.0,
    };

    /// The level of `value`; normal when it was not measured.
    pub fn level(self, value: Option<f32>) -> Level {
        match value {
            Some(value) if value.is_finite() && value >= self.very_high => Level::VeryHigh,
            Some(value) if value.is_finite() && value >= self.high => Level::High,
            _ => Level::Normal,
        }
    }
}

/// The share of frames lost in an interval from which dropped frames are
/// very high: 1 %.
const LOST_VERY_HIGH: f64 = 0.01;

/// Whether the rates of a sample can be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sampling {
    /// The first sample after sampling (re)started: its rates average
    /// over the time sampling was paused, so they are dashes.
    Priming,
    /// A sample with its rates.
    Running,
}

/// What an indicator measures, in the readout's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// CPU used by Open Record.
    Cpu,
    /// The video encoder's load.
    Encoder,
    /// The busiest GPU engine used by Open Record.
    Gpu,
    /// Memory committed by Open Record.
    Memory,
    /// Video memory used by Open Record.
    Vram,
    /// Frames the program pipeline dropped.
    Dropped,
    /// Disk space left where the recording is written.
    Disk,
}

impl Kind {
    /// Its name in a sentence, in `language`.
    fn name(self, language: Language) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Encoder => text(Key::IndicatorNameEncoder, language),
            Self::Gpu => "GPU",
            Self::Memory => text(Key::IndicatorNameMemory, language),
            Self::Vram => text(Key::IndicatorNameVram, language),
            Self::Dropped => text(Key::IndicatorNameDropped, language),
            Self::Disk => text(Key::IndicatorNameDisk, language),
        }
    }

    /// Which figures a full bar keeps first, when it has more than
    /// [`FULL_FIGURES`]: CPU and memory, then what the outputs report,
    /// then the GPU's engines and video memory, which the Performance
    /// panel shows anyway.
    fn priority(self) -> u8 {
        match self {
            Self::Cpu => 0,
            Self::Memory => 1,
            Self::Dropped => 2,
            Self::Disk => 3,
            Self::Encoder => 4,
            Self::Gpu => 5,
            Self::Vram => 6,
        }
    }
}

/// Most figures a full bar shows: as many as it showed before the outputs
/// had indicators, so a bar that fitted still fits.
pub const FULL_FIGURES: usize = 4;

/// One indicator as the bar shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indicator {
    /// What it measures.
    pub kind: Kind,
    /// Its caption.
    pub label: &'static str,
    /// Its figure.
    pub value: SharedString,
    /// The attention it asks for.
    pub level: Level,
    /// The sentence of its tooltip.
    pub tip: SharedString,
}

impl Indicator {
    fn new(
        kind: Kind,
        label: &'static str,
        value: SharedString,
        level: Level,
        tip: String,
    ) -> Self {
        Self {
            kind,
            label,
            value,
            level,
            tip: tip.into(),
        }
    }

    /// Its part of the readout's accessible name, in `language`: "CPU
    /// 12 %, high".
    fn spoken(&self, language: Language) -> String {
        fill(
            self.level.spoken(),
            language,
            &[("name", self.kind.name(language)), ("value", &self.value)],
        )
    }
}

/// The indicators of one sample.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Indicators {
    /// CPU used by Open Record.
    pub cpu: Indicator,
    /// The busiest GPU engine used by Open Record.
    pub gpu: Indicator,
    /// Memory committed by Open Record.
    pub memory: Indicator,
    /// Video memory used by Open Record; never coloured, no total is
    /// known.
    pub vram: Indicator,
    /// The video encoder's load, while a port gives it.
    pub encoder: Option<Indicator>,
    /// Frames the program pipeline dropped, while an output runs and
    /// the pipeline counts them.
    pub dropped: Option<Indicator>,
    /// Disk space left where the recording is written, while its watch
    /// reads it.
    pub disk: Option<Indicator>,
    /// The readout's accessible name: every figure shown, with its level
    /// in words.
    pub label: SharedString,
    /// The readout's accessible description: every tooltip's sentence.
    pub description: SharedString,
    /// What the readout marks with a dot, compact (CPU and RAM alone)
    /// and full: the worst level of the indicators it leaves out, and
    /// what they read, while one of them is high.
    pub alerts: [Option<(Level, SharedString)>; 2],
}

impl Default for Indicators {
    /// Nothing measured yet.
    fn default() -> Self {
        Self::new(&Reading::default())
    }
}

/// What one set of indicators is made from.
#[derive(Debug, Clone, Copy)]
pub struct Reading<'a> {
    /// The resources sampled.
    pub resources: &'a ResourceSnapshot,
    /// What the outputs report.
    pub outputs: &'a OutputSnapshot,
    /// Whether the rates can be shown.
    pub sampling: Sampling,
    /// Whether an output runs: recording or live.
    pub running: bool,
    /// The dropped frames of the previous read, to tell whether they
    /// rise.
    pub dropped_before: Option<DroppedFrames>,
    /// The language the sentences are said in.
    pub language: Language,
}

static NOTHING: ResourceSnapshot = ResourceSnapshot {
    process_cpu_percent: None,
    system_cpu_percent: None,
    process_memory_bytes: None,
    process_resident_bytes: None,
    system_memory_used_bytes: None,
    system_memory_total_bytes: None,
    process_gpu_percent: None,
    process_gpu_engine: None,
    system_gpu_percent: None,
    process_gpu_memory_bytes: None,
    video_encode_percent: None,
};

static NO_OUTPUTS: OutputSnapshot = OutputSnapshot {
    encoder_load_percent: None,
    dropped: None,
    free_space: None,
};

impl Default for Reading<'_> {
    fn default() -> Self {
        Self {
            resources: &NOTHING,
            outputs: &NO_OUTPUTS,
            sampling: Sampling::Priming,
            running: false,
            dropped_before: None,
            language: Language::English,
        }
    }
}

impl Indicators {
    /// The indicators of `reading`.
    pub fn new(reading: &Reading<'_>) -> Self {
        let resources = reading.resources;
        let language = reading.language;
        let priming = reading.sampling == Sampling::Priming;
        let rate = |value: Option<f32>| if priming { None } else { value };
        let cpu = busy(
            (Kind::Cpu, "CPU", Key::IndicatorProcessor),
            rate(resources.process_cpu_percent),
            rate(resources.system_cpu_percent),
            language,
        );
        let gpu = busy(
            (Kind::Gpu, "GPU", Key::IndicatorBusiestEngine),
            rate(resources.process_gpu_percent),
            rate(resources.system_gpu_percent),
            language,
        );
        let memory = memory(resources, language);
        let vram_value: SharedString = bytes(resources.process_gpu_memory_bytes).into();
        let vram_tip = if resources.process_gpu_memory_bytes.is_some() {
            fill(Key::IndicatorVramUses, language, &[("value", &vram_value)])
        } else {
            text(Key::IndicatorVramUnmeasured, language).to_owned()
        };
        let vram = Indicator::new(Kind::Vram, "VRAM", vram_value, Level::Normal, vram_tip);
        let outputs = reading.outputs;
        // The outputs' own reading, else that of the encode engine the
        // system says Open Record keeps busy, while an output runs.
        let engine = resources.video_encode_percent.filter(|_| reading.running);
        let encoder =
            rate(outputs.encoder_load_percent.or(engine)).map(|load| encoder(load, language));
        let dropped = outputs
            .dropped
            .filter(|_| reading.running)
            // A priming sample cannot tell whether they still rise.
            .map(|now| {
                let before = if priming {
                    Some(now)
                } else {
                    reading.dropped_before
                };
                dropped(now, before, language)
            });
        let disk = outputs.free_space.map(|space| disk(space, language));
        let all = [Some(&cpu), Some(&gpu), Some(&memory), Some(&vram)]
            .into_iter()
            .chain([encoder.as_ref(), dropped.as_ref(), disk.as_ref()])
            .flatten();
        let spoken: Vec<String> = all
            .clone()
            .map(|indicator| indicator.spoken(language))
            .collect();
        let tips: Vec<&str> = all.map(|indicator| &*indicator.tip).collect();
        let mut indicators = Self {
            label: fill(
                Key::IndicatorReadout,
                language,
                &[("figures", &listed(&spoken, language))],
            )
            .into(),
            description: tips.join(" ").into(),
            alerts: [None, None],
            cpu,
            gpu,
            memory,
            vram,
            encoder,
            dropped,
            disk,
        };
        indicators.alerts = [true, false].map(|compact| indicators.alert(compact, language));
        indicators
    }

    /// Every indicator shown, in the readout's order.
    fn all(&self) -> impl Iterator<Item = &Indicator> {
        [&self.cpu]
            .into_iter()
            .chain(&self.encoder)
            .chain([&self.gpu, &self.memory, &self.vram])
            .chain(&self.dropped)
            .chain(&self.disk)
    }

    /// The figures of the readout, in its order. A `compact` bar keeps
    /// CPU and RAM. A full bar keeps [`FULL_FIGURES`], by
    /// [`Kind::priority`]: idle, CPU, GPU, RAM and video memory; while the
    /// outputs report, their figures take the place of the GPU's.
    pub fn figures(&self, compact: bool) -> Vec<&Indicator> {
        if compact {
            return vec![&self.cpu, &self.memory];
        }
        let mut figures: Vec<&Indicator> = self.all().collect();
        figures.sort_by_key(|indicator| indicator.kind.priority());
        figures.truncate(FULL_FIGURES);
        figures.sort_by_key(|indicator| indicator.kind);
        figures
    }

    /// The worst level of the indicators a readout leaves out, and what
    /// they read, while one of them is high: "Also high: GPU 100 %; disk
    /// 3.2 GiB." One short line, so the tooltip fits the smallest window;
    /// the sentences are in each figure's tooltip in a wider window and
    /// in the readout's accessible description.
    fn alert(&self, compact: bool, language: Language) -> Option<(Level, SharedString)> {
        let shown = self.figures(compact);
        let left_out: Vec<&Indicator> = self
            .all()
            .filter(|indicator| !shown.iter().any(|kept| kept.kind == indicator.kind))
            .filter(|indicator| indicator.level > Level::Normal)
            .collect();
        let level = left_out.iter().map(|indicator| indicator.level).max()?;
        let read: Vec<String> = left_out
            .iter()
            .map(|indicator| {
                fill(
                    Key::IndicatorSpoken,
                    language,
                    &[
                        ("name", indicator.kind.name(language)),
                        ("value", &indicator.value),
                    ],
                )
            })
            .collect();
        let figures = listed(&read, language);
        Some((
            level,
            fill(Key::IndicatorAlsoHigh, language, &[("figures", &figures)]).into(),
        ))
    }

    /// What the readout marks with a dot; see [`Self::alerts`].
    pub fn alert_of(&self, compact: bool) -> Option<&(Level, SharedString)> {
        self.alerts[usize::from(!compact)].as_ref()
    }
}

/// `items` joined into one list, `a; b; c`, in `language`.
fn listed(items: &[String], language: Language) -> String {
    let mut items = items.iter();
    let first = items.next().cloned().unwrap_or_default();
    items.fold(first, |first, second| {
        fill(
            Key::IndicatorJoin,
            language,
            &[("first", &first), ("second", second)],
        )
    })
}

/// CPU or GPU: Open Record's share shown, coloured by how busy the whole
/// part is, for every app (the key `what` names it), in `language`.
fn busy(
    (kind, label, what): (Kind, &'static str, Key),
    process: Option<f32>,
    system: Option<f32>,
    language: Language,
) -> Indicator {
    let value: SharedString = percent(process).into();
    let level = Thresholds::BUSY.level(system);
    let system_text = percent(system);
    let key = match (process.is_some(), system.is_some(), level) {
        (_, true, Level::VeryHigh) => Key::IndicatorBusyVeryHigh,
        (_, true, Level::High) => Key::IndicatorBusyHigh,
        (true, true, Level::Normal) => Key::IndicatorBusyBoth,
        (true, false, _) => Key::IndicatorBusyOwn,
        (false, true, Level::Normal) => Key::IndicatorBusySystem,
        (false, false, _) => Key::IndicatorUnmeasured,
    };
    let tip = fill(
        key,
        language,
        &[
            ("label", label),
            ("what", text(what, language)),
            ("system", &system_text),
            ("value", &value),
        ],
    );
    Indicator::new(kind, label, value, level, tip)
}

/// Open Record's memory, coloured by the share of the computer's memory
/// in use, in `language`.
fn memory(resources: &ResourceSnapshot, language: Language) -> Indicator {
    let value: SharedString = bytes(resources.process_memory_bytes).into();
    let share = match (
        resources.system_memory_used_bytes,
        resources.system_memory_total_bytes,
    ) {
        (Some(used), Some(total)) if total > 0 => {
            // A share of 0 to 100 (more only if the monitor misreads):
            // a tenth of a percent is all the precision the levels need.
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let share = (used as f64 / total as f64 * 100.0) as f32;
            Some(share)
        }
        _ => None,
    };
    let level = Thresholds::MEMORY.level(share);
    let in_use = match (
        resources.system_memory_used_bytes,
        resources.system_memory_total_bytes,
    ) {
        (Some(used), Some(total)) => Some(fill(
            Key::IndicatorMemoryInUse,
            language,
            &[("used", &bytes(Some(used))), ("total", &bytes(Some(total)))],
        )),
        _ => None,
    };
    let key = match (resources.process_memory_bytes.is_some(), &in_use, level) {
        (_, Some(_), Level::High | Level::VeryHigh) => Key::IndicatorMemoryFull,
        (true, Some(_), Level::Normal) => Key::IndicatorMemoryBoth,
        (true, None, _) => Key::IndicatorMemoryOwn,
        (false, Some(_), Level::Normal) => Key::IndicatorMemorySystem,
        (false, None, _) => Key::IndicatorMemoryUnmeasured,
    };
    let tip = fill(
        key,
        language,
        &[
            ("in_use", in_use.as_deref().unwrap_or_default()),
            ("value", &value),
        ],
    );
    Indicator::new(Kind::Memory, "RAM", value, level, tip)
}

/// The video encoder's load, in `language`.
fn encoder(load: f32, language: Language) -> Indicator {
    let value: SharedString = percent(Some(load)).into();
    let level = Thresholds::ENCODER.level(Some(load));
    let key = match level {
        Level::Normal => Key::IndicatorEncoder,
        Level::High | Level::VeryHigh => Key::IndicatorEncoderHigh,
    };
    let tip = fill(key, language, &[("value", &value)]);
    let label = text(Key::IndicatorCaptionEncoder, language);
    Indicator::new(Kind::Encoder, label, value, level, tip)
}

/// `count` in at most four characters: 9999, then 10k to 999k, then 1M
/// and up.
pub fn short_count(count: u64) -> String {
    match count {
        0..=9_999 => count.to_string(),
        10_000..=999_999 => format!("{}k", count / 1_000),
        _ => format!("{}M", count / 1_000_000),
    }
}

/// `lost` of `frames` as a percentage with one decimal, "< 0.1 %" for
/// less; `None` without frames.
pub fn lost_share(lost: u64, frames: u64, language: Language) -> Option<String> {
    if frames == 0 {
        return None;
    }
    let tenths = (u128::from(lost) * 1000 + u128::from(frames) / 2) / u128::from(frames);
    Some(language.number(if lost > 0 && tenths == 0 {
        "< 0.1 %".to_owned()
    } else {
        format!("{}.{} %", tenths / 10, tenths % 10)
    }))
}

/// The level of dropped frames from the previous read to `now`.
pub fn dropped_level(now: DroppedFrames, before: Option<DroppedFrames>) -> Level {
    // A count lower than before belongs to new outputs: it counts from 0.
    let before = before
        .filter(|before| before.lost <= now.lost && before.frames <= now.frames)
        .unwrap_or_default();
    let lost = now.lost - before.lost;
    if lost == 0 {
        return Level::Normal;
    }
    let frames = now.frames - before.frames;
    #[allow(clippy::cast_precision_loss)]
    let share = if frames == 0 {
        1.0
    } else {
        lost as f64 / frames as f64
    };
    if share > LOST_VERY_HIGH {
        Level::VeryHigh
    } else {
        Level::High
    }
}

/// The frames the program pipeline dropped, in `language`.
fn dropped(now: DroppedFrames, before: Option<DroppedFrames>, language: Language) -> Indicator {
    let value: SharedString = short_count(now.lost).into();
    let level = dropped_level(now, before);
    let counted = match now.lost {
        0 => text(Key::IndicatorNoFrame, language).to_owned(),
        lost => fill(
            if lost == 1 {
                Key::IndicatorOneFrame
            } else {
                Key::IndicatorFrames
            },
            language,
            &[("count", &lost.to_string())],
        ),
    };
    let share = lost_share(now.lost, now.frames, language)
        .filter(|_| now.lost > 0)
        .map_or_else(String::new, |share| format!(" ({share})"));
    let key = match level {
        Level::Normal => Key::IndicatorDropped,
        Level::High => Key::IndicatorDroppedRising,
        Level::VeryHigh => Key::IndicatorDroppedMany,
    };
    let tip = fill(key, language, &[("counted", &counted), ("share", &share)]);
    let label = text(Key::IndicatorCaptionDropped, language);
    Indicator::new(Kind::Dropped, label, value, level, tip)
}

/// Disk space left where the recording is written, in `language`.
fn disk(space: FreeSpace, language: Language) -> Indicator {
    let value: SharedString = bytes(Some(space.available)).into();
    let (level, key) = match space.level {
        SpaceLevel::Ample => (Level::Normal, Key::IndicatorDiskAmple),
        SpaceLevel::Low => (Level::High, Key::IndicatorDiskLow),
        SpaceLevel::Critical => (Level::VeryHigh, Key::IndicatorDiskCritical),
    };
    let tip = fill(key, language, &[("value", &value)]);
    let label = text(Key::IndicatorCaptionDisk, language);
    Indicator::new(Kind::Disk, label, value, level, tip)
}

/// The indicators the view keeps, and what the next sample compares
/// with.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IndicatorState {
    shown: Indicators,
    /// The last sample, its outputs and whether an output ran.
    last: Option<(ResourceSnapshot, OutputSnapshot, bool)>,
}

impl IndicatorState {
    /// The indicators shown now.
    pub fn shown(&self) -> &Indicators {
        &self.shown
    }

    /// Take a sample; `true` when what is shown changed.
    pub fn apply(
        &mut self,
        resources: &ResourceSnapshot,
        outputs: &OutputSnapshot,
        sampling: Sampling,
        running: bool,
    ) -> bool {
        let dropped_before = self
            .last
            .filter(|(_, _, ran)| *ran)
            .and_then(|(_, outputs, _)| outputs.dropped);
        let shown = Indicators::new(&Reading {
            resources,
            outputs,
            sampling,
            running,
            dropped_before,
            language: crate::locale::current(),
        });
        self.last = Some((*resources, *outputs, running));
        self.replace(shown)
    }

    /// Sampling stopped: the rates, the encoder's load and whether frames
    /// are still dropped described an interval that has ended, so they
    /// are dashes, left out or quiet, as in the readout; the byte figures
    /// stay as last measured, with their levels. `true` when what is
    /// shown changed.
    pub fn stop(&mut self) -> bool {
        let Some((resources, outputs, running)) = self.last else {
            return false;
        };
        let outputs = OutputSnapshot {
            encoder_load_percent: None,
            ..outputs
        };
        let shown = Indicators::new(&Reading {
            resources: &resources,
            outputs: &outputs,
            sampling: Sampling::Priming,
            running,
            dropped_before: None,
            language: crate::locale::current(),
        });
        self.replace(shown)
    }

    fn replace(&mut self, shown: Indicators) -> bool {
        if shown == self.shown {
            return false;
        }
        self.shown = shown;
        true
    }
}
