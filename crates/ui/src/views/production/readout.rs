//! Resource figures as the user reads them (TASK.md 13.1, UI side).
//!
//! [`ResourceReadout`] holds the formatted strings of the Performance
//! panel, so the view compares what is displayed, not raw measurements.
//! The panel says every figure to the thousandth (ADR-0445); the compact
//! readout in the transport bar, read at a glance, says whole ones
//! ([`percent`], [`bytes`]).
//!
//! Nothing here estimates: a value the monitor did not measure is a dash.

use gpui::SharedString;
use openrecord_application::ports::resources::{GpuEngine, ResourceSnapshot};

use crate::locale::{current, say, say_with, thousandths, Key};

/// What a figure shows when it was not measured.
pub const DASH: &str = "—";

const KIB: u64 = 1024;
const MIB: u64 = 1024 * KIB;
const GIB: u64 = 1024 * MIB;

/// `value` as a whole percentage, such as `"42 %"`, clamped to 0..=100.
/// A dash when it was not measured or is not a number.
pub fn percent(value: Option<f32>) -> String {
    match value {
        Some(value) if value.is_finite() => format!("{:.0} %", value.clamp(0.0, 100.0)),
        _ => DASH.to_owned(),
    }
}

/// `value` bytes in binary units: `say(Key::PanelUnderMib)`, whole MiB below 1 GiB, GiB
/// with one decimal below 100 GiB, whole GiB above. A dash when it was not
/// measured. Integer arithmetic only, rounding half up.
pub fn bytes(value: Option<u64>) -> String {
    let Some(value) = value else {
        return DASH.to_owned();
    };
    if value < MIB {
        return say(Key::PanelUnderMib).to_owned();
    }
    let mib = rounded_div(u128::from(value), u128::from(MIB));
    if mib < 1024 {
        return say_with(Key::PanelMib, &[("count", &mib.to_string())]);
    }
    let tenths = rounded_div(u128::from(value) * 10, u128::from(GIB));
    if tenths < 1000 {
        return say_with(
            Key::PanelGibTenths,
            &[
                ("whole", &(tenths / 10).to_string()),
                ("tenth", &(tenths % 10).to_string()),
            ],
        );
    }
    let gib = rounded_div(u128::from(value), u128::from(GIB));
    say_with(Key::PanelGib, &[("count", &gib.to_string())])
}

/// `value` as a percentage with three decimals, clamped to 0..=100. A dash
/// when it was not measured or is not a number.
pub fn exact_percent(value: Option<f32>) -> String {
    match value {
        Some(value) if value.is_finite() => {
            let value = f64::from(value.clamp(0.0, 100.0));
            format!("{} %", thousandths(value, current()))
        }
        _ => DASH.to_owned(),
    }
}

/// `value` bytes with three decimals: MiB below 1 GiB, GiB above. A dash
/// when it was not measured.
pub fn exact_bytes(value: Option<u64>) -> String {
    let Some(value) = value else {
        return DASH.to_owned();
    };
    let (key, unit) = if value < GIB {
        (Key::PanelMib, MIB)
    } else {
        (Key::PanelGib, GIB)
    };
    #[allow(clippy::cast_precision_loss)] // Far past the third decimal.
    let count = value as f64 / unit as f64;
    say_with(key, &[("count", &thousandths(count, current()))])
}

/// `numerator / denominator`, rounded half up.
fn rounded_div(numerator: u128, denominator: u128) -> u128 {
    (numerator + denominator / 2) / denominator
}

/// Memory in use, as `"{used} of {total}"`, the used figure alone when the
/// total is unknown, and a dash without a used figure.
pub fn memory_of(used: Option<u64>, total: Option<u64>) -> String {
    match (used, total) {
        (None, _) => DASH.to_owned(),
        (Some(used), None) => exact_bytes(Some(used)),
        (Some(used), Some(total)) => say_with(
            Key::PanelMemoryOf,
            &[
                ("used", &exact_bytes(Some(used))),
                ("total", &exact_bytes(Some(total))),
            ],
        ),
    }
}

/// The name of the GPU figure of a process whose busiest engine is
/// `engine`: a recording keeps the video encoder busy, not the drawing.
const fn engine_name(engine: Option<GpuEngine>) -> Key {
    match engine {
        None => Key::PanelGpu,
        Some(GpuEngine::ThreeD) => Key::PanelGpuDrawing,
        Some(GpuEngine::Copy) => Key::PanelGpuCopy,
        Some(GpuEngine::VideoEncode) => Key::PanelGpuEncoder,
        Some(GpuEngine::VideoDecode) => Key::PanelGpuDecoder,
    }
}

