//! Parsing and aggregation of the Windows PDH counter
//! `\GPU Engine(*)\Utilization Percentage`.
//!
//! Each instance is one GPU engine as used by one process, named like
//! `pid_1234_luid_0x00000000_0x0000D1A2_phys_0_eng_3_engtype_VideoDecode`
//! (PDH may append `#n` to duplicate names). Task Manager's definitions
//! are followed (<https://devblogs.microsoft.com/directx/gpus-in-the-task-manager/>):
//!
//! - an engine's load is the sum of every process's share of it;
//! - the GPU's load is its busiest engine;
//! - a process's load is its busiest engine;
//! - the video encoder's load is that of the busiest encoding engine this
//!   process gave work to, by every process: what a hardware encoder has
//!   left is what every program leaves it.
//!
//! An instance that appeared since the previous collection has no rate
//! yet (PDH marks its value invalid), so its share of the interval is
//! unknown and any engine could be busier than the others show. If any
//! instance has no value the system figure is `None`, and if one of this
//! process's instances has none the process figure is `None` too. On the
//! machine ADR-0015 describes, 1 idle sample in 90 had such instances.
//!
//! The set of adapter LUIDs seen in the instance names is kept as well:
//! it tells real GPUs apart from DXGI adapters that only alias one (see
//! the Windows backend's video memory).
//!
//! Pure code, compiled on Windows and for tests everywhere.

use openrecord_application::ports::resources::GpuEngine;
use std::collections::{HashMap, HashSet};

use super::cpu::clamp_percent;

/// One GPU engine: adapter LUID, physical adapter index and engine index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct EngineKey {
    pub luid_high: u32,
    pub luid_low: u32,
    pub phys: u32,
    pub eng: u32,
}

/// What an engine does, from the type at the end of its instance name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum EngineType {
    /// `3D`: drawing, and most compute and scaling work.
    ThreeD,
    /// `Copy`: transfers.
    Copy,
    /// `VideoEncode`, or a `Video Codec` engine that does both ways.
    VideoEncode,
    /// `VideoDecode`.
    VideoDecode,
    /// Every other type, named or not.
    Other,
}

impl EngineType {
    /// The type named by `name`, after `_engtype_`. A `#n` suffix is left
    /// out.
    fn parse(name: &[u16]) -> Self {
        let text: String = char::decode_utf16(name.iter().copied())
            .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
            .take_while(|&character| character != '#')
            .filter(|character| !character.is_whitespace())
            .flat_map(char::to_lowercase)
            .collect();
        match text.as_str() {
            "3d" => Self::ThreeD,
            "copy" => Self::Copy,
            "videodecode" => Self::VideoDecode,
            name if name == "videoencode" || name.starts_with("videocodec") => Self::VideoEncode,
            _ => Self::Other,
        }
    }
}

impl EngineKey {
    /// The adapter this engine belongs to.
    pub(crate) fn adapter(self) -> AdapterLuid {
        AdapterLuid {
            high: self.luid_high,
            low: self.luid_low,
        }
    }
}

/// A GPU adapter's locally unique identifier, as PDH instance names and
/// DXGI adapter descriptions report it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct AdapterLuid {
    pub high: u32,
    pub low: u32,
}

/// Parse an instance name into the process id and the engine. `None` if
/// the name does not have the documented shape. Prefixes are matched
/// without regard to ASCII case; the engine type and a `#n` suffix are
/// not part of the key and are not checked.
#[cfg(test)]
pub(crate) fn parse_instance(name: &[u16]) -> Option<(u32, EngineKey)> {
    parse_typed(name).map(|(pid, engine, _)| (pid, engine))
}

/// Parse the name of an instance of `\GPU Process Memory(*)`, like
/// `pid_1234_luid_0x00000000_0x0000D1A2_phys_0`, into the process id and
/// the adapter.
pub(crate) fn parse_process_memory(name: &[u16]) -> Option<(u32, AdapterLuid)> {
    let mut cursor = Cursor { rest: name };
    let (pid, adapter) = cursor.pid_and_adapter()?;
    cursor.tag("_phys_")?;
    cursor.decimal()?;
    Some((pid, adapter))
}

