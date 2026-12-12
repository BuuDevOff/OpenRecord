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
//! - a process's load is its busiest engine.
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
pub(crate) fn parse_instance(name: &[u16]) -> Option<(u32, EngineKey)> {
    let mut cursor = Cursor { rest: name };
    cursor.tag("pid_")?;
    let pid = cursor.decimal()?;
    cursor.tag("_luid_0x")?;
    let luid_high = cursor.hex()?;
    cursor.tag("_0x")?;
    let luid_low = cursor.hex()?;
    cursor.tag("_phys_")?;
    let phys = cursor.decimal()?;
    cursor.tag("_eng_")?;
    let eng = cursor.decimal()?;
    cursor.tag("_engtype_")?;
    Some((
        pid,
        EngineKey {
            luid_high,
            luid_low,
            phys,
            eng,
        },
    ))
}

/// A read position in a UTF-16 instance name.
struct Cursor<'a> {
    rest: &'a [u16],
}

impl Cursor<'_> {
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
}

/// Sums of one engine's load across all processes and for this process.
#[derive(Debug, Clone, Copy, Default)]
struct EngineLoad {
    all: f64,
    own: f64,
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
        let Some((pid, engine)) = parse_instance(name) else {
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

    /// The busiest engine on the system and the busiest engine of this
    /// process. Both are `None` when no instance with a value was added.
    /// The system value is `None` when any instance had no value. The
    /// process value is `Some(0.0)` when instances exist but none is ours,
    /// and `None` when one of ours had no value.
    pub(crate) fn finish(&self) -> GpuBusy {
        if self.engines.is_empty() {
            return GpuBusy::default();
        }
        let mut system = 0.0_f64;
        let mut process = 0.0_f64;
        for load in self.engines.values() {
            system = system.max(load.all);
            process = process.max(load.own);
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
