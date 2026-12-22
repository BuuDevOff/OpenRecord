//! The Devices panel of the Audio page (TASK.md 6.10b, ADR-0113): each
//! input's device state, the buffer size its device takes, the latency
//! of its path to the monitor, and what the feedback guard keeps off the
//! monitor, in words.
//!
//! Everything comes from [`AudioDeviceSettings`]: the state from the
//! engine's hotplug state machine and the endpoint list, the buffer
//! choice from the range the device reports (refused with the reason
//! when it reports none), the latency from the latency planner and the
//! refusals from the feedback guard. The report is read on the
//! background executor when the page is drawn and once a second while
//! it stays shown, so a device that goes and comes back is seen; the
//! poll stops when another page is chosen or the Settings tab is hidden
//! ([`DeviceSection::stop`]), and the page is drawn again only when the
//! report changed.
//!
//! The words are English until this panel moves onto the catalog
//! (ADR-0118).

use std::rc::Rc;
use std::time::Duration;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, SharedString};
use openrecord_application::ports::audio::BufferSize;
use openrecord_application::ports::audio_device_settings::{
    AudioDeviceReport, AudioDeviceSettings, BufferChoice, InputDevice, InputDeviceState,
    MonitorReport,
};
use openrecord_application::ports::audio_engine::SourceKey;
use openrecord_application::services::audio_plan::monitoring::{
    FeedbackReason, MutedMonitorFeed, PathLatency,
};

use super::page::{error_note, note};
use super::{SettingsCategory, SettingsView};
use crate::components::{glass_panel, section_header, segmented, OnChange};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, spacing};

/// How often the report is read again while the page is shown.
pub(super) const DEVICE_POLL: Duration = Duration::from_secs(1);

/// The panel's title, which Settings search finds.
pub(super) const TITLE: &str = "Devices";
/// Under the title.
const CAPTION: &str =
    "Each input's device, the buffer it takes and how long its sound takes to reach the monitor.";
/// While the first report is read.
const READING: &str = "Reading the audio devices…";
/// Above the refusals of the feedback guard.
const REFUSED_TITLE: &str = "Kept off the monitor";

/// What the Devices panel holds between frames.
#[derive(Debug, Default)]
pub(super) struct DeviceSection {
    /// The last report, or why there is none; `None` until first read.
    report: Option<Result<AudioDeviceReport, String>>,
    /// A read runs, or is due: the poll is alive.
    polling: bool,
    /// Which poll is the live one: a poll whose number is no longer this
    /// one stops at its next tick.
    generation: u64,
    /// A buffer size is being set.
    saving: bool,
    /// Why the last buffer size was not set.
    problem: Option<String>,
}

impl DeviceSection {
    /// Stop the poll at its next tick: the page is no longer shown. The
    /// next draw of the page starts it again.
    pub(super) fn stop(&mut self) {
        self.polling = false;
        self.generation = self.generation.wrapping_add(1);
    }

    /// Which poll is the live one.
    #[cfg(test)]
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    /// The last report read.
    #[cfg(test)]
    pub(super) fn report(&self) -> Option<&AudioDeviceReport> {
        self.report.as_ref().and_then(|report| report.as_ref().ok())
    }

    /// Why there is no report.
    #[cfg(test)]
    pub(super) fn unavailable(&self) -> Option<&str> {
        self.report
            .as_ref()
            .and_then(|report| report.as_ref().err())
            .map(String::as_str)
    }

    /// Why the last buffer size was not set.
    #[cfg(test)]
    pub(super) fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }
}

/// The state of an input in a word, and what it means.
pub(super) fn state_words(state: InputDeviceState) -> (&'static str, &'static str) {
    match state {
        InputDeviceState::Opening => ("Opening", "The device is being opened."),
        InputDeviceState::Present => ("Connected", "The device is there and its sound comes in."),
        InputDeviceState::Reconnecting => (
            "Reconnecting",
            "The device is still there but its sound stopped; it is being opened again.",
        ),
        InputDeviceState::Gone => (
            "Disconnected",
            "The device is unplugged, disabled or removed; it is used again as soon as it comes back.",
        ),
    }
}

/// A duration in milliseconds, to a tenth.
pub(super) fn millis(duration: Duration) -> String {
    format!("{:.1} ms", duration.as_secs_f64() * 1_000.0)
}

/// A buffer size as an option of the choice: its frames and how long
/// they last.
pub(super) fn buffer_label(size: BufferSize) -> String {
    format!("{} ({})", size.frames, millis(size.duration()))
}

/// The line about an input's buffer: the size in use, or why none can
/// be chosen.
pub(super) fn buffer_words(choice: &BufferChoice) -> String {
    match choice {
        BufferChoice::Offered {
            current, default, ..
        } => {
            let label = buffer_label(*current);
            if Some(*current) == *default {
                format!("Buffer: {label}, the device's default.")
            } else {
                format!("Buffer: {label}.")
            }
        }
        BufferChoice::Refused(reason) => format!("No buffer size can be chosen: {reason}."),
    }
}