/// As [`parse_instance`], with what the engine does.
fn parse_typed(name: &[u16]) -> Option<(u32, EngineKey, EngineType)> {
    let mut cursor = Cursor { rest: name };
    let (pid, adapter) = cursor.pid_and_adapter()?;
    cursor.tag("_phys_")?;
    let phys = cursor.decimal()?;
    cursor.tag("_eng_")?;
    let eng = cursor.decimal()?;
    cursor.tag("_engtype_")?;
    Some((
        pid,
        EngineKey {
            luid_high: adapter.high,
            luid_low: adapter.low,
            phys,
            eng,
        },
        EngineType::parse(cursor.rest),
    ))
}

/// A read position in a UTF-16 instance name.
struct Cursor<'a> {
    rest: &'a [u16],
}

impl Cursor<'_> {
    /// Consume `pid_<n>_luid_0x<high>_0x<low>`.
    fn pid_and_adapter(&mut self) -> Option<(u32, AdapterLuid)> {
        self.tag("pid_")?;
        let pid = self.decimal()?;
        self.tag("_luid_0x")?;
        let high = self.hex()?;
        self.tag("_0x")?;
        let low = self.hex()?;
        Some((pid, AdapterLuid { high, low }))
    }

    /// Consume `expected` (ASCII), ignoring ASCII case.
    fn tag(&mut self, expected: &str) -> Option<()> {
        let bytes = expected.as_bytes();
        if self.rest.len() < bytes.len() {
            return None;
        }
        let (head, tail) = self.rest.split_at(bytes.len());
        let matches = head.iter().zip(bytes).all(|(&unit, &byte)| {
            u8::try_from(unit).is_ok_and(|unit| unit.eq_ignore_ascii_case(&byte))
        });
        if !matches {
            return None;
        }
        self.rest = tail;
        Some(())
    }

    /// Consume at least one digit in `radix` and return the value. `None`
    /// on overflow of `u32` or when no digit follows.
    fn number(&mut self, radix: u32) -> Option<u32> {
        let mut value: u32 = 0;
        let mut digits = 0;
        while let Some(digit) = self
            .rest
            .get(digits)
            .and_then(|&unit| char::from_u32(u32::from(unit)))
            .and_then(|character| character.to_digit(radix))
        {
            value = value.checked_mul(radix)?.checked_add(digit)?;
            digits += 1;
        }
        if digits == 0 {
            return None;
        }
        self.rest = &self.rest[digits..];
        Some(value)
    }

    fn decimal(&mut self) -> Option<u32> {
        self.number(10)
    }

    fn hex(&mut self) -> Option<u32> {
        self.number(16)
    }
}

/// System-wide and per-process GPU busy percentages for one collection.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct GpuBusy {
    pub system: Option<f32>,
    pub process: Option<f32>,
    /// The video encode engine this process uses; `None` when it uses
    /// none.
    pub encode: Option<f32>,
}

/// How busy a process keeps the GPU's engines, in percent: the busiest
/// engine of each type, as Task Manager's per-engine figures.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ProcessEngines {
    /// `3D`: drawing, and most compute and scaling work.
    pub three_d: f32,
    /// `Copy`: transfers.
    pub copy: f32,
    /// `VideoEncode`, and the `Video Codec` engines that encode and decode.
    pub video_encode: f32,
    /// `VideoDecode`.
    pub video_decode: f32,
    /// The busiest engine of any other type.
    pub other: f32,
}

impl ProcessEngines {
    /// The engine this process gives the most work, when it gives any and
    /// its type is a known one.
    pub(crate) fn busiest(self) -> Option<GpuEngine> {
        [
            (self.three_d, Some(GpuEngine::ThreeD)),
            (self.video_encode, Some(GpuEngine::VideoEncode)),
            (self.video_decode, Some(GpuEngine::VideoDecode)),
            (self.copy, Some(GpuEngine::Copy)),
            (self.other, None),
        ]
        .into_iter()
        .filter(|(load, _)| *load > 0.0)
        // The first of equal ones.
        .reduce(|most, next| if next.0 > most.0 { next } else { most })
        .and_then(|(_, engine)| engine)
    }
}

/// Sums of one engine's load across all processes and for this process.
#[derive(Debug, Clone, Copy, Default)]
struct EngineLoad {
    all: f64,
    own: f64,
    kind: Option<EngineType>,
}