/// The resource figures, formatted for display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceReadout {
    /// CPU used by Open Record.
    pub process_cpu: SharedString,
    /// Busiest GPU engine used by Open Record.
    pub process_gpu: SharedString,
    /// What names that figure: the engine, when it is known.
    pub process_gpu_name: Key,
    /// Physical memory Open Record holds.
    pub process_resident: SharedString,
    /// Private memory committed by Open Record.
    pub process_memory: SharedString,
    /// Dedicated video memory used by Open Record.
    pub process_vram: SharedString,
    /// CPU used by the whole system.
    pub system_cpu: SharedString,
    /// Busiest GPU engine on the whole system.
    pub system_gpu: SharedString,
    /// Physical memory in use, of the installed total.
    pub system_memory: SharedString,
    /// The compact readout's accessible name, made from the process
    /// figures when they change rather than on every frame.
    pub label: SharedString,
}

/// The compact readout's accessible name for these process figures.
fn readout_label(cpu: &str, gpu: &str, memory: &str, vram: &str) -> SharedString {
    say_with(
        Key::PanelReadoutName,
        &[
            ("cpu", cpu),
            ("gpu", gpu),
            ("memory", memory),
            ("vram", vram),
        ],
    )
    .into()
}

impl Default for ResourceReadout {
    /// Nothing measured yet: every figure is a dash.
    fn default() -> Self {
        let dash = SharedString::new_static(DASH);
        Self {
            process_cpu: dash.clone(),
            process_gpu: dash.clone(),
            process_gpu_name: Key::PanelGpu,
            process_resident: dash.clone(),
            process_memory: dash.clone(),
            process_vram: dash.clone(),
            system_cpu: dash.clone(),
            system_gpu: dash.clone(),
            system_memory: dash,
            label: readout_label(DASH, DASH, DASH, DASH),
        }
    }
}

impl ResourceReadout {
    /// The figures of `snapshot`. A `priming` sample is the first one after
    /// sampling (re)starts: its percentages average over the time sampling
    /// was paused, so they are shown as dashes and only the byte figures,
    /// which are instantaneous, are kept.
    pub fn from_snapshot(snapshot: &ResourceSnapshot, priming: bool) -> Self {
        let rate = |value: Option<f32>| {
            if priming {
                SharedString::new_static(DASH)
            } else {
                exact_percent(value).into()
            }
        };
        let cpu = rate(snapshot.process_cpu_percent);
        let gpu = rate(snapshot.process_gpu_percent);
        let memory: SharedString = exact_bytes(snapshot.process_memory_bytes).into();
        let vram: SharedString = exact_bytes(snapshot.process_gpu_memory_bytes).into();
        Self {
            label: readout_label(&cpu, &gpu, &memory, &vram),
            process_cpu: cpu,
            process_gpu: gpu,
            process_gpu_name: engine_name(snapshot.process_gpu_engine.filter(|_| !priming)),
            process_resident: exact_bytes(snapshot.process_resident_bytes).into(),
            process_memory: memory,
            process_vram: vram,
            system_cpu: rate(snapshot.system_cpu_percent),
            system_gpu: rate(snapshot.system_gpu_percent),
            system_memory: memory_of(
                snapshot.system_memory_used_bytes,
                snapshot.system_memory_total_bytes,
            )
            .into(),
        }
    }