/// The line about an input's path to the monitor.
pub(super) fn latency_words(latency: Option<&PathLatency>) -> String {
    let Some(latency) = latency else {
        return "Not monitored.".to_owned();
    };
    let input = latency
        .input
        .map_or_else(|| "not open yet".to_owned(), millis);
    let processing = if latency.effects.is_zero() {
        millis(latency.processing)
    } else {
        format!(
            "{} with {} of effects",
            millis(latency.processing),
            millis(latency.effects)
        )
    };
    let mut words = match (latency.total(), latency.output) {
        (Some(total), Some(output)) => format!(
            "{} to the monitor: input {input}, processing {processing}, output {}.",
            millis(total),
            millis(output)
        ),
        _ => format!(
            "At least {} to the monitor: input {input}, processing {processing}; the monitor device does not report its buffer.",
            millis(latency.input.unwrap_or_default() + latency.processing)
        ),
    };
    if latency.input_late {
        words.push_str(
            " Its buffer is longer than the audio engine's latency, so it is heard as silence.",
        );
    }
    words
}

/// Why a source is kept off the monitor, in words.
pub(super) fn feedback_words(reason: FeedbackReason) -> &'static str {
    match reason {
        FeedbackReason::LoopbackOfMonitorOutput => {
            "it records the device the monitor plays on, so the monitor would hear itself again and again"
        }
        FeedbackReason::SamePhysicalDevice => {
            "its microphone is on the device the monitor plays on, so the sound would feed back"
        }
    }
}

/// The name of `source` in `report`, or a stand-in when it is not one of
/// its inputs.
fn source_name(report: &AudioDeviceReport, source: SourceKey) -> String {
    report
        .label(source)
        .map_or_else(|| "another input".to_owned(), str::to_owned)
}

/// The sentences of one muted feed: one per source that caused it, then
/// the other sources it carried, which the monitor no longer hears
/// through it.
pub(super) fn refusal_words(report: &AudioDeviceReport, feed: &MutedMonitorFeed) -> Vec<String> {
    let mut lines: Vec<String> = feed
        .causes
        .iter()
        .map(|risk| {
            format!(
                "{} is not monitored: {}.",
                risk.label,
                feedback_words(risk.reason)
            )
        })
        .collect();
    if !feed.also_silenced.is_empty() {
        let names: Vec<String> = feed
            .also_silenced
            .iter()
            .map(|source| source_name(report, *source))
            .collect();
        let verb = if names.len() == 1 { "shares" } else { "share" };
        lines.push(format!(
            "{} {verb} a mix with it, so the monitor does not hear {} through that mix either.",
            names.join(", "),
            if names.len() == 1 { "it" } else { "them" },
        ));
    }
    lines
}

/// The line about the monitor's own device.
pub(super) fn monitor_words(monitor: &MonitorReport) -> String {
    match monitor {
        MonitorReport::Off => "Nothing is monitored: no Monitor bus plays on a device.".to_owned(),
        MonitorReport::On {
            output: Some(size), ..
        } => format!(
            "The monitor plays with a buffer of {}.",
            buffer_label(*size)
        ),
        MonitorReport::On { output: None, .. } => {
            "The monitor device does not report its buffer size.".to_owned()
        }
        MonitorReport::Unusable(reason) => format!("The monitor device cannot be used: {reason}."),
    }
}

/// The lines under an input's name: its state, its buffer and its path
/// to the monitor.
pub(super) fn input_lines(input: &InputDevice) -> Vec<String> {
    let (_, meaning) = state_words(input.state);
    vec![
        meaning.to_owned(),
        buffer_words(&input.buffer),
        latency_words(input.monitor_latency.as_ref()),
    ]
}

/// Every refusal of `report`, in words.
pub(super) fn refusal_lines(report: &AudioDeviceReport) -> Vec<String> {
    match &report.monitor {
        MonitorReport::On { refused, .. } => refused
            .iter()
            .flat_map(|feed| refusal_words(report, feed))
            .collect(),
        MonitorReport::Off | MonitorReport::Unusable(_) => Vec::new(),
    }
}

/// The report of `devices`, or why there is none, in words.
fn read_report(devices: &dyn AudioDeviceSettings) -> Result<AudioDeviceReport, String> {
    devices
        .report()
        .map_err(|error| format!("The audio devices cannot be read: {error}."))
}