/// Aggregates the instances of one collection. The collections are
/// reused across samples, so steady-state sampling does not allocate.
#[derive(Debug)]
pub(crate) struct GpuAggregator {
    own_pid: u32,
    engines: HashMap<EngineKey, EngineLoad>,
    adapters: HashSet<AdapterLuid>,
    /// Whether any instance had no valid value.
    unmeasured: bool,
    /// Whether an instance of this process had no valid value.
    own_unmeasured: bool,
}

impl GpuAggregator {
    pub(crate) fn new(own_pid: u32) -> Self {
        Self {
            own_pid,
            engines: HashMap::new(),
            adapters: HashSet::new(),
            unmeasured: false,
            own_unmeasured: false,
        }
    }

    /// The process whose figures are kept apart.
    pub(crate) fn pid(&self) -> u32 {
        self.own_pid
    }

    /// Forget the previous collection.
    pub(crate) fn clear(&mut self) {
        self.engines.clear();
        self.adapters.clear();
        self.unmeasured = false;
        self.own_unmeasured = false;
    }

    /// Add one instance. `value` is `None` when PDH has no valid value
    /// for it yet; its adapter is still recorded, but the system figure
    /// becomes unknown, and so does the process figure if the instance is
    /// this process's. Names that do not parse are ignored; values that
    /// are not finite count as no value; negative values count as zero.
    pub(crate) fn add(&mut self, name: &[u16], value: Option<f64>) {
        let Some((pid, engine, kind)) = parse_typed(name) else {
            return;
        };
        self.adapters.insert(engine.adapter());
        let Some(value) = value.filter(|value| value.is_finite()) else {
            self.unmeasured = true;
            if pid == self.own_pid {
                self.own_unmeasured = true;
            }
            return;
        };
        let value = value.max(0.0);
        let load = self.engines.entry(engine).or_default();
        load.all += value;
        load.kind = Some(kind);
        if pid == self.own_pid {
            load.own += value;
        }
    }

    /// Whether an instance of `adapter` was added since the last clear,
    /// with or without a value.
    pub(crate) fn has_adapter(&self, adapter: AdapterLuid) -> bool {
        self.adapters.contains(&adapter)
    }

    /// Whether any instance was added since the last clear.
    pub(crate) fn knows_adapters(&self) -> bool {
        !self.adapters.is_empty()
    }

    /// The process's busiest engine of each type, every type `Some(0.0)`
    /// when the process uses none of it. `None` when no engine had a value
    /// or one of the process's had none.
    pub(crate) fn process_engines(&self) -> Option<ProcessEngines> {
        if self.engines.is_empty() || self.own_unmeasured {
            return None;
        }
        let busiest = |kind| {
            self.engines
                .values()
                .filter(|load| load.kind == Some(kind))
                .fold(0.0_f64, |most, load| most.max(load.own))
        };
        Some(ProcessEngines {
            three_d: clamp_percent(busiest(EngineType::ThreeD))?,
            copy: clamp_percent(busiest(EngineType::Copy))?,
            video_encode: clamp_percent(busiest(EngineType::VideoEncode))?,
            video_decode: clamp_percent(busiest(EngineType::VideoDecode))?,
            other: clamp_percent(busiest(EngineType::Other))?,
        })
    }