    /// These figures once sampling has stopped: the percentages described
    /// an interval that has ended and become dashes; the byte figures stay
    /// as last measured.
    #[must_use]
    pub fn without_rates(&self) -> Self {
        let dash = SharedString::new_static(DASH);
        Self {
            process_cpu: dash.clone(),
            process_gpu: dash.clone(),
            process_gpu_name: Key::PanelGpu,
            system_cpu: dash.clone(),
            system_gpu: dash,
            label: readout_label(DASH, DASH, &self.process_memory, &self.process_vram),
            ..self.clone()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentages_are_whole_clamped_and_dashed_when_unknown() {
        assert_eq!(percent(None), DASH);
        assert_eq!(percent(Some(f32::NAN)), DASH);
        assert_eq!(percent(Some(f32::INFINITY)), DASH);
        assert_eq!(percent(Some(-3.0)), "0 %");
        assert_eq!(percent(Some(0.4)), "0 %");
        assert_eq!(percent(Some(42.0)), "42 %");
        assert_eq!(percent(Some(99.6)), "100 %");
        assert_eq!(percent(Some(150.0)), "100 %");
    }

    #[test]
    fn bytes_use_binary_units_and_round_half_up() {
        assert_eq!(bytes(None), DASH);
        assert_eq!(bytes(Some(0)), "< 1 MiB");
        assert_eq!(bytes(Some(512 * KIB)), "< 1 MiB");
        assert_eq!(bytes(Some(MIB - 1)), "< 1 MiB");
        assert_eq!(bytes(Some(MIB)), "1 MiB");
        assert_eq!(bytes(Some(MIB + MIB / 2)), "2 MiB");
        assert_eq!(bytes(Some(512 * MIB)), "512 MiB");
        // 1023.6 MiB rounds to 1024 MiB, which reads as 1.0 GiB.
        assert_eq!(bytes(Some(1023 * MIB + 6 * MIB / 10)), "1.0 GiB");
        // 15.94 GiB.
        assert_eq!(bytes(Some(15 * GIB + 94 * GIB / 100)), "15.9 GiB");
        assert_eq!(bytes(Some(15 * GIB + 96 * GIB / 100)), "16.0 GiB");
        // 99.96 GiB rounds to 100.0, shown as whole GiB.
        assert_eq!(bytes(Some(99 * GIB + 96 * GIB / 100)), "100 GiB");
        assert_eq!(bytes(Some(120 * GIB)), "120 GiB");
        assert_eq!(bytes(Some(u64::MAX)), "17179869184 GiB");
    }

    #[test]
    fn the_panel_says_every_figure_to_the_thousandth() {
        assert_eq!(exact_percent(None), DASH);
        assert_eq!(exact_percent(Some(f32::NAN)), DASH);
        assert_eq!(exact_percent(Some(-1.0)), "0.000 %");
        assert_eq!(exact_percent(Some(0.0374)), "0.037 %");
        assert_eq!(exact_percent(Some(140.0)), "100.000 %");
        assert_eq!(exact_bytes(None), DASH);
        assert_eq!(exact_bytes(Some(512)), "0.000 MiB");
        assert_eq!(exact_bytes(Some(153 * MIB + 489 * KIB)), "153.478 MiB");
        assert_eq!(exact_bytes(Some(37 * GIB + 400 * MIB)), "37.391 GiB");
    }

    #[test]
    fn memory_reads_used_of_total() {
        assert_eq!(
            memory_of(Some(12 * GIB), Some(64 * GIB)),
            "12.000 GiB of 64.000 GiB"
        );
        assert_eq!(memory_of(Some(300 * MIB), None), "300.000 MiB");
        assert_eq!(memory_of(None, Some(64 * GIB)), DASH);
        assert_eq!(memory_of(None, None), DASH);
    }

    fn measured() -> ResourceSnapshot {
        ResourceSnapshot {
            process_cpu_percent: Some(3.2),
            system_cpu_percent: Some(17.0),
            process_memory_bytes: Some(300 * MIB),
            process_resident_bytes: Some(120 * MIB),
            system_memory_used_bytes: Some(12 * GIB),
            system_memory_total_bytes: Some(64 * GIB),
            process_gpu_percent: Some(8.0),
            process_gpu_engine: Some(GpuEngine::VideoEncode),
            system_gpu_percent: Some(21.0),
            process_gpu_memory_bytes: Some(512 * MIB),
            video_encode_percent: None,
        }
    }

    #[test]
    fn a_snapshot_formats_every_figure() {
        let readout = ResourceReadout::from_snapshot(&measured(), false);
        assert_eq!(readout.process_cpu, "3.200 %");
        assert_eq!(readout.process_gpu, "8.000 %");
        assert_eq!(readout.process_gpu_name, Key::PanelGpuEncoder);
        assert_eq!(readout.process_resident, "120.000 MiB");
        assert_eq!(readout.process_memory, "300.000 MiB");
        assert_eq!(readout.process_vram, "512.000 MiB");
        assert_eq!(readout.system_cpu, "17.000 %");
        assert_eq!(readout.system_gpu, "21.000 %");
        assert_eq!(readout.system_memory, "12.000 GiB of 64.000 GiB");
        assert_eq!(
            readout.label,
            "Open Record uses CPU 3.200 %, GPU 8.000 %, memory 300.000 MiB, video memory 512.000 MiB. \
             Shows details."
        );
    }

    #[test]
    fn nothing_measured_reads_as_dashes() {
        let readout = ResourceReadout::from_snapshot(&ResourceSnapshot::default(), false);
        assert_eq!(readout, ResourceReadout::default());
    }

    #[test]
    fn a_priming_sample_keeps_bytes_and_drops_rates() {
        let readout = ResourceReadout::from_snapshot(&measured(), true);
        assert_eq!(readout.process_cpu, DASH);
        assert_eq!(readout.system_gpu, DASH);
        assert_eq!(readout.process_memory, "300.000 MiB");
        assert_eq!(readout.system_memory, "12.000 GiB of 64.000 GiB");
    }

    #[test]
    fn stopping_keeps_bytes_and_drops_rates() {
        let live = ResourceReadout::from_snapshot(&measured(), false);
        let stopped = live.without_rates();
        assert_eq!(stopped, ResourceReadout::from_snapshot(&measured(), true));
        assert_eq!(stopped.process_vram, "512.000 MiB");
        assert_eq!(stopped.process_cpu, DASH);
    }

    #[test]
    fn changes_below_the_shown_precision_compare_equal() {
        let before = ResourceReadout::from_snapshot(&measured(), false);
        let after = ResourceReadout::from_snapshot(
            &ResourceSnapshot {
                process_cpu_percent: Some(3.200_01),
                process_memory_bytes: Some(300 * MIB + 100),
                ..measured()
            },
            false,
        );
        assert_eq!(before, after);
        let moved = ResourceReadout::from_snapshot(
            &ResourceSnapshot {
                process_cpu_percent: Some(3.201),
                ..measured()
            },
            false,
        );
        assert_ne!(before, moved);
    }
}