impl SettingsView {
    /// Read the device report now and once every [`DEVICE_POLL`] while
    /// the Audio page is shown. Does nothing while a poll is alive.
    pub(super) fn poll_audio_devices(&mut self, cx: &mut Context<'_, Self>) {
        if self.audio_devices.polling {
            return;
        }
        let Some(devices) = cx
            .try_global::<UiServices>()
            .map(|services| std::sync::Arc::clone(&services.audio_devices))
        else {
            return;
        };
        self.audio_devices.polling = true;
        let generation = self.audio_devices.generation;
        cx.spawn(async move |this, cx| loop {
            let source = std::sync::Arc::clone(&devices);
            let report = cx
                .background_executor()
                .spawn(async move { read_report(source.as_ref()) })
                .await;
            let shown = this
                .update(cx, |view, cx| {
                    if view.audio_devices.generation != generation {
                        // A newer poll, or none, was asked for.
                        return false;
                    }
                    if view.audio_devices.report.as_ref() != Some(&report) {
                        view.audio_devices.report = Some(report);
                        cx.notify();
                    }
                    if view.category != SettingsCategory::Audio {
                        view.audio_devices.stop();
                        return false;
                    }
                    true
                })
                .unwrap_or(false);
            if !shown {
                break;
            }
            cx.background_executor().timer(DEVICE_POLL).await;
            // Stopped while waiting: no read is made.
            let live = this
                .update(cx, |view, _| view.audio_devices.generation == generation)
                .unwrap_or(false);
            if !live {
                break;
            }
        })
        .detach();
    }

    /// Give the device of `source` buffers of `frames`, on the background
    /// executor, then read the report again. Refused while another size
    /// is being set.
    pub(super) fn set_input_buffer(
        &mut self,
        source: SourceKey,
        frames: u32,
        cx: &mut Context<'_, Self>,
    ) {
        if self.audio_devices.saving {
            return;
        }
        let Some(devices) = cx
            .try_global::<UiServices>()
            .map(|services| std::sync::Arc::clone(&services.audio_devices))
        else {
            return;
        };
        self.audio_devices.saving = true;
        self.audio_devices.problem = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (result, report) = cx
                .background_executor()
                .spawn(async move {
                    let result = devices.set_buffer_size(source, Some(frames));
                    (result, read_report(devices.as_ref()))
                })
                .await;
            this.update(cx, |view, cx| {
                view.audio_devices.saving = false;
                view.audio_devices.problem = result
                    .err()
                    .map(|error| format!("The buffer size was not changed: {error}."));
                view.audio_devices.report = Some(report);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The Devices panel.
    pub(super) fn devices_panel(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        self.poll_audio_devices(cx);
        let mut panel = glass_panel(palette)
            .child(section_header(TITLE, None, palette))
            .child(note(CAPTION, palette));
        let report = match &self.audio_devices.report {
            None => return panel.child(note(READING, palette)),
            Some(Err(reason)) => return panel.child(note(reason.clone(), palette)),
            Some(Ok(report)) => report.clone(),
        };
        panel = panel.child(note(monitor_words(&report.monitor), palette));
        for input in &report.inputs {
            panel = panel.child(self.input_row(input, palette, cx));
        }
        let refusals = refusal_lines(&report);
        if !refusals.is_empty() {
            panel = panel.child(
                div()
                    .pt(px(spacing::S))
                    .font_weight(FontWeight::MEDIUM)
                    .child(REFUSED_TITLE),
            );
            for line in refusals {
                panel = panel.child(div().child(line));
            }
        }
        if let Some(problem) = &self.audio_devices.problem {
            panel = panel.child(error_note("audio-devices-error", problem.clone(), palette));
        }
        panel
    }

    /// One input: its name and state, the lines about it, and its buffer
    /// choice when the device offers one.
    fn input_row(
        &mut self,
        input: &InputDevice,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let (state, _) = state_words(input.state);
        let mut label = div().flex().flex_col().flex_1().min_w(px(180.0)).child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(line_height::BODY))
                .child(format!("{}: {state}", input.label)),
        );
        for line in input_lines(input) {
            label = label.child(
                div()
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .text_color(palette.text_faint)
                    .child(line),
            );
        }
        let control = self.buffer_control(input, palette, cx);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(spacing::L))
            .gap_y(px(spacing::S))
            .py(px(spacing::XS))
            .child(label)
            .children(control.map(|control| div().flex_none().child(control)))
    }

    /// The buffer sizes of an input's device, as a segmented choice; none
    /// when the device offers no choice.
    fn buffer_control(
        &mut self,
        input: &InputDevice,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let BufferChoice::Offered { sizes, .. } = &input.buffer else {
            return None;
        };
        let selected = input.buffer.current_index()?;
        if sizes.len() < 2 {
            return None;
        }
        let labels: Vec<SharedString> = sizes
            .iter()
            .map(|size| SharedString::from(buffer_label(*size)))
            .collect();
        let frames: Vec<u32> = sizes.iter().map(|size| size.frames).collect();
        let source = input.source;
        let view = cx.entity().downgrade();
        let on_select: OnChange<usize> = Rc::new(move |index: usize, _, cx| {
            if let Some(frames) = frames.get(index).copied() {
                // The view only goes away with its window.
                let _ = view.update(cx, |view, cx| view.set_input_buffer(source, frames, cx));
            }
        });
        let focus = self.focus.get("audio-buffer", source.0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        Some(
            segmented(
                SharedString::from(format!("audio-buffer-{}", source.0)),
                &labels,
                selected,
                &focus,
                ringed,
                palette,
                &on_select,
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
#[path = "audio_devices_tests.rs"]
mod tests;