    /// The busiest engine on the system and the busiest engine of this
    /// process. Both are `None` when no instance with a value was added.
    /// The system value is `None` when any instance had no value. The
    /// process value is `Some(0.0)` when instances exist but none is ours,
    /// and `None` when one of ours had no value. The encode value needs an
    /// encode engine this process keeps busy, and every value too.
    pub(crate) fn finish(&self) -> GpuBusy {
        if self.engines.is_empty() {
            return GpuBusy::default();
        }
        let mut system = 0.0_f64;
        let mut process = 0.0_f64;
        let mut encode = None;
        for load in self.engines.values() {
            system = system.max(load.all);
            process = process.max(load.own);
            if load.kind == Some(EngineType::VideoEncode) && load.own > 0.0 {
                encode = Some(load.all.max(encode.unwrap_or(0.0)));
            }
        }
        GpuBusy {
            system: if self.unmeasured {
                None
            } else {
                clamp_percent(system)
            },
            process: if self.own_unmeasured {
                None
            } else {
                clamp_percent(process)
            },
            encode: encode.filter(|_| !self.unmeasured).and_then(clamp_percent),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn close(actual: Option<f32>, expected: f32) -> bool {
        actual.is_some_and(|value| (value - expected).abs() < 1e-4)
    }

    #[test]
    fn the_busiest_engine_is_named_when_it_works_and_is_known() {
        let idle = ProcessEngines::default();
        assert_eq!(idle.busiest(), None);
        let recording = ProcessEngines {
            three_d: 3.1,
            video_encode: 38.0,
            ..idle
        };
        assert_eq!(recording.busiest(), Some(GpuEngine::VideoEncode));
        let unknown = ProcessEngines {
            three_d: 3.0,
            other: 9.0,
            ..idle
        };
        assert_eq!(unknown.busiest(), None);
    }

    #[test]
    fn parses_a_documented_instance_name() {
        let name = wide("pid_10956_luid_0x00000000_0x0000F0F6_phys_0_eng_3_engtype_VideoDecode");
        assert_eq!(
            parse_instance(&name),
            Some((
                10_956,
                EngineKey {
                    luid_high: 0,
                    luid_low: 0xF0F6,
                    phys: 0,
                    eng: 3,
                }
            ))
        );
    }

    #[test]
    fn accepts_a_duplicate_suffix_any_engine_type_and_any_case() {
        let name = wide("PID_4_LUID_0x0000ABCD_0xffff0001_Phys_1_Eng_12_EngType_3D#2");
        assert_eq!(
            parse_instance(&name),
            Some((
                4,
                EngineKey {
                    luid_high: 0xABCD,
                    luid_low: 0xFFFF_0001,
                    phys: 1,
                    eng: 12,
                }
            ))
        );
        let spaced = wide("pid_8_luid_0x0_0x1_phys_0_eng_0_engtype_Video Codec 0");
        assert!(parse_instance(&spaced).is_some());
        let empty_type = wide("pid_8_luid_0x0_0x1_phys_0_eng_0_engtype_");
        assert!(parse_instance(&empty_type).is_some());
    }

    #[test]
    fn rejects_malformed_names() {
        for name in [
            "",
            "_Total",
            "pid__luid_0x0_0x1_phys_0_eng_0_engtype_3D",
            "pid_1_luid_0x0_phys_0_eng_0_engtype_3D",
            "pid_1_luid_0xZZ_0x1_phys_0_eng_0_engtype_3D",
            "pid_1_luid_0x0_0x1_phys_0_eng_0",
            "pid_1_luid_0x0_0x1_phys_x_eng_0_engtype_3D",
            // pid overflows u32.
            "pid_4294967296_luid_0x0_0x1_phys_0_eng_0_engtype_3D",
            // LUID part overflows u32.
            "pid_1_luid_0x100000000_0x1_phys_0_eng_0_engtype_3D",
            "pid_-1_luid_0x0_0x1_phys_0_eng_0_engtype_3D",
        ] {
            assert_eq!(parse_instance(&wide(name)), None, "{name}");
        }
        // A non-ASCII code unit where a prefix is expected.
        let mut name = wide("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D");
        name[0] = 0x0170;
        assert_eq!(parse_instance(&name), None);
    }

    #[test]
    fn sums_processes_per_engine_and_takes_the_busiest_engine() {
        let mut aggregator = GpuAggregator::new(42);
        // Engine 0 (3D): 30 % by us, 25 % by another process.
        aggregator.add(
            &wide("pid_42_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(30.0),
        );
        aggregator.add(
            &wide("pid_7_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(25.0),
        );
        // Engine 1 (Copy): 50 % by the other process only.
        aggregator.add(
            &wide("pid_7_luid_0x0_0x1_phys_0_eng_1_engtype_Copy"),
            Some(50.0),
        );
        // Same engine index on another adapter is another engine.
        aggregator.add(
            &wide("pid_42_luid_0x0_0x2_phys_0_eng_0_engtype_3D"),
            Some(10.0),
        );
        let busy = aggregator.finish();
        assert!(close(busy.system, 55.0), "{busy:?}");
        assert!(close(busy.process, 30.0), "{busy:?}");
    }

    #[test]
    fn duplicate_instances_of_our_engine_are_summed() {
        let mut aggregator = GpuAggregator::new(42);
        aggregator.add(
            &wide("pid_42_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(20.0),
        );
        aggregator.add(
            &wide("pid_42_luid_0x0_0x1_phys_0_eng_0_engtype_3D#1"),
            Some(15.0),
        );
        let busy = aggregator.finish();
        assert!(close(busy.process, 35.0), "{busy:?}");
        assert!(close(busy.system, 35.0), "{busy:?}");
    }

    #[test]
    fn the_encode_figure_is_the_load_of_the_encode_engine_we_use() {
        let mut aggregator = GpuAggregator::new(42);
        let encode = |pid: u32, eng: u32| {
            wide(&format!(
                "pid_{pid}_luid_0x0_0x1_phys_0_eng_{eng}_engtype_VideoEncode"
            ))
        };
        // Another program encodes, we only draw and decode.
        aggregator.add(&encode(7, 5), Some(60.0));
        aggregator.add(&encode(42, 5), Some(0.0));
        for (eng, kind) in [(0, "3D"), (4, "VideoDecode")] {
            aggregator.add(
                &wide(&format!(
                    "pid_42_luid_0x0_0x1_phys_0_eng_{eng}_engtype_{kind}"
                )),
                Some(90.0),
            );
        }
        assert_eq!(aggregator.finish().encode, None);
        // We encode on a second engine: its load, by both programs, not
        // the busier engine we give nothing to.
        aggregator.add(&encode(42, 6), Some(20.0));
        aggregator.add(&encode(7, 6), Some(15.0));
        let busy = aggregator.finish();
        assert!(close(busy.encode, 35.0), "{busy:?}");
        assert!(close(busy.process, 90.0), "{busy:?}");
        // A newcomer without a value may be on that engine too.
        aggregator.add(&encode(9, 6), None);
        assert_eq!(aggregator.finish().encode, None);
    }

    #[test]
    fn values_above_100_are_clamped() {
        let mut aggregator = GpuAggregator::new(1);
        aggregator.add(
            &wide("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(80.0),
        );
        aggregator.add(
            &wide("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(70.0),
        );
        let busy = aggregator.finish();
        assert!(close(busy.system, 100.0), "{busy:?}");
        assert!(close(busy.process, 80.0), "{busy:?}");
    }

    #[test]
    fn no_instances_gives_none() {
        let mut aggregator = GpuAggregator::new(1);
        assert_eq!(aggregator.finish(), GpuBusy::default());
        // Unparseable and non-finite items are not instances either.
        aggregator.add(&wide("_Total"), Some(50.0));
        aggregator.add(
            &wide("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(f64::NAN),
        );
        assert_eq!(aggregator.finish(), GpuBusy::default());
    }

    #[test]
    fn instances_but_none_of_ours_gives_zero_for_the_process() {
        let mut aggregator = GpuAggregator::new(1);
        aggregator.add(
            &wide("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(12.0),
        );
        let busy = aggregator.finish();
        assert!(close(busy.system, 12.0), "{busy:?}");
        assert!(close(busy.process, 0.0), "{busy:?}");
    }

    #[test]
    fn the_process_figures_are_split_by_engine_type() {
        let mut aggregator = GpuAggregator::new(42);
        assert_eq!(aggregator.pid(), 42);
        assert_eq!(aggregator.process_engines(), None);
        for (name, value) in [
            ("pid_42_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 12.0),
            ("pid_42_luid_0x0_0x2_phys_0_eng_0_engtype_3D#1", 20.0),
            ("pid_7_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 60.0),
            ("pid_42_luid_0x0_0x1_phys_0_eng_1_engtype_Copy", 3.0),
            ("pid_42_luid_0x0_0x1_phys_0_eng_2_engtype_VideoEncode", 30.0),
            (
                "pid_42_luid_0x0_0x2_phys_0_eng_2_engtype_Video Codec 0",
                8.0,
            ),
            ("pid_7_luid_0x0_0x1_phys_0_eng_3_engtype_VideoDecode", 40.0),
            ("pid_42_luid_0x0_0x1_phys_0_eng_4_engtype_Compute_0", 5.0),
        ] {
            aggregator.add(&wide(name), Some(value));
        }
        assert_eq!(
            aggregator.process_engines(),
            Some(ProcessEngines {
                three_d: 20.0,
                copy: 3.0,
                video_encode: 30.0,
                video_decode: 0.0,
                other: 5.0,
            })
        );
        // One of ours not rated yet: any type could be busier.
        aggregator.add(&wide("pid_42_luid_0x0_0x1_phys_0_eng_5_engtype_3D"), None);
        assert_eq!(aggregator.process_engines(), None);
    }

    #[test]
    fn process_memory_instances_name_a_process_and_an_adapter() {
        assert_eq!(
            parse_process_memory(&wide("pid_1234_luid_0x00000000_0x0000D1A2_phys_0")),
            Some((
                1234,
                AdapterLuid {
                    high: 0,
                    low: 0xD1A2
                }
            ))
        );
        for name in [
            "",
            "_Total",
            "pid_1_luid_0x0_0x1",
            "pid_x_luid_0x0_0x1_phys_0",
        ] {
            assert_eq!(parse_process_memory(&wide(name)), None, "{name}");
        }
    }

    #[test]
    fn clear_forgets_the_previous_collection() {
        let mut aggregator = GpuAggregator::new(1);
        aggregator.add(
            &wide("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(12.0),
        );
        aggregator.clear();
        aggregator.add(
            &wide("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(3.0),
        );
        let busy = aggregator.finish();
        assert!(close(busy.process, 3.0), "{busy:?}");
    }

    #[test]
    fn instances_without_values_record_their_adapter_only() {
        let mut aggregator = GpuAggregator::new(1);
        aggregator.add(&wide("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D"), None);
        aggregator.add(
            &wide("pid_2_luid_0x0_0x2_phys_0_eng_0_engtype_3D"),
            Some(f64::NAN),
        );
        assert_eq!(aggregator.finish(), GpuBusy::default());
        assert!(aggregator.has_adapter(AdapterLuid { high: 0, low: 1 }));
        assert!(aggregator.has_adapter(AdapterLuid { high: 0, low: 2 }));
        assert!(!aggregator.has_adapter(AdapterLuid { high: 0, low: 3 }));
        assert!(aggregator.knows_adapters());
        aggregator.add(&wide("_Total"), None);
        aggregator.clear();
        assert!(!aggregator.has_adapter(AdapterLuid { high: 0, low: 1 }));
        assert!(!aggregator.knows_adapters());
    }

    #[test]
    fn an_own_instance_without_a_value_makes_both_figures_unknown() {
        let mut aggregator = GpuAggregator::new(42);
        // Another process is rated; our new instance is not yet.
        aggregator.add(
            &wide("pid_7_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(12.0),
        );
        aggregator.add(&wide("pid_42_luid_0x0_0x1_phys_0_eng_0_engtype_3D"), None);
        let busy = aggregator.finish();
        assert_eq!(busy, GpuBusy::default());

        // Also when another of our engines has a value: the figure would
        // only be a lower bound.
        aggregator.add(
            &wide("pid_42_luid_0x0_0x1_phys_0_eng_1_engtype_Copy"),
            Some(30.0),
        );
        assert_eq!(aggregator.finish().process, None);

        // A non-finite value counts as no value.
        aggregator.clear();
        aggregator.add(
            &wide("pid_7_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(12.0),
        );
        aggregator.add(
            &wide("pid_42_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(f64::INFINITY),
        );
        assert_eq!(aggregator.finish().process, None);
    }

    #[test]
    fn another_instance_without_a_value_hides_only_the_system_figure() {
        let mut aggregator = GpuAggregator::new(42);
        aggregator.add(
            &wide("pid_42_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(20.0),
        );
        // A newcomer on another engine might be busier than ours.
        aggregator.add(&wide("pid_7_luid_0x0_0x1_phys_0_eng_1_engtype_Copy"), None);
        let busy = aggregator.finish();
        assert!(close(busy.process, 20.0), "{busy:?}");
        assert_eq!(busy.system, None, "{busy:?}");
    }

    #[test]
    fn clear_forgets_unmeasured_instances() {
        let mut aggregator = GpuAggregator::new(42);
        aggregator.add(&wide("pid_42_luid_0x0_0x1_phys_0_eng_0_engtype_3D"), None);
        aggregator.add(&wide("pid_7_luid_0x0_0x1_phys_0_eng_0_engtype_3D"), None);
        aggregator.clear();
        aggregator.add(
            &wide("pid_42_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(9.0),
        );
        let busy = aggregator.finish();
        assert!(close(busy.process, 9.0), "{busy:?}");
        assert!(close(busy.system, 9.0), "{busy:?}");
    }

    #[test]
    fn negative_values_count_as_zero() {
        let mut aggregator = GpuAggregator::new(1);
        aggregator.add(
            &wide("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D"),
            Some(-5.0),
        );
        let busy = aggregator.finish();
        assert!(close(busy.system, 0.0), "{busy:?}");
        assert!(close(busy.process, 0.0), "{busy:?}");
    }
}
